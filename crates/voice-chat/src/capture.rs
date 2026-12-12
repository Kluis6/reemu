//! Captura: microfone (ou fonte de teste) em quadros de 10 ms, referencia do
//! eco (som do jogo pelo gancho mais a voz que tocou), processamento de audio
//! e a fonte nativa do SDK.
//!
//! `cpal::Stream` nao e `Send` em todas as plataformas: a entrada vive inteira
//! na thread `reemu-voice-capture`, parada por canal, como `audio_desktop::mic`.
//! O callback do `cpal` e o gancho do jogo so copiam para aneis sem trava; o
//! trabalho pesado e desta thread.

use std::borrow::Cow;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::thread::JoinHandle;
use std::time::Duration;

use audio_desktop::tap::StreamAudioHook;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use livekit::webrtc::audio_frame::AudioFrame;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

use crate::apm::Apm;
use crate::engine::VoiceError;
use crate::frames::Framer;
use crate::reference::{Aligner, Reference};
use crate::resample::ToMono48k;
use crate::{FRAME, RATE};

const POLL: Duration = Duration::from_millis(5);
/// Som do jogo, estereo intercalado: ~340 ms a 96 kHz.
const GAME_RING: usize = 1 << 16;

pub(crate) enum InputSpec {
    /// Nome do `cpal` (o mesmo de `list_devices`); `None` e o microfone padrao.
    Cpal(Option<String>),
    #[cfg(feature = "test-io")]
    Test(crate::test_io::TestSource),
}

pub(crate) struct CaptureParts {
    pub(crate) source: NativeAudioSource,
    pub(crate) mic_on: Arc<AtomicBool>,
    /// O que a reproducao tocou, mono 48 kHz.
    pub(crate) voice_ref: HeapCons<i16>,
    /// O som do jogo, se o gancho foi ligado.
    pub(crate) game: Option<GameTap>,
    /// Latencia da reproducao, escrita pela thread de saida.
    pub(crate) out_latency_ms: Arc<AtomicU32>,
}

pub(crate) struct CaptureHandle {
    stop: SyncSender<()>,
    thread: Option<JoinHandle<()>>,
}

