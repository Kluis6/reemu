//! O link QUIC da partida e o caminho do socket até ele: [`prepare`], [`connect`] e [`quic_link`].
//!
//! **Preparo** ([`prepare`]): gera o certificado da partida, sobe o runtime `tokio` do transporte
//! (uma thread de trabalho, só I/O e tempo), abre o socket da partida, dual-stack `[::]:0` com
//! `IPV6_V6ONLY` desligado (sem IPv6, `0.0.0.0:0`), e levanta os candidatos em até 2 s. Lista de
//! STUN vazia quer dizer sem STUN. Do preparo ao `connect` podem passar minutos (o código da
//! partida vai de mão em mão pelo chat), e nesse meio tempo uma task mantém o socket quente e é a
//! leitora única dele: manda um Binding ao primeiro servidor STUN e, com relay, ao servidor TURN,
//! na hora e depois a cada 15 s, e descarta as respostas, para os mapeamentos do NAT não expirarem
//! (sem o do servidor TURN, a alocação fica presa a um mapeamento morto); entrega à caixa de
//! entrada do cliente TURN o STUN que vem do servidor TURN; renova a alocação na metade do tempo
//! de vida; e descarta o resto.
//!
//! **Conexão** ([`connect`]): para a task quente e espera ela soltar o socket. A sonda escolhe o
//! caminho com o nonce derivado das duas impressões digitais ([`probe_nonce`]), esperando o outro
//! lado por até [`PEER_PATIENCE`], e o QUIC sobe por ele. Os papéis QUIC são fixos, o convidado
//! conecta e o host aceita: a sonda só escolhe um caminho que respondeu nos dois sentidos, então
//! nunca é preciso trocá-los. O host aceita assim que a sonda devolve; o convidado espera a
//! carência do host ([`PROBE_GRACE`]) antes de conectar, para o Initial dele chegar quando o QUIC
//! do host já é o leitor do socket. No caminho direto o QUIC fica com o próprio socket da partida,
//! e a alocação TURN, se havia, expira sozinha no servidor. Pelo relay, o QUIC usa o socket de
//! relay (`relay_socket.rs`) e uma task, dona única do cliente TURN, renova a alocação na metade do
//! tempo de vida e religa o canal logo depois da conexão e a cada 4 minutos (a permissão que a
//! ligação instala vive 5, e a da sonda pode ter um minuto ou mais).
//!
//! **Link** ([`quic_link`]): o [`Link`] do motor sobre a conexão. Os datagramas vão e vêm como
//! datagramas QUIC. O controle vai num stream bidirecional que o convidado abre e o host aceita (só
//! existe para o host depois que o convidado escreve a primeira mensagem; o `Hello` do motor sai
//! logo no começo dos dois lados), uma mensagem por quadro com o prefixo de tamanho do
//! [`quic::send_control`]. Mensagem acima de [`BLOB_THRESHOLD`] não vai inline: sai um quadro de
//! tamanho zero, a marca, e logo depois a mensagem como blob num stream unidirecional novo
//! ([`quic::send_blob`]). Quem recebe a marca lê o próximo blob ([`quic::recv_blob`]) antes do
//! quadro seguinte, então o controle chega na ordem em que saiu; o progresso do blob vai para o
//! `Receiver<(u64, u64)>` de transferências que o [`quic_link`] devolve junto do link. A mensagem
//! vazia também vai como marca e blob vazio, porque um quadro vazio é a marca. Mensagem acima de
//! [`MAX_CONTROL_BYTES`] não sai e vira [`LinkError::Oversize`].
//!
//! As duas pontas síncronas do [`Link`] viram assíncronas em duas threads: `netplay-quic-dgram`
//! manda os datagramas direto pela conexão e `netplay-quic-ctrl` passa o controle à task que
//! escreve no stream. As leituras são tasks do runtime.
//!
//! **Fim**: o `stop` do link espera as duas threads, dá ao controle que estava na fila até 500 ms
//! para sair e ser confirmado, fecha a conexão com código 0 e derruba o runtime sem esperar o pool
//! bloqueante (`shutdown_background`), e volta em pouco mais de meio segundo. Soltar o [`Link`] sem
//! o `stop` faz o mesmo fecho, uma vez só: o `stop` e o `Drop` passam pelo mesmo caminho. Do outro
//! lado, um fim limpo da conexão (código 0, ou o fim do stream de controle) e a inatividade de 15 s
//! do QUIC não são erro do link: as leituras param e seguram os canais abertos, e quem decide que o
//! par saiu ou sumiu é o motor (`Bye`, ou os 15 s de silêncio que dão `PeerLost`). Qualquer outra
//! queda vira um único [`LinkError::Io`].

use std::future::Future;
use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::{pin, Pin};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self as std_mpsc, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use bytes::Bytes;
use core_ipc::{PathKind, RelayCredentials};
use netplay::Role;
use netplay_link::{Link, LinkError, MAX_CONTROL_BYTES};
use quinn::{
    AsyncUdpSocket, Connection, ConnectionError, Endpoint, RecvStream, SendStream, VarInt,
};
use sha2::{Digest, Sha256};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;
use tokio::runtime::{Handle, Runtime};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::{interval_at, sleep_until, timeout, Instant, MissedTickBehavior};

use crate::candidates::{
    canonical, first_address, gather, send_address, Candidate, CandidateKind, Relay,
};
use crate::cert::{self, CertError, MatchCert};
use crate::probe::{probe, ProbeSpec, PROBE_BYTES, PROBE_GRACE};
use crate::quic::{self, QuicError, QuicPeer};
use crate::relay_socket::RelaySocket;
use crate::stun::{
    binding_request, is_stale_receive_error, new_transaction_id, Message, BINDING, RECV_BUFFER,
};
use crate::turn::{TurnClient, TurnError};

