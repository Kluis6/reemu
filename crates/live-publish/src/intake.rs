//! As portas locais de RTP, que vivem mais que qualquer sessão WebRTC.
//!
//! O codificador escreve RTP em duas portas UDP de 127.0.0.1 e não sabe nada da sessão. Quando
//! a sessão cai e outra a substitui (reconexão), a nova é anexada ao mesmo `RtpIntake` com
//! `attach` e o codificador nunca percebe: as portas continuam as mesmas. As threads leitoras
//! repassam cada datagrama como veio, menos os de mais de `MAX_RTP_PACKET` bytes, que descartam
//! e contam; separar mídia de lixo é trabalho da sessão.
//!
//! As leitoras esperam sem limite de tempo: no Windows, uma leitura com prazo pode perder o
//! datagrama que chega no instante em que o prazo vence. Para parar uma leitora, quem a possui
//! levanta a bandeira de parada e manda um datagrama ao próprio soquete dela (o datagrama de
//! despertar); a leitora olha a bandeira assim que qualquer leitura volta, antes de tratar o que
//! leu. `stop_readers` faz essa parada, com as duas leitoras daqui juntas; `stop_reader` a faz
//! com a leitora da rede do publicador.
//!
//! As leitoras também acompanham a sequência RTP de cada trilha e contam os buracos
//! (`RtpIntake::missing`): pacotes que o codificador numerou e que nunca chegaram à leitura.
//! A contagem vem antes de qualquer descarte, para que um pacote lido e descartado não conte
//! também como faltando.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};

use crate::clock::TrackClock;
use crate::net::bind_rtp_pair;
use crate::rtp::MAX_RTP_PACKET;
use crate::{PublishError, Track};

/// Mensagem entregue à fila da sessão.
///
/// Só os testes derivam `Debug`: a mensagem leva bytes crus da rede, e o STUN carrega o
/// `ice-ufrag`.
#[derive(PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum Msg {
    /// Datagrama de rede vindo do servidor de mídia.
    Net(SocketAddr, Vec<u8>),
    /// Datagrama de RTP vindo do codificador local, com os ticks do relógio RTP da trilha desde o
    /// primeiro pacote dela (zero num datagrama curto demais para ter cabeçalho).
    Rtp(Track, Vec<u8>, u64),
    /// Pedido de parada da sessão.
    Stop,
}

/// Capacidade da fila de cada sessão.
pub(crate) const QUEUE: usize = 2048;

/// Tamanho do buffer de leitura: um byte além do maior pacote aceito, para que uma leitura que
/// o enche (um pacote grande demais, talvez cortado) seja reconhecida e descartada.
const READ_BUF: usize = MAX_RTP_PACKET + 1;
/// O erro do Windows para um datagrama maior que o buffer de leitura (WSAEMSGSIZE, "Message too
/// long"; <https://learn.microsoft.com/windows/win32/winsock/windows-sockets-error-codes-2>).
/// A biblioteca padrão não o traduz para um `ErrorKind` estável, então ele é reconhecido pelo
/// código. Em outro sistema nenhum erro tem esse número.
const WSAEMSGSIZE: i32 = 10040;
/// O cabeçalho fixo do RTP. Um datagrama menor que ele não entra na contagem de buracos.
const RTP_HEADER: usize = 12;
/// Quanto a parada insiste com datagramas de despertar antes de deixar a leitora para trás.
const STOP_LIMIT: Duration = Duration::from_secs(2);
/// Pausa entre dois datagramas de despertar.
const WAKE_PAUSE: Duration = Duration::from_millis(5);
/// O datagrama de despertar. O conteúdo não importa: a leitora olha a bandeira antes dos bytes.
const WAKE: [u8; 1] = [0];

type Sink = Arc<Mutex<Option<SyncSender<Msg>>>>;

/// As duas portas de RTP locais (vídeo e áudio) e as threads que as leem.
///
/// Um remetente só por porta em cada sessão: a sessão trava cada trilha na origem (o SSRC) do
/// primeiro pacote que envia, e descarta e conta em `dropped` os de outra origem. Um codificador
/// novo exige um `RtpIntake` novo: a contagem do tempo de mídia e a origem do tempo de mídia são
/// deste par de portas. Trocar de sessão com o mesmo codificador continua valendo. Pacotes de
/// mais de 1500 bytes nunca são repassados: são descartados e contados.
pub struct RtpIntake {
    video_port: u16,
    audio_port: u16,
    sink: Sink,
    /// A hora de relógio do tempo de mídia zero das duas trilhas, definida uma vez só.
    media_origin: Arc<OnceLock<Instant>>,
    stop: Arc<AtomicBool>,
    discarded: Arc<AtomicU64>,
    missing: Arc<AtomicU64>,
    /// Cada leitora, o soquete que ela lê (o mesmo, compartilhado: é por ele que a parada a
    /// acorda) e o nome dela no aviso de `stop_readers`.
    readers: Vec<(JoinHandle<()>, Arc<UdpSocket>, &'static str)>,
    // As vizinhas (porta + 1) ficam ligadas e ninguém as lê: o RTCP do codificador cai nelas.
    _neighbours: [UdpSocket; 2],
}

impl RtpIntake {
    /// Reserva os dois pares de portas e começa a ler as de RTP.
    pub fn bind() -> Result<RtpIntake, PublishError> {
        let (video, video_rtcp) = bind_rtp_pair()?;
        let (audio, audio_rtcp) = bind_rtp_pair()?;
        let video_port = local_port(&video)?;
        let audio_port = local_port(&audio)?;

        let sink: Sink = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let discarded = Arc::new(AtomicU64::new(0));
        let missing = Arc::new(AtomicU64::new(0));
        let mut intake = RtpIntake {
            video_port,
            audio_port,
            sink: sink.clone(),
            media_origin: Arc::new(OnceLock::new()),
            stop: stop.clone(),
            discarded: discarded.clone(),
            missing: missing.clone(),
            readers: Vec::new(),
            _neighbours: [video_rtcp, audio_rtcp],
        };
        for (socket, track, thread, label) in [
            (
                video,
                Track::Video,
                "live-publish-rtp-video",
                "entrada RTP: a leitora do vídeo",
            ),
            (
                audio,
                Track::Audio,
                "live-publish-rtp-audio",
                "entrada RTP: a leitora do som",
            ),
        ] {
            let socket = Arc::new(socket);
            let reader = Reader {
                socket: socket.clone(),
                track,
                sink: sink.clone(),
                stop: stop.clone(),
                discarded: discarded.clone(),
                missing: missing.clone(),
                clock: TrackClock::default(),
            };
            let handle = Builder::new()
                .name(thread.to_string())
                .spawn(move || reader.run())
                // Se falhar aqui, o `drop` de `intake` para e junta a leitora já criada.
                .map_err(|e| PublishError::Socket(e.kind()))?;
            intake.readers.push((handle, socket, label));
        }
        Ok(intake)
    }

