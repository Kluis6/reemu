//! Costura de teste: fonte e destino de audio em memoria no lugar do `cpal`.
//!
//! So existe com a feature `test-io`, que o app nunca liga; os testes do
//! proprio crate a ligam pela dev-dependency de si mesmo no `Cargo.toml`. O
//! resto do caminho (quadros de 10 ms, referencia, APM, fonte do SDK, mistura
//! e referencia da voz recebida) e o mesmo do aplicativo.

use ringbuf::traits::{Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::RATE;

/// O que tocou fica guardado ate 30 s; o mais antigo sai primeiro.
const MAX_PLAYED: usize = 30 * RATE as usize;

/// Pontas que o motor consome (`VoiceSession::connect_test_io`).
pub struct TestIo {
    pub(crate) input: TestSource,
    pub(crate) output: TestSink,
    pub(crate) game_hook: bool,
}

pub(crate) struct TestSource {
    pub(crate) samples: HeapCons<i16>,
    pub(crate) open: Arc<AtomicBool>,
}

pub(crate) struct TestSink {
    pub(crate) played: Arc<Mutex<Vec<i16>>>,
    pub(crate) open: Arc<AtomicBool>,
    /// Latencia de saida que o destino declara ao motor (ver
    /// `TestIo::with_output_latency_ms`).
    pub(crate) latency_ms: u32,
}

impl TestIo {
    /// O destino declara ao motor que cada quadro sai na "caixa" `ms` depois
    /// de tocado, como a fila e a placa de uma saida de verdade. O teste que
    /// simula o eco da caixa atrasa o que tocou pelo mesmo tanto.
    pub fn with_output_latency_ms(mut self, ms: u32) -> Self {
        self.output.latency_ms = ms;
        self
    }
}

/// Faz o papel do sumidouro do jogo (`audio_desktop::CpalAudioSink`): declara
/// a latencia ate a caixa e entrega o lote estereo ao gancho, pela mesma API.
pub fn play_game(stereo: &[i16], core_rate: u32, latency_ms: u32) {
    audio_desktop::tap::set_game_output_latency_ms(Some(latency_ms));
    audio_desktop::tap::push_game_samples(stereo, core_rate);
}

/// O sumidouro do jogo deixou de existir.
pub fn stop_game() {
    audio_desktop::tap::set_game_output_latency_ms(None);
}

/// O "microfone": o teste empurra PCM mono 48 kHz no ritmo que quiser.
#[derive(Clone)]
pub struct TestInput {
    samples: Arc<Mutex<HeapProd<i16>>>,
    open: Arc<AtomicBool>,
}

impl TestInput {
    /// Devolve quantas amostras couberam (o resto e descartado, como num
    /// microfone cujo leitor atrasou).
    pub fn push(&self, mono_48k: &[i16]) -> usize {
        self.samples
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push_slice(mono_48k)
    }

    /// Verdadeiro entre o motor abrir a fonte e solta-la.
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }
}

/// A "caixa de som": guarda o PCM mono 48 kHz que o motor tocou.
#[derive(Clone)]
pub struct TestOutput {
    played: Arc<Mutex<Vec<i16>>>,
    open: Arc<AtomicBool>,
}

impl TestOutput {
    /// Tudo o que tocou desde a ultima chamada.
    pub fn take(&self) -> Vec<i16> {
        std::mem::take(&mut *self.played.lock().unwrap_or_else(|p| p.into_inner()))
    }

    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }
}

impl TestSink {
    pub(crate) fn play(&self, frame: &[i16]) {
        let mut played = self.played.lock().unwrap_or_else(|p| p.into_inner());
        played.extend_from_slice(frame);
        if played.len() > MAX_PLAYED {
            let excess = played.len() - MAX_PLAYED;
            played.drain(..excess);
        }
    }
}

/// Uma fonte e um destino novos. `game_hook` liga o gancho do som do jogo
/// (`audio_desktop::tap::set_voice_audio_hook`), que e global no processo: so
/// uma sessao por vez deve pedi-lo.
pub fn devices(game_hook: bool) -> (TestIo, TestInput, TestOutput) {
    let (prod, cons) = HeapRb::<i16>::new(RATE as usize).split();
    let in_open = Arc::new(AtomicBool::new(false));
    let played = Arc::new(Mutex::new(Vec::new()));
    let out_open = Arc::new(AtomicBool::new(false));
    (
        TestIo {
            input: TestSource {
                samples: cons,
                open: Arc::clone(&in_open),
            },
            output: TestSink {
                played: Arc::clone(&played),
                open: Arc::clone(&out_open),
                latency_ms: 0,
            },
            game_hook,
        },
        TestInput {
            samples: Arc::new(Mutex::new(prod)),
            open: in_open,
        },
        TestOutput {
            played,
            open: out_open,
        },
    )
}

