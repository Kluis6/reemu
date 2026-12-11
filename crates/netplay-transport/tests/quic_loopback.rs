//! QUIC pinado na impressão digital do certificado da partida, no loopback.
//!
//! Cada teste liga dois sockets em `127.0.0.1:0`: um lado aceita só do endereço do outro e o outro
//! conecta conferindo a impressão digital do certificado do primeiro. O teste de inatividade cala
//! um lado derrubando o runtime dele, o que mata o driver do endpoint sem `CONNECTION_CLOSE`, e mede
//! os 15 s do outro lado. O alocador global registra a maior alocação do processo para provar que
//! um prefixo de controle acima do teto, inline ou de blob, é recusado antes de alocar o corpo:
//! nenhum teste deste binário aloca perto de 64 MiB antes daquela conferência.

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::BTreeSet;
use std::future::Future;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use netplay_transport::cert::{self, CertError};
use netplay_transport::quic::{self, QuicError, QuicPeer, MAX_CONTROL_BYTES};
use quinn::Runtime;
use rustls::pki_types::CertificateDer;

/// Registra o tamanho da maior alocação (ou realocação) pedida no processo.
struct Largest;

static LARGEST: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Largest {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LARGEST.fetch_max(layout.size(), Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        LARGEST.fetch_max(layout.size(), Ordering::Relaxed);
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        LARGEST.fetch_max(new_size, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Largest = Largest;

/// Prazo de cada passo que deveria ser imediato no loopback.
const DEADLINE: Duration = Duration::from_secs(5);
const DATAGRAMS: u8 = 100;
const DATAGRAM_BYTES: usize = 84;
const CONTROL_SIZES: [usize; 10] = [
    1, 7, 100, 1_000, 4_096, 10_000, 33_333, 65_536, 99_999, 100_000,
];
const BLOB_BYTES: usize = 2_000_000;
/// Prefixo de controle acima do teto de 64 MiB.
const OVERSIZE: u32 = 70 * 1024 * 1024;

fn bind() -> (UdpSocket, SocketAddr) {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = socket.local_addr().unwrap();
    (socket, addr)
}

/// O socket como o caminho pelo relay o entrega: já embrulhado num `AsyncUdpSocket`.
fn wrap(socket: UdpSocket) -> Arc<dyn quinn::AsyncUdpSocket> {
    socket.set_nonblocking(true).unwrap();
    quinn::TokioRuntime.wrap_udp_socket(socket).unwrap()
}

async fn within<F: Future>(future: F) -> F::Output {
    tokio::time::timeout(DEADLINE, future)
        .await
        .expect("passou do prazo")
}

fn pattern(len: usize, seed: u8) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8 ^ seed).collect()
}

fn datagram(index: u8) -> Vec<u8> {
    let mut bytes = pattern(DATAGRAM_BYTES, index);
    bytes[0] = index;
    bytes
}

/// Os dois lados de uma partida no loopback, servidor primeiro.
async fn pair() -> (QuicPeer, QuicPeer) {
    let (server_socket, server_addr) = bind();
    let (client_socket, client_addr) = bind();
    let server_cert = cert::generate().unwrap();
    let fingerprint = server_cert.fingerprint.clone();

    let server =
        tokio::spawn(async move { quic::accept(server_socket, &server_cert, client_addr).await });
    let client = within(quic::connect(client_socket, server_addr, &fingerprint))
        .await
        .unwrap();
    let server = within(server).await.unwrap().unwrap();
    (server, client)
}

#[test]
fn fingerprint_is_sha256_in_lowercase_hex() {
    // FIPS 180-2, apêndice B.1: SHA-256("abc").
    assert_eq!(
        cert::fingerprint_of(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    let match_cert = cert::generate().unwrap();
    assert_eq!(
        match_cert.fingerprint,
        cert::fingerprint_of(match_cert.cert.as_ref())
    );

    // A impressão chega pelo código de conexão: maiúsculas e espaço nas pontas passam, o resto não.
    let padded = format!("  {}\n", match_cert.fingerprint.to_uppercase());
    assert!(cert::pinned_client_config(&padded).is_ok());
    assert!(matches!(
        cert::pinned_client_config("abc"),
        Err(CertError::Fingerprint)
    ));
    assert!(matches!(
        cert::pinned_client_config(&"g".repeat(64)),
        Err(CertError::Fingerprint)
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn pinned_handshake_succeeds_on_loopback() {
    let (server_socket, server_addr) = bind();
    let (client_socket, client_addr) = bind();
    let server_cert = cert::generate().unwrap();
    let fingerprint = server_cert.fingerprint.clone();
    let server_der = server_cert.cert.clone();

    let server =
        tokio::spawn(async move { quic::accept(server_socket, &server_cert, client_addr).await });
    let client = within(quic::connect(client_socket, server_addr, &fingerprint))
        .await
        .unwrap();
    let server = within(server).await.unwrap().unwrap();

    assert_eq!(client.conn.remote_address(), server_addr);
    assert_eq!(server.conn.remote_address(), client_addr);
    for peer in [&client, &server] {
        let rtt = peer.conn.rtt();
        assert!(
            rtt < Duration::from_millis(100),
            "rtt de {rtt:?} no loopback"
        );
    }

    // O cliente viu exatamente o certificado da partida do servidor; o cliente não apresenta um.
    let identity = client
        .conn
        .peer_identity()
        .unwrap()
        .downcast::<Vec<CertificateDer<'static>>>()
        .unwrap();
    assert_eq!(identity.as_slice(), [server_der]);
    assert!(server.conn.peer_identity().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_fingerprint_is_refused() {
    let (server_socket, server_addr) = bind();
    let (client_socket, client_addr) = bind();
    let server_cert = cert::generate().unwrap();
    let other = cert::generate().unwrap();

    let mut server =
        tokio::spawn(async move { quic::accept(server_socket, &server_cert, client_addr).await });
    let result = within(quic::connect(
        client_socket,
        server_addr,
        &other.fingerprint,
    ))
    .await;
    match result {
        Err(QuicError::Tls(_)) => {}
        other => panic!("esperado Err(Tls), veio {other:?}"),
    }

    // O handshake que falhou não sai do `accept`: ele segue esperando e quem chama põe o prazo.
    assert!(
        tokio::time::timeout(Duration::from_millis(500), &mut server)
            .await
            .is_err()
    );
    server.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn accept_refuses_other_senders() {
    let (server_socket, server_addr) = bind();
    let (client_socket, client_addr) = bind();
    let (intruder_socket, _) = bind();
    let server_cert = cert::generate().unwrap();
    let fingerprint = server_cert.fingerprint.clone();

    let server =
        tokio::spawn(async move { quic::accept(server_socket, &server_cert, client_addr).await });

    // Mesmo com a impressão certa, quem não está no endereço escolhido pela sonda é recusado.
    let intruder = within(quic::connect(intruder_socket, server_addr, &fingerprint)).await;
    match intruder {
        Err(QuicError::Connection(_)) => {}
        other => panic!("esperado Err(Connection), veio {other:?}"),
    }

    let client = within(quic::connect(client_socket, server_addr, &fingerprint))
        .await
        .unwrap();
    let server = within(server).await.unwrap().unwrap();
    assert_eq!(server.conn.remote_address(), client_addr);
    assert_eq!(client.conn.remote_address(), server_addr);
}

#[tokio::test(flavor = "multi_thread")]
async fn datagrams_and_control_round_trip() {
    let (server, client) = pair().await;

    for peer in [&server, &client] {
        let max = peer.conn.max_datagram_size().unwrap();
        assert!(max >= DATAGRAM_BYTES, "max_datagram_size {max}");
    }

    // Datagramas nos dois sentidos; no loopback chegam todos, em qualquer ordem.
    for (from, to) in [(&client, &server), (&server, &client)] {
        for index in 0..DATAGRAMS {
            from.conn
                .send_datagram(Bytes::from(datagram(index)))
                .unwrap();
        }
        let mut seen = BTreeSet::new();
        while seen.len() < usize::from(DATAGRAMS) {
            let received = within(to.conn.read_datagram()).await.unwrap();
            assert_eq!(received.len(), DATAGRAM_BYTES);
            let index = received[0];
            assert_eq!(received[..], datagram(index)[..], "datagrama {index}");
            assert!(seen.insert(index), "datagrama {index} repetido");
        }
    }

    // Controle: o cliente abre o stream bidirecional e escreve primeiro; o servidor devolve cada
    // mensagem pelo mesmo stream.
    let (mut send, mut recv) = within(client.conn.open_bi()).await.unwrap();
    let conn = server.conn.clone();
    let echo = tokio::spawn(async move {
        let (mut send, mut recv) = conn.accept_bi().await.unwrap();
        for _ in CONTROL_SIZES {
            let message = quic::recv_control(&mut recv).await.unwrap();
            quic::send_control(&mut send, &message).await.unwrap();
        }
    });
    for (seed, size) in CONTROL_SIZES.into_iter().enumerate() {
        let message = pattern(size, seed as u8);
        within(quic::send_control(&mut send, &message))
            .await
            .unwrap();
        let back = within(quic::recv_control(&mut recv)).await.unwrap();
        assert_eq!(back, message, "mensagem de {size} bytes");
    }
    within(echo).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn control_frame_rejects_oversize_and_truncated() {
    let (server, client) = pair().await;

    // Prefixo de 70 MiB escrito à mão (o `send_control` recusaria) e o stream fica aberto: se o
    // `recv_control` esperasse o corpo, o passo estouraria o prazo.
    let (mut send, _) = within(client.conn.open_bi()).await.unwrap();
    send.write_all(&OVERSIZE.to_le_bytes()).await.unwrap();
    let (_, mut recv) = within(server.conn.accept_bi()).await.unwrap();
    match within(quic::recv_control(&mut recv)).await {
        Err(QuicError::Oversize(size)) => assert_eq!(size, u64::from(OVERSIZE)),
        other => panic!("esperado Err(Oversize), veio {other:?}"),
    }
    let largest = LARGEST.load(Ordering::Relaxed);
    assert!(
        largest < MAX_CONTROL_BYTES,
        "maior alocação do processo: {largest} bytes"
    );

    // O mesmo pelo blob do controle: o prefixo `u64` declara 70 MiB, abaixo do teto de um blob
    // qualquer e acima do teto pedido, e o stream fica aberto. A recusa vem do tamanho declarado,
    // sem esperar o corpo e sem chamar o progresso.
    let mut blob_send = within(client.conn.open_uni()).await.unwrap();
    blob_send
        .write_all(&u64::from(OVERSIZE).to_le_bytes())
        .await
        .unwrap();
    let mut calls = 0;
    let control_cap = MAX_CONTROL_BYTES as u64;
    match within(quic::recv_blob(&server.conn, control_cap, |_, _| {
        calls += 1
    }))
    .await
    {
        Err(QuicError::Oversize(size)) => assert_eq!(size, u64::from(OVERSIZE)),
        other => panic!("esperado Err(Oversize), veio {other:?}"),
    }
    assert_eq!(calls, 0, "o progresso não pode andar antes da recusa");
    // Um teto pedido acima do de um blob qualquer não o afrouxa.
    let mut huge_send = within(client.conn.open_uni()).await.unwrap();
    huge_send
        .write_all(&(quic::MAX_BLOB_BYTES + 1).to_le_bytes())
        .await
        .unwrap();
    match within(quic::recv_blob(&server.conn, u64::MAX, |_, _| {})).await {
        Err(QuicError::Oversize(size)) => assert_eq!(size, quic::MAX_BLOB_BYTES + 1),
        other => panic!("esperado Err(Oversize), veio {other:?}"),
    }
    let largest = LARGEST.load(Ordering::Relaxed);
    assert!(
        largest < MAX_CONTROL_BYTES,
        "maior alocação do processo: {largest} bytes"
    );

    // Prefixo cortado: dois bytes e fim do stream.
    let (mut send, _) = within(client.conn.open_bi()).await.unwrap();
    send.write_all(&[1, 0]).await.unwrap();
    send.finish().unwrap();
    let (_, mut recv) = within(server.conn.accept_bi()).await.unwrap();
    assert!(matches!(
        within(quic::recv_control(&mut recv)).await,
        Err(QuicError::Closed)
    ));

    // Corpo cortado: o prefixo promete 10 bytes, chegam 3 e o fim do stream.
    let (mut send, _) = within(client.conn.open_bi()).await.unwrap();
    send.write_all(&10u32.to_le_bytes()).await.unwrap();
    send.write_all(&[1, 2, 3]).await.unwrap();
    send.finish().unwrap();
    let (_, mut recv) = within(server.conn.accept_bi()).await.unwrap();
    assert!(matches!(
        within(quic::recv_control(&mut recv)).await,
        Err(QuicError::Closed)
    ));

    // Acima do teto o `send_control` recusa sem escrever nada: a mensagem seguinte é a primeira
    // que o outro lado lê.
    let (mut send, _) = within(client.conn.open_bi()).await.unwrap();
    let oversize = vec![0u8; MAX_CONTROL_BYTES + 1];
    match quic::send_control(&mut send, &oversize).await {
        Err(QuicError::Oversize(size)) => assert_eq!(size, oversize.len() as u64),
        other => panic!("esperado Err(Oversize), veio {other:?}"),
    }
    within(quic::send_control(&mut send, b"depois"))
        .await
        .unwrap();
    let (_, mut recv) = within(server.conn.accept_bi()).await.unwrap();
    assert_eq!(
        within(quic::recv_control(&mut recv)).await.unwrap(),
        b"depois"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn blob_transfer_reports_progress() {
    let (server, client) = pair().await;
    let blob = pattern(BLOB_BYTES, 7);
    let total = BLOB_BYTES as u64;

    let conn = server.conn.clone();
    let receiver = tokio::spawn(async move {
        let mut calls = Vec::new();
        let bytes = quic::recv_blob(&conn, quic::MAX_BLOB_BYTES, |received, total| {
            calls.push((received, total))
        })
        .await
        .unwrap();
        (bytes, calls)
    });
    within(quic::send_blob(&client.conn, &blob)).await.unwrap();
    let (received, calls) = within(receiver).await.unwrap();

    assert_eq!(received, blob);
    assert!(calls.len() >= 2, "{} chamadas de progresso", calls.len());
    assert_eq!(calls.last(), Some(&(total, total)));
    assert!(calls.iter().all(|&(_, declared)| declared == total));
    assert!(calls.windows(2).all(|pair| pair[0].0 < pair[1].0));
}

#[tokio::test(flavor = "multi_thread")]
async fn abstract_variants_handshake_on_loopback() {
    let (server_socket, server_addr) = bind();
    let (client_socket, client_addr) = bind();
    let server_socket = wrap(server_socket);
    let client_socket = wrap(client_socket);
    let server_cert = cert::generate().unwrap();
    let fingerprint = server_cert.fingerprint.clone();

    let server = tokio::spawn(async move {
        quic::accept_abstract(server_socket, &server_cert, client_addr).await
    });
    let client = within(quic::connect_abstract(
        client_socket,
        server_addr,
        &fingerprint,
    ))
    .await
    .unwrap();
    let server = within(server).await.unwrap().unwrap();

    assert_eq!(server.conn.remote_address(), client_addr);
    client
        .conn
        .send_datagram(Bytes::from_static(b"abstrato"))
        .unwrap();
    assert_eq!(
        within(server.conn.read_datagram()).await.unwrap(),
        Bytes::from_static(b"abstrato")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn idle_peer_times_out_in_15s() {
    let (server_socket, server_addr) = bind();
    let (client_socket, client_addr) = bind();
    let server_cert = cert::generate().unwrap();
    let fingerprint = server_cert.fingerprint.clone();

    // O cliente roda num runtime só dele. Soltar o `QuicPeer` não cala ninguém (o quinn fecha a
    // conexão com código 0 quando a última referência cai); derrubar o runtime mata os drivers do
    // endpoint e da conexão sem mandar `CONNECTION_CLOSE`, como um processo que some.
    let victim_runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let survivor =
        tokio::spawn(async move { quic::accept(server_socket, &server_cert, client_addr).await });
    let victim = victim_runtime
        .spawn(async move { quic::connect(client_socket, server_addr, &fingerprint).await });
    let victim = within(victim).await.unwrap().unwrap();
    let survivor = within(survivor).await.unwrap().unwrap();

    // O relógio começa antes do último pacote do cliente: o servidor zera o prazo de inatividade
    // ao receber esse datagrama, então o erro não pode chegar antes de 15 s contados daqui.
    let start = Instant::now();
    victim
        .conn
        .send_datagram(Bytes::from_static(b"ultimo"))
        .unwrap();
    assert_eq!(
        within(survivor.conn.read_datagram()).await.unwrap(),
        Bytes::from_static(b"ultimo")
    );
    victim_runtime.shutdown_background();

    let erro = tokio::time::timeout(Duration::from_secs(25), survivor.conn.read_datagram())
        .await
        .expect("a conexão não expirou em 25 s")
        .unwrap_err();
    let elapsed = start.elapsed();
    assert_eq!(erro, quinn::ConnectionError::TimedOut);
    assert!(elapsed >= quic::IDLE_TIMEOUT, "expirou em {elapsed:?}");
    assert!(elapsed <= Duration::from_secs(20), "expirou em {elapsed:?}");
    drop(victim);
}