    /// Porta UDP de 127.0.0.1 onde o codificador escreve o vídeo.
    pub fn video_port(&self) -> u16 {
        self.video_port
    }

    /// Porta UDP de 127.0.0.1 onde o codificador escreve o áudio.
    pub fn audio_port(&self) -> u16 {
        self.audio_port
    }

    /// Define a hora de relógio do tempo de mídia zero das duas trilhas: o instante que o
    /// publicador usa como origem ao carimbar cada pacote por `origem + ticks / taxa`.
    ///
    /// A primeira chamada vence e vale para toda sessão aberta neste `RtpIntake`. Sem origem, os
    /// pacotes são carimbados com a hora em que chegam.
    pub fn set_media_origin(&self, origin: Instant) {
        let _ = self.media_origin.set(origin);
    }

    /// A origem do tempo de mídia que `set_media_origin` definiu, se já definiu.
    pub fn media_origin_instant(&self) -> Option<Instant> {
        self.media_origin.get().copied()
    }

    /// A origem do tempo de mídia, que a sessão recebe ao começar.
    pub(crate) fn media_origin(&self) -> Arc<OnceLock<Instant>> {
        self.media_origin.clone()
    }

    /// A partir daqui a mídia vai para `sink`, e só para ele.
    pub(crate) fn attach(&self, sink: SyncSender<Msg>) {
        *lock(&self.sink) = Some(sink);
    }

    /// Pacotes que este `RtpIntake` descartou desde o `bind`: os que a fila do destino recusou
    /// por estar cheia e os grandes demais (mais de `MAX_RTP_PACKET` bytes), que nunca são
    /// repassados.
    ///
    /// Um datagrama maior que o buffer de leitura chega como leitura cortada no Linux, e é
    /// contado como qualquer outro grande demais; no Windows chega como erro de leitura, e é
    /// contado por melhor esforço, pelo código desse erro (`WSAEMSGSIZE`).
    pub(crate) fn discarded(&self) -> Arc<AtomicU64> {
        self.discarded.clone()
    }

    /// Pacotes que faltaram neste `RtpIntake` desde o `bind`: os buracos na sequência RTP de
    /// cada trilha, as duas somadas (ver `SequenceGaps`).
    ///
    /// No Windows, um datagrama maior que o buffer de leitura chega como erro, sem os bytes: ele
    /// conta em `discarded` e, se trazia RTP, deixa também um buraco aqui. O codificador nunca
    /// manda pacotes desse tamanho.
    pub(crate) fn missing(&self) -> Arc<AtomicU64> {
        self.missing.clone()
    }
}

impl Drop for RtpIntake {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Os soquetes saem da lista para viver até o fim da parada, que só os empresta.
        let mut threads = Vec::with_capacity(self.readers.len());
        let mut sockets = Vec::with_capacity(self.readers.len());
        for (reader, socket, label) in self.readers.drain(..) {
            threads.push((reader, label));
            sockets.push(socket);
        }
        stop_readers(
            threads
                .into_iter()
                .zip(&sockets)
                .map(|((reader, label), socket)| (reader, socket.as_ref(), label))
                .collect(),
        );
    }
}

/// Para uma leitora só: `stop_readers` com uma leitora.
pub(crate) fn stop_reader(reader: JoinHandle<()>, socket: &UdpSocket, label: &str) {
    stop_readers(vec![(reader, socket, label)]);
}

