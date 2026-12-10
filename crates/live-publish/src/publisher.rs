//! O publicador: a sessão WebRTC ligada a um soquete de rede de verdade e ao relógio.
//!
//! `PendingPublisher::new` abre o soquete de rede e monta a oferta; quem chama a envia ao
//! servidor (WHIP, RFC 9725) e entrega a resposta a `start`. Daí em diante duas threads cuidam
//! da publicação, as duas ligadas à mesma fila (`Msg`, capacidade `QUEUE`):
//!
//! - `live-publish-net` lê o soquete de rede e põe cada datagrama na fila;
//! - `live-publish-loop` é dona da `Session`: entrega a ela o que chega pela fila (datagramas
//!   da rede e o RTP local que o `RtpIntake` repassa), envia pela rede o que ela pede, repassa
//!   os eventos e espera a fila até a hora que ela pediu (`Step::Idle`), nunca mais que 100 ms.
//!
//! A parada não depende da fila nem da biblioteca: `stop` levanta uma bandeira que o laço olha
//! a cada volta, e o laço então fecha a sessão, envia o que ela tiver a enviar naquele momento
//! e termina, sem esperar a biblioteca dar o fechamento por concluído.
//!
//! A leitora da rede espera sem limite de tempo: no Windows, uma leitura com prazo pode perder o
//! datagrama que chega no instante em que o prazo vence. Para pará-la, a parada manda um
//! datagrama ao próprio soquete de rede (o datagrama de despertar, ver `intake::stop_reader`),
//! e a leitora olha a bandeira assim que a leitura volta, antes de pôr o que leu na fila. Isso
//! vale também quando o laço já acabou sozinho (uma sessão que falhou) e nada mais chega da rede.
//!
//! O laço roda dentro de `run_guarded`: um pânico (da biblioteca, por exemplo) não mata a
//! thread em silêncio, sai como `Failed(Engine)`.
//!
//! O SDP leva as credenciais do ICE: nada deste módulo o escreve em log ou erro, e
//! `PendingPublisher` e `Publisher` não derivam `Debug`. O log diz só números e nomes de
//! eventos.

use std::net::{IpAddr, UdpSocket};
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::Arc;
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};

use crate::intake::{stop_reader, Msg, QUEUE};
use crate::net::local_ip_for;
use crate::session::{Session, Step};
use crate::{FailReason, PublishError, PublisherEvent, RtpIntake};

/// Intervalo das estatísticas de `PublisherConfig::new`.
const DEFAULT_STATS_INTERVAL: Duration = Duration::from_secs(10);
/// Espera máxima do laço na fila: a bandeira de parada é vista pelo menos com esta frequência.
const MAX_WAIT: Duration = Duration::from_millis(100);
/// Espera mínima do laço na fila, para não girar em falso quando a hora pedida já passou.
const MIN_WAIT: Duration = Duration::from_millis(1);
/// Buffer de leitura da rede. Nada legítimo do servidor passa de cerca de 1500 bytes, e o
/// `str0m` 0.26 trabalha com datagramas de até 2000 (`DATAGRAM_MAX_PACKET_SIZE`). Um buffer de
/// 64 KB faria a fila (`QUEUE` mensagens) poder segurar uns 134 MB numa enxurrada.
const READ_BUF: usize = 2000;

/// Como a publicação se liga ao servidor de mídia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublisherConfig {
    /// O IP do servidor de mídia. Serve para escolher a interface de rede local, a de onde se
    /// chega a ele: o candidato da oferta é um soquete UDP nessa interface. Nenhum pacote vai
    /// a esse IP por causa dele; o destino da mídia sai da resposta do servidor.
    pub server_ip: IpAddr,
    /// A cada quanto tempo sai um `PublisherEvent::Stats`. Zero desliga as estatísticas.
    pub stats_interval: Duration,
}

impl PublisherConfig {
    /// A configuração para o servidor em `server_ip`, com estatísticas a cada 10 s.
    pub fn new(server_ip: IpAddr) -> Self {
        PublisherConfig {
            server_ip,
            stats_interval: DEFAULT_STATS_INTERVAL,
        }
    }
}

/// Uma publicação com a oferta pronta, à espera da resposta do servidor.
///
/// Já guarda o soquete de rede aberto (o endereço dele é o candidato da oferta). Nenhuma thread
/// roda ainda: soltar um `PendingPublisher` sem chamar `start` só fecha o soquete.
pub struct PendingPublisher {
    session: Session,
    socket: UdpSocket,
    offer: String,
}

impl PendingPublisher {
    /// Abre o soquete de rede na interface por onde se chega a `config.server_ip` e monta a
    /// oferta SDP.
    ///
    /// Erros: `NoRoute` se esta máquina não tem rota até o servidor; `Socket` se o soquete não
    /// abre; `Offer` se a oferta não pode ser montada.
    pub fn new(config: PublisherConfig) -> Result<PendingPublisher, PublishError> {
        crate::ensure_crypto();
        let ip = local_ip_for(config.server_ip)?;
        let socket = UdpSocket::bind((ip, 0)).map_err(socket_error)?;
        let local = socket.local_addr().map_err(socket_error)?;
        let (session, offer) = Session::offer(local, config.stats_interval, Instant::now())?;
        Ok(PendingPublisher {
            session,
            socket,
            offer,
        })
    }

    /// A oferta SDP, para quem chama enviar ao servidor (o corpo do POST do WHIP).
    ///
    /// Ela leva as credenciais do ICE e a impressão digital do certificado: não deve ir para
    /// log nem para mensagem de erro.
    pub fn offer_sdp(&self) -> &str {
        &self.offer
    }

