//! O assento de ponta a ponta no mesmo processo: convidado e host, cada um com a sua alocação no
//! servidor TURN falso do netplay, no loopback.
//!
//! Todo datagrama do data channel passa pelo servidor falso como ChannelData: nenhum lado sabe o
//! endereço do socket do outro, só o endereço de relay que veio no SDP.
//!
//! Os testes do fim do assento terminam conferindo que o host soltou o controle
//! (`latest_pad() == None`). Os que contam Refresh e ChannelBind põem o lado contado sozinho num
//! servidor falso e o outro lado em outro: os dois retransmitem um para o outro pelo loopback, e
//! os contadores de cada servidor são só de quem está nele.
//!
//! Os testes que conferem o controle logo depois de `close()` ou do `drop`, sem nenhum `await`
//! no meio, rodam no runtime de uma thread só: ali a task do assento não tem como rodar entre as
//! duas linhas, e o que se vê é só o que o handle fez.

#[path = "../../netplay-transport/tests/common/fake_turn.rs"]
pub mod fake_turn;

use std::future::Future;
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use live_seat::{
    CloseReason, PadReader, PadSender, PadState, PendingGuest, RelayConfig, RumbleState, SeatError,
    SeatEvent, SeatGuest, SeatHost, SeatOptions,
};
use tokio::net::UdpSocket;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout, Instant};

use fake_turn::{serve_live, with_fake_turn, Live, Options, Report, HONEST, PASSWORD, USERNAME};

/// Espera máxima por um evento (a CI é lenta).
const ESPERA: Duration = Duration::from_secs(10);
/// Quanto tempo os testes de "não renova mais" olham os contadores do servidor.
const OLHAR: Duration = Duration::from_secs(3);
/// Folga para um pedido que já tinha saído chegar ao servidor antes da primeira leitura.
const ASSENTAR: Duration = Duration::from_millis(300);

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

/// Como [`conectar`], com o servidor e as opções de cada lado, e espera o `Connected` dos dois.
async fn conectar_com(
    servidor_do_host: SocketAddr,
    servidor_do_convidado: SocketAddr,
    opcoes_do_host: SeatOptions,
    opcoes_do_convidado: SeatOptions,
) -> (SeatHost, SeatGuest) {
    let (pendente, oferta) =
        PendingGuest::create(&config(servidor_do_convidado), opcoes_do_convidado)
            .await
            .unwrap();
    let (mut host, resposta) = SeatHost::accept(&oferta, &config(servidor_do_host), opcoes_do_host)
        .await
        .unwrap();
    let mut convidado = pendente.start(&resposta).await.unwrap();
    assert_eq!(proximo(host.next_event()).await, SeatEvent::Connected);
    assert_eq!(proximo(convidado.next_event()).await, SeatEvent::Connected);
    (host, convidado)
}

/// O próximo evento em até `prazo`; `None` se nada chegou nesse tempo.
async fn evento_em(
    prazo: Duration,
    evento: impl Future<Output = Option<SeatEvent>>,
) -> Option<SeatEvent> {
    timeout(prazo, evento).await.ok().flatten()
}

/// Espera o host aplicar `estado`, em até 2 s.
async fn ate_o_host_ver(host: &SeatHost, estado: PadState) {
    let prazo = Instant::now() + Duration::from_secs(2);
    while host.latest_pad() != Some(estado) {
        assert!(
            Instant::now() < prazo,
            "o host não viu o estado em 2 s: {:?}",
            host.latest_pad()
        );
        sleep(Duration::from_millis(10)).await;
    }
}

/// Fecha o host e confere o `Closed(Local)` e o controle solto.
async fn fechar_e_soltar(host: &mut SeatHost) {
    host.close();
    assert_eq!(
        proximo(host.next_event()).await,
        SeatEvent::Closed(CloseReason::Local)
    );
    assert_eq!(host.latest_pad(), None);
}

/// Servidor falso com os contadores ao vivo, que o teste para quando quiser.
struct Servidor {
    endereco: SocketAddr,
    live: Arc<Live>,
    parar: oneshot::Sender<()>,
    tarefa: JoinHandle<Report>,
}

