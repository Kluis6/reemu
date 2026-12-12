//! Reproducao: mistura a voz de cada participante remoto e os sons curtos,
//! toca na saida escolhida (ou no destino de teste) e copia o que tocou para a
//! referencia do cancelamento de eco.
//!
//! `cpal::Stream` nao e `Send` em todas as plataformas: a saida vive inteira na
//! thread `reemu-voice-playout`, parada por canal, como `audio_desktop::mic`.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapProd, HeapRb};

use crate::engine::VoiceError;
use crate::{FRAME, RATE};

/// Uma faixa so comeca a tocar com 20 ms guardados, e volta a esperar isso
/// depois de faltar audio: absorve a variacao de chegada dos quadros.
const PRIME: usize = 2 * FRAME;
/// Teto por faixa; o relogio da rede e o da placa nao batem, o excesso sai.
const MAX_TRACK: usize = 200 * (RATE as usize / 1000);
/// Teto dos sons curtos enfileirados.
const MAX_CUE: usize = 2 * RATE as usize;
/// Audio guardado a frente da placa, no minimo.
const AHEAD_MS: usize = 40;
const POLL: Duration = Duration::from_millis(3);

struct TrackQueue {
    samples: VecDeque<i16>,
    primed: bool,
}

/// Voz recebida por faixa (chave: sid da faixa) e sons curtos, somados a cada
/// quadro de 10 ms.
pub(crate) struct Mixer {
    tracks: HashMap<String, TrackQueue>,
    cue: VecDeque<i16>,
}

impl Mixer {
    pub(crate) fn new() -> Self {
        Self {
            tracks: HashMap::new(),
            cue: VecDeque::new(),
        }
    }

    pub(crate) fn push_track(&mut self, key: &str, mono_48k: &[i16]) {
        let q = match self.tracks.get_mut(key) {
            Some(q) => q,
            None => self.tracks.entry(key.to_owned()).or_insert(TrackQueue {
                samples: VecDeque::new(),
                primed: false,
            }),
        };
        q.samples.extend(mono_48k);
        if q.samples.len() > MAX_TRACK {
            let excess = q.samples.len() - MAX_TRACK;
            q.samples.drain(..excess);
        }
    }

    pub(crate) fn remove_track(&mut self, key: &str) {
        self.tracks.remove(key);
    }

    pub(crate) fn push_cue(&mut self, mono_48k: &[i16]) {
        self.cue.extend(mono_48k);
        if self.cue.len() > MAX_CUE {
            let excess = self.cue.len() - MAX_CUE;
            self.cue.drain(..excess);
        }
    }

    /// Proximo quadro de 10 ms: soma saturada das faixas prontas e do som curto.
    pub(crate) fn mix(&mut self) -> [i16; FRAME] {
        let mut acc = [0i32; FRAME];
        for q in self.tracks.values_mut() {
            if !q.primed {
                if q.samples.len() < PRIME {
                    continue;
                }
                q.primed = true;
            }
            let n = FRAME.min(q.samples.len());
            if n < FRAME {
                q.primed = false;
            }
            for (a, s) in acc.iter_mut().zip(q.samples.drain(..n)) {
                *a += i32::from(s);
            }
        }
        let n = FRAME.min(self.cue.len());
        for (a, s) in acc.iter_mut().zip(self.cue.drain(..n)) {
            *a += i32::from(s);
        }
        acc.map(|v| v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16)
    }
}

pub(crate) enum OutputSpec {
    /// Nome do `cpal` (o mesmo de `list_devices`); `None` e a saida padrao.
    Cpal(Option<String>),
    #[cfg(feature = "test-io")]
    Test(crate::test_io::TestSink),
}

pub(crate) struct PlayoutParts {
    pub(crate) mixer: Arc<Mutex<Mixer>>,
    /// O que tocou, mono 48 kHz, para `Reference::push_voice`.
    pub(crate) voice_ref: HeapProd<i16>,
    /// Atraso entre um quadro ir para a referencia e sair na caixa.
    pub(crate) latency_ms: Arc<AtomicU32>,
}

