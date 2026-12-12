//! `CpalAudioSink`: `domain::audio::AudioSink` via `cpal`, com resample
//! linear de razão dinâmica (Dynamic Rate Control). Construído e usado na
//! thread que dirige o core — a `cpal::Stream` é `!Send`.

use crate::rate_control::RateControl;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use domain::audio::{AudioConfig, AudioSink};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    #[error("nenhum dispositivo de saída de áudio")]
    NoDevice,
    #[error("formato de saída não suportado (esperado f32): {0:?}")]
    UnsupportedFormat(cpal::SampleFormat),
    #[error("cpal: {0}")]
    Cpal(String),
}

pub struct CpalAudioSink {
    stream: cpal::Stream,
    producer: HeapProd<f32>,
    clear_pending: Arc<AtomicBool>,
    capacity: usize,
    device_rate: u32,
    channels: usize,
    /// `playback - callback` do ultimo pedido da placa, escrito pelo callback.
    device_latency_ms: Arc<AtomicU32>,
    rate_control: RateControl,
    resampler: Resampler,
    scratch: Vec<f32>,
    /// Entrada convertida pra f32, reusada entre `push_samples` (era um
    /// `Vec` novo por frame).
    in_frames: Vec<[f32; 2]>,
    /// Estimador da taxa real de entrada (frames estéreo/s medidos pelo
    /// relógio). Cores mentem um pouco no `sample_rate` declarado
    /// (parallel_n64: diz 26807, entrega ~27244) — medir corrige o resto.
    in_rate: RateEstimator,
    /// DRC do `AudioConfig` — pra reconstruir ao trocar de dispositivo.
    drc_delta: f32,
    drc_enabled: bool,
    /// Diagnóstico (`REEMU_AUDIO_DEBUG=1`): amostras zeradas pelo callback do
    /// cpal por falta de dados (underrun), acumulado. `None` = debug desligado.
    diag: Option<AudioDiag>,
}

/// Contadores de diagnóstico do caminho de áudio. Ativado por `REEMU_AUDIO_DEBUG=1`.
struct AudioDiag {
    /// Amostras `f32` que o callback teve que zerar (underrun). Compartilhado
    /// com a closure do stream.
    starved: Arc<AtomicU64>,
    last_report: Instant,
    pushes: u64,
    in_frames: u64,
    out_frames: u64,
    dropped: u64,
    fill_min: f32,
    fill_max: f32,
    fill_sum: f64,
    fill_n: u64,
    last_rate: u32,
    last_factor: f32,
}

impl AudioDiag {
    fn new(starved: Arc<AtomicU64>) -> Self {
        Self {
            starved,
            last_report: Instant::now(),
            pushes: 0,
            in_frames: 0,
            out_frames: 0,
            dropped: 0,
            fill_min: 1.0,
            fill_max: 0.0,
            fill_sum: 0.0,
            fill_n: 0,
            last_rate: 0,
            last_factor: 1.0,
        }
    }
}

impl CpalAudioSink {
    /// Usa `config` (dispositivo por nome, delta do DRC). Cai pro dispositivo
    /// padrão se o salvo não existir (o caller avisa via toast).
    pub fn new(config: &AudioConfig) -> Result<Self, AudioError> {
        let host = cpal::default_host();
        let device =
            pick_device(&host, config.output_device_id.as_deref()).ok_or(AudioError::NoDevice)?;

        let supported = device
            .default_output_config()
            .map_err(|e| AudioError::Cpal(e.to_string()))?;
        if supported.sample_format() != cpal::SampleFormat::F32 {
            return Err(AudioError::UnsupportedFormat(supported.sample_format()));
        }
        let stream_config: cpal::StreamConfig = supported.config();
        let device_rate = stream_config.sample_rate;
        let channels = stream_config.channels.max(1) as usize;

        // ~250 ms de buffer.
        let capacity = (device_rate as usize * channels / 4).max(2048);
        let (producer, mut consumer): (HeapProd<f32>, HeapCons<f32>) =
            HeapRb::<f32>::new(capacity).split();

        let debug = std::env::var_os("REEMU_AUDIO_DEBUG").is_some();
        let starved = Arc::new(AtomicU64::new(0));
        let cb_starved = Arc::clone(&starved);
        let clear_pending = Arc::new(AtomicBool::new(false));
        let cb_clear = Arc::clone(&clear_pending);
        let device_latency_ms = Arc::new(AtomicU32::new(0));
        let cb_latency = Arc::clone(&device_latency_ms);

        let stream = device
            .build_output_stream(
                stream_config,
                move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                    let ts = info.timestamp();
                    if let Some(d) = ts.playback.checked_duration_since(ts.callback) {
                        cb_latency.store(d.as_millis() as u32, Ordering::Relaxed);
                    }
                    if cb_clear.swap(false, Ordering::Acquire) {
                        consumer.clear();
                    }
                    let got = consumer.pop_slice(data);
                    data[got..].fill(0.0); // underrun -> silêncio
                    if debug && got < data.len() {
                        cb_starved.fetch_add((data.len() - got) as u64, Ordering::Relaxed);
                    }
                },
                move |err| log::warn!("stream de áudio: {err}"),
                None,
            )
            .map_err(|e| AudioError::Cpal(e.to_string()))?;
        stream.play().map_err(|e| AudioError::Cpal(e.to_string()))?;

