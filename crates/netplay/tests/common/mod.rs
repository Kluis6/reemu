//! Pares simulados dos testes da sessão: a máquina falsa, o link com atraso,
//! jitter, perda e reordenação, e o driver que executa cada `Action` como o
//! filho vai executar no PR seguinte. O `apply` daqui é o modelo a copiar.

use std::collections::{BTreeMap, VecDeque};

use netplay::checksum::xxh32;
use netplay::handshake::{Hello, Manifest};
use netplay::proto::{self, Control, PacketType};
use netplay::{
    Action, Config, EndReason, Frame, Input, Notice, Role, Session, State, Stats, MAX_ROLLBACK,
    PROTOCOL_VERSION,
};

/// Período de um frame a 60 fps, em microssegundos.
pub const FRAME_US: u32 = 16_667;

/// Frames jogados depois do fim da partida, com os inputs congelados e o link
/// curado, para que toda predição pendente se resolva antes de comparar.
const SETTLE_FRAMES: Frame = 120;

/// xorshift64* com a semente dada (0 vira 1).
pub fn xorshift(seed: u64) -> impl FnMut() -> u64 {
    let mut s = seed.max(1);
    move || {
        s ^= s >> 12;
        s ^= s << 25;
        s ^= s >> 27;
        s.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

/// O "core" dos testes: um acumulador que depende de cada input e do frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Machine {
    pub frame: u32,
    pub acc: u64,
}

impl Machine {
    pub fn run(&mut self, inputs: [u32; 2]) {
        let mixed = (u64::from(inputs[0]) << 32) | (u64::from(inputs[1]) ^ u64::from(self.frame));
        self.acc = self
            .acc
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(mixed);
        self.frame += 1;
    }

    /// 12 bytes: frame (u32) e acumulador (u64), little-endian.
    pub fn serialize(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(12);
        bytes.extend_from_slice(&self.frame.to_le_bytes());
        bytes.extend_from_slice(&self.acc.to_le_bytes());
        bytes
    }

    pub fn restore(&mut self, bytes: &[u8]) {
        assert_eq!(bytes.len(), 12, "estado da máquina tem 12 bytes");
        self.frame = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
        self.acc = u64::from_le_bytes(bytes[4..12].try_into().unwrap());
    }

    pub fn checksum(&self) -> u32 {
        xxh32(&self.serialize())
    }
}

struct InFlight {
    at_us: u64,
    seq: u64,
    to: usize,
    bytes: Vec<u8>,
}

/// O que um link hostil faz com os datagramas de input de um par.
pub enum TamperKind {
    /// Some com todo pacote que carrega este frame.
    DropFrame(Frame),
    /// Reescreve o `ack_frame` para 0.
    AckZero,
    /// Reescreve o `current_frame` do primeiro datagrama de input mandado a
    /// partir de `at_us`, uma vez só.
    CurrentFrameOnce { at_us: u64, frame: Frame },
}

/// Adulteração dos datagramas de input de `from` até `until_us`.
pub struct Tamper {
    pub from: usize,
    pub until_us: u64,
    pub kind: TamperKind,
}

struct Cut {
    /// Par cujos datagramas somem; `None` = os dois sentidos.
    from: Option<usize>,
    start_us: u64,
    end_us: u64,
}

/// Link de datagramas entre os pares 0 e 1.
pub struct Link {
    pub delay_us: u64,
    pub jitter_us: u64,
    pub loss_pct: u8,
    pub reorder_pct: u8,
    /// Entrega cada datagrama duas vezes.
    pub duplicate: bool,
    pub tamper: Option<Tamper>,
    /// Atraso extra do `ResyncState` no canal de controle (um estado inteiro
    /// num stream demora mais que um datagrama de input).
    pub resync_state_lag_us: u64,
    /// O `ResyncState` nunca chega: um host que não serve a ressinc.
    pub drop_resync_state: bool,
    rng: Box<dyn FnMut() -> u64>,
    cuts: Vec<Cut>,
    in_flight: Vec<InFlight>,
    seq: u64,
}

impl Link {
    pub fn new(delay_us: u64, jitter_us: u64, loss_pct: u8, reorder_pct: u8, seed: u64) -> Self {
        Self {
            delay_us,
            jitter_us,
            loss_pct,
            reorder_pct,
            duplicate: false,
            tamper: None,
            resync_state_lag_us: 0,
            drop_resync_state: false,
            rng: Box::new(xorshift(seed)),
            cuts: Vec::new(),
            in_flight: Vec::new(),
            seq: 0,
        }
    }

    /// Atraso fixo, sem perda, jitter nem reordenação.
    pub fn clean(delay_us: u64) -> Self {
        Self::new(delay_us, 0, 0, 0, 1)
    }

    pub fn send(&mut self, from: usize, mut bytes: Vec<u8>, now_us: u64) {
        let mut spent = false;
        if let Some(tamper) = self
            .tamper
            .as_ref()
            .filter(|t| t.from == from && now_us < t.until_us)
        {
            match proto::decode(&bytes) {
                Ok(mut packet) if packet.kind == PacketType::Input => match tamper.kind {
                    TamperKind::DropFrame(frame) => {
                        let n = packet.inputs.len() as Frame;
                        let first = packet.current_frame.saturating_sub(n - 1);
                        if (first..=packet.current_frame).contains(&frame) {
                            return;
                        }
                    }
                    TamperKind::AckZero => {
                        packet.ack_frame = 0;
                        bytes.clear();
                        proto::encode(&packet, &mut bytes);
                    }
                    TamperKind::CurrentFrameOnce { at_us, frame } if now_us >= at_us => {
                        packet.current_frame = frame;
                        bytes.clear();
                        proto::encode(&packet, &mut bytes);
                        spent = true;
                    }
                    TamperKind::CurrentFrameOnce { .. } => {}
                },
                _ => {}
            }
        }
        if spent {
            self.tamper = None;
        }
        let cut = self
            .cuts
            .iter()
            .any(|c| c.from.is_none_or(|f| f == from) && now_us >= c.start_us && now_us < c.end_us);
        if cut {
            return;
        }
        if self.loss_pct > 0 && (self.rng)() % 100 < u64::from(self.loss_pct) {
            return;
        }
        let mut delay = self.delay_us;
        if self.jitter_us > 0 {
            let spread = (self.rng)() % (2 * self.jitter_us + 1);
            delay = (delay + spread).saturating_sub(self.jitter_us);
        }
        if self.reorder_pct > 0 && (self.rng)() % 100 < u64::from(self.reorder_pct) {
            // Chega depois de datagramas que saíram depois dele.
            delay += self.delay_us / 2 + self.jitter_us + 1;
        }
        let copies = if self.duplicate { 2 } else { 1 };
        for _ in 0..copies {
            self.seq += 1;
            self.in_flight.push(InFlight {
                at_us: now_us + delay,
                seq: self.seq,
                to: 1 - from,
                bytes: bytes.clone(),
            });
        }
    }

    /// Datagramas para `to` com entrega até `now_us`, na ordem de chegada.
    pub fn deliver(&mut self, to: usize, now_us: u64) -> Vec<Vec<u8>> {
        let mut due = Vec::new();
        let mut i = 0;
        while i < self.in_flight.len() {
            if self.in_flight[i].to == to && self.in_flight[i].at_us <= now_us {
                due.push(self.in_flight.swap_remove(i));
            } else {
                i += 1;
            }
        }
        due.sort_by_key(|d| (d.at_us, d.seq));
        due.into_iter().map(|d| d.bytes).collect()
    }

    fn next_at(&self) -> Option<u64> {
        self.in_flight.iter().map(|d| d.at_us).min()
    }

    fn cut(&mut self, from: Option<usize>, start_us: u64, end_us: u64) {
        self.cuts.push(Cut {
            from,
            start_us,
            end_us,
        });
    }

    /// Sem perda, jitter, reordenação nem cortes daqui em diante; o que está
    /// em trânsito continua chegando.
    fn heal(&mut self) {
        self.jitter_us = 0;
        self.loss_pct = 0;
        self.reorder_pct = 0;
        self.cuts.clear();
        self.tamper = None;
    }
}

/// Um lado da partida: a sessão, a máquina e o que o driver observou.
pub struct Peer {
    pub index: usize,
    pub session: Session,
    pub machine: Machine,
    /// Opções do core que o host informa em `provide_initial_state`.
    pub options: Vec<(String, String)>,
    /// Frames que, rodados neste par, dão outro resultado (core divergente).
    pub diverge: Vec<Frame>,
    /// Profundidade de cada rollback (frames re-simulados).
    pub rollbacks: Vec<u32>,
    pub slowdowns: Vec<f32>,
    pub notices: Vec<Notice>,
    /// Para cada aviso: (instante em µs, frame atual da sessão).
    pub notice_at: Vec<(u64, Frame)>,
    pub ended: Option<EndReason>,
    pub ended_at: Option<u64>,
    pub ended_count: u32,
    /// Ações recebidas depois do `Ended`.
    pub after_end: u32,
    /// Opções de cada `ApplyOptions`, com quantos `LoadExternalState` já tinham
    /// rodado naquele momento.
    pub applied_options: Vec<(Vec<(String, String)>, usize)>,
    /// (instante em µs, frame) de cada `RunFrame` ao vivo.
    pub live_frames: Vec<(u64, Frame)>,
    /// (instante em µs, estatísticas) no fim de cada tick.
    pub tick_stats: Vec<(u64, Stats)>,
    /// (instante em µs, atraso) de cada `set_input_delay` pedido a este par.
    pub delay_requests: Vec<(u64, u8)>,
    /// Último checksum de cada frame, como a máquina calculou.
    pub checksums: BTreeMap<Frame, u32>,
    /// Frames dos `LoadExternalState`: o primeiro é o estado inicial, os outros são ressincs.
    pub external_loads: Vec<Frame>,
    /// Tamanho de cada datagrama enviado.
    pub datagrams: Vec<usize>,
    /// Datagramas de input enviados, no total e no tick com mais deles.
    pub input_datagrams: u32,
    pub max_inputs_per_tick: u32,
    pub received: u32,
    /// Quantas vezes cada variante de `Action` apareceu.
    pub counts: BTreeMap<&'static str, u32>,
    pub stall_times: Vec<u64>,
    pub paused_ticks: u32,
    pub runs_while_paused: u32,
    /// Máquina do host no instante em que serviu o estado inicial.
    pub served_state: Option<Machine>,
    /// Instante do corte do link, quando houve.
    pub cut_us: Option<u64>,
    /// Slowdown pedido no tick em curso.
    stretch: f32,
}

impl Peer {
    fn new(
        index: usize,
        options: Vec<(String, String)>,
        diverge: Vec<Frame>,
        input_delay: Option<u8>,
    ) -> Self {
        let role = if index == 0 { Role::Host } else { Role::Guest };
        let session = Session::new(Config {
            role,
            local_port: index,
            ports: 2,
            input_delay,
            frame_us: FRAME_US,
            state_size_hint: 12,
            has_system_ram: true,
            max_rollback: MAX_ROLLBACK,
            manifest: manifest(),
            options: options.clone(),
        });
        Self {
            index,
            session,
            machine: Machine::default(),
            options,
            diverge,
            rollbacks: Vec::new(),
            slowdowns: Vec::new(),
            notices: Vec::new(),
            notice_at: Vec::new(),
            ended: None,
            ended_at: None,
            ended_count: 0,
            after_end: 0,
            applied_options: Vec::new(),
            live_frames: Vec::new(),
            tick_stats: Vec::new(),
            delay_requests: Vec::new(),
            checksums: BTreeMap::new(),
            external_loads: Vec::new(),
            datagrams: Vec::new(),
            input_datagrams: 0,
            max_inputs_per_tick: 0,
            received: 0,
            counts: BTreeMap::new(),
            stall_times: Vec::new(),
            paused_ticks: 0,
            runs_while_paused: 0,
            served_state: None,
            cut_us: None,
            stretch: 0.0,
        }
    }

    /// Quantas vezes a variante `name` de `Action` foi executada.
    pub fn count(&self, name: &str) -> u32 {
        self.counts.get(name).copied().unwrap_or(0)
    }
}

fn hello(role: Role, core_id: &str) -> Hello {
    Hello {
        protocol_version: PROTOCOL_VERSION,
        app_version: "0.1.19".into(),
        os: "windows".into(),
        arch: "x86_64".into(),
        core_id: core_id.into(),
        library_version: "1.62".into(),
        serialization_quirks: 0,
        state_size: 12,
        fps: 60.0,
        sample_rate: 32_040.0,
        role,
    }
}

fn manifest() -> Manifest {
    Manifest {
        system: "snes".into(),
        rom_size: 524_288,
        crc32: 0xDEAD_BEEF,
        md5: "aaaa".into(),
        sha1: Some("bbbb".into()),
        bios: Vec::new(),
        rom_offer: false,
    }
}

fn action_name(action: &Action) -> &'static str {
    match action {
        Action::ServeInitialState => "ServeInitialState",
        Action::ServeRom => "ServeRom",
        Action::LookUpContent(_) => "LookUpContent",
        Action::ApplyOptions(_) => "ApplyOptions",
        Action::SaveState { .. } => "SaveState",
        Action::LoadState { .. } => "LoadState",
        Action::RunFrame { .. } => "RunFrame",
        Action::Checksum { .. } => "Checksum",
        Action::Send(_) => "Send",
        Action::SendControl(_) => "SendControl",
        Action::ServeResync { .. } => "ServeResync",
        Action::LoadExternalState { .. } => "LoadExternalState",
        Action::Slowdown(_) => "Slowdown",
        Action::Stall => "Stall",
        Action::Notify(_) => "Notify",
        Action::Ended(_) => "Ended",
    }
}