/// Quanto o [`connect`] espera o primeiro contato do outro lado na sonda.
pub const PEER_PATIENCE: Duration = Duration::from_secs(60);
/// Maior mensagem de controle que vai inline no stream; acima disso ela vai como blob.
pub const BLOB_THRESHOLD: usize = 64 * 1024;

/// Orçamento do levantamento de candidatos no preparo, resolução de nomes incluída.
const GATHER_BUDGET: Duration = Duration::from_secs(2);
/// Intervalo dos Binding que mantêm os mapeamentos do NAT entre o preparo e o `connect` (o
/// primeiro sai na hora); também é a espera antes de tentar de novo um `Refresh` ou uma religação
/// que falhou.
const KEEP_WARM_EVERY: Duration = Duration::from_secs(15);
/// Prazo do handshake QUIC depois da sonda.
const QUIC_HANDSHAKE_WITHIN: Duration = Duration::from_secs(10);
/// Quanto o fecho do link dá ao controle na fila para sair e ser confirmado.
const STOP_LINGER: Duration = Duration::from_millis(500);
/// Quanto o fecho do link espera o fecho da conexão sair antes de derrubar o runtime.
const CLOSE_FLUSH: Duration = Duration::from_millis(100);
/// Intervalo em que as threads da ponte olham o pedido de fim.
const BRIDGE_POLL: Duration = Duration::from_millis(20);
/// Intervalo da religação do canal no relay, depois da primeira, logo após a conexão: a
/// permissão que ela renova vive 5 minutos.
const REBIND_EVERY: Duration = Duration::from_secs(240);
/// Menor intervalo entre dois `Refresh`, para um tempo de vida curto não virar uma rajada.
const MIN_REFRESH: Duration = Duration::from_secs(1);
/// Prefixo do nonce da sonda (D209): muda junto com o formato das palavras.
const NONCE_DOMAIN: &[u8] = b"reemu-np1";