pub(crate) struct PlayoutHandle {
    stop: SyncSender<()>,
    thread: Option<JoinHandle<()>>,
}

impl PlayoutHandle {
    /// Para a thread e espera ela soltar a saida.
    pub(crate) fn stop(mut self) {
        let _ = self.stop.try_send(());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for PlayoutHandle {
    fn drop(&mut self) {
        let _ = self.stop.try_send(());
    }
}

pub(crate) fn start(spec: OutputSpec, parts: PlayoutParts) -> Result<PlayoutHandle, VoiceError> {
    let (init_tx, init_rx) = mpsc::sync_channel::<Result<(), VoiceError>>(1);
    let (stop_tx, stop_rx) = mpsc::sync_channel::<()>(1);
    let thread = std::thread::Builder::new()
        .name("reemu-voice-playout".into())
        .spawn(move || {
            let output = match open(spec) {
                Ok(o) => o,
                Err(e) => {
                    let _ = init_tx.send(Err(e));
                    return;
                }
            };
            let _ = init_tx.send(Ok(()));
            run(output, parts, stop_rx);
        })
        .map_err(|e| VoiceError::Audio(format!("thread de saida: {e}")))?;
    match init_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => Ok(PlayoutHandle {
            stop: stop_tx,
            thread: Some(thread),
        }),
        Ok(Err(e)) => {
            let _ = thread.join();
            Err(e)
        }
        Err(_) => Err(VoiceError::Audio(
            "tempo esgotado ao abrir a saida de audio".into(),
        )),
    }
}

enum Output {
    Cpal(Box<Speaker>),
    #[cfg(feature = "test-io")]
    Test(TestOut),
}

struct Speaker {
    ring: HeapProd<f32>,
    rate: u32,
    channels: usize,
    /// `playback - callback` do ultimo pedido da placa.
    device_latency_ms: Arc<AtomicU32>,
    /// Amostras que a placa pediu no ultimo callback.
    last_request: Arc<AtomicUsize>,
    resampler: Option<audio_desktop::Resampler>,
    scratch: Vec<f32>,
    frames: Vec<[f32; 2]>,
    resampled: Vec<f32>,
    _stream: cpal::Stream,
}

#[cfg(feature = "test-io")]
struct TestOut {
    sink: crate::test_io::TestSink,
    started: std::time::Instant,
    played: u64,
    _open: crate::capture::OpenGuard,
}

fn open(spec: OutputSpec) -> Result<Output, VoiceError> {
    match spec {
        OutputSpec::Cpal(name) => open_cpal(name.as_deref()).map(|s| Output::Cpal(Box::new(s))),
        #[cfg(feature = "test-io")]
        OutputSpec::Test(sink) => {
            let open = crate::capture::OpenGuard::new(std::sync::Arc::clone(&sink.open));
            Ok(Output::Test(TestOut {
                sink,
                started: std::time::Instant::now(),
                played: 0,
                _open: open,
            }))
        }
    }
}

fn pick_output(host: &cpal::Host, wanted: Option<&str>) -> Option<cpal::Device> {
    if let Some(name) = wanted {
        if let Ok(mut devices) = host.output_devices() {
            if let Some(d) = devices.find(|d| d.to_string() == name) {
                return Some(d);
            }
        }
        log::warn!("voice.output_fallback: a saida escolhida sumiu, usando a padrao");
    }
    host.default_output_device()
}

/// 48 kHz se a placa aceitar (sem reamostrar), f32 ou i16, com os canais da
/// configuracao padrao; senao a configuracao padrao.
fn output_config(device: &cpal::Device) -> Result<cpal::SupportedStreamConfig, VoiceError> {
    use cpal::SampleFormat::{F32, I16};
    let default = device
        .default_output_config()
        .map_err(|e| VoiceError::Audio(format!("saida: {:?}", e.kind())))?;
    if let Ok(ranges) = device.supported_output_configs() {
        let mut best: Option<cpal::SupportedStreamConfigRange> = None;
        for r in ranges {
            let fits = matches!(r.sample_format(), F32 | I16)
                && r.min_sample_rate() <= RATE
                && r.max_sample_rate() >= RATE;
            if !fits {
                continue;
            }
            let score = |c: &cpal::SupportedStreamConfigRange| {
                (c.channels() == default.channels(), c.sample_format() == F32)
            };
            if best.as_ref().is_none_or(|b| score(&r) > score(b)) {
                best = Some(r);
            }
        }
        if let Some(b) = best {
            return Ok(b.with_sample_rate(RATE));
        }
    }
    if matches!(default.sample_format(), F32 | I16) {
        Ok(default)
    } else {
        Err(VoiceError::Audio(format!(
            "formato de saida nao suportado: {:?}",
            default.sample_format()
        )))
    }
}

fn open_cpal(wanted: Option<&str>) -> Result<Speaker, VoiceError> {
    let host = cpal::default_host();
    let device = pick_output(&host, wanted).ok_or(VoiceError::NoOutput)?;
    let supported = output_config(&device)?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.config();
    let rate = config.sample_rate;
    let channels = usize::from(config.channels.max(1));
    // 200 ms de folga; o laco mantem so `AHEAD_MS` (ou dois pedidos da placa).
    let (ring, cons) = HeapRb::<f32>::new((rate as usize * channels / 5).max(4096)).split();
    let device_latency_ms = Arc::new(AtomicU32::new(0));
    let last_request = Arc::new(AtomicUsize::new(0));
    let stream = match format {
        cpal::SampleFormat::F32 => build_output::<f32>(
            &device,
            config,
            cons,
            Arc::clone(&device_latency_ms),
            Arc::clone(&last_request),
        ),
        cpal::SampleFormat::I16 => build_output::<i16>(
            &device,
            config,
            cons,
            Arc::clone(&device_latency_ms),
            Arc::clone(&last_request),
        ),
        other => {
            return Err(VoiceError::Audio(format!(
                "formato de saida nao suportado: {other:?}"
            )))
        }
    }
    .map_err(|e| VoiceError::Audio(format!("saida: {:?}", e.kind())))?;
    stream
        .play()
        .map_err(|e| VoiceError::Audio(format!("saida: {:?}", e.kind())))?;
    log::info!("voice.output_open rate={rate} channels={channels}");
    Ok(Speaker {
        ring,
        rate,
        channels,
        device_latency_ms,
        last_request,
        resampler: (rate != RATE).then(audio_desktop::Resampler::default),
        scratch: Vec::with_capacity(4096),
        frames: Vec::with_capacity(FRAME),
        resampled: Vec::with_capacity(FRAME * 4),
        _stream: stream,
    })
}

fn build_output<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut cons: ringbuf::HeapCons<f32>,
    latency_ms: Arc<AtomicU32>,
    last_request: Arc<AtomicUsize>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let mut scratch: Vec<f32> = Vec::with_capacity(16_384);
    device.build_output_stream(
        config,
        move |data: &mut [T], info: &cpal::OutputCallbackInfo| {
            let ts = info.timestamp();
            if let Some(d) = ts.playback.checked_duration_since(ts.callback) {
                latency_ms.store(d.as_millis() as u32, Ordering::Relaxed);
            }
            last_request.store(data.len(), Ordering::Relaxed);
            if scratch.len() < data.len() {
                scratch.resize(data.len(), 0.0);
            }
            let got = cons.pop_slice(&mut scratch[..data.len()]);
            for (out, &v) in data.iter_mut().zip(&scratch[..got]) {
                *out = T::from_sample(v);
            }
            for out in &mut data[got..] {
                *out = T::from_sample(0.0f32);
            }
        },
        |err| log::warn!("voice.output_error kind={:?}", err.kind()),
        None,
    )
}