/// Executa as ações como o filho: estados no anel da sessão, frames na
/// máquina, datagramas no link, controle na fila confiável `control` (destino,
/// mensagem). As ações que uma chamada de volta à sessão devolve (checksum,
/// estado servido, conteúdo achado) rodam antes das que restavam.
pub fn apply(
    peer: &mut Peer,
    actions: Vec<Action>,
    link: &mut Link,
    control: &mut Vec<(usize, Control)>,
    now_us: u64,
) {
    let mut queue: VecDeque<Action> = actions.into();
    // Profundidade do rollback em curso: frames headless depois do LoadState.
    let mut rollback: Option<u32> = None;
    while let Some(action) = queue.pop_front() {
        if peer.ended.is_some() {
            peer.after_end += 1;
        }
        *peer.counts.entry(action_name(&action)).or_default() += 1;
        if !matches!(
            action,
            Action::SaveState { .. }
                | Action::RunFrame { live: false, .. }
                | Action::Checksum { .. }
        ) {
            peer.rollbacks.extend(rollback.take());
        }
        let mut more = Vec::new();
        match action {
            Action::ServeInitialState => {
                peer.served_state = Some(peer.machine);
                let bytes = peer.machine.serialize();
                let options = peer.options.clone();
                peer.session
                    .provide_initial_state(peer.machine.frame, bytes, options, &mut more);
            }
            Action::ServeRom => {
                peer.session.provide_rom(b"ROM".to_vec(), &mut more);
            }
            Action::LookUpContent(found) => {
                // O convidado tem a ROM: o índice dele devolve o mesmo manifesto.
                peer.session.provide_content(Some(found), &mut more);
            }
            Action::ApplyOptions(options) => {
                let loads = peer.external_loads.len();
                peer.applied_options.push((options, loads));
            }
            Action::SaveState { frame } => {
                assert_eq!(
                    peer.machine.frame, frame,
                    "SaveState fora do frame da máquina"
                );
                let bytes = peer.machine.serialize();
                peer.session.ring_slot(frame).extend_from_slice(&bytes);
            }
            Action::LoadState { frame } => {
                if !matches!(queue.front(), Some(Action::ServeResync { .. })) {
                    rollback = Some(0);
                }
                let bytes = peer
                    .session
                    .state_bytes(frame)
                    .expect("LoadState sem estado no anel")
                    .to_vec();
                peer.machine.restore(&bytes);
            }
            Action::RunFrame {
                frame,
                inputs,
                live,
            } => {
                assert_eq!(
                    peer.machine.frame, frame,
                    "RunFrame fora do frame da máquina"
                );
                peer.machine.run(inputs);
                if peer.diverge.contains(&frame) {
                    peer.machine.acc ^= 0x5555_5555;
                }
                if live {
                    peer.live_frames.push((now_us, frame));
                } else if let Some(depth) = rollback.as_mut() {
                    *depth += 1;
                }
            }
            Action::Checksum { frame } => {
                assert_eq!(
                    peer.machine.frame,
                    frame + 1,
                    "Checksum fora do frame rodado"
                );
                let sum = peer.machine.checksum();
                peer.checksums.insert(frame, sum);
                peer.session.report_checksum(frame, sum, &mut more);
            }
            Action::Send(bytes) => {
                peer.datagrams.push(bytes.len());
                if bytes.first() == Some(&(PacketType::Input as u8)) {
                    peer.input_datagrams += 1;
                }
                link.send(peer.index, bytes, now_us);
            }
            Action::SendControl(msg) => control.push((1 - peer.index, msg)),
            Action::ServeResync { frame } => {
                assert_eq!(
                    peer.machine.frame, frame,
                    "ServeResync fora do frame da máquina"
                );
                let bytes = peer.machine.serialize();
                peer.session.provide_resync_state(frame, bytes, &mut more);
            }
            Action::LoadExternalState { frame, bytes } => {
                peer.machine.restore(&bytes);
                assert_eq!(peer.machine.frame, frame, "estado externo de outro frame");
                peer.external_loads.push(frame);
            }
            Action::Slowdown(f) => {
                peer.slowdowns.push(f);
                peer.stretch = f;
            }
            Action::Stall => peer.stall_times.push(now_us),
            Action::Notify(notice) => {
                peer.notice_at.push((now_us, peer.session.current_frame()));
                peer.notices.push(notice);
            }
            Action::Ended(reason) => {
                peer.ended = Some(reason);
                peer.ended_at = Some(now_us);
                peer.ended_count += 1;
            }
        }
        for action in more.into_iter().rev() {
            queue.push_front(action);
        }
    }
    peer.rollbacks.extend(rollback);
}

