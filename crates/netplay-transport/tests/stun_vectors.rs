//! Testes do STUN contra os vetores da RFC 5769 (seções 2.2 e 2.3) e contra o servidor falso de
//! `common::fake_stun`, no loopback.

pub mod common;

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::fake_stun::{answer_with_the_origin, with_fake_server};
use netplay_transport::stun::{
    binding_request, encode_xor_address, parse_mapped_address, reflexive_address,
    reflexive_address_with_inbox, Class, Message, MessageBuilder, StunError, TransactionId,
    ATTR_XOR_MAPPED_ADDRESS, BINDING, MAGIC_COOKIE,
};
use netplay_transport::turn::TurnClient;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;

const TXID: TransactionId = [
    0xb7, 0xe7, 0xa7, 0x01, 0xbc, 0x34, 0xd6, 0x86, 0xfa, 0x87, 0xdf, 0xae,
];

/// Senha de curto prazo das seções 2.1 a 2.3 (a chave do MESSAGE-INTEGRITY é a própria senha).
const SHORT_TERM_PASSWORD: &[u8] = b"VOkJxbRl1RmTxUk/WvJxBt";

/// RFC 5769 seção 2.2: resposta IPv4, 192.0.2.1:32853.
const IPV4_RESPONSE: [u8; 80] = [
    0x01, 0x01, 0x00, 0x3c, 0x21, 0x12, 0xa4, 0x42, 0xb7, 0xe7, 0xa7, 0x01, 0xbc, 0x34, 0xd6, 0x86,
    0xfa, 0x87, 0xdf, 0xae, 0x80, 0x22, 0x00, 0x0b, 0x74, 0x65, 0x73, 0x74, 0x20, 0x76, 0x65, 0x63,
    0x74, 0x6f, 0x72, 0x20, 0x00, 0x20, 0x00, 0x08, 0x00, 0x01, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43,
    0x00, 0x08, 0x00, 0x14, 0x2b, 0x91, 0xf5, 0x99, 0xfd, 0x9e, 0x90, 0xc3, 0x8c, 0x74, 0x89, 0xf9,
    0x2a, 0xf9, 0xba, 0x53, 0xf0, 0x6b, 0xe7, 0xd7, 0x80, 0x28, 0x00, 0x04, 0xc0, 0x7d, 0x4c, 0x96,
];

/// RFC 5769 seção 2.3: resposta IPv6, [2001:db8:1234:5678:11:2233:4455:6677]:32853.
const IPV6_RESPONSE: [u8; 92] = [
    0x01, 0x01, 0x00, 0x48, 0x21, 0x12, 0xa4, 0x42, 0xb7, 0xe7, 0xa7, 0x01, 0xbc, 0x34, 0xd6, 0x86,
    0xfa, 0x87, 0xdf, 0xae, 0x80, 0x22, 0x00, 0x0b, 0x74, 0x65, 0x73, 0x74, 0x20, 0x76, 0x65, 0x63,
    0x74, 0x6f, 0x72, 0x20, 0x00, 0x20, 0x00, 0x14, 0x00, 0x02, 0xa1, 0x47, 0x01, 0x13, 0xa9, 0xfa,
    0xa5, 0xd3, 0xf1, 0x79, 0xbc, 0x25, 0xf4, 0xb5, 0xbe, 0xd2, 0xb9, 0xd9, 0x00, 0x08, 0x00, 0x14,
    0xa3, 0x82, 0x95, 0x4e, 0x4b, 0xe6, 0x7b, 0xf1, 0x17, 0x84, 0xc9, 0x7c, 0x82, 0x92, 0xc2, 0x75,
    0xbf, 0xe3, 0xed, 0x41, 0x80, 0x28, 0x00, 0x04, 0xc8, 0xfb, 0x0b, 0x4c,
];

fn ipv4_address() -> SocketAddr {
    "192.0.2.1:32853".parse().unwrap()
}

fn ipv6_address() -> SocketAddr {
    "[2001:db8:1234:5678:11:2233:4455:6677]:32853"
        .parse()
        .unwrap()
}

/// A resposta IPv4 da RFC com o transaction id do pedido recebido.
fn ipv4_answer_to(pedido: &[u8]) -> [u8; 80] {
    let mut resposta = IPV4_RESPONSE;
    resposta[8..20].copy_from_slice(&pedido[8..20]);
    resposta
}

#[test]
fn rfc5769_ipv4_response_parses_to_the_documented_address() {
    let addr = parse_mapped_address(&IPV4_RESPONSE, TXID).unwrap();
    assert_eq!(addr, ipv4_address());
}

#[test]
fn rfc5769_ipv6_response_parses_to_the_documented_address() {
    let addr = parse_mapped_address(&IPV6_RESPONSE, TXID).unwrap();
    assert_eq!(addr, ipv6_address());
}

