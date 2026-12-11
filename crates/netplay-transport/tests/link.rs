//! O link QUIC da partida e o caminho de `prepare` a `connect`, no loopback e pela rede da máquina.
//!
//! Os testes do link montam os dois lados com `quic::accept` e `quic::connect` em `127.0.0.1`, cada
//! um no seu runtime, como no filho, e entregam a conexão ao `quic_link`. Os de `prepare` e
//! `connect` sobem os dois lados de verdade, cada `connect` numa thread: sem STUN nem relay eles se
//! acham pelos endereços com rota desta máquina (o levantamento nunca publica loopback), e pelo
//! relay eles passam pelo servidor TURN falso de `common::fake_turn`, cujos contadores ao vivo
//! mostram o socket quente e a religação do canal.
//!
//! O `stop` de um link chama `Runtime::block_on`, que não roda dentro de outro runtime: os testes
//! são `#[test]` comuns.

pub mod common;

use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use common::fake_turn::{serve_live, Live, Options, Report, HONEST, PASSWORD, USERNAME};
use core_ipc::{PathKind, RelayCredentials};
use netplay::Role;
use netplay_link::{Link, LinkError, MAX_CONTROL_BYTES};
use netplay_transport::candidates::CandidateKind;
use netplay_transport::cert;
use netplay_transport::link::{
    connect, prepare, quic_link, Connected, PrepareOptions, Prepared, BLOB_THRESHOLD,
};
use netplay_transport::quic::{self, QuicPeer};
use quinn::{Connection, ConnectionError, VarInt};
use tokio::runtime::Runtime;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

/// Prazo de cada passo que deveria ser imediato no loopback.
const DEADLINE: Duration = Duration::from_secs(5);
/// Prazo de um `connect` inteiro: sonda, carência e handshake.
const CONNECT_WITHIN: Duration = Duration::from_secs(15);
const DATAGRAMS: u8 = 10;
const DATAGRAM_BYTES: usize = 84;

fn runtime() -> Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap()
}

fn bind() -> (UdpSocket, SocketAddr) {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = socket.local_addr().unwrap();
    (socket, addr)
}

fn pattern(len: usize, seed: u8) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8 ^ seed).collect()
}

/// Um lado do link: os canais, o progresso das transferências e uma cópia da conexão QUIC, para
/// ver como ela acabou.
struct Side {
    link: Link,
    transfers: Receiver<(u64, u64)>,
    conn: Connection,
}

impl Side {
    fn stop(self) -> Duration {
        let inicio = Instant::now();
        (self.link.stop)();
        inicio.elapsed()
    }
}

/// Host e convidado ligados pelo `quic_link` sobre uma conexão no loopback, cada um no seu runtime.
fn linked_pair() -> (Side, Side) {
    let runtime_host = runtime();
    let runtime_guest = runtime();
    let (socket_host, addr_host) = bind();
    let (socket_guest, addr_guest) = bind();
    let certificado = cert::generate().unwrap();
    let impressao = certificado.fingerprint.clone();

    let aceite = runtime_host
        .spawn(async move { quic::accept(socket_host, &certificado, addr_guest).await });
    let guest: QuicPeer = runtime_guest
        .block_on(async {
            tokio::time::timeout(DEADLINE, quic::connect(socket_guest, addr_host, &impressao)).await
        })
        .expect("o connect passou do prazo")
        .unwrap();
    let host: QuicPeer = runtime_host
        .block_on(async { tokio::time::timeout(DEADLINE, aceite).await })
        .expect("o accept passou do prazo")
        .unwrap()
        .unwrap();

    let conn = host.conn.clone();
    let (link, transfers) = quic_link(host, Role::Host, runtime_host).unwrap();
    let host = Side {
        link,
        transfers,
        conn,
    };
    let conn = guest.conn.clone();
    let (link, transfers) = quic_link(guest, Role::Guest, runtime_guest).unwrap();
    let guest = Side {
        link,
        transfers,
        conn,
    };
    (host, guest)
}

