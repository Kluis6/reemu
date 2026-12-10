//! O alimentador: as threads que levam imagem e som ao FFmpeg no ritmo do relógio.
//!
//! O FFmpeg não tem relógio próprio para entradas cruas: ele anda no ritmo em que os
//! bytes chegam. Por isso quem marca o tempo é o alimentador. Medido no FFmpeg: ele lê um
//! quadro inteiro da imagem e só então conecta na porta do som; com uma entrada parada,
//! para de ler a outra; e um escritor que pula quadros desloca a imagem para sempre.
//!
//! Daí o desenho. Na partida a thread do vídeo escreve um quadro preto e espera, tirando da
//! torneira o que chega e guardando só o quadro mais novo; o instante em que o FFmpeg conecta
//! no som é o tempo zero dos dois relógios. Depois, a thread do vídeo escreve o quadro `k` em
//! `zero + k / fps` e a do som o bloco `j` em `zero + j × 20 ms`; quem se atrasa escreve em
//! seguida, sem pular nada. Um supervisor olha a cada 100 ms o
//! processo, o atraso de cada escritor (pelas posições que eles publicam, porque um escritor
//! preso numa escrita não consegue contar o próprio atraso), a marca de GPU e os erros de
//! escrita. Qualquer fim mata o processo (o que destrava uma escrita presa) e solta a
//! torneira, uma vez só, para a próxima transmissão poder começar.

use std::io::{self, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use log::{debug, info};

use crate::encoder::{check_codecs, spawn_encoder, Encoder, EncoderIo};
use crate::{
    audio_pair, AudioCounters, AudioInput, AudioPacer, CapturedFrame, FeedError, FeedParams,
    FrameTap, PacerCounters, VideoPacer, AUDIO_CHUNK_FRAMES, AUDIO_RATE, BACKLOG_LIMIT,
    ENCODER_START_DEADLINE, VIDEO_DELAY_SLOTS,
};

/// De quanto em quanto tempo o supervisor olha o processo e os escritores.
const SUPERVISOR_TICK: Duration = Duration::from_millis(100);
/// Intervalo padrão entre dois `Stats`.
const STATS_INTERVAL: Duration = Duration::from_secs(10);
/// Quanto tempo um erro de escrita espera o processo aparecer como encerrado. No Windows o
/// cano fecha durante o fim do processo, antes de o sistema registrar a saída; sem essa
/// espera um FFmpeg morrendo seria relatado como erro de E/S.
const EXIT_GRACE: Duration = Duration::from_millis(500);
/// Passo das esperas curtas por condição (conexão do som, saída do processo).
const POLL: Duration = Duration::from_millis(2);
/// Amostras intercaladas (dois canais) de um bloco de som.
const CHUNK_SAMPLES: usize = AUDIO_CHUNK_FRAMES * 2;
/// Bytes de um bloco de som em `s16le`.
const CHUNK_BYTES: usize = CHUNK_SAMPLES * 2;

/// Por que a transmissão acabou sem ninguém pedir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedEnd {
    /// O FFmpeg saiu, com este código (se o sistema deu um).
    EncoderExited(Option<i32>),
    /// O FFmpeg deixou de ler e um escritor ficou atrás da agenda além do limite.
    EncoderStalled,
    /// O jogo passou a desenhar pela placa de vídeo: a torneira ligou a marca e não copia mais
    /// quadros de CPU.
    GpuFrame,
    /// Uma escrita falhou com o FFmpeg ainda vivo.
    Io,
}

/// O que o alimentador fez até agora, para o diagnóstico da transmissão.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FeedStats {
    /// Quadros entregues ao FFmpeg, contando o quadro preto da partida.
    pub frames_out: u64,
    /// Intervalos sem imagem nova em que a saída anterior se repetiu.
    pub frames_repeated: u64,
    /// Intervalos em que dois quadros do jogo foram misturados.
    pub frames_blended: u64,
    /// Quadros do jogo recusados pelo encaixe (tamanho inválido).
    pub frames_refused: u64,
    /// Quadros do jogo que não couberam na torneira desde o início desta transmissão.
    pub frames_dropped: u64,
    /// Blocos de som de 20 ms entregues ao FFmpeg.
    pub chunks_out: u64,
    /// O que o som fez.
    pub sound: AudioCounters,
    /// Quanto o escritor mais atrasado está atrás da sua agenda.
    pub backlog_ms: u32,
}

/// O que o alimentador conta a quem o dirige.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedEvent {
    /// Diagnóstico periódico.
    Stats(FeedStats),
    /// A transmissão acabou. É o último evento; depois dele o canal fecha.
    Ended(FeedEnd),
}

/// Como iniciar o alimentador.
pub struct FeederConfig {
    /// O executável do FFmpeg.
    pub ffmpeg: PathBuf,
    /// Tamanho, ritmo e taxas da transmissão.
    pub params: FeedParams,
    /// Porta local para onde o FFmpeg manda o RTP do vídeo.
    pub video_rtp: u16,
    /// Porta local para onde o FFmpeg manda o RTP do som.
    pub audio_rtp: u16,
    /// Intervalo entre dois `Stats`.
    pub stats_interval: Duration,
}

impl FeederConfig {
    /// Os parâmetros recomendados e um `Stats` a cada 10 s.
    pub fn new(ffmpeg: PathBuf, video_rtp: u16, audio_rtp: u16) -> Self {
        Self {
            ffmpeg,
            params: FeedParams::recommended(),
            video_rtp,
            audio_rtp,
            stats_interval: STATS_INTERVAL,
        }
    }
}

/// Os prazos do alimentador. Os testes usam prazos curtos.
pub(crate) struct Timing {
    /// Quanto o FFmpeg tem para conectar na porta do som.
    pub start_deadline: Duration,
    /// Atraso de um escritor além do qual a transmissão acaba.
    pub backlog_limit: Duration,
    /// Intervalo entre dois `Stats`.
    pub stats_interval: Duration,
}

/// O jogo indo para o FFmpeg. `Send`; uma thread é dona dele.
pub struct Feeder {
    shared: Arc<Shared>,
    audio: AudioInput,
    events: Receiver<FeedEvent>,
    /// Soltar este lado acorda o supervisor para ele encerrar.
    wake: Option<Sender<()>>,
    threads: Vec<JoinHandle<()>>,
    /// O tempo zero dos dois relógios.
    zero: Instant,
}

impl Feeder {
    /// Confere os codecs, sobe o FFmpeg e começa a alimentá-lo. Só retorna depois que o
    /// FFmpeg abriu as duas entradas.
    ///
    /// A primeira partida confere os codecs (prazo de 5 s, mais 1 s de folga) antes da subida
    /// do codificador (prazo de 10 s): cerca de 16 s no pior caso. A conferência fica guardada
    /// depois do primeiro sucesso.
    pub fn start(config: FeederConfig, tap: &FrameTap) -> Result<Feeder, FeedError> {
        // Um jogo de placa de vídeo não é transmitido: nem chega a subir um FFmpeg.
        if tap.gpu_session() {
            return Err(FeedError::GpuSession);
        }
        let codecs = check_codecs(&config.ffmpeg)?;
        if !codecs.ok() {
            return Err(FeedError::MissingCodecs {
                libx264: codecs.libx264,
                libopus: codecs.libopus,
            });
        }
        let io = spawn_encoder(
            &config.ffmpeg,
            &config.params,
            config.video_rtp,
            config.audio_rtp,
        )?;
        let timing = Timing {
            start_deadline: ENCODER_START_DEADLINE,
            backlog_limit: BACKLOG_LIMIT,
            stats_interval: config.stats_interval,
        };
        run(io, config.params, timing, tap)
    }

