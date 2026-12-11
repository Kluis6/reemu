//! Sessão de netplay por rollback: a máquina de estados que recebe "chegou
//! este datagrama", "chegou esta mensagem de controle" e "é hora do próximo
//! frame" e devolve [`Action`]s para o filho executar sobre o core.
//!
//! A sessão não faz I/O e não toca no core. Guarda a fila de inputs, o anel de
//! estados (os bytes quem escreve é o filho, em [`Session::ring_slot`]), os
//! checksums, o RTT e a deriva, e decide o que o filho faz a seguir. Todo
//! número que vem da rede é tratado como hostil: frames, contagens e acks
//! fora do esperado viram, no máximo, um pacote ignorado, nunca um pânico.
//!
//! Janela de redundância: os inputs locais que o peer ainda não confirmou vão
//! do primeiro que falta a ele (`ack + 1`) ao mais novo. Até 16, um datagrama
//! por tick leva todos. Acima disso, dois datagramas por tick: os 16 mais
//! novos, sempre, e um segmento de 16 dos mais velhos, em rodízio do mais
//! velho ao mais novo, de modo que cada segmento sai uma vez a cada `S` ticks.
//! - Só os 16 mais novos deixariam os mais velhos para trás para sempre depois
//!   de um apagão num sentido só (sobram até `16 + 2 × atraso` frames sem
//!   confirmação, e o convidado rodaria esses frames com input previsto, sem
//!   checksum confirmado para acusar).
//! - Só os 16 mais velhos limitariam a fronteira do peer a 16 frames por ida e
//!   volta: a 360 ms de RTT, 608 ticks de stall em 1.320 frames.
//! - Um datagrama só, alternando os segmentos, atrasa o input mais novo em até
//!   um frame. A 360 ms de RTT com atraso 4, a regra de stall deixa cada lado
//!   no máximo 11 frames à frente do input mais novo recebido (2 × 11 = 22
//!   frames de folga contra 21,6 de RTT), e esse frame a mais derruba: 71
//!   ticks de stall, contra 15 com dois datagramas (só os do começo).
//!
//! O custo é um datagrama a mais, de até 84 B, só enquanto a faixa passa de 16.
//!
//! O `ack_frame` é a fronteira contígua (o último frame remoto com todos os
//! anteriores confirmados), não o maior frame recebido: os segmentos chegam
//! fora de ordem, e um ack além de um buraco faria o peer nunca mais mandá-lo.
//! O stall também conta da fronteira contígua, e um peer que passa de 64
//! frames sem confirmar os nossos encerra a partida com
//! `Error(PeerStoppedAcking)`. Um datagrama de input com `current_frame` além
//! de 64 frames do nosso, ou com ack de um input que ainda não mandamos, vale
//! como perdido: aceito, ele prenderia a vantagem local em -128 e a deriva
//! pararia os dois lados para sempre.
//!
//! Ressinc: o convidado que acha um checksum diferente do host pede o estado e
//! fica em stall até ele chegar. Os frames que rodaria estariam errados de
//! qualquer jeito, e parado ele não registra input, então a memória fica
//! limitada sem regra extra; o host para logo depois, pela regra dos 8 frames.
//! O estado tem [`RESYNC_TIMEOUT_US`] (10 s), contados do pedido, para chegar;
//! depois disso a partida encerra com `Error(ResyncTimeout)`. O prazo é em
//! tempo, não em frames: um estado inteiro num stream leva segundos num uplink
//! modesto, e um teto de 64 frames (perto de 1 s) encerrava a partida antes de
//! a ressinc ter chance. O frame servido precisa estar entre o piso de descarte,
//! congelado desde o pedido, e o primeiro frame sem input local nosso (o host
//! não pode ter confirmado além dele; com atraso de input, ele passa do frame
//! atual); fora disso, `Error(ResyncFrameOutOfRange)`. Servido à frente, o
//! convidado salta para ele. A terceira ressinc em 60 s encerra com
//! `Desync`, e os dois lados contam: o convidado os estados que recebe, o host
//! os pedidos que atende.
//!
//! Atraso de input: o host é a autoridade. No Ready ele usa o atraso fixo da
//! própria configuração, se houver, ou o do RTT, e reavalia pelo RTT só
//! enquanto ninguém escolheu um valor. A escolha manual do host vale na hora; a
//! do convidado é um pedido que o host aplica e ecoa. O convidado só muda de
//! atraso pelo que o host manda, então mensagens cruzadas nunca deixam os dois
//! lados com valores trocados.
//!
//! Submódulos: `handshake_flow` (Hello, manifesto, estado inicial, Ready) e
//! `wire` (datagramas, janela, Ping e Pong, checksums de carona).

mod handshake_flow;
#[cfg(test)]
mod tests;
mod wire;

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::checksum::checksum_period;
use crate::drift::DriftController;
use crate::handshake::{check_manifest, Hello, Incompatible, Manifest};
use crate::input::{InputQueue, FUTURE_WINDOW};
use crate::proto::{self, Control, PacketType};
use crate::ring::StateRing;
use crate::{
    Frame, Input, DISCONNECT_AFTER_US, MAX_INPUT_DELAY, MAX_PORTS, MAX_RESYNCS_PER_MINUTE,
    MAX_ROLLBACK, RESYNC_TIMEOUT_US, RING_SLOTS, UNSTABLE_AFTER_US,
};

/// Intervalo entre Pings, em microssegundos.
const PING_EVERY_US: u64 = 1_000_000;
/// Peso de cada amostra nova na média do RTT.
const RTT_ALPHA: f64 = 0.2;
/// Peso de cada observação na média da deriva.
const DRIFT_ALPHA: f32 = 0.1;
/// Checksums locais guardados, e remotos à espera do local do mesmo frame.
const CHECKSUMS_KEPT: usize = 8;
/// Janela da contagem de ressincs, em microssegundos.
const RESYNC_WINDOW_US: u64 = 60_000_000;
/// Frames ao vivo que a média de rollback do HUD cobre (1 s a 60 fps).
const ROLLBACK_AVG_FRAMES: usize = 60;
/// Maior frame inicial (ou de ressinc) aceito do peer: sobram 2^24 frames,
/// 77 horas a 60 fps, antes de o contador estourar.
const MAX_START_FRAME: Frame = Frame::MAX - (1 << 24);