fn noise(n: u64) -> f32 {
    let mut x = n.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 11) as f32 / (1u64 << 53) as f32 * 2.0 - 1.0
}

/// Musica sintetica de jogo, deterministica e funcao pura da amostra `n` a
/// 48 kHz (uma copia atrasada e exatamente a mesma musica): 120 bpm, baixo e
/// acorde em dente de serra, melodia em onda quadrada, bumbo, caixa e chimbal.
/// Pico perto de 0,8 da escala cheia. `n < 0` e silencio.
pub fn song(n: i64) -> f32 {
    if n < 0 {
        return 0.0;
    }
    let sr = RATE as f32;
    let tau = std::f32::consts::TAU;
    let beat = i64::from(RATE / 2);
    let eighth = beat / 2;
    let tb = (n % beat) as f32 / sr;
    let te = (n % eighth) as f32 / sr;
    let t = n as f32 / sr;
    const ROOTS: [f32; 4] = [110.0, 87.31, 130.81, 98.0];
    const MELODY: [f32; 8] = [4.0, 5.04, 6.0, 7.55, 6.0, 5.04, 4.49, 5.04];
    let root = ROOTS[((n / (beat * 4)) % 4) as usize];
    let saw = |f: f32, harmonics: u32| -> f32 {
        (1..=harmonics)
            .map(|h| (tau * f * h as f32 * t).sin() / h as f32)
            .sum()
    };
    let square = |f: f32, odd: u32| -> f32 {
        (0..odd)
            .map(|j| {
                let h = (2 * j + 1) as f32;
                (tau * f * h * t).sin() / h
            })
            .sum()
    };
    let bass = saw(root, 6) * 0.18 * (-tb * 2.0).exp();
    let pad = (saw(root * 2.0, 5) + saw(root * 2.52, 5) + saw(root * 3.0, 5)) * 0.05;
    let step = ((n / eighth) % 8) as usize;
    let lead = square(root * MELODY[step], 5) * 0.08 * (-te * 4.0).exp();
    let kick = (tau * (50.0 + 70.0 * (-tb * 30.0).exp()) * tb).sin() * 0.35 * (-tb * 12.0).exp();
    let snare = if (n / beat) % 2 == 1 {
        noise(n as u64) * 0.18 * (-tb * 15.0).exp()
    } else {
        0.0
    };
    let hat = (noise(n as u64) - noise(n as u64 + 1)) * 0.05 * (-te * 60.0).exp();
    0.8 * (bass + pad + lead + kick + snare + hat)
}

/// Fala sintetica, deterministica e funcao pura da amostra `n` a 48 kHz:
/// silabas de 180 ms com respiro, voz com altura fixa por silaba (118 a
/// 165 Hz) e harmonicos ate 4 kHz realcados perto de 700 e 1200 Hz, e chiado
/// de consoante numa silaba em tres. Pico abaixo de 1. `n < 0` e silencio.
pub fn talk(n: i64) -> f32 {
    if n < 0 {
        return 0.0;
    }
    let sr = RATE as f32;
    let tau = std::f32::consts::TAU;
    let syllable = i64::from(RATE) * 180 / 1000;
    let idx = n / syllable;
    let pos = (n % syllable) as f32 / syllable as f32;
    let env = if pos < 0.15 {
        pos / 0.15
    } else if pos < 0.75 {
        1.0
    } else if pos < 0.9 {
        (0.9 - pos) / 0.15
    } else {
        0.0
    };
    const PITCH: [f32; 7] = [120.0, 135.0, 150.0, 128.0, 165.0, 142.0, 118.0];
    let f0 = PITCH[(idx % 7) as usize];
    let t = (n % syllable) as f32 / sr;
    let formant = |f: f32| {
        1.0 + 2.0 * (-((f - 700.0) / 250.0).powi(2)).exp()
            + 1.5 * (-((f - 1200.0) / 300.0).powi(2)).exp()
    };
    let mut voiced = 0.0;
    let mut h = 1.0;
    while h * f0 < 4000.0 {
        voiced += (tau * f0 * h * t).sin() * formant(h * f0) / h;
        h += 1.0;
    }
    let hiss = if idx % 3 == 2 && pos < 0.3 {
        noise(n as u64) * 0.5
    } else {
        0.0
    };
    0.22 * env * (voiced * 0.5 + hiss)
}

