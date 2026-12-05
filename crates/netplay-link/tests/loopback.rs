//! Dois `LoopbackLink` em 127.0.0.1 trocando datagramas e controle, com perda
//! injetada, carga grande demais, pacote truncado e `stop`.

use netplay_link::{Link, LinkError, LoopbackLink, MAX_CONTROL_BYTES};
use std::collections::HashSet;
use std::net::{SocketAddr, UdpSocket};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

fn any_local() -> SocketAddr {
    "127.0.0.1:0".parse().unwrap()
}

/// A e B ligados um ao outro.
fn pair(drop_a: Option<u32>, drop_b: Option<u32>) -> (Link, Link) {
    let (bound_a, addr_a) = LoopbackLink::bind(any_local()).unwrap();
    let (bound_b, addr_b) = LoopbackLink::bind(any_local()).unwrap();
    let a = bound_a.connect(addr_b, drop_a).unwrap();
    let b = bound_b.connect(addr_a, drop_b).unwrap();
    (a, b)
}

/// Carga cujos bytes dependem da mensagem, da posição e do pedaço de 1.200 B,
/// para que troca de ordem, de mensagem ou de pedaço apareça na comparação.
fn payload(tag: usize, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| ((tag * 131 + i * 7 + i / 1200) % 251) as u8)
        .collect()
}

/// Recebe as mensagens esperadas, em ordem, até o prazo.
fn expect_in_order(rx: &Receiver<Vec<u8>>, want: &[Vec<u8>], deadline: Instant, side: &str) {
    for (i, want) in want.iter().enumerate() {
        let left = deadline.saturating_duration_since(Instant::now());
        let got = rx
            .recv_timeout(left)
            .unwrap_or_else(|e| panic!("{side}: controle {i} não chegou no prazo ({e})"));
        assert_eq!(got.len(), want.len(), "{side}: tamanho do controle {i}");
        assert!(got == *want, "{side}: bytes do controle {i}");
    }
}

#[test]
fn two_loopback_links_exchange_datagrams_and_ordered_control() {
    let (a, b) = pair(None, None);

    let dgrams: Vec<Vec<u8>> = (0..50).map(|i| payload(1_000 + i, 8 + i)).collect();
    for d in &dgrams {
        a.dgram_tx.send(d.clone()).unwrap();
    }
    let sizes = [1, 1_199, 1_200, 1_201, 40_000];
    let ctrl: Vec<Vec<u8>> = (0..20)
        .map(|i| payload(i, sizes[i % sizes.len()]))
        .collect();
    for m in &ctrl {
        a.ctrl_tx.send(m.clone()).unwrap();
    }
    // O outro sentido ao mesmo tempo: cada link é emissor e receptor.
    let back: Vec<Vec<u8>> = (0..3).map(|i| payload(500 + i, 2_500)).collect();
    for m in &back {
        b.ctrl_tx.send(m.clone()).unwrap();
    }

    let deadline = Instant::now() + Duration::from_secs(2);
    expect_in_order(&b.ctrl_rx, &ctrl, deadline, "A→B");
    expect_in_order(&a.ctrl_rx, &back, deadline, "B→A");

    let sent: HashSet<&Vec<u8>> = dgrams.iter().collect();
    let mut got = HashSet::new();
    while got.len() < dgrams.len() {
        let left = deadline.saturating_duration_since(Instant::now());
        let Ok(d) = b.dgram_rx.recv_timeout(left) else {
            break;
        };
        assert!(sent.contains(&d), "datagrama que A não mandou: {d:?}");
        assert!(got.insert(d), "datagrama duplicado");
    }
    assert!(
        got.len() >= 45,
        "só {} de 50 datagramas chegaram",
        got.len()
    );

    (a.stop)();
    (b.stop)();
}

#[test]
fn control_survives_dropped_packets() {
    // A perde 1 em 3 dos pacotes que manda (pedaços); B, 1 em 3 dos acks, o que
    // força A a reenviar mensagens que B já entregou.
    let (a, b) = pair(Some(3), Some(3));

    // 3.600 B são 3 pedaços: com perda de 1 em 3, reenviar sempre na mesma
    // ordem perderia o mesmo pedaço para sempre.
    let sizes = [1, 1_200, 1_201, 3_600, 5_000, 2_401, 7, 12_000, 1_199, 600];
    let ctrl: Vec<Vec<u8>> = sizes
        .iter()
        .enumerate()
        .map(|(i, &n)| payload(i, n))
        .collect();
    for m in &ctrl {
        a.ctrl_tx.send(m.clone()).unwrap();
    }

    expect_in_order(
        &b.ctrl_rx,
        &ctrl,
        Instant::now() + Duration::from_secs(5),
        "A→B",
    );
    // Os reenvios de mensagens já entregues não viram entrega repetida.
    assert!(
        b.ctrl_rx
            .recv_timeout(3 * netplay_link::ARQ_RESEND)
            .is_err(),
        "mensagem de controle entregue duas vezes"
    );

    (a.stop)();
    (b.stop)();
}