/// Papel do peer na sessão.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Role {
    Host,
    Guest,
}

/// Parâmetros da sessão.
#[derive(Clone, Debug)]
pub struct Config {
    pub role: Role,
    /// Porta deste lado. Por padrão o host é a 0 e o convidado a 1; trocar os
    /// lados é trocar estes números.
    pub local_port: usize,
    /// Portas da partida; a v1 joga sempre com [`MAX_PORTS`].
    pub ports: usize,
    /// Atraso de input preferido, em frames. `None`: automático, decidido pelo
    /// host a partir do RTT no handshake e reavaliado quando o RTT muda.
    /// `Some(n)` no host: fixo desde o handshake (no máximo
    /// [`MAX_INPUT_DELAY`]), sem reavaliação. O convidado ignora o seu: a
    /// escolha dele vira pedido por [`Session::set_input_delay`].
    pub input_delay: Option<u8>,
    /// Período nominal de um frame, em microssegundos.
    pub frame_us: u32,
    /// Tamanho esperado do estado serializado (capacidade do anel e período do checksum).
    pub state_size_hint: usize,
    /// O core expõe `RETRO_MEMORY_SYSTEM_RAM` para o checksum.
    pub has_system_ram: bool,
    /// Teto de rollback; acima de [`MAX_ROLLBACK`] vale [`MAX_ROLLBACK`].
    pub max_rollback: u32,
    /// Host: o conteúdo que vai rodar. O convidado ignora o seu.
    pub manifest: Manifest,
    /// Host: as opções do core. O convidado ignora as suas.
    pub options: Vec<(String, String)>,
}

/// Estado da sessão.
#[derive(Debug, PartialEq)]
pub enum State {
    Handshake,
    Running,
    Stalled,
    Paused,
    Resyncing,
    Ended(EndReason),
}

/// Motivo do encerramento da sessão. Vai no `Bye` para o peer; o app traduz.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EndReason {
    LocalLeft,
    PeerLeft,
    PeerLost,
    Desync,
    /// O handshake recusou a partida; o detalhe diz o que não bateu.
    Incompatible(Incompatible),
    /// A partida não pôde continuar; o tipo diz por quê.
    Error(ErrorKind),
}

/// Causa de um encerramento com [`EndReason::Error`], uma por causa distinta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorKind {
    /// O estado de um rollback ou da ressinc devia estar no anel e não estava:
    /// bug, não rede.
    RingMiss,
    /// O peer passou de [`FUTURE_WINDOW`] frames sem confirmar nossos inputs.
    PeerStoppedAcking,
    /// O estado da ressinc não chegou em [`RESYNC_TIMEOUT_US`].
    ResyncTimeout,
    /// O host serviu a ressinc de um frame fora do que ele podia servir.
    ResyncFrameOutOfRange,
    /// O frame inicial do host está perto demais do topo do contador.
    StartFrameTooHigh,
}

/// Aviso para a UI.
#[derive(Debug, PartialEq)]
pub enum Notice {
    Stalled,
    Resumed,
    Unstable {
        silent_us: u64,
    },
    /// Chegou pacote do peer depois de um [`Notice::Unstable`].
    Stable,
    Desync {
        frame: Frame,
    },
    Resynced {
        frame: Frame,
    },
    PeerPaused {
        by: u8,
    },
    PeerResumed,
    /// Só a versão da biblioteca do core difere entre os lados: a partida
    /// segue, e se o jogo divergir ela ressincroniza. O app monta o aviso.
    VersionWarning {
        local: String,
        remote: String,
    },
    InputDelay(u8),
    /// As portas 0 e 1 foram invertidas; `local_port` é a nova porta deste lado.
    SidesSwapped {
        local_port: u8,
    },
}

/// O que o filho faz a seguir, na ordem em que as ações vêm.
#[derive(Debug, PartialEq)]
pub enum Action {
    /// Host, depois do `ContentOk`: `serialize_state()` normal → [`Session::provide_initial_state`].
    ServeInitialState,
    /// Host, depois do `RequestRom`: ler os bytes da ROM oferecida → [`Session::provide_rom`].
    ServeRom,
    /// Convidado: procurar no índice o conteúdo do manifesto do host → [`Session::provide_content`].
    LookUpContent(Manifest),
    /// Convidado, no handshake: aplicar já estas opções do core, antes do
    /// estado inicial (o `LoadExternalState` vem depois).
    ApplyOptions(Vec<(String, String)>),
    /// Serializar (RUNAHEAD) o estado do início de `frame` em [`Session::ring_slot`].
    SaveState {
        frame: Frame,
    },
    /// Restaurar (RUNAHEAD) o estado de [`Session::state_bytes`].
    LoadState {
        frame: Frame,
    },
    /// Rodar `frame` com estes inputs; `live: false` é headless.
    RunFrame {
        frame: Frame,
        inputs: [Input; MAX_PORTS],
        live: bool,
    },
    /// Hash da RAM (ou do estado) depois de rodar `frame` → [`Session::report_checksum`].
    Checksum {
        frame: Frame,
    },
    /// Datagrama já codificado.
    Send(Vec<u8>),
    /// Mensagem do canal confiável.
    SendControl(Control),
    /// Host, já no estado de `frame`: `serialize_state()` normal → [`Session::provide_resync_state`],
    /// antes do próximo frame ao vivo. Até a resposta, o core está em `frame`, não no frame
    /// atual, e a sessão fica em stall.
    ServeResync {
        frame: Frame,
    },
    /// Convidado: `restore_state()` normal, em contexto NORMAL.
    LoadExternalState {
        frame: Frame,
        bytes: Vec<u8>,
    },
    /// Fração (0,0 a 0,02) a somar ao período do Pacer neste tick.
    Slowdown(f32),
    /// Não avance o frame neste tick.
    Stall,
    Notify(Notice),
    Ended(EndReason),
}