/// Configuração de uma partida simulada.
pub struct MatchConfig {
    /// Frames que o host joga depois de a partida começar.
    pub frames: u32,
    /// Atraso que o host pede com `set_input_delay` ao entrar em Running, antes
    /// do primeiro frame (fora do teste do handshake, que fica com o do RTT).
    pub delay: u8,
    pub link: Link,
    /// Multiplicador da frequência de tick de cada par.
    pub speed: [f32; 2],
    /// (par, frame): rodar esse frame nesse par dá outro resultado.
    pub diverge_at: Option<(usize, Frame)>,
    /// Outras divergências, no mesmo formato.
    pub more_divergences: Vec<(usize, Frame)>,
    /// Frame em que a máquina do host está quando convida: o frame inicial da
    /// partida é o estado do host naquele instante, jogo recém-carregado ou já
    /// em andamento.
    pub start_frame: Frame,
    /// Core declarado pelo convidado no Hello; `None` = o mesmo do host.
    pub guest_core: Option<&'static str>,
    /// Opções do core do host.
    pub options: Vec<(String, String)>,
    /// (frame do host, ticks do host em pausa); `u32::MAX` = não retoma.
    pub pause_at: Option<(Frame, u32)>,
    /// (frame do host, novo atraso) pedidos pelo host.
    pub delay_changes: Vec<(Frame, u8)>,
    /// (frame do host, atraso) que o convidado pede com `set_input_delay`.
    pub guest_delay_requests: Vec<(Frame, u8)>,
    /// O host não chama `set_input_delay` ao entrar em Running: fica o atraso
    /// que o handshake decidiu.
    pub auto_delay: bool,
    /// `Config::input_delay` do host.
    pub host_delay_pref: Option<u8>,
    /// (frame do host, novo atraso de ida do link em µs).
    pub link_delay_at: Option<(Frame, u64)>,
    /// (frame do host, par cujos datagramas somem ou `None` para os dois,
    /// duração em µs ou `u64::MAX` para sempre). O controle não é cortado.
    pub cut_at: Option<(Frame, Option<usize>, u64)>,
    /// Devolve os pares assim que o convidado entra em Running.
    pub stop_when_running: bool,
    /// Os botões de cada par mudam, em média, uma vez a cada tantos ticks.
    pub change_every: u64,
    pub seed: u64,
}

