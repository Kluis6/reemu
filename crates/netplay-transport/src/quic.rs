//! QUIC da partida sobre o socket dela, com o certificado do servidor pinado pela impressão digital.
//!
//! O convidado conecta e o host aceita, sempre (ver `link`: não há troca de papéis). Não há
//! certificado de cliente: o cliente confere a impressão do servidor, o servidor aceita só a
//! conexão vinda do endereço que a sonda escolheu, e o `Hello` da sessão fecha a identidade pelo
//! `session_id`. Keep-alive de 1 s e inatividade de 15 s, iguais nos dois lados.
//!
//! O input vai em datagramas. As mensagens de controle vão num stream bidirecional, cada uma com um
//! prefixo `u32` little-endian de tamanho e teto de 64 MiB. Os blobs (estado do frame 0 e de
//! ressinc) vão cada um num stream unidirecional, com um prefixo `u64` little-endian de tamanho e
//! teto de 256 MiB, ou o teto menor que quem recebe pedir (o link pede o do controle). Os tetos
//! são conferidos antes de qualquer alocação guiada pelo tamanho que o outro lado declarou.
//!
//! As variantes `_abstract` recebem o socket já embrulhado num `AsyncUdpSocket` (o caminho pelo
//! relay) e montam o endpoint pelo mesmo construtor das concretas.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::{
    AsyncUdpSocket, Endpoint, EndpointConfig, IdleTimeout, Runtime, TokioRuntime, TransportConfig,
    TransportErrorCode,
};

use crate::cert::{self, CertError, MatchCert};

/// Intervalo de keep-alive: sem tráfego por 1 s, o QUIC manda um PING.
pub const KEEP_ALIVE: Duration = Duration::from_secs(1);
/// Inatividade que encerra a conexão.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(15);
/// Nome do servidor no handshake; o verificador não o confere, a identidade é a impressão.
pub const SERVER_NAME: &str = "reemu-netplay";
/// Teto de uma mensagem de controle.
pub const MAX_CONTROL_BYTES: usize = 64 * 1024 * 1024;
/// Teto de um blob.
pub const MAX_BLOB_BYTES: u64 = 256 * 1024 * 1024;

/// Pedaço lido por vez de um blob; cada pedaço gera uma chamada de progresso.
const BLOB_CHUNK: usize = 64 * 1024;
/// RFC 9000, seção 20.1: CRYPTO_ERROR, o alerta TLS somado a 0x100.
const CRYPTO_ERROR: std::ops::Range<u64> = 0x100..0x200;

/// A conexão da partida e o endpoint que a carrega.
#[derive(Debug)]
pub struct QuicPeer {
    pub conn: quinn::Connection,
    pub endpoint: quinn::Endpoint,
}

/// Falhas do QUIC da partida.
#[derive(Debug, thiserror::Error)]
pub enum QuicError {
    /// Handshake TLS recusado (impressão errada, por exemplo) ou config TLS inválida.
    #[error("tls: {0}")]
    Tls(String),
    #[error("conexão: {0}")]
    Connection(String),
    #[error("mensagem de {0} bytes passa do teto")]
    Oversize(u64),
    /// O stream terminou antes do esperado, ou o endpoint fechou.
    #[error("stream fechado")]
    Closed,
    #[error("io: {0}")]
    Io(String),
}

impl From<quinn::ConnectionError> for QuicError {
    fn from(erro: quinn::ConnectionError) -> Self {
        let tls = match &erro {
            quinn::ConnectionError::TransportError(transport) => is_crypto_error(transport.code),
            quinn::ConnectionError::ConnectionClosed(close) => is_crypto_error(close.error_code),
            _ => false,
        };
        if tls {
            QuicError::Tls(erro.to_string())
        } else {
            QuicError::Connection(erro.to_string())
        }
    }
}

impl From<quinn::ConnectError> for QuicError {
    fn from(erro: quinn::ConnectError) -> Self {
        QuicError::Connection(erro.to_string())
    }
}

impl From<quinn::ReadError> for QuicError {
    fn from(erro: quinn::ReadError) -> Self {
        match erro {
            quinn::ReadError::ConnectionLost(perda) => perda.into(),
            quinn::ReadError::Reset(_) | quinn::ReadError::ClosedStream => QuicError::Closed,
            quinn::ReadError::IllegalOrderedRead | quinn::ReadError::ZeroRttRejected => {
                QuicError::Connection(erro.to_string())
            }
        }
    }
}

impl From<quinn::ReadExactError> for QuicError {
    fn from(erro: quinn::ReadExactError) -> Self {
        match erro {
            quinn::ReadExactError::FinishedEarly(_) => QuicError::Closed,
            quinn::ReadExactError::ReadError(leitura) => leitura.into(),
        }
    }
}

