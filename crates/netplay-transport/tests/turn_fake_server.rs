//! Cliente TURN contra o vetor de autenticação de longo prazo da RFC 5769 (seção 2.4) e contra o
//! servidor TURN falso de `common::fake_turn`, que retransmite de verdade, no loopback.
//!
//! Nos testes de caixa de entrada, uma task faz o papel do dono do socket da partida: é a única
//! leitora do socket do cliente e separa o STUN do servidor TURN do resto do tráfego.

pub mod common;

use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use common::fake_turn::{
    client_socket, spawn_socket_owner, with_fake_turn, Options, Others, HONEST, PASSWORD, USERNAME,
};
use netplay_transport::stun::{
    long_term_key, Class, Message, MessageBuilder, TransactionId, ATTR_NONCE, ATTR_REALM,
    ATTR_USERNAME, BINDING,
};
use netplay_transport::turn::{TurnClient, TurnError};
use tokio::net::UdpSocket;

const DEADLINE: Duration = Duration::from_secs(2);

/// RFC 5769 seção 2.4: os 18 bytes UTF-8 do usuário, como o vetor os mostra.
const RFC_USERNAME: [u8; 18] = [
    0xe3, 0x83, 0x9e, 0xe3, 0x83, 0x88, 0xe3, 0x83, 0xaa, 0xe3, 0x83, 0x83, 0xe3, 0x82, 0xaf, 0xe3,
    0x82, 0xb9,
];
const RFC_TXID: TransactionId = [
    0x78, 0xad, 0x34, 0x33, 0xc6, 0xad, 0x72, 0xc0, 0x29, 0xda, 0x41, 0x2e,
];

/// RFC 5769 seção 2.4: Binding Request com USERNAME, NONCE, REALM e MESSAGE-INTEGRITY.
const RFC_LONG_TERM_REQUEST: [u8; 116] = [
    0x00, 0x01, 0x00, 0x60, 0x21, 0x12, 0xa4, 0x42, 0x78, 0xad, 0x34, 0x33, 0xc6, 0xad, 0x72, 0xc0,
    0x29, 0xda, 0x41, 0x2e, 0x00, 0x06, 0x00, 0x12, 0xe3, 0x83, 0x9e, 0xe3, 0x83, 0x88, 0xe3, 0x83,
    0xaa, 0xe3, 0x83, 0x83, 0xe3, 0x82, 0xaf, 0xe3, 0x82, 0xb9, 0x00, 0x00, 0x00, 0x15, 0x00, 0x1c,
    0x66, 0x2f, 0x2f, 0x34, 0x39, 0x39, 0x6b, 0x39, 0x35, 0x34, 0x64, 0x36, 0x4f, 0x4c, 0x33, 0x34,
    0x6f, 0x4c, 0x39, 0x46, 0x53, 0x54, 0x76, 0x79, 0x36, 0x34, 0x73, 0x41, 0x00, 0x14, 0x00, 0x0b,
    0x65, 0x78, 0x61, 0x6d, 0x70, 0x6c, 0x65, 0x2e, 0x6f, 0x72, 0x67, 0x00, 0x00, 0x08, 0x00, 0x14,
    0xf6, 0x70, 0x24, 0x65, 0x6d, 0xd6, 0x4a, 0x3e, 0x02, 0xb8, 0xe0, 0x71, 0x2e, 0x85, 0xc9, 0xa2,
    0x8c, 0xa8, 0x96, 0x66,
];

/// Um datagrama de 16 bytes que não é STUN nem ChannelData, marcado com `i`.
fn stray(i: u8) -> Vec<u8> {
    let mut dados = vec![0xA5; 16];
    dados[0] = 0xC0;
    dados[15] = i;
    dados
}

async fn next_other(outros: &mut Others) -> (SocketAddr, Vec<u8>) {
    tokio::time::timeout(DEADLINE, outros.recv())
        .await
        .expect("datagrama de fora não chegou a outros")
        .expect("dono do socket parou")
}

