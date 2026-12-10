//! Kit dos testes: um receptor `str0m` no mesmo processo, de duas formas.
//!
//! Na forma simulada (testes da sessão), o relógio real só é lido uma vez, para dar a origem do
//! tempo simulado; dali em diante o tempo anda em passos de `STEP` e nenhum teste dorme. Os
//! datagramas de um lado chegam ao outro no mesmo passo, como
//! `Receive::new(Protocol::Udp, origem, destino, bytes)`.
//!
//! Na forma com soquete (testes do publicador), o `Peer` tem um soquete UDP de verdade em
//! 127.0.0.1 e uma thread própria que o conduz no relógio real (`LivePeer`).
//!
//! O kit guarda também o logger dos testes que leem o log (`capture_logs`): um só por binário
//! de teste, porque o logger do processo só pode ser instalado uma vez.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Once};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use str0m::change::SdpOffer;
use str0m::media::{KeyframeRequestKind, MediaKind, Mid};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, Input, Output, Rtc, RtcConfig};

use crate::session::{Session, Step};
use crate::{PublisherEvent, Track};

/// Um passo do relógio simulado.
pub(crate) const STEP: Duration = Duration::from_millis(5);

/// Teto de cada espera dos testes com relógio real.
pub(crate) const CEILING: Duration = Duration::from_secs(10);

/// O endereço de rede da sessão nos testes (o candidato da oferta).
pub(crate) const LOCAL: SocketAddr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 5000));

/// O endereço do `Peer`.
const PEER: SocketAddr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 5002));

/// Um pacote RTP como o codificador escreveria: versão 2, sem CSRC, sem extensão.
pub(crate) fn rtp_packet(
    pt: u8,
    marker: bool,
    sequence: u16,
    timestamp: u32,
    payload: &[u8],
) -> Vec<u8> {
    let mut packet = vec![0x80, (u8::from(marker) << 7) | (pt & 0x7f)];
    packet.extend_from_slice(&sequence.to_be_bytes());
    packet.extend_from_slice(&timestamp.to_be_bytes());
    packet.extend_from_slice(&0x5eed_cafe_u32.to_be_bytes());
    packet.extend_from_slice(payload);
    packet
}

/// A resposta guardada com os `mid` da oferta nova, na ordem, e fim de linha `\r\n`.
pub(crate) fn remap_mids(answer: &str, offer: &str) -> String {
    let mids = |sdp: &str| -> Vec<String> {
        sdp.lines()
            .filter_map(|l| l.trim_end().strip_prefix("a=mid:"))
            .map(str::to_owned)
            .collect()
    };
    let wanted = mids(offer);
    assert_eq!(mids(answer).len(), wanted.len(), "número de mídias");
    let mut next = wanted.iter();
    let mut out = String::new();
    for line in answer.lines().map(str::trim_end) {
        if line.starts_with("a=group:BUNDLE") {
            out.push_str("a=group:BUNDLE ");
            out.push_str(&wanted.join(" "));
        } else if line.starts_with("a=mid:") {
            out.push_str("a=mid:");
            out.push_str(next.next().unwrap());
        } else {
            out.push_str(line);
        }
        out.push_str("\r\n");
    }
    out
}

/// Um pacote RTP que o `Peer` recebeu.
pub(crate) struct Received {
    pub pt: u8,
    pub sequence: u16,
    /// A sequência estendida pelo receptor.
    pub seq_no: u64,
    pub timestamp: u32,
    pub marker: bool,
    pub payload: Vec<u8>,
}

/// Um datagrama que o `Peer` quer enviar: origem, destino e bytes.
type Outgoing = (SocketAddr, SocketAddr, Vec<u8>);

/// O outro lado: um segundo `Rtc` em modo RTP que responde à oferta e guarda o que recebe.
pub(crate) struct Peer {
    rtc: Rtc,
    /// O endereço do candidato do `Peer`.
    addr: SocketAddr,
    /// O soquete de verdade, só na forma criada por `on_socket`.
    socket: Option<UdpSocket>,
    video_mid: Option<Mid>,
    outbox: Vec<Outgoing>,
    /// Cada `Event::RtpPacket` recebido, na ordem.
    pub(crate) received: Vec<Received>,
    /// O `Peer` viu `Event::Closed`.
    pub(crate) closed: bool,
}