fn run(mut output: Output, mut parts: PlayoutParts, stop: Receiver<()>) {
    // Acorda a cada `POLL`; um pedido de parada (ou o canal fechado) encerra.
    while let Err(RecvTimeoutError::Timeout) = stop.recv_timeout(POLL) {
        match &mut output {
            Output::Cpal(speaker) => {
                let per_ms = speaker.rate as usize * speaker.channels / 1000;
                let target =
                    (AHEAD_MS * per_ms).max(2 * speaker.last_request.load(Ordering::Relaxed));
                while speaker.ring.occupied_len() < target {
                    let frame = next_frame(&mut parts);
                    speaker.push(&frame);
                }
                let ahead_ms = speaker.ring.occupied_len() / per_ms.max(1);
                let device_ms = speaker.device_latency_ms.load(Ordering::Relaxed) as usize;
                parts
                    .latency_ms
                    .store((ahead_ms + device_ms) as u32, Ordering::Relaxed);
            }
            #[cfg(feature = "test-io")]
            Output::Test(test) => {
                parts
                    .latency_ms
                    .store(test.sink.latency_ms, Ordering::Relaxed);
                // O destino de teste "toca" em tempo real: um quadro a cada 10 ms.
                let due = test.started.elapsed().as_millis() as u64 / 10;
                if due > test.played + 50 {
                    test.played = due - 1;
                }
                while test.played < due {
                    let frame = next_frame(&mut parts);
                    test.sink.play(&frame);
                    test.played += 1;
                }
            }
        }
    }
}