    /// O instante do tempo zero: quando o FFmpeg abriu as duas entradas. O quadro `k` da imagem
    /// e o bloco `j` do som estão na agenda de `zero + k / fps` e `zero + j × 20 ms`; é daí que o
    /// publicador conta o tempo de mídia. Não muda durante a transmissão.
    pub fn time_zero(&self) -> Instant {
        self.zero
    }

    /// Onde o gancho de som do jogo entrega as amostras.
    pub fn audio_input(&self) -> AudioInput {
        self.audio.clone()
    }

    /// `Stats` periódicos e, no fim, um `Ended`.
    pub fn events(&self) -> &Receiver<FeedEvent> {
        &self.events
    }

    /// Solta a torneira, mata o FFmpeg, fecha as duas saídas e espera as threads.
    pub fn stop(self) {
        // O trabalho é o do `Drop`, que também cobre quem só solta o valor.
        drop(self);
    }
}

impl Drop for Feeder {
    fn drop(&mut self) {
        self.shared.halt();
        drop(self.wake.take());
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
        debug!("alimentador parado");
    }
}

/// Liga as threads ao FFmpeg já iniciado em `io`. Só retorna `Ok` depois que o FFmpeg leu o
/// primeiro quadro e conectou na porta do som; esse instante é o tempo zero.
pub(crate) fn run(
    io: EncoderIo,
    params: FeedParams,
    timing: Timing,
    tap: &FrameTap,
) -> Result<Feeder, FeedError> {
    let EncoderIo {
        picture,
        sound,
        mut process,
    } = io;
    if tap.gpu_session() {
        process.kill();
        return Err(FeedError::GpuSession);
    }
    let frames = match tap.attach() {
        Ok(frames) => frames,
        Err(e) => {
            process.kill();
            return Err(e);
        }
    };
    let shared = Arc::new(Shared::new(tap.clone(), process));
    let mut threads = Vec::with_capacity(3);
    let parts = Parts {
        picture,
        frames,
        sound,
        params,
        timing,
    };
    match launch(&shared, &mut threads, parts) {
        Ok((audio, events, wake, zero)) => Ok(Feeder {
            shared,
            audio,
            events,
            wake: Some(wake),
            threads,
            zero,
        }),
        Err(e) => {
            shared.halt();
            for thread in threads {
                let _ = thread.join();
            }
            Err(e)
        }
    }
}

/// O que a partida entrega às threads.
struct Parts {
    picture: Box<dyn Write + Send>,
    frames: Receiver<CapturedFrame>,
    sound: TcpListener,
    params: FeedParams,
    timing: Timing,
}

/// Sobe as três threads na ordem que o FFmpeg pede. Cada thread que sobe entra em
/// `threads`; num erro, quem chamou desfaz a partida e espera o que já subiu. Devolve também o
/// tempo zero.
fn launch(
    shared: &Arc<Shared>,
    threads: &mut Vec<JoinHandle<()>>,
    parts: Parts,
) -> Result<(AudioInput, Receiver<FeedEvent>, Sender<()>, Instant), FeedError> {
    let Parts {
        picture,
        frames,
        sound,
        params,
        timing,
    } = parts;
    let fps = params.fps.max(1);
    // Solto sem envio (qualquer erro abaixo), a thread do vídeo desiste depois do quadro preto.
    let (zero_tx, zero_rx) = mpsc::sync_channel::<Instant>(1);
    let video = VideoWriter {
        picture,
        frames,
        pacer: VideoPacer::new(params.width, params.height, VIDEO_DELAY_SLOTS),
        fps,
        shared: Arc::clone(shared),
    };
    let black = opaque_black(params.width, params.height);
    threads.push(spawn("live-feed-video", move || {
        video.run(&black, zero_rx)
    })?);

    let stream = accept_sound(&sound, shared, timing.start_deadline)?;
    let zero = Instant::now();
    drop(sound);
    let closer = stream
        .try_clone()
        .map_err(|e| FeedError::SoundPort(e.kind()))?;
    *lock(&shared.sound) = Some(closer);
    // A thread do vídeo pode já ter saído (escrita falhou): o supervisor vê o erro.
    let _ = zero_tx.send(zero);
    info!("o FFmpeg abriu as duas entradas; tempo zero marcado");

    let (audio, pacer) = audio_pair();
    let writer = SoundWriter {
        stream,
        pacer,
        shared: Arc::clone(shared),
    };
    threads.push(spawn("live-feed-sound", move || writer.run(zero))?);

    let (events_tx, events) = mpsc::channel();
    let (wake, wake_rx) = mpsc::channel();
    let supervisor = Supervisor {
        shared: Arc::clone(shared),
        zero,
        fps,
        timing,
        events: events_tx,
    };
    threads.push(spawn("live-feed-supervisor", move || {
        supervisor.run(&wake_rx)
    })?);
    Ok((audio, events, wake, zero))
}

/// Espera o FFmpeg conectar na porta do som, vigiando o processo e o prazo.
fn accept_sound(
    listener: &TcpListener,
    shared: &Shared,
    deadline: Duration,
) -> Result<TcpStream, FeedError> {
    let port_error = |e: io::Error| FeedError::SoundPort(e.kind());
    listener.set_nonblocking(true).map_err(port_error)?;
    let until = Instant::now() + deadline;
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                // No Windows a conexão herda o modo sem bloqueio da porta.
                stream.set_nonblocking(false).map_err(port_error)?;
                stream.set_nodelay(true).map_err(port_error)?;
                return Ok(stream);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(port_error(e)),
        }
        if let Some(code) = shared.exited() {
            return Err(FeedError::EncoderExited(code));
        }
        if Instant::now() >= until {
            return Err(FeedError::EncoderDidNotStart);
        }
        thread::sleep(POLL);
    }
}

fn spawn(name: &str, body: impl FnOnce() + Send + 'static) -> Result<JoinHandle<()>, FeedError> {
    thread::Builder::new()
        .name(name.into())
        .spawn(body)
        .map_err(|e| FeedError::Spawn(e.kind()))
}

/// Toma uma trava; uma trava envenenada não pode impedir o fim da transmissão.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// Preto opaco do tamanho da saída: o quadro da partida.
fn opaque_black(width: u32, height: u32) -> Vec<u8> {
    [0, 0, 0, 255].repeat(width as usize * height as usize)
}

/// Quando o quadro `k` é devido, contado do tempo zero.
fn frame_due(k: u64, fps: u32) -> Duration {
    let nanos = u128::from(k) * 1_000_000_000 / u128::from(fps);
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
}

/// Quando o bloco de som `j` é devido, contado do tempo zero (20 ms por bloco).
fn chunk_due(j: u64) -> Duration {
    let nanos = u128::from(j) * AUDIO_CHUNK_FRAMES as u128 * 1_000_000_000 / u128::from(AUDIO_RATE);
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
}

/// A posição que um escritor publica: a próxima unidade a escrever, e se uma escrita falhou.
#[derive(Default)]
struct Position {
    next: AtomicU64,
    failed: AtomicBool,
}

