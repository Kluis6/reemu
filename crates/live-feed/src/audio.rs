//! Som do jogo: um anel pequeno e a conversão para blocos fixos de 48 kHz.
//!
//! A thread de áudio do emulador entrega amostras em qualquer taxa e em rajadas
//! irregulares; o escritor do som pede, a cada 20 ms, exatamente 960 quadros estéreo
//! em 48 kHz. O relógio do emulador e o de parede discordam por frações de por cento,
//! então a razão de conversão é corrigida pelo nível do anel, para mantê-lo perto de
//! 60 ms sem secar nem transbordar. Não há relógio nem thread aqui: quem chama marca
//! os 20 ms.
//!
//! A correção soma uma parte proporcional ao erro do nível e uma parte integral. Só
//! com a proporcional, o nível de repouso dependeria do desvio do relógio (uma fonte
//! 0,4% lenta repousa perto de 36 ms, onde um quadro atrasado já corta o som); a
//! integral acumula o desvio e devolve o nível aos 60 ms com qualquer desvio dentro
//! do limite de correção.
//!
//! Esse ajuste fino vai até 1%. Uma fonte que entrega uma taxa longe da declarada (um
//! core que declara 50 quadros por segundo e roda a 60 entrega 20% a mais) é seguida
//! pela taxa medida: o som conta o que o jogo entregou em janelas de 2 s (100 blocos), e
//! depois de três janelas seguidas, do mesmo lado, a mais de 1,5% da taxa nominal, a
//! nominal passa a ser a média delas. Uma média a mais de 25% da taxa declarada é avanço
//! rápido ou câmera lenta: não é adotada e zera a sequência. Uma janela em que o jogo
//! parou de entregar não vale: não conta, e só a segunda seguida zera a sequência (ver
//! `measure_rate`). A conversão e o nível do anel
//! contam o som na taxa nominal, que começa na declarada e volta a ela quando a
//! declarada muda.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

use audio_desktop::{RateControl, Resampler};

use crate::{
    AUDIO_CHUNK_FRAMES, AUDIO_RATE, RATE_CORRECTION_MAX, RATE_INTEGRAL_GAIN,
    RATE_NOMINAL_MAX_DEVIATION, RATE_SNAP_THRESHOLD, RATE_SNAP_WINDOWS, RATE_STALL_CHUNKS,
    RATE_WINDOW_CHUNKS, RING_CAPACITY_MS, RING_TARGET_MS,
};

/// Amostras intercaladas (dois canais) de um bloco de saída.
const CHUNK_SAMPLES: usize = AUDIO_CHUNK_FRAMES * 2;

/// Maior taxa declarada aceita. Acima disso a taxa não tem sentido, e aceitá-la faria
/// a thread de áudio reservar um anel do tamanho dela.
const MAX_DECLARED_RATE: u32 = 384_000;

/// Quadros que cabem em `ms` milissegundos na taxa `rate`.
fn frames_in(rate: u32, ms: u32) -> usize {
    (u64::from(rate) * u64::from(ms) / 1000) as usize
}

/// Quadros que cabem em `ms` milissegundos na taxa nominal `rate`, que pode não ser inteira.
fn nominal_frames(rate: f64, ms: u32) -> usize {
    (rate * f64::from(ms) / 1000.0) as usize
}

/// O anel dividido entre a thread de áudio e o escritor do som.
struct Ring {
    /// Quadros estéreo, do mais antigo ao mais novo.
    frames: VecDeque<[i16; 2]>,
    /// Taxa declarada no último `push`; zero antes do primeiro.
    rate: u32,
    /// `RING_CAPACITY_MS` na taxa declarada, em quadros (pelo menos um). É de propósito que
    /// não siga a taxa medida: com a nominal 20 a 25% acima da declarada, os 120 ms viram de
    /// 96 a 100 ms na nominal, e a folga acima do alvo de `RING_TARGET_MS` encolhe de 60 ms
    /// para 36 a 40 ms.
    capacity: usize,
    /// Quadros jogados fora por anel cheio ou troca de taxa.
    dropped: u64,
    /// Quadros entregues ao `push` desde o começo, tenham ficado no anel ou não: é o que o
    /// jogo de fato produz, e dele sai a taxa medida.
    delivered: u64,
}

/// Toma a trava do anel. Ninguém entra em pânico com ela tomada, mas uma trava
/// envenenada não pode calar o som: o anel continua válido.
fn lock(ring: &Mutex<Ring>) -> MutexGuard<'_, Ring> {
    ring.lock().unwrap_or_else(|p| p.into_inner())
}

/// Entrada do som do jogo. É o que o gancho chama. `Send + Sync`, clonável.
#[derive(Clone)]
pub struct AudioInput {
    ring: Arc<Mutex<Ring>>,
}

impl AudioInput {
    /// Amostras estéreo intercaladas na taxa `rate`. Nunca espera por E/S.
    pub fn push(&self, samples: &[i16], rate: u32) {
        let frames = samples.len() / 2;
        if rate == 0 || rate > MAX_DECLARED_RATE || frames == 0 {
            return;
        }
        let mut guard = lock(&self.ring);
        let ring = &mut *guard;
        ring.delivered += frames as u64;
        if ring.rate != rate {
            // O que havia era de outra taxa e não se mistura com o que chegou.
            ring.dropped += ring.frames.len() as u64;
            ring.frames.clear();
            ring.rate = rate;
            ring.capacity = frames_in(rate, RING_CAPACITY_MS).max(1);
            ring.frames.reserve(ring.capacity);
        }
        // Do que chegou, só os últimos `capacity` quadros podem ficar; para eles
        // caberem, saem os mais antigos do anel.
        let keep = frames.min(ring.capacity);
        let overflow = (ring.frames.len() + keep).saturating_sub(ring.capacity);
        ring.frames.drain(..overflow);
        ring.dropped += (overflow + frames - keep) as u64;
        let fresh = &samples[(frames - keep) * 2..frames * 2];
        ring.frames
            .extend(fresh.chunks_exact(2).map(|pair| [pair[0], pair[1]]));
    }
}