impl From<quinn::WriteError> for QuicError {
    fn from(erro: quinn::WriteError) -> Self {
        match erro {
            quinn::WriteError::ConnectionLost(perda) => perda.into(),
            quinn::WriteError::Stopped(_) | quinn::WriteError::ClosedStream => QuicError::Closed,
            quinn::WriteError::ZeroRttRejected => QuicError::Connection(erro.to_string()),
        }
    }
}

impl From<quinn::ClosedStream> for QuicError {
    fn from(_: quinn::ClosedStream) -> Self {
        QuicError::Closed
    }
}

impl From<CertError> for QuicError {
    fn from(erro: CertError) -> Self {
        match erro {
            // O motivo vai sem o "tls: " do `CertError`, que o `QuicError::Tls` já põe.
            CertError::Tls(motivo) => QuicError::Tls(motivo),
            outro => QuicError::Tls(outro.to_string()),
        }
    }
}

impl From<std::io::Error> for QuicError {
    fn from(erro: std::io::Error) -> Self {
        QuicError::Io(erro.to_string())
    }
}

/// Conecta ao servidor em `peer` e aceita só o certificado com `peer_fingerprint`.
///
/// O cliente não apresenta certificado: o `Hello` da sessão fecha a identidade dele.
pub async fn connect(
    socket: std::net::UdpSocket,
    peer: SocketAddr,
    peer_fingerprint: &str,
) -> Result<QuicPeer, QuicError> {
    connect_abstract(wrap(socket)?, peer, peer_fingerprint).await
}

/// Espera a conexão vinda de `from` e apresenta o certificado da partida. Tentativas de outros
/// endereços são recusadas; um handshake de `from` que falha é descartado e a espera continua.
/// Não há prazo interno: quem chama envolve em `tokio::time::timeout`.
pub async fn accept(
    socket: std::net::UdpSocket,
    local: &MatchCert,
    from: SocketAddr,
) -> Result<QuicPeer, QuicError> {
    accept_abstract(wrap(socket)?, local, from).await
}

/// [`connect`] sobre um socket já embrulhado (o caminho pelo relay).
pub async fn connect_abstract(
    socket: Arc<dyn AsyncUdpSocket>,
    peer: SocketAddr,
    peer_fingerprint: &str,
) -> Result<QuicPeer, QuicError> {
    let mut endpoint = endpoint(socket, None)?;
    endpoint.set_default_client_config(client_config(peer_fingerprint)?);
    let conn = endpoint.connect(peer, SERVER_NAME)?.await?;
    Ok(QuicPeer { conn, endpoint })
}

/// [`accept`] sobre um socket já embrulhado (o caminho pelo relay).
pub async fn accept_abstract(
    socket: Arc<dyn AsyncUdpSocket>,
    local: &MatchCert,
    from: SocketAddr,
) -> Result<QuicPeer, QuicError> {
    let endpoint = endpoint(socket, Some(server_config(local)?))?;
    loop {
        let incoming = endpoint.accept().await.ok_or(QuicError::Closed)?;
        let remote = incoming.remote_address();
        if !same_address(remote, from) {
            log::debug!("quic: recusada a conexão de {remote}, a partida espera {from}");
            incoming.refuse();
            continue;
        }
        let handshake = match incoming.accept() {
            Ok(connecting) => connecting.await,
            Err(erro) => Err(erro),
        };
        match handshake {
            Ok(conn) => {
                // A partida tem um par só: daqui em diante o endpoint recusa conexões novas.
                endpoint.set_server_config(None);
                return Ok(QuicPeer { conn, endpoint });
            }
            Err(erro) => log::debug!("quic: handshake de {remote} falhou: {erro}"),
        }
    }
}

/// Escreve uma mensagem de controle: `u32` LE com o tamanho e os bytes. Acima de
/// [`MAX_CONTROL_BYTES`] recusa sem escrever nada.
pub async fn send_control(stream: &mut quinn::SendStream, bytes: &[u8]) -> Result<(), QuicError> {
    let oversize = || QuicError::Oversize(byte_count(bytes.len()));
    if bytes.len() > MAX_CONTROL_BYTES {
        return Err(oversize());
    }
    let size = u32::try_from(bytes.len()).map_err(|_| oversize())?;
    stream.write_all(&size.to_le_bytes()).await?;
    stream.write_all(bytes).await?;
    Ok(())
}

/// Lê uma mensagem de controle. O tamanho declarado é conferido contra [`MAX_CONTROL_BYTES`] antes
/// de alocar o corpo.
pub async fn recv_control(stream: &mut quinn::RecvStream) -> Result<Vec<u8>, QuicError> {
    let mut prefix = [0u8; 4];
    stream.read_exact(&mut prefix).await?;
    let declared = u64::from(u32::from_le_bytes(prefix));
    let size = usize::try_from(declared)
        .ok()
        .filter(|&size| size <= MAX_CONTROL_BYTES)
        .ok_or(QuicError::Oversize(declared))?;
    let mut body = vec![0u8; size];
    stream.read_exact(&mut body).await?;
    Ok(body)
}