impl Default for MatchConfig {
    fn default() -> Self {
        Self {
            frames: 600,
            delay: 2,
            link: Link::clean(20_000),
            speed: [1.0, 1.0],
            diverge_at: None,
            more_divergences: Vec::new(),
            start_frame: 0,
            guest_core: None,
            options: vec![("snes9x_region".into(), "NTSC".into())],
            pause_at: None,
            delay_changes: Vec::new(),
            guest_delay_requests: Vec::new(),
            auto_delay: false,
            host_delay_pref: None,
            link_delay_at: None,
            cut_at: None,
            stop_when_running: false,
            change_every: 8,
            seed: 1,
        }
    }
}

/// O mundo simulado: relógio, filas e o próximo tick de cada par.
struct World {
    peers: [Peer; 2],
    link: Link,
    /// Saída do `apply`: (destino, mensagem), ainda sem horário de entrega.
    outbox: Vec<(usize, Control)>,
    /// (entrega em µs, ordem, destino, mensagem).
    control: Vec<(u64, u64, usize, Control)>,
    control_seq: u64,
    last_control_at: [u64; 2],
    now: u64,
    next_tick: [f64; 2],
    speed: [f32; 2],
    gens: [Box<dyn FnMut() -> u64>; 2],
    held: [Input; 2],
    change_every: u64,
    frozen: bool,
    /// Atraso a pedir ao host assim que ele entrar em Running.
    pending_delay: Option<u8>,
}