impl CaptureHandle {
    /// Para a thread e espera ela soltar o microfone.
    pub(crate) fn stop(mut self) {
        let _ = self.stop.try_send(());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for CaptureHandle {
    fn drop(&mut self) {
        let _ = self.stop.try_send(());
    }
}

/// Marca um dispositivo de teste como aberto enquanto vive.
#[cfg(feature = "test-io")]
pub(crate) struct OpenGuard(Arc<AtomicBool>);

#[cfg(feature = "test-io")]
impl OpenGuard {
    pub(crate) fn new(flag: Arc<AtomicBool>) -> Self {
        flag.store(true, Ordering::Release);
        Self(flag)
    }
}

#[cfg(feature = "test-io")]
impl Drop for OpenGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

// ---------------------------------------------------------------- gancho do jogo

/// Ponta da thread de captura do som do jogo.
pub(crate) struct GameTap {
    samples: HeapCons<i16>,
    rate: Arc<AtomicU32>,
}

struct HookState {
    samples: HeapProd<i16>,
    /// Amostra estereo solta no fim do ultimo pedaco (canal esquerdo).
    carry: Option<i16>,
}

impl HookState {
    /// So entram quadros estereo inteiros: um pedaco de tamanho impar deixa a
    /// ultima amostra para o proximo, e o que nao couber e descartado inteiro.
    /// Assim o anel nunca troca esquerda e direita.
    fn push(&mut self, mut samples: &[i16]) {
        if let Some(left) = self.carry.take() {
            let Some((&right, rest)) = samples.split_first() else {
                self.carry = Some(left);
                return;
            };
            if self.samples.vacant_len() >= 2 {
                self.samples.push_slice(&[left, right]);
            }
            samples = rest;
        }
        let whole = samples.len() & !1;
        let fit = whole.min(self.samples.vacant_len() & !1);
        self.samples.push_slice(&samples[..fit]);
        if samples.len() % 2 == 1 {
            self.carry = samples.last().copied();
        }
    }
}

/// O gancho para `audio_desktop::tap::set_voice_audio_hook` e a ponta que a
/// captura le. O gancho roda no caminho de audio do jogo: guarda a taxa, tenta
/// a trava (so ele a usa, nunca disputa) e copia para o anel, sem alocar.
pub(crate) fn game_tap() -> (StreamAudioHook, GameTap) {
    let (prod, cons) = HeapRb::<i16>::new(GAME_RING).split();
    let rate = Arc::new(AtomicU32::new(RATE));
    let state = Mutex::new(HookState {
        samples: prod,
        carry: None,
    });
    let hook_rate = Arc::clone(&rate);
    let hook: StreamAudioHook = Arc::new(move |samples: &[i16], core_rate: u32| {
        hook_rate.store(core_rate, Ordering::Relaxed);
        if let Ok(mut st) = state.try_lock() {
            st.push(samples);
        }
    });
    (
        hook,
        GameTap {
            samples: cons,
            rate,
        },
    )
}

impl GameTap {
    /// Tudo o que chegou, em mono 48 kHz, em `out` (limpo antes).
    fn drain(&mut self, raw: &mut [i16], resampler: &mut ToMono48k, out: &mut Vec<i16>) {
        out.clear();
        let rate = self.rate.load(Ordering::Relaxed);
        loop {
            let n = self.samples.occupied_len().min(raw.len()) & !1;
            if n == 0 {
                break;
            }
            let got = self.samples.pop_slice(&mut raw[..n]);
            resampler.push(&raw[..got], rate, out);
        }
    }
}

// ---------------------------------------------------------------- microfone

struct Mic {
    /// Mono na taxa do dispositivo.
    samples: HeapCons<i16>,
    rate: u32,
    /// `callback - capture` do ultimo callback.
    latency_ms: Arc<AtomicU32>,
    _keep: MicKeep,
}

enum MicKeep {
    Cpal(#[allow(dead_code)] cpal::Stream),
    #[cfg(feature = "test-io")]
    Test(#[allow(dead_code)] OpenGuard),
}

fn open(spec: InputSpec) -> Result<Mic, VoiceError> {
    match spec {
        InputSpec::Cpal(name) => open_cpal(name.as_deref()),
        #[cfg(feature = "test-io")]
        InputSpec::Test(source) => Ok(Mic {
            samples: source.samples,
            rate: RATE,
            latency_ms: Arc::new(AtomicU32::new(0)),
            _keep: MicKeep::Test(OpenGuard::new(source.open)),
        }),
    }
}

fn pick_input(host: &cpal::Host, wanted: Option<&str>) -> Option<cpal::Device> {
    if let Some(name) = wanted {
        if let Ok(mut devices) = host.input_devices() {
            if let Some(d) = devices.find(|d| d.to_string() == name) {
                return Some(d);
            }
        }
        log::warn!("voice.input_fallback: o microfone escolhido sumiu, usando o padrao");
    }
    host.default_input_device()
}

/// 48 kHz se o microfone aceitar (sem reamostrar), com o menor numero de
/// canais; senao a configuracao padrao.
fn input_config(device: &cpal::Device) -> Result<cpal::SupportedStreamConfig, VoiceError> {
    use cpal::SampleFormat::{F32, I16, U16};
    if let Ok(ranges) = device.supported_input_configs() {
        let mut best: Option<cpal::SupportedStreamConfigRange> = None;
        for r in ranges {
            let fits = matches!(r.sample_format(), F32 | I16 | U16)
                && r.min_sample_rate() <= RATE
                && r.max_sample_rate() >= RATE;
            if !fits {
                continue;
            }
            let score = |c: &cpal::SupportedStreamConfigRange| {
                (std::cmp::Reverse(c.channels()), c.sample_format() == F32)
            };
            if best.as_ref().is_none_or(|b| score(&r) > score(b)) {
                best = Some(r);
            }
        }
        if let Some(b) = best {
            return Ok(b.with_sample_rate(RATE));
        }
    }
    device
        .default_input_config()
        .map_err(|e| VoiceError::Audio(format!("microfone: {:?}", e.kind())))
}

fn open_cpal(wanted: Option<&str>) -> Result<Mic, VoiceError> {
    let host = cpal::default_host();
    let device = pick_input(&host, wanted).ok_or(VoiceError::NoInput)?;
    let supported = input_config(&device)?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.config();
    let rate = config.sample_rate.max(8_000);
    let channels = usize::from(config.channels.max(1));
    // Meio segundo de folga entre o callback e a thread.
    let (prod, cons) = HeapRb::<i16>::new((rate as usize / 2).max(8192)).split();
    let latency_ms = Arc::new(AtomicU32::new(0));
    let lat = Arc::clone(&latency_ms);
    let stream = match format {
        cpal::SampleFormat::F32 => build_input(&device, config, channels, prod, lat, |v: f32| {
            (v.clamp(-1.0, 1.0) * 32767.0) as i16
        }),
        cpal::SampleFormat::I16 => build_input(&device, config, channels, prod, lat, |v: i16| v),
        cpal::SampleFormat::U16 => build_input(&device, config, channels, prod, lat, |v: u16| {
            (i32::from(v) - 32768) as i16
        }),
        other => {
            return Err(VoiceError::Audio(format!(
                "formato de microfone nao suportado: {other:?}"
            )))
        }
    }
    .map_err(|e| VoiceError::Audio(format!("microfone: {:?}", e.kind())))?;
    stream
        .play()
        .map_err(|e| VoiceError::Audio(format!("microfone: {:?}", e.kind())))?;
    log::info!("voice.input_open rate={rate} channels={channels}");
    Ok(Mic {
        samples: cons,
        rate,
        latency_ms,
        _keep: MicKeep::Cpal(stream),
    })
}

fn build_input<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    channels: usize,
    mut prod: HeapProd<i16>,
    latency_ms: Arc<AtomicU32>,
    to_i16: fn(T) -> i16,
) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample + 'static,
{
    device.build_input_stream(
        config,
        move |data: &[T], info: &cpal::InputCallbackInfo| {
            let ts = info.timestamp();
            if let Some(d) = ts.callback.checked_duration_since(ts.capture) {
                latency_ms.store(d.as_millis() as u32, Ordering::Relaxed);
            }
            let mono = data.chunks(channels).map(|f| {
                let sum: i32 = f.iter().map(|&s| i32::from(to_i16(s))).sum();
                (sum / f.len() as i32) as i16
            });
            prod.push_iter(mono);
        },
        |err| log::warn!("voice.input_error kind={:?}", err.kind()),
        None,
    )
}

// ---------------------------------------------------------------- thread

pub(crate) fn start(spec: InputSpec, parts: CaptureParts) -> Result<CaptureHandle, VoiceError> {
    let (init_tx, init_rx) = mpsc::sync_channel::<Result<(), VoiceError>>(1);
    let (stop_tx, stop_rx) = mpsc::sync_channel::<()>(1);
    let thread = std::thread::Builder::new()
        .name("reemu-voice-capture".into())
        .spawn(move || {
            let mic = match open(spec) {
                Ok(m) => m,
                Err(e) => {
                    let _ = init_tx.send(Err(e));
                    return;
                }
            };
            let _ = init_tx.send(Ok(()));
            run(mic, parts, stop_rx);
        })
        .map_err(|e| VoiceError::Audio(format!("thread do microfone: {e}")))?;
    match init_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => Ok(CaptureHandle {
            stop: stop_tx,
            thread: Some(thread),
        }),
        Ok(Err(e)) => {
            let _ = thread.join();
            Err(e)
        }
        Err(_) => Err(VoiceError::Audio(
            "tempo esgotado ao abrir o microfone".into(),
        )),
    }
}

fn run(mut mic: Mic, mut parts: CaptureParts, stop: Receiver<()>) {
    let mut framer = Framer::new();
    let mut mic_resampler = (mic.rate != RATE).then(ToMono48k::new);
    let mut game_resampler = ToMono48k::new();
    let mut reference = Reference::new();
    let mut aligner = Aligner::new();
    let mut apm = Apm::new();
    let mut raw = vec![0i16; 4096];
    let mut stereo: Vec<i16> = Vec::with_capacity(8192);
    let mut mono48: Vec<i16> = Vec::with_capacity(8192);
    let mut frames: Vec<[i16; FRAME]> = Vec::with_capacity(8);
    let mut game_raw = vec![0i16; 8192];
    let mut game48: Vec<i16> = Vec::with_capacity(8192);
    let mut voice = vec![0i16; 4096];
    let mut apm_warned = false;
    let mut send_warned = false;
    // Acorda a cada `POLL`; um pedido de parada (ou o canal fechado) encerra.
    while let Err(RecvTimeoutError::Timeout) = stop.recv_timeout(POLL) {
        mono48.clear();
        loop {
            let n = mic.samples.pop_slice(&mut raw);
            if n == 0 {
                break;
            }
            match mic_resampler.as_mut() {
                None => mono48.extend_from_slice(&raw[..n]),
                Some(r) => {
                    stereo.clear();
                    stereo.extend(raw[..n].iter().flat_map(|&s| [s, s]));
                    r.push(&stereo, mic.rate, &mut mono48);
                }
            }
        }
        frames.clear();
        framer.push(&mono48, &mut frames);
        if frames.is_empty() {
            continue;
        }

        if let Some(game) = parts.game.as_mut() {
            game.drain(&mut game_raw, &mut game_resampler, &mut game48);
            reference.push_game(&game48);
        }
        loop {
            let n = parts.voice_ref.pop_slice(&mut voice);
            if n == 0 {
                break;
            }
            reference.push_voice(&voice[..n]);
        }

        // Jogo e voz levam tempos diferentes ate a caixa: o caminho mais longo
        // espera a diferenca na referencia, e os dois chegam ao APM com o
        // mesmo atraso ate o eco (o do caminho mais curto). Sem jogo tocando,
        // so a voz. Atraso do APM: esse caminho comum mais a latencia de
        // entrada; o AEC3 refina.
        let game_ms = parts
            .game
            .as_ref()
            .and_then(|_| audio_desktop::tap::game_output_latency_ms());
        let align = aligner.update(game_ms, parts.out_latency_ms.load(Ordering::Relaxed));
        reference.set_hold_ms(align.game_hold_ms as usize, align.voice_hold_ms as usize);
        let delay = align.common_ms + mic.latency_ms.load(Ordering::Relaxed);
        let mic_on = parts.mic_on.load(Ordering::Relaxed);
        for frame in frames.iter_mut() {
            let mut far = reference.pop_frame();
            if let Err(e) = apm.process(&mut far, frame, delay as i32) {
                if !apm_warned {
                    log::warn!("voice.apm_error {e}");
                    apm_warned = true;
                }
            }
            if !mic_on {
                *frame = [0; FRAME];
            }
            if let Err(e) = send(&parts.source, frame) {
                if !send_warned {
                    log::warn!("voice.capture_frame_error {e}");
                    send_warned = true;
                }
            }
        }
    }
}

/// Entrega um quadro a fonte do SDK. Com `queue_size_ms = 0` o SDK entrega
/// direto aos consumidores do WebRTC e o futuro termina na primeira consulta
/// (`libwebrtc` 0.5.0, `native/audio_source.rs`, "Fast path").
fn send(source: &NativeAudioSource, frame: &[i16; FRAME]) -> Result<(), String> {
    let audio = AudioFrame {
        data: Cow::Borrowed(frame),
        sample_rate: RATE,
        num_channels: 1,
        samples_per_channel: FRAME as u32,
    };
    let fut = source.capture_frame(&audio);
    let mut fut = std::pin::pin!(fut);
    let mut cx = Context::from_waker(Waker::noop());
    match fut.as_mut().poll(&mut cx) {
        Poll::Ready(r) => r.map_err(|e| e.message),
        Poll::Pending => Err("fonte com fila: o quadro ficou pendente".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain_all(tap: &mut GameTap, rate: u32) -> Vec<i16> {
        let mut out = Vec::new();
        let mut raw = vec![0i16; 64];
        let mut r = ToMono48k::new();
        tap.rate.store(rate, Ordering::Relaxed);
        tap.drain(&mut raw, &mut r, &mut out);
        out
    }

    #[test]
    fn odd_chunks_keep_left_and_right_in_place() {
        let (hook, mut tap) = game_tap();
        // Quadros (L, R) = (100, 300): media 200. Cortados no meio de um quadro.
        hook(&[100, 300, 100], 48_000);
        hook(&[300, 100, 300, 100], 48_000);
        hook(&[300], 48_000);
        let out = drain_all(&mut tap, 48_000);
        assert_eq!(out, vec![200, 200, 200, 200]);
    }

    #[test]
    fn a_full_ring_drops_whole_frames() {
        let (hook, mut tap) = game_tap();
        let big: Vec<i16> = [10i16, 30].repeat(GAME_RING);
        hook(&big, 48_000);
        hook(&[50, 70, 50], 48_000);
        let out = drain_all(&mut tap, 48_000);
        assert_eq!(out.len(), GAME_RING / 2);
        assert!(out.iter().all(|&s| s == 20));
        hook(&[70], 48_000);
        hook(&[90, 110], 48_000);
        // O quadro (50, 70) caiu com o anel cheio; o (50, 70) partido entra.
        assert_eq!(drain_all(&mut tap, 48_000), vec![60, 100]);
    }

    #[test]
    fn the_game_is_resampled_to_48k_mono() {
        let (hook, mut tap) = game_tap();
        let second: Vec<i16> = vec![1000; 2 * 32_000];
        for chunk in second.chunks(800) {
            hook(chunk, 32_000);
        }
        let out = drain_all(&mut tap, 32_000);
        assert!((out.len() as i64 - 48_000).abs() <= 2, "{}", out.len());
        assert!(out.iter().all(|&s| s == 1000));
    }
}