/// Manda um blob num stream unidirecional novo: `u64` LE com o tamanho e os bytes. Acima de
/// [`MAX_BLOB_BYTES`] recusa sem abrir o stream, porque o outro lado recusaria do mesmo jeito.
pub async fn send_blob(conn: &quinn::Connection, bytes: &[u8]) -> Result<(), QuicError> {
    let size = byte_count(bytes.len());
    if size > MAX_BLOB_BYTES {
        return Err(QuicError::Oversize(size));
    }
    let mut stream = conn.open_uni().await?;
    stream.write_all(&size.to_le_bytes()).await?;
    stream.write_all(bytes).await?;
    stream.finish()?;
    Ok(())
}

/// Recebe o próximo blob. O tamanho declarado é conferido contra `max` (nunca acima de
/// [`MAX_BLOB_BYTES`]) antes de ler o corpo, e o corpo cresce com o que chega, não com o que foi
/// declarado. `progress(recebidos, total)` é chamado a cada pedaço lido.
pub async fn recv_blob(
    conn: &quinn::Connection,
    max: u64,
    mut progress: impl FnMut(u64, u64),
) -> Result<Vec<u8>, QuicError> {
    let mut stream = conn.accept_uni().await?;
    let mut prefix = [0u8; 8];
    stream.read_exact(&mut prefix).await?;
    let total = u64::from_le_bytes(prefix);
    if total > max.min(MAX_BLOB_BYTES) {
        return Err(QuicError::Oversize(total));
    }
    let mut body = Vec::new();
    let mut chunk = vec![0u8; BLOB_CHUNK];
    let mut received = 0u64;
    while received < total {
        let want =
            usize::try_from(total - received).map_or(BLOB_CHUNK, |rest| rest.min(BLOB_CHUNK));
        let read = stream
            .read(&mut chunk[..want])
            .await?
            .ok_or(QuicError::Closed)?;
        body.extend_from_slice(&chunk[..read]);
        received += byte_count(read);
        progress(received, total);
    }
    Ok(body)
}

/// Embrulha o socket da partida para o tokio, o que exige o modo não bloqueante.
fn wrap(socket: std::net::UdpSocket) -> Result<Arc<dyn AsyncUdpSocket>, QuicError> {
    socket.set_nonblocking(true)?;
    Ok(TokioRuntime.wrap_udp_socket(socket)?)
}

/// O construtor único dos endpoints, concretos e abstratos.
fn endpoint(
    socket: Arc<dyn AsyncUdpSocket>,
    server: Option<quinn::ServerConfig>,
) -> Result<Endpoint, QuicError> {
    Ok(Endpoint::new_with_abstract_socket(
        EndpointConfig::default(),
        server,
        socket,
        Arc::new(TokioRuntime),
    )?)
}

fn transport() -> Result<Arc<TransportConfig>, QuicError> {
    let idle = IdleTimeout::try_from(IDLE_TIMEOUT)
        .map_err(|erro| QuicError::Connection(erro.to_string()))?;
    let mut transport = TransportConfig::default();
    transport
        .keep_alive_interval(Some(KEEP_ALIVE))
        .max_idle_timeout(Some(idle));
    Ok(Arc::new(transport))
}

fn client_config(peer_fingerprint: &str) -> Result<quinn::ClientConfig, QuicError> {
    let tls = cert::pinned_client_config(peer_fingerprint)?;
    let crypto =
        QuicClientConfig::try_from(tls).map_err(|erro| QuicError::Tls(erro.to_string()))?;
    let mut config = quinn::ClientConfig::new(Arc::new(crypto));
    config.transport_config(transport()?);
    Ok(config)
}

fn server_config(local: &MatchCert) -> Result<quinn::ServerConfig, QuicError> {
    let tls = cert::server_config(local)?;
    let crypto =
        QuicServerConfig::try_from(tls).map_err(|erro| QuicError::Tls(erro.to_string()))?;
    let mut config = quinn::ServerConfig::with_crypto(Arc::new(crypto));
    config.transport_config(transport()?);
    Ok(config)
}

fn is_crypto_error(code: TransportErrorCode) -> bool {
    CRYPTO_ERROR.contains(&u64::from(code))
}

/// Mesmo par endereço e porta, com o IPv4 mapeado em IPv6 de um socket dual-stack igual ao IPv4.
fn same_address(a: SocketAddr, b: SocketAddr) -> bool {
    a.port() == b.port() && a.ip().to_canonical() == b.ip().to_canonical()
}

fn byte_count(len: usize) -> u64 {
    u64::try_from(len).unwrap_or(u64::MAX)
}