impl World {
    /// Dá horário às mensagens de controle novas: atraso base, sem perda, em ordem.
    fn flush_control(&mut self) {
        for (to, msg) in self.outbox.drain(..) {
            let resync_state = matches!(msg, Control::ResyncState { .. });
            if resync_state && self.link.drop_resync_state {
                continue;
            }
            let lag = if resync_state {
                self.link.resync_state_lag_us
            } else {
                0
            };
            let at = (self.now + self.link.delay_us + lag).max(self.last_control_at[to]);
            self.last_control_at[to] = at;
            self.control_seq += 1;
            self.control.push((at, self.control_seq, to, msg));
        }
    }

    /// Chama a sessão de um par e executa o que ela devolver.
    fn call(&mut self, i: usize, f: impl FnOnce(&mut Session, &mut Vec<Action>)) {
        let mut out = Vec::new();
        f(&mut self.peers[i].session, &mut out);
        apply(
            &mut self.peers[i],
            out,
            &mut self.link,
            &mut self.outbox,
            self.now,
        );
        self.flush_control();
    }

    fn next_input(&mut self, i: usize) -> Input {
        if !self.frozen && (self.gens[i])().is_multiple_of(self.change_every) {
            // Botões mudam de vez em quando, como alguém jogando; nunca zero.
            self.held[i] = ((self.gens[i])() as u32 & 0xFFFF) | 1;
        }
        self.held[i]
    }