/// O que o som fez até agora, para o diagnóstico da transmissão.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioCounters {
    /// Quadros de silêncio entregues (anel vazio ou ainda enchendo).
    pub silence_frames: u64,
    /// Vezes em que o anel secou depois de já estar tocando.
    pub underruns: u64,
    /// Quadros jogados fora (anel cheio ou troca de taxa).
    pub dropped_frames: u64,
    /// Som guardado no anel agora, em milissegundos na taxa nominal (a que o jogo entrega).
    pub level_ms: u32,
}

/// Entrega blocos de exatamente 960 quadros estéreo em 48 kHz. Sem relógio: quem chama marca os 20 ms.
pub struct AudioPacer {
    ring: Arc<Mutex<Ring>>,
    /// Enchendo (`false`, o estado inicial) ou tocando (`true`).
    playing: bool,
    control: RateControl,
    resampler: Resampler,
    /// Quadros tirados do anel na passada corrente.
    taken: Vec<[i16; 2]>,
    /// Os mesmos quadros em `f32`, na escala de `i16`.
    converted: Vec<[f32; 2]>,
    /// Saída do conversor ainda não entregue, intercalada; o que passa de um bloco fica para o seguinte.
    pending: Vec<f32>,
    /// Parte integral da correção de ritmo: o desvio do relógio aprendido até aqui.
    integral: f32,
    /// Taxa declarada a que a parte integral e a taxa nominal se referem; zero antes de
    /// o primeiro bloco ver o anel com som.
    rate: u32,
    /// Taxa em que o anel e a conversão contam o som: a declarada, até o jogo entregar de
    /// forma sustentada outra taxa.
    nominal: f64,
    /// Blocos pedidos na janela de medida corrente.
    window_chunks: u32,
    /// `delivered` do anel no começo da janela corrente.
    window_start: u64,
    /// Janelas seguidas fora do limite do mesmo lado, e a soma das taxas medidas nelas.
    streak_len: u32,
    streak_above: bool,
    streak_sum: f64,
    /// `delivered` visto no bloco anterior, os blocos seguidos sem som novo até agora, e se
    /// a janela corrente teve `RATE_STALL_CHUNKS` deles (então não é uma medida).
    last_delivered: u64,
    stall_run: u32,
    window_stalled: bool,
    /// A janela fechada por último não valeu (ver `measure_rate`).
    prev_window_void: bool,
    silence_frames: u64,
    underruns: u64,
}

/// Cria a entrada e o ritmo do som, ligados pelo mesmo anel, vazio.
pub fn audio_pair() -> (AudioInput, AudioPacer) {
    let ring = Arc::new(Mutex::new(Ring {
        frames: VecDeque::new(),
        rate: 0,
        capacity: 1,
        dropped: 0,
        delivered: 0,
    }));
    let pacer = AudioPacer {
        ring: Arc::clone(&ring),
        playing: false,
        control: RateControl::new(RATE_CORRECTION_MAX, true),
        resampler: Resampler::default(),
        taken: Vec::new(),
        converted: Vec::new(),
        pending: Vec::with_capacity(CHUNK_SAMPLES * 2),
        integral: 0.0,
        rate: 0,
        nominal: 0.0,
        window_chunks: 0,
        window_start: 0,
        streak_len: 0,
        streak_above: false,
        streak_sum: 0.0,
        last_delivered: 0,
        stall_run: 0,
        window_stalled: false,
        prev_window_void: false,
        silence_frames: 0,
        underruns: 0,
    };
    (AudioInput { ring }, pacer)
}

impl AudioPacer {
    /// Preenche `out` com o próximo bloco de 20 ms.
    pub fn next_chunk(&mut self, out: &mut [i16; AUDIO_CHUNK_FRAMES * 2]) {
        self.measure_rate();
        if !self.playing {
            let ring = lock(&self.ring);
            let level = ring.frames.len();
            self.playing = level > 0 && level >= nominal_frames(self.nominal, RING_TARGET_MS);
            drop(ring);
            if !self.playing {
                out.fill(0);
                self.silence_frames += AUDIO_CHUNK_FRAMES as u64;
                return;
            }
        }
        // A parte integral anda uma vez por bloco, na primeira tomada.
        let mut first_take = true;
        while self.pending.len() < CHUNK_SAMPLES {
            let missing = (CHUNK_SAMPLES - self.pending.len()) / 2;
            let Some(ratio) = self.take(missing, first_take) else {
                break;
            };
            first_take = false;
            // Fora da trava: converter e reamostrar.
            self.converted.clear();
            self.converted.extend(
                self.taken
                    .iter()
                    .map(|&[l, r]| [f32::from(l), f32::from(r)]),
            );
            self.resampler
                .process(&self.converted, ratio, &mut self.pending);
        }
        let ready = self.pending.len().min(CHUNK_SAMPLES);
        for (dst, &src) in out.iter_mut().zip(&self.pending[..ready]) {
            *dst = saturate(src);
        }
        if ready == CHUNK_SAMPLES {
            self.pending.drain(..CHUNK_SAMPLES);
            return;
        }
        // O anel secou no meio do bloco: o resto é silêncio e o anel volta a encher. A
        // parte integral fica: o desvio do relógio não mudou.
        out[ready..].fill(0);
        self.silence_frames += ((CHUNK_SAMPLES - ready) / 2) as u64;
        self.underruns += 1;
        self.resampler = Resampler::default();
        self.pending.clear();
        self.playing = false;
    }