/// Falhas do preparo e da conexão.
#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    #[error("socket: {0}")]
    Io(#[from] io::Error),
    #[error("certificado: {0}")]
    Cert(#[from] CertError),
    #[error("quic: {0}")]
    Quic(#[from] QuicError),
    /// A sonda não achou caminho: o outro lado não apareceu, ou nenhum candidato respondeu.
    #[error("nenhum caminho até o outro jogador")]
    NoPath,
    #[error("o handshake QUIC não terminou em {0:?}")]
    HandshakeTimeout(Duration),
    #[error("relay: {0}")]
    Relay(String),
    #[error("runtime: {0}")]
    Runtime(String),
    #[error("conexão cancelada")]
    Cancelled,
}

/// O que o [`prepare`] deixa pronto para o [`connect`]: o certificado e os candidatos, que vão ao
/// outro jogador pelo código de conexão, e o socket da partida, guardado pela task quente.
pub struct Prepared {
    pub cert: MatchCert,
    pub candidates: Vec<Candidate>,
    runtime: BackgroundRuntime,
    warm: Warm,
}

/// A partida conectada: o link, o caminho, o RTT que a sonda mediu (é o que o pai mostra no
/// `PathSelected`), o RTT do QUIC depois do handshake (só para o log) e o progresso dos blobs de
/// controle recebidos (`(recebidos, total)`).
pub struct Connected {
    pub link: Link,
    pub path: PathKind,
    pub probe_rtt: Duration,
    pub rtt: Duration,
    pub transfers: Receiver<(u64, u64)>,
}

/// As opções do [`prepare`].
///
/// - `relay_only`: só o relay é publicado (a opção "nunca expor meu IP").
/// - `ipv4_only`: variável de teste do teste de campo (`REEMU_NETPLAY_NO_V6`): o socket nasce em
///   `0.0.0.0:0` e nenhum candidato IPv6 é publicado, como numa rede sem IPv6.
#[derive(Debug, Clone, Copy, Default)]
pub struct PrepareOptions {
    pub relay_only: bool,
    pub ipv4_only: bool,
}

/// Prepara a partida: certificado, runtime, socket e candidatos ([`gather`]), e a task quente que
/// guarda o socket até o [`connect`]. Bloqueia por até 2 s.
pub fn prepare(
    stun_servers: &[String],
    relay: Option<&RelayCredentials>,
    options: PrepareOptions,
) -> Result<Prepared, TransportError> {
    let cert = cert::generate()?;
    let runtime = BackgroundRuntime::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("netplay-transporte")
            .enable_io()
            .enable_time()
            .build()?,
    );
    let relay_only = options.relay_only;
    let socket = bind_match_socket(options.ipv4_only)?;
    let handle = runtime.handle().clone();
    let (socket, gathered) = handle.block_on(async {
        let socket = Arc::new(UdpSocket::from_std(socket)?);
        let gathered = gather(
            Arc::clone(&socket),
            stun_servers,
            relay,
            relay_only,
            GATHER_BUDGET,
        )
        .await;
        Ok::<_, io::Error>((socket, gathered))
    })?;
    log::info!(
        "netplay: socket da partida em {:?}, {} candidatos{}",
        socket.local_addr().ok(),
        gathered.candidates.len(),
        if gathered.relay.is_some() {
            ", com relay"
        } else {
            ""
        }
    );
    let (stop, stopped) = oneshot::channel();
    let task = handle.spawn(keep_warm(
        socket,
        stun_servers.first().cloned(),
        gathered.relay,
        KEEP_WARM_EVERY,
        stopped,
    ));
    Ok(Prepared {
        cert,
        candidates: gathered.candidates,
        runtime,
        warm: Warm { stop, task },
    })
}

/// Gatilho de cancelamento de uma conexão em andamento ([`connect_cancellable`]).
#[derive(Clone)]
pub struct CancelTrigger(tokio::sync::watch::Sender<bool>);

impl CancelTrigger {
    /// Cancela a sonda ou o handshake QUIC imediatamente.
    pub fn cancel(&self) {
        let _ = self.0.send(true);
    }
}

/// Observador de cancelamento entregue a [`connect_cancellable`].
#[derive(Clone)]
pub struct CancelWatch(tokio::sync::watch::Receiver<bool>);

impl CancelWatch {
    /// `true` se [`CancelTrigger::cancel`] já foi chamado.
    pub fn is_cancelled(&self) -> bool {
        *self.0.borrow()
    }
}

/// Cria um par `(gatilho, observador)` para cancelar [`connect_cancellable`].
pub fn cancel_pair() -> (CancelTrigger, CancelWatch) {
    let (tx, rx) = tokio::sync::watch::channel(false);
    (CancelTrigger(tx), CancelWatch(rx))
}

/// Conecta ao outro jogador: para a task quente, sonda os candidatos dos dois lados e sobe o QUIC
/// pelo caminho escolhido, pinado em `peer_fingerprint`. Bloqueia até o fim: até
/// [`PEER_PATIENCE`] esperando o outro lado aparecer, mais uns 4 s de sonda e até 10 s de
/// handshake. `session_id` só vai ao log. Sem caminho, [`TransportError::NoPath`]; o `Prepared`
/// é consumido em qualquer caso.
pub fn connect(
    prepared: Prepared,
    role: Role,
    peer_fingerprint: &str,
    peer: &[Candidate],
    session_id: &str,
) -> Result<Connected, TransportError> {
    let (_trigger, watch) = cancel_pair();
    connect_cancellable(prepared, role, peer_fingerprint, peer, session_id, watch)
}

/// Como [`connect`], mas interrompe a sonda, a espera de carência ou o handshake
/// QUIC assim que `cancel_watch` é acionado, devolvendo [`TransportError::Cancelled`].
pub fn connect_cancellable(
    prepared: Prepared,
    role: Role,
    peer_fingerprint: &str,
    peer: &[Candidate],
    session_id: &str,
    cancel_watch: CancelWatch,
) -> Result<Connected, TransportError> {
    let mut cancel = cancel_watch.0;
    if *cancel.borrow() {
        return Err(TransportError::Cancelled);
    }
    let Prepared {
        cert,
        candidates,
        runtime,
        warm,
    } = prepared;
    let peer_fingerprint = cert::normalize_fingerprint(peer_fingerprint)?;
    let nonce = probe_nonce(&cert.fingerprint, &peer_fingerprint);
    let handle = runtime.handle().clone();
    log::info!(
        "netplay: sessão {session_id} como {role:?}: sondando {} candidatos do outro jogador",
        peer.len()
    );
    let Warmed {
        socket,
        mut relay,
        refresh_at,
    } = handle.block_on(warm.finish())?;
    let spec = ProbeSpec {
        nonce,
        role,
        patience: PEER_PATIENCE,
    };
    let mut cancel_probe = cancel.clone();
    let selected = handle.block_on(async {
        tokio::select! {
            biased;
            _ = cancel_probe.wait_for(|&c| c) => Err(TransportError::Cancelled),
            res = probe(
                Arc::clone(&socket),
                spec,
                &candidates,
                peer,
                relay.as_mut(),
            ) => res.ok_or(TransportError::NoPath),
        }
    })?;
    log::info!(
        "netplay: sessão {session_id}: caminho {:?} até {}, RTT da sonda {:?}",
        selected.remote.kind,
        selected.remote.addr,
        selected.rtt
    );
    if role == Role::Guest {
        let mut cancel_grace = cancel.clone();
        let cancelled = handle.block_on(async {
            tokio::select! {
                biased;
                _ = cancel_grace.wait_for(|&c| c) => true,
                () = tokio::time::sleep(PROBE_GRACE) => false,
            }
        });
        if cancelled {
            return Err(TransportError::Cancelled);
        }
    }

    let handshake = Handshake {
        role,
        cert: &cert,
        remote: selected.remote.addr,
        peer_fingerprint: &peer_fingerprint,
    };
    let quic_peer = handle.block_on(async {
        let done = async {
            match (selected.remote.kind, relay) {
                (CandidateKind::Relay, Some(relay)) => {
                    let socket = over_relay(socket, relay, refresh_at, selected.remote.addr)?;
                    Ok(handshake.relayed(socket).await?)
                }
                (CandidateKind::Relay, None) => Err(TransportError::Relay(
                    "a sonda escolheu o relay sem alocação".into(),
                )),
                (CandidateKind::Direct6 | CandidateKind::Direct4, relay) => {
                    // O cliente TURN guarda uma referência ao socket: sai antes, e a alocação
                    // expira sozinha no servidor.
                    drop(relay);
                    let socket = Arc::try_unwrap(socket)
                        .map_err(|_| {
                            TransportError::Runtime(
                                "o socket da partida ainda tem outro dono".into(),
                            )
                        })?
                        .into_std()?;
                    Ok(handshake.direct(socket).await?)
                }
            }
        };
        tokio::select! {
            biased;
            _ = cancel.wait_for(|&c| c) => Err(TransportError::Cancelled),
            res = timeout(QUIC_HANDSHAKE_WITHIN, done) => {
                res.unwrap_or(Err(TransportError::HandshakeTimeout(QUIC_HANDSHAKE_WITHIN)))
            }
        }
    })?;
    let rtt = quic_peer.conn.rtt();
    let path = match selected.remote.kind {
        CandidateKind::Direct6 => PathKind::Direct6,
        CandidateKind::Direct4 => PathKind::Direct4,
        CandidateKind::Relay => PathKind::Relay,
    };
    log::info!("netplay: sessão {session_id}: QUIC conectado por {path:?}, RTT {rtt:?}");
    let (link, transfers) = link_over(quic_peer, role, runtime)?;
    Ok(Connected {
        link,
        path,
        probe_rtt: selected.rtt,
        rtt,
        transfers,
    })
}

/// O nonce da sonda (D209): os 16 primeiros bytes do SHA-256 de `reemu-np1`, da menor impressão
/// digital e da maior, em hex minúsculo. Os dois lados chegam ao mesmo nonce sem combinar nada além
/// do código de conexão. As impressões entram sem espaço nas pontas e em minúsculas.
pub fn probe_nonce(a: &str, b: &str) -> [u8; PROBE_BYTES] {
    let (a, b) = (a.trim().to_ascii_lowercase(), b.trim().to_ascii_lowercase());
    let (menor, maior) = if a <= b { (a, b) } else { (b, a) };
    let digest = Sha256::new()
        .chain_update(NONCE_DOMAIN)
        .chain_update(menor.as_bytes())
        .chain_update(maior.as_bytes())
        .finalize();
    let mut nonce = [0u8; PROBE_BYTES];
    nonce.copy_from_slice(&digest[..PROBE_BYTES]);
    nonce
}

/// O [`Link`] da partida sobre a conexão `peer`, e o progresso dos blobs de controle recebidos.
/// `role` decide quem abre o stream de controle (o convidado). O link fica com `runtime`, que
/// carrega a conexão e cai no `stop`.
pub fn quic_link(
    peer: QuicPeer,
    role: Role,
    runtime: Runtime,
) -> Result<(Link, Receiver<(u64, u64)>), TransportError> {
    link_over(peer, role, BackgroundRuntime::new(runtime))
}

/// O runtime do transporte, que ao cair nunca espera o pool bloqueante: uma resolução de nome
/// presa (`lookup_host`) não segura o filho.
struct BackgroundRuntime {
    handle: Handle,
    /// `None` só dentro do `drop`.
    runtime: Option<Runtime>,
}

impl BackgroundRuntime {
    fn new(runtime: Runtime) -> Self {
        Self {
            handle: runtime.handle().clone(),
            runtime: Some(runtime),
        }
    }

    fn handle(&self) -> &Handle {
        &self.handle
    }
}

impl Drop for BackgroundRuntime {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

/// O socket da partida: dual-stack `[::]:0` com `IPV6_V6ONLY` desligado ou, sem IPv6 (ou com
/// `ipv4_only`), `0.0.0.0:0`; não bloqueante.
fn bind_match_socket(ipv4_only: bool) -> io::Result<std::net::UdpSocket> {
    let ipv4 = || -> io::Result<std::net::UdpSocket> {
        let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        socket.set_nonblocking(true)?;
        Ok(socket)
    };
    if ipv4_only {
        return ipv4();
    }
    let dual_stack = || -> io::Result<std::net::UdpSocket> {
        let socket = Socket::new(Domain::IPV6, Type::DGRAM, Some(Protocol::UDP))?;
        socket.set_only_v6(false)?;
        socket.bind(&SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)).into())?;
        socket.set_nonblocking(true)?;
        Ok(socket.into())
    };
    dual_stack().or_else(|erro| {
        log::info!("netplay: sem socket IPv6 ({erro}); a partida fica no IPv4");
        ipv4()
    })
}