#[test]
fn rfc5769_long_term_message_integrity_matches_the_vector() {
    let chave = long_term_key(&RFC_USERNAME, b"example.org", b"TheMatrIX");
    let mensagem = MessageBuilder::new(BINDING, Class::Request, RFC_TXID)
        .attribute(ATTR_USERNAME, &RFC_USERNAME)
        .attribute(ATTR_NONCE, b"f//499k954d6OL34oL9FSTvy64sA")
        .attribute(ATTR_REALM, b"example.org")
        .message_integrity(&chave)
        .build()
        .unwrap();
    assert_eq!(mensagem, RFC_LONG_TERM_REQUEST);

    // E o verificador do servidor aceita os bytes da RFC com a mesma chave, e só com ela.
    let lido = Message::parse(&RFC_LONG_TERM_REQUEST).unwrap();
    assert!(lido.integrity_matches(&chave));
    let outra = long_term_key(&RFC_USERNAME, b"example.org", b"TheMatrix");
    assert!(!lido.integrity_matches(&outra));
}

#[tokio::test]
async fn allocate_answers_the_challenge_and_gets_a_relayed_address() {
    let (resultado, relatorio) = with_fake_turn(HONEST, |servidor| async move {
        let (mut cliente, alocacao) = TurnClient::allocate(
            client_socket().await,
            servidor,
            USERNAME,
            PASSWORD,
            DEADLINE,
        )
        .await?;
        let renovado = cliente.refresh().await?;
        Ok::<_, TurnError>((servidor, alocacao, renovado))
    })
    .await;
    let (servidor, alocacao, renovado) = resultado.unwrap();
    // O endereço de relay é o socket de relay da alocação, não o do servidor.
    assert!(alocacao.relayed.ip().is_loopback());
    assert_ne!(alocacao.relayed, servidor);
    assert_eq!(alocacao.lifetime, Duration::from_secs(600));
    assert_eq!(renovado, Duration::from_secs(600));
    assert_eq!(relatorio.challenges, 1);
    assert_eq!(relatorio.allocations, 1);
    assert_eq!(relatorio.refreshes, 1);
    assert_eq!(relatorio.stale, 0);
    assert_eq!(relatorio.refusals, 0);
}

#[tokio::test]
async fn wrong_password_is_refused_with_401() {
    let (resultado, relatorio) = with_fake_turn(HONEST, |servidor| async move {
        TurnClient::allocate(
            client_socket().await,
            servidor,
            USERNAME,
            "senha-errada",
            DEADLINE,
        )
        .await
        .map(|(_, alocacao)| alocacao)
    })
    .await;
    match resultado {
        Err(TurnError::Server { code, .. }) => assert_eq!(code, 401),
        outro => panic!("esperava 401, veio {outro:?}"),
    }
    assert_eq!(relatorio.challenges, 1);
    assert_eq!(
        relatorio.refusals, 1,
        "uma tentativa autenticada, sem insistir"
    );
    assert_eq!(relatorio.allocations, 0);
}