impl Servidor {
    async fn subir(options: Options) -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let endereco = socket.local_addr().unwrap();
        let live = Arc::new(Live::default());
        let (parar, sinal) = oneshot::channel();
        let tarefa = tokio::spawn(serve_live(socket, options, Arc::clone(&live), sinal));
        Self {
            endereco,
            live,
            parar,
            tarefa,
        }
    }

    /// Refresh e ChannelBind aceitos até agora. Só vale como "do host" num servidor em que o
    /// host está sozinho, e isso é conferido: no máximo um cliente fez ChannelBind.
    fn manutencao(&self) -> (u32, u32) {
        let por_cliente = self.live.channel_binds_per_client();
        assert!(
            por_cliente.len() <= 1,
            "mais de um cliente: {por_cliente:?}"
        );
        (
            self.live.refreshes.load(Ordering::SeqCst),
            por_cliente.iter().sum(),
        )
    }

    /// Espera a manutenção do host aparecer no servidor (um Refresh e uma religação além do
    /// primeiro ChannelBind): prova que os contadores andam enquanto o assento vive.
    async fn ate_renovar(&self) {
        let prazo = Instant::now() + ESPERA;
        loop {
            let (refreshes, binds) = self.manutencao();
            if refreshes >= 1 && binds >= 2 {
                return;
            }
            assert!(
                Instant::now() < prazo,
                "a manutenção não apareceu: {refreshes} Refresh, {binds} ChannelBind"
            );
            sleep(Duration::from_millis(50)).await;
        }
    }

    /// Confere que nenhum Refresh nem ChannelBind chega durante [`OLHAR`].
    async fn sem_renovar(&self) {
        sleep(ASSENTAR).await;
        let antes = self.manutencao();
        sleep(OLHAR).await;
        assert_eq!(
            self.manutencao(),
            antes,
            "(Refresh, ChannelBind) cresceram depois do fim"
        );
    }

    async fn parar(self) -> Report {
        let _ = self.parar.send(());
        self.tarefa.await.unwrap()
    }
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

/// Um estado com um botão, para os testes que esperam o host aplicar alguma coisa.
const COM_A: PadState = PadState {
    buttons: 1 << 8,
    left: (0, 0),
    right: (0, 0),
    triggers: (0, 0),
};