impl Peer {
    fn config() -> RtcConfig {
        Rtc::builder()
            .set_rtp_mode(true)
            .clear_codecs()
            .enable_h264(true)
            .enable_opus(true, false)
    }

    fn build(config: RtcConfig, now: Instant, addr: SocketAddr) -> Peer {
        crate::ensure_crypto();
        let mut rtc = config.build(now);
        let candidate = Candidate::host(addr, "udp").unwrap();
        assert!(rtc.add_local_candidate(candidate).is_some());
        let mut peer = Peer {
            rtc,
            addr,
            socket: None,
            video_mid: None,
            outbox: Vec::new(),
            received: Vec::new(),
            closed: false,
        };
        peer.drain();
        peer
    }

    /// Um receptor com a paciência padrão do ICE do `str0m`.
    pub(crate) fn new(now: Instant) -> Peer {
        Peer::build(Peer::config(), now, PEER)
    }

    /// Um receptor que continua mandando pedidos STUN depois de uma queda longa.
    pub(crate) fn patient(now: Instant) -> Peer {
        let mut config = Peer::config();
        config.set_max_stun_retransmits(60);
        Peer::build(config, now, PEER)
    }

    /// Um receptor com soquete UDP de verdade em 127.0.0.1, porta escolhida pelo sistema. Depois
    /// de `answer`, `serve` o põe para rodar no relógio real.
    pub(crate) fn on_socket() -> Peer {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = socket.local_addr().unwrap();
        let mut peer = Peer::build(Peer::config(), Instant::now(), addr);
        peer.socket = Some(socket);
        peer
    }

    pub(crate) fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Entrega o `Peer` criado por `on_socket` a uma thread que lê o soquete, conduz o `Rtc` no
    /// relógio real e envia o que ele pede.
    pub(crate) fn serve(mut self) -> LivePeer {
        let socket = self
            .socket
            .take()
            .expect("serve exige um Peer criado por on_socket");
        socket
            .set_read_timeout(Some(Duration::from_millis(5)))
            .unwrap();
        let received = Arc::new(Mutex::new(Vec::new()));
        let closed = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (received, closed, stop) = (received.clone(), closed.clone(), stop.clone());
            std::thread::spawn(move || self.pump(&socket, &received, &closed, &stop))
        };
        LivePeer {
            received,
            closed,
            stop,
            thread: Some(thread),
        }
    }

    /// O laço da thread de `serve`, até a bandeira `stop` subir.
    fn pump(
        mut self,
        socket: &UdpSocket,
        received: &Mutex<Vec<Received>>,
        closed: &AtomicBool,
        stop: &AtomicBool,
    ) {
        let mut buf = [0u8; 2048];
        while !stop.load(Ordering::Relaxed) {
            for (_, to, data) in self.outbox.drain(..) {
                let _ = socket.send_to(&data, to);
            }
            if !self.received.is_empty() {
                received.lock().unwrap().append(&mut self.received);
            }
            if self.closed {
                closed.store(true, Ordering::Relaxed);
            }
            // Erro de leitura (prazo esgotado, ou o aviso de porta inalcançável do Windows
            // depois que o publicador fechou o soquete dele) não encerra: só a bandeira.
            if let Ok((len, from)) = socket.recv_from(&mut buf) {
                let to = self.addr;
                self.receive(Instant::now(), from, to, &buf[..len]);
            }
            self.tick(Instant::now());
        }
    }

    /// Responde à oferta.
    pub(crate) fn answer(&mut self, offer: &str) -> String {
        let offer = SdpOffer::from_sdp_string(offer).unwrap();
        let answer = self.rtc.sdp_api().accept_offer(offer).unwrap();
        self.drain();
        answer.to_sdp_string()
    }

    /// Pede um quadro-chave do vídeo; `false` se ainda não há fluxo de vídeo recebido.
    pub(crate) fn request_keyframe(&mut self) -> bool {
        let Some(mid) = self.video_mid else {
            return false;
        };
        let mut api = self.rtc.direct_api();
        let Some(rx) = api.stream_rx_by_mid(mid, None) else {
            return false;
        };
        rx.request_keyframe(KeyframeRequestKind::Pli);
        self.drain();
        true
    }

    /// Encerra pelo lado do servidor, como um servidor de mídia que fecha a sessão.
    pub(crate) fn close(&mut self) {
        self.rtc.close().unwrap();
        self.drain();
    }

    fn tick(&mut self, now: Instant) {
        self.rtc.handle_input(Input::Timeout(now)).unwrap();
        self.drain();
    }

    fn receive(&mut self, now: Instant, from: SocketAddr, to: SocketAddr, data: &[u8]) {
        let datagram = Receive::new(Protocol::Udp, from, to, data).unwrap();
        self.rtc
            .handle_input(Input::Receive(now, datagram))
            .unwrap();
        self.drain();
    }

    fn drain(&mut self) {
        loop {
            match self.rtc.poll_output().unwrap() {
                Output::Timeout(_) => break,
                Output::Transmit(t) => {
                    self.outbox
                        .push((t.source, t.destination, t.contents.to_vec()))
                }
                Output::Event(Event::RtpPacket(p)) => self.received.push(Received {
                    pt: *p.header.payload_type,
                    sequence: p.header.sequence_number,
                    seq_no: *p.seq_no,
                    timestamp: p.header.timestamp,
                    marker: p.header.marker,
                    payload: p.payload.to_vec(),
                }),
                Output::Event(Event::MediaAdded(m)) if m.kind == MediaKind::Video => {
                    self.video_mid = Some(m.mid);
                }
                Output::Event(Event::Closed) => self.closed = true,
                Output::Event(_) => {}
            }
        }
    }
}