fn next_frame(parts: &mut PlayoutParts) -> [i16; FRAME] {
    let frame = parts.mixer.lock().unwrap_or_else(|p| p.into_inner()).mix();
    // Sem leitor (captura parada) o anel enche e o resto e descartado.
    parts.voice_ref.push_slice(&frame);
    frame
}

impl Speaker {
    fn push(&mut self, frame: &[i16; FRAME]) {
        self.scratch.clear();
        match self.resampler.as_mut() {
            None => {
                for &s in frame {
                    let v = f32::from(s) / 32768.0;
                    for _ in 0..self.channels {
                        self.scratch.push(v);
                    }
                }
            }
            Some(resampler) => {
                self.frames.clear();
                self.frames.extend(frame.iter().map(|&s| {
                    let v = f32::from(s) / 32768.0;
                    [v, v]
                }));
                self.resampled.clear();
                resampler.process(
                    &self.frames,
                    f64::from(self.rate) / f64::from(RATE),
                    &mut self.resampled,
                );
                for pair in self.resampled.chunks_exact(2) {
                    for _ in 0..self.channels {
                        self.scratch.push(pair[0]);
                    }
                }
            }
        }
        self.ring.push_slice(&self.scratch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_waits_for_20ms_before_playing() {
        let mut m = Mixer::new();
        m.push_track("a", &[100; FRAME]);
        assert_eq!(m.mix(), [0; FRAME]);
        m.push_track("a", &[100; FRAME]);
        assert_eq!(m.mix(), [100; FRAME]);
        assert_eq!(m.mix(), [100; FRAME]);
        // Faltou audio: o quadro sai mudo e a faixa volta a esperar 20 ms.
        assert_eq!(m.mix(), [0; FRAME]);
        m.push_track("a", &[5; FRAME]);
        assert_eq!(m.mix(), [0; FRAME]);
        m.push_track("a", &[5; FRAME]);
        assert_eq!(m.mix(), [5; FRAME]);
    }

    #[test]
    fn tracks_and_cues_are_summed_with_saturation() {
        let mut m = Mixer::new();
        m.push_track("a", &[30_000; 2 * FRAME]);
        m.push_track("b", &[10_000; 2 * FRAME]);
        m.push_cue(&[-5; 10]);
        let f = m.mix();
        assert_eq!(f[0], i16::MAX);
        m.remove_track("a");
        let f = m.mix();
        assert!(f.iter().all(|&s| s == 10_000));
    }

    #[test]
    fn a_track_never_holds_more_than_200ms() {
        let mut m = Mixer::new();
        let input: Vec<i16> = (0..MAX_TRACK + FRAME).map(|i| (i % 1000) as i16).collect();
        m.push_track("a", &input);
        let f = m.mix();
        assert_eq!(f[0], input[FRAME]);
    }
}