impl Position {
    fn next(&self) -> u64 {
        self.next.load(Ordering::Acquire)
    }

    fn advance(&self, next: u64) {
        self.next.store(next, Ordering::Release);
    }

    fn fail(&self) {
        self.failed.store(true, Ordering::Release);
    }

    fn failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }
}

/// O que as threads e o `Feeder` dividem.
struct Shared {
    /// Pedido de parada para as threads.
    stop: AtomicBool,
    /// A torneira já foi solta por este alimentador (só uma vez: depois dele outra
    /// transmissão pode tê-la anexado).
    released: AtomicBool,
    tap: FrameTap,
    process: Mutex<Box<dyn Encoder>>,
    /// Uma cópia da conexão do som, para fechá-la por fora de uma escrita presa.
    sound: Mutex<Option<TcpStream>>,
    video: Position,
    audio: Position,
    pacer: Mutex<PacerCounters>,
    sound_counters: Mutex<AudioCounters>,
    /// O que a torneira já tinha descartado quando a thread do vídeo recebeu o tempo zero;
    /// `NOT_YET` até lá. O que ela descarta antes disso é a partida, não a transmissão.
    dropped_at_zero: AtomicU64,
}

/// `dropped_at_zero` antes de a thread do vídeo receber o tempo zero.
const NOT_YET: u64 = u64::MAX;

impl Shared {
    fn new(tap: FrameTap, process: Box<dyn Encoder>) -> Self {
        Self {
            stop: AtomicBool::new(false),
            released: AtomicBool::new(false),
            tap,
            process: Mutex::new(process),
            sound: Mutex::new(None),
            video: Position::default(),
            audio: Position::default(),
            pacer: Mutex::new(PacerCounters::default()),
            sound_counters: Mutex::new(AudioCounters::default()),
            dropped_at_zero: AtomicU64::new(NOT_YET),
        }
    }

    /// Quadros que a torneira descartou desde que a thread do vídeo recebeu o tempo zero.
    fn frames_dropped(&self) -> u64 {
        match self.dropped_at_zero.load(Ordering::Acquire) {
            NOT_YET => 0,
            base => self.tap.dropped().saturating_sub(base),
        }
    }

    fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    fn exited(&self) -> Option<Option<i32>> {
        lock(&self.process).exited()
    }

    /// Encerra tudo por fora das threads: pede a parada, solta a torneira (uma vez só), mata
    /// o processo (o que fecha o lado de leitura do cano da imagem e destrava uma escrita
    /// presa nele) e fecha a conexão do som. Pode ser chamado mais de uma vez.
    fn halt(&self) {
        self.stop.store(true, Ordering::Release);
        if !self.released.swap(true, Ordering::AcqRel) {
            self.tap.detach();
        }
        lock(&self.process).kill();
        if let Some(stream) = lock(&self.sound).as_ref() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

/// Escreve a imagem: o quadro preto da partida e depois um quadro a cada 1/fps s.
struct VideoWriter {
    picture: Box<dyn Write + Send>,
    frames: Receiver<CapturedFrame>,
    pacer: VideoPacer,
    fps: u32,
    shared: Arc<Shared>,
}

impl VideoWriter {
    fn run(mut self, black: &[u8], zero: Receiver<Instant>) {
        if write_out(&mut self.picture, black).is_err() {
            self.shared.video.fail();
            return;
        }
        self.shared.video.advance(1);
        let Some(zero) = self.wait_for_zero(&zero) else {
            return;
        };
        let mut k: u64 = 1;
        while !self.shared.stopping() {
            self.gather_until(zero + frame_due(k, self.fps));
            let out = self.pacer.finish_slot();
            if write_out(&mut self.picture, out).is_err() {
                self.shared.video.fail();
                return;
            }
            k += 1;
            self.shared.video.advance(k);
            *lock(&self.shared.pacer) = self.pacer.counters();
        }
    }

    /// Espera o tempo zero sem deixar a torneira encher: os quadros que chegam nesse tempo saem
    /// do canal e só o mais novo fica, para ser o primeiro quadro do primeiro intervalo. Assim
    /// a espera da partida não conta quadro descartado. `None` quando o lado que manda o tempo
    /// zero foi solto (partida que falhou, parada): a thread sai.
    fn wait_for_zero(&mut self, zero: &Receiver<Instant>) -> Option<Instant> {
        let mut newest = None;
        loop {
            match zero.try_recv() {
                Ok(at) => {
                    // Daqui em diante o que a torneira descartar conta para a transmissão.
                    self.shared
                        .dropped_at_zero
                        .store(self.shared.tap.dropped(), Ordering::Release);
                    if let Some(frame) = newest {
                        self.pacer.push(frame);
                    }
                    return Some(at);
                }
                Err(TryRecvError::Disconnected) => return None,
                Err(TryRecvError::Empty) => {}
            }
            if self.shared.stopping() {
                return None;
            }
            // Espera presa ao canal dos quadros, para tirar cada um assim que chega; o tempo
            // zero é visto a cada `POLL`.
            match self.frames.recv_timeout(POLL) {
                Ok(frame) => newest = Some(frame),
                Err(RecvTimeoutError::Timeout) => {}
                // Torneira solta: sobra esperar o tempo zero ou o fim.
                Err(RecvTimeoutError::Disconnected) => thread::sleep(POLL),
            }
        }
    }

    /// Junta no ritmo os quadros do jogo que chegarem até `due`. Atrasado, só pega o que já
    /// estiver esperando e segue, sem pular a posição.
    fn gather_until(&mut self, due: Instant) {
        loop {
            let wait = due.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                if let Ok(frame) = self.frames.try_recv() {
                    self.pacer.push(frame);
                }
                return;
            }
            match self.frames.recv_timeout(wait) {
                Ok(frame) => self.pacer.push(frame),
                // Voltar ao laço confere a hora: um despertar adiantado espera o resto.
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    // Torneira solta: sobra só o relógio.
                    thread::sleep(wait);
                    return;
                }
            }
        }
    }
}

/// Escreve o som: um bloco de 20 ms a cada 20 ms, silêncio quando o anel não tem som.
struct SoundWriter {
    stream: TcpStream,
    pacer: AudioPacer,
    shared: Arc<Shared>,
}

impl SoundWriter {
    fn run(mut self, zero: Instant) {
        let mut samples = [0i16; CHUNK_SAMPLES];
        let mut bytes = [0u8; CHUNK_BYTES];
        let mut j: u64 = 0;
        while !self.shared.stopping() {
            let wait = (zero + chunk_due(j)).saturating_duration_since(Instant::now());
            if !wait.is_zero() {
                thread::sleep(wait);
                continue;
            }
            self.pacer.next_chunk(&mut samples);
            for (dst, sample) in bytes.chunks_exact_mut(2).zip(samples) {
                dst.copy_from_slice(&sample.to_le_bytes());
            }
            if write_out(&mut self.stream, &bytes).is_err() {
                self.shared.audio.fail();
                return;
            }
            j += 1;
            self.shared.audio.advance(j);
            *lock(&self.shared.sound_counters) = self.pacer.counters();
        }
    }
}

fn write_out(out: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    out.write_all(bytes)?;
    out.flush()
}