    fn tick(&mut self, i: usize) {
        let input = self.next_input(i);
        let now = self.now;
        let peer = &mut self.peers[i];
        let paused = *peer.session.state() == State::Paused;
        let runs_before = peer.count("RunFrame");
        let inputs_before = peer.input_datagrams;
        peer.stretch = 0.0;
        let mut out = Vec::new();
        peer.session.tick(input, now, &mut out);
        apply(peer, out, &mut self.link, &mut self.outbox, now);
        peer.max_inputs_per_tick = peer
            .max_inputs_per_tick
            .max(peer.input_datagrams - inputs_before);
        peer.tick_stats.push((now, peer.session.stats()));
        if paused {
            peer.paused_ticks += 1;
            peer.runs_while_paused += peer.count("RunFrame") - runs_before;
        }
        let period =
            f64::from(FRAME_US) / f64::from(self.speed[i]) * (1.0 + f64::from(peer.stretch));
        self.next_tick[i] += period;
        self.flush_control();
    }

    /// Avança até o próximo evento (entrega ou tick de um par em `may_tick`).
    /// Devolve quais pares tiveram tick.
    fn step(&mut self, may_tick: [bool; 2]) -> [bool; 2] {
        let mut next = u64::MAX;
        for (tick, may) in self.next_tick.iter().zip(may_tick) {
            if may {
                next = next.min(tick.ceil() as u64);
            }
        }
        if let Some(at) = self.link.next_at() {
            next = next.min(at);
        }
        if let Some(at) = self.control.iter().map(|c| c.0).min() {
            next = next.min(at);
        }
        assert_ne!(next, u64::MAX, "nada mais a simular");
        self.now = self.now.max(next);
        let now = self.now;

        for i in 0..2 {
            for datagram in self.link.deliver(i, now) {
                self.peers[i].received += 1;
                self.call(i, |s, out| s.receive(&datagram, now, out));
            }
        }
        while let Some(pos) = self
            .control
            .iter()
            .enumerate()
            .filter(|(_, c)| c.0 <= now)
            .min_by_key(|(_, c)| (c.0, c.1))
            .map(|(pos, _)| pos)
        {
            let (_, _, to, msg) = self.control.remove(pos);
            self.call(to, |s, out| s.receive_control(msg, now, out));
            if in_match(self.peers[0].session.state()) {
                if let Some(delay) = self.pending_delay.take() {
                    self.call(0, |s, out| s.set_input_delay(delay, out));
                }
            }
        }
        let mut ticked = [false; 2];
        for i in 0..2 {
            if may_tick[i] && self.next_tick[i].ceil() as u64 <= now {
                self.tick(i);
                ticked[i] = true;
            }
        }
        ticked
    }