/// A task quente do preparo e o pedido de parada dela.
struct Warm {
    stop: oneshot::Sender<()>,
    task: JoinHandle<Warmed>,
}

impl Warm {
    /// Para a task e espera ela devolver o socket, já sem leitor.
    async fn finish(self) -> Result<Warmed, TransportError> {
        let _ = self.stop.send(());
        self.task
            .await
            .map_err(|erro| TransportError::Runtime(erro.to_string()))
    }
}

/// O que a task quente devolve: o socket, o relay e quando renovar a alocação.
struct Warmed {
    socket: Arc<UdpSocket>,
    relay: Option<Relay>,
    refresh_at: Instant,
}

/// A renovação em andamento, dona do cliente TURN até terminar.
type Refreshing = Pin<Box<dyn Future<Output = (TurnClient, Result<Duration, TurnError>)> + Send>>;

/// A task quente do preparo, leitora única do socket até `stop` (um envio ou o `Sender` caído):
/// um Binding ao servidor `stun` (`host:porta`, resolvido uma vez) e, com `relay`, ao servidor
/// TURN, cada um assim que o endereço é conhecido e depois a cada `every`, com as respostas
/// descartadas; o STUN do servidor TURN, menos as respostas de Binding, vai para a caixa de entrada
/// do cliente; a alocação é renovada na metade do tempo de vida (falhou, de novo em `every`); o
/// resto é descartado. Um `Refresh` em andamento termina antes de a task devolver o socket.
async fn keep_warm(
    socket: Arc<UdpSocket>,
    stun: Option<String>,
    relay: Option<Relay>,
    every: Duration,
    mut stop: oneshot::Receiver<()>,
) -> Warmed {
    let local = socket.local_addr().ok();
    let (mut client, route) = match relay {
        Some(relay) => {
            let (client, route) = Route::split(relay);
            (Some(client), Some(route))
        }
        None => (None, None),
    };
    let mut refresh_at = Instant::now() + route.as_ref().map_or(every, |r| half(r.lifetime));
    let mut refreshing: Option<Refreshing> = None;
    let mut resolve = pin!(resolve_stun(stun, local));
    let mut resolved = false;
    let mut target = None;
    // O servidor TURN como o socket o alcança: o mapeamento até ele é o da alocação.
    let turn = route.as_ref().map(|route| route.server);
    if let Some(turn) = turn {
        send_binding(&socket, turn).await;
    }
    let mut ticks = interval_at(Instant::now() + every, every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut stopping = false;
    let mut reading = true;
    let mut buf = [0u8; RECV_BUFFER];
    while !(stopping && refreshing.is_none()) {
        tokio::select! {
            _ = &mut stop, if !stopping => stopping = true,
            found = &mut resolve, if !resolved => {
                resolved = true;
                target = found;
                if let Some(target) = target {
                    send_binding(&socket, target).await;
                }
            }
            _ = ticks.tick(), if !stopping => {
                for alvo in target.into_iter().chain(turn) {
                    send_binding(&socket, alvo).await;
                }
            }
            () = sleep_until(refresh_at), if client.is_some() && !stopping => {
                if let Some(mut owned) = client.take() {
                    refreshing = Some(Box::pin(async move {
                        let result = owned.refresh().await;
                        (owned, result)
                    }));
                }
            }
            (owned, result) = finish(&mut refreshing) => {
                refreshing = None;
                client = Some(owned);
                refresh_at = Instant::now() + match result {
                    Ok(granted) => half(granted),
                    Err(erro) => {
                        log::warn!("netplay: renovação da alocação TURN falhou: {erro}");
                        every
                    }
                };
            }
            received = socket.recv_from(&mut buf), if reading => match received {
                Ok((n, origin)) => {
                    let bytes = &buf[..n];
                    if let Some(route) = &route {
                        if canonical(origin) == route.origin
                            && TurnClient::is_stun(bytes)
                            && !is_binding(bytes)
                        {
                            let _ = route.inbox.try_send(bytes.to_vec());
                        }
                    }
                }
                Err(erro) if is_stale_receive_error(&erro) => {}
                Err(erro) => {
                    log::debug!("netplay: o socket da partida parou de receber: {erro}");
                    reading = false;
                }
            },
        }
    }
    let relay = client.zip(route).map(|(client, route)| route.join(client));
    Warmed {
        socket,
        relay,
        refresh_at,
    }
}

/// O [`Relay`] sem o cliente, que vai e volta da renovação.
struct Route {
    inbox: mpsc::Sender<Vec<u8>>,
    server: SocketAddr,
    relayed: SocketAddr,
    lifetime: Duration,
    /// `server` canônico, para comparar origens.
    origin: SocketAddr,
}

impl Route {
    fn split(relay: Relay) -> (TurnClient, Self) {
        let Relay {
            client,
            inbox,
            server,
            relayed,
            lifetime,
        } = relay;
        let route = Self {
            inbox,
            server,
            relayed,
            lifetime,
            origin: canonical(server),
        };
        (client, route)
    }

    fn join(self, client: TurnClient) -> Relay {
        Relay {
            client,
            inbox: self.inbox,
            server: self.server,
            relayed: self.relayed,
            lifetime: self.lifetime,
        }
    }
}

/// A renovação em andamento, ou nunca.
async fn finish(refreshing: &mut Option<Refreshing>) -> (TurnClient, Result<Duration, TurnError>) {
    match refreshing {
        Some(refresh) => refresh.as_mut().await,
        None => std::future::pending().await,
    }
}

/// O endereço do servidor STUN `name` como o socket `local` o alcança, ou `None`.
async fn resolve_stun(name: Option<String>, local: Option<SocketAddr>) -> Option<SocketAddr> {
    let found = first_address(name?).await;
    if found.is_none() {
        log::debug!("netplay: o servidor STUN do socket quente não resolveu");
    }
    send_address(local?, found?)
}

async fn send_binding(socket: &UdpSocket, target: SocketAddr) {
    let Ok(txid) = new_transaction_id() else {
        return;
    };
    if let Err(erro) = socket.send_to(&binding_request(txid), target).await {
        log::debug!("netplay: Binding do socket quente para {target}: {erro}");
    }
}

fn is_binding(bytes: &[u8]) -> bool {
    Message::parse(bytes).is_ok_and(|message| message.method == BINDING)
}

/// Metade do tempo de vida concedido, nunca menos de [`MIN_REFRESH`].
fn half(lifetime: Duration) -> Duration {
    (lifetime / 2).max(MIN_REFRESH)
}

/// O socket de relay até o relay `peer` do outro jogador, e a task que fica com o cliente TURN.
/// Chamado dentro do runtime.
fn over_relay(
    socket: Arc<UdpSocket>,
    relay: Relay,
    refresh_at: Instant,
    peer: SocketAddr,
) -> Result<Arc<dyn AsyncUdpSocket>, TransportError> {
    let Relay {
        client,
        inbox,
        server,
        ..
    } = relay;
    let channel = client.channel().ok_or_else(|| {
        TransportError::Relay("o canal até o outro jogador não foi ligado".into())
    })?;
    let relay_socket = RelaySocket::new(socket, server, inbox, channel, peer)?;
    tokio::spawn(keep_allocation(client, peer, refresh_at));
    Ok(Arc::new(relay_socket))
}

/// Dona única do cliente TURN durante a partida pelo relay: renova a alocação na metade do tempo
/// de vida e religa o canal a `peer` na hora e depois a cada [`REBIND_EVERY`], o que renova a
/// permissão (a sonda ligou o canal no começo dela, que pode ter sido um minuto antes); uma falha
/// tenta de novo em [`KEEP_WARM_EVERY`]. As respostas chegam pela caixa de entrada, que o socket
/// de relay alimenta. Cai com o runtime.
async fn keep_allocation(mut client: TurnClient, peer: SocketAddr, mut refresh_at: Instant) {
    let mut rebind_at = Instant::now();
    loop {
        if refresh_at <= rebind_at {
            sleep_until(refresh_at).await;
            refresh_at = Instant::now()
                + match client.refresh().await {
                    Ok(granted) => half(granted),
                    Err(erro) => {
                        log::warn!("netplay: renovação da alocação TURN falhou: {erro}");
                        KEEP_WARM_EVERY
                    }
                };
        } else {
            sleep_until(rebind_at).await;
            rebind_at = Instant::now()
                + match client.channel_bind(peer).await {
                    Ok(_) => REBIND_EVERY,
                    Err(erro) => {
                        log::warn!("netplay: religação do canal no relay falhou: {erro}");
                        KEEP_WARM_EVERY
                    }
                };
        }
    }
}

/// O handshake QUIC depois da sonda: o convidado conecta, o host aceita.
struct Handshake<'a> {
    role: Role,
    cert: &'a MatchCert,
    remote: SocketAddr,
    peer_fingerprint: &'a str,
}