/// Vigia o processo e os escritores; decide o fim e manda os `Stats`.
struct Supervisor {
    shared: Arc<Shared>,
    zero: Instant,
    fps: u32,
    timing: Timing,
    events: Sender<FeedEvent>,
}

impl Supervisor {
    fn run(self, wake: &Receiver<()>) {
        // Um intervalo tão grande que a hora não cabe no relógio quer dizer `Stats` nunca.
        let interval = self.timing.stats_interval;
        let mut next_stats = Instant::now().checked_add(interval);
        loop {
            match wake.recv_timeout(SUPERVISOR_TICK) {
                Err(RecvTimeoutError::Timeout) => {}
                // O `Feeder` foi parado: ele mesmo encerra o resto.
                Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
            }
            if self.shared.stopping() {
                return;
            }
            if let Some(end) = self.verdict() {
                if self.shared.stopping() {
                    return;
                }
                self.shared.halt();
                // Quem usa o alimentador recebe o `Ended` e é quem relata o fim.
                debug!("alimentador encerrado: {end:?}");
                let _ = self.events.send(FeedEvent::Ended(end));
                // Soltar `self.events` aqui fecha o canal.
                return;
            }
            let now = Instant::now();
            if let Some(due) = next_stats.filter(|due| now >= *due) {
                let _ = self.events.send(FeedEvent::Stats(self.stats(now)));
                // Na agenda, ou a partir de agora se ela ficou para trás.
                next_stats = due
                    .checked_add(interval)
                    .filter(|next| *next > now)
                    .or_else(|| now.checked_add(interval));
            }
        }
    }

    /// O motivo para encerrar, se houver, na ordem: processo saiu, escritor atrasado demais,
    /// marca de GPU, erro de escrita.
    fn verdict(&self) -> Option<FeedEnd> {
        if let Some(code) = self.shared.exited() {
            return Some(FeedEnd::EncoderExited(code));
        }
        if self.backlog(Instant::now()) > self.timing.backlog_limit {
            return Some(FeedEnd::EncoderStalled);
        }
        if self.shared.tap.gpu_session() {
            return Some(FeedEnd::GpuFrame);
        }
        if self.shared.video.failed() || self.shared.audio.failed() {
            return Some(self.write_error_end());
        }
        None
    }

    /// Um erro de escrita só vira `Io` se o processo continuar vivo por `EXIT_GRACE`.
    fn write_error_end(&self) -> FeedEnd {
        let until = Instant::now() + EXIT_GRACE;
        loop {
            if let Some(code) = self.shared.exited() {
                return FeedEnd::EncoderExited(code);
            }
            if Instant::now() >= until || self.shared.stopping() {
                return FeedEnd::Io;
            }
            thread::sleep(POLL);
        }
    }

    /// Quanto o escritor mais atrasado está atrás da agenda. Um escritor cuja escrita falhou
    /// não conta: a posição dele parou, e quem decide esse caso é o erro de escrita.
    fn backlog(&self, now: Instant) -> Duration {
        let video = &self.shared.video;
        let audio = &self.shared.audio;
        let late = |due: Duration| now.saturating_duration_since(self.zero + due);
        let video_late = if video.failed() {
            Duration::ZERO
        } else {
            late(frame_due(video.next(), self.fps))
        };
        let audio_late = if audio.failed() {
            Duration::ZERO
        } else {
            late(chunk_due(audio.next()))
        };
        video_late.max(audio_late)
    }