    /// O que o som fez até agora.
    pub fn counters(&self) -> AudioCounters {
        let level = self.level_frames();
        let dropped = lock(&self.ring).dropped;
        // Na taxa nominal, que o último bloco viu. Um `push` que troque a taxa declarada depois
        // dele faz `level_ms` dividir um nível da taxa nova pela nominal antiga até o bloco
        // seguinte (5292 quadros de 44100 Hz lidos a 32040 Hz dão 165 ms). É só diagnóstico.
        let level_ms = if self.nominal > 0.0 {
            (level as f64 * 1000.0 / self.nominal).min(f64::from(u32::MAX)) as u32
        } else {
            0
        };
        AudioCounters {
            silence_frames: self.silence_frames,
            underruns: self.underruns,
            dropped_frames: dropped,
            level_ms,
        }
    }

    /// Taxa em que o som trata o que o jogo entrega, em Hz.
    #[cfg(test)]
    pub(crate) fn nominal_rate(&self) -> f64 {
        self.nominal
    }

    /// A taxa declarada passou a ser `rate`: é outra fonte, e nem o desvio aprendido nem a
    /// taxa medida valem para ela. A janela de medida recomeça daqui.
    fn adopt_rate(&mut self, rate: u32, delivered: u64) {
        self.rate = rate;
        self.integral = 0.0;
        self.nominal = f64::from(rate);
        self.window_chunks = 0;
        self.window_start = delivered;
        self.streak_len = 0;
        self.last_delivered = delivered;
        self.stall_run = 0;
        self.window_stalled = false;
        self.prev_window_void = false;
    }

    /// Conta um bloco na janela de medida e, ao fechá-la, compara a taxa que o jogo entregou
    /// com a nominal. Só uma fonte que foge da nominal por janelas seguidas, do mesmo lado,
    /// e dentro do limite da declarada move a nominal: um escritor que se atrasa e recupera
    /// faz uma janela ler a mais e a seguinte a menos, e isso não move nada. Sem relógio: a
    /// janela são blocos pedidos, e o relógio de quem pede é a agenda. Uma janela em que a
    /// contagem entregue ficou parada `RATE_STALL_CHUNKS` blocos seguidos (pausa, estado
    /// carregado, escritor atrasado) não vale: não conta como medida. Uma janela que não vale,
    /// sozinha entre janelas que valem, não mexe na sequência, que segue na próxima que valer.
    /// A segunda janela que não vale seguida é pausa ou estado carregado, e zera a sequência,
    /// como uma janela que vale e está dentro da faixa ou do outro lado. Não é seguida, portanto,
    /// uma fonte fora da taxa cujas paradas deixam duas janelas seguidas sem valor (um
    /// engasgo com período menor que duas janelas).
    fn measure_rate(&mut self) {
        let (rate, delivered) = {
            let ring = lock(&self.ring);
            (ring.rate, ring.delivered)
        };
        if rate == 0 {
            return;
        }
        if rate != self.rate {
            self.adopt_rate(rate, delivered);
            return;
        }
        // Pausa, estado carregado ou escritor atrasado: o jogo (ou quem lê) parou, e o tempo
        // da agenda continua contando blocos. A janela que viu isso não mede a taxa do jogo.
        if delivered == self.last_delivered {
            self.stall_run += 1;
            if self.stall_run >= RATE_STALL_CHUNKS {
                self.window_stalled = true;
            }
        } else {
            self.stall_run = 0;
        }
        self.last_delivered = delivered;
        self.window_chunks += 1;
        if self.window_chunks < RATE_WINDOW_CHUNKS {
            return;
        }
        let window_secs =
            f64::from(RATE_WINDOW_CHUNKS) * AUDIO_CHUNK_FRAMES as f64 / f64::from(AUDIO_RATE);
        let measured = (delivered - self.window_start) as f64 / window_secs;
        self.window_chunks = 0;
        self.window_start = delivered;
        // Uma janela que não vale, sozinha entre janelas que valem, não conta e não mexe na
        // sequência; a segunda seguida é pausa ou estado carregado, e zera a sequência.
        if std::mem::take(&mut self.window_stalled) {
            if self.prev_window_void {
                self.streak_len = 0;
            }
            self.prev_window_void = true;
            return;
        }
        self.prev_window_void = false;

        let deviation = measured / self.nominal - 1.0;
        if deviation.abs() <= f64::from(RATE_SNAP_THRESHOLD) {
            self.streak_len = 0;
            return;
        }
        let above = deviation > 0.0;
        if self.streak_len > 0 && above != self.streak_above {
            self.streak_len = 0;
        }
        if self.streak_len == 0 {
            self.streak_above = above;
            self.streak_sum = 0.0;
        }
        self.streak_len += 1;
        self.streak_sum += measured;
        if self.streak_len < RATE_SNAP_WINDOWS {
            return;
        }
        let mean = self.streak_sum / f64::from(self.streak_len);
        self.streak_len = 0;
        let from_declared = mean / f64::from(self.rate) - 1.0;
        if from_declared.abs() <= f64::from(RATE_NOMINAL_MAX_DEVIATION) {
            self.nominal = mean;
            self.integral = 0.0;
        }
    }

    /// Quadros guardados no anel agora, na taxa declarada.
    pub(crate) fn level_frames(&self) -> usize {
        lock(&self.ring).frames.len()
    }