    /// Aplica a resposta SDP do servidor e começa a publicar o que chega a `intake`.
    ///
    /// Se a resposta é recusada, nada começa e o soquete de rede fecha. Se dá certo, o
    /// `intake` passa a entregar a mídia a esta publicação, e só a ela: uma publicação anterior
    /// no mesmo `intake` deixa de receber mídia a partir daqui (é assim que se reconecta sem
    /// mexer no codificador).
    ///
    /// Erros: `AnswerRejected` se a resposta não pode ser lida ou aplicada; `NoH264` ou `NoOpus`
    /// se o servidor não aceitou o codec ou recusou a mídia; `Socket` se o soquete ou as threads
    /// não puderam ser preparados (nesse caso nenhuma thread fica rodando e o soquete fecha).
    pub fn start(self, answer_sdp: &str, intake: &RtpIntake) -> Result<Publisher, PublishError> {
        let PendingPublisher {
            mut session,
            socket,
            ..
        } = self;
        session.accept_answer(answer_sdp)?;
        Publisher::launch(session, socket, intake)
    }
}

impl Publisher {
    /// Liga `session` (com a resposta já aceita) ao soquete de rede e a `intake`: as duas
    /// threads começam e, por último, a mídia do `intake` passa a vir para esta publicação.
    fn launch(
        mut session: Session,
        socket: UdpSocket,
        intake: &RtpIntake,
    ) -> Result<Publisher, PublishError> {
        session.use_media_origin(intake.media_origin());
        let socket = Arc::new(socket);
        let payload_types = (session.video_pt(), session.audio_pt());

        let (queue, inbox) = sync_channel(QUEUE);
        let (events_tx, events) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let guard_events = events_tx.clone();
        let driver = Driver {
            session,
            socket: socket.clone(),
            inbox,
            events: events_tx,
            stop: stop.clone(),
            discarded: IntakeCounter::from_now(intake.discarded()),
            missing: IntakeCounter::from_now(intake.missing()),
        };
        let main = Builder::new()
            .name("live-publish-loop".to_string())
            .spawn(move || run_guarded(&guard_events, move || driver.run()))
            .map_err(socket_error)?;
        let mut publisher = Publisher {
            events,
            wake: queue.clone(),
            stop: stop.clone(),
            main: Some(main),
            net: None,
            socket: socket.clone(),
        };

        let reader = NetReader {
            socket,
            queue: queue.clone(),
            stop,
        };
        // Se esta falhar, o `drop` de `publisher` para e junta o laço, e o soquete fecha.
        let net = Builder::new()
            .name("live-publish-net".to_string())
            .spawn(move || reader.run())
            .map_err(socket_error)?;
        publisher.net = Some(net);

        // Por último: até aqui uma falha não tira a mídia de uma publicação anterior.
        intake.attach(queue);
        if let (Some(video), Some(audio)) = payload_types {
            log::info!("publicador: iniciado, vídeo pt {video}, áudio pt {audio}");
        }
        Ok(publisher)
    }
}

/// Uma publicação em andamento: duas threads levam ao servidor o RTP que chega ao `RtpIntake`.
///
/// O que acontece com ela chega por `events`. Dois fatos para quem monta prazos em cima disso:
///
/// - Enquanto a conexão não se completa, não sai `Connected`, `Disconnected` nem `Failed`. Saem
///   `Stats`, a cada `stats_interval` contado do `start`, sem nada enviado (`video_packets`,
///   `audio_packets` e `bytes` em zero) e com `dropped` crescendo enquanto chega mídia às
///   portas locais. Um `Stats` não é sinal de que a conexão está andando: quem chama precisa de
///   um prazo próprio entre `start` e o primeiro `Connected`, medido até o `Connected` e não
///   até um evento qualquer; esta crate não tem nenhum, de propósito.
/// - Uma rede que fica muda só é relatada como `Disconnected` depois de cerca de 20 s, e a
///   conexão só volta sozinha (com um novo `Connected`) se o servidor continuar sondando o
///   caminho. Senão, quem chama abre uma nova sessão (`PendingPublisher::new` e `start`) no
///   mesmo `RtpIntake`.
///
/// Depois de um `Failed` a publicação acabou: nada mais é enviado nem relatado. `stop` (ou
/// soltar o `Publisher`) continua necessário para liberar as threads e o soquete, e volta logo.
pub struct Publisher {
    events: Receiver<PublisherEvent>,
    /// Para acordar o laço na parada; a parada não depende dele (ver `shutdown`).
    wake: SyncSender<Msg>,
    stop: Arc<AtomicBool>,
    /// A thread do laço (`live-publish-loop`), até ser juntada.
    main: Option<JoinHandle<()>>,
    /// A leitora da rede (`live-publish-net`), até ser juntada ou deixada para trás.
    net: Option<JoinHandle<()>>,
    /// O soquete de rede, o mesmo que a leitora lê: é por ele que a parada a acorda, também
    /// depois que o laço acabou sozinho e soltou a parte dele.
    socket: Arc<UdpSocket>,
}

impl Publisher {
    /// Os eventos da publicação, na ordem em que aconteceram: `Connected`, `Disconnected`,
    /// `Failed` e, a cada `stats_interval` desde o `start` (também antes da conexão), `Stats`.
    ///
    /// Um canal fechado (`recv` devolve erro) quer dizer que a publicação acabou: a thread do
    /// laço terminou, e nada mais vai ser enviado nem relatado. Trate como um `Failed`.
    pub fn events(&self) -> &Receiver<PublisherEvent> {
        &self.events
    }