/// Números da partida para o HUD.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    pub frame: Frame,
    pub rtt_us: u32,
    /// Média móvel dos últimos 60 frames ao vivo: frames re-simulados por
    /// rollback, por frame (0 nos frames sem rollback). Mostra o agora, não a
    /// partida inteira.
    pub rollback_frames_avg: f32,
    /// Rollback mais fundo da partida, em frames.
    pub rollback_max: u32,
    /// Vezes que a sessão entrou em stall.
    pub stalls: u32,
    pub resyncs: u32,
    pub input_delay: u8,
    pub drift_frames: f32,
    /// Tempo desde o último pacote do peer, em µs, no instante da chamada mais
    /// recente com relógio (`tick`, `receive`, `receive_control`).
    pub silent_us: u64,
    /// Datagramas de input descartados por trazer frame ou ack impossível.
    pub dropped_packets: u32,
}

#[derive(Default)]
struct Counters {
    /// Frames re-simulados por rollback em cada um dos últimos frames ao vivo.
    rollback_window: VecDeque<u32>,
    rollback_window_sum: u64,
    /// Frames re-simulados desde o último frame ao vivo.
    rollback_since_live: u32,
    rollback_max: u32,
    stalls: u32,
    resyncs: u32,
    dropped_packets: u32,
}

/// A sessão de um lado da partida.
pub struct Session {
    cfg: Config,
    local_port: usize,
    remote_port: usize,
    max_rollback: u32,
    period: Frame,
    state: State,

    // Handshake.
    local_hello: Option<Hello>,
    /// Hello do peer que chegou antes do `begin`.
    early_hello: Option<Hello>,
    /// Convidado: manifesto do host, até o filho dizer se tem o conteúdo.
    host_manifest: Option<Manifest>,
    peer_options: Vec<(String, String)>,

    // Frames.
    /// O frame inicial já é conhecido (o host serviu o estado, o convidado o recebeu).
    started: bool,
    start: Frame,
    /// Próximo frame a rodar ao vivo.
    current: Frame,
    input_delay: u8,
    /// Host: o atraso foi escolhido (na configuração, por ele ou a pedido do
    /// convidado) e o RTT não o muda mais.
    delay_manual: bool,
    queue: InputQueue,
    ring: StateRing,
    /// Inputs usados em cada frame simulado, de `used_base` a `current - 1`:
    /// é o que decide o rollback.
    used: VecDeque<[Input; MAX_PORTS]>,
    used_base: Frame,
    /// Primeiro frame em que alguma porta não está confirmada (cache da fila).
    first_unconfirmed: Frame,
    discard_floor: Frame,
    /// Último frame com input local registrado, e esse input.
    last_local: Option<(Frame, Input)>,
    pending_rollback: Option<Frame>,
    stalled: bool,
    /// Convidado: instante do pedido de ressinc, enquanto espera o estado do host.
    awaiting_resync: Option<u64>,
    /// Host: frame do `ServeResync` à espera de `provide_resync_state`.
    serving_resync: Option<Frame>,

    // Rede.
    /// Último frame nosso que o peer confirmou (o `ack_frame` dele).
    remote_ack: Option<Frame>,
    /// Primeiro frame da porta remota que falta para a confirmação contígua:
    /// o nosso `ack_frame` é o anterior a ele.
    remote_frontier: Frame,
    /// Vez de cada segmento da janela quando há mais de 16 inputs sem ack.
    segment_turn: u32,
    /// Maior `current_frame` visto do peer.
    remote_current: Frame,
    drift: DriftController,
    slowdown: f32,
    drift_stall: bool,
    drift_frames: f32,
    /// Instante mais recente que o filho informou (`begin`, `tick`, `receive`,
    /// `receive_control`): o relógio das chamadas que não recebem um.
    now_us: u64,
    last_received_us: u64,
    unstable_notified: bool,
    /// `None` até o `begin`.
    next_ping_us: Option<u64>,
    rtt_us: Option<f64>,
    /// RTT da última decisão automática de atraso (host).
    rtt_eval_base: u32,

    // Checksums e ressinc.
    /// (frame, checksum) locais, em ordem de frame.
    checksums: VecDeque<(Frame, u32)>,
    /// (frame, checksum) do peer à espera do local confirmado do mesmo frame.
    remote_checksums: VecDeque<(Frame, u32)>,
    last_sent_checksum: Option<Frame>,
    resync_times: VecDeque<u64>,
    rom_served: bool,
    /// Histórico monotônico `(effective_frame, swapped)` das inversões de porta.
    swaps: VecDeque<(Frame, bool)>,

    counters: Counters,
}