    /// Tira do anel a entrada para `missing` quadros de saída, para `taken`, e devolve a
    /// razão de conversão a usar com ela. `None` com o anel vazio. Com `integrate`, a
    /// parte integral da correção dá o passo deste bloco.
    fn take(&mut self, missing: usize, integrate: bool) -> Option<f64> {
        // Uma segunda posse do anel, para a trava não emprestar `self` enquanto ele muda.
        let shared = Arc::clone(&self.ring);
        let mut guard = lock(&shared);
        let ring = &mut *guard;
        let level = ring.frames.len();
        if level == 0 || ring.rate == 0 {
            return None;
        }
        if ring.rate != self.rate {
            // Outra taxa declarada é outra fonte: o desvio aprendido não vale para ela.
            self.adopt_rate(ring.rate, ring.delivered);
        }
        // Anel acima do alvo (metade da capacidade na taxa nominal): correção negativa, cada
        // quadro de saída consome mais entrada. Com a nominal igual à declarada, a capacidade
        // do anel e a de referência são a mesma.
        let fill = level as f32 / nominal_frames(self.nominal, RING_CAPACITY_MS) as f32;
        let proportional = self.control.factor(fill) - 1.0;
        if integrate {
            self.integral = (self.integral + RATE_INTEGRAL_GAIN * (0.5 - fill))
                .clamp(-RATE_CORRECTION_MAX, RATE_CORRECTION_MAX);
        }
        let correction =
            (proportional + self.integral).clamp(-RATE_CORRECTION_MAX, RATE_CORRECTION_MAX);
        let ratio = f64::from(AUDIO_RATE) / self.nominal * f64::from(1.0 + correction);
        // Duas a mais cobrem o quadro que o conversor segura para interpolar.
        let wanted = (missing as f64 / ratio).ceil() as usize + 2;
        self.taken.clear();
        self.taken.extend(ring.frames.drain(..wanted.min(level)));
        Some(ratio)
    }
}