        if debug {
            log::info!(
                "áudio: device_rate={device_rate} Hz, {channels} canais, buffer {capacity} amostras (~{} ms)",
                capacity as u64 * 1000 / (device_rate as u64 * channels as u64).max(1)
            );
        }

        Ok(Self {
            stream,
            producer,
            clear_pending,
            capacity,
            device_rate,
            channels,
            device_latency_ms,
            rate_control: RateControl::new(config.rate_control_delta, config.rate_control_enabled),
            resampler: Resampler::default(),
            scratch: Vec::new(),
            in_frames: Vec::new(),
            in_rate: RateEstimator::new(),
            drc_delta: config.rate_control_delta,
            drc_enabled: config.rate_control_enabled,
            diag: debug.then(|| AudioDiag::new(starved)),
        })
    }

    fn fill(&self) -> f32 {
        self.producer.occupied_len() as f32 / self.capacity as f32
    }
}

/// Quanto falta para uma amostra entregue agora sair na caixa: a fila (amostras
/// intercaladas na taxa da placa) mais a latencia da propria placa.
fn output_latency_ms(queued: usize, channels: usize, device_rate: u32, device_ms: u32) -> u32 {
    let frames = (queued / channels.max(1)) as u64;
    let queued_ms = frames * 1000 / u64::from(device_rate.max(1));
    (queued_ms as u32).saturating_add(device_ms)
}

impl Drop for CpalAudioSink {
    fn drop(&mut self) {
        crate::tap::set_game_output_latency_ms(None);
    }
}

fn pick_device(host: &cpal::Host, wanted_id: Option<&str>) -> Option<cpal::Device> {
    if let Some(id) = wanted_id {
        if let Ok(mut it) = host.output_devices() {
            if let Some(d) = it.find(|d| d.id().ok().map(|i| i.to_string()).as_deref() == Some(id))
            {
                return Some(d);
            }
            log::warn!("dispositivo de áudio id={id} não encontrado — usando o padrão do sistema");
        }
    }
    host.default_output_device()
}

impl AudioSink for CpalAudioSink {
    fn push_samples(&mut self, samples: &[i16], core_sample_rate: u32) {
        if samples.is_empty() {
            return;
        }
        // Antes do gancho: a voz le a latencia ao consumir estas amostras.
        crate::tap::set_game_output_latency_ms(Some(output_latency_ms(
            self.producer.occupied_len(),
            self.channels,
            self.device_rate,
            self.device_latency_ms.load(Ordering::Relaxed),
        )));
        crate::tap::push_game_samples(samples, core_sample_rate);
        let mut in_frames = std::mem::take(&mut self.in_frames);
        in_frames.clear();
        in_frames.extend(
            samples
                .chunks_exact(2)
                .map(|c| [c[0] as f32 / 32768.0, c[1] as f32 / 32768.0]),
        );

        self.in_rate.anchor_to(core_sample_rate);
        self.in_rate.observe(in_frames.len());

        let fill = self.fill();
        let factor = self.rate_control.factor(fill) as f64;
        let ratio = (self.device_rate as f64 / self.in_rate.rate()) * factor;

        self.scratch.clear();
        self.resampler.process(&in_frames, ratio, &mut self.scratch);
        // push_slice descarta o que não couber (overrun -> o DRC corrige)
        let pushed = self.producer.push_slice(&self.scratch);

        if let Some(d) = self.diag.as_mut() {
            d.pushes += 1;
            d.in_frames += in_frames.len() as u64;
            d.out_frames += (self.scratch.len() / 2) as u64;
            d.dropped += ((self.scratch.len() - pushed) / 2) as u64;
            d.fill_min = d.fill_min.min(fill);
            d.fill_max = d.fill_max.max(fill);
            d.fill_sum += fill as f64;
            d.fill_n += 1;
            d.last_rate = core_sample_rate;
            d.last_factor = factor as f32;
            if d.last_report.elapsed().as_secs_f32() >= 1.0 {
                let starved = d.starved.swap(0, Ordering::Relaxed);
                let avg_fill = d.fill_sum / d.fill_n.max(1) as f64;
                log::info!(
                    "áudio 1s: core_rate={} rate_medido={:.0} factor={:.4} pushes={} \
                     fill[min {:.2} avg {:.2} max {:.2}] \
                     in={} out={} descartadas={} STARVED={} amostras{}",
                    d.last_rate,
                    self.in_rate.rate(),
                    d.last_factor,
                    d.pushes,
                    d.fill_min,
                    avg_fill,
                    d.fill_max,
                    d.in_frames,
                    d.out_frames,
                    d.dropped,
                    starved,
                    if starved > 0 { " ⚠️" } else { "" },
                );
                d.last_report = Instant::now();
                d.pushes = 0;
                d.in_frames = 0;
                d.out_frames = 0;
                d.dropped = 0;
                d.fill_min = 1.0;
                d.fill_max = 0.0;
                d.fill_sum = 0.0;
                d.fill_n = 0;
            }
        }
        self.in_frames = in_frames;
    }