impl Handshake<'_> {
    async fn direct(&self, socket: std::net::UdpSocket) -> Result<QuicPeer, QuicError> {
        match self.role {
            Role::Host => quic::accept(socket, self.cert, self.remote).await,
            Role::Guest => quic::connect(socket, self.remote, self.peer_fingerprint).await,
        }
    }

    async fn relayed(&self, socket: Arc<dyn AsyncUdpSocket>) -> Result<QuicPeer, QuicError> {
        match self.role {
            Role::Host => quic::accept_abstract(socket, self.cert, self.remote).await,
            Role::Guest => quic::connect_abstract(socket, self.remote, self.peer_fingerprint).await,
        }
    }
}

/// Monta o [`Link`]: as tasks de leitura e escrita no runtime, as duas threads da ponte e o
/// `stop`, que fica com o runtime.
fn link_over(
    peer: QuicPeer,
    role: Role,
    runtime: BackgroundRuntime,
) -> Result<(Link, Receiver<(u64, u64)>), TransportError> {
    let QuicPeer { conn, endpoint } = peer;
    let (dgram_tx, dgram_out) = std_mpsc::channel::<Vec<u8>>();
    let (dgram_in, dgram_rx) = std_mpsc::channel();
    let (ctrl_tx, ctrl_out) = std_mpsc::channel::<Vec<u8>>();
    let (ctrl_in, ctrl_rx) = std_mpsc::channel();
    let (errors_tx, errors) = std_mpsc::channel();
    let (transfers_tx, transfers) = std_mpsc::channel();
    let (written_tx, written) = std_mpsc::channel::<()>();
    let (to_writer, writer_rx) = mpsc::unbounded_channel();
    let reporter = Reporter {
        errors: errors_tx.clone(),
        reported: Arc::new(AtomicBool::new(false)),
        conn: conn.clone(),
    };

    let handle = runtime.handle();
    handle.spawn(read_datagrams(conn.clone(), dgram_in, reporter.clone()));
    handle.spawn(control(
        conn.clone(),
        role,
        ControlEnds {
            ctrl_in,
            transfers: transfers_tx,
            to_send: writer_rx,
            written: written_tx,
            reporter,
        },
    ));

    let closing = Arc::new(AtomicBool::new(false));
    let dgram_thread = {
        let (conn, closing) = (conn.clone(), Arc::clone(&closing));
        thread::Builder::new()
            .name("netplay-quic-dgram".into())
            .spawn(move || send_datagrams(&conn, &dgram_out, &closing))?
    };
    let ctrl_thread = {
        let closing = Arc::clone(&closing);
        thread::Builder::new()
            .name("netplay-quic-ctrl".into())
            .spawn(move || forward_control(&ctrl_out, &to_writer, &errors_tx, &closing))
    };
    let ctrl_thread = match ctrl_thread {
        Ok(thread) => thread,
        Err(erro) => {
            closing.store(true, Ordering::Release);
            let _ = dgram_thread.join();
            return Err(erro.into());
        }
    };

    let mut closer = Closer {
        closing,
        threads: vec![dgram_thread, ctrl_thread],
        written,
        conn,
        endpoint,
        runtime: Some(runtime),
    };
    let link = Link {
        dgram_tx,
        dgram_rx,
        ctrl_tx,
        ctrl_rx,
        errors,
        stop: Box::new(move || closer.close()),
    };
    Ok((link, transfers))
}