    /// Encerra a publicação: avisa o servidor se a conexão estava de pé, espera as duas
    /// threads e fecha o soquete de rede. Volta em pouco tempo mesmo sem rede: o laço vê o
    /// pedido na hora (com a fila cheia, em até 100 ms) e a leitora da rede é acordada por um
    /// datagrama ao próprio soquete. Uma leitora que não termina em 2 s fica para trás, com um
    /// aviso no log, e `stop` volta assim mesmo. Soltar o `Publisher` sem chamar `stop` faz o
    /// mesmo.
    ///
    /// A mídia que chegar ao `RtpIntake` depois disso é descartada, até outra publicação
    /// começar nele.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Só para acordar o laço mais cedo. Com a fila cheia de mídia o envio falha, e a
        // bandeira basta: o laço a olha a cada volta.
        let _ = self.wake.try_send(Msg::Stop);
        if let Some(main) = self.main.take() {
            let _ = main.join();
        }
        // Com o laço terminado a fila fechou: uma leitora presa no envio à fila já saiu. Presa
        // no soquete, ela só volta com o datagrama de despertar, também quando o laço acabou
        // sozinho muito antes e nada mais chega da rede.
        if let Some(net) = self.net.take() {
            stop_reader(net, &self.socket, "publicador: a leitora da rede");
        }
    }
}

impl Drop for Publisher {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn socket_error(e: std::io::Error) -> PublishError {
    PublishError::Socket(e.kind())
}

/// Roda `body` (o laço da publicação) e não deixa um pânico dele terminar a thread em silêncio:
/// o pânico vira um `Failed(Engine)` em `events` e um `warn` sem nada do pânico. O que `body`
/// possuía (a sessão, a fila, o soquete) é solto no desenrolar, e a publicação termina como
/// qualquer outra que falhou: `stop` e `Drop` continuam voltando logo.
fn run_guarded(events: &Sender<PublisherEvent>, body: impl FnOnce()) {
    if panic::catch_unwind(AssertUnwindSafe(body)).is_err() {
        log::warn!("publicador: o laço parou num pânico; publicação encerrada");
        // Um envio que falha (ninguém mais lê os eventos) é ignorado.
        let _ = events.send(PublisherEvent::Failed(FailReason::Engine));
    }
}

/// O que a thread `live-publish-loop` possui.
struct Driver {
    session: Session,
    socket: Arc<UdpSocket>,
    /// A fila da sessão. Quando o laço acaba ela fecha, e o `RtpIntake` passa a descartar sem
    /// contar.
    inbox: Receiver<Msg>,
    events: Sender<PublisherEvent>,
    stop: Arc<AtomicBool>,
    /// Os pacotes que o `RtpIntake` descartou (`RtpIntake::discarded`: fila cheia ou pacote
    /// grande demais).
    discarded: IntakeCounter,
    /// Os pacotes que faltaram no `RtpIntake` (`RtpIntake::missing`: buracos na sequência).
    missing: IntakeCounter,
}

/// Um contador do `RtpIntake` e o valor dele na última olhada.
struct IntakeCounter {
    total: Arc<AtomicU64>,
    seen: u64,
}

impl IntakeCounter {
    /// Começa a olhar o contador a partir do valor de agora: o que veio antes (de uma sessão
    /// anterior no mesmo `RtpIntake`) não é desta publicação.
    fn from_now(total: Arc<AtomicU64>) -> IntakeCounter {
        let seen = total.load(Ordering::Relaxed);
        IntakeCounter { total, seen }
    }