/// Para as leitoras de `readers` juntas. Cada uma vem com o soquete que lê e o nome que leva no
/// aviso, e a bandeira de parada de todas já está levantada. A cada volta, as threads que
/// terminaram são juntadas e cada uma das outras recebe o datagrama de despertar no próprio
/// soquete; depois vem uma pausa curta. As que não terminam em `STOP_LIMIT`, contado do começo
/// para todas, ficam para trás sem ser juntadas, com um aviso cada no log: parar nunca trava, e
/// o pior caso é um `STOP_LIMIT` só, quantas leitoras houver.
///
/// O datagrama vai ao endereço local do soquete (ver `wake_target`): 127.0.0.1, ::1 ou um
/// endereço da máquina em que o soquete esteja ligado. Um soquete ligado ao endereço não
/// especificado (0.0.0.0 ou ::) é acordado pelo loopback da mesma família, na mesma porta.
/// Quando o endereço em que o soquete está ligado deixou de existir (a interface caiu, por
/// exemplo), o despertar não chega: a parada termina pelo limite, com o aviso, e a thread fica
/// para trás. Um envio que falha (o buffer do soquete cheio, por exemplo) se repete na volta
/// seguinte. O aviso leva só o nome, sem endereço nem porta.
pub(crate) fn stop_readers(readers: Vec<(JoinHandle<()>, &UdpSocket, &str)>) {
    let mut waiting: Vec<_> = readers
        .into_iter()
        .map(|(reader, socket, label)| (reader, socket, wake_target(socket), label))
        .collect();
    let start = Instant::now();
    loop {
        let (finished, left): (Vec<_>, Vec<_>) = waiting
            .into_iter()
            .partition(|(reader, ..)| reader.is_finished());
        for (reader, ..) in finished {
            let _ = reader.join();
        }
        waiting = left;
        if waiting.is_empty() {
            return;
        }
        if start.elapsed() >= STOP_LIMIT {
            for (_, _, _, label) in &waiting {
                log::warn!(
                    "{label} não parou {} s depois de acordada; segue sem ser esperada",
                    STOP_LIMIT.as_secs()
                );
            }
            return;
        }
        for (_, socket, target, _) in &waiting {
            if let Some(to) = target {
                let _ = socket.send_to(&WAKE, *to);
            }
        }
        std::thread::sleep(WAKE_PAUSE);
    }
}

/// Para onde vai o datagrama de despertar de `socket`: o endereço local dele, ou, se ele está
/// ligado ao endereço não especificado (0.0.0.0 ou ::, que no Windows não é destino válido), o
/// loopback da mesma família, na mesma porta. `None` quando o sistema não diz o endereço local.
fn wake_target(socket: &UdpSocket) -> Option<SocketAddr> {
    let mut target = socket.local_addr().ok()?;
    if target.ip().is_unspecified() {
        let loopback = match target {
            SocketAddr::V4(_) => IpAddr::V4(Ipv4Addr::LOCALHOST),
            SocketAddr::V6(_) => IpAddr::V6(Ipv6Addr::LOCALHOST),
        };
        target.set_ip(loopback);
    }
    Some(target)
}

fn local_port(socket: &UdpSocket) -> Result<u16, PublishError> {
    socket
        .local_addr()
        .map(|a| a.port())
        .map_err(|e| PublishError::Socket(e.kind()))
}

/// Trava o destino atual; um `Mutex` envenenado é recuperado, não propagado.
fn lock(sink: &Sink) -> std::sync::MutexGuard<'_, Option<SyncSender<Msg>>> {
    sink.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Os buracos na sequência RTP de uma trilha, olhando cada pacote na ordem em que chega.
///
/// A origem de um pacote é o endereço de quem o mandou junto com o SSRC do cabeçalho (bytes 8 a
/// 11). O primeiro pacote, e o primeiro de uma origem diferente da anterior, só marcam a
/// referência: um processo novo do codificador sorteia outro SSRC e numera a partir de outro
/// começo aleatório, mesmo quando recebe a mesma porta de origem do anterior. Depois, com
/// `d` = número do pacote menos o da referência (em 16 bits, com volta): `d == 1` é o normal;
/// de 2 a 0x7fff faltaram `d - 1` pacotes; `d == 0` ou de 0x8000 em diante é um pacote repetido
/// ou do passado, que não conta nada nem move a referência. Um datagrama menor que o cabeçalho
/// fixo do RTP não chega aqui.
#[derive(Default)]
struct SequenceGaps {
    /// O endereço, o SSRC e o número do último pacote que moveu a referência.
    last: Option<(SocketAddr, u32, u16)>,
}

impl SequenceGaps {
    /// Registra o pacote de número `sequence` e SSRC `ssrc` vindo de `from` e devolve quantos
    /// faltaram antes dele.
    fn note(&mut self, from: SocketAddr, ssrc: u32, sequence: u16) -> u64 {
        let same_origin =
            |(source, origin, _): &(SocketAddr, u32, u16)| *source == from && *origin == ssrc;
        let Some((_, _, previous)) = self.last.filter(same_origin) else {
            self.last = Some((from, ssrc, sequence));
            return 0;
        };
        let d = sequence.wrapping_sub(previous);
        if d == 0 || d >= 0x8000 {
            return 0;
        }
        self.last = Some((from, ssrc, sequence));
        u64::from(d - 1)
    }
}

/// O que a thread de uma leitora de RTP possui.
struct Reader {
    socket: Arc<UdpSocket>,
    track: Track,
    sink: Sink,
    stop: Arc<AtomicBool>,
    discarded: Arc<AtomicU64>,
    missing: Arc<AtomicU64>,
    /// O tempo de mídia da trilha. Vive na leitora, não no destino: sobrevive à troca de sessão.
    clock: TrackClock,
}