#[tokio::test]
async fn channel_bind_then_channel_data_round_trips() {
    let permitido: SocketAddr = "[2001:db8::7]:40000".parse().unwrap();
    let (resultado, relatorio) = with_fake_turn(HONEST, |servidor| async move {
        let socket = client_socket().await;
        let par = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let endereco_par = par.local_addr().unwrap();
        let (mut cliente, alocacao) =
            TurnClient::allocate(Arc::clone(&socket), servidor, USERNAME, PASSWORD, DEADLINE)
                .await?;
        cliente.create_permission(permitido).await?;
        let antes = cliente.channel();
        let canal = cliente.channel_bind(endereco_par).await?;
        let mut quadro = Vec::new();
        cliente.frame_channel_data(b"sonda", &mut quadro);
        let mut pelo_numero = vec![0xEE; 3];
        TurnClient::frame_channel_data_for(canal, b"sonda", &mut pelo_numero);
        assert_eq!(pelo_numero, quadro, "o mesmo quadro pelo número do canal");
        assert_eq!((antes, cliente.channel()), (None, Some(canal)));
        socket.send_to(&quadro, servidor).await.unwrap();

        // A carga sai crua do socket de relay para o par ligado ao canal.
        let mut buf = [0u8; 1500];
        let (n, origem_no_par) = tokio::time::timeout(DEADLINE, par.recv_from(&mut buf))
            .await
            .expect("a carga do ChannelData não chegou ao par")
            .unwrap();
        let cru = buf[..n].to_vec();

        // A resposta do par ao endereço de relay volta ao cliente como ChannelData.
        par.send_to(b"resposta", alocacao.relayed).await.unwrap();
        let (n, origem_no_cliente) = tokio::time::timeout(DEADLINE, socket.recv_from(&mut buf))
            .await
            .expect("a resposta do par não voltou ao cliente")
            .unwrap();
        let volta = buf[..n].to_vec();
        Ok::<_, TurnError>((
            servidor,
            alocacao,
            endereco_par,
            canal,
            quadro,
            (origem_no_par, cru),
            (origem_no_cliente, volta),
        ))
    })
    .await;
    let (servidor, alocacao, endereco_par, canal, quadro, no_par, no_cliente) = resultado.unwrap();
    assert_eq!(canal, 0x4000);
    assert_eq!(
        quadro.len(),
        12,
        "4 de cabeçalho, 5 de carga, 3 de preenchimento"
    );
    assert_eq!(&quadro[..4], &[0x40, 0x00, 0x00, 0x05]);
    assert_eq!(no_par, (alocacao.relayed, b"sonda".to_vec()));
    let (origem_no_cliente, volta) = no_cliente;
    assert_eq!(origem_no_cliente, servidor);
    assert!(!TurnClient::is_stun(&volta));
    assert_eq!(
        TurnClient::unframe_channel_data(&volta),
        Some((0x4000, &b"resposta"[..]))
    );
    assert_eq!(TurnClient::unframe_channel_data(&quadro[..6]), None);
    assert_eq!(TurnClient::unframe_channel_data(&[0x80, 0, 0, 0]), None);
    assert!(TurnClient::is_stun(&RFC_LONG_TERM_REQUEST));
    assert_eq!(relatorio.permissions, vec![permitido]);
    assert_eq!(relatorio.channels, vec![(0x4000, endereco_par)]);
    assert_eq!(relatorio.relayed_out, 1);
    assert_eq!(relatorio.relayed_in, 1);
}

/// O enquadramento pelo número do canal, sem cliente: `out` é limpo antes, e uma carga que não
/// cabe no campo de tamanho de 16 bits deixa `out` vazio.
#[test]
fn channel_data_by_number_pads_and_refuses_oversize() {
    let mut quadro = vec![0xEE; 7];
    TurnClient::frame_channel_data_for(0x4001, &[1, 2, 3, 4, 5, 6], &mut quadro);
    assert_eq!(quadro, [0x40, 0x01, 0x00, 0x06, 1, 2, 3, 4, 5, 6, 0, 0]);
    TurnClient::frame_channel_data_for(0x4001, &[], &mut quadro);
    assert_eq!(quadro, [0x40, 0x01, 0x00, 0x00]);
    TurnClient::frame_channel_data_for(0x4001, &[0u8; 65_535], &mut quadro);
    assert_eq!(quadro.len(), 4 + 65_535 + 1);
    TurnClient::frame_channel_data_for(0x4001, &[0u8; 65_536], &mut quadro);
    assert!(quadro.is_empty(), "carga acima de 65535 bytes não sai");
}