/// O que o `stop` do link guarda. O fecho roda no `stop` e, se o link cai sem ele (um `?` no
/// filho), no `Drop`; o primeiro que rodar fecha, o segundo não faz nada.
struct Closer {
    closing: Arc<AtomicBool>,
    threads: Vec<thread::JoinHandle<()>>,
    written: Receiver<()>,
    conn: Connection,
    endpoint: Endpoint,
    /// `None` depois do fecho.
    runtime: Option<BackgroundRuntime>,
}

impl Closer {
    /// Espera as threads da ponte, dá ao controle na fila até [`STOP_LINGER`], fecha a conexão
    /// com código 0, espera o fecho sair por até [`CLOSE_FLUSH`] e derruba o runtime.
    fn close(&mut self) {
        let Some(runtime) = self.runtime.take() else {
            return;
        };
        let deadline = std::time::Instant::now() + STOP_LINGER;
        self.closing.store(true, Ordering::Release);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
        // O escritor solta o `written` quando o par confirmou todo o controle, ou quando desiste.
        let _ = self
            .written
            .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()));
        self.conn.close(VarInt::from_u32(0), b"");
        // `block_on` não roda dentro de outro runtime: ali o fecho sai sem a espera.
        if Handle::try_current().is_err() {
            let endpoint = &self.endpoint;
            let _ = runtime
                .handle()
                .block_on(async { timeout(CLOSE_FLUSH, endpoint.wait_idle()).await });
        }
        drop(runtime);
    }
}

impl Drop for Closer {
    fn drop(&mut self) {
        self.close();
    }
}