/// Musica de chip no estilo do APU do NES, deterministica e funcao pura da
/// amostra `n` a 48 kHz: melodia em pulso de 25% de ciclo, arpejo em onda
/// quadrada (50%) e baixo em triangulo de 32 degraus, ondas cruas (com todos os
/// harmonicos, sem filtro), notas em colcheias a 150 bpm com um respiro no fim
/// de cada uma. Sem canal de ruido: o caso dificil e o tonal. Pico perto de
/// 0,8. `n < 0` e silencio.
pub fn chiptune(n: i64) -> f32 {
    if n < 0 {
        return 0.0;
    }
    let sr = f64::from(RATE);
    // 150 bpm: colcheia de 200 ms; acorde troca a cada compasso (8 colcheias).
    let step_len = (sr * 0.2) as i64;
    let step = n / step_len;
    let in_step = (n % step_len) as f64 / step_len as f64;
    let t = n as f64 / sr;
    let semis = |s: i32| 440.0 * 2f64.powf(f64::from(s) / 12.0);
    // Tonica de cada compasso em semitons a partir do La 440 (La, Fa, Do, Sol).
    const ROOTS: [i32; 4] = [0, -4, 3, -2];
    const LEAD: [i32; 16] = [
        12, 15, 19, 17, 15, 12, 10, 12, 19, 22, 24, 22, 19, 17, 15, 17,
    ];
    const ARP: [i32; 4] = [0, 4, 7, 12];
    let root = ROOTS[((step / 8) % 4) as usize];
    let phase = |f: f64| (t * f).fract();
    let pulse = |f: f64, duty: f64| if phase(f) < duty { 1.0 } else { -1.0 };
    let gate = if in_step < 0.85 { 1.0 } else { 0.0 };
    let lead = pulse(semis(root + LEAD[(step % 16) as usize]), 0.25) * 0.30 * gate;
    // Arpejo em semicolcheias (100 ms), uma oitava abaixo da melodia.
    let arp_note = ARP[((n / (step_len / 2)) % 4) as usize];
    let arp = pulse(semis(root + arp_note), 0.5) * 0.18;
    // Triangulo do NES: 32 degraus de 4 bits, sem envelope de volume.
    let tri_phase = phase(semis(root - 24));
    let level = (tri_phase * 32.0).floor();
    let tri_step = if level < 16.0 {
        15.0 - level
    } else {
        level - 16.0
    };
    let tri = (tri_step / 7.5 - 1.0) * 0.32;
    (0.8 * (lead + arp + tri)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn song_is_deterministic_and_within_full_scale() {
        let peak = (0..RATE as i64 * 4)
            .map(|n| song(n).abs())
            .fold(0.0f32, f32::max);
        assert!(peak > 0.3 && peak < 1.0, "pico {peak}");
        assert_eq!(song(12_345).to_bits(), song(12_345).to_bits());
        assert_eq!(song(-1), 0.0);
    }

    #[test]
    fn chiptune_is_deterministic_and_within_full_scale() {
        let peak = (0..RATE as i64 * 4)
            .map(|n| chiptune(n).abs())
            .fold(0.0f32, f32::max);
        assert!(peak > 0.3 && peak <= 0.8 + 1e-6, "pico {peak}");
        assert_eq!(chiptune(54_321).to_bits(), chiptune(54_321).to_bits());
        assert_eq!(chiptune(-1), 0.0);
    }

    #[test]
    fn talk_is_deterministic_and_within_full_scale() {
        let peak = (0..RATE as i64 * 4)
            .map(|n| talk(n).abs())
            .fold(0.0f32, f32::max);
        assert!(peak > 0.3 && peak < 1.0, "pico {peak}");
        assert_eq!(talk(23_456).to_bits(), talk(23_456).to_bits());
        assert_eq!(talk(-1), 0.0);
    }

    #[test]
    fn output_keeps_what_was_played_until_taken() {
        let (io, _input, output) = devices(false);
        io.output.play(&[1, 2, 3]);
        assert_eq!(output.take(), vec![1, 2, 3]);
        assert!(output.take().is_empty());
    }
}