impl Reader {
    /// Espera cada datagrama sem limite de tempo, conta os buracos da sequência e os ticks do
    /// relógio RTP, e repassa o datagrama ao destino.
    fn run(mut self) {
        let mut buf = [0u8; READ_BUF];
        let mut gaps = SequenceGaps::default();
        while !self.stop.load(Ordering::Acquire) {
            let read = self.socket.recv_from(&mut buf);
            // A bandeira vem antes do que foi lido: o datagrama de despertar nunca vira mídia.
            if self.stop.load(Ordering::Acquire) {
                break;
            }
            let (len, from) = match read {
                Ok(read) => read,
                // O datagrama maior que o buffer, no Windows (sem os bytes, nada a contar como
                // sequência).
                Err(e) if e.raw_os_error() == Some(WSAEMSGSIZE) => {
                    self.discarded.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                // Qualquer outro erro (o aviso de porta inalcançável no Windows, por exemplo) é
                // ignorado: só a bandeira encerra a leitora.
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                }
            };
            // Antes de qualquer descarte: o que chegou aqui não faltou, e o tempo de mídia conta
            // todo pacote lido.
            let mut ticks = 0;
            if len >= RTP_HEADER {
                let sequence = u16::from_be_bytes([buf[2], buf[3]]);
                let timestamp = u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]);
                let ssrc = u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]);
                let holes = gaps.note(from, ssrc, sequence);
                if holes > 0 {
                    self.missing.fetch_add(holes, Ordering::Relaxed);
                }
                ticks = self.clock.extend(timestamp);
            }
            // Uma leitura que enche o buffer passou do limite (e pode ter sido cortada).
            if len > MAX_RTP_PACKET {
                self.discarded.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let guard = lock(&self.sink);
            if let Some(tx) = guard.as_ref() {
                let msg = Msg::Rtp(self.track, buf[..len].to_vec(), ticks);
                if let Err(TrySendError::Full(_)) = tx.try_send(msg) {
                    self.discarded.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, UdpSocket};
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::{sync_channel, Receiver};
    use std::time::{Duration, Instant};

    use super::{Msg, RtpIntake, QUEUE};
    use crate::rtp::MAX_RTP_PACKET;
    use crate::testkit::rtp_packet;
    use crate::Track;

    const CEILING: Duration = Duration::from_secs(2);

    fn sender() -> UdpSocket {
        UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap()
    }

    fn send(to: u16, bytes: &[u8]) {
        sender().send_to(bytes, (Ipv4Addr::LOCALHOST, to)).unwrap();
    }

    #[test]
    fn intake_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<RtpIntake>();
    }

    #[test]
    fn intake_has_two_separate_pairs() {
        let intake = RtpIntake::bind().unwrap();
        let (v, a) = (intake.video_port(), intake.audio_port());
        assert_ne!(v, a);
        assert_ne!(v.abs_diff(a), 1);
    }

    #[test]
    fn intake_forwards_to_the_attached_sink() {
        let intake = RtpIntake::bind().unwrap();
        let (tx, rx) = sync_channel(QUEUE);
        intake.attach(tx);
        send(intake.video_port(), b"video-bytes");
        assert_eq!(
            rx.recv_timeout(CEILING).unwrap(),
            Msg::Rtp(Track::Video, b"video-bytes".to_vec(), 0)
        );
        send(intake.audio_port(), b"audio-bytes");
        assert_eq!(
            rx.recv_timeout(CEILING).unwrap(),
            Msg::Rtp(Track::Audio, b"audio-bytes".to_vec(), 0)
        );
    }

    #[test]
    fn intake_without_a_sink_drops_quietly() {
        let intake = RtpIntake::bind().unwrap();
        send(intake.video_port(), b"early");
        // Pausa legítima: não há como saber que a leitora consumiu o datagrama sem destino.
        // A leitora está bloqueada em recv e acorda com ele, então 300 ms sobram.
        std::thread::sleep(Duration::from_millis(300));
        let (tx, rx) = sync_channel(QUEUE);
        intake.attach(tx);
        send(intake.video_port(), b"late");
        assert_eq!(
            rx.recv_timeout(CEILING).unwrap(),
            Msg::Rtp(Track::Video, b"late".to_vec(), 0)
        );
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
    }

    #[test]
    fn intake_switches_sinks() {
        let intake = RtpIntake::bind().unwrap();
        let (tx_a, rx_a) = sync_channel(QUEUE);
        intake.attach(tx_a);
        send(intake.video_port(), b"a1");
        assert_eq!(
            rx_a.recv_timeout(CEILING).unwrap(),
            Msg::Rtp(Track::Video, b"a1".to_vec(), 0)
        );
        let (tx_b, rx_b) = sync_channel(QUEUE);
        intake.attach(tx_b);
        send(intake.video_port(), b"b1");
        send(intake.audio_port(), b"b2");
        // Cada porta tem a sua leitora: vídeo e áudio chegam em qualquer ordem.
        let mut got = [
            rx_b.recv_timeout(CEILING).unwrap(),
            rx_b.recv_timeout(CEILING).unwrap(),
        ];
        got.sort_by_key(|m| matches!(m, Msg::Rtp(Track::Audio, ..)));
        assert_eq!(
            got,
            [
                Msg::Rtp(Track::Video, b"b1".to_vec(), 0),
                Msg::Rtp(Track::Audio, b"b2".to_vec(), 0),
            ]
        );
        assert!(rx_a.recv_timeout(Duration::from_millis(200)).is_err());
    }

    #[test]
    fn full_queue_is_counted() {
        let intake = RtpIntake::bind().unwrap();
        let drops = intake.discarded();
        let (tx, _rx) = sync_channel(1);
        intake.attach(tx);
        let from = sender();
        for _ in 0..50 {
            from.send_to(b"x", (Ipv4Addr::LOCALHOST, intake.video_port()))
                .unwrap();
        }
        let start = Instant::now();
        while drops.load(Ordering::Relaxed) == 0 && start.elapsed() < CEILING {
            std::thread::sleep(Duration::from_millis(10));
        }
        let counted = drops.load(Ordering::Relaxed);
        assert!(counted > 0);
        assert!(counted < 50);
    }

    /// O próximo datagrama da fila: trilha, tamanho e o byte de que ele é feito (cada datagrama
    /// destes testes repete um byte só).
    fn next_datagram(rx: &Receiver<Msg>) -> (Track, usize, u8) {
        match rx.recv_timeout(CEILING).unwrap() {
            Msg::Rtp(track, bytes, _) => {
                assert!(bytes.iter().all(|b| *b == bytes[0]), "datagrama misturado");
                (track, bytes.len(), bytes[0])
            }
            other => panic!("esperava RTP, veio {other:?}"),
        }
    }

    #[test]
    fn a_datagram_over_the_limit_is_counted_not_forwarded() {
        let intake = RtpIntake::bind().unwrap();
        let discarded = intake.discarded();
        let (tx, rx) = sync_channel(QUEUE);
        intake.attach(tx);
        let from = sender();
        let video = (Ipv4Addr::LOCALHOST, intake.video_port());

        from.send_to(&[1; MAX_RTP_PACKET + 1], video).unwrap();
        from.send_to(&[2; MAX_RTP_PACKET], video).unwrap();

        // O do limite exato chega inteiro, e é o primeiro a chegar.
        assert_eq!(next_datagram(&rx), (Track::Video, MAX_RTP_PACKET, 2));
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
        // A leitora conta o descarte antes de ler o datagrama seguinte.
        assert_eq!(discarded.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_datagram_larger_than_the_buffer_is_not_forwarded() {
        let intake = RtpIntake::bind().unwrap();
        let discarded = intake.discarded();
        let (tx, rx) = sync_channel(QUEUE);
        intake.attach(tx);
        let from = sender();
        let audio = (Ipv4Addr::LOCALHOST, intake.audio_port());

        // Maior que o buffer de leitura: erro de leitura no Windows, leitura cortada no Linux.
        from.send_to(&[3; 2000], audio).unwrap();
        from.send_to(&[4; MAX_RTP_PACKET], audio).unwrap();

        assert_eq!(next_datagram(&rx), (Track::Audio, MAX_RTP_PACKET, 4));
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
        // No Windows a contagem depende do código de erro do sistema (ver
        // `RtpIntake::discarded`).
        assert_eq!(discarded.load(Ordering::Relaxed), 1);
    }

    /// Um `RtpIntake` com destino.
    fn intake_with_destination() -> (RtpIntake, Receiver<Msg>) {
        let intake = RtpIntake::bind().unwrap();
        let (tx, rx) = sync_channel(QUEUE);
        intake.attach(tx);
        (intake, rx)
    }

    /// Manda de `from` à porta `port` um pacote RTP com cada número de `sequences`, na ordem, e
    /// espera cada um chegar a `rx` antes do seguinte: a contagem acontece antes do repasse.
    fn send_sequence(from: &UdpSocket, port: u16, sequences: &[u16], rx: &Receiver<Msg>) {
        for &sequence in sequences {
            let packet = rtp_packet(96, false, sequence, 0, &[0x65]);
            from.send_to(&packet, (Ipv4Addr::LOCALHOST, port)).unwrap();
            assert!(matches!(rx.recv_timeout(CEILING).unwrap(), Msg::Rtp(..)));
        }
    }

    /// Como `send_sequence`, com o SSRC `ssrc` no cabeçalho de cada pacote.
    fn send_sequence_with_ssrc(
        from: &UdpSocket,
        port: u16,
        ssrc: u32,
        sequences: &[u16],
        rx: &Receiver<Msg>,
    ) {
        for &sequence in sequences {
            let mut packet = rtp_packet(96, false, sequence, 0, &[0x65]);
            packet[8..12].copy_from_slice(&ssrc.to_be_bytes());
            from.send_to(&packet, (Ipv4Addr::LOCALHOST, port)).unwrap();
            assert!(matches!(rx.recv_timeout(CEILING).unwrap(), Msg::Rtp(..)));
        }
    }

    /// Manda um pacote de vídeo com o timestamp `timestamp` e devolve os ticks que a fila recebeu.
    fn ticks_of_video(intake: &RtpIntake, timestamp: u32, rx: &Receiver<Msg>) -> u64 {
        let packet = rtp_packet(96, false, 1, timestamp, &[0x65]);
        send(intake.video_port(), &packet);
        match rx.recv_timeout(CEILING).unwrap() {
            Msg::Rtp(Track::Video, _, ticks) => ticks,
            other => panic!("esperava RTP de vídeo, veio {other:?}"),
        }
    }

    #[test]
    fn the_reader_hands_ticks_counted_from_the_first_packet() {
        let (intake, rx) = intake_with_destination();
        assert_eq!(ticks_of_video(&intake, 5000, &rx), 0);
        assert_eq!(ticks_of_video(&intake, 8000, &rx), 3000);
    }

    #[test]
    fn the_tick_count_survives_a_new_sink() {
        let (intake, rx_a) = intake_with_destination();
        assert_eq!(ticks_of_video(&intake, 5000, &rx_a), 0);
        let (tx_b, rx_b) = sync_channel(QUEUE);
        intake.attach(tx_b);
        assert_eq!(ticks_of_video(&intake, 14_000, &rx_b), 9000);
    }

    #[test]
    fn a_datagram_read_before_any_sink_still_counts() {
        let intake = RtpIntake::bind().unwrap();
        let missing = intake.missing();
        let video = intake.video_port();
        // Dois pacotes sem destino, do mesmo remetente e com um buraco entre eles: o buraco
        // contado mostra que a leitora já leu o primeiro por inteiro.
        let from = sender();
        for sequence in [1, 3] {
            let packet = rtp_packet(96, false, sequence, 5000, &[0x65]);
            from.send_to(&packet, (Ipv4Addr::LOCALHOST, video)).unwrap();
        }
        let start = Instant::now();
        while missing.load(Ordering::Relaxed) == 0 && start.elapsed() < CEILING {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(missing.load(Ordering::Relaxed), 1);

        let (tx, rx) = sync_channel(QUEUE);
        intake.attach(tx);
        let packet = rtp_packet(96, false, 4, 8000, &[0x65]);
        send(video, &packet);
        match rx.recv_timeout(CEILING).unwrap() {
            Msg::Rtp(Track::Video, _, ticks) => assert_eq!(ticks, 3000),
            other => panic!("esperava RTP de vídeo, veio {other:?}"),
        }
    }

    #[test]
    fn the_first_origin_wins() {
        let intake = RtpIntake::bind().unwrap();
        let t1 = Instant::now();
        intake.set_media_origin(t1);
        intake.set_media_origin(t1 + Duration::from_secs(5));
        assert_eq!(intake.media_origin().get().copied(), Some(t1));
    }

    #[test]
    fn a_hole_in_the_sequence_counts_as_missing() {
        let (intake, rx) = intake_with_destination();
        let missing = intake.missing();
        let from = sender();
        send_sequence(&from, intake.video_port(), &[10, 11, 13], &rx);
        assert_eq!(missing.load(Ordering::Relaxed), 1);
        send_sequence(&from, intake.video_port(), &[16], &rx);
        assert_eq!(missing.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn the_sequence_wrapping_is_not_a_hole() {
        let (intake, rx) = intake_with_destination();
        let missing = intake.missing();
        send_sequence(&sender(), intake.video_port(), &[65534, 65535, 0, 1], &rx);
        assert_eq!(missing.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_repeat_or_a_packet_from_the_past_is_not_a_hole() {
        let (intake, rx) = intake_with_destination();
        let missing = intake.missing();
        send_sequence(&sender(), intake.audio_port(), &[20, 21, 21, 19, 22], &rx);
        assert_eq!(missing.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_new_source_starts_a_new_sequence() {
        let (intake, rx) = intake_with_destination();
        let missing = intake.missing();
        let (a, b) = (sender(), sender());
        send_sequence(&a, intake.video_port(), &[100, 101], &rx);
        send_sequence(&b, intake.video_port(), &[5000, 5001], &rx);
        assert_eq!(missing.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_new_ssrc_from_the_same_source_starts_a_new_sequence() {
        let (intake, rx) = intake_with_destination();
        let missing = intake.missing();
        // Um remetente só: o codificador reiniciado que recebeu a mesma porta de origem.
        let from = sender();
        let port = intake.video_port();
        let (first, second) = (0x0a0a_0001, 0x0b0b_0002);
        send_sequence_with_ssrc(&from, port, first, &[100, 101], &rx);
        send_sequence_with_ssrc(&from, port, second, &[5000, 5001], &rx);
        assert_eq!(missing.load(Ordering::Relaxed), 0);
        send_sequence_with_ssrc(&from, port, second, &[5003], &rx);
        assert_eq!(missing.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn the_two_tracks_count_apart() {
        let (intake, rx) = intake_with_destination();
        let missing = intake.missing();
        // O mesmo remetente nas duas portas: só a trilha separa as duas sequências.
        let from = sender();
        for (video, audio) in [(1, 7), (2, 8), (4, 9)] {
            send_sequence(&from, intake.video_port(), &[video], &rx);
            send_sequence(&from, intake.audio_port(), &[audio], &rx);
        }
        assert_eq!(missing.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_packet_the_queue_refuses_is_not_missing() {
        let intake = RtpIntake::bind().unwrap();
        let (discarded, missing) = (intake.discarded(), intake.missing());
        // Uma vaga só, e ninguém lê: do segundo pacote em diante a fila recusa.
        let (tx, _rx) = sync_channel(1);
        intake.attach(tx);
        let from = sender();
        for sequence in 0..20u16 {
            let packet = rtp_packet(96, false, sequence, 0, &[0x65]);
            from.send_to(&packet, (Ipv4Addr::LOCALHOST, intake.video_port()))
                .unwrap();
        }
        let start = Instant::now();
        while discarded.load(Ordering::Relaxed) < 19 && start.elapsed() < CEILING {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(discarded.load(Ordering::Relaxed), 19);
        assert_eq!(missing.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn the_rtp_sockets_have_no_read_timeout() {
        let intake = RtpIntake::bind().unwrap();
        assert_eq!(intake.readers.len(), 2);
        for (_, socket, label) in &intake.readers {
            assert_eq!(socket.read_timeout().unwrap(), None, "{label}");
        }
    }

    /// Solta `intake` numa thread à parte e diz se o `drop` voltou dentro de `deadline`: uma
    /// regressão falha o teste em vez de travar a suíte.
    fn drop_within(intake: RtpIntake, deadline: Duration) -> bool {
        let (done_tx, done) = sync_channel(1);
        std::thread::spawn(move || {
            drop(intake);
            let _ = done_tx.send(());
        });
        done.recv_timeout(deadline).is_ok()
    }

    #[test]
    fn drop_returns_when_no_packet_ever_arrived() {
        let intake = RtpIntake::bind().unwrap();
        assert!(drop_within(intake, Duration::from_secs(1)));
    }

    #[test]
    fn drop_returns_while_packets_arrive() {
        use std::sync::atomic::AtomicBool;
        use std::sync::Arc;

        let intake = RtpIntake::bind().unwrap();
        let ports = [intake.video_port(), intake.audio_port()];
        let stop = Arc::new(AtomicBool::new(false));
        let flowing = Arc::new(AtomicBool::new(false));
        let sending = {
            let (stop, flowing) = (stop.clone(), flowing.clone());
            std::thread::spawn(move || {
                let from = sender();
                while !stop.load(Ordering::Relaxed) {
                    for port in ports {
                        let _ = from.send_to(b"media", (Ipv4Addr::LOCALHOST, port));
                    }
                    flowing.store(true, Ordering::Relaxed);
                }
            })
        };
        let start = Instant::now();
        while !flowing.load(Ordering::Relaxed) && start.elapsed() < CEILING {
            std::thread::sleep(Duration::from_millis(1));
        }

        let returned = drop_within(intake, Duration::from_secs(1));
        stop.store(true, Ordering::Relaxed);
        sending.join().unwrap();
        assert!(returned);
    }

    #[test]
    fn the_wake_datagram_is_not_delivered() {
        let intake = RtpIntake::bind().unwrap();
        let (tx, rx) = sync_channel(QUEUE);
        intake.attach(tx);
        assert!(drop_within(intake, Duration::from_secs(1)));
        // Sem o intake o destino fechou: o que estivesse nele sairia antes do erro.
        assert!(rx.recv().is_err(), "o destino recebeu algo");
    }

    /// Uma leitora de teste bloqueada em `socket` como as de verdade, mas que lê uma vez antes
    /// de olhar a bandeira: por mais cedo que a bandeira suba, ela para no `recv_from` e só um
    /// datagrama a solta. Sem isso a thread pode ver a bandeira antes da primeira leitura e sair
    /// sem nunca ter esperado, e o teste passa sem que o despertar tenha chegado.
    fn blocked_reader(
        socket: std::sync::Arc<UdpSocket>,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            let mut buf = [0u8; 64];
            loop {
                let _ = socket.recv_from(&mut buf);
                if stop.load(Ordering::Acquire) {
                    break;
                }
            }
        })
    }

    /// Para uma leitora bloqueada em `socket` e diz quanto a parada levou.
    fn time_to_stop_a_reader_on(socket: UdpSocket) -> Duration {
        use std::sync::atomic::AtomicBool;
        use std::sync::Arc;

        let socket = Arc::new(socket);
        let stop = Arc::new(AtomicBool::new(false));
        let reader = blocked_reader(socket.clone(), stop.clone());
        stop.store(true, Ordering::Release);
        let start = Instant::now();
        super::stop_reader(reader, &socket, "teste");
        start.elapsed()
    }

    #[test]
    fn the_wake_reaches_a_reader_on_loopback_and_on_a_routed_address() {
        use std::net::{IpAddr, Ipv6Addr};

        let mut addresses = vec![
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
        ];
        // O endereço da máquina por onde sai o tráfego para fora (192.0.2.1 é de documentação:
        // nada é enviado). Numa máquina sem rota para fora, sobra só o loopback.
        if let Ok(routed) = crate::net::local_ip_for(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1))) {
            addresses.push(routed);
        }
        for ip in addresses {
            let socket = match UdpSocket::bind((ip, 0)) {
                Ok(socket) => socket,
                // Uma máquina com o loopback IPv6 desligado: esse caso não tem como rodar.
                Err(e) if ip == IpAddr::V6(Ipv6Addr::LOCALHOST) => {
                    eprintln!("loopback IPv6 indisponível ({e}): caso pulado");
                    continue;
                }
                Err(e) => panic!("{ip}: {e}"),
            };
            let took = time_to_stop_a_reader_on(socket);
            assert!(took < Duration::from_secs(1), "{ip}: {took:?}");
        }
    }

    #[test]
    fn the_wake_reaches_a_socket_bound_to_the_unspecified_address() {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        let took = time_to_stop_a_reader_on(socket);
        assert!(took < Duration::from_secs(1), "{took:?}");
    }

    /// Uma thread que ignora o despertar, como uma leitora que não termina: só sai quando o
    /// `Sender` devolvido for solto, e então levanta a bandeira devolvida.
    fn stuck_reader() -> (
        std::thread::JoinHandle<()>,
        std::sync::mpsc::Sender<()>,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) {
        use std::sync::atomic::AtomicBool;
        use std::sync::mpsc::channel;
        use std::sync::Arc;

        let (release, held) = channel::<()>();
        let ended = Arc::new(AtomicBool::new(false));
        let thread = {
            let ended = ended.clone();
            std::thread::spawn(move || {
                let _ = held.recv();
                ended.store(true, Ordering::Release);
            })
        };
        (thread, release, ended)
    }

    /// Solta a thread de `stuck_reader` e diz se ela saiu dentro de `CEILING`.
    fn release_and_wait(
        release: std::sync::mpsc::Sender<()>,
        ended: &std::sync::atomic::AtomicBool,
    ) -> bool {
        drop(release);
        let waiting = Instant::now();
        while !ended.load(Ordering::Acquire) && waiting.elapsed() < CEILING {
            std::thread::sleep(Duration::from_millis(5));
        }
        ended.load(Ordering::Acquire)
    }

    #[test]
    fn a_reader_that_does_not_end_is_left_behind() {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let (stuck, release, ended) = stuck_reader();

        let start = Instant::now();
        super::stop_reader(stuck, &socket, "teste");
        let took = start.elapsed();
        assert!(took >= super::STOP_LIMIT, "{took:?}");
        assert!(
            took < super::STOP_LIMIT + Duration::from_secs(1),
            "{took:?}"
        );
        assert!(!ended.load(Ordering::Acquire));

        // A thread deixada para trás sai assim que liberada.
        assert!(release_and_wait(release, &ended));
    }

    #[test]
    fn two_stuck_readers_cost_one_limit() {
        use crate::testkit::{capture_logs, CAPTURE};

        capture_logs();
        let labels = [
            "teste: a primeira leitora presa",
            "teste: a segunda leitora presa",
        ];
        let sockets = [
            UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap(),
            UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap(),
        ];
        let (first, release_first, first_ended) = stuck_reader();
        let (second, release_second, second_ended) = stuck_reader();

        let start = Instant::now();
        super::stop_readers(vec![
            (first, &sockets[0], labels[0]),
            (second, &sockets[1], labels[1]),
        ]);
        let took = start.elapsed();
        assert!(took >= super::STOP_LIMIT, "{took:?}");
        assert!(
            took < super::STOP_LIMIT + Duration::from_secs(1),
            "{took:?}"
        );
        for label in labels {
            let warnings = CAPTURE
                .records()
                .iter()
                .filter(|r| r.level == log::Level::Warn && r.text.starts_with(label))
                .count();
            assert_eq!(warnings, 1, "{label}");
        }

        assert!(release_and_wait(release_first, &first_ended));
        assert!(release_and_wait(release_second, &second_ended));
    }

    /// Um gerador pseudoaleatório pequeno (xorshift64), para as pausas do teste longo.
    struct Xorshift(u64);

    impl Xorshift {
        fn seeded(index: u64) -> Xorshift {
            let clock = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos() as u64;
            Xorshift((clock ^ index.wrapping_mul(0x9e37_79b9_7f4a_7c15)) | 1)
        }

        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    #[test]
    #[ignore = "tempo real: cerca de 60 s com a máquina carregada"]
    fn a_pause_of_about_a_tenth_of_a_second_loses_nothing() {
        use std::sync::atomic::{AtomicBool, AtomicU64};
        use std::sync::Arc;

        const INTAKES: usize = 12;
        const RUN: Duration = Duration::from_secs(60);

        // Carga: duas threads ocupadas por núcleo, durante o teste inteiro.
        let busy_stop = Arc::new(AtomicBool::new(false));
        let parallelism = std::thread::available_parallelism().map_or(4, |n| n.get());
        let busy: Vec<_> = (0..parallelism * 2)
            .map(|_| {
                let stop = busy_stop.clone();
                std::thread::spawn(move || {
                    let mut x = 0u64;
                    while !stop.load(Ordering::Relaxed) {
                        x = std::hint::black_box(x.wrapping_mul(31).wrapping_add(7));
                    }
                })
            })
            .collect();

        let intakes: Vec<RtpIntake> = (0..INTAKES).map(|_| RtpIntake::bind().unwrap()).collect();
        let missing: Vec<Arc<AtomicU64>> = intakes.iter().map(RtpIntake::missing).collect();
        // Um destino por intake e uma thread que o esvazia contando o que chega.
        let delivered: Vec<Arc<AtomicU64>> = intakes
            .iter()
            .map(|intake| {
                let (tx, rx) = sync_channel(QUEUE);
                intake.attach(tx);
                let count = Arc::new(AtomicU64::new(0));
                let counting = count.clone();
                std::thread::spawn(move || {
                    // Termina quando o intake sai de escopo e o destino fecha.
                    for msg in rx.iter() {
                        if matches!(msg, Msg::Rtp(..)) {
                            counting.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                });
                count
            })
            .collect();

        // Um remetente por porta: RTP válido, sequência crescente, pausa de 100 a 118 ms.
        let deadline = Instant::now() + RUN;
        let senders: Vec<_> = intakes
            .iter()
            .flat_map(|intake| [intake.video_port(), intake.audio_port()])
            .enumerate()
            .map(|(index, port)| {
                std::thread::spawn(move || {
                    let mut random = Xorshift::seeded(index as u64);
                    let socket = sender();
                    let mut sequence = random.next() as u16;
                    let mut sent = 0u64;
                    while Instant::now() < deadline {
                        let packet = rtp_packet(96, false, sequence, sent as u32, &[0x65; 200]);
                        socket
                            .send_to(&packet, (Ipv4Addr::LOCALHOST, port))
                            .unwrap();
                        sent += 1;
                        sequence = sequence.wrapping_add(1);
                        let pause = 100 + random.next() % 19;
                        std::thread::sleep(Duration::from_millis(pause));
                    }
                    sent
                })
            })
            .collect();
        let sent_per_port: Vec<u64> = senders.into_iter().map(|s| s.join().unwrap()).collect();
        busy_stop.store(true, Ordering::Relaxed);
        for thread in busy {
            thread.join().unwrap();
        }

        // Cada intake recebe de dois remetentes (vídeo e som).
        let sent: Vec<u64> = sent_per_port.chunks(2).map(|c| c[0] + c[1]).collect();
        let all_in = || {
            delivered
                .iter()
                .zip(&sent)
                .all(|(d, s)| d.load(Ordering::Relaxed) >= *s)
        };
        let waiting = Instant::now();
        while !all_in() && waiting.elapsed() < CEILING {
            std::thread::sleep(Duration::from_millis(20));
        }
        let got: Vec<u64> = delivered
            .iter()
            .map(|d| d.load(Ordering::Relaxed))
            .collect();
        let total_sent: u64 = sent.iter().sum();
        let total_got: u64 = got.iter().sum();
        assert_eq!(
            got,
            sent,
            "enviados {total_sent}, entregues {total_got}, perdidos {}",
            total_sent.saturating_sub(total_got)
        );
        let missing: Vec<u64> = missing.iter().map(|m| m.load(Ordering::Relaxed)).collect();
        assert!(missing.iter().all(|m| *m == 0), "faltando: {missing:?}");
    }

    #[test]
    fn dropping_the_intake_frees_the_ports() {
        let intake = RtpIntake::bind().unwrap();
        let port = intake.video_port();
        drop(intake);
        let start = Instant::now();
        loop {
            match UdpSocket::bind((Ipv4Addr::LOCALHOST, port)) {
                Ok(_) => break,
                Err(e) => assert!(start.elapsed() < Duration::from_secs(1), "{e}"),
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