#[test]
fn binding_request_has_the_documented_shape() {
    let pedido = binding_request(TXID);
    assert_eq!(pedido.len(), 20);
    assert_eq!(&pedido[0..2], &[0x00, 0x01]);
    assert_eq!(&pedido[2..4], &[0x00, 0x00]);
    assert_eq!(&pedido[4..8], &MAGIC_COOKIE.to_be_bytes());
    assert_eq!(&pedido[8..20], &TXID);
}

#[test]
fn response_with_another_transaction_is_refused() {
    let mut outro = TXID;
    outro[0] ^= 0xff;
    assert_eq!(
        parse_mapped_address(&IPV4_RESPONSE, outro),
        Err(StunError::WrongTransaction)
    );
}

#[test]
fn short_or_cookieless_bytes_are_malformed() {
    assert_eq!(parse_mapped_address(&[], TXID), Err(StunError::Malformed));
    assert_eq!(
        parse_mapped_address(&IPV4_RESPONSE[..19], TXID),
        Err(StunError::Malformed)
    );
    let mut sem_cookie = IPV4_RESPONSE;
    sem_cookie[4] = 0x00;
    assert_eq!(
        parse_mapped_address(&sem_cookie, TXID),
        Err(StunError::Malformed)
    );
}

#[test]
fn declared_length_past_the_buffer_is_malformed() {
    assert_eq!(
        parse_mapped_address(&IPV4_RESPONSE[..79], TXID),
        Err(StunError::Malformed)
    );
}

#[test]
fn truncated_attribute_is_malformed() {
    // O XOR-MAPPED-ADDRESS passa a declarar 48 bytes, mas só sobram 32 no corpo.
    let mut truncado = IPV4_RESPONSE;
    truncado[38..40].copy_from_slice(&0x0030u16.to_be_bytes());
    assert_eq!(
        parse_mapped_address(&truncado, TXID),
        Err(StunError::Malformed)
    );
}

#[test]
fn xor_mapped_address_with_a_bad_family_is_malformed() {
    let mut familia = IPV4_RESPONSE;
    familia[41] = 0x03;
    assert_eq!(
        parse_mapped_address(&familia, TXID),
        Err(StunError::Malformed)
    );
}

#[test]
fn rfc5769_fingerprints_and_short_term_integrity_check_out() {
    for vetor in [&IPV4_RESPONSE[..], &IPV6_RESPONSE[..]] {
        let mensagem = Message::parse(vetor).unwrap();
        assert_eq!(mensagem.method, BINDING);
        assert_eq!(mensagem.class, Class::Success);
        assert!(mensagem.fingerprint_matches());
        assert!(mensagem.integrity_matches(SHORT_TERM_PASSWORD));
        assert!(!mensagem.integrity_matches(b"outra senha"));
    }
    // Um bit trocado no SOFTWARE derruba os dois.
    let mut adulterado = IPV4_RESPONSE;
    adulterado[30] ^= 0x01;
    let mensagem = Message::parse(&adulterado).unwrap();
    assert!(!mensagem.fingerprint_matches());
    assert!(!mensagem.integrity_matches(SHORT_TERM_PASSWORD));
}

#[test]
fn xor_address_encoder_reproduces_the_rfc5769_values() {
    assert_eq!(
        encode_xor_address(ipv4_address(), TXID),
        &IPV4_RESPONSE[40..48]
    );
    assert_eq!(
        encode_xor_address(ipv6_address(), TXID),
        &IPV6_RESPONSE[40..60]
    );
}

#[tokio::test]
async fn reflexive_address_reads_the_mapped_address_from_a_local_fake_server() {
    let resultado = with_fake_server(
        |servidor| async move {
            let mut buf = [0u8; 64];
            let (n, origem) = servidor.recv_from(&mut buf).await.unwrap();
            assert_eq!(n, 20);
            assert_eq!(&buf[0..2], &[0x00, 0x01]);
            assert_eq!(&buf[4..8], &MAGIC_COOKIE.to_be_bytes());
            let resposta = ipv4_answer_to(&buf[..n]);
            servidor.send_to(&resposta, origem).await.unwrap();
        },
        |servidor| async move {
            let cliente = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            reflexive_address(&cliente, servidor, Duration::from_secs(2)).await
        },
    )
    .await;
    assert_eq!(resultado, Ok(ipv4_address()));
}

#[tokio::test]
async fn reflexive_address_resends_when_the_first_request_is_lost() {
    let inicio = Instant::now();
    let resultado = with_fake_server(
        |servidor| async move {
            let mut buf = [0u8; 64];
            let (n, _) = servidor.recv_from(&mut buf).await.unwrap();
            let primeiro = buf[..n].to_vec();
            // O primeiro pedido "se perde": o servidor só responde o reenvio.
            let (n, origem) = servidor.recv_from(&mut buf).await.unwrap();
            assert_eq!(&buf[..n], &primeiro[..], "o reenvio repete o mesmo pedido");
            let resposta = ipv4_answer_to(&buf[..n]);
            servidor.send_to(&resposta, origem).await.unwrap();
        },
        |servidor| async move {
            let cliente = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            reflexive_address(&cliente, servidor, Duration::from_secs(2)).await
        },
    )
    .await;
    assert_eq!(resultado, Ok(ipv4_address()));
    assert!(inicio.elapsed() >= Duration::from_millis(500));
}