impl Session {
    pub fn new(cfg: Config) -> Self {
        // v1: duas portas; `cfg.ports` só ganha sentido com mais jogadores.
        let local_port = cfg.local_port.min(MAX_PORTS - 1);
        Self {
            local_port,
            remote_port: MAX_PORTS - 1 - local_port,
            max_rollback: cfg.max_rollback.min(MAX_ROLLBACK),
            period: checksum_period(cfg.has_system_ram, cfg.state_size_hint),
            state: State::Handshake,
            local_hello: None,
            early_hello: None,
            host_manifest: None,
            peer_options: Vec::new(),
            started: false,
            start: 0,
            current: 0,
            // O convidado começa com 0 e fica com o que o host mandar.
            input_delay: match cfg.role {
                Role::Host => cfg.input_delay.map_or(0, |n| n.min(MAX_INPUT_DELAY)),
                Role::Guest => 0,
            },
            delay_manual: cfg.role == Role::Host && cfg.input_delay.is_some(),
            queue: InputQueue::new(MAX_PORTS),
            ring: StateRing::new(RING_SLOTS, cfg.state_size_hint),
            used: VecDeque::new(),
            used_base: 0,
            first_unconfirmed: 0,
            discard_floor: 0,
            last_local: None,
            pending_rollback: None,
            stalled: false,
            awaiting_resync: None,
            serving_resync: None,
            remote_ack: None,
            remote_frontier: 0,
            segment_turn: 0,
            remote_current: 0,
            drift: DriftController::new(DRIFT_ALPHA),
            slowdown: 0.0,
            drift_stall: false,
            drift_frames: 0.0,
            now_us: 0,
            last_received_us: 0,
            unstable_notified: false,
            next_ping_us: None,
            rtt_us: None,
            rtt_eval_base: 0,
            checksums: VecDeque::new(),
            remote_checksums: VecDeque::new(),
            last_sent_checksum: None,
            resync_times: VecDeque::new(),
            rom_served: false,
            swaps: VecDeque::new(),
            counters: Counters::default(),
            cfg,
        }
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// Próximo frame a rodar ao vivo.
    pub fn current_frame(&self) -> Frame {
        self.current
    }

    /// Convidado: as opções do core que o host mandou.
    pub fn peer_options(&self) -> &[(String, String)] {
        &self.peer_options
    }

    pub fn stats(&self) -> Stats {
        let c = &self.counters;
        let rollback_frames_avg = if c.rollback_window.is_empty() {
            0.0
        } else {
            c.rollback_window_sum as f32 / c.rollback_window.len() as f32
        };
        Stats {
            frame: self.current,
            rtt_us: self.rtt(),
            rollback_frames_avg,
            rollback_max: c.rollback_max,
            stalls: c.stalls,
            resyncs: c.resyncs,
            input_delay: self.input_delay,
            drift_frames: self.drift_frames,
            silent_us: self.now_us.saturating_sub(self.last_received_us),
            dropped_packets: c.dropped_packets,
        }
    }

    /// Buffer (vazio, com a capacidade preservada) para o estado do início de `frame`.
    pub fn ring_slot(&mut self, frame: Frame) -> &mut Vec<u8> {
        self.ring.slot_for(frame)
    }

    /// Estado do início de `frame`, se ainda estiver no anel.
    pub fn state_bytes(&self, frame: Frame) -> Option<&[u8]> {
        self.ring.get(frame)
    }

    /// Começa o handshake: manda o Hello e liga o relógio do Ping e do silêncio.
    pub fn begin(&mut self, hello: Hello, now_us: u64, out: &mut Vec<Action>) {
        if self.local_hello.is_some() || self.is_ended() {
            return;
        }
        self.clock(now_us);
        self.last_received_us = now_us;
        self.next_ping_us = Some(now_us);
        out.push(Action::SendControl(Control::Hello(hello.clone())));
        self.local_hello = Some(hello);
        if let Some(remote) = self.early_hello.take() {
            self.on_hello(remote, out);
        }
    }

    /// "É hora do próximo frame." Chame uma vez por período de frame em todo
    /// estado, inclusive Handshake, Paused, Stalled e Resyncing, até o
    /// `Ended`: a detecção de silêncio, a cadência do Ping e o prazo da
    /// ressinc só andam aqui. Fora de Running, Stalled e Resyncing, nenhum
    /// frame roda e `local_input` é ignorado.
    pub fn tick(&mut self, local_input: Input, now_us: u64, out: &mut Vec<Action>) {
        if self.is_ended() || self.next_ping_us.is_none() {
            return;
        }
        self.clock(now_us);
        let silent_us = now_us.saturating_sub(self.last_received_us);
        if silent_us >= DISCONNECT_AFTER_US {
            self.finish(EndReason::PeerLost, false, out);
            return;
        }
        if silent_us >= UNSTABLE_AFTER_US && !self.unstable_notified {
            self.unstable_notified = true;
            out.push(Action::Notify(Notice::Unstable { silent_us }));
        }
        let resync_expired = self
            .awaiting_resync
            .is_some_and(|asked| self.now_us.saturating_sub(asked) >= RESYNC_TIMEOUT_US);
        if resync_expired {
            self.finish(EndReason::Error(ErrorKind::ResyncTimeout), true, out);
            return;
        }
        self.ping(now_us, out);
        if matches!(
            self.state,
            State::Running | State::Stalled | State::Resyncing
        ) {
            self.advance(local_input, out);
        }
    }

    /// Um datagrama chegou.
    pub fn receive(&mut self, datagram: &[u8], now_us: u64, out: &mut Vec<Action>) {
        if self.is_ended() || self.next_ping_us.is_none() {
            return;
        }
        self.clock(now_us);
        let Ok(packet) = proto::decode(datagram) else {
            return;
        };
        self.heard(now_us, out);
        match packet.kind {
            PacketType::Ping => {
                if let Some(sent) = packet.ping_us {
                    out.push(Action::Send(self.encode_ping(PacketType::Pong, sent)));
                }
            }
            PacketType::Pong => self.on_pong(packet.ping_us, now_us, out),
            PacketType::Input => self.on_input(&packet, out),
            // A v1 pede ressinc pelo canal de controle.
            PacketType::ResyncReq => {}
        }
    }

    /// Uma mensagem do canal confiável chegou.
    pub fn receive_control(&mut self, msg: Control, now_us: u64, out: &mut Vec<Action>) {
        if self.is_ended() {
            return;
        }
        self.clock(now_us);
        self.heard(now_us, out);
        match msg {
            Control::Hello(remote) => self.on_hello(remote, out),
            Control::Manifest(manifest) => self.on_manifest(manifest, out),
            Control::RequestRom => self.on_request_rom(out),
            Control::Rom { .. } => {}
            Control::ContentOk => self.on_content_ok(out),
            Control::Options(options) => self.on_options(options, out),
            Control::State { frame, bytes } => self.on_initial_state(frame, bytes, out),
            Control::Ready { rtt_us } => self.on_ready(rtt_us, out),
            Control::InputDelay { frames, manual } => self.on_input_delay(frames, manual, out),
            Control::Pause { on, by } => self.on_pause(on, by, out),
            Control::ResyncReq { .. } => self.on_resync_request(out),
            Control::ResyncState { frame, bytes } => self.on_resync_state(frame, bytes, out),
            Control::SwapSidesReq => self.on_swap_sides_req(out),
            Control::SwapSides {
                effective_frame,
                swapped,
            } => self.on_swap_sides(effective_frame, swapped, out),
            Control::Bye { reason } => self.finish(peer_reason(reason), false, out),
        }
    }

    /// O filho calculou o checksum do estado depois de rodar `frame`. As ações
    /// devolvidas rodam antes das que restavam no lote em curso.
    pub fn report_checksum(&mut self, frame: Frame, checksum: u32, out: &mut Vec<Action>) {
        if self.is_ended() || !self.started {
            return;
        }
        // Um rollback pendente vai recalcular este frame.
        if self.pending_rollback.is_some_and(|target| frame >= target) {
            return;
        }
        match self.checksums.iter().position(|&(f, _)| f >= frame) {
            Some(i) if self.checksums[i].0 == frame => self.checksums[i].1 = checksum,
            Some(i) => self.checksums.insert(i, (frame, checksum)),
            None => self.checksums.push_back((frame, checksum)),
        }
        while self.checksums.len() > CHECKSUMS_KEPT {
            self.checksums.pop_front();
        }
        self.compare_checksums(out);
    }

    /// Convidado, depois de `LookUpContent`: o que o índice achou (`None` = não
    /// tem a ROM). As ações devolvidas rodam antes das que restavam no lote em
    /// curso.
    pub fn provide_content(&mut self, found: Option<Manifest>, out: &mut Vec<Action>) {
        if self.is_ended() || self.cfg.role != Role::Guest || self.state != State::Handshake {
            return;
        }
        let Some(host) = &self.host_manifest else {
            return;
        };
        match check_manifest(host, found.as_ref()) {
            Ok(()) => out.push(Action::SendControl(Control::ContentOk)),
            Err(why) => self.finish(EndReason::Incompatible(why), true, out),
        }
    }

    /// Host, depois de `ServeRom`: envia o manifesto, as opções atuais e os
    /// bytes da ROM oferecida (respeitando `MAX_ROM_OFFER_BYTES`).
    pub fn provide_rom(&mut self, bytes: Vec<u8>, out: &mut Vec<Action>) {
        if self.is_ended()
            || self.cfg.role != Role::Host
            || self.state != State::Handshake
            || self.started
        {
            return;
        }
        if bytes.is_empty() || bytes.len() as u64 > crate::MAX_ROM_OFFER_BYTES {
            self.finish(EndReason::Incompatible(Incompatible::Content), true, out);
            return;
        }
        out.push(Action::SendControl(Control::Manifest(
            self.cfg.manifest.clone(),
        )));
        out.push(Action::SendControl(Control::Options(
            self.cfg.options.clone(),
        )));
        out.push(Action::SendControl(Control::Rom { bytes }));
    }

    /// Host, depois de `ServeInitialState`: o estado do início de `frame` em
    /// contexto normal e as opções do core → `SendControl(State)`, precedido de
    /// `SendControl(Options)` se as opções mudaram desde o manifesto. `frame`
    /// vira o primeiro frame da partida. As ações devolvidas rodam antes das
    /// que restavam no lote em curso.
    pub fn provide_initial_state(
        &mut self,
        frame: Frame,
        bytes: Vec<u8>,
        options: Vec<(String, String)>,
        out: &mut Vec<Action>,
    ) {
        if self.is_ended()
            || self.cfg.role != Role::Host
            || self.state != State::Handshake
            || self.started
        {
            return;
        }
        if options != self.cfg.options {
            out.push(Action::SendControl(Control::Options(options.clone())));
            self.cfg.options = options;
        }
        out.push(Action::SendControl(Control::State { frame, bytes }));
        self.start_match(frame);
    }

    /// Host, depois de `ServeResync` e antes do próximo frame ao vivo: o estado
    /// do início de `frame` em contexto normal → `SendControl(ResyncState)` e a
    /// re-simulação até o frame atual. As ações devolvidas rodam antes das que
    /// restavam no lote em curso.
    pub fn provide_resync_state(&mut self, frame: Frame, bytes: Vec<u8>, out: &mut Vec<Action>) {
        if self.is_ended() || self.serving_resync != Some(frame) {
            return;
        }
        self.serving_resync = None;
        self.counters.resyncs += 1;
        out.push(Action::SendControl(Control::ResyncState { frame, bytes }));
        let until = self.current;
        self.resimulate(frame, until, out);
    }

    /// Escolha manual do atraso de input, em frames (0 a [`MAX_INPUT_DELAY`]).
    /// No host vale na hora e vai para o convidado. No convidado, já na
    /// partida, é um pedido ao host: nada muda aqui até o host ecoar o valor.
    /// Depois de uma escolha manual, de qualquer lado, o RTT não muda mais o
    /// atraso.
    pub fn set_input_delay(&mut self, frames: u8, out: &mut Vec<Action>) {
        if self.is_ended() {
            return;
        }
        let frames = frames.min(MAX_INPUT_DELAY);
        match self.cfg.role {
            Role::Host => {
                self.delay_manual = true;
                self.change_input_delay(frames, out);
            }
            Role::Guest if self.in_match() => {
                out.push(Action::SendControl(Control::InputDelay {
                    frames,
                    manual: true,
                }));
            }
            Role::Guest => {}
        }
    }

    /// Pausa ou retoma a partida dos dois lados.
    pub fn set_paused(&mut self, on: bool, out: &mut Vec<Action>) {
        if !self.in_match() || on == (self.state == State::Paused) {
            return;
        }
        out.push(Action::SendControl(Control::Pause {
            on,
            by: self.active_local_port(),
        }));
        if on {
            self.state = State::Paused;
        } else {
            self.resume();
        }
    }

    /// Inverte as portas 0 e 1 entre os dois jogadores. O host agenda o frame
    /// futuro em que a troca vale e manda ao convidado; no convidado vira um
    /// pedido ao host, evitando divergência em cliques simultâneos.
    pub fn swap_sides(&mut self, out: &mut Vec<Action>) {
        if !self.in_match() {
            return;
        }
        match self.cfg.role {
            Role::Host => self.apply_host_swap(out),
            Role::Guest => out.push(Action::SendControl(Control::SwapSidesReq)),
        }
    }

    /// Porta do controle deste lado após a última troca agendada (0 = P1, 1 = P2).
    pub fn active_local_port(&self) -> u8 {
        let port = if self.latest_swapped() {
            self.remote_port
        } else {
            self.local_port
        };
        port as u8
    }

    /// Sai da partida.
    pub fn leave(&mut self, out: &mut Vec<Action>) {
        self.finish(EndReason::LocalLeft, true, out);
    }

    // ---- Estado ----

    fn is_ended(&self) -> bool {
        matches!(self.state, State::Ended(_))
    }

    /// Já passou do handshake e ainda não acabou.
    fn in_match(&self) -> bool {
        matches!(
            self.state,
            State::Running | State::Stalled | State::Paused | State::Resyncing
        )
    }

    fn finish(&mut self, reason: EndReason, tell_peer: bool, out: &mut Vec<Action>) {
        if self.is_ended() {
            return;
        }
        if tell_peer {
            out.push(Action::SendControl(Control::Bye {
                reason: reason.clone(),
            }));
        }
        self.state = State::Ended(reason.clone());
        out.push(Action::Ended(reason));
    }

    /// Volta da pausa para o estado em que a partida estaria.
    fn resume(&mut self) {
        self.state = if self.awaiting_resync.is_some() {
            State::Resyncing
        } else if self.stalled {
            State::Stalled
        } else {
            State::Running
        };
    }

    /// Guarda o instante mais recente que o filho informou.
    fn clock(&mut self, now_us: u64) {
        self.now_us = self.now_us.max(now_us);
    }

    /// Chegou algo do peer: zera o silêncio e, depois de um aviso de
    /// instabilidade, avisa que a conexão voltou.
    fn heard(&mut self, now_us: u64, out: &mut Vec<Action>) {
        self.last_received_us = self.last_received_us.max(now_us);
        if self.unstable_notified {
            self.unstable_notified = false;
            out.push(Action::Notify(Notice::Stable));
        }
    }

    fn rtt(&self) -> u32 {
        self.rtt_us
            .map_or(0, |rtt| rtt.round().clamp(0.0, f64::from(u32::MAX)) as u32)
    }

    // ---- Frames ----

    /// Um tick em Running, Stalled ou Resyncing.
    fn advance(&mut self, local_input: Input, out: &mut Vec<Action>) {
        // Esperando o estado da ressinc (convidado) ou a resposta ao
        // `ServeResync` (host), nada roda e nenhum input entra: a fila e o anel
        // não crescem enquanto isso.
        let serving = self.serving_resync.is_some();
        let stall = self.awaiting_resync.is_some() || serving || self.must_stall();
        if !stall {
            self.register_local(local_input);
            self.refresh_confirmed();
        }
        if self.peer_stopped_acking() {
            self.finish(EndReason::Error(ErrorKind::PeerStoppedAcking), true, out);
            return;
        }
        // Servindo a ressinc, o core está no frame servido; o rollback espera a resposta.
        if !serving && !self.run_pending_rollback(out) {
            return;
        }
        if stall {
            out.push(Action::Stall);
            if !self.stalled {
                self.stalled = true;
                self.counters.stalls += 1;
                out.push(Action::Notify(Notice::Stalled));
            }
            if self.awaiting_resync.is_none() {
                self.state = State::Stalled;
            }
        } else {
            if self.stalled {
                self.stalled = false;
                out.push(Action::Notify(Notice::Resumed));
            }
            self.resume();
            self.run_live_frame(out);
        }
        self.send_inputs(out);
        if self.slowdown > 0.0 {
            out.push(Action::Slowdown(self.slowdown));
        }
    }

    /// Mais de `max_rollback` frames à frente da fronteira contígua (o último
    /// frame com todas as portas confirmadas), ou a deriva mandando parar. A
    /// fronteira, e não o maior frame recebido: um frame que falta segura o
    /// rollback nele, e o anel só guarda os últimos 16.
    fn must_stall(&self) -> bool {
        let frontier = i64::from(self.first_unconfirmed) - 1;
        i64::from(self.current) - frontier > i64::from(self.max_rollback) || self.drift_stall
    }

    /// O peer não confirma nossos inputs há mais de [`FUTURE_WINDOW`] frames:
    /// ou parou de mandar ack, ou mente, e a fila local cresceria sem fim.
    fn peer_stopped_acking(&self) -> bool {
        let Some((newest, _)) = self.last_local else {
            return false;
        };
        let acked = self.remote_ack.map_or(i64::from(self.start) - 1, i64::from);
        i64::from(newest) - acked > i64::from(FUTURE_WINDOW)
    }

    /// Registra o input local em `current + input_delay`. Se o atraso subiu, os
    /// frames do meio recebem o último input local; se desceu, o input deste
    /// tick é descartado até o registro alcançar o último frame já registrado.
    fn register_local(&mut self, input: Input) {
        let target = self.current.saturating_add(Frame::from(self.input_delay));
        let (from, fill) = match self.last_local {
            Some((frame, _)) if target <= frame => return,
            Some((frame, last)) => (frame.saturating_add(1), last),
            None => (self.start, 0),
        };
        for frame in from..target {
            self.queue
                .add_confirmed(self.local_port, frame, fill, self.current);
        }
        self.queue
            .add_confirmed(self.local_port, target, input, self.current);
        self.last_local = Some((target, input));
    }

    fn swapped_at(&self, frame: Frame) -> bool {
        self.swaps
            .iter()
            .rev()
            .find(|&&(eff, _)| frame >= eff)
            .is_some_and(|&(_, s)| s)
    }

    fn latest_swapped(&self) -> bool {
        self.swaps.back().is_some_and(|&(_, s)| s)
    }

    pub(super) fn local_port_at(&self, frame: Frame) -> usize {
        if self.swapped_at(frame) {
            self.remote_port
        } else {
            self.local_port
        }
    }

    pub(super) fn remote_port_at(&self, frame: Frame) -> usize {
        MAX_PORTS - 1 - self.local_port_at(frame)
    }

    fn inputs_for(&self, frame: Frame) -> [Input; MAX_PORTS] {
        let local = self.queue.input_for(self.local_port, frame).0;
        let remote = self.queue.input_for(self.remote_port, frame).0;
        let lp = self.local_port_at(frame);
        let mut inputs = [0; MAX_PORTS];
        inputs[lp] = local;
        inputs[MAX_PORTS - 1 - lp] = remote;
        inputs
    }

    fn record_used(&mut self, frame: Frame, inputs: [Input; MAX_PORTS]) {
        let Some(index) = frame.checked_sub(self.used_base) else {
            return;
        };
        let index = index as usize;
        if let Some(slot) = self.used.get_mut(index) {
            *slot = inputs;
            return;
        }
        if index > self.used.len() {
            // Lacuna não acontece com frames em sequência; recomeça daqui.
            self.used.clear();
            self.used_base = frame;
        }
        self.used.push_back(inputs);
    }

    fn run_live_frame(&mut self, out: &mut Vec<Action>) {
        let c = &mut self.counters;
        let depth = std::mem::take(&mut c.rollback_since_live);
        c.rollback_window.push_back(depth);
        c.rollback_window_sum += u64::from(depth);
        if c.rollback_window.len() > ROLLBACK_AVG_FRAMES {
            c.rollback_window_sum -= c.rollback_window.pop_front().map_or(0, u64::from);
        }
        let frame = self.current;
        if frame >= self.first_unconfirmed {
            out.push(Action::SaveState { frame });
        }
        let inputs = self.inputs_for(frame);
        self.record_used(frame, inputs);
        out.push(Action::RunFrame {
            frame,
            inputs,
            live: true,
        });
        if frame.is_multiple_of(self.period) {
            out.push(Action::Checksum { frame });
        }
        self.current = frame.saturating_add(1);
        self.refresh_confirmed();
    }

    /// Roda headless `from..until`, salvando o estado dos frames que ainda podem voltar.
    fn resimulate(&mut self, from: Frame, until: Frame, out: &mut Vec<Action>) {
        for frame in from..until {
            if frame >= self.first_unconfirmed {
                out.push(Action::SaveState { frame });
            }
            let inputs = self.inputs_for(frame);
            self.record_used(frame, inputs);
            out.push(Action::RunFrame {
                frame,
                inputs,
                live: false,
            });
            if frame.is_multiple_of(self.period) {
                out.push(Action::Checksum { frame });
            }
        }
    }

    /// Executa o rollback pendente. Devolve `false` se a sessão encerrou.
    fn run_pending_rollback(&mut self, out: &mut Vec<Action>) -> bool {
        let Some(target) = self.pending_rollback.take() else {
            return true;
        };
        if target >= self.current {
            return true;
        }
        if self.ring.get(target).is_none() {
            // O estado devia estar no anel: é bug, não rede.
            self.finish(EndReason::Error(ErrorKind::RingMiss), true, out);
            return false;
        }
        out.push(Action::LoadState { frame: target });
        let depth = self.current - target;
        let c = &mut self.counters;
        c.rollback_since_live = c.rollback_since_live.saturating_add(depth);
        c.rollback_max = c.rollback_max.max(depth);
        let until = self.current;
        self.resimulate(target, until, out);
        true
    }

    fn schedule_rollback(&mut self, frame: Frame) {
        self.pending_rollback = Some(self.pending_rollback.map_or(frame, |p| p.min(frame)));
        // Os checksums daqui em diante foram calculados com a predição errada.
        self.checksums.retain(|&(f, _)| f < frame);
    }

    /// Atualiza o primeiro frame não confirmado e solta o que não volta mais:
    /// `used` dos frames confirmados e os inputs que nem a re-simulação, nem a
    /// predição, nem a janela de redundância vão pedir.
    fn refresh_confirmed(&mut self) {
        self.first_unconfirmed = self.queue.first_unconfirmed(self.first_unconfirmed);
        while self.used_base < self.first_unconfirmed && self.used.pop_front().is_some() {
            self.used_base += 1;
        }
        let unacked = self
            .remote_ack
            .map_or(self.start, |ack| ack.saturating_add(1))
            .max(self.start);
        // Convidado: o host serve a ressinc no máximo do frame atual dele, que é
        // pelo menos `remote_current - atraso + 1`; a re-simulação parte dali.
        let resync_from = match self.cfg.role {
            Role::Guest => self
                .remote_current
                .saturating_sub(Frame::from(MAX_INPUT_DELAY)),
            Role::Host => Frame::MAX,
        };
        // O rollback pendente re-simula do alvo em diante, mesmo já confirmado; e
        // o frame anterior fica: é dele que sai a predição do primeiro não confirmado.
        let floor = self
            .first_unconfirmed
            .min(self.current)
            .min(unacked)
            .min(self.pending_rollback.unwrap_or(Frame::MAX))
            .min(resync_from)
            .saturating_sub(1);
        // Esperando a ressinc, o piso fica onde estava quando o pedido saiu: o
        // host serve no máximo do frame atual dele, e o estado pode chegar bem
        // depois dos datagramas (é um estado inteiro num stream).
        if floor > self.discard_floor && self.awaiting_resync.is_none() {
            self.queue.discard_before(floor);
            self.discard_floor = floor;
            while self.swaps.len() >= 2 && self.swaps[1].0 <= self.discard_floor {
                self.swaps.pop_front();
            }
        }
    }

    // ---- Controle durante a partida ----

    /// Aplica o atraso e manda ao convidado; só o host chama.
    fn change_input_delay(&mut self, frames: u8, out: &mut Vec<Action>) {
        self.input_delay = frames;
        out.push(Action::SendControl(Control::InputDelay {
            frames,
            manual: self.delay_manual,
        }));
        out.push(Action::Notify(Notice::InputDelay(frames)));
    }

    /// No host, um pedido manual do convidado: aplica e ecoa. No convidado, o
    /// atraso que o host decidiu. Só as mensagens do host mudam o valor do
    /// convidado, então dois pedidos cruzados terminam com o mesmo atraso dos
    /// dois lados.
    fn on_input_delay(&mut self, frames: u8, manual: bool, out: &mut Vec<Action>) {
        let frames = frames.min(MAX_INPUT_DELAY);
        match self.cfg.role {
            Role::Host => {
                // O convidado só pede valor fixo; um pedido "automático" não existe na v1.
                if manual && self.in_match() {
                    self.delay_manual = true;
                    self.change_input_delay(frames, out);
                }
            }
            Role::Guest => {
                self.input_delay = frames;
                if self.in_match() {
                    out.push(Action::Notify(Notice::InputDelay(frames)));
                }
            }
        }
    }

    fn on_pause(&mut self, on: bool, by: u8, out: &mut Vec<Action>) {
        if !self.in_match() {
            return;
        }
        if on && self.state != State::Paused {
            self.state = State::Paused;
            out.push(Action::Notify(Notice::PeerPaused { by }));
        } else if !on && self.state == State::Paused {
            self.resume();
            out.push(Action::Notify(Notice::PeerResumed));
        }
    }

    fn apply_host_swap(&mut self, out: &mut Vec<Action>) {
        let horizon = self
            .current
            .max(self.remote_current)
            .saturating_add(Frame::from(self.input_delay))
            .saturating_add(self.max_rollback)
            .saturating_add(2);
        let min_next = self
            .swaps
            .back()
            .map_or(self.start, |&(f, _)| f.saturating_add(1));
        let effective_frame = horizon.max(min_next);
        let swapped = !self.latest_swapped();
        self.swaps.push_back((effective_frame, swapped));
        out.push(Action::SendControl(Control::SwapSides {
            effective_frame,
            swapped,
        }));
        out.push(Action::Notify(Notice::SidesSwapped {
            local_port: self.active_local_port(),
        }));
    }

    fn on_swap_sides_req(&mut self, out: &mut Vec<Action>) {
        if self.cfg.role == Role::Host && self.in_match() {
            self.apply_host_swap(out);
        }
    }

    fn on_swap_sides(&mut self, effective_frame: Frame, swapped: bool, out: &mut Vec<Action>) {
        if self.cfg.role != Role::Guest || !self.in_match() || effective_frame > MAX_START_FRAME {
            return;
        }
        if self
            .swaps
            .back()
            .is_some_and(|&(f, _)| effective_frame <= f)
        {
            return;
        }
        self.swaps.push_back((effective_frame, swapped));
        if effective_frame < self.current {
            if self.ring.get(effective_frame).is_some() {
                self.schedule_rollback(effective_frame);
            } else if self.awaiting_resync.is_none() {
                out.push(Action::SendControl(Control::ResyncReq {
                    frame: self.first_unconfirmed,
                }));
                self.awaiting_resync = Some(self.now_us);
                if self.state != State::Paused {
                    self.state = State::Resyncing;
                }
            }
        }
        out.push(Action::Notify(Notice::SidesSwapped {
            local_port: self.active_local_port(),
        }));
    }

    /// Conta uma ressinc agora e devolve `true` se ela é a que encerra a
    /// partida (a de número [`MAX_RESYNCS_PER_MINUTE`] em 60 s).
    fn count_resync(&mut self) -> bool {
        let now = self.now_us;
        while self
            .resync_times
            .front()
            .is_some_and(|&t| now.saturating_sub(t) >= RESYNC_WINDOW_US)
        {
            self.resync_times.pop_front();
        }
        self.resync_times.push_back(now);
        self.resync_times.len() >= MAX_RESYNCS_PER_MINUTE as usize
    }

    /// Host: serve o estado do primeiro frame não confirmado, o único que só
    /// depende de inputs confirmados. O frame pedido pelo convidado é ignorado.
    /// O host também conta os pedidos: um convidado que pede sem parar não
    /// ganha estados inteiros sem limite.
    fn on_resync_request(&mut self, out: &mut Vec<Action>) {
        if self.cfg.role != Role::Host || !self.in_match() || self.serving_resync.is_some() {
            return;
        }
        if self.count_resync() {
            self.finish(EndReason::Desync, true, out);
            return;
        }
        // O estado no anel precisa estar corrigido antes de cruzar o fio.
        if !self.run_pending_rollback(out) {
            return;
        }
        let frame = self.first_unconfirmed.min(self.current);
        if frame < self.current {
            if self.ring.get(frame).is_none() {
                self.finish(EndReason::Error(ErrorKind::RingMiss), true, out);
                return;
            }
            out.push(Action::LoadState { frame });
        }
        self.serving_resync = Some(frame);
        out.push(Action::ServeResync { frame });
    }

    /// Convidado: carrega o estado do host e re-simula até onde estava. Um
    /// estado que ninguém pediu é ignorado.
    fn on_resync_state(&mut self, frame: Frame, bytes: Vec<u8>, out: &mut Vec<Action>) {
        if self.cfg.role != Role::Guest || !self.in_match() || self.awaiting_resync.is_none() {
            return;
        }
        let until = self.current;
        // O host serve do primeiro frame que ele não confirmou, ou do atual
        // dele: nunca abaixo do piso, congelado desde o pedido, e nunca além do
        // primeiro frame sem input local nosso. Esse pode passar do frame atual
        // (o atraso põe o input à frente), e parado não registramos mais nada.
        let newest = self
            .last_local
            .map_or(until, |(frame, _)| frame.saturating_add(1))
            .max(until);
        if frame > MAX_START_FRAME || frame < self.discard_floor || frame > newest {
            self.finish(
                EndReason::Error(ErrorKind::ResyncFrameOutOfRange),
                true,
                out,
            );
            return;
        }
        self.counters.resyncs += 1;
        if self.count_resync() {
            self.finish(EndReason::Desync, true, out);
            return;
        }
        out.push(Action::LoadExternalState { frame, bytes });
        self.ring.clear();
        self.current = frame;
        self.used.clear();
        self.used_base = frame;
        self.pending_rollback = None;
        self.checksums.clear();
        self.awaiting_resync = None;
        self.resimulate(frame, until, out);
        self.current = until.max(frame);
        self.refresh_confirmed();
        if self.state == State::Resyncing {
            self.resume();
        }
        out.push(Action::Notify(Notice::Resynced { frame }));
    }
}

/// Como o motivo do `Bye` do peer aparece deste lado.
fn peer_reason(reason: EndReason) -> EndReason {
    match reason {
        EndReason::LocalLeft | EndReason::PeerLeft => EndReason::PeerLeft,
        other => other,
    }
}