#[tokio::test]
async fn stale_nonce_is_retried_once() {
    let uma_vez = Options {
        stale_nonces: 1,
        ..HONEST
    };
    let (resultado, relatorio) = with_fake_turn(uma_vez, |servidor| async move {
        TurnClient::allocate(
            client_socket().await,
            servidor,
            USERNAME,
            PASSWORD,
            DEADLINE,
        )
        .await
        .map(|(_, alocacao)| alocacao)
    })
    .await;
    let alocacao = resultado.unwrap();
    assert_eq!(alocacao.lifetime, Duration::from_secs(600));
    assert_eq!(relatorio.stale, 1);
    assert_eq!(relatorio.allocations, 1);
    assert_eq!(relatorio.nonces, vec!["nonce-1", "nonce-2"]);

    // Vencido duas vezes seguidas: o cliente repete uma vez só e desiste com o 438.
    let duas_vezes = Options {
        stale_nonces: 2,
        ..HONEST
    };
    let (resultado, relatorio) = with_fake_turn(duas_vezes, |servidor| async move {
        TurnClient::allocate(
            client_socket().await,
            servidor,
            USERNAME,
            PASSWORD,
            DEADLINE,
        )
        .await
        .map(|(_, alocacao)| alocacao)
    })
    .await;
    match resultado {
        Err(TurnError::Server { code, .. }) => assert_eq!(code, 438),
        outro => panic!("esperava 438, veio {outro:?}"),
    }
    assert_eq!(relatorio.stale, 2);
    assert_eq!(relatorio.allocations, 0);
    assert_eq!(relatorio.nonces, vec!["nonce-1", "nonce-2"]);
}

#[tokio::test]
async fn allocate_through_an_inbox_drops_nothing_else() {
    let (resultado, relatorio) = with_fake_turn(HONEST, |servidor| async move {
        let socket = client_socket().await;
        let destino = socket.local_addr().unwrap();
        let (caixa, mut outros, encaminhados) = spawn_socket_owner(Arc::clone(&socket), servidor);
        let terceiro = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let alocar = TurnClient::allocate_with_inbox(
            Arc::clone(&socket),
            caixa,
            servidor,
            USERNAME,
            PASSWORD,
            DEADLINE,
        );
        let intruso = async {
            terceiro.send_to(&stray(0), destino).await.unwrap();
        };
        let (alocado, ()) = tokio::join!(alocar, intruso);
        let (_, alocacao) = alocado?;
        let recebido = next_other(&mut outros).await;
        let origem_terceiro = terceiro.local_addr().unwrap();
        let encaminhados = encaminhados.load(Ordering::SeqCst);
        Ok::<_, TurnError>((servidor, alocacao, recebido, origem_terceiro, encaminhados))
    })
    .await;
    let (servidor, alocacao, recebido, origem_terceiro, encaminhados) = resultado.unwrap();
    assert!(alocacao.relayed.ip().is_loopback());
    assert_ne!(alocacao.relayed, servidor);
    assert_eq!(alocacao.lifetime, Duration::from_secs(600));
    assert_eq!(recebido, (origem_terceiro, stray(0)));
    assert_eq!(relatorio.challenges, 1);
    assert_eq!(relatorio.allocations, 1);
    // O desafio e o sucesso passaram pelo dono do socket: o cliente não leu nada do socket.
    assert_eq!(relatorio.stun_answers, 2);
    assert_eq!(encaminhados, relatorio.stun_answers);
}

