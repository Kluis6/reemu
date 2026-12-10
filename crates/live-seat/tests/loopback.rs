//! O assento de ponta a ponta no mesmo processo: convidado e host, cada um com a sua alocação no
//! servidor TURN falso do netplay, no loopback.
//!
//! Todo datagrama do data channel passa pelo servidor falso como ChannelData: nenhum lado sabe o
//! endereço do socket do outro, só o endereço de relay que veio no SDP.

#[path = "../../netplay-transport/tests/common/fake_turn.rs"]
pub mod fake_turn;

use std::future::Future;
use std::net::SocketAddr;
use std::time::Duration;

use live_seat::{
    PadState, PendingGuest, RelayConfig, SeatError, SeatEvent, SeatGuest, SeatHost, SeatOptions,
};
use tokio::time::{sleep, timeout, Instant};

use fake_turn::{with_fake_turn, HONEST, PASSWORD, USERNAME};

/// Espera máxima por um evento (a CI é lenta).
const ESPERA: Duration = Duration::from_secs(10);

fn config(servidor: SocketAddr) -> RelayConfig {
    RelayConfig {
        urls: vec![format!("turn:{servidor}")],
        username: USERNAME.into(),
        credential: PASSWORD.into(),
    }
}

/// O próximo evento do assento, em até [`ESPERA`].
async fn proximo(evento: impl Future<Output = Option<SeatEvent>>) -> SeatEvent {
    timeout(ESPERA, evento)
        .await
        .expect("nenhum evento em 10 s")
        .expect("o assento acabou sem evento")
}

/// O endereço da única linha `typ relay` do SDP.
fn endereco_de_relay(sdp: &str) -> SocketAddr {
    let linhas: Vec<&str> = sdp
        .lines()
        .filter(|linha| linha.starts_with("a=candidate:") && linha.contains(" typ relay"))
        .collect();
    assert_eq!(linhas.len(), 1, "uma linha typ relay no SDP");
    let campos: Vec<&str> = linhas[0].split_ascii_whitespace().collect();
    SocketAddr::new(campos[4].parse().unwrap(), campos[5].parse().unwrap())
}

/// Oferta do convidado, resposta do host, início do convidado. Devolve os dois lados e os dois
/// SDPs, na ordem oferta, resposta.
async fn conectar(servidor: SocketAddr) -> (SeatHost, SeatGuest, String, String) {
    let cfg = config(servidor);
    let (pendente, oferta) = PendingGuest::create(&cfg, SeatOptions::default())
        .await
        .unwrap();
    let (host, resposta) = SeatHost::accept(&oferta, &cfg, SeatOptions::default())
        .await
        .unwrap();
    let convidado = pendente.start(&resposta).await.unwrap();
    (host, convidado, oferta, resposta)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn convidado_e_host_conectam_pelo_relay_falso() {
    let ((oferta, resposta), report) = with_fake_turn(HONEST, |servidor| async move {
        let (mut host, mut convidado, oferta, resposta) = conectar(servidor).await;

        assert_eq!(proximo(host.next_event()).await, SeatEvent::Connected);
        assert_eq!(proximo(convidado.next_event()).await, SeatEvent::Connected);

        (oferta, resposta)
    })
    .await;

    // O host liga um canal ao relay do convidado (o da oferta), e o convidado ao do host (o da
    // resposta); nenhum outro par passa pelo servidor.
    let mut pares: Vec<SocketAddr> = report.channels.iter().map(|&(_, par)| par).collect();
    pares.sort();
    let mut esperados = vec![endereco_de_relay(&oferta), endereco_de_relay(&resposta)];
    esperados.sort();
    assert_ne!(esperados[0], esperados[1], "cada lado tem o seu relay");
    assert_eq!(pares, esperados);
    assert!(report.relayed_out > 0, "{report:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn o_host_ve_o_ultimo_estado_do_controle() {
    let a = PadState {
        buttons: 1 << 8,
        ..PadState::default()
    };
    let b = PadState {
        buttons: 1 << 0 | 1 << 3,
        left: (12_000, -12_000),
        right: (-1, 1),
        triggers: (0x0100, 0xFF00),
    };

    with_fake_turn(HONEST, |servidor| async move {
        let (mut host, mut convidado, _, _) = conectar(servidor).await;
        assert_eq!(proximo(host.next_event()).await, SeatEvent::Connected);
        assert_eq!(proximo(convidado.next_event()).await, SeatEvent::Connected);

        convidado.send(a);
        convidado.send(b);

        let prazo = Instant::now() + Duration::from_secs(2);
        while host.latest_pad() != Some(b) {
            assert!(
                Instant::now() < prazo,
                "o host não viu B em 2 s: {:?}",
                host.latest_pad()
            );
            sleep(Duration::from_millis(10)).await;
        }
        let stats = host.stats();
        assert_eq!(stats.malformed, 0, "{stats:?}");
        assert!(stats.accepted >= 2, "{stats:?}");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn oferta_sem_relay_falha_antes_de_alocar() {
    let (erro, report) = with_fake_turn(HONEST, |servidor| async move {
        let cfg = config(servidor);
        let (_pendente, oferta) = PendingGuest::create(&cfg, SeatOptions::default())
            .await
            .unwrap();
        assert!(
            oferta.contains(" typ relay"),
            "a oferta tem um candidato de relay"
        );
        let sem_relay: String = oferta
            .split_inclusive('\n')
            .filter(|linha| !linha.contains(" typ relay"))
            .collect();

        SeatHost::accept(&sem_relay, &cfg, SeatOptions::default())
            .await
            .err()
    })
    .await;

    assert_eq!(erro, Some(SeatError::NoRelayCandidate));
    assert_eq!(report.allocations, 1, "só a alocação do convidado");
}