/// Outro estado, para ver o host aplicar uma mensagem nova depois de [`COM_A`].
const COM_B: PadState = PadState {
    buttons: 1 << 0,
    left: (0, 0),
    right: (0, 0),
    triggers: (0, 0),
};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn assento_calado_fecha_por_silencio_e_solta_o_controle() {
    with_fake_turn(HONEST, |servidor| async move {
        let do_host = SeatOptions {
            silence_timeout: Duration::from_secs(1),
            ..SeatOptions::default()
        };
        let do_convidado = SeatOptions {
            keepalive: Duration::from_secs(60),
            ..SeatOptions::default()
        };
        let (mut host, convidado) = conectar_com(servidor, servidor, do_host, do_convidado).await;

        convidado.send(COM_A);
        ate_o_host_ver(&host, COM_A).await;
        let fim = evento_em(Duration::from_secs(3), host.next_event()).await;

        assert_eq!(fim, Some(SeatEvent::Closed(CloseReason::Silent)));
        assert_eq!(host.latest_pad(), None, "o host soltou o controle");
        drop(convidado);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn keepalive_segura_o_assento() {
    with_fake_turn(HONEST, |servidor| async move {
        let do_host = SeatOptions {
            silence_timeout: Duration::from_secs(1),
            ..SeatOptions::default()
        };
        let do_convidado = SeatOptions {
            keepalive: Duration::from_millis(100),
            ..SeatOptions::default()
        };
        let (mut host, convidado) = conectar_com(servidor, servidor, do_host, do_convidado).await;

        let nada = evento_em(Duration::from_secs(3), host.next_event()).await;

        assert_eq!(nada, None, "o assento com keepalive fechou");
        fechar_e_soltar(&mut host).await;
        drop(convidado);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sem_conexao_fecha_por_prazo() {
    with_fake_turn(HONEST, |servidor| async move {
        let cfg = config(servidor);
        let (pendente, oferta) = PendingGuest::create(&cfg, SeatOptions::default())
            .await
            .unwrap();
        drop(pendente);
        let opcoes = SeatOptions {
            connect_timeout: Duration::from_secs(1),
            ..SeatOptions::default()
        };

        let (mut host, _resposta) = SeatHost::accept(&oferta, &cfg, opcoes).await.unwrap();
        let fim = evento_em(Duration::from_secs(3), host.next_event()).await;

        assert_eq!(fim, Some(SeatEvent::Closed(CloseReason::ConnectTimeout)));
        assert_eq!(host.latest_pad(), None);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn assento_fecha_no_teto_de_duracao() {
    with_fake_turn(HONEST, |servidor| async move {
        let do_host = SeatOptions {
            max_duration: Duration::from_secs(2),
            ..SeatOptions::default()
        };
        let (mut host, convidado) =
            conectar_com(servidor, servidor, do_host, SeatOptions::default()).await;
        let conectado = Instant::now();

        let fim = evento_em(Duration::from_secs(5), host.next_event()).await;

        assert_eq!(fim, Some(SeatEvent::Closed(CloseReason::MaxDuration)));
        let decorrido = conectado.elapsed();
        assert!(
            decorrido >= Duration::from_millis(1500),
            "o teto conta da conexão: fechou em {decorrido:?}"
        );
        assert_eq!(host.latest_pad(), None);
        drop(convidado);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rajada_acima_do_teto_e_descartada() {
    with_fake_turn(HONEST, |servidor| async move {
        let (mut host, convidado) = conectar_com(
            servidor,
            servidor,
            SeatOptions::default(),
            SeatOptions::default(),
        )
        .await;

        for botoes in 1..=600u16 {
            convidado.send(PadState {
                buttons: botoes,
                ..PadState::default()
            });
        }
        sleep(Duration::from_secs(1)).await;

        let stats = host.stats();
        assert!(convidado.stats().sent >= 600, "{:?}", convidado.stats());
        assert!(stats.rate_dropped > 0, "{stats:?}");
        assert!(stats.accepted <= 260, "{stats:?}");
        fechar_e_soltar(&mut host).await;
        drop(convidado);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn relay_perdido_fecha_o_assento() {
    let servidor = Servidor::subir(Options {
        lifetime: 2,
        ..HONEST
    })
    .await;
    let opcoes = SeatOptions {
        turn_timeout: Duration::from_millis(500),
        silence_timeout: Duration::from_secs(30),
        ..SeatOptions::default()
    };
    let (mut host, convidado) =
        conectar_com(servidor.endereco, servidor.endereco, opcoes.clone(), opcoes).await;
    convidado.send(COM_A);
    ate_o_host_ver(&host, COM_A).await;

    servidor.parar().await;
    let fim = evento_em(Duration::from_secs(4), host.next_event()).await;

    assert_eq!(fim, Some(SeatEvent::Closed(CloseReason::RelayLost)));
    assert_eq!(host.latest_pad(), None);
    drop(convidado);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn convidado_que_fecha_derruba_o_assento_do_host() {
    let silencio = Duration::from_secs(2);
    with_fake_turn(HONEST, |servidor| async move {
        let do_host = SeatOptions {
            silence_timeout: silencio,
            ..SeatOptions::default()
        };
        let (mut host, mut convidado) =
            conectar_com(servidor, servidor, do_host, SeatOptions::default()).await;
        convidado.send(COM_A);
        ate_o_host_ver(&host, COM_A).await;

        convidado.close();
        assert_eq!(
            proximo(convidado.next_event()).await,
            SeatEvent::Closed(CloseReason::Local)
        );
        let fim = evento_em(silencio + Duration::from_secs(2), host.next_event()).await;

        // O canal não retransmite: o aviso de fim pode se perder, e aí é o silêncio que fecha.
        assert!(
            matches!(
                fim,
                Some(SeatEvent::Closed(
                    CloseReason::PeerClosed | CloseReason::Silent
                ))
            ),
            "{fim:?}"
        );
        assert_eq!(host.latest_pad(), None);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn depois_de_fechar_nao_renova_mais() {
    let do_host = Servidor::subir(Options {
        lifetime: 2,
        ..HONEST
    })
    .await;
    let do_convidado = Servidor::subir(HONEST).await;
    let opcoes = SeatOptions {
        rebind_every: Duration::from_millis(500),
        ..SeatOptions::default()
    };
    let (mut host, convidado) = conectar_com(
        do_host.endereco,
        do_convidado.endereco,
        opcoes,
        SeatOptions::default(),
    )
    .await;
    do_host.ate_renovar().await;

    fechar_e_soltar(&mut host).await;

    do_host.sem_renovar().await;
    drop(convidado);
    do_host.parar().await;
    do_convidado.parar().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn largar_o_host_tambem_para_de_renovar() {
    let do_host = Servidor::subir(Options {
        lifetime: 2,
        ..HONEST
    })
    .await;
    let do_convidado = Servidor::subir(HONEST).await;
    let opcoes = SeatOptions {
        rebind_every: Duration::from_millis(500),
        ..SeatOptions::default()
    };
    let (host, convidado) = conectar_com(
        do_host.endereco,
        do_convidado.endereco,
        opcoes,
        SeatOptions::default(),
    )
    .await;
    do_host.ate_renovar().await;

    drop(host);

    do_host.sem_renovar().await;
    drop(convidado);
    do_host.parar().await;
    do_convidado.parar().await;
}

/// A task do assento some sem passar pelo fim (aqui o runtime dela é largado; um pânico dentro
/// dela dá no mesmo): o host solta o controle assim mesmo.
#[test]
fn runtime_largado_solta_o_controle() {
    let principal = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let do_host = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let servidor = principal.block_on(Servidor::subir(HONEST));
    let cfg = config(servidor.endereco);
    let (pendente, oferta) = principal
        .block_on(PendingGuest::create(&cfg, SeatOptions::default()))
        .unwrap();
    let (mut host, resposta) = do_host
        .block_on(SeatHost::accept(&oferta, &cfg, SeatOptions::default()))
        .unwrap();
    let mut convidado = principal.block_on(pendente.start(&resposta)).unwrap();
    assert_eq!(
        do_host.block_on(proximo(host.next_event())),
        SeatEvent::Connected
    );
    assert_eq!(
        principal.block_on(proximo(convidado.next_event())),
        SeatEvent::Connected
    );
    convidado.send(COM_A);
    principal.block_on(ate_o_host_ver(&host, COM_A));

    drop(do_host);

    assert_eq!(host.latest_pad(), None, "a task sumiu e o controle ficou");
    drop(convidado);
    principal.block_on(servidor.parar());
}

/// O laço de quadros (síncrono) lê o controle e a thread de entrada manda, cada um com um clone,
/// enquanto uma task espera os eventos no handle.
#[test]
fn leitor_e_remetente_sao_send_sync_clone() {
    fn exige<T: Send + Sync + Clone + 'static>() {}

    exige::<PadReader>();
    exige::<PadSender>();
}

#[tokio::test]
async fn leitor_clonado_solta_o_controle_no_fim() {
    with_fake_turn(HONEST, |servidor| async move {
        let padrao = SeatOptions::default;

        // Fechado pelo host: o clone solta junto com o handle.
        let (mut host, convidado) = conectar_com(servidor, servidor, padrao(), padrao()).await;
        let leitor = host.pad_reader();
        convidado.send(COM_A);
        ate_o_host_ver(&host, COM_A).await;
        assert_eq!(leitor.latest(), Some(COM_A), "o clone vê o que o handle vê");
        fechar_e_soltar(&mut host).await;
        assert_eq!(
            leitor.latest(),
            None,
            "o clone seguiu com o controle depois do fim"
        );
        drop(convidado);

        // Handle largado: o clone solta na hora, sem esperar a task.
        let (host, convidado) = conectar_com(servidor, servidor, padrao(), padrao()).await;
        let leitor = host.pad_reader();
        convidado.send(COM_A);
        ate_o_host_ver(&host, COM_A).await;
        drop(host);
        assert_eq!(
            leitor.latest(),
            None,
            "o clone seguiu com o controle depois do drop"
        );
        sleep(ASSENTAR).await;
        assert_eq!(leitor.latest(), None, "o clone voltou a ter controle");
        drop(convidado);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn remetente_clonado_nao_segura_o_assento() {
    let silencio = Duration::from_secs(2);
    let do_host = Servidor::subir(HONEST).await;
    let do_convidado = Servidor::subir(Options {
        lifetime: 2,
        ..HONEST
    })
    .await;
    let opcoes_do_host = SeatOptions {
        silence_timeout: silencio,
        ..SeatOptions::default()
    };
    let opcoes_do_convidado = SeatOptions {
        rebind_every: Duration::from_millis(500),
        ..SeatOptions::default()
    };
    let (mut host, convidado) = conectar_com(
        do_host.endereco,
        do_convidado.endereco,
        opcoes_do_host,
        opcoes_do_convidado,
    )
    .await;
    let remetente = convidado.sender();
    remetente.send(COM_A);
    ate_o_host_ver(&host, COM_A).await;
    do_convidado.ate_renovar().await;

    drop(convidado);
    let fim = evento_em(silencio + Duration::from_secs(2), host.next_event()).await;

    // O canal não retransmite: o aviso de fim pode se perder, e aí é o silêncio que fecha.
    assert!(
        matches!(
            fim,
            Some(SeatEvent::Closed(
                CloseReason::PeerClosed | CloseReason::Silent
            ))
        ),
        "o remetente clonado segurou o assento: {fim:?}"
    );
    assert_eq!(host.latest_pad(), None);
    do_convidado.sem_renovar().await;
    // Depois do fim, o clone não faz nada (nem entra em pânico).
    remetente.send(COM_B);
    drop(remetente);
    drop(host);
    do_host.parar().await;
    do_convidado.parar().await;
}

#[tokio::test]
async fn fechar_solta_o_controle_na_hora() {
    with_fake_turn(HONEST, |servidor| async move {
        let (mut host, convidado) = conectar_com(
            servidor,
            servidor,
            SeatOptions::default(),
            SeatOptions::default(),
        )
        .await;
        let leitor = host.pad_reader();
        convidado.send(COM_A);
        ate_o_host_ver(&host, COM_A).await;

        host.close();
        // Nenhum `await` entre o `close()` e as leituras: a task ainda não viu o pedido.
        let do_handle = host.latest_pad();
        let do_clone = leitor.latest();

        assert_eq!(
            do_handle, None,
            "o handle seguiu com o controle depois de close()"
        );
        assert_eq!(
            do_clone, None,
            "o clone seguiu com o controle depois de close()"
        );
        assert_eq!(
            proximo(host.next_event()).await,
            SeatEvent::Closed(CloseReason::Local)
        );
        drop(convidado);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn controle_parado_fica_velho() {
    let velho = Duration::from_millis(300);
    with_fake_turn(HONEST, |servidor| async move {
        let do_host = SeatOptions {
            stale_after: velho,
            ..SeatOptions::default()
        };
        // Sem keepalive no tempo do teste: depois do `send`, nada mais chega ao host.
        let do_convidado = SeatOptions {
            keepalive: Duration::from_secs(60),
            ..SeatOptions::default()
        };
        let (mut host, convidado) = conectar_com(servidor, servidor, do_host, do_convidado).await;
        let leitor = host.pad_reader();
        convidado.send(COM_A);
        ate_o_host_ver(&host, COM_A).await;

        sleep(velho + Duration::from_millis(100)).await;

        assert_eq!(host.latest_pad(), None, "o controle parado seguiu valendo");
        assert_eq!(
            leitor.latest(),
            None,
            "no clone, o controle parado seguiu valendo"
        );
        assert_eq!(
            evento_em(Duration::from_millis(50), host.next_event()).await,
            None,
            "o assento ainda está aberto"
        );

        // A próxima mensagem aceita volta a valer.
        convidado.send(COM_B);
        ate_o_host_ver(&host, COM_B).await;
        assert_eq!(leitor.latest(), Some(COM_B));
        fechar_e_soltar(&mut host).await;
        drop(convidado);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn segurar_o_botao_continua_valendo() {
    with_fake_turn(HONEST, |servidor| async move {
        let do_host = SeatOptions {
            stale_after: Duration::from_millis(500),
            ..SeatOptions::default()
        };
        // O keepalive padrão (100 ms) leva o estado segurado de novo, com sequência nova.
        let (mut host, convidado) =
            conectar_com(servidor, servidor, do_host, SeatOptions::default()).await;
        let leitor = host.pad_reader();
        convidado.send(COM_A);
        ate_o_host_ver(&host, COM_A).await;

        let ate = Instant::now() + Duration::from_secs(2);
        while Instant::now() < ate {
            assert_eq!(
                host.latest_pad(),
                Some(COM_A),
                "o botão segurado envelheceu"
            );
            assert_eq!(leitor.latest(), Some(COM_A), "no clone, o botão envelheceu");
            sleep(Duration::from_millis(20)).await;
        }
        fechar_e_soltar(&mut host).await;
        drop(convidado);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn host_envia_vibracao_e_convidado_recebe_pelo_relay() {
    with_fake_turn(HONEST, |servidor| async move {
        let (mut host, convidado) = conectar_com(
            servidor,
            servidor,
            SeatOptions::default(),
            SeatOptions::default(),
        )
        .await;
        let rumble_reader = convidado.rumble_reader();

        let forte = RumbleState {
            strong: 52000,
            weak: 18000,
        };
        host.set_rumble(forte);
        let prazo = Instant::now() + Duration::from_secs(2);
        while convidado.latest_rumble() != Some(forte) {
            assert!(
                Instant::now() < prazo,
                "o convidado não recebeu a vibração: {:?}",
                convidado.latest_rumble()
            );
            sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(rumble_reader.latest(), Some(forte));

        let parado = RumbleState::default();
        host.set_rumble(parado);
        let prazo_zero = Instant::now() + Duration::from_secs(2);
        while convidado.latest_rumble() != Some(parado) {
            assert!(
                Instant::now() < prazo_zero,
                "o convidado não recebeu o fim da vibração: {:?}",
                convidado.latest_rumble()
            );
            sleep(Duration::from_millis(10)).await;
        }

        fechar_e_soltar(&mut host).await;
        drop(convidado);
    })
    .await;
}