#[tokio::test]
async fn refresh_through_an_inbox_while_other_traffic_flows() {
    let (resultado, relatorio) = with_fake_turn(HONEST, |servidor| async move {
        let socket = client_socket().await;
        let destino = socket.local_addr().unwrap();
        let (caixa, mut outros, encaminhados) = spawn_socket_owner(Arc::clone(&socket), servidor);
        let (mut cliente, _) = TurnClient::allocate_with_inbox(
            Arc::clone(&socket),
            caixa,
            servidor,
            USERNAME,
            PASSWORD,
            DEADLINE,
        )
        .await?;
        let terceiro = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let trafego = async {
            for i in 0..20 {
                terceiro.send_to(&stray(i), destino).await.unwrap();
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        let (renovado, ()) = tokio::join!(cliente.refresh(), trafego);
        let mut recebidos = Vec::new();
        for _ in 0..20 {
            recebidos.push(next_other(&mut outros).await);
        }
        let origem_terceiro = terceiro.local_addr().unwrap();
        let encaminhados = encaminhados.load(Ordering::SeqCst);
        Ok::<_, TurnError>((renovado?, recebidos, origem_terceiro, encaminhados))
    })
    .await;
    let (renovado, recebidos, origem_terceiro, encaminhados) = resultado.unwrap();
    assert_eq!(renovado, Duration::from_secs(600));
    let esperados: Vec<_> = (0..20).map(|i| (origem_terceiro, stray(i))).collect();
    assert_eq!(recebidos, esperados);
    assert_eq!(relatorio.allocations, 1);
    assert_eq!(relatorio.refreshes, 1);
    // Desafio, alocação e Refresh passaram pelo dono do socket: o cliente não leu o socket.
    assert_eq!(relatorio.stun_answers, 3);
    assert_eq!(encaminhados, relatorio.stun_answers);
}

#[tokio::test]
async fn channel_bind_on_liga_dois_pares_na_mesma_alocacao() {
    let (resultado, relatorio) = with_fake_turn(HONEST, |servidor| async move {
        let socket = client_socket().await;
        let (caixa, mut outros, _) = spawn_socket_owner(Arc::clone(&socket), servidor);
        let (mut cliente, alocacao) = TurnClient::allocate_with_inbox(
            Arc::clone(&socket),
            caixa,
            servidor,
            USERNAME,
            PASSWORD,
            DEADLINE,
        )
        .await
        .unwrap();
        let par_a = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let par_b = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        cliente
            .channel_bind_on(par_a.local_addr().unwrap(), 0x4000)
            .await
            .unwrap();
        cliente
            .channel_bind_on(par_b.local_addr().unwrap(), 0x4001)
            .await
            .unwrap();
        assert_eq!(
            cliente.channel(),
            None,
            "channel_bind_on não toca em channel"
        );

        // Ida: o ChannelData no 0x4001 chega só a par_b, vindo do endereço de relay.
        let mut quadro = Vec::new();
        TurnClient::frame_channel_data_for(0x4001, b"para-b", &mut quadro);
        socket.send_to(&quadro, servidor).await.unwrap();
        let mut buf = [0u8; 1500];
        let (n, origem) = tokio::time::timeout(DEADLINE, par_b.recv_from(&mut buf))
            .await
            .expect("a carga não chegou a par_b")
            .unwrap();
        let chegou_a_b = (origem, buf[..n].to_vec());
        let a_ouviu = tokio::time::timeout(Duration::from_millis(300), par_a.recv_from(&mut buf))
            .await
            .is_ok();

        // Volta: par_a manda ao endereço de relay e o cliente recebe ChannelData no 0x4000.
        par_a.send_to(b"de-a", alocacao.relayed).await.unwrap();
        let (_, dados) = tokio::time::timeout(DEADLINE, outros.recv())
            .await
            .expect("a carga de par_a não voltou ao cliente")
            .unwrap();
        let volta = TurnClient::unframe_channel_data(&dados).map(|(c, p)| (c, p.to_vec()));
        (alocacao, chegou_a_b, a_ouviu, volta)
    })
    .await;
    let (alocacao, chegou_a_b, a_ouviu, volta) = resultado;
    assert_eq!(chegou_a_b, (alocacao.relayed, b"para-b".to_vec()));
    assert!(!a_ouviu, "par_a não deve receber a carga do 0x4001");
    assert_eq!(volta, Some((0x4000, b"de-a".to_vec())));
    assert_eq!(relatorio.channels.len(), 2);
}

#[tokio::test]
async fn channel_bind_on_recusa_canal_fora_da_faixa() {
    let (resultados, relatorio) = with_fake_turn(HONEST, |servidor| async move {
        let socket = client_socket().await;
        let (mut cliente, _) =
            TurnClient::allocate(Arc::clone(&socket), servidor, USERNAME, PASSWORD, DEADLINE)
                .await
                .unwrap();
        let par: SocketAddr = "127.0.0.1:40000".parse().unwrap();
        let abaixo = cliente.channel_bind_on(par, 0x3FFF).await;
        let acima = cliente.channel_bind_on(par, 0x8000).await;
        (abaixo, acima)
    })
    .await;
    assert!(matches!(
        resultados.0,
        Err(TurnError::InvalidChannel(0x3FFF))
    ));
    assert!(matches!(
        resultados.1,
        Err(TurnError::InvalidChannel(0x8000))
    ));
    assert!(
        relatorio.channels.is_empty(),
        "nada foi mandado ao servidor"
    );
}