/// Volta para `i16`, arredondando e saturando nos extremos.
fn saturate(sample: f32) -> i16 {
    sample
        .round()
        .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHUNK: usize = AUDIO_CHUNK_FRAMES * 2;

    /// `frames` quadros estéreo com o mesmo valor nos dois canais.
    fn constant(frames: usize, value: i16) -> Vec<i16> {
        vec![value; frames * 2]
    }

    #[test]
    fn empty_ring_is_silence() {
        let (_input, mut pacer) = audio_pair();
        let mut out = [1i16; CHUNK];
        pacer.next_chunk(&mut out);
        assert!(out.iter().all(|&s| s == 0));
        let c = pacer.counters();
        assert_eq!(c.silence_frames, 960);
        assert_eq!(c.underruns, 0);
    }

    #[test]
    fn waits_for_the_target_level() {
        let (input, mut pacer) = audio_pair();
        let mut out = [1i16; CHUNK];
        input.push(&constant(1440, 1000), 48_000);
        pacer.next_chunk(&mut out);
        assert!(out.iter().all(|&s| s == 0), "30 ms ainda é enchimento");
        input.push(&constant(1920, 1000), 48_000);
        pacer.next_chunk(&mut out);
        let off = out.iter().find(|s| !(999..=1001).contains(*s));
        assert_eq!(off, None, "com 70 ms o bloco toca o que chegou");
    }

    #[test]
    fn full_ring_drops_the_oldest() {
        let (input, mut pacer) = audio_pair();
        let samples: Vec<i16> = (0..9600i16).flat_map(|i| [i, i]).collect();
        input.push(&samples, 48_000);
        assert_eq!(pacer.counters().dropped_frames, 3840);
        let mut out = [0i16; CHUNK];
        pacer.next_chunk(&mut out);
        assert!(
            (3839..=3841).contains(&out[0]),
            "primeira amostra {}",
            out[0]
        );
    }

    #[test]
    fn bad_input_is_ignored() {
        let (input, pacer) = audio_pair();
        input.push(&[1, 2, 3], 48_000);
        assert_eq!(pacer.level_frames(), 1);
        let before = pacer.counters();
        input.push(&[5, 6], 0);
        input.push(&[5, 6], 384_001);
        input.push(&[5, 6], u32::MAX);
        input.push(&[], 48_000);
        assert_eq!(pacer.level_frames(), 1);
        assert_eq!(pacer.counters(), before);
        // 384 kHz ainda vale: a taxa nova descarta o quadro antigo e guarda o que chegou.
        input.push(&[5, 6], 384_000);
        assert_eq!(pacer.level_frames(), 1);
        assert_eq!(pacer.counters().dropped_frames, before.dropped_frames + 1);
    }

    #[test]
    fn rate_change_restarts_the_ring() {
        let (input, pacer) = audio_pair();
        input.push(&constant(4800, 7), 48_000);
        input.push(&constant(441, 7), 44_100);
        assert_eq!(pacer.level_frames(), 441);
        assert_eq!(pacer.counters().dropped_frames, 4800);
    }

    #[test]
    fn halves_cross_threads() {
        fn shared<T: Send + Sync + Clone>() {}
        fn moved<T: Send>() {}
        shared::<AudioInput>();
        moved::<AudioPacer>();
    }

    /// Relógio simulado em microssegundos, a partir de zero: um `push` a cada 16_667 µs,
    /// um bloco a cada 20_000 µs, e o `push` vem antes quando os dois caem no mesmo instante.
    struct Sim {
        input: AudioInput,
        pacer: AudioPacer,
        /// Recebe os mesmos `push` que `input`, para comparar com outro ritmo.
        mirror: Option<AudioInput>,
        /// Um `push` segurado: o índice dele e o instante em que chega de fato.
        late: Option<(u64, u64)>,
        pushes: u64,
        chunks: u64,
        samples: Vec<i16>,
        out: [i16; CHUNK],
        /// Nível lido logo antes do último bloco, em milissegundos na taxa nominal.
        before_take_ms: f64,
    }

    impl Sim {
        fn new() -> Self {
            let (input, pacer) = audio_pair();
            Self {
                input,
                pacer,
                mirror: None,
                late: None,
                pushes: 0,
                chunks: 0,
                samples: Vec::new(),
                out: [0; CHUNK],
                before_take_ms: 0.0,
            }
        }

        /// Faz os `push` devidos até o instante do próximo bloco e pede o bloco. A fonte
        /// declara `nominal` Hz e entrega de fato `nominal × factor` quadros por segundo.
        fn step(&mut self, nominal: u32, factor: f64) -> AudioCounters {
            let now = self.chunks * 20_000;
            let r = f64::from(nominal) * factor;
            loop {
                let regular = self.pushes * 16_667;
                match self.late {
                    Some((index, at)) if at <= now && at < regular => {
                        self.push(index, r, nominal);
                        self.late = None;
                    }
                    _ if regular <= now => {
                        if self.late.map(|(index, _)| index) != Some(self.pushes) {
                            self.push(self.pushes, r, nominal);
                        }
                        self.pushes += 1;
                    }
                    _ => break,
                }
            }
            self.chunk(nominal)
        }

        /// Um `push` de `frames` quadros a 48 000 Hz; zero não entrega nada.
        fn deliver(&mut self, frames: usize) {
            self.samples.clear();
            self.samples.resize(frames * 2, 1000);
            self.input.push(&self.samples, 48_000);
        }

        /// Como `step`, a 48 000 Hz declarados, mas o `push` de índice `k` leva
        /// `800 × shape(k)` quadros: 1,0 é a fonte honesta, 0,0 uma falha de entrega.
        fn step_shaped(&mut self, shape: &dyn Fn(u64) -> f64) -> AudioCounters {
            let now = self.chunks * 20_000;
            while self.pushes * 16_667 <= now {
                self.deliver((800.0 * shape(self.pushes)).round() as usize);
                self.pushes += 1;
            }
            self.chunk(48_000)
        }

        /// Um bloco sem `push` nenhum: a fonte parou.
        fn starve(&mut self, nominal: u32) -> AudioCounters {
            let now = self.chunks * 20_000;
            while self.pushes * 16_667 <= now {
                self.pushes += 1;
            }
            self.chunk(nominal)
        }

        /// O `push` de índice `k`, com `floor((k + 1) × r / 60) - floor(k × r / 60)` quadros.
        fn push(&mut self, k: u64, r: f64, nominal: u32) {
            let k = k as f64;
            let frames = ((k + 1.0) * r / 60.0).floor() - (k * r / 60.0).floor();
            self.samples.clear();
            self.samples.resize(frames as usize * 2, 1000);
            self.input.push(&self.samples, nominal);
            if let Some(mirror) = &self.mirror {
                mirror.push(&self.samples, nominal);
            }
        }

        fn chunk(&mut self, nominal: u32) -> AudioCounters {
            self.before_take_ms = self.pacer.level_frames() as f64 * 1000.0 / f64::from(nominal);
            self.pacer.next_chunk(&mut self.out);
            self.chunks += 1;
            self.pacer.counters()
        }
    }

    /// Média de `window` leituras seguidas.
    fn mean(window: &[f64]) -> f64 {
        window.iter().sum::<f64>() / window.len() as f64
    }

    /// Quantos blocos até a média de 250 leituras antes da tomada entrar em 55 a 65 ms e
    /// não sair mais até o fim da série. `None` se ela termina fora da faixa.
    fn settling_chunks(levels: &[f64]) -> Option<usize> {
        const WINDOW: usize = 250;
        let inside = |end: usize| (55.0..=65.0).contains(&mean(&levels[end - WINDOW..end]));
        let last = levels.len();
        if last < WINDOW || !inside(last) {
            return None;
        }
        let mut end = last;
        while end > WINDOW && inside(end - 1) {
            end -= 1;
        }
        Some(end)
    }

    #[test]
    fn slow_and_fast_sources_last_a_minute() {
        for factor in [0.996, 1.004] {
            let mut sim = Sim::new();
            let mut settled = AudioCounters::default();
            let mut lowest = u32::MAX;
            let mut highest = 0;
            let mut first_underrun = None;
            for chunk in 0..3050 {
                let c = sim.step(44_100, factor);
                lowest = lowest.min(c.level_ms);
                highest = highest.max(c.level_ms);
                if c.underruns > 0 && first_underrun.is_none() {
                    first_underrun = Some(chunk);
                }
                if chunk == 49 {
                    settled = c;
                }
            }
            let end = sim.pacer.counters();
            let seen = format!(
                "fator {factor}: nível de {lowest} a {highest} ms, \
                 primeiro underrun no bloco {first_underrun:?}, {end:?}"
            );
            assert_eq!(end.underruns, 0, "{seen}");
            assert_eq!(end.dropped_frames, 0, "{seen}");
            assert_eq!(end.silence_frames, settled.silence_frames, "{seen}");
            assert!(lowest >= 1 && highest <= 119, "{seen}");
        }
    }

    /// Roda `chunks` blocos de uma fonte que declara `nominal` Hz e entrega `nominal × factor`,
    /// devolvendo os contadores de cada bloco.
    fn run(sim: &mut Sim, nominal: u32, factor: f64, chunks: usize) -> Vec<AudioCounters> {
        (0..chunks).map(|_| sim.step(nominal, factor)).collect()
    }

    /// Roda `chunks` blocos de uma fonte de 48 000 Hz moldada por `shape` (ver `step_shaped`),
    /// devolvendo a taxa nominal vista depois de cada bloco.
    fn run_shaped(sim: &mut Sim, chunks: usize, shape: &dyn Fn(u64) -> f64) -> Vec<f64> {
        (0..chunks)
            .map(|_| {
                sim.step_shaped(shape);
                sim.pacer.nominal_rate()
            })
            .collect()
    }

    /// A nominal ficou na declarada em todos os blocos; a mensagem diz o desvio maior visto.
    fn assert_nominal_held(nominals: &[f64]) {
        let worst = nominals
            .iter()
            .map(|&n| (n - 48_000.0).abs())
            .fold(0.0, f64::max);
        assert_eq!(worst, 0.0, "a nominal chegou a {worst} Hz da declarada");
    }

    #[test]
    fn a_source_twenty_percent_fast_settles_without_drops() {
        let mut sim = Sim::new();
        let counters = run(&mut sim, 48_000, 1.2, 3000);
        let at_20s = counters[999];
        let end = counters[2999];
        let last_drop = (1..3000)
            .rev()
            .find(|&i| counters[i].dropped_frames != counters[i - 1].dropped_frames);
        let seen = format!(
            "aos 20 s {at_20s:?}, no fim {end:?}, nominal {}, ultimo descarte no bloco {last_drop:?}",
            sim.pacer.nominal_rate()
        );
        assert_eq!(at_20s.dropped_frames, end.dropped_frames, "{seen}");
        assert_eq!(at_20s.silence_frames, end.silence_frames, "{seen}");
        assert!((30..=90).contains(&end.level_ms), "{seen}");
        assert!(
            (57_000.0..=58_200.0).contains(&sim.pacer.nominal_rate()),
            "{seen}"
        );
    }

    #[test]
    fn a_source_twenty_percent_slow_settles_without_silence() {
        let mut sim = Sim::new();
        let mut tail = Vec::new();
        let mut counters = Vec::new();
        for chunk in 0..3000 {
            counters.push(sim.step(48_000, 0.8));
            if chunk >= 2500 {
                tail.push(sim.before_take_ms);
            }
        }
        let at_20s = counters[999];
        let end = counters[2999];
        let last_silence = (1..3000)
            .rev()
            .find(|&i| counters[i].silence_frames != counters[i - 1].silence_frames);
        let seen = format!(
            "aos 20 s {at_20s:?}, no fim {end:?}, nominal {}, ultimo silencio no bloco {last_silence:?}, \
             antes da tomada de {:.1} a {:.1} ms",
            sim.pacer.nominal_rate(),
            tail.iter().copied().fold(f64::MAX, f64::min),
            tail.iter().copied().fold(0.0, f64::max),
        );
        assert_eq!(at_20s.dropped_frames, end.dropped_frames, "{seen}");
        assert_eq!(at_20s.silence_frames, end.silence_frames, "{seen}");
        assert!((30..=90).contains(&end.level_ms), "{seen}");
        assert!(
            (38_000.0..=38_800.0).contains(&sim.pacer.nominal_rate()),
            "{seen}"
        );
    }

    #[test]
    fn a_source_at_the_declared_rate_never_moves_the_nominal() {
        let mut sim = Sim::new();
        for chunk in 0..3000 {
            sim.step(48_000, 1.0);
            assert_eq!(sim.pacer.nominal_rate(), 48_000.0, "bloco {chunk}");
        }
    }

    #[test]
    fn a_stalled_writer_does_not_move_the_nominal() {
        let mut sim = Sim::new();
        let mut nominals = run_shaped(&mut sim, 790, &|_| 1.0);
        // Quem pede os blocos trava por 400 ms (a fonte segue entregando) e recupera numa
        // rajada de 20 blocos que cruza a fronteira da janela de 800.
        let until = sim.chunks * 20_000 + 400_000;
        while sim.pushes * 16_667 <= until {
            sim.deliver(800);
            sim.pushes += 1;
        }
        for _ in 0..20 {
            sim.chunk(48_000);
            nominals.push(sim.pacer.nominal_rate());
        }
        nominals.extend(run_shaped(&mut sim, 500, &|_| 1.0));
        assert_nominal_held(&nominals);
    }

    #[test]
    fn windows_on_opposite_sides_do_not_move_the_nominal() {
        // Seis janelas de 2 s que alternam 10% a mais e 10% a menos, sem parar de entregar.
        let mut sim = Sim::new();
        let shape = |k: u64| {
            let window = k * 16_667 / 2_000_000;
            match window {
                0..=5 if window.is_multiple_of(2) => 1.1,
                0..=5 => 0.9,
                _ => 1.0,
            }
        };
        let nominals = run_shaped(&mut sim, 1000, &shape);
        assert_nominal_held(&nominals);
    }

    #[test]
    fn two_short_gaps_in_neighbouring_windows_do_not_move_the_nominal() {
        // Dois `push` a menos (50 ms entre os que chegam, abaixo da regra dos blocos parados),
        // duas vezes em cada uma de duas janelas vizinhas: cada janela lê 3,3% a menos.
        let mut sim = Sim::new();
        let gaps = [380, 420, 500, 540];
        let shape = |k: u64| {
            if gaps.iter().any(|&g| k == g || k == g + 1) {
                0.0
            } else {
                1.0
            }
        };
        let nominals = run_shaped(&mut sim, 1000, &shape);
        assert_nominal_held(&nominals);
    }

    #[test]
    fn a_pause_across_a_window_boundary_does_not_move_the_nominal() {
        // 400 ms sem som, metade em cada lado da fronteira dos 8 s: cada janela lê 10% a menos.
        let mut sim = Sim::new();
        let shape = |k: u64| if (468..492).contains(&k) { 0.0 } else { 1.0 };
        let mut nominals = Vec::new();
        let mut after_pause = AudioCounters::default();
        for chunk in 0..1000 {
            let c = sim.step_shaped(&shape);
            nominals.push(sim.pacer.nominal_rate());
            if chunk == 420 {
                after_pause = c;
            }
        }
        assert_nominal_held(&nominals);
        let end = sim.pacer.counters();
        assert_eq!(end.dropped_frames, after_pause.dropped_frames, "{end:?}");
    }

    #[test]
    fn long_gaps_in_three_windows_in_a_row_do_not_move_the_nominal() {
        // 300 ms sem som no meio de cada uma de três janelas seguidas: 15% a menos em cada.
        let mut sim = Sim::new();
        let shape = |k: u64| {
            if [411..429, 531..549, 651..669]
                .iter()
                .any(|r| r.contains(&k))
            {
                0.0
            } else {
                1.0
            }
        };
        let nominals = run_shaped(&mut sim, 1200, &shape);
        assert_nominal_held(&nominals);
    }

    #[test]
    fn an_off_rate_source_with_a_hitch_every_four_seconds_is_followed() {
        // 20% acima da declarada, e 4 `push` sem som (cerca de 70 ms) a cada 4 s: metade das
        // janelas de 2 s não vale, e as outras, sozinhas, têm de bastar para seguir a fonte.
        let mut sim = Sim::new();
        let shape = |k: u64| {
            if (120..124).contains(&(k % 240)) {
                0.0
            } else {
                1.2
            }
        };
        let mut adopted_at = None;
        let mut counters = Vec::new();
        for chunk in 0..1500 {
            counters.push(sim.step_shaped(&shape));
            let nominal = sim.pacer.nominal_rate();
            if adopted_at.is_none() && (57_000.0..=58_200.0).contains(&nominal) {
                adopted_at = Some(chunk);
            }
        }
        let seen = format!(
            "adotada no bloco {adopted_at:?}, nominal {}, aos 20 s {:?}, no fim {:?}",
            sim.pacer.nominal_rate(),
            counters[999],
            counters[1499]
        );
        let adopted = adopted_at.unwrap_or(usize::MAX);
        assert!(adopted <= 999, "{seen}");
        assert!(
            (57_000.0..=58_200.0).contains(&sim.pacer.nominal_rate()),
            "{seen}"
        );
        assert_eq!(
            counters[999].dropped_frames, counters[1499].dropped_frames,
            "{seen}"
        );
    }

    #[test]
    fn a_void_window_keeps_the_streak_and_a_clean_window_in_range_resets_it() {
        // Janelas de 2 s: 0 e 1 a 10% a mais; a janela 2 é o que muda entre os dois casos.
        let run_with = |middle: f64| {
            let mut sim = Sim::new();
            let shape = |k: u64| match k * 16_667 / 2_000_000 {
                2 => middle,
                3 => 1.1,
                0 | 1 => 1.1,
                _ => 1.0,
            };
            run_shaped(&mut sim, 440, &shape)
        };
        // Uma janela sem som nenhum não vale: a sequência de duas segue, e a quarta fecha a terceira.
        let void = run_with(0.0);
        let after = *void.last().expect("blocos");
        assert!(
            (52_000.0..=53_600.0).contains(&after),
            "a janela que não vale zerou a sequência: nominal {after}"
        );
        // Uma janela que vale e está na faixa zera a sequência.
        let clean = run_with(1.0);
        assert_nominal_held(&clean);
    }

    #[test]
    fn two_void_windows_in_a_row_reset_the_streak() {
        // Janelas de 2 s: 0 e 1 a 10% a mais, 2 e 3 sem som, e da 4 em diante a 10% a mais.
        let shape = |k: u64| match k * 16_667 / 2_000_000 {
            2 | 3 => 0.0,
            _ => 1.1,
        };
        let mut sim = Sim::new();
        // Até o fim da janela 5 só há duas janelas fora desde o reinício: nada se move.
        let early = run_shaped(&mut sim, 610, &shape);
        assert_nominal_held(&early);
        // A janela 6 completa três seguidas (4, 5 e 6) e a nominal vai até a medida.
        let late = run_shaped(&mut sim, 100, &shape);
        let after = *late.last().expect("blocos");
        assert!(
            (52_000.0..=53_600.0).contains(&after),
            "a sequência recomeçada não chegou a três: nominal {after}"
        );
    }

    #[test]
    fn a_pause_between_off_rate_windows_does_not_join_them() {
        // Duas janelas 10% acima (como um avanço rápido sobre a fronteira), uma pausa de 6 s e
        // uma janela 20% acima: a fonte é honesta e a média das três (13% acima) não vale.
        let shape = |k: u64| match k * 16_667 / 2_000_000 {
            0 | 1 => 1.1,
            2..=4 => 0.0,
            5 => 1.2,
            _ => 1.0,
        };
        let mut sim = Sim::new();
        let nominals = run_shaped(&mut sim, 640, &shape);
        assert_nominal_held(&nominals);
    }

    #[test]
    fn a_fast_forward_tap_does_not_move_the_nominal() {
        // O dobro por 400 ms sobre a fronteira dos 8 s: 10% a mais em cada janela.
        let mut sim = Sim::new();
        let shape = |k: u64| if (468..492).contains(&k) { 2.0 } else { 1.0 };
        let nominals = run_shaped(&mut sim, 1000, &shape);
        assert_nominal_held(&nominals);
    }

    #[test]
    fn a_source_twice_as_fast_keeps_the_nominal_and_drops() {
        let mut sim = Sim::new();
        let counters = run(&mut sim, 48_000, 2.0, 500);
        assert_eq!(sim.pacer.nominal_rate(), 48_000.0);
        assert!(counters[499].dropped_frames > counters[249].dropped_frames);
    }

    #[test]
    fn a_declared_rate_change_resets_the_nominal() {
        let mut sim = Sim::new();
        run(&mut sim, 44_100, 1.2, 450);
        assert!(
            sim.pacer.nominal_rate() > 50_000.0,
            "a fonte rápida moveu a nominal"
        );
        run(&mut sim, 32_040, 1.0, 3);
        assert_eq!(sim.pacer.nominal_rate(), 32_040.0);
    }

    #[test]
    fn declared_rate_change_keeps_the_output_whole() {
        let mut sim = Sim::new();
        let mut c = AudioCounters::default();
        for _ in 0..100 {
            c = sim.step(44_100, 1.0);
        }
        let before_switch = c;
        for _ in 0..100 {
            c = sim.step(32_040, 1.0);
        }
        let after_switch = c;
        assert!(
            after_switch.underruns - before_switch.underruns <= 1,
            "{before_switch:?} -> {after_switch:?}"
        );
        for _ in 0..200 {
            c = sim.step(32_040, 1.0);
        }
        assert_eq!(c.underruns, after_switch.underruns, "{c:?}");
        assert_eq!(c.dropped_frames, after_switch.dropped_frames, "{c:?}");
    }

    #[test]
    fn level_returns_to_the_target_under_drift() {
        for factor in [0.996, 1.004, 0.992, 1.008] {
            let mut sim = Sim::new();
            let mut tail = Vec::with_capacity(500);
            let mut first_underrun = None;
            for chunk in 0..6000 {
                let c = sim.step(44_100, factor);
                if c.underruns > 0 && first_underrun.is_none() {
                    first_underrun = Some(chunk);
                }
                if chunk >= 5500 {
                    tail.push(sim.before_take_ms);
                }
            }
            let end = sim.pacer.counters();
            let level = mean(&tail);
            let seen = format!(
                "fator {factor}: nível médio antes da tomada {level:.1} ms nos últimos 500 \
                 blocos, primeiro underrun no bloco {first_underrun:?}, {end:?}"
            );
            assert_eq!(end.underruns, 0, "{seen}");
            assert_eq!(end.dropped_frames, 0, "{seen}");
            assert!((55.0..=65.0).contains(&level), "{seen}");
        }
    }

    #[test]
    fn a_late_frame_does_not_cut_the_sound() {
        for factor in [0.996, 1.0, 1.004] {
            // Seis `push` seguidos cobrem todas as fases do ciclo de 100 ms (6 `push`, 5 blocos).
            for phase in 0..6 {
                let mut sim = Sim::new();
                for _ in 0..3000 {
                    sim.step(44_100, factor);
                }
                let index = sim.pushes + phase;
                sim.late = Some((index, index * 16_667 + 25_000));
                let held = sim.pacer.counters();
                for _ in 0..500 {
                    sim.step(44_100, factor);
                }
                let end = sim.pacer.counters();
                let seen =
                    format!("fator {factor}, push {index} 25 ms atrasado: {held:?} -> {end:?}");
                assert_eq!(sim.late, None, "{seen}");
                assert_eq!(end.underruns, held.underruns, "{seen}");
                assert_eq!(end.dropped_frames, held.dropped_frames, "{seen}");
            }
        }
    }

    #[test]
    fn integral_is_kept_across_an_underrun_and_reset_on_a_rate_change() {
        let mut sim = Sim::new();
        let mut levels = Vec::new();
        for _ in 0..3000 {
            sim.step(44_100, 0.996);
            levels.push(sim.before_take_ms);
        }
        let first = settling_chunks(&levels);
        assert!(
            first.is_some(),
            "não assentou em 3000 blocos: {:?}",
            sim.pacer.counters()
        );

        // A fonte para até o anel secar uma vez; depois volta no mesmo ritmo.
        let starved = sim.pacer.counters().underruns;
        for _ in 0..50 {
            if sim.starve(44_100).underruns > starved {
                break;
            }
        }
        assert_eq!(sim.pacer.counters().underruns, starved + 1);
        levels.clear();
        for _ in 0..2000 {
            sim.step(44_100, 0.996);
            levels.push(sim.before_take_ms);
        }
        let again = settling_chunks(&levels);
        assert!(
            again.is_some_and(|n| n <= 1000 && Some(n) < first),
            "assentou em {first:?} blocos no começo e em {again:?} depois do underrun"
        );

        // Seca de novo e volta declarando outra taxa: a parte integral recomeça do zero,
        // e o ritmo passa a se comportar igual a um novo que recebe os mesmos `push`.
        let starved = sim.pacer.counters().underruns;
        for _ in 0..50 {
            if sim.starve(44_100).underruns > starved {
                break;
            }
        }
        assert_eq!(sim.pacer.counters().underruns, starved + 1);
        let (mirror, mut fresh) = audio_pair();
        sim.mirror = Some(mirror);
        let mut fresh_out = [0i16; CHUNK];
        for chunk in 0..500 {
            sim.step(48_000, 0.996);
            fresh.next_chunk(&mut fresh_out);
            assert_eq!(
                sim.pacer.level_frames(),
                fresh.level_frames(),
                "bloco {chunk} depois da troca de taxa"
            );
            assert_eq!(sim.out, fresh_out, "bloco {chunk} depois da troca de taxa");
        }
    }
}
