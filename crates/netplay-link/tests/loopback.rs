//! Dois `LoopbackLink` em 127.0.0.1 trocando datagramas e controle, com perda
//! injetada, carga grande demais, pacote truncado ou fora do enquadramento,
//! `stop`, o `Link` solto sem `stop` e o interruptor de teste que corta o link.

use netplay_link::{Link, LinkError, LoopbackLink, MAX_CONTROL_BYTES};
use std::collections::HashSet;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

fn any_local() -> SocketAddr {
    "127.0.0.1:0".parse().unwrap()
}

/// A e B ligados um ao outro.
fn pair(drop_a: Option<u32>, drop_b: Option<u32>) -> (Link, Link) {
    let (bound_a, addr_a) = LoopbackLink::bind(any_local()).unwrap();
    let (bound_b, addr_b) = LoopbackLink::bind(any_local()).unwrap();
    let a = bound_a.connect(addr_b, drop_a, None).unwrap();
    let b = bound_b.connect(addr_a, drop_b, None).unwrap();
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
    let b = bound_b
        .connect(peer.local_addr().unwrap(), None, None)
        .unwrap();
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

/// Teto do `stop` com controle sem ack na fila: os 500 ms do fecho, até 50 ms
/// para a leitura ver o fim (tempo limite do socket) e folga para a máquina
/// carregada da suíte inteira (os dois prazos são privados da crate, então o
/// número vem escrito aqui). Medido: 530 a 560 ms; antes de o fecho olhar o
/// prazo no meio da transmissão, 0,86 a 1,4 s.
const STOP_BOUND: Duration = Duration::from_millis(900);

/// Pedaço de controle cru: `[0x01][u32 seq][u16 índice][u16 total][dados]`.
fn chunk(seq: u32, index: u16, total: u16, data: &[u8]) -> Vec<u8> {
    let mut packet = vec![0x01];
    packet.extend_from_slice(&seq.to_le_bytes());
    packet.extend_from_slice(&index.to_le_bytes());
    packet.extend_from_slice(&total.to_le_bytes());
    packet.extend_from_slice(data);
    packet
}

#[test]
fn receiver_rejects_chunks_outside_the_framing() {
    let peer = UdpSocket::bind(any_local()).unwrap();
    let (bound_b, addr_b) = LoopbackLink::bind(any_local()).unwrap();
    let b = bound_b
        .connect(peer.local_addr().unwrap(), None, None)
        .unwrap();
    peer.connect(addr_b).unwrap();
    peer.set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    let mut buf = [0u8; 64];
    let max_chunks = MAX_CONTROL_BYTES.div_ceil(1200);
    let full = [7u8; 1200];

    // Aceito, cada lixo abriria a remontagem do `seq` com um total errado, e a
    // mensagem boa de um pedaço que vem depois seria recusada por "total
    // diferente": a entrega dela prova que nada do lixo ficou guardado.
    let junk = [
        (
            "total acima do teto de 64 MiB",
            chunk(0, 0, (max_chunks + 1) as u16, &full),
        ),
        (
            "último pedaço passa de 64 MiB",
            chunk(1, (max_chunks - 1) as u16, max_chunks as u16, &full),
        ),
        ("pedaço curto que não é o último", chunk(2, 0, 2, b"curto")),
    ];
    for (seq, (why, packet)) in (0u32..).zip(junk) {
        peer.send(&packet).unwrap();
        assert!(peer.recv(&mut buf).is_err(), "{why}: ganhou ack");
        let good = format!("boa {seq}").into_bytes();
        peer.send(&chunk(seq, 0, 1, &good)).unwrap();
        let got = b.ctrl_rx.recv_timeout(Duration::from_secs(2));
        assert_eq!(got.as_ref(), Ok(&good), "{why}: a mensagem boa não chegou");
        let n = peer.recv(&mut buf).unwrap();
        assert_eq!(&buf[..n], &[&[0x02][..], &seq.to_le_bytes()].concat());
    }

    // Total diferente entre pedaços da mesma mensagem: o segundo é recusado
    // sem entrega nem ack, e o pedaço certo ainda fecha a mensagem.
    peer.send(&chunk(3, 0, 2, &full)).unwrap();
    peer.send(&chunk(3, 1, 3, b"fim")).unwrap();
    assert!(
        peer.recv(&mut buf).is_err(),
        "o pedaço de total errado fechou a mensagem"
    );
    assert!(b.ctrl_rx.try_recv().is_err());
    peer.send(&chunk(3, 1, 2, b"fim")).unwrap();
    let got = b.ctrl_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(got, [&full[..], b"fim"].concat());

    (b.stop)();
}

#[test]
fn stop_with_a_full_message_to_a_silent_peer_keeps_the_linger() {
    // O par mudo tem o socket aberto e nunca lê nem responde: os 64 MiB nunca
    // ganham ack, e o fecho só tem os 500 ms de prazo.
    let silent = UdpSocket::bind(any_local()).unwrap();
    for settle in [Duration::ZERO, Duration::from_millis(60)] {
        let (bound, _) = LoopbackLink::bind(any_local()).unwrap();
        let link = bound
            .connect(silent.local_addr().unwrap(), None, None)
            .unwrap();
        link.ctrl_tx.send(vec![0x5A; MAX_CONTROL_BYTES]).unwrap();
        // Com espera, o `stop` chega no meio da primeira transmissão dos ~56
        // mil pedaços; sem ela, antes de a mensagem sair da fila.
        thread::sleep(settle);
        let t = Instant::now();
        (link.stop)();
        let took = t.elapsed();
        assert!(
            took < STOP_BOUND,
            "stop levou {took:?} com 64 MiB na fila (espera de {settle:?})"
        );
    }
}

#[test]
fn dropping_the_link_without_stop_ends_both_threads() {
    let (bound_a, addr_a) = LoopbackLink::bind(any_local()).unwrap();
    let (bound_b, addr_b) = LoopbackLink::bind(any_local()).unwrap();
    let a = bound_a.connect(addr_b, None, None).unwrap();
    let b = bound_b.connect(addr_a, None, None).unwrap();
    // Com o link aberto, a porta dele não abre de novo: é por ela que o teste
    // vê o fim das duas threads, as únicas donas do socket.
    assert!(
        UdpSocket::bind(addr_a).is_err(),
        "a porta do link aberto abriu de novo"
    );

    a.ctrl_tx.send(b"tchau".to_vec()).unwrap();
    drop(a);
    let bye = b.ctrl_rx.recv_timeout(Duration::from_secs(1));
    assert_eq!(
        bye.as_deref(),
        Ok(&b"tchau"[..]),
        "o controle na fila se perdeu"
    );
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match UdpSocket::bind(addr_a) {
            Ok(_) => break,
            Err(e) => {
                assert!(
                    Instant::now() < deadline,
                    "2 s depois de soltar o link, o socket segue aberto: {e}"
                );
                thread::sleep(Duration::from_millis(10));
            }
        }
    }

    (b.stop)();
}