    fn pause(&mut self) {
        let _ = self.stream.pause();
    }

    fn resume(&mut self) {
        let _ = self.stream.play();
    }

    fn clear(&mut self) {
        self.resampler.input.clear();
        self.resampler.pos = 0.0;
        self.clear_pending.store(true, Ordering::Release);
    }

    fn set_output_device(&mut self, device_id: Option<&str>) -> Result<(), String> {
        let cfg = AudioConfig {
            output_device_id: device_id.map(str::to_owned),
            rate_control_enabled: self.drc_enabled,
            rate_control_delta: self.drc_delta,
            ..AudioConfig::default()
        };
        match CpalAudioSink::new(&cfg) {
            Ok(fresh) => {
                *self = fresh;
                Ok(())
            }
            Err(e) => Err(e.to_string()),
        }
    }
}

/// Mede a taxa real de chegada do áudio (frames estéreo por segundo de relógio)
/// e a suaviza. Ancorada no `sample_rate` declarado pelo core: só corrige até
/// ±12% (uma hiccup no load não pode mandar a estimativa pro espaço).
struct RateEstimator {
    anchor: f64,
    est: f64,
    window_frames: f64,
    window_start: Instant,
    /// Janelas seguidas fora da faixa, no mesmo sentido (+1/-1 por janela).
    outlier_streak: i32,
}

/// Janela de medição fora de ±`BURST_TOL` da taxa declarada é rajada ou
/// trava do core (o flycast para de renderizar e depois manda de uma vez o
/// áudio atrasado — `shell/libretro/audiostream.cpp`), não desvio de
/// relógio: não entra na média. Mentira real de relógio é menor (parallel_n64
/// declara 26807 e entrega ~27244, 1,6%).
const BURST_TOL: f64 = 0.03;
/// ...a não ser que se sustente: tantas janelas (0,5 s cada) seguidas no
/// mesmo sentido = o core entrega mesmo nessa taxa.
const SUSTAINED_WINDOWS: i32 = 4;

impl RateEstimator {
    fn new() -> Self {
        Self {
            anchor: 0.0,
            est: 0.0,
            window_frames: 0.0,
            window_start: Instant::now(),
            outlier_streak: 0,
        }
    }

    /// (Re)ancora no rate declarado — chamado quando o core troca / muda o timing.
    fn anchor_to(&mut self, declared: u32) {
        let d = declared.max(1) as f64;
        if (d - self.anchor).abs() > 1.0 {
            self.anchor = d;
            self.est = d;
            self.window_frames = 0.0;
            self.window_start = Instant::now();
            self.outlier_streak = 0;
        }
    }

    fn observe(&mut self, frames: usize) {
        self.observe_at(frames, Instant::now());
    }

    fn observe_at(&mut self, frames: usize, now: Instant) {
        self.window_frames += frames as f64;
        let elapsed = now.duration_since(self.window_start).as_secs_f64();
        if elapsed >= 0.5 && self.window_frames > 0.0 {
            let inst = self.window_frames / elapsed;
            let dev = inst / self.anchor - 1.0;
            let accept = if dev.abs() <= BURST_TOL {
                self.outlier_streak = 0;
                true
            } else {
                let dir = if dev > 0.0 { 1 } else { -1 };
                self.outlier_streak = if self.outlier_streak.signum() == dir {
                    self.outlier_streak + dir
                } else {
                    dir
                };
                self.outlier_streak.abs() >= SUSTAINED_WINDOWS
            };
            if accept {
                self.est = self.est * 0.75 + inst * 0.25;
                let lo = self.anchor * 0.88;
                let hi = self.anchor * 1.12;
                self.est = self.est.clamp(lo, hi);
            }
            self.window_frames = 0.0;
            self.window_start = now;
        }
    }