#[tokio::test]
async fn reflexive_address_ignores_a_reply_from_another_transaction() {
    let estranho: SocketAddr = "198.51.100.7:4000".parse().unwrap();
    let inicio = Instant::now();
    let resultado = with_fake_server(
        move |servidor| async move {
            let mut buf = [0u8; 64];
            let (n, origem) = servidor.recv_from(&mut buf).await.unwrap();
            let mut outro: TransactionId = buf[8..20].try_into().unwrap();
            outro[0] ^= 0xff;
            let alheia = MessageBuilder::new(BINDING, Class::Success, outro)
                .attribute(
                    ATTR_XOR_MAPPED_ADDRESS,
                    &encode_xor_address(estranho, outro),
                )
                .build()
                .unwrap();
            servidor.send_to(&alheia, origem).await.unwrap();
            let resposta = ipv4_answer_to(&buf[..n]);
            servidor.send_to(&resposta, origem).await.unwrap();
        },
        |servidor| async move {
            let cliente = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            reflexive_address(&cliente, servidor, Duration::from_secs(2)).await
        },
    )
    .await;
    assert_eq!(resultado, Ok(ipv4_address()));
    assert!(
        inicio.elapsed() < Duration::from_millis(500),
        "sem precisar de reenvio"
    );
}

#[tokio::test]
async fn reflexive_address_survives_a_stale_port_unreachable() {
    let resultado = with_fake_server(
        |servidor| async move {
            let mut buf = [0u8; 64];
            let (n, origem) = servidor.recv_from(&mut buf).await.unwrap();
            let resposta = ipv4_answer_to(&buf[..n]);
            servidor.send_to(&resposta, origem).await.unwrap();
        },
        |servidor| async move {
            let cliente = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            // Um envio a uma porta fechada deixa um ICMP pendente; no Windows o próximo recv_from
            // devolve ConnectionReset (10054), que não pode encerrar a espera.
            let porta_morta = std::net::UdpSocket::bind("127.0.0.1:0")
                .unwrap()
                .local_addr()
                .unwrap();
            cliente.send_to(b"ninguem", porta_morta).await.unwrap();
            reflexive_address(&cliente, servidor, Duration::from_secs(2)).await
        },
    )
    .await;
    assert_eq!(resultado, Ok(ipv4_address()));
}

#[tokio::test]
async fn reflexive_address_times_out_without_an_answer() {
    let mudo = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let cliente = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let inicio = Instant::now();
    let resultado = reflexive_address(
        &cliente,
        mudo.local_addr().unwrap(),
        Duration::from_millis(300),
    )
    .await;
    assert_eq!(resultado, Err(StunError::Timeout));
    assert!(inicio.elapsed() >= Duration::from_millis(300));
    assert!(inicio.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn reflexive_address_through_an_inbox() {
    let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let proprio = socket.local_addr().unwrap();
    let encaminhados = Arc::new(AtomicU32::new(0));
    let contador = Arc::clone(&encaminhados);
    let (primeiro, segundo) = with_fake_server(answer_with_the_origin, |a| async move {
        with_fake_server(answer_with_the_origin, |b| async move {
            // Um leitor só, como o dono do socket da partida: separa o STUN pela origem.
            let (caixa_a, mut entrada_a) = mpsc::channel(8);
            let (caixa_b, mut entrada_b) = mpsc::channel(8);
            let leitor = Arc::clone(&socket);
            tokio::spawn(async move {
                let mut buf = [0u8; 1500];
                loop {
                    let (n, origem) = leitor.recv_from(&mut buf).await.unwrap();
                    let dados = buf[..n].to_vec();
                    if !TurnClient::is_stun(&dados) {
                        continue;
                    }
                    let caixa = if origem == a {
                        &caixa_a
                    } else if origem == b {
                        &caixa_b
                    } else {
                        continue;
                    };
                    contador.fetch_add(1, Ordering::SeqCst);
                    if caixa.send(dados).await.is_err() {
                        return;
                    }
                }
            });
            let prazo = Duration::from_secs(2);
            tokio::join!(
                reflexive_address_with_inbox(&socket, &mut entrada_a, a, prazo),
                reflexive_address_with_inbox(&socket, &mut entrada_b, b, prazo),
            )
        })
        .await
    })
    .await;
    assert_eq!(primeiro, Ok(proprio));
    assert_eq!(segundo, Ok(proprio));
    // Cada servidor respondeu uma vez, e as duas respostas passaram pelo leitor único: nenhum
    // Binding leu o socket por conta própria.
    assert_eq!(encaminhados.load(Ordering::SeqCst), 2);
}