#[test]
fn drop_switch_cuts_both_directions_and_stop_keeps_its_deadline() {
    let switch = Arc::new(AtomicBool::new(false));
    let (bound_a, addr_a) = LoopbackLink::bind(any_local()).unwrap();
    let (bound_b, addr_b) = LoopbackLink::bind(any_local()).unwrap();
    let a = bound_a
        .connect(addr_b, None, Some(Arc::clone(&switch)))
        .unwrap();
    let b = bound_b.connect(addr_a, None, None).unwrap();

    // Desligado, o link anda como sempre.
    a.ctrl_tx.send(b"antes".to_vec()).unwrap();
    b.ctrl_tx.send(b"antes".to_vec()).unwrap();
    let wait = Duration::from_secs(1);
    assert_eq!(b.ctrl_rx.recv_timeout(wait).as_deref(), Ok(&b"antes"[..]));
    assert_eq!(a.ctrl_rx.recv_timeout(wait).as_deref(), Ok(&b"antes"[..]));

    switch.store(true, Ordering::Relaxed);
    a.ctrl_tx.send(b"depois".to_vec()).unwrap();
    b.ctrl_tx.send(b"volta".to_vec()).unwrap();
    for i in 0..20u8 {
        a.dgram_tx.send(vec![i]).unwrap();
        b.dgram_tx.send(vec![i]).unwrap();
    }
    // Tempo para alguns reenvios do ARQ: nada passa em nenhum sentido.
    let quiet = 4 * netplay_link::ARQ_RESEND;
    assert!(
        b.ctrl_rx.recv_timeout(quiet).is_err(),
        "controle saiu do link cortado"
    );
    assert!(
        b.dgram_rx.try_recv().is_err(),
        "datagrama saiu do link cortado"
    );
    assert!(
        a.ctrl_rx.try_recv().is_err(),
        "controle entrou no link cortado"
    );
    assert!(
        a.dgram_rx.try_recv().is_err(),
        "datagrama entrou no link cortado"
    );

    // O "depois" nunca terá ack: o `stop` espera só o prazo do fecho.
    let t = Instant::now();
    (a.stop)();
    let took = t.elapsed();
    assert!(took < STOP_BOUND, "stop do link cortado levou {took:?}");
    (b.stop)();
}