    fn stats(&self, now: Instant) -> FeedStats {
        let pacer = *lock(&self.shared.pacer);
        FeedStats {
            frames_out: self.shared.video.next(),
            frames_repeated: pacer.repeated,
            frames_blended: pacer.blended,
            frames_refused: pacer.refused,
            frames_dropped: self.shared.frames_dropped(),
            chunks_out: self.shared.audio.next(),
            sound: *lock(&self.shared.sound_counters),
            backlog_ms: u32::try_from(self.backlog(now).as_millis()).unwrap_or(u32::MAX),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoder::{Encoder, EncoderIo};
    use crate::tap::tests::gpu_frame;
    use crate::{FeedError, FeedParams, FrameTap, AUDIO_CHUNK_FRAMES, BACKLOG_LIMIT};
    use domain::frame_source::{Frame, FrameMetadata, FrameOrigin, SoftwarePixelFormat};
    use std::io::{PipeReader, Read};
    use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
    use std::path::PathBuf;
    use std::sync::mpsc::RecvTimeoutError;
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    // O quadro tem 160 KB, mais que o cano de qualquer sistema (64 KiB no Linux): o quadro preto
    // da partida só termina de ser escrito quando o codificador de mentira lê, e é isso que
    // `frames_offered_while_the_first_frame_is_being_written_are_not_counted_as_dropped` exige.
    const W: u32 = 200;
    const H: u32 = 200;
    const FRAME_LEN: usize = (W * H * 4) as usize;
    /// Bytes de um bloco de som: 960 quadros estéreo de 16 bits.
    const CHUNK_BYTES: u64 = (AUDIO_CHUNK_FRAMES * 4) as u64;

    fn params() -> FeedParams {
        FeedParams {
            width: W,
            height: H,
            fps: 30,
            video_kbps: 2500,
            audio_kbps: 96,
        }
    }

    fn timing() -> Timing {
        Timing {
            start_deadline: Duration::from_secs(2),
            backlog_limit: BACKLOG_LIMIT,
            stats_interval: Duration::from_secs(10),
        }
    }

    /// Quadro de CPU 32x18 de um valor só em todos os bytes, no formato que os cores mais usam.
    fn game_frame(value: u8) -> Frame {
        Frame {
            origin: FrameOrigin::SoftwareRawBuffer {
                data: vec![value; 32 * 18 * 4],
                pitch: 32 * 4,
                format: SoftwarePixelFormat::Xrgb8888,
            },
            metadata: FrameMetadata {
                native_width: 32,
                native_height: 18,
                aspect_ratio: 16.0 / 9.0,
                rotation_degrees: 0,
            },
        }
    }

    // ---- O codificador de mentira ----

    #[derive(Debug, Default)]
    struct FakeState {
        stalled: bool,
        exit: Option<Option<i32>>,
        killed: bool,
        picture_bytes: u64,
        sound_bytes: u64,
        bytes_at_connect: Option<u64>,
        connected_at: Option<Instant>,
        bright: bool,
        sound_nonzero: bool,
        picture_closed: bool,
        /// O primeiro quadro inteiro foi lido.
        first_read: bool,
        /// O teste soltou a conexão do som (modo `HoldsZero`).
        released: bool,
        /// O teste pediu para fechar o lado de leitura do cano da imagem, com o processo vivo.
        drop_picture: bool,
    }

    #[derive(Default)]
    struct Fake {
        state: Mutex<FakeState>,
        changed: Condvar,
    }

    impl Fake {
        fn with<T>(&self, f: impl FnOnce(&mut FakeState) -> T) -> T {
            let mut state = self.state.lock().unwrap();
            let out = f(&mut state);
            self.changed.notify_all();
            out
        }

        /// Espera enquanto estiver parado. `false` quando o processo de mentira acabou.
        fn gate(&self) -> bool {
            let mut state = self.state.lock().unwrap();
            while state.stalled && state.exit.is_none() {
                state = self.changed.wait(state).unwrap();
            }
            state.exit.is_none()
        }

        fn wait_exit(&self) {
            let mut state = self.state.lock().unwrap();
            while state.exit.is_none() {
                state = self.changed.wait(state).unwrap();
            }
        }

        /// Espera o teste soltar a conexão do som. `false` quando o processo de mentira acabou.
        fn wait_release(&self) -> bool {
            let mut state = self.state.lock().unwrap();
            while !state.released && state.exit.is_none() {
                state = self.changed.wait(state).unwrap();
            }
            state.exit.is_none()
        }
    }

    /// A metade "processo": o que o alimentador vigia e mata. Morto, os leitores largam as
    /// duas entradas, como um processo que sai fecha as suas.
    struct FakeProcess(Arc<Fake>);

    impl Encoder for FakeProcess {
        fn exited(&mut self) -> Option<Option<i32>> {
            self.0.with(|s| s.exit)
        }

        fn kill(&mut self) {
            self.0.with(|s| {
                s.killed = true;
                s.exit.get_or_insert(None);
            });
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Mode {
        /// Como o FFmpeg medido.
        Normal,
        /// Lê o primeiro quadro e nunca conecta na porta do som.
        NeverConnects,
        /// Não lê nada nem conecta, como um binário errado.
        NeverReads,
        /// Lê o primeiro quadro e só conecta na porta do som quando o teste solta: segura o
        /// tempo zero.
        HoldsZero,
        /// Lê o primeiro quadro e sai com o código 3, sem conectar na porta do som.
        DiesBeforeConnecting,
        /// Só começa a ler o primeiro quadro quando o teste solta; depois, como o `Normal`: a
        /// escrita do quadro preto fica presa e a torneira enche.
        SlowFirstRead,
    }

    /// O código de saída do modo `DiesBeforeConnecting`.
    const EARLY_EXIT_CODE: i32 = 3;

    #[derive(Debug, Clone, Copy)]
    struct Snapshot {
        at: Instant,
        frames: u64,
        chunks: u64,
        picture_bytes: u64,
        sound_bytes: u64,
    }

    /// Faz o papel do FFmpeg medido, dentro do processo de teste: lê um quadro inteiro do
    /// cano, só então conecta na porta do som, e daí em diante lê as duas entradas.
    struct FakeEncoder(Arc<Fake>);

    impl FakeEncoder {
        fn start(mode: Mode) -> (FakeEncoder, EncoderIo) {
            let (reader, writer) = std::io::pipe().unwrap();
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let fake = Arc::new(Fake::default());
            let inner = Arc::clone(&fake);
            thread::spawn(move || read_picture(inner, reader, addr, mode));
            let io = EncoderIo {
                picture: Box::new(writer),
                sound: listener,
                process: Box::new(FakeProcess(Arc::clone(&fake))),
            };
            (FakeEncoder(fake), io)
        }

        fn stall(&self) {
            self.0.with(|s| s.stalled = true);
        }

        fn resume(&self) {
            self.0.with(|s| s.stalled = false);
        }

        fn die(&self, code: i32) {
            self.0.with(|s| {
                s.exit.get_or_insert(Some(code));
            });
        }

        fn killed(&self) -> bool {
            self.0.with(|s| s.killed)
        }

        fn bytes_at_connect(&self) -> Option<u64> {
            self.0.with(|s| s.bytes_at_connect)
        }

        fn connected_at(&self) -> Option<Instant> {
            self.0.with(|s| s.connected_at)
        }

        fn bright(&self) -> bool {
            self.0.with(|s| s.bright)
        }

        fn sound_nonzero(&self) -> bool {
            self.0.with(|s| s.sound_nonzero)
        }

        fn picture_closed(&self) -> bool {
            self.0.with(|s| s.picture_closed)
        }

        fn first_read(&self) -> bool {
            self.0.with(|s| s.first_read)
        }

        /// Solta a conexão do som do modo `HoldsZero`.
        fn release(&self) {
            self.0.with(|s| s.released = true);
        }

        /// Fecha o lado de leitura do cano da imagem depois do próximo quadro lido, sem sair:
        /// a escrita seguinte do alimentador falha com o processo vivo.
        fn drop_picture(&self) {
            self.0.with(|s| s.drop_picture = true);
        }

        /// Outra ponta do mesmo codificador de mentira, para outra thread do teste.
        fn share(&self) -> FakeEncoder {
            FakeEncoder(Arc::clone(&self.0))
        }

        /// Contagens e o instante da leitura, tirados juntos.
        fn snapshot(&self) -> Snapshot {
            self.0.with(|s| Snapshot {
                at: Instant::now(),
                frames: s.picture_bytes / FRAME_LEN as u64,
                chunks: s.sound_bytes / CHUNK_BYTES,
                picture_bytes: s.picture_bytes,
                sound_bytes: s.sound_bytes,
            })
        }
    }

    fn read_picture(fake: Arc<Fake>, mut pipe: PipeReader, addr: SocketAddr, mode: Mode) {
        if mode == Mode::NeverReads {
            fake.wait_exit();
            return close_picture(&fake, pipe);
        }
        if mode == Mode::SlowFirstRead && !fake.wait_release() {
            return close_picture(&fake, pipe);
        }
        let mut buf = vec![0u8; FRAME_LEN * 2];
        // O primeiro quadro, em pedaços como vierem; só com ele inteiro a porta do som é aberta.
        let mut total = 0;
        while total < FRAME_LEN {
            match pipe.read(&mut buf) {
                Ok(0) | Err(_) => return close_picture(&fake, pipe),
                Ok(n) => {
                    total += n;
                    fake.with(|s| s.picture_bytes += n as u64);
                }
            }
        }
        fake.with(|s| s.first_read = true);
        if mode == Mode::NeverConnects {
            fake.wait_exit();
            return close_picture(&fake, pipe);
        }
        if mode == Mode::DiesBeforeConnecting {
            fake.with(|s| {
                s.exit.get_or_insert(Some(EARLY_EXIT_CODE));
            });
            return close_picture(&fake, pipe);
        }
        if mode == Mode::HoldsZero && !fake.wait_release() {
            return close_picture(&fake, pipe);
        }
        fake.with(|s| s.bytes_at_connect = Some(total as u64));
        let Ok(stream) = TcpStream::connect(addr) else {
            return close_picture(&fake, pipe);
        };
        fake.with(|s| s.connected_at = Some(Instant::now()));
        let sound_fake = Arc::clone(&fake);
        thread::spawn(move || read_sound(sound_fake, stream));

        // Volta a ler quadro a quadro (o resto de um quadro começado, se houver).
        let rest = (FRAME_LEN - total % FRAME_LEN) % FRAME_LEN;
        if pipe.read_exact(&mut buf[..rest]).is_err() {
            return close_picture(&fake, pipe);
        }
        fake.with(|s| s.picture_bytes += rest as u64);
        let centre = ((H / 2 * W + W / 2) * 4) as usize;
        while fake.gate() && !fake.with(|s| s.drop_picture) {
            if pipe.read_exact(&mut buf[..FRAME_LEN]).is_err() {
                break;
            }
            let bright = buf[centre] > 150;
            fake.with(|s| {
                s.picture_bytes += FRAME_LEN as u64;
                s.bright |= bright;
            });
        }
        close_picture(&fake, pipe);
    }

    fn close_picture(fake: &Fake, pipe: PipeReader) {
        drop(pipe);
        fake.with(|s| s.picture_closed = true);
    }

    fn read_sound(fake: Arc<Fake>, mut stream: TcpStream) {
        let mut buf = [0u8; 4096];
        while fake.gate() {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let nonzero = buf[..n].iter().any(|&b| b != 0);
                    fake.with(|s| {
                        s.sound_bytes += n as u64;
                        s.sound_nonzero |= nonzero;
                    });
                }
            }
        }
    }

    // ---- Esperas por condição, sempre com prazo ----

    fn wait_for(within: Duration, mut cond: impl FnMut() -> bool) -> bool {
        let until = Instant::now() + within;
        loop {
            if cond() {
                return true;
            }
            if Instant::now() >= until {
                return false;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// O primeiro `Ended` dentro do prazo, pulando os `Stats`.
    fn end_within(feeder: &Feeder, within: Duration) -> Option<FeedEnd> {
        let until = Instant::now() + within;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match feeder.events().recv_timeout(left) {
                Ok(FeedEvent::Ended(end)) => return Some(end),
                Ok(FeedEvent::Stats(_)) => {}
                Err(_) => return None,
            }
        }
    }

    /// O primeiro `Stats` que satisfaz `want` dentro do prazo.
    fn stats_within(
        feeder: &Feeder,
        within: Duration,
        want: impl Fn(&FeedStats) -> bool,
    ) -> Option<FeedStats> {
        let until = Instant::now() + within;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match feeder.events().recv_timeout(left) {
                Ok(FeedEvent::Stats(stats)) if want(&stats) => return Some(stats),
                Ok(FeedEvent::Stats(_)) => {}
                Ok(FeedEvent::Ended(_)) | Err(_) => return None,
            }
        }
    }

    /// O canal de eventos fecha dentro do prazo.
    fn closes_within(feeder: &Feeder, within: Duration) -> bool {
        let until = Instant::now() + within;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match feeder.events().recv_timeout(left) {
                Ok(_) => {}
                Err(RecvTimeoutError::Disconnected) => return true,
                Err(RecvTimeoutError::Timeout) => return false,
            }
        }
    }

    fn started(tap: &FrameTap, timing: Timing) -> (FakeEncoder, Feeder) {
        let (fake, io) = FakeEncoder::start(Mode::Normal);
        let feeder = run(io, params(), timing, tap).unwrap_or_else(|e| panic!("partida: {e}"));
        (fake, feeder)
    }

    // ---- Os testes ----

    #[test]
    fn feeder_is_send() {
        fn moved<T: Send>() {}
        moved::<Feeder>();
    }

    #[test]
    fn starts_after_one_frame_and_the_sound_connection() {
        let tap = FrameTap::new();
        let (fake, io) = FakeEncoder::start(Mode::Normal);
        let began = Instant::now();
        let feeder = run(io, params(), timing(), &tap).unwrap_or_else(|e| panic!("partida: {e}"));
        let took = began.elapsed();
        feeder.stop();
        assert!(took < Duration::from_secs(2), "a partida levou {took:?}");
        assert_eq!(fake.bytes_at_connect(), Some(FRAME_LEN as u64));
    }

    #[test]
    fn keeps_the_clock_on_both_writers() {
        let tap = FrameTap::new();
        let (fake, feeder) = started(&tap, timing());
        let zero = fake.connected_at().expect("conectou");
        // Dormir a janela é a medida: as contagens se comparam com o tempo lido junto delas.
        thread::sleep((zero + Duration::from_secs(2)).saturating_duration_since(Instant::now()));
        let seen = fake.snapshot();
        feeder.stop();
        let t = seen.at.duration_since(zero).as_secs_f64();
        let (frames, chunks) = (seen.frames as f64, seen.chunks as f64);
        assert!(
            (t * 30.0 - 10.0..=t * 30.0 + 10.0).contains(&frames),
            "{t:.3} s depois do tempo zero: {frames} quadros"
        );
        assert!(
            (t * 50.0 - 15.0..=t * 50.0 + 15.0).contains(&chunks),
            "{t:.3} s depois do tempo zero: {chunks} blocos de som"
        );
    }

    #[test]
    fn repeats_the_last_frame_with_no_game() {
        let tap = FrameTap::new();
        let short = Timing {
            stats_interval: Duration::from_millis(300),
            ..timing()
        };
        let (fake, feeder) = started(&tap, short);
        let stats = stats_within(&feeder, Duration::from_secs(2), |_| true);
        let before = fake.snapshot().frames;
        let flowing = wait_for(Duration::from_secs(1), || {
            fake.snapshot().frames >= before + 3
        });
        feeder.stop();
        let stats = stats.expect("um Stats");
        assert!(stats.frames_repeated > 0, "{stats:?}");
        assert!(flowing, "parou em {before} quadros: {:?}", fake.snapshot());
    }

    #[test]
    fn game_frames_reach_the_encoder() {
        let tap = FrameTap::new();
        let (fake, feeder) = started(&tap, timing());
        let frame = game_frame(200);
        let until = Instant::now() + Duration::from_secs(1);
        while Instant::now() < until {
            tap.offer(&frame);
            // O ritmo da fonte, não uma espera.
            thread::sleep(Duration::from_millis(5));
        }
        let bright = wait_for(Duration::from_secs(1), || fake.bright());
        feeder.stop();
        assert!(bright, "nenhum quadro claro: {:?}", fake.snapshot());
    }

    #[test]
    fn catches_up_without_skipping_after_a_stall() {
        let tap = FrameTap::new();
        let (fake, feeder) = started(&tap, timing());
        let zero = fake.connected_at().expect("conectou");
        // As duas janelas são a medida: 500 ms parado, 1 s depois da volta.
        fake.stall();
        thread::sleep(Duration::from_millis(500));
        fake.resume();
        thread::sleep(Duration::from_secs(1));
        let seen = fake.snapshot();
        let ended = feeder
            .events()
            .try_iter()
            .find(|e| matches!(e, FeedEvent::Ended(_)));
        feeder.stop();
        let t = seen.at.duration_since(zero).as_secs_f64();
        let due = (t * 30.0).floor() as u64;
        assert_eq!(ended, None);
        assert!(
            seen.frames + 3 >= due,
            "{t:.3} s depois do tempo zero: {} quadros lidos, {due} devidos",
            seen.frames
        );
    }

    #[test]
    fn a_long_stall_ends_the_feed() {
        let tap = FrameTap::new();
        let strict = Timing {
            backlog_limit: Duration::from_millis(400),
            ..timing()
        };
        let (fake, feeder) = started(&tap, strict);
        fake.stall();
        let end = end_within(&feeder, Duration::from_secs(3));
        let closed = closes_within(&feeder, Duration::from_secs(1));
        let killed = fake.killed();
        feeder.stop();
        assert_eq!(end, Some(FeedEnd::EncoderStalled));
        assert!(killed, "o codificador não foi morto");
        assert!(closed, "o canal de eventos não fechou");
    }

    #[test]
    fn encoder_exit_ends_the_feed() {
        let tap = FrameTap::new();
        let (fake, feeder) = started(&tap, timing());
        fake.die(1);
        let end = end_within(&feeder, Duration::from_secs(1));
        let began = Instant::now();
        feeder.stop();
        let took = began.elapsed();
        assert_eq!(end, Some(FeedEnd::EncoderExited(Some(1))));
        assert!(took < Duration::from_secs(1), "stop levou {took:?}");
    }

    #[test]
    fn an_encoder_that_never_connects_fails_the_start() {
        let tap = FrameTap::new();
        let (fake, io) = FakeEncoder::start(Mode::NeverConnects);
        let quick = Timing {
            start_deadline: Duration::from_millis(300),
            ..timing()
        };
        let began = Instant::now();
        let result = run(io, params(), quick, &tap).err();
        let took = began.elapsed();
        assert_eq!(result, Some(FeedError::EncoderDidNotStart));
        assert!(took < Duration::from_secs(1), "desistiu em {took:?}");
        assert!(fake.killed(), "o codificador não foi morto");
        assert!(tap.attach().is_ok(), "a torneira ficou presa");
    }

    #[test]
    fn an_encoder_that_never_reads_fails_the_start() {
        let tap = FrameTap::new();
        let (fake, io) = FakeEncoder::start(Mode::NeverReads);
        let quick = Timing {
            start_deadline: Duration::from_millis(300),
            ..timing()
        };
        // O quadro preto de 1280x720 não cabe em cano nenhum: a escrita dele fica presa até
        // o processo morrer, e a partida precisa desistir mesmo assim.
        let began = Instant::now();
        let result = run(io, FeedParams::recommended(), quick, &tap).err();
        let took = began.elapsed();
        assert_eq!(result, Some(FeedError::EncoderDidNotStart));
        assert!(took < Duration::from_secs(1), "desistiu em {took:?}");
        assert!(fake.killed(), "o codificador não foi morto");
        assert_eq!(fake.snapshot().picture_bytes, 0);
        assert!(tap.attach().is_ok(), "a torneira ficou presa");
    }

    #[test]
    fn gpu_frame_ends_the_feed() {
        let tap = FrameTap::new();
        let (_fake, feeder) = started(&tap, timing());
        tap.offer(&gpu_frame());
        let end = end_within(&feeder, Duration::from_secs(1));
        feeder.stop();
        assert_eq!(end, Some(FeedEnd::GpuFrame));
    }

    #[test]
    fn a_gpu_session_does_not_start() {
        let tap = FrameTap::new();
        tap.offer(&gpu_frame());
        let (fake, io) = FakeEncoder::start(Mode::Normal);
        assert_eq!(
            run(io, params(), timing(), &tap).err(),
            Some(FeedError::GpuSession)
        );
        assert!(wait_for(Duration::from_secs(1), || fake.picture_closed()));
        let seen = fake.snapshot();
        assert_eq!((seen.picture_bytes, seen.sound_bytes), (0, 0));
        assert_eq!(fake.connected_at(), None);
        assert!(fake.killed(), "o codificador não foi morto");
    }

    #[test]
    fn stop_is_quick_and_frees_the_tap() {
        let tap = FrameTap::new();
        let patient = Timing {
            backlog_limit: Duration::from_secs(10),
            stats_interval: Duration::from_millis(100),
            ..timing()
        };
        let (fake, feeder) = started(&tap, patient);
        fake.stall();
        // Só para com um escritor de fato preso numa escrita.
        let stuck = stats_within(&feeder, Duration::from_secs(3), |s| s.backlog_ms >= 300);
        let began = Instant::now();
        feeder.stop();
        let took = began.elapsed();
        assert!(stuck.is_some(), "nenhum escritor ficou preso");
        assert!(took < Duration::from_secs(1), "stop levou {took:?}");
        assert!(fake.killed(), "o codificador não foi morto");
        assert!(tap.attach().is_ok(), "a torneira ficou presa");
    }

    #[test]
    fn frames_offered_before_time_zero_are_not_counted_as_dropped() {
        let tap = FrameTap::new();
        let (fake, io) = FakeEncoder::start(Mode::HoldsZero);
        let quick = Timing {
            stats_interval: Duration::from_millis(300),
            ..timing()
        };
        let game = {
            let (tap, fake) = (tap.clone(), fake.share());
            thread::spawn(move || {
                // O quadro preto lido: a torneira já está anexada e o tempo zero, segurado.
                let held = wait_for(Duration::from_secs(2), || fake.first_read());
                let frame = game_frame(200);
                for _ in 0..12 {
                    tap.offer(&frame);
                    // O ritmo do jogo, não uma espera; a margem de 33 ms não depende de
                    // agendamento fino.
                    thread::sleep(Duration::from_millis(33));
                }
                fake.release();
                held
            })
        };
        let feeder = run(io, params(), quick, &tap).unwrap_or_else(|e| panic!("partida: {e}"));
        let held = game.join().expect("a thread do jogo");
        let stats = stats_within(&feeder, Duration::from_secs(2), |_| true);
        feeder.stop();
        assert!(held, "o codificador de mentira não leu o quadro preto");
        let stats = stats.expect("um Stats");
        assert_eq!(stats.frames_dropped, 0, "{stats:?}");
    }

    #[test]
    fn time_zero_is_when_the_encoder_opened_both_inputs() {
        let tap = FrameTap::new();
        let (fake, io) = FakeEncoder::start(Mode::Normal);
        let before = Instant::now();
        let feeder = run(io, params(), timing(), &tap).unwrap_or_else(|e| panic!("partida: {e}"));
        let after = Instant::now();
        let zero = feeder.time_zero();
        let connected = fake.connected_at().expect("conectou");
        let again = feeder.time_zero();
        feeder.stop();
        assert!(before <= zero && zero <= after, "fora da partida");
        assert!(
            connected <= zero,
            "o tempo zero veio antes da conexão do som"
        );
        assert_eq!(zero, again);
    }

    #[test]
    fn frames_offered_while_the_first_frame_is_being_written_are_not_counted_as_dropped() {
        let tap = FrameTap::new();
        let (fake, io) = FakeEncoder::start(Mode::SlowFirstRead);
        let quick = Timing {
            stats_interval: Duration::from_millis(300),
            ..timing()
        };
        let game = {
            let (tap, fake) = (tap.clone(), fake.share());
            thread::spawn(move || {
                let frame = game_frame(200);
                // Com o quadro preto preso na escrita, a torneira guarda um quadro e descarta o
                // resto; só então o codificador de mentira começa a ler.
                let full = wait_for(Duration::from_secs(2), || {
                    tap.offer(&frame);
                    tap.dropped() >= 3
                });
                fake.release();
                full
            })
        };
        let feeder = run(io, params(), quick, &tap).unwrap_or_else(|e| panic!("partida: {e}"));
        let full = game.join().expect("a thread do jogo");
        let stats = stats_within(&feeder, Duration::from_secs(2), |_| true);
        feeder.stop();
        assert!(full, "a torneira não chegou a descartar quadros");
        let stats = stats.expect("um Stats");
        assert_eq!(stats.frames_dropped, 0, "{stats:?}");
    }

    #[test]
    fn a_huge_stats_interval_does_not_panic() {
        let tap = FrameTap::new();
        let never = Timing {
            stats_interval: Duration::MAX,
            ..timing()
        };
        let (fake, feeder) = started(&tap, never);
        // Um momento no ar: nenhum `Stats`, e o canal continua aberto (o supervisor vive).
        let quiet = feeder.events().recv_timeout(Duration::from_millis(500));
        let began = Instant::now();
        feeder.stop();
        let took = began.elapsed();
        assert_eq!(quiet, Err(RecvTimeoutError::Timeout));
        assert!(took < Duration::from_secs(1), "stop levou {took:?}");
        assert!(fake.killed(), "o codificador não foi morto");
        assert!(tap.attach().is_ok(), "a torneira ficou presa");
    }

    #[test]
    fn a_write_error_with_the_process_alive_ends_as_io() {
        let tap = FrameTap::new();
        let (fake, feeder) = started(&tap, timing());
        let asked = Instant::now();
        fake.drop_picture();
        let end = end_within(&feeder, Duration::from_secs(3));
        let took = asked.elapsed();
        // O fim já soltou a torneira, antes de o `Ended` sair.
        let free = tap.attach().is_ok();
        feeder.stop();
        assert_eq!(end, Some(FeedEnd::Io));
        assert!(took >= EXIT_GRACE, "acabou em {took:?}, antes da espera");
        assert!(fake.picture_closed(), "o cano da imagem não fechou");
        assert!(free, "a torneira ficou presa");
    }

    #[test]
    fn a_write_error_followed_by_the_exit_ends_as_encoder_exited() {
        let tap = FrameTap::new();
        let (fake, feeder) = started(&tap, timing());
        fake.drop_picture();
        let failed = wait_for(Duration::from_secs(1), || feeder.shared.video.failed());
        // O processo sai cerca de 100 ms depois do erro de escrita, dentro da espera.
        thread::sleep(Duration::from_millis(100));
        fake.die(1);
        let end = end_within(&feeder, Duration::from_secs(2));
        feeder.stop();
        assert!(failed, "a escrita da imagem não falhou");
        assert_eq!(end, Some(FeedEnd::EncoderExited(Some(1))));
    }

    #[test]
    fn a_process_that_dies_before_connecting_fails_the_start() {
        let tap = FrameTap::new();
        let (fake, io) = FakeEncoder::start(Mode::DiesBeforeConnecting);
        let began = Instant::now();
        let result = run(io, params(), timing(), &tap).err();
        let took = began.elapsed();
        assert_eq!(
            result,
            Some(FeedError::EncoderExited(Some(EARLY_EXIT_CODE)))
        );
        assert!(took < Duration::from_secs(1), "desistiu em {took:?}");
        assert!(fake.killed(), "o codificador não foi morto");
        assert!(tap.attach().is_ok(), "a torneira ficou presa");
    }

    #[test]
    fn sound_reaches_the_encoder() {
        let tap = FrameTap::new();
        let (fake, feeder) = started(&tap, timing());
        let input = feeder.audio_input();
        let samples = vec![1000i16; 480 * 2];
        let until = Instant::now() + Duration::from_secs(1);
        while Instant::now() < until {
            input.push(&samples, 48_000);
            // O ritmo da fonte, não uma espera.
            thread::sleep(Duration::from_millis(10));
        }
        let heard = wait_for(Duration::from_secs(1), || fake.sound_nonzero());
        feeder.stop();
        assert!(heard, "só silêncio: {:?}", fake.snapshot());
    }

    #[test]
    fn start_checks_the_gpu_mark_before_looking_for_ffmpeg() {
        let tap = FrameTap::new();
        tap.offer(&gpu_frame());
        let missing = || {
            FeederConfig::new(
                PathBuf::from("definitely-not-a-real-ffmpeg-binary"),
                6000,
                6002,
            )
        };
        assert_eq!(
            Feeder::start(missing(), &tap).err(),
            Some(FeedError::GpuSession)
        );
        tap.reset_session();
        assert_eq!(
            Feeder::start(missing(), &tap).err(),
            Some(FeedError::NoEncoder)
        );
        assert!(tap.attach().is_ok(), "a torneira ficou presa");
    }

    #[test]
    fn a_busy_tap_does_not_start() {
        let tap = FrameTap::new();
        let _other = tap.attach().expect("primeira");
        let (fake, io) = FakeEncoder::start(Mode::Normal);
        assert_eq!(
            run(io, params(), timing(), &tap).err(),
            Some(FeedError::Busy)
        );
        assert!(fake.killed(), "o codificador não foi morto");
        assert_eq!(tap.attach().err(), Some(FeedError::Busy));
    }

    #[test]
    fn an_ended_feeder_leaves_the_next_feeders_tap_alone() {
        let tap = FrameTap::new();
        let (first_fake, first) = started(&tap, timing());
        first_fake.die(1);
        assert_eq!(
            end_within(&first, Duration::from_secs(1)),
            Some(FeedEnd::EncoderExited(Some(1)))
        );
        let (_second_fake, second) = started(&tap, timing());
        first.stop();
        let still_held = tap.attach().err();
        second.stop();
        assert_eq!(
            still_held,
            Some(FeedError::Busy),
            "parar o primeiro soltou a torneira do segundo"
        );
        assert!(tap.attach().is_ok(), "a torneira ficou presa");
    }

    fn ffmpeg_bin() -> PathBuf {
        std::env::var_os("FFMPEG_BIN")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("ffmpeg"))
    }

    /// Uma porta RTP com a vizinha (porta + 1, para onde o FFmpeg manda RTCP) também segura.
    fn rtp_pair() -> (UdpSocket, UdpSocket) {
        for _ in 0..50 {
            let rtp = UdpSocket::bind("127.0.0.1:0").expect("porta RTP");
            let port = rtp.local_addr().expect("endereço RTP").port();
            let Some(next) = port.checked_add(1) else {
                continue;
            };
            if let Ok(rtcp) = UdpSocket::bind(("127.0.0.1", next)) {
                return (rtp, rtcp);
            }
        }
        panic!("nenhum par de portas vizinhas livre");
    }

    /// Primeiro byte `0x80` (RTP versão 2, sem extras) e tipo de payload `pt`.
    fn is_rtp(datagram: &[u8], pt: u8) -> bool {
        datagram.len() >= 2 && datagram[0] == 0x80 && datagram[1] & 0x7f == pt
    }

    #[test]
    #[ignore]
    fn real_ffmpeg_takes_the_feed() {
        let (video, _video_rtcp) = rtp_pair();
        let (audio, _audio_rtcp) = rtp_pair();
        for socket in [&video, &audio] {
            socket
                .set_read_timeout(Some(Duration::from_millis(50)))
                .expect("prazo de leitura");
        }
        let video_port = video.local_addr().expect("endereço").port();
        let audio_port = audio.local_addr().expect("endereço").port();
        let tap = FrameTap::new();
        let feeder = Feeder::start(
            FeederConfig::new(ffmpeg_bin(), video_port, audio_port),
            &tap,
        )
        .unwrap_or_else(|e| panic!("partida: {e}"));
        let until = Instant::now() + Duration::from_secs(5);
        let mut buf = [0u8; 2048];
        let (mut saw_video, mut saw_audio) = (false, false);
        while !(saw_video && saw_audio) && Instant::now() < until {
            if let Ok(n) = video.recv(&mut buf) {
                saw_video |= is_rtp(&buf[..n], 96);
            }
            if let Ok(n) = audio.recv(&mut buf) {
                saw_audio |= is_rtp(&buf[..n], 111);
            }
        }
        feeder.stop();
        assert!(saw_video, "nenhum RTP de vídeo (96)");
        assert!(saw_audio, "nenhum RTP de som (111)");
    }
}