    fn all_ended(&self) -> bool {
        self.peers.iter().all(|p| p.ended.is_some())
    }

    fn any_ended(&self) -> bool {
        self.peers.iter().any(|p| p.ended.is_some())
    }

    fn frame(&self, i: usize) -> Frame {
        self.peers[i].session.current_frame()
    }
}

/// Já passou do handshake e ainda não acabou.
fn in_match(state: &State) -> bool {
    matches!(
        state,
        State::Running | State::Stalled | State::Paused | State::Resyncing
    )
}

/// Ganchos que disparam pelo frame do host.
struct Hooks {
    pause_at: Option<(Frame, u32)>,
    /// Ticks do host que faltam em pausa.
    pause_left: Option<u32>,
    delay_changes: Vec<(Frame, u8)>,
    guest_delay_requests: Vec<(Frame, u8)>,
    link_delay_at: Option<(Frame, u64)>,
    cut_at: Option<(Frame, Option<usize>, u64)>,
}

impl Hooks {
    fn run(&mut self, world: &mut World) {
        let both = world.peers.iter().all(|p| in_match(p.session.state()));
        let host_frame = world.frame(0);
        if let Some(left) = self.pause_left {
            if left <= 1 {
                self.pause_left = None;
                world.call(0, |s, out| s.set_paused(false, out));
            } else {
                self.pause_left = Some(left - 1);
            }
        } else if let Some((frame, ticks)) = self.pause_at {
            if both && host_frame >= frame {
                self.pause_at = None;
                // u32::MAX: a pausa não termina.
                self.pause_left = (ticks != u32::MAX).then_some(ticks);
                world.call(0, |s, out| s.set_paused(true, out));
            }
        }
        while let Some(&(frame, delay)) = self.delay_changes.first() {
            if host_frame < frame {
                break;
            }
            self.delay_changes.remove(0);
            world.peers[0].delay_requests.push((world.now, delay));
            world.call(0, |s, out| s.set_input_delay(delay, out));
        }
        while let Some(&(frame, delay)) = self.guest_delay_requests.first() {
            if !both || host_frame < frame {
                break;
            }
            self.guest_delay_requests.remove(0);
            world.peers[1].delay_requests.push((world.now, delay));
            world.call(1, |s, out| s.set_input_delay(delay, out));
        }
        if let Some((frame, delay_us)) = self.link_delay_at {
            if host_frame >= frame {
                self.link_delay_at = None;
                world.link.delay_us = delay_us;
            }
        }
        if let Some((frame, from, duration)) = self.cut_at {
            if host_frame >= frame {
                self.cut_at = None;
                let now = world.now;
                world.link.cut(from, now, now.saturating_add(duration));
                for peer in &mut world.peers {
                    peer.cut_us = Some(now);
                }
            }
        }
    }
}