    /// Quanto o contador andou desde a última olhada.
    fn take_new(&mut self) -> u64 {
        let total = self.total.load(Ordering::Relaxed);
        let new = total.saturating_sub(self.seen);
        self.seen = total;
        new
    }
}

impl Driver {
    fn run(mut self) {
        loop {
            let until = self.drive();
            // A sessão acabou sozinha (depois de um `Failed`).
            if self.session.is_finished() {
                break;
            }
            if self.stop.load(Ordering::Acquire) {
                self.close();
                break;
            }
            let wait = until
                .saturating_duration_since(Instant::now())
                .clamp(MIN_WAIT, MAX_WAIT);
            match self.inbox.recv_timeout(wait) {
                Ok(Msg::Net(from, data)) => self.session.handle_net(Instant::now(), from, &data),
                Ok(Msg::Rtp(track, packet, ticks)) => {
                    self.session.push_rtp(Instant::now(), track, &packet, ticks)
                }
                Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => {
                    self.close();
                    break;
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.count_intake();
        }
        self.count_intake();
        let totals = self.session.stats();
        log::info!(
            "publicador: encerrado; vídeo {} pacotes, áudio {} pacotes, {} bytes, \
             {} descartados, {} faltando, {} envios recusados, {} pedidos de quadro-chave, \
             {} carimbados pela chegada",
            totals.video_packets,
            totals.audio_packets,
            totals.bytes,
            totals.dropped,
            totals.missing,
            totals.send_failures,
            totals.keyframe_requests,
            totals.arrival_stamped
        );
    }

    /// Pede passos à sessão até vir `Idle`: envia cada `Transmit` e repassa cada evento.
    /// Devolve a hora que a sessão pediu.
    ///
    /// Um envio que o sistema recusa não encerra nada nem se repete: a biblioteca trata a
    /// perda como qualquer perda de rede. Ele é relatado à sessão, que o conta em
    /// `send_failures` quando está conectada.
    fn drive(&mut self) -> Instant {
        loop {
            match self.session.poll(Instant::now()) {
                Step::Transmit { to, data } => {
                    if self.socket.send_to(&data, to).is_err() {
                        self.session.note_send_failure();
                    }
                }
                Step::Event(event) => self.report(event),
                Step::Idle { until } => return until,
            }
        }
    }

    /// Fecha a sessão e envia o que ela tiver a enviar agora (o aviso de fechamento, se havia
    /// conexão). Não espera `is_finished`: isso pode depender da rede.
    fn close(&mut self) {
        self.session.close();
        self.drive();
    }

    fn report(&self, event: PublisherEvent) {
        match &event {
            PublisherEvent::Connected => log::info!("publicador: conectado"),
            PublisherEvent::Disconnected => log::warn!("publicador: desconectado"),
            PublisherEvent::Failed(reason) => log::warn!("publicador: falhou ({reason:?})"),
            PublisherEvent::Stats(_) => {}
        }
        // Um envio que falha (ninguém mais lê os eventos) é ignorado.
        let _ = self.events.send(event);
    }

    /// Soma à sessão o que o `RtpIntake` descartou (em `dropped`) e o que faltou nele (em
    /// `missing`) desde a última olhada.
    fn count_intake(&mut self) {
        let dropped = self.discarded.take_new();
        if dropped > 0 {
            self.session.note_dropped(dropped);
        }
        let missing = self.missing.take_new();
        if missing > 0 {
            self.session.note_missing(missing);
        }
    }
}

/// O que a thread `live-publish-net` possui.
struct NetReader {
    socket: Arc<UdpSocket>,
    queue: SyncSender<Msg>,
    stop: Arc<AtomicBool>,
}

impl NetReader {
    /// Espera cada datagrama da rede sem limite de tempo e o põe na fila.
    fn run(self) {
        let mut buf = vec![0u8; READ_BUF];
        while !self.stop.load(Ordering::Acquire) {
            let read = self.socket.recv_from(&mut buf);
            // A bandeira vem antes do que foi lido: o datagrama de despertar não vai à sessão.
            if self.stop.load(Ordering::Acquire) {
                break;
            }
            let (len, from) = match read {
                Ok(read) => read,
                // Um erro de leitura não encerra a leitora: no Windows, um envio anterior a um
                // candidato morto faz a leitura seguinte falhar com "conexão reiniciada".
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                }
            };
            // Envio que espera vaga: um datagrama da rede (STUN, DTLS) não é descartado por
            // haver mídia na fila. A espera não prende a parada, porque o laço, ao terminar,
            // fecha a fila; e com a fila fechada a leitora termina, já que ninguém mais lê.
            if self
                .queue
                .send(Msg::Net(from, buf[..len].to_vec()))
                .is_err()
            {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    use std::sync::mpsc::{channel, RecvTimeoutError};

    use super::{run_guarded, PendingPublisher, Publisher, PublisherConfig};
    use crate::testkit::{
        capture_logs, rtp_packet, Link, LivePeer, Peer, Received, CAPTURE, CEILING,
    };
    use crate::{FailReason, PublishError, PublishStats, PublisherEvent, RtpIntake, Track};

    /// Primeiro byte do payload de vídeo do FFmpeg de mentira (um NAL IDR de H.264).
    const VIDEO_TAG: u8 = 0x65;
    /// Primeiro byte do payload de som do FFmpeg de mentira (um TOC de Opus).
    const AUDIO_TAG: u8 = 0xfc;
    /// A sequência de 16 bits do pacote de contador 0, nas duas trilhas: dá a volta logo.
    const FIRST_SEQUENCE: u16 = 65530;
    /// A pausa do FFmpeg de mentira entre um par de pacotes (vídeo e som) e o seguinte.
    const PAUSE: Duration = Duration::from_millis(2);

    fn config() -> PublisherConfig {
        PublisherConfig {
            server_ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
            stats_interval: Duration::from_millis(200),
        }
    }

    /// O pacote de número `counter` de uma trilha, como o FFmpeg de mentira o envia: tipo 96
    /// (vídeo) ou 97 (som), e um payload com a marca da trilha e o contador em 4 bytes.
    fn media(track: Track, counter: u32) -> Vec<u8> {
        let (pt, tag, ticks) = match track {
            Track::Video => (96, VIDEO_TAG, 3000),
            Track::Audio => (97, AUDIO_TAG, 960),
        };
        let sequence = FIRST_SEQUENCE.wrapping_add(counter as u16);
        let mut payload = vec![tag];
        payload.extend_from_slice(&counter.to_be_bytes());
        let timestamp = counter.wrapping_mul(ticks);
        rtp_packet(pt, track == Track::Video, sequence, timestamp, &payload)
    }

    /// O contador de um pacote recebido, se ele é da trilha marcada com `tag`.
    fn counter(received: &Received, tag: u8) -> Option<u32> {
        match received.payload.as_slice() {
            [t, a, b, c, d] if *t == tag => Some(u32::from_be_bytes([*a, *b, *c, *d])),
            _ => None,
        }
    }

    /// Os pacotes recebidos da trilha `tag`, com o contador de cada um, na ordem de chegada.
    fn track(received: &[Received], tag: u8) -> Vec<(&Received, u32)> {
        received
            .iter()
            .filter_map(|r| counter(r, tag).map(|c| (r, c)))
            .collect()
    }

    fn count(received: &[Received], tag: u8) -> usize {
        track(received, tag).len()
    }

    /// O FFmpeg de mentira: uma thread que manda às portas do `RtpIntake` um pacote de vídeo e
    /// um de som por volta, com `pause` entre as voltas (`None`: sem pausa nenhuma), até sair de
    /// escopo.
    struct FakeEncoder {
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    impl FakeEncoder {
        fn start(intake: &RtpIntake, pause: Option<Duration>) -> FakeEncoder {
            let video = SocketAddr::from((Ipv4Addr::LOCALHOST, intake.video_port()));
            let audio = SocketAddr::from((Ipv4Addr::LOCALHOST, intake.audio_port()));
            let stop = Arc::new(AtomicBool::new(false));
            let thread = {
                let stop = stop.clone();
                std::thread::spawn(move || {
                    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
                    let mut counter = 0u32;
                    while !stop.load(Ordering::Relaxed) {
                        let _ = socket.send_to(&media(Track::Video, counter), video);
                        let _ = socket.send_to(&media(Track::Audio, counter), audio);
                        counter = counter.wrapping_add(1);
                        if let Some(pause) = pause {
                            std::thread::sleep(pause);
                        }
                    }
                })
            };
            FakeEncoder {
                stop,
                thread: Some(thread),
            }
        }
    }

    impl Drop for FakeEncoder {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    /// Espera, com teto `CEILING`, o primeiro evento que satisfaça `wanted`, e devolve todos os
    /// eventos vistos até ele, inclusive.
    fn events_until(
        publisher: &Publisher,
        wanted: impl Fn(&PublisherEvent) -> bool,
    ) -> Vec<PublisherEvent> {
        let deadline = Instant::now() + CEILING;
        let mut seen = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match publisher.events().recv_timeout(left) {
                Ok(event) => {
                    let done = wanted(&event);
                    seen.push(event);
                    if done {
                        return seen;
                    }
                }
                Err(e) => panic!("o evento esperado não chegou ({e}); vistos: {seen:?}"),
            }
        }
    }

    /// Espera, com teto `CEILING`, o primeiro evento que satisfaça `wanted`; os anteriores são
    /// descartados.
    fn wait_event(
        publisher: &Publisher,
        wanted: impl Fn(&PublisherEvent) -> bool,
    ) -> PublisherEvent {
        let mut seen = events_until(publisher, wanted);
        seen.pop()
            .expect("events_until devolve ao menos o evento esperado")
    }

    fn wait_connected(publisher: &Publisher) {
        wait_event(publisher, |e| *e == PublisherEvent::Connected);
    }

    /// `new`, a resposta de um `Peer` com soquete (passada por `edit`), o `Peer` rodando e
    /// `start` no `intake`.
    fn publish(intake: &RtpIntake, edit: impl FnOnce(String) -> String) -> (Publisher, LivePeer) {
        let pending = PendingPublisher::new(config()).unwrap();
        let mut peer = Peer::on_socket();
        let answer = edit(peer.answer(pending.offer_sdp()));
        let peer = peer.serve();
        let publisher = pending.start(&answer, intake).unwrap();
        (publisher, peer)
    }

    /// Uma porta UDP de 127.0.0.1 que foi ligada e solta: ninguém a escuta.
    fn dead_port() -> u16 {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        socket.local_addr().unwrap().port()
    }

    /// Uma linha de candidato para uma porta morta, com prioridade maior que a dos candidatos
    /// que o `str0m` escreve (2130706175 na prova).
    fn dead_candidate() -> String {
        format!(
            "a=candidate:9 1 udp 2130706431 127.0.0.1 {} typ host",
            dead_port()
        )
    }

    /// A resposta com `line` antes de cada bloco de linhas `a=candidate`; com `keep` falso, os
    /// candidatos do `Peer` saem e `line` fica sendo o único.
    fn with_candidate(answer: &str, line: &str, keep: bool) -> String {
        let mut out = String::new();
        let mut in_block = false;
        for l in answer.lines().map(str::trim_end) {
            let candidate = l.starts_with("a=candidate");
            if candidate && !in_block {
                out.push_str(line);
                out.push_str("\r\n");
            }
            in_block = candidate;
            if !candidate || keep {
                out.push_str(l);
                out.push_str("\r\n");
            }
        }
        assert!(out.contains(line), "a resposta não tem linha a=candidate");
        out
    }

    /// O endereço do candidato da oferta (`... <ip> <porta> typ host`).
    fn offer_candidate(offer: &str) -> SocketAddr {
        let line = offer
            .lines()
            .find(|l| l.starts_with("a=candidate"))
            .unwrap();
        let fields: Vec<&str> = line.split_whitespace().collect();
        SocketAddr::new(fields[4].parse().unwrap(), fields[5].parse().unwrap())
    }

    #[test]
    fn a_panic_in_the_loop_is_reported_as_failed_engine() {
        let (events_tx, events) = channel();
        let thread = std::thread::Builder::new()
            .name("live-publish-loop".to_string())
            .spawn(move || run_guarded(&events_tx, || panic!("pânico de teste")))
            .unwrap();

        assert!(thread.join().is_ok(), "o pânico saiu da thread do laço");
        // O remetente morreu com a thread: o canal fecha depois do que foi enviado.
        let seen: Vec<PublisherEvent> = events.iter().collect();
        assert_eq!(seen, [PublisherEvent::Failed(FailReason::Engine)]);
    }

    #[test]
    fn publisher_types_are_send() {
        fn assert_send<T: Send>() {}
        assert_send::<Publisher>();
        assert_send::<PendingPublisher>();
    }

    #[test]
    fn publishes_to_a_peer_over_loopback() {
        let intake = RtpIntake::bind().unwrap();
        let (publisher, peer) = publish(&intake, |answer| answer);
        let _encoder = FakeEncoder::start(&intake, Some(PAUSE));

        wait_connected(&publisher);
        assert!(
            peer.wait_for(|r| count(r, VIDEO_TAG) >= 100 && count(r, AUDIO_TAG) >= 100),
            "recebido: {} de vídeo, {} de som",
            peer.received(|r| count(r, VIDEO_TAG)),
            peer.received(|r| count(r, AUDIO_TAG))
        );
        publisher.stop();

        peer.received(|received| {
            let videos = track(received, VIDEO_TAG);
            let audios = track(received, AUDIO_TAG);
            assert_eq!(videos.len() + audios.len(), received.len());
            for (packets, sent_pt) in [(&videos, 96), (&audios, 97)] {
                let pt = packets[0].0.pt;
                assert_ne!(pt, sent_pt);
                for (r, c) in packets {
                    assert_eq!(r.pt, pt);
                    assert_eq!(r.sequence, FIRST_SEQUENCE.wrapping_add(*c as u16));
                }
                // A ordem de chegada não conta: um datagrama perdido no loopback volta por
                // retransmissão, depois dos seguintes.
                let counters: HashSet<u32> = packets.iter().map(|(_, c)| *c).collect();
                assert_eq!(
                    counters.len(),
                    packets.len(),
                    "contador repetido no tipo {pt}"
                );
            }
        });
    }

    /// `stop()` numa thread à parte, com prazo: uma regressão falha o teste em vez de travar a
    /// suíte.
    fn stop_within(publisher: Publisher, deadline: Duration) {
        let (done_tx, done) = channel();
        std::thread::spawn(move || {
            publisher.stop();
            let _ = done_tx.send(());
        });
        assert!(
            done.recv_timeout(deadline).is_ok(),
            "stop() não voltou em {deadline:?}"
        );
    }

    #[test]
    fn the_network_socket_has_no_read_timeout() {
        let intake = RtpIntake::bind().unwrap();
        let (publisher, _peer) = publish(&intake, |answer| answer);
        assert_eq!(publisher.socket.read_timeout().unwrap(), None);
        publisher.stop();
    }

    #[test]
    fn stop_returns_when_the_server_is_silent() {
        let intake = RtpIntake::bind().unwrap();
        let pending = PendingPublisher::new(config()).unwrap();
        let mut peer = Peer::on_socket();
        let server = peer.addr();
        let answer = peer.answer(pending.offer_sdp());
        let peer = peer.serve();
        let publisher = pending.start(&answer, &intake).unwrap();
        wait_connected(&publisher);

        // O `Peer` para de vez e um soquete mudo toma o endereço dele: o que o publicador envia
        // chega a algum lugar (sem o aviso de porta inalcançável, que no Windows faria a
        // leitura voltar com erro), e nada volta.
        drop(peer);
        let freeing = Instant::now();
        let _silent = loop {
            match UdpSocket::bind(server) {
                Ok(socket) => break socket,
                Err(e) => assert!(freeing.elapsed() < Duration::from_secs(1), "{e}"),
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        // Pausa legítima: o cenário é o de um servidor calado, e não há sinal de que a leitora
        // está parada no soquete; 200 ms sem nada chegar a deixam lá.
        std::thread::sleep(Duration::from_millis(200));
        stop_within(publisher, Duration::from_secs(1));
    }

    #[test]
    fn drop_returns_after_the_loop_ended_by_itself() {
        let intake = RtpIntake::bind().unwrap();
        // A sessão falha como em `peer_closing_reports_failed_closed`: o servidor a encerra.
        let mut link = Link::new(Duration::from_secs(1));
        link.connect();
        link.peer.close();
        link.run(50);
        assert_eq!(link.count(&PublisherEvent::Failed(FailReason::Closed)), 1);
        let Link { session, .. } = link;
        // Um soquete de rede a que nada chega.
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let publisher = Publisher::launch(session, socket, &intake).unwrap();

        // O laço acaba sozinho e fecha o canal de eventos; a leitora da rede segue bloqueada.
        let deadline = Instant::now() + CEILING;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match publisher.events().recv_timeout(left) {
                Ok(_) => {}
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => panic!("o laço não acabou sozinho"),
            }
        }

        let (done_tx, done) = channel();
        std::thread::spawn(move || {
            drop(publisher);
            let _ = done_tx.send(());
        });
        assert!(
            done.recv_timeout(Duration::from_secs(1)).is_ok(),
            "soltar o Publisher não voltou em 1 s"
        );
    }

    #[test]
    fn connects_while_rtp_is_already_flowing() {
        let intake = RtpIntake::bind().unwrap();
        let _encoder = FakeEncoder::start(&intake, None);
        let (publisher, _peer) = publish(&intake, |answer| answer);

        wait_connected(&publisher);
        wait_event(
            &publisher,
            |e| matches!(e, PublisherEvent::Stats(s) if s.dropped > 0 && s.video_packets > 0),
        );
        // Com a mídia chegando sem pausa, o `stop()` tem de voltar no prazo.
        stop_within(publisher, Duration::from_secs(1));
    }

    #[test]
    fn a_rejected_start_leaves_the_running_publisher_alone() {
        let intake = RtpIntake::bind().unwrap();
        let _encoder = FakeEncoder::start(&intake, Some(PAUSE));
        let (first, first_peer) = publish(&intake, |answer| answer);
        wait_connected(&first);
        assert!(first_peer.wait_for(|r| count(r, VIDEO_TAG) >= 20 && count(r, AUDIO_TAG) >= 20));

        let pending = PendingPublisher::new(config()).unwrap();
        let candidate = offer_candidate(pending.offer_sdp());
        assert_eq!(
            pending.start("isto não é sdp", &intake).err(),
            Some(PublishError::AnswerRejected)
        );

        // A mídia continua indo para o primeiro.
        let before = first_peer.received(|r| r.len());
        assert!(
            first_peer.wait_for(|r| r.len() >= before + 20),
            "o primeiro parou de receber"
        );
        // O soquete de rede do que falhou fechou.
        let freeing = Instant::now();
        loop {
            match UdpSocket::bind(candidate) {
                Ok(_) => break,
                Err(e) => assert!(freeing.elapsed() < Duration::from_secs(1), "{e}"),
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        first.stop();
    }

    #[test]
    fn survives_a_dead_remote_candidate() {
        let intake = RtpIntake::bind().unwrap();
        let dead = dead_candidate();
        let (publisher, peer) = publish(&intake, |answer| with_candidate(&answer, &dead, true));
        let _encoder = FakeEncoder::start(&intake, Some(PAUSE));

        wait_connected(&publisher);
        assert!(peer.wait_for(|r| count(r, VIDEO_TAG) >= 20 && count(r, AUDIO_TAG) >= 20));
        publisher.stop();
    }

    #[test]
    fn second_publisher_takes_over_the_same_ports() {
        let intake = RtpIntake::bind().unwrap();
        let ports = (intake.video_port(), intake.audio_port());
        let _encoder = FakeEncoder::start(&intake, Some(PAUSE));

        let (first, first_peer) = publish(&intake, |answer| answer);
        wait_connected(&first);
        assert!(first_peer.wait_for(|r| count(r, VIDEO_TAG) >= 20 && count(r, AUDIO_TAG) >= 20));

        let pending = PendingPublisher::new(config()).unwrap();
        let mut second_peer = Peer::on_socket();
        let answer = second_peer.answer(pending.offer_sdp());
        let second_peer = second_peer.serve();
        // O último contador de cada trilha que o primeiro viu antes da troca.
        let last = |tag| first_peer.received(|r| track(r, tag).iter().map(|(_, c)| *c).max());
        let (last_video, last_audio) = (last(VIDEO_TAG).unwrap(), last(AUDIO_TAG).unwrap());
        let second = pending.start(&answer, &intake).unwrap();

        wait_connected(&second);
        assert!(second_peer.wait_for(|r| count(r, VIDEO_TAG) >= 20 && count(r, AUDIO_TAG) >= 20));
        second_peer.received(|received| {
            for (tag, last) in [(VIDEO_TAG, last_video), (AUDIO_TAG, last_audio)] {
                let first_seen = track(received, tag).iter().map(|(_, c)| *c).min();
                assert!(first_seen.unwrap() > last, "{first_seen:?} <= {last}");
            }
        });

        first.stop();
        let before = second_peer.received(|r| r.len());
        assert!(second_peer.wait_for(|r| r.len() >= before + 20));
        assert_eq!((intake.video_port(), intake.audio_port()), ports);
        second.stop();
    }

    #[test]
    fn stop_before_connect_returns_fast_and_frees_ports() {
        let intake = RtpIntake::bind().unwrap();
        let pending = PendingPublisher::new(config()).unwrap();
        let candidate = offer_candidate(pending.offer_sdp());
        let mut peer = Peer::new(Instant::now());
        let answer = with_candidate(&peer.answer(pending.offer_sdp()), &dead_candidate(), false);
        let publisher = pending.start(&answer, &intake).unwrap();

        let stopping = Instant::now();
        publisher.stop();
        assert!(
            stopping.elapsed() < Duration::from_secs(1),
            "{:?}",
            stopping.elapsed()
        );

        let freeing = Instant::now();
        loop {
            match UdpSocket::bind(candidate) {
                Ok(_) => break,
                Err(e) => assert!(freeing.elapsed() < Duration::from_secs(1), "{e}"),
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn stop_tells_a_connected_peer() {
        let intake = RtpIntake::bind().unwrap();
        let (publisher, peer) = publish(&intake, |answer| answer);
        wait_connected(&publisher);

        publisher.stop();
        assert!(peer.wait_closed(), "o Peer não viu o fechamento");
    }

    #[test]
    fn stats_come_before_the_connection_with_nothing_sent() {
        let intake = RtpIntake::bind().unwrap();
        let pending = PendingPublisher::new(config()).unwrap();
        let mut peer = Peer::new(Instant::now());
        let answer = with_candidate(&peer.answer(pending.offer_sdp()), &dead_candidate(), false);
        let publisher = pending.start(&answer, &intake).unwrap();
        let _encoder = FakeEncoder::start(&intake, Some(PAUSE));

        // O único candidato é uma porta morta: a conexão nunca se completa.
        let seen = events_until(
            &publisher,
            |e| matches!(e, PublisherEvent::Stats(s) if s.dropped > 0),
        );
        publisher.stop();
        let nothing_sent = |e: &PublisherEvent| {
            matches!(e, PublisherEvent::Stats(s)
                if s.video_packets == 0 && s.audio_packets == 0 && s.bytes == 0)
        };
        assert!(seen.iter().all(nothing_sent), "{seen:?}");
    }

    #[test]
    fn intake_discards_since_start_are_counted() {
        let intake = RtpIntake::bind().unwrap();
        // Descartes de antes do `start` (de uma sessão anterior) não são desta publicação.
        let discarded = intake.discarded();
        discarded.fetch_add(1000, Ordering::Relaxed);
        let (publisher, _peer) = publish(&intake, |answer| answer);
        wait_connected(&publisher);

        // Sem mídia, a sessão não descarta nada: todo `dropped` vem do `RtpIntake`.
        discarded.fetch_add(7, Ordering::Relaxed);
        let stats = wait_event(
            &publisher,
            |e| matches!(e, PublisherEvent::Stats(s) if s.dropped > 0),
        );
        publisher.stop();
        assert!(
            matches!(stats, PublisherEvent::Stats(s) if s.dropped == 7),
            "{stats:?}"
        );
    }

    #[test]
    fn missing_reaches_the_statistics() {
        let intake = RtpIntake::bind().unwrap();
        let pending = PendingPublisher::new(config()).unwrap();
        let mut peer = Peer::new(Instant::now());
        let answer = with_candidate(&peer.answer(pending.offer_sdp()), &dead_candidate(), false);
        let publisher = pending.start(&answer, &intake).unwrap();

        // Um buraco de dois pacotes na sequência do vídeo.
        let from = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        for sequence in [100, 101, 104] {
            let packet = rtp_packet(96, true, sequence, 0, &[VIDEO_TAG]);
            from.send_to(&packet, (Ipv4Addr::LOCALHOST, intake.video_port()))
                .unwrap();
        }
        let stats = wait_event(
            &publisher,
            |e| matches!(e, PublisherEvent::Stats(s) if s.missing > 0),
        );
        publisher.stop();
        assert!(
            matches!(stats, PublisherEvent::Stats(s) if s.missing == 2),
            "{stats:?}"
        );
    }

    #[test]
    fn stats_arrive_while_connected() {
        let intake = RtpIntake::bind().unwrap();
        let (publisher, peer) = publish(&intake, |answer| answer);
        let _encoder = FakeEncoder::start(&intake, Some(PAUSE));

        wait_connected(&publisher);
        assert!(peer.wait_for(|r| count(r, VIDEO_TAG) >= 1));
        // O que saiu antes da mídia chegar ao `Peer` fica de fora: um `Stats` do intervalo em
        // que ainda não havia mídia teria `kbps` zero por direito.
        for _ in publisher.events().try_iter() {}

        let flowing = Instant::now();
        let mut stats: Vec<(Duration, PublishStats)> = Vec::new();
        while stats.len() < 2 || flowing.elapsed() < Duration::from_secs(1) {
            if let PublisherEvent::Stats(s) =
                wait_event(&publisher, |e| matches!(e, PublisherEvent::Stats(_)))
            {
                stats.push((flowing.elapsed(), s));
            }
        }
        publisher.stop();

        assert!(
            stats
                .windows(2)
                .all(|w| w[0].1.video_packets < w[1].1.video_packets),
            "{stats:?}"
        );
        assert!(stats.iter().all(|(_, s)| s.kbps > 0), "{stats:?}");
    }

    #[test]
    fn the_intake_origin_reaches_the_session() {
        let intake = RtpIntake::bind().unwrap();
        // Uma origem um minuto atrás: os pacotes de mentira (menos de meio minuto de mídia)
        // cabem no tempo de mídia. Sem a origem na sessão todos sairiam pela hora de chegada.
        let origin = Instant::now()
            .checked_sub(Duration::from_secs(60))
            .expect("o relógio da máquina tem mais de um minuto");
        intake.set_media_origin(origin);
        let (publisher, _peer) = publish(&intake, |answer| answer);
        let _encoder = FakeEncoder::start(&intake, Some(PAUSE));

        wait_connected(&publisher);
        let seen = events_until(
            &publisher,
            |e| matches!(e, PublisherEvent::Stats(s) if s.video_packets >= 5),
        );
        publisher.stop();

        let Some(PublisherEvent::Stats(stats)) = seen.last() else {
            panic!("sem estatísticas: {seen:?}");
        };
        assert!(stats.video_packets >= 5, "{stats:?}");
        assert_eq!(stats.arrival_stamped, 0, "{stats:?}");
    }

    /// O valor da primeira linha `prefix` de um SDP (por exemplo `a=ice-pwd:`).
    fn attribute<'a>(sdp: &'a str, prefix: &str) -> &'a str {
        sdp.lines()
            .find_map(|l| l.trim_end().strip_prefix(prefix))
            .unwrap()
    }

    /// Os valores que não podem aparecer em log de um lado da troca: `ice-ufrag`, `ice-pwd` e o
    /// fingerprint, este em hexadecimal (como o SDP e o `Display` da biblioteca o escrevem) e
    /// como lista de bytes (como sai do `Debug` derivado da biblioteca).
    fn secrets(side: &str, sdp: &str) -> Vec<(String, String)> {
        let (_, digest) = attribute(sdp, "a=fingerprint:").split_once(' ').unwrap();
        let bytes: Vec<u8> = digest
            .split(':')
            .map(|b| u8::from_str_radix(b, 16).unwrap())
            .collect();
        vec![
            (
                format!("ice-ufrag da {side}"),
                attribute(sdp, "a=ice-ufrag:").to_owned(),
            ),
            (
                format!("ice-pwd da {side}"),
                attribute(sdp, "a=ice-pwd:").to_owned(),
            ),
            (format!("fingerprint da {side}"), digest.to_owned()),
            (
                format!("fingerprint da {side} em bytes"),
                format!("{bytes:?}"),
            ),
        ]
    }

    #[test]
    fn nothing_logged_carries_sdp_secrets() {
        capture_logs();
        let intake = RtpIntake::bind().unwrap();
        let pending = PendingPublisher::new(config()).unwrap();
        let mut peer = Peer::on_socket();
        let answer = peer.answer(pending.offer_sdp());
        let mut values = secrets("oferta", pending.offer_sdp());
        values.extend(secrets("resposta", &answer));
        let peer = peer.serve();
        let publisher = pending.start(&answer, &intake).unwrap();
        let _encoder = FakeEncoder::start(&intake, Some(PAUSE));

        wait_connected(&publisher);
        assert!(peer.wait_for(|r| count(r, VIDEO_TAG) >= 20));
        publisher.stop();

        let records = CAPTURE.records();
        // A ponte tracing -> log tem de estar viva: sem registro do str0m, o teste é cego.
        assert!(
            records.iter().any(|r| r.target.starts_with("str0m")),
            "nenhum registro do str0m chegou ao log"
        );
        assert!(records
            .iter()
            .any(|r| r.target.starts_with("live_publish::publisher")));
        // Os nomes dos atributos valem para os registros da crate em qualquer nível e para os da
        // biblioteca do INFO para cima: em DEBUG ela escreve "DTLS verify remote fingerprint",
        // que não leva segredo. Os valores valem para qualquer alvo do DEBUG para cima; o TRACE
        // da biblioteca leva credenciais e o app nunca o liga.
        let words = ["ice-pwd", "ice-ufrag", "fingerprint"];
        for r in records.iter() {
            let ours = r.target.starts_with("live_publish");
            if ours || r.level <= log::Level::Info {
                for word in words {
                    assert!(
                        !r.text.contains(word),
                        "{} {}: contém {word}",
                        r.level,
                        r.target
                    );
                }
            }
            if !(ours || r.level <= log::Level::Debug) {
                continue;
            }
            for (what, value) in &values {
                assert!(
                    !r.text.contains(value.as_str()),
                    "{} {}: contém o {what}",
                    r.level,
                    r.target
                );
            }
        }
    }
}