#[test]
fn control_frame_rejects_oversize_and_truncated() {
    // O par de B é um socket cru: o socket de B é conectado e o sistema descarta
    // o que vem de outro endereço, então a injeção sai do próprio par.
    let peer = UdpSocket::bind(any_local()).unwrap();
    let (bound_b, addr_b) = LoopbackLink::bind(any_local()).unwrap();
    let b = bound_b.connect(peer.local_addr().unwrap(), None).unwrap();
    peer.connect(addr_b).unwrap();
    let mut buf = [0u8; 2048];

    // 64 MiB + 1 B: erro no link e nada no socket.
    b.ctrl_tx.send(vec![0xAB; MAX_CONTROL_BYTES + 1]).unwrap();
    match b.errors.recv_timeout(Duration::from_secs(5)) {
        Ok(LinkError::Oversize(n)) => assert_eq!(n, MAX_CONTROL_BYTES + 1),
        other => panic!("esperava Oversize, veio {other:?}"),
    }
    peer.set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    assert!(
        peer.recv(&mut buf).is_err(),
        "a mensagem grande demais chegou ao socket"
    );
    peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();

    // Lixo antes de uma mensagem boa; nada disso pode ser entregue nem ganhar ack.
    let truncated = [0x01, 0, 0, 0, 0, 0]; // tipo + seq + 1 dos 4 bytes de índice e total
    let index_past_total = [0x01, 0, 0, 0, 0, 1, 0, 1, 0, b'x'];
    let short_ack = [0x02, 0];
    let unknown = [0x7F, 1, 2, 3];
    for junk in [&truncated[..], &index_past_total, &short_ack, &unknown, &[]] {
        peer.send(junk).unwrap();
    }
    let good = [&[0x01, 0, 0, 0, 0, 0, 0, 1, 0][..], b"depois"].concat();
    peer.send(&good).unwrap();

    let got = b.ctrl_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(got, b"depois");
    let n = peer.recv(&mut buf).unwrap();
    assert_eq!(&buf[..n], &[0x02, 0, 0, 0, 0], "ack do seq 0");

    // O mesmo pedaço de novo: ack outra vez, nenhuma entrega repetida.
    peer.send(&good).unwrap();
    let n = peer.recv(&mut buf).unwrap();
    assert_eq!(&buf[..n], &[0x02, 0, 0, 0, 0], "ack repetido do seq 0");
    assert!(b.ctrl_rx.recv_timeout(Duration::from_millis(200)).is_err());

    // O que B manda tem o enquadramento do fio; a carga recusada não gastou seq.
    b.dgram_tx.send(b"dg".to_vec()).unwrap();
    let n = peer.recv(&mut buf).unwrap();
    assert_eq!(&buf[..n], &[0x00, b'd', b'g']);
    b.ctrl_tx.send(b"ok".to_vec()).unwrap();
    let n = peer.recv(&mut buf).unwrap();
    assert_eq!(&buf[..n], &[0x01, 0, 0, 0, 0, 0, 0, 1, 0, b'o', b'k']);
    peer.send(&[0x02, 0, 0, 0, 0]).unwrap();

    (b.stop)();
}

#[test]
fn stop_closes_the_channels() {
    let (a, b) = pair(None, None);
    a.dgram_tx.send(vec![1]).unwrap();
    // O motor manda `Bye` e logo em seguida o filho encerra o link: o controle
    // que já estava na fila ainda sai.
    a.ctrl_tx.send(b"tchau".to_vec()).unwrap();

    let Link {
        dgram_tx,
        dgram_rx,
        ctrl_tx,
        stop,
        ..
    } = a;
    let deadline = Instant::now() + Duration::from_secs(1);
    stop();
    while dgram_tx.send(vec![2]).is_ok() {
        assert!(
            Instant::now() < deadline,
            "dgram_tx ainda aceita 1 s depois do stop"
        );
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        ctrl_tx.send(vec![3]).is_err(),
        "ctrl_tx ainda aceita depois do stop"
    );
    assert!(
        matches!(
            dgram_rx.recv_timeout(Duration::from_secs(1)),
            Err(RecvTimeoutError::Disconnected)
        ),
        "dgram_rx segue aberto depois do stop"
    );
    let bye = b.ctrl_rx.recv_timeout(Duration::from_secs(1));
    assert_eq!(
        bye.as_deref(),
        Ok(&b"tchau"[..]),
        "o controle enfileirado antes do stop se perdeu"
    );

    (b.stop)();
}