/// Joga uma partida entre o host (par 0) e o convidado (par 1).
///
/// Handshake, depois `frames` frames do host com os ganchos da configuração;
/// em seguida, se ninguém encerrou, 120 frames com os inputs congelados e o
/// link curado, e o par atrasado roda sozinho até os dois estarem no mesmo frame.
pub fn run_match(cfg: MatchConfig) -> [Peer; 2] {
    let MatchConfig {
        frames,
        delay,
        link,
        speed,
        diverge_at,
        more_divergences,
        start_frame,
        guest_core,
        options,
        pause_at,
        delay_changes,
        guest_delay_requests,
        auto_delay,
        host_delay_pref,
        link_delay_at,
        cut_at,
        stop_when_running,
        change_every,
        seed,
    } = cfg;
    let mut diverge: [Vec<Frame>; 2] = [Vec::new(), Vec::new()];
    for (peer, frame) in more_divergences.into_iter().chain(diverge_at) {
        diverge[peer].push(frame);
    }
    let [host_diverge, guest_diverge] = diverge;
    let mut world = World {
        peers: [
            Peer::new(0, options.clone(), host_diverge, host_delay_pref),
            Peer::new(1, options, guest_diverge, None),
        ],
        link,
        outbox: Vec::new(),
        control: Vec::new(),
        control_seq: 0,
        last_control_at: [0; 2],
        now: 0,
        next_tick: [0.0, f64::from(FRAME_US) / 3.0],
        speed,
        gens: [
            Box::new(xorshift(seed.wrapping_mul(2).wrapping_add(1))),
            Box::new(xorshift(seed.wrapping_mul(2).wrapping_add(2))),
        ],
        held: [1, 3],
        change_every: change_every.max(1),
        frozen: false,
        pending_delay: (!stop_when_running && !auto_delay).then_some(delay),
    };
    // A máquina do host já está no meio do jogo quando convida.
    for f in 0..start_frame {
        world.peers[0]
            .machine
            .run([f.wrapping_mul(2_654_435_761), 0x10]);
    }
    let host_core = "snes9x";
    world.call(0, |s, out| s.begin(hello(Role::Host, host_core), 0, out));
    let guest_core = guest_core.unwrap_or(host_core);
    world.call(1, |s, out| s.begin(hello(Role::Guest, guest_core), 0, out));

    let mut hooks = Hooks {
        pause_at,
        pause_left: None,
        delay_changes,
        guest_delay_requests,
        link_delay_at,
        cut_at,
    };
    let end = start_frame + frames;
    let deadline = (u64::from(frames) + 600) * u64::from(FRAME_US) * 3 + 20_000_000;
    loop {
        if world.all_ended() {
            return world.peers;
        }
        if stop_when_running && *world.peers[1].session.state() == State::Running {
            return world.peers;
        }
        if world.frame(0) >= end || world.now >= deadline {
            break;
        }
        if world.step([true, true])[0] {
            hooks.run(&mut world);
        }
    }
    if world.any_ended() {
        return world.peers;
    }

    world.frozen = true;
    world.link.heal();
    let settle_end = world.frame(0) + SETTLE_FRAMES;
    let settle_deadline = world.now + u64::from(SETTLE_FRAMES) * u64::from(FRAME_US) * 4;
    while world.frame(0) < settle_end && world.now < settle_deadline && !world.any_ended() {
        world.step([true, true]);
    }
    // Só o atrasado roda: com os inputs congelados, toda predição dele acerta.
    for _ in 0..10_000 {
        let (a, b) = (world.frame(0), world.frame(1));
        if a == b || world.any_ended() {
            break;
        }
        let lagging = if a < b { 0 } else { 1 };
        let mut may_tick = [false; 2];
        may_tick[lagging] = true;
        world.step(may_tick);
    }
    world.peers
}

/// Os dois pares convergiram: os checksums batem em todo frame comum (pelo
/// menos 5, a partir da última ressinc) e as máquinas são iguais no mesmo frame.
pub fn assert_converged(peers: &[Peer; 2]) {
    let floor = peers
        .iter()
        .flat_map(|p| p.external_loads.iter().skip(1))
        .copied()
        .max()
        .unwrap_or(0);
    let common: Vec<(Frame, u32, u32)> = peers[0]
        .checksums
        .range(floor..)
        .filter_map(|(&frame, &a)| peers[1].checksums.get(&frame).map(|&b| (frame, a, b)))
        .collect();
    assert!(
        common.len() >= 5,
        "só {} checksums em comum a partir do frame {floor}",
        common.len()
    );
    for (frame, host, guest) in &common {
        assert_eq!(host, guest, "checksums diferentes no frame {frame}");
    }
    assert_eq!(
        peers[0].session.current_frame(),
        peers[1].session.current_frame(),
        "os pares não chegaram ao mesmo frame"
    );
    assert_eq!(
        peers[0].machine, peers[1].machine,
        "máquinas diferentes no fim"
    );
}