/// Um `Peer` com soquete de verdade rodando numa thread própria (ver `Peer::serve`). Ao sair de
/// escopo, para a thread e fecha o soquete.
pub(crate) struct LivePeer {
    received: Arc<Mutex<Vec<Received>>>,
    /// O `Peer` viu `Event::Closed`.
    closed: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl LivePeer {
    /// Lê o que o `Peer` recebeu até agora, na ordem.
    pub(crate) fn received<T>(&self, read: impl FnOnce(&[Received]) -> T) -> T {
        read(&self.received.lock().unwrap())
    }

    /// Espera até `done` valer para o que o `Peer` recebeu, com teto `CEILING`. Devolve se valeu.
    pub(crate) fn wait_for(&self, done: impl Fn(&[Received]) -> bool) -> bool {
        poll_until(|| self.received(&done))
    }

    /// Espera o `Peer` ver o fechamento da sessão, com teto `CEILING`. Devolve se viu.
    pub(crate) fn wait_closed(&self) -> bool {
        poll_until(|| self.closed.load(Ordering::Relaxed))
    }
}

impl Drop for LivePeer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let panicked = thread.join().is_err();
            if panicked && !std::thread::panicking() {
                panic!("a thread do Peer entrou em pânico");
            }
        }
    }
}

/// Olha `done` a cada 5 ms até ele valer, com teto `CEILING`. Devolve se valeu.
fn poll_until(done: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    loop {
        if done() {
            return true;
        }
        if start.elapsed() > CEILING {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A sessão e o `Peer` ligados por uma rede simulada.
pub(crate) struct Link {
    pub(crate) session: Session,
    pub(crate) peer: Peer,
    /// A hora simulada do último passo.
    pub(crate) now: Instant,
    /// Quantos passos já correram.
    pub(crate) steps: usize,
    /// Cada evento da sessão, com o passo em que saiu.
    pub(crate) events: Vec<(usize, PublisherEvent)>,
    /// Com `false`, os datagramas dos dois sentidos se perdem.
    pub(crate) up: bool,
    /// Quantos datagramas a sessão pediu para enviar.
    pub(crate) sent: usize,
    /// Quantos datagramas do `Peer` foram entregues à sessão.
    pub(crate) delivered: usize,
    /// O `until` do `Idle` com que a sessão fechou o último passo.
    pub(crate) last_idle: Option<Instant>,
}

impl Link {
    /// Oferta, resposta do `Peer` e `accept_answer`; nenhum passo ainda.
    pub(crate) fn new(stats_interval: Duration) -> Link {
        Link::with(Peer::new, stats_interval)
    }

    /// Como `new`, com um `Peer` paciente.
    pub(crate) fn with_patient_peer(stats_interval: Duration) -> Link {
        Link::with(Peer::patient, stats_interval)
    }

    /// Oferta e resposta do `Peer`, sem `accept_answer`: o `Peer` já conhece a oferta e manda
    /// verificações à sessão. Devolve também a resposta.
    pub(crate) fn unanswered(stats_interval: Duration) -> (Link, String) {
        crate::ensure_crypto();
        let now = Instant::now();
        let mut peer = Peer::new(now);
        let (session, offer) = Session::offer(LOCAL, stats_interval, now).unwrap();
        let answer = peer.answer(&offer);
        let link = Link {
            session,
            peer,
            now,
            steps: 0,
            events: Vec::new(),
            up: true,
            sent: 0,
            delivered: 0,
            last_idle: None,
        };
        (link, answer)
    }

    fn with(peer: fn(Instant) -> Peer, stats_interval: Duration) -> Link {
        crate::ensure_crypto();
        let now = Instant::now();
        let mut peer = peer(now);
        let (mut session, offer) = Session::offer(LOCAL, stats_interval, now).unwrap();
        let answer = peer.answer(&offer);
        session.accept_answer(&answer).unwrap();
        Link {
            session,
            peer,
            now,
            steps: 0,
            events: Vec::new(),
            up: true,
            sent: 0,
            delivered: 0,
            last_idle: None,
        }
    }

    /// Avança `STEP`, esgota a sessão e o `Peer` e leva os datagramas de um ao outro.
    pub(crate) fn step(&mut self) {
        self.steps += 1;
        self.now += STEP;
        let mut ours = Vec::new();
        loop {
            match self.session.poll(self.now) {
                Step::Transmit { to, data } => ours.push((to, data)),
                Step::Event(e) => self.events.push((self.steps, e)),
                Step::Idle { until } => {
                    self.last_idle = Some(until);
                    break;
                }
            }
        }
        self.peer.tick(self.now);
        self.sent += ours.len();
        if !self.up {
            self.peer.outbox.clear();
            return;
        }
        for (to, data) in ours {
            assert_eq!(to, PEER);
            self.peer.receive(self.now, LOCAL, to, &data);
        }
        for (from, to, data) in std::mem::take(&mut self.peer.outbox) {
            assert_eq!(to, LOCAL);
            self.session.handle_net(self.now, from, &data);
            self.delivered += 1;
        }
    }

    pub(crate) fn run(&mut self, steps: usize) {
        for _ in 0..steps {
            self.step();
        }
    }

    /// Passos até o primeiro `Connected`, com teto de 400 (2 s simulados).
    pub(crate) fn connect(&mut self) {
        while self.count(&PublisherEvent::Connected) == 0 && self.steps < 400 {
            self.step();
        }
        assert_eq!(
            self.count(&PublisherEvent::Connected),
            1,
            "a sessão não conectou"
        );
    }

    /// Entrega um pacote do codificador à sessão, na hora do último passo.
    pub(crate) fn push(&mut self, track: Track, packet: &[u8]) {
        // Sem origem a hora é a da chegada, então os ticks não pesam.
        self.session.push_rtp(self.now, track, packet, 0);
    }

    /// Quantas vezes a sessão emitiu `event`.
    pub(crate) fn count(&self, event: &PublisherEvent) -> usize {
        self.events.iter().filter(|(_, e)| e == event).count()
    }

    /// Quantos `Failed` a sessão emitiu, por qualquer motivo.
    pub(crate) fn failures(&self) -> usize {
        self.events
            .iter()
            .filter(|(_, e)| matches!(e, PublisherEvent::Failed(_)))
            .count()
    }
}

/// Um registro de log guardado: alvo, nível e texto.
pub(crate) struct Captured {
    pub(crate) target: String,
    pub(crate) level: log::Level,
    pub(crate) text: String,
}

/// O `log::Log` dos testes que leem o log (o de segredos do publicador, o dos avisos da
/// parada das leitoras): guarda cada registro de qualquer teste do binário.
pub(crate) struct Capture {
    records: Mutex<Vec<Captured>>,
}

impl Capture {
    pub(crate) fn records(&self) -> MutexGuard<'_, Vec<Captured>> {
        self.records
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl log::Log for Capture {
    fn enabled(&self, _: &log::Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &log::Record<'_>) {
        let captured = Captured {
            target: record.target().to_owned(),
            level: record.level(),
            text: record.args().to_string(),
        };
        self.records().push(captured);
    }

    fn flush(&self) {}
}

pub(crate) static CAPTURE: Capture = Capture {
    records: Mutex::new(Vec::new()),
};

/// Instala o `Capture` como logger do processo, uma vez por binário de teste.
pub(crate) fn capture_logs() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        log::set_logger(&CAPTURE).unwrap();
        log::set_max_level(log::LevelFilter::Trace);
    });
}