/// Thread `netplay-quic-dgram`: cada datagrama do motor vai direto pela conexão. Sem garantia de
/// entrega, uma falha de envio só some.
fn send_datagrams(conn: &Connection, out: &Receiver<Vec<u8>>, closing: &AtomicBool) {
    while !closing.load(Ordering::Acquire) {
        match out.recv_timeout(BRIDGE_POLL) {
            Ok(bytes) => {
                if let Err(erro) = conn.send_datagram(Bytes::from(bytes)) {
                    log::trace!("netplay: datagrama não saiu: {erro}");
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Thread `netplay-quic-ctrl`: o controle do motor vai à task que escreve no stream; acima de
/// [`MAX_CONTROL_BYTES`] não sai e vira [`LinkError::Oversize`]. No fim, passa o que ainda estava
/// na fila e solta a ponta da task, que fecha o stream.
fn forward_control(
    out: &Receiver<Vec<u8>>,
    to_writer: &mpsc::UnboundedSender<Vec<u8>>,
    errors: &Sender<LinkError>,
    closing: &AtomicBool,
) {
    let forward = |message: Vec<u8>| {
        if message.len() > MAX_CONTROL_BYTES {
            let _ = errors.send(LinkError::Oversize(message.len()));
        } else if to_writer.send(message).is_err() {
            log::debug!("netplay: controle descartado, o stream de controle já caiu");
        }
    };
    while !closing.load(Ordering::Acquire) {
        match out.recv_timeout(BRIDGE_POLL) {
            Ok(message) => forward(message),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
    out.try_iter().for_each(forward);
}

/// Quem avisa o motor de uma queda da conexão, uma vez só por link.
#[derive(Clone)]
struct Reporter {
    errors: Sender<LinkError>,
    reported: Arc<AtomicBool>,
    conn: Connection,
}

impl Reporter {
    /// A conexão acabou por `reason`: o fim limpo e a inatividade só vão ao log.
    fn lost(&self, what: &str, reason: &ConnectionError) {
        if is_clean_end(reason) {
            log::debug!("netplay: {what}: a conexão acabou ({reason})");
        } else {
            self.report(what, &reason.to_string());
        }
    }

    /// Falha de stream: se a conexão acabou, vale o motivo dela; senão, é erro.
    fn quic(&self, what: &str, erro: &QuicError) {
        match self.conn.close_reason() {
            Some(reason) => self.lost(what, &reason),
            None => self.report(what, &erro.to_string()),
        }
    }

    fn report(&self, what: &str, detail: &str) {
        if self.reported.swap(true, Ordering::AcqRel) {
            log::debug!("netplay: {what}: {detail} (o link já avisou uma queda)");
            return;
        }
        log::warn!("netplay: {what}: {detail}");
        let _ = self
            .errors
            .send(LinkError::Io(io::Error::other(format!("{what}: {detail}"))));
    }
}

/// O fim que não é erro do link: o fecho com código 0 de um dos lados, ou os 15 s sem nada do
/// outro (o motor conta o mesmo silêncio e encerra com `PeerLost`).
fn is_clean_end(reason: &ConnectionError) -> bool {
    match reason {
        ConnectionError::TimedOut | ConnectionError::LocallyClosed => true,
        ConnectionError::ApplicationClosed(close) => close.error_code == VarInt::from_u32(0),
        _ => false,
    }
}

/// Segura `held` (os `Sender` dos canais de entrada) até o runtime cair: com os canais abertos, o
/// motor não toma o fim da leitura por queda do link.
async fn park<T>(held: T) {
    std::future::pending::<()>().await;
    drop(held);
}

/// Task de leitura dos datagramas.
async fn read_datagrams(conn: Connection, dgram_in: Sender<Vec<u8>>, reporter: Reporter) {
    loop {
        match conn.read_datagram().await {
            Ok(bytes) => {
                if dgram_in.send(bytes.to_vec()).is_err() {
                    return;
                }
            }
            Err(reason) => {
                reporter.lost("datagramas", &reason);
                break;
            }
        }
    }
    park(dgram_in).await;
}

/// As pontas da task de controle.
struct ControlEnds {
    ctrl_in: Sender<Vec<u8>>,
    transfers: Sender<(u64, u64)>,
    to_send: mpsc::UnboundedReceiver<Vec<u8>>,
    /// Solto quando o escritor acaba: o `stop` espera por isso.
    written: Sender<()>,
    reporter: Reporter,
}

/// Task de controle: abre (convidado) ou aceita (host) o stream bidirecional, põe a leitura numa
/// task própria e escreve.
async fn control(conn: Connection, role: Role, ends: ControlEnds) {
    let ControlEnds {
        ctrl_in,
        transfers,
        to_send,
        written,
        reporter,
    } = ends;
    let stream = match role {
        Role::Guest => conn.open_bi().await,
        Role::Host => conn.accept_bi().await,
    };
    let (send, recv) = match stream {
        Ok(stream) => stream,
        Err(reason) => {
            reporter.lost("stream de controle", &reason);
            drop(written);
            return park((ctrl_in, transfers)).await;
        }
    };
    tokio::spawn(read_control(
        conn.clone(),
        recv,
        ctrl_in,
        transfers,
        reporter.clone(),
    ));
    write_control(&conn, send, to_send, &reporter).await;
    drop(written);
}

/// Escreve o controle na ordem em que chega; o vazio e o acima de [`BLOB_THRESHOLD`] vão como
/// marca e blob. Quando a ponta da thread cai (o `stop`), fecha o stream e espera o par confirmar
/// tudo o que foi escrito.
async fn write_control(
    conn: &Connection,
    mut send: SendStream,
    mut to_send: mpsc::UnboundedReceiver<Vec<u8>>,
    reporter: &Reporter,
) {
    while let Some(message) = to_send.recv().await {
        let sent = if message.is_empty() || message.len() > BLOB_THRESHOLD {
            match quic::send_control(&mut send, &[]).await {
                Ok(()) => quic::send_blob(conn, &message).await,
                Err(erro) => Err(erro),
            }
        } else {
            quic::send_control(&mut send, &message).await
        };
        if let Err(erro) = sent {
            reporter.quic("envio de controle", &erro);
            return;
        }
    }
    if send.finish().is_ok() {
        let _ = send.stopped().await;
    }
}

/// Lê o controle: um quadro vazio é a marca, e a mensagem é o próximo blob, com o progresso em
/// `transfers`. O fim do stream pelo par é limpo; depois de qualquer fim, segura os canais.
async fn read_control(
    conn: Connection,
    mut recv: RecvStream,
    ctrl_in: Sender<Vec<u8>>,
    transfers: Sender<(u64, u64)>,
    reporter: Reporter,
) {
    loop {
        let frame = match quic::recv_control(&mut recv).await {
            Ok(frame) => frame,
            Err(QuicError::Closed) => {
                log::debug!("netplay: o outro jogador fechou o controle");
                break;
            }
            Err(erro) => {
                reporter.quic("recepção de controle", &erro);
                break;
            }
        };
        let message = if frame.is_empty() {
            match receive_blob(&conn, &transfers).await {
                Ok(blob) => blob,
                Err(erro) => {
                    reporter.quic("blob de controle", &erro);
                    break;
                }
            }
        } else {
            frame
        };
        if ctrl_in.send(message).is_err() {
            return;
        }
    }
    park((ctrl_in, transfers)).await;
}

/// O blob que segue a marca, com o progresso em `transfers`. O tamanho declarado acima de
/// [`MAX_CONTROL_BYTES`] é recusado antes de ler o corpo, como no controle inline.
async fn receive_blob(
    conn: &Connection,
    transfers: &Sender<(u64, u64)>,
) -> Result<Vec<u8>, QuicError> {
    quic::recv_blob(conn, MAX_CONTROL_BYTES as u64, |received, total| {
        let _ = transfers.send((received, total));
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_nonce_is_symmetric_and_depends_on_both_fingerprints() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let c = "c".repeat(64);
        assert_eq!(probe_nonce(&a, &b), probe_nonce(&b, &a));
        assert_ne!(probe_nonce(&a, &b), probe_nonce(&a, &c));
        assert_ne!(probe_nonce(&a, &b), probe_nonce(&c, &b));
        // O código de conexão pode trazer maiúsculas e espaço nas pontas.
        let b_digitado = format!("  {}\n", b.to_ascii_uppercase());
        assert_eq!(probe_nonce(&a, &b), probe_nonce(&b_digitado, &a));

        let mut esperado = Sha256::new();
        esperado.update(b"reemu-np1");
        esperado.update(a.as_bytes());
        esperado.update(b.as_bytes());
        assert_eq!(probe_nonce(&b, &a)[..], esperado.finalize()[..16]);
    }

    #[test]
    fn clean_ends_are_timeout_and_code_zero() {
        let fecho = |codigo: u32| {
            ConnectionError::ApplicationClosed(quinn::ApplicationClose {
                error_code: VarInt::from_u32(codigo),
                reason: Bytes::new(),
            })
        };
        assert!(is_clean_end(&ConnectionError::TimedOut));
        assert!(is_clean_end(&ConnectionError::LocallyClosed));
        assert!(is_clean_end(&fecho(0)));
        assert!(!is_clean_end(&fecho(1)));
        assert!(!is_clean_end(&ConnectionError::Reset));
        assert!(!is_clean_end(&ConnectionError::VersionMismatch));
    }

    #[test]
    fn half_lifetime_has_a_floor() {
        assert_eq!(half(Duration::from_secs(600)), Duration::from_secs(300));
        assert_eq!(half(Duration::from_millis(10)), MIN_REFRESH);
    }

    /// A task quente manda um Binding ao servidor STUN a cada intervalo e, parada, devolve o
    /// socket sem guardar outra referência a ele.
    #[tokio::test]
    async fn keep_warm_sends_bindings_and_hands_the_socket_back() {
        let servidor = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let nome = servidor.local_addr().unwrap().to_string();
        let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let proprio = socket.local_addr().unwrap();
        let (parar, parado) = oneshot::channel();
        let intervalo = Duration::from_millis(200);
        let inicio = Instant::now();
        let tarefa = tokio::spawn(keep_warm(
            Arc::clone(&socket),
            Some(nome),
            None,
            intervalo,
            parado,
        ));

        let mut buf = [0u8; RECV_BUFFER];
        let mut chegadas = Vec::new();
        for _ in 0..3 {
            let (n, origem) = timeout(Duration::from_secs(2), servidor.recv_from(&mut buf))
                .await
                .expect("o Binding não chegou")
                .unwrap();
            chegadas.push(inicio.elapsed());
            assert_eq!(origem, proprio);
            let mensagem = Message::parse(&buf[..n]).unwrap();
            assert_eq!(mensagem.method, BINDING);
        }
        // O primeiro sai assim que o nome resolve; os seguintes, a cada intervalo.
        assert!(chegadas[0] < intervalo, "{chegadas:?}");
        assert!(chegadas[2] >= intervalo * 2, "{chegadas:?}");

        parar.send(()).unwrap();
        let devolvido = timeout(Duration::from_secs(2), tarefa)
            .await
            .expect("a task não parou")
            .unwrap();
        assert!(devolvido.relay.is_none());
        drop(socket);
        assert_eq!(Arc::strong_count(&devolvido.socket), 1);
    }
}