    fn rate(&self) -> f64 {
        if self.est > 1000.0 {
            self.est
        } else {
            self.anchor.max(1.0)
        }
    }
}

/// Resample linear estéreo com razão variável, mantendo estado entre chamadas.
/// A transmissão ao vivo também o usa.
#[derive(Default)]
pub struct Resampler {
    input: Vec<[f32; 2]>,
    pos: f64,
}

impl Resampler {
    pub fn process(&mut self, new: &[[f32; 2]], ratio: f64, out: &mut Vec<f32>) {
        self.input.extend_from_slice(new);
        let step = 1.0 / ratio.max(1e-6);
        while self.pos + 1.0 < self.input.len() as f64 {
            let i = self.pos.floor() as usize;
            let frac = (self.pos - i as f64) as f32;
            let a = self.input[i];
            let b = self.input[i + 1];
            out.push(a[0] + (b[0] - a[0]) * frac);
            out.push(a[1] + (b[1] - a[1]) * frac);
            self.pos += step;
        }
        let consumed = (self.pos.floor() as usize).min(self.input.len());
        if consumed > 0 {
            self.input.drain(..consumed);
            self.pos -= consumed as f64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampler_upsamples_2x() {
        let mut r = Resampler::default();
        let input: Vec<[f32; 2]> = (0..10).map(|n| [n as f32, -(n as f32)]).collect();
        let mut out = Vec::new();
        // ratio 2.0 -> ~2 frames de saída por frame de entrada
        r.process(&input, 2.0, &mut out);
        let out_frames = out.len() / 2;
        assert!(
            (out_frames as i32 - 18).abs() <= 2,
            "esperava ~18 frames, veio {out_frames}"
        );
        // canais preservados (esquerda positiva, direita negativa)
        assert!(out[0] >= 0.0 && out[1] <= 0.0);
    }

    #[test]
    fn output_latency_counts_the_queue_and_the_device() {
        // 48 kHz estereo: 12.000 amostras na fila sao 6.000 quadros, 125 ms.
        assert_eq!(output_latency_ms(12_000, 2, 48_000, 10), 135);
        assert_eq!(output_latency_ms(0, 2, 44_100, 0), 0);
        assert_eq!(output_latency_ms(4_410, 1, 44_100, 5), 105);
        // Placa sem canais ou sem taxa (nunca deveria) nao divide por zero.
        let _ = output_latency_ms(100, 0, 0, 3);
    }

    #[test]
    fn resampler_keeps_state_across_calls() {
        let mut r = Resampler::default();
        let mut out = Vec::new();
        for _ in 0..5 {
            let chunk: Vec<[f32; 2]> = vec![[1.0, 1.0]; 4];
            r.process(&chunk, 1.0, &mut out);
        }
        // ratio 1.0, 20 frames de entrada -> ~19 de saída (perde ~1 de borda)
        let frames = out.len() / 2;
        assert!((17..=20).contains(&frames), "{frames}");
    }
}

#[cfg(test)]
mod rate_estimator_tests {
    use super::*;
    use std::time::Duration;

    /// 44100 Hz declarados, entrega fiel em quadros de 1/60 s — com uma
    /// rajada de 3× (core que travou e mandou o atrasado) no meio. A
    /// estimativa não pode se afastar da taxa real.
    #[test]
    fn a_burst_does_not_skew_the_rate() {
        let mut r = RateEstimator::new();
        r.anchor_to(44100);
        let t0 = r.window_start;
        let per_frame = 735; // 44100 / 60
                             // mede 1 s depois da rajada (quadros 240..250)
        for i in 1..=310u64 {
            let now = t0 + Duration::from_micros(i * 16_667);
            let frames = if (240..250).contains(&i) {
                per_frame * 3
            } else {
                per_frame
            };
            r.observe_at(frames, now);
        }
        let err = (r.rate() / 44100.0 - 1.0).abs();
        assert!(
            err < 0.005,
            "taxa estimada {:.0} ({:.2}% fora)",
            r.rate(),
            err * 100.0
        );
    }

    /// Desvio real e sustentado (core que mente 5% no sample rate) ainda é
    /// aprendido.
    #[test]
    fn a_sustained_offset_is_still_learned() {
        let mut r = RateEstimator::new();
        r.anchor_to(44100);
        let t0 = r.window_start;
        for i in 1..=900u64 {
            let now = t0 + Duration::from_micros(i * 16_667);
            r.observe_at(772, now); // ~46320 Hz, +5%
        }
        assert!(r.rate() > 45500.0, "não aprendeu o desvio: {:.0}", r.rate());
    }
}