/// Espera `ready` dar verdadeiro em até `within`, olhando a cada 10 ms.
fn wait_until(within: Duration, what: &str, mut ready: impl FnMut() -> bool) {
    let prazo = Instant::now() + within;
    while !ready() {
        assert!(Instant::now() < prazo, "{what}: nada em {within:?}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// O servidor TURN falso num runtime próprio, com os contadores ao vivo e as credenciais dele.
struct TurnServer {
    runtime: Runtime,
    live: Arc<Live>,
    stop: oneshot::Sender<()>,
    task: JoinHandle<Report>,
    credentials: RelayCredentials,
}

impl TurnServer {
    fn start(options: Options) -> Self {
        let runtime = runtime();
        let socket = runtime
            .block_on(tokio::net::UdpSocket::bind("127.0.0.1:0"))
            .unwrap();
        let endereco = socket.local_addr().unwrap();
        let live = Arc::new(Live::default());
        let (stop, sinal) = oneshot::channel();
        let task = runtime.spawn(serve_live(socket, options, Arc::clone(&live), sinal));
        let credentials = RelayCredentials {
            urls: vec![format!("turn:{endereco}?transport=udp")],
            username: USERNAME.to_owned(),
            credential: PASSWORD.to_owned(),
        };
        Self {
            runtime,
            live,
            stop,
            task,
            credentials,
        }
    }

    /// Para o servidor e devolve o relatório.
    fn finish(self) -> Report {
        let _ = self.stop.send(());
        self.runtime.block_on(self.task).unwrap()
    }
}

fn receive(rx: &Receiver<Vec<u8>>, what: &str) -> Vec<u8> {
    match rx.recv_timeout(DEADLINE) {
        Ok(bytes) => bytes,
        Err(erro) => panic!("{what}: {erro:?}"),
    }
}

/// Manda `DATAGRAMS` datagramas de `from` e confere que todos chegam a `to`.
fn datagrams_cross(from: &Link, to: &Link, seed: u8) {
    for i in 0..DATAGRAMS {
        let mut dados = pattern(DATAGRAM_BYTES, seed);
        dados[0] = i;
        from.dgram_tx.send(dados).unwrap();
    }
    let mut vistos: Vec<u8> = (0..DATAGRAMS)
        .map(|_| receive(&to.dgram_rx, "datagrama")[0])
        .collect();
    vistos.sort_unstable();
    assert_eq!(vistos, (0..DATAGRAMS).collect::<Vec<_>>());
}

#[test]
fn quic_link_keeps_control_in_order_around_a_blob_and_reports_progress() {
    let (host, guest) = linked_pair();

    // O convidado escreve primeiro: é ele quem abre o stream de controle.
    let no_limite = pattern(BLOB_THRESHOLD, 3);
    let grande = pattern(BLOB_THRESHOLD * 32 + 17, 5);
    let enviadas = [
        b"antes".to_vec(),
        no_limite.clone(),
        grande.clone(),
        b"depois".to_vec(),
    ];
    for mensagem in &enviadas {
        guest.link.ctrl_tx.send(mensagem.clone()).unwrap();
    }
    for (i, esperada) in enviadas.iter().enumerate() {
        let chegou = receive(&host.link.ctrl_rx, "controle do convidado");
        assert_eq!(chegou.len(), esperada.len(), "mensagem {i}");
        assert!(chegou == *esperada, "mensagem {i} chegou diferente");
    }

    // Só a mensagem acima do limite vira blob, e o progresso dela termina no total.
    let progresso: Vec<(u64, u64)> = host.transfers.try_iter().collect();
    let total = grande.len() as u64;
    assert!(progresso.len() >= 2, "{progresso:?}");
    assert!(progresso.iter().all(|&(_, t)| t == total), "{progresso:?}");
    assert!(progresso.windows(2).all(|par| par[0].0 < par[1].0));
    assert_eq!(progresso.last(), Some(&(total, total)));
    assert!(guest.transfers.try_recv().is_err());

    // O host responde pelo mesmo stream, e os datagramas cruzam nos dois sentidos.
    host.link.ctrl_tx.send(b"resposta".to_vec()).unwrap();
    assert_eq!(
        receive(&guest.link.ctrl_rx, "controle do host"),
        b"resposta"
    );
    datagrams_cross(&guest.link, &host.link, 1);
    datagrams_cross(&host.link, &guest.link, 2);

    // O que estava na fila sai antes do fecho, e o fecho limpo não é erro para quem fica.
    guest.link.ctrl_tx.send(b"tchau".to_vec()).unwrap();
    let parada = guest.stop();
    assert!(parada < Duration::from_secs(1), "{parada:?}");
    assert_eq!(receive(&host.link.ctrl_rx, "o tchau na fila"), b"tchau");
    match host.link.errors.recv_timeout(Duration::from_secs(1)) {
        Err(RecvTimeoutError::Timeout) => {}
        outro => panic!("o fecho do convidado virou erro no host: {outro:?}"),
    }
    // Os canais do host seguem abertos: quem decide que o par sumiu é o motor.
    assert!(matches!(
        host.link.ctrl_rx.try_recv(),
        Err(TryRecvError::Empty)
    ));
    assert!(matches!(
        host.link.dgram_rx.try_recv(),
        Err(TryRecvError::Empty)
    ));
    let parada = host.stop();
    assert!(parada < Duration::from_secs(1), "{parada:?}");
}

#[test]
fn oversize_control_is_refused_before_the_wire() {
    let (host, guest) = linked_pair();
    guest
        .link
        .ctrl_tx
        .send(vec![7; MAX_CONTROL_BYTES + 1])
        .unwrap();
    guest.link.ctrl_tx.send(b"depois".to_vec()).unwrap();
    match guest.link.errors.recv_timeout(DEADLINE) {
        Ok(LinkError::Oversize(n)) => assert_eq!(n, MAX_CONTROL_BYTES + 1),
        outro => panic!("esperava Oversize: {outro:?}"),
    }
    assert_eq!(
        receive(&host.link.ctrl_rx, "a mensagem seguinte"),
        b"depois"
    );
    assert!(host.transfers.try_recv().is_err(), "nada virou blob");
    guest.stop();
    host.stop();
}

/// Os dois `connect` ao mesmo tempo, cada um numa thread, como dois filhos.
fn connect_both(host: Prepared, guest: Prepared) -> (Connected, Connected) {
    let (fp_host, fp_guest) = (
        host.cert.fingerprint.clone(),
        guest.cert.fingerprint.clone(),
    );
    let (cand_host, cand_guest) = (host.candidates.clone(), guest.candidates.clone());
    let lado_host =
        thread::spawn(move || connect(host, Role::Host, &fp_guest, &cand_guest, "sessao-host"));
    let lado_guest = thread::spawn(move || {
        connect(guest, Role::Guest, &fp_host, &cand_host, "sessao-convidado")
    });
    let inicio = Instant::now();
    let host = lado_host.join().unwrap().expect("connect do host");
    let guest = lado_guest.join().unwrap().expect("connect do convidado");
    assert!(inicio.elapsed() < CONNECT_WITHIN, "{:?}", inicio.elapsed());
    (host, guest)
}

/// Controle e datagramas nos dois sentidos, e o fecho dos dois lados.
fn play_and_stop(host: Connected, guest: Connected) {
    guest
        .link
        .ctrl_tx
        .send(b"ola do convidado".to_vec())
        .unwrap();
    assert_eq!(
        receive(&host.link.ctrl_rx, "controle do convidado"),
        b"ola do convidado"
    );
    host.link.ctrl_tx.send(b"ola do host".to_vec()).unwrap();
    assert_eq!(
        receive(&guest.link.ctrl_rx, "controle do host"),
        b"ola do host"
    );
    datagrams_cross(&guest.link, &host.link, 1);
    datagrams_cross(&host.link, &guest.link, 2);
    assert!(host.link.errors.try_recv().is_err());
    assert!(guest.link.errors.try_recv().is_err());
    (guest.link.stop)();
    (host.link.stop)();
}

/// As opções de um teste de relay: só o relay.
fn relay_only() -> PrepareOptions {
    PrepareOptions {
        relay_only: true,
        ..PrepareOptions::default()
    }
}

#[test]
fn prepare_with_ipv4_only_publishes_no_ipv6_candidate() {
    let options = PrepareOptions {
        ipv4_only: true,
        ..PrepareOptions::default()
    };
    let lado = prepare(&[], None, options).unwrap();
    assert!(
        lado.candidates
            .iter()
            .all(|c| c.kind == CandidateKind::Direct4 && c.addr.is_ipv4()),
        "{:?}",
        lado.candidates
    );
    assert!(
        !lado.candidates.is_empty(),
        "sem candidato IPv4: o teste precisa de uma interface com rota"
    );
}

#[test]
fn prepare_and_connect_meet_through_this_machine() {
    let host = prepare(&[], None, PrepareOptions::default()).unwrap();
    let guest = prepare(&[], None, PrepareOptions::default()).unwrap();
    for lado in [&host, &guest] {
        assert!(
            !lado.candidates.is_empty(),
            "sem candidato: o teste precisa de uma interface com rota (o levantamento nunca \
             publica loopback)"
        );
        assert!(lado
            .candidates
            .iter()
            .all(|c| matches!(c.kind, CandidateKind::Direct6 | CandidateKind::Direct4)));
        assert_eq!(lado.cert.fingerprint.len(), 64);
    }
    assert_ne!(host.cert.fingerprint, guest.cert.fingerprint);

    let (host, guest) = connect_both(host, guest);
    assert_eq!(host.path, guest.path);
    assert!(
        matches!(host.path, PathKind::Direct6 | PathKind::Direct4),
        "{:?}",
        host.path
    );
    assert!(host.rtt < Duration::from_secs(1), "{:?}", host.rtt);
    assert!(guest.rtt < Duration::from_secs(1), "{:?}", guest.rtt);
    play_and_stop(host, guest);
}

#[test]
fn relay_only_matches_play_through_the_turn_server() {
    let turn = TurnServer::start(HONEST);
    let host = prepare(&[], Some(&turn.credentials), relay_only()).unwrap();
    let guest = prepare(&[], Some(&turn.credentials), relay_only()).unwrap();
    for lado in [&host, &guest] {
        assert_eq!(lado.candidates.len(), 1, "{:?}", lado.candidates);
        assert_eq!(lado.candidates[0].kind, CandidateKind::Relay);
    }
    let (host, guest) = connect_both(host, guest);
    assert_eq!((host.path, guest.path), (PathKind::Relay, PathKind::Relay));

    // A sonda liga o canal no começo dela, que pode ter sido um minuto antes: logo depois da
    // conexão cada lado religa o canal, e a permissão volta a valer 5 minutos a partir de agora.
    wait_until(Duration::from_secs(1), "a religação do canal", || {
        let por_cliente = turn.live.channel_binds_per_client();
        por_cliente.len() == 2 && por_cliente.iter().all(|&n| n >= 2)
    });
    play_and_stop(host, guest);

    let relatorio = turn.finish();
    assert_eq!(relatorio.allocations, 2);
    assert!(relatorio.channels.len() >= 4, "{:?}", relatorio.channels);
    assert!(relatorio.relayed_out > 0 && relatorio.relayed_in > 0);
}

#[test]
fn keep_warm_pings_the_turn_server_and_keeps_the_allocation() {
    // A alocação vale 2 s: a renovação sai a cada 1 s (a metade).
    let turn = TurnServer::start(Options {
        lifetime: 2,
        ..HONEST
    });
    let preparado = prepare(&[], Some(&turn.credentials), relay_only()).unwrap();
    assert_eq!(preparado.candidates.len(), 1, "{:?}", preparado.candidates);

    // Sem lista de STUN, o Binding do socket quente vai ao servidor TURN, e o primeiro sai na hora.
    wait_until(Duration::from_secs(1), "o Binding ao servidor TURN", || {
        turn.live.bindings.load(Ordering::SeqCst) >= 1
    });
    // A resposta do Binding não entra na caixa do cliente TURN: as renovações seguem respondidas
    // (uma renovação sem resposta só tentaria de novo em 15 s, e a segunda não chegaria a tempo).
    wait_until(Duration::from_millis(3500), "duas renovações", || {
        turn.live.refreshes.load(Ordering::SeqCst) >= 2
    });

    drop(preparado);
    let relatorio = turn.finish();
    assert_eq!(relatorio.allocations, 1);
    assert_eq!(relatorio.refusals + relatorio.stale, 0);
}

#[test]
fn a_dropped_link_closes_the_connection_like_stop() {
    let (host, guest) = linked_pair();
    guest.link.ctrl_tx.send(b"ola".to_vec()).unwrap();
    assert_eq!(receive(&host.link.ctrl_rx, "controle do convidado"), b"ola");

    // O convidado solta o link sem o `stop`, como um `?` no filho.
    let Side { link, conn, .. } = guest;
    drop(conn);
    let inicio = Instant::now();
    drop(link);
    let soltura = inicio.elapsed();
    assert!(soltura < Duration::from_secs(1), "{soltura:?}");

    // O host vê o fecho com código 0 na hora, e não a inatividade de 15 s.
    wait_until(Duration::from_secs(1), "o fecho do convidado", || {
        host.conn.close_reason().is_some()
    });
    match host.conn.close_reason() {
        Some(ConnectionError::ApplicationClosed(fecho)) => {
            assert_eq!(fecho.error_code, VarInt::from_u32(0));
        }
        outro => panic!("o host viu outro fim: {outro:?}"),
    }
    match host.link.errors.recv_timeout(Duration::from_millis(200)) {
        Err(RecvTimeoutError::Timeout) => {}
        outro => panic!("o fecho do convidado virou erro no host: {outro:?}"),
    }

    // Depois do fecho implícito do outro lado, o `stop` do host não tem o que esperar.
    let parada = host.stop();
    assert!(parada < Duration::from_secs(1), "{parada:?}");
}
