//! O caminho de relay do assento: uma alocação TURN sobre UDP, com um canal por candidato de relay
//! da outra ponta.
//!
//! Todo datagrama do data channel do assento vai como ChannelData desta alocação, pelo cliente
//! TURN do netplay ([`TurnClient`]) em modo caixa de entrada. São duas tasks do tokio:
//!
//! - o dono do socket, que nasce em [`RelayPath::open`] (a alocação já chega por ele), é o único
//!   leitor do socket e separa o que chega pela ORIGEM, nunca pelo primeiro byte. Do servidor
//!   TURN: resposta STUN (sucesso ou erro) vai para a caixa de entrada do cliente com `try_send`;
//!   indicação STUN é contada e descartada, para que uma enxurrada delas não encha a caixa e
//!   empurre para fora a resposta de um Refresh; ChannelData de um canal ligado vira a carga do
//!   par desse canal, entregue a [`RelayIo::recv`]. De qualquer outra origem, nada passa. Três
//!   erros de recepção não param a leitura: `ConnectionReset` (no Windows, o ICMP de porta
//!   fechada de um envio anterior) e, no Windows, 10040 (WSAEMSGSIZE, datagrama maior que o
//!   buffer) e 10052 (WSAENETRESET, ICMP de TTL vencido de um envio anterior). Outro erro de
//!   recepção para, e [`RelayIo::recv`] passa a devolver `None`;
//! - a manutenção ([`Upkeep`]), dona do cliente TURN depois do [`RelayPath::start`]: Refresh na
//!   metade do tempo de vida concedido e ChannelBind de todos os canais a cada `rebind_every`,
//!   abaixo dos 5 minutos da permissão (RFC 8656, seções 7 e 12). A primeira falha de um dos dois
//!   é o fim do relay.
//!
//! O envio ([`RelayIo::send`]) vai direto ao socket, sem esperar ninguém. Largar [`RelayPath`],
//! [`RelayIo`] ou [`Upkeep`] aborta a task que cada um segura: nenhum handle largado deixa um dono
//! de socket ou uma manutenção viva, e a alocação vence sozinha no servidor.

use std::fmt;
use std::io::{self, ErrorKind};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use netplay_transport::stun::{Class, Message};
use netplay_transport::turn::{TurnClient, TurnError};
use tokio::net::{lookup_host, UdpSocket};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::{self, Instant, MissedTickBehavior};

use crate::error::SeatError;

/// Quantos pares um assento liga: os candidatos de relay aceitos do SDP e os canais da alocação.
pub(crate) const MAX_PEERS: usize = 8;
/// Primeiro canal (RFC 8656, seção 12: o ChannelBind usa de `0x4000` a `0x7FFF`).
const FIRST_CHANNEL: u16 = 0x4000;
/// Porta do `turn:` sem porta (RFC 7065).
const DEFAULT_TURN_PORT: u16 = 3478;
/// Caixa de entrada do cliente TURN: só respostas STUN entram nela.
const INBOX_CAPACITY: usize = 32;
/// Datagramas dos pares à espera de [`RelayIo::recv`]; cheia, o que chega se perde, como no UDP.
const DATA_CAPACITY: usize = 256;
/// Buffer de recepção do dono: cabe qualquer datagrama UDP, nada chega truncado.
const RECV_BUFFER: usize = 65_536;
/// Cabeçalho do ChannelData (canal e tamanho) mais o preenchimento máximo até múltiplo de 4.
const CHANNEL_DATA_OVERHEAD: usize = 4 + 3;
/// Piso do intervalo entre um Refresh e o seguinte, por menor que seja o tempo de vida concedido.
const MIN_REFRESH: Duration = Duration::from_secs(1);
/// Piso do intervalo de religação (o `interval` do tokio não aceita zero).
const MIN_REBIND: Duration = Duration::from_millis(100);
/// WSAEMSGSIZE e WSAENETRESET: os outros dois erros de recepção do UDP no Windows que não dizem
/// nada do socket (datagrama maior que o buffer; ICMP de TTL vencido de um envio anterior). O
/// `netplay-transport` ignora os mesmos, junto do `ConnectionReset`.
const WSAEMSGSIZE: i32 = 10040;
const WSAENETRESET: i32 = 10052;

/// O servidor TURN do assento e a credencial de longo prazo dele.
///
/// O `Debug` mostra só as URLs e quantas são: usuário e senha nunca aparecem.
#[derive(Clone, PartialEq, Eq)]
pub struct RelayConfig {
    /// URLs do servidor (RFC 7065). Vale a primeira `turn:` sobre UDP; `turns:`, `stun:` e
    /// `?transport=tcp` são puladas.
    pub urls: Vec<String>,
    /// Usuário do TURN.
    pub username: String,
    /// Senha do TURN.
    pub credential: String,
}

impl fmt::Debug for RelayConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RelayConfig")
            .field("urls", &self.urls)
            .field("url_count", &self.urls.len())
            .finish_non_exhaustive()
    }
}

/// O servidor de uma URL `turn:host[:porta][?transport=udp]` (RFC 7065): o host (um IPv6 vem
/// entre colchetes na URL e sai sem eles) e a porta, 3478 quando falta. `None` para `turns:`,
/// `stun:`, `?transport=tcp` e endereço malformado.
pub(crate) fn turn_server(url: &str) -> Option<(String, u16)> {
    const ESQUEMA: &str = "turn:";
    if !url.get(..ESQUEMA.len())?.eq_ignore_ascii_case(ESQUEMA) {
        return None;
    }
    let resto = url.get(ESQUEMA.len()..)?;
    let (endereco, consulta) = match resto.split_once('?') {
        Some((endereco, consulta)) => (endereco, Some(consulta)),
        None => (resto, None),
    };
    if consulta.is_some_and(|consulta| !consulta.eq_ignore_ascii_case("transport=udp")) {
        return None;
    }
    let (host, porta) = match endereco.strip_prefix('[') {
        Some(entre_colchetes) => {
            let (ip, depois) = entre_colchetes.split_once(']')?;
            ip.parse::<Ipv6Addr>().ok()?;
            let porta = match depois {
                "" => DEFAULT_TURN_PORT,
                _ => depois.strip_prefix(':')?.parse().ok()?,
            };
            (ip, porta)
        }
        None => match endereco.split_once(':') {
            Some((host, porta)) => (host, porta.parse().ok()?),
            None => (endereco, DEFAULT_TURN_PORT),
        },
    };
    if host.is_empty() || porta == 0 {
        return None;
    }
    Some((host.to_owned(), porta))
}

/// Uma task do tokio abortada quando quem a segura é largado.
struct Task(JoinHandle<()>);

impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Os canais ligados, cada um ao seu par, na ordem em que foram ligados. Partilhada entre quem
/// liga ([`RelayPath::bind_peers`]) e o dono do socket, que traduz canal em par; não muda mais
/// depois do [`RelayPath::start`].
#[derive(Clone, Default)]
struct Channels(Arc<RwLock<Vec<(u16, SocketAddr)>>>);

impl Channels {
    fn snapshot(&self) -> Vec<(u16, SocketAddr)> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn peer_of(&self, channel: u16) -> Option<SocketAddr> {
        let canais = self.0.read().unwrap_or_else(PoisonError::into_inner);
        canais
            .iter()
            .find(|(canal, _)| *canal == channel)
            .map(|(_, par)| *par)
    }

    fn push(&self, channel: u16, peer: SocketAddr) {
        let mut canais = self.0.write().unwrap_or_else(PoisonError::into_inner);
        canais.push((channel, peer));
    }

    fn pop(&self) {
        let mut canais = self.0.write().unwrap_or_else(PoisonError::into_inner);
        canais.pop();
    }
}

/// O que um datagrama recebido é para o dono do socket.
#[derive(Debug, PartialEq, Eq)]
enum Arrival<'a> {
    /// Resposta STUN do servidor (sucesso ou erro): vai para a caixa do cliente TURN.
    Response,
    /// Indicação STUN do servidor: contada e descartada.
    Indication,
    /// ChannelData do servidor: o canal e a carga.
    ChannelData(u16, &'a [u8]),
    /// Qualquer outra coisa do servidor, ou qualquer coisa de outra origem: descartada.
    Ignored,
}

/// Separa pela origem primeiro: só o servidor TURN fala com este socket. Compara IP e porta, não
/// o `SocketAddr` inteiro, que no IPv6 inclui fluxo e escopo. Do servidor, o STUN se separa do
/// ChannelData pelos dois bits altos e pelo cookie.
fn classify(bytes: &[u8], origin: SocketAddr, server: SocketAddr) -> Arrival<'_> {
    if origin.ip() != server.ip() || origin.port() != server.port() {
        return Arrival::Ignored;
    }
    if TurnClient::is_stun(bytes) {
        return match Message::parse(bytes).map(|mensagem| mensagem.class) {
            Ok(Class::Success | Class::Error) => Arrival::Response,
            Ok(Class::Indication) => Arrival::Indication,
            Ok(Class::Request) | Err(_) => Arrival::Ignored,
        };
    }
    match TurnClient::unframe_channel_data(bytes) {
        Some((canal, carga)) => Arrival::ChannelData(canal, carga),
        None => Arrival::Ignored,
    }
}

/// Erro de recepção que não diz nada do socket: a leitura segue.
fn is_transient(erro: &io::Error) -> bool {
    erro.kind() == ErrorKind::ConnectionReset
        || matches!(erro.raw_os_error(), Some(WSAEMSGSIZE | WSAENETRESET))
}

/// O dono do socket: a única task que lê dele.
struct Owner {
    socket: Arc<UdpSocket>,
    server: SocketAddr,
    /// A caixa de entrada do cliente TURN.
    inbox: mpsc::Sender<Vec<u8>>,
    /// A carga de cada ChannelData, com o par do canal, para o [`RelayIo`].
    data: mpsc::Sender<(SocketAddr, Vec<u8>)>,
    channels: Channels,
    indications: Arc<AtomicU64>,
}

impl Owner {
    fn spawn(self) -> Task {
        Task(tokio::spawn(self.run()))
    }

    async fn run(self) {
        let mut buf = vec![0u8; RECV_BUFFER];
        loop {
            let (n, origem) = match self.socket.recv_from(&mut buf).await {
                Ok(chegada) => chegada,
                Err(erro) if is_transient(&erro) => continue,
                Err(erro) => {
                    log::warn!("live-seat: o socket do relay parou de receber: {erro}");
                    return;
                }
            };
            match classify(&buf[..n], origem, self.server) {
                Arrival::Response => {
                    let _ = self.inbox.try_send(buf[..n].to_vec());
                }
                Arrival::Indication => {
                    self.indications.fetch_add(1, Ordering::Relaxed);
                }
                Arrival::ChannelData(canal, carga) => {
                    if let Some(par) = self.channels.peer_of(canal) {
                        let _ = self.data.try_send((par, carga.to_vec()));
                    }
                }
                Arrival::Ignored => {}
            }
        }
    }
}

/// Uma alocação TURN aberta, antes de o assento começar: aqui os canais são ligados.
///
/// Largar o caminho aborta o dono do socket; a alocação vence sozinha no servidor.
pub(crate) struct RelayPath {
    socket: Arc<UdpSocket>,
    server: SocketAddr,
    relayed: SocketAddr,
    local: SocketAddr,
    client: TurnClient,
    /// O tempo de vida concedido no Allocate.
    lifetime: Duration,
    /// Quando o Allocate saiu: o tempo de vida conta daí (um pouco antes do servidor, de
    /// propósito).
    allocated_at: Instant,
    channels: Channels,
    data: mpsc::Receiver<(SocketAddr, Vec<u8>)>,
    indications: Arc<AtomicU64>,
    owner: Task,
}

impl RelayPath {
    /// Abre a alocação na primeira URL `turn:` sobre UDP de `cfg`.
    ///
    /// O host resolve por `lookup_host`, preferindo IPv4; o socket é `0.0.0.0:0`, ou `[::]:0`
    /// para um servidor IPv6. O dono do socket começa aqui, porque a resposta do Allocate já
    /// chega pela caixa de entrada que ele alimenta. `timeout` vale para a resolução, para a
    /// alocação inteira e, depois, para cada pedido ao servidor (Refresh, ChannelBind).
    pub(crate) async fn open(cfg: &RelayConfig, timeout: Duration) -> Result<Self, SeatError> {
        let (host, porta) = cfg
            .urls
            .iter()
            .find_map(|url| turn_server(url))
            .ok_or(SeatError::NoTurnUrl)?;
        let server = resolve(&host, porta, timeout).await?;
        let qualquer = if server.is_ipv4() {
            SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0))
        } else {
            SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0))
        };
        let socket = Arc::new(UdpSocket::bind(qualquer).await.map_err(io_error)?);
        let local = socket.local_addr().map_err(io_error)?;
        let (caixa, entrada) = mpsc::channel(INBOX_CAPACITY);
        let (dados, chegadas) = mpsc::channel(DATA_CAPACITY);
        let channels = Channels::default();
        let indications = Arc::new(AtomicU64::new(0));
        let owner = Owner {
            socket: Arc::clone(&socket),
            server,
            inbox: caixa,
            data: dados,
            channels: channels.clone(),
            indications: Arc::clone(&indications),
        }
        .spawn();
        let allocated_at = Instant::now();
        let (client, alocacao) = TurnClient::allocate_with_inbox(
            Arc::clone(&socket),
            entrada,
            server,
            &cfg.username,
            &cfg.credential,
            timeout,
        )
        .await
        .map_err(turn_error)?;
        Ok(Self {
            socket,
            server,
            relayed: alocacao.relayed,
            local,
            client,
            lifetime: alocacao.lifetime,
            allocated_at,
            channels,
            data: chegadas,
            indications,
            owner,
        })
    }

    /// O endereço de relay da alocação: o do candidato de relay deste lado.
    pub(crate) fn relayed(&self) -> SocketAddr {
        self.relayed
    }

    /// O endereço local do socket da alocação.
    pub(crate) fn local(&self) -> SocketAddr {
        self.local
    }

    /// Liga um canal a cada par, na ordem, até [`MAX_PEERS`] canais na alocação: o primeiro
    /// ligado fica com `0x4000`, o seguinte com `0x4001`, e assim por diante. Pula o par de outra
    /// família que a do endereço de relay (o TURN só retransmite na família da alocação, RFC
    /// 6156) e o par já ligado (o servidor recusa ligar o mesmo par a dois canais). Devolve
    /// quantos ligou nesta chamada; um ChannelBind que falha encerra a chamada com o erro, e os
    /// já ligados ficam.
    pub(crate) async fn bind_peers(&mut self, peers: &[SocketAddr]) -> Result<usize, SeatError> {
        let mut ligados = self.channels.snapshot();
        let antes = ligados.len();
        for &par in peers {
            if ligados.len() >= MAX_PEERS {
                break;
            }
            let outra_familia = par.is_ipv4() != self.relayed.is_ipv4();
            if outra_familia || ligados.iter().any(|&(_, ligado)| ligado == par) {
                continue;
            }
            let canal = FIRST_CHANNEL + ligados.len() as u16;
            // Na tabela antes do pedido: o servidor pode retransmitir do par logo depois de
            // responder, antes de esta task voltar a rodar.
            self.channels.push(canal, par);
            if let Err(erro) = self.client.channel_bind_on(par, canal).await {
                self.channels.pop();
                return Err(turn_error(erro));
            }
            ligados.push((canal, par));
        }
        Ok(ligados.len() - antes)
    }

    /// Começa o assento: devolve o envio e a recepção ([`RelayIo`], que fica com o dono do
    /// socket) e a manutenção ([`Upkeep`], com o cliente TURN numa task). Os canais ligados até
    /// aqui são os do assento inteiro.
    ///
    /// O primeiro Refresh sai na metade do tempo de vida contado do Allocate; a primeira
    /// religação, `rebind_every` depois de agora. A manutenção precisa do [`RelayIo`] vivo: é o
    /// dono do socket que entrega a ela as respostas do servidor.
    pub(crate) fn start(self, rebind_every: Duration) -> (RelayIo, Upkeep) {
        let RelayPath {
            socket,
            server,
            client,
            lifetime,
            allocated_at,
            channels,
            data,
            indications,
            owner,
            ..
        } = self;
        let ligados = channels.snapshot();
        let (aviso, saude) = oneshot::channel();
        let manutencao = Maintenance {
            client,
            channels: ligados.clone(),
            refresh_at: allocated_at + half(lifetime),
            rebind_every: rebind_every.max(MIN_REBIND),
        };
        let tarefa = Task(tokio::spawn(manutencao.run(aviso)));
        let io = RelayIo {
            socket,
            server,
            channels: ligados,
            data,
            indications,
            _owner: owner,
        };
        let upkeep = Upkeep {
            health: Health::Running(saude),
            _task: tarefa,
        };
        (io, upkeep)
    }
}

/// O envio e a recepção do assento pelo relay. Segura o dono do socket: largar o `RelayIo` aborta
/// a leitura.
pub(crate) struct RelayIo {
    socket: Arc<UdpSocket>,
    server: SocketAddr,
    /// Os canais ligados no `start`, que não mudam mais.
    channels: Vec<(u16, SocketAddr)>,
    data: mpsc::Receiver<(SocketAddr, Vec<u8>)>,
    indications: Arc<AtomicU64>,
    _owner: Task,
}

impl RelayIo {
    /// Manda `payload` ao par como ChannelData no canal dele, direto ao servidor TURN, sem
    /// esperar. `false` quando nada saiu: par sem canal, carga acima de 65535 bytes ou socket sem
    /// espaço agora (o datagrama se perde, como qualquer UDP).
    pub(crate) fn send(&self, peer: SocketAddr, payload: &[u8]) -> bool {
        let Some(canal) = self
            .channels
            .iter()
            .find(|(_, par)| *par == peer)
            .map(|(canal, _)| *canal)
        else {
            return false;
        };
        let mut quadro = Vec::with_capacity(payload.len() + CHANNEL_DATA_OVERHEAD);
        TurnClient::frame_channel_data_for(canal, payload, &mut quadro);
        !quadro.is_empty() && self.socket.try_send_to(&quadro, self.server).is_ok()
    }

    /// O próximo datagrama de um par, com o endereço dele. `None` quando o dono do socket parou
    /// (um erro de recepção que não é `ConnectionReset` nem, no Windows, 10040 WSAEMSGSIZE ou
    /// 10052 WSAENETRESET): o relay acabou.
    pub(crate) async fn recv(&mut self) -> Option<(SocketAddr, Vec<u8>)> {
        self.data.recv().await
    }

    /// Quantas indicações STUN do servidor foram contadas e descartadas.
    pub(crate) fn indications(&self) -> u64 {
        self.indications.load(Ordering::Relaxed)
    }
}

/// A manutenção da alocação (Refresh e ChannelBind periódicos) numa task. Largar o `Upkeep`
/// aborta a task.
pub(crate) struct Upkeep {
    health: Health,
    _task: Task,
}

/// O que [`Upkeep::failed`] já sabe da manutenção.
enum Health {
    /// Rodando; a falha chega por aqui.
    Running(oneshot::Receiver<SeatError>),
    /// Falhou; o erro vale para toda chamada seguinte.
    Failed(SeatError),
}

impl Upkeep {
    /// Resolve com o erro quando um Refresh ou um ChannelBind falha; enquanto a manutenção vai
    /// bem, fica pendente para sempre. Pode ser cancelado e chamado de novo (num `select!`);
    /// depois da falha, resolve na hora com o mesmo erro.
    pub(crate) async fn failed(&mut self) -> SeatError {
        let erro = match &mut self.health {
            Health::Failed(erro) => return erro.clone(),
            Health::Running(aviso) => aviso.await.unwrap_or_else(|_| {
                SeatError::Io("a manutenção do relay parou sem aviso".to_owned())
            }),
        };
        self.health = Health::Failed(erro.clone());
        erro
    }
}

/// A task da manutenção, dona do cliente TURN.
struct Maintenance {
    client: TurnClient,
    channels: Vec<(u16, SocketAddr)>,
    refresh_at: Instant,
    rebind_every: Duration,
}

impl Maintenance {
    async fn run(mut self, aviso: oneshot::Sender<SeatError>) {
        let erro = self.until_failure().await;
        log::warn!("live-seat: a manutenção da alocação TURN falhou: {erro}");
        let _ = aviso.send(turn_error(erro));
    }

    /// Refresh e ChannelBind até o primeiro que falhar. O próximo Refresh conta da saída do
    /// anterior, não da resposta, para o atraso não se acumular.
    async fn until_failure(&mut self) -> TurnError {
        let mut religar = time::interval_at(Instant::now() + self.rebind_every, self.rebind_every);
        religar.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                () = time::sleep_until(self.refresh_at) => {
                    let pedido = Instant::now();
                    match self.client.refresh().await {
                        Ok(vida) => self.refresh_at = pedido + half(vida),
                        Err(erro) => return erro,
                    }
                }
                _ = religar.tick() => {
                    for &(canal, par) in &self.channels {
                        if let Err(erro) = self.client.channel_bind_on(par, canal).await {
                            return erro;
                        }
                    }
                }
            }
        }
    }
}

/// Metade do tempo de vida, com piso de [`MIN_REFRESH`].
fn half(lifetime: Duration) -> Duration {
    (lifetime / 2).max(MIN_REFRESH)
}

/// Resolve o servidor TURN, preferindo IPv4.
async fn resolve(host: &str, port: u16, timeout: Duration) -> Result<SocketAddr, SeatError> {
    let enderecos: Vec<SocketAddr> = time::timeout(timeout, lookup_host((host, port)))
        .await
        .map_err(|_| SeatError::Resolve)?
        .map_err(|_| SeatError::Resolve)?
        .collect();
    enderecos
        .iter()
        .find(|endereco| endereco.is_ipv4())
        .or_else(|| enderecos.first())
        .copied()
        .ok_or(SeatError::Resolve)
}

/// O texto do cliente TURN, que nunca cita a credencial.
fn turn_error(erro: TurnError) -> SeatError {
    SeatError::Turn(erro.to_string())
}

fn io_error(erro: io::Error) -> SeatError {
    SeatError::Io(erro.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use netplay_transport::stun::{Class, MessageBuilder};
    use netplay_transport::turn::REFRESH;
    use tokio::time::{sleep, timeout};

    use super::*;
    use crate::fake_turn::{
        serve_live, with_fake_turn, Live, Options, Report, HONEST, PASSWORD, USERNAME,
    };

    /// Prazo das transações TURN nos testes que não testam o prazo.
    const PRAZO: Duration = Duration::from_secs(5);
    /// Espera máxima pelo que tem de acontecer (a CI é lenta).
    const ESPERA: Duration = Duration::from_secs(10);
    /// Religação que não acontece durante o teste.
    const LONGE: Duration = Duration::from_secs(240);
    /// Método da indicação Data do TURN (RFC 8656, seção 11.4).
    const DATA_INDICATION: u16 = 0x007;

    fn config(servidor: SocketAddr) -> RelayConfig {
        RelayConfig {
            urls: vec![format!("turn:{servidor}")],
            username: USERNAME.into(),
            credential: PASSWORD.into(),
        }
    }

    fn endereco(texto: &str) -> SocketAddr {
        texto.parse().unwrap()
    }

    /// Servidor falso com os contadores ao vivo, para os testes de tempo.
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

        fn refreshes(&self) -> u32 {
            self.live.refreshes.load(Ordering::SeqCst)
        }

        fn channel_binds(&self) -> u32 {
            self.live.channel_binds_per_client().iter().sum()
        }

        async fn parar(self) -> Report {
            let _ = self.parar.send(());
            self.tarefa.await.unwrap()
        }
    }

    /// Liga um par UDP de verdade no loopback, manda uma carga até ele pelo relay e confere que a
    /// resposta dele sai em `recv()` com o endereço dele. Devolve os handles vivos.
    async fn ida_e_volta(mut caminho: RelayPath) -> (RelayIo, Upkeep) {
        let par = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let endereco_par = par.local_addr().unwrap();
        assert_eq!(caminho.bind_peers(&[endereco_par]).await.unwrap(), 1);
        let relayed = caminho.relayed();
        let (mut io, upkeep) = caminho.start(LONGE);

        assert!(io.send(endereco_par, b"ida"));
        let mut buf = [0u8; 64];
        let (n, origem) = timeout(ESPERA, par.recv_from(&mut buf))
            .await
            .expect("a carga não chegou ao par")
            .unwrap();
        assert_eq!(&buf[..n], b"ida");
        assert_eq!(origem, relayed, "o par recebe do endereço de relay");

        par.send_to(b"volta!", relayed).await.unwrap();
        let (de, carga) = timeout(ESPERA, io.recv())
            .await
            .expect("a resposta do par não chegou")
            .expect("o dono do socket parou");
        assert_eq!(de, endereco_par);
        assert_eq!(carga, b"volta!");

        assert!(
            !io.send(endereco("127.0.0.1:9"), b"nada"),
            "par sem canal não manda nada"
        );
        (io, upkeep)
    }

    #[test]
    fn turn_server_porta_padrao() {
        assert_eq!(
            turn_server("turn:turn.example.com"),
            Some(("turn.example.com".to_owned(), 3478))
        );
        assert_eq!(
            turn_server("turn:198.51.100.9"),
            Some(("198.51.100.9".to_owned(), 3478))
        );
    }

    #[test]
    fn turn_server_porta_e_transporte_udp() {
        assert_eq!(
            turn_server("turn:turn.example.com:53?transport=udp"),
            Some(("turn.example.com".to_owned(), 53))
        );
        assert_eq!(
            turn_server("turn:turn.example.com?transport=udp"),
            Some(("turn.example.com".to_owned(), 3478))
        );
    }

    #[test]
    fn turn_server_ipv6_entre_colchetes() {
        assert_eq!(
            turn_server("turn:[2001:db8::1]:3479"),
            Some(("2001:db8::1".to_owned(), 3479))
        );
        assert_eq!(
            turn_server("turn:[2001:db8::1]?transport=udp"),
            Some(("2001:db8::1".to_owned(), 3478))
        );
    }

    #[test]
    fn turn_server_recusa_turns_stun_e_tcp() {
        assert_eq!(
            turn_server("turns:turn.example.com:5349?transport=tcp"),
            None
        );
        assert_eq!(turn_server("turns:turn.example.com"), None);
        assert_eq!(turn_server("stun:stun.example.com:3478"), None);
        assert_eq!(turn_server("turn:turn.example.com:80?transport=tcp"), None);
    }

    #[test]
    fn turn_server_recusa_endereco_malformado() {
        assert_eq!(turn_server("turn:"), None);
        assert_eq!(turn_server("turn:turn.example.com:porta"), None);
        assert_eq!(turn_server("turn:turn.example.com:0"), None);
        assert_eq!(turn_server("turn:2001:db8::1"), None);
        assert_eq!(turn_server("turn:[2001:db8::1"), None);
        assert_eq!(turn_server("turn:[nao-e-ip]:3478"), None);
    }

    #[test]
    fn debug_da_config_esconde_a_credencial() {
        let cfg = RelayConfig {
            urls: vec!["turn:turn.example.com:3478?transport=udp".to_owned()],
            username: "usuario-do-assento".to_owned(),
            credential: "credencial-secreta".to_owned(),
        };

        let texto = format!("{cfg:?}");

        assert!(
            texto.contains("turn:turn.example.com:3478?transport=udp"),
            "{texto}"
        );
        assert!(texto.contains('1'), "{texto}");
        assert!(!texto.contains("usuario-do-assento"), "{texto}");
        assert!(!texto.contains("credencial-secreta"), "{texto}");
    }

    #[tokio::test]
    async fn sem_url_turn_falha_antes_de_abrir_socket() {
        let cfg = RelayConfig {
            urls: vec![
                "stun:stun.example.com".to_owned(),
                "turns:turn.example.com:5349?transport=tcp".to_owned(),
            ],
            username: USERNAME.into(),
            credential: PASSWORD.into(),
        };

        let erro = RelayPath::open(&cfg, PRAZO).await.err();

        assert_eq!(erro, Some(SeatError::NoTurnUrl));
    }

    #[tokio::test]
    async fn abre_alocacao_e_liga_um_canal_por_par() {
        let p1 = endereco("127.0.0.1:40001");
        let p2 = endereco("127.0.0.1:40002");

        let ((ligados, relayed, local), report) = with_fake_turn(HONEST, |servidor| async move {
            let mut caminho = RelayPath::open(&config(servidor), PRAZO).await.unwrap();
            let ligados = caminho.bind_peers(&[p1, p2]).await.unwrap();
            (ligados, caminho.relayed(), caminho.local())
        })
        .await;

        assert_eq!(ligados, 2);
        assert_eq!(report.allocations, 1);
        assert_eq!(report.channels, vec![(0x4000, p1), (0x4001, p2)]);
        assert!(relayed.ip().is_loopback(), "{relayed}");
        assert_ne!(local.port(), 0);
    }

    #[tokio::test]
    async fn pula_par_de_outra_familia() {
        let v6 = endereco("[2001:db8::9]:40002");
        let p1 = endereco("127.0.0.1:40001");

        let (ligados, report) = with_fake_turn(HONEST, |servidor| async move {
            let mut caminho = RelayPath::open(&config(servidor), PRAZO).await.unwrap();
            caminho.bind_peers(&[v6, p1]).await.unwrap()
        })
        .await;

        assert_eq!(ligados, 1);
        assert_eq!(report.channels, vec![(0x4000, p1)]);
    }

    #[tokio::test]
    async fn so_familia_diferente_nao_liga_nada() {
        let v6 = endereco("[2001:db8::9]:40002");

        let (ligados, report) = with_fake_turn(HONEST, |servidor| async move {
            let mut caminho = RelayPath::open(&config(servidor), PRAZO).await.unwrap();
            caminho.bind_peers(&[v6]).await.unwrap()
        })
        .await;

        assert_eq!(ligados, 0);
        assert!(report.channels.is_empty());
    }

    #[tokio::test]
    async fn no_maximo_oito_pares() {
        let pares: Vec<SocketAddr> = (0..10)
            .map(|i| endereco(&format!("127.0.0.1:{}", 40000 + i)))
            .collect();
        let todos = pares.clone();

        let (ligados, report) = with_fake_turn(HONEST, |servidor| async move {
            let mut caminho = RelayPath::open(&config(servidor), PRAZO).await.unwrap();
            caminho.bind_peers(&todos).await.unwrap()
        })
        .await;

        assert_eq!(ligados, 8);
        let esperados: Vec<(u16, SocketAddr)> =
            (0x4000..).zip(pares[..8].iter().copied()).collect();
        assert_eq!(report.channels, esperados);
    }

    #[tokio::test]
    async fn par_repetido_liga_um_canal_so() {
        let p1 = endereco("127.0.0.1:40001");
        let p2 = endereco("127.0.0.1:40002");

        let (ligados, report) = with_fake_turn(HONEST, |servidor| async move {
            let mut caminho = RelayPath::open(&config(servidor), PRAZO).await.unwrap();
            caminho.bind_peers(&[p1, p1, p2]).await.unwrap()
        })
        .await;

        assert_eq!(ligados, 2);
        assert_eq!(report.channels, vec![(0x4000, p1), (0x4001, p2)]);
    }

    #[tokio::test]
    async fn ida_e_volta_pelo_canal_do_par() {
        let (_, report) = with_fake_turn(HONEST, |servidor| async move {
            let caminho = RelayPath::open(&config(servidor), PRAZO).await.unwrap();
            ida_e_volta(caminho).await
        })
        .await;

        assert_eq!(report.relayed_out, 1);
        assert_eq!(report.relayed_in, 1);
    }

    #[tokio::test]
    async fn renova_a_alocacao_na_metade_da_vida() {
        let servidor = Servidor::subir(Options {
            lifetime: 2,
            ..HONEST
        })
        .await;
        let caminho = RelayPath::open(&config(servidor.endereco), PRAZO)
            .await
            .unwrap();
        let (_io, mut upkeep) = caminho.start(LONGE);

        let falhou = timeout(Duration::from_millis(2500), upkeep.failed()).await;

        assert!(
            falhou.is_err(),
            "a manutenção saudável não resolve: {falhou:?}"
        );
        assert!(
            servidor.refreshes() >= 2,
            "refreshes: {}",
            servidor.refreshes()
        );
        servidor.parar().await;
    }

    #[tokio::test]
    async fn religa_os_canais_periodicamente() {
        let servidor = Servidor::subir(HONEST).await;
        let mut caminho = RelayPath::open(&config(servidor.endereco), PRAZO)
            .await
            .unwrap();
        caminho
            .bind_peers(&[endereco("127.0.0.1:40001")])
            .await
            .unwrap();
        let (_io, _upkeep) = caminho.start(Duration::from_millis(500));

        sleep(Duration::from_millis(1400)).await;

        let por_cliente = servidor.live.channel_binds_per_client();
        assert_eq!(por_cliente.len(), 1, "{por_cliente:?}");
        assert!(por_cliente[0] >= 3, "{por_cliente:?}");
        servidor.parar().await;
    }

    #[tokio::test]
    async fn falha_de_renovacao_avisa_o_upkeep() {
        let servidor = Servidor::subir(Options {
            lifetime: 2,
            ..HONEST
        })
        .await;
        let caminho = RelayPath::open(&config(servidor.endereco), Duration::from_millis(500))
            .await
            .unwrap();
        let (_io, mut upkeep) = caminho.start(LONGE);
        servidor.parar().await;

        let erro = timeout(Duration::from_secs(3), upkeep.failed())
            .await
            .expect("failed() não resolveu em 3 s");

        assert!(matches!(erro, SeatError::Turn(_)), "{erro:?}");
        let de_novo = timeout(Duration::from_millis(100), upkeep.failed()).await;
        assert_eq!(de_novo, Ok(erro), "a falha continua valendo");
    }

    #[tokio::test]
    async fn porta_fechada_no_loopback_nao_derruba_o_dono() {
        let (_, report) = with_fake_turn(HONEST, |servidor| async move {
            let caminho = RelayPath::open(&config(servidor), PRAZO).await.unwrap();
            let fechada = {
                let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
                socket.local_addr().unwrap()
            };
            for _ in 0..3 {
                caminho.socket.send_to(b"ninguem", fechada).await.unwrap();
            }
            sleep(Duration::from_millis(200)).await;
            ida_e_volta(caminho).await
        })
        .await;

        assert_eq!(report.relayed_in, 1);
    }

    #[tokio::test]
    async fn dono_separa_resposta_indicacao_e_channel_data() {
        let servidor = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let estranho = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let destino = socket.local_addr().unwrap();
        let par = endereco("198.51.100.9:40000");
        let canais = Channels::default();
        canais.push(0x4000, par);
        let (caixa, mut entrada) = mpsc::channel(INBOX_CAPACITY);
        let (dados, mut chegadas) = mpsc::channel(DATA_CAPACITY);
        let indicacoes = Arc::new(AtomicU64::new(0));
        let _dono = Owner {
            socket,
            server: servidor.local_addr().unwrap(),
            inbox: caixa,
            data: dados,
            channels: canais,
            indications: Arc::clone(&indicacoes),
        }
        .spawn();

        // Mais indicações do que cabe na caixa; a resposta vinda de outra origem não entra; a do
        // servidor, que chega por último, tem de ser a primeira da caixa.
        let indicacao = MessageBuilder::new(DATA_INDICATION, Class::Indication, [1; 12])
            .build()
            .unwrap();
        for _ in 0..INBOX_CAPACITY * 2 {
            servidor.send_to(&indicacao, destino).await.unwrap();
        }
        let resposta = MessageBuilder::new(REFRESH, Class::Success, [2; 12])
            .build()
            .unwrap();
        estranho.send_to(&resposta, destino).await.unwrap();
        servidor.send_to(&resposta, destino).await.unwrap();

        let primeira = timeout(ESPERA, entrada.recv()).await.unwrap().unwrap();
        assert_eq!(primeira, resposta);

        // ChannelData num canal sem par e ChannelData de outra origem saem; o do canal ligado
        // chega com o par do canal.
        let mut quadro = Vec::new();
        TurnClient::frame_channel_data_for(0x4001, b"sem par", &mut quadro);
        servidor.send_to(&quadro, destino).await.unwrap();
        TurnClient::frame_channel_data_for(0x4000, b"de fora", &mut quadro);
        estranho.send_to(&quadro, destino).await.unwrap();
        TurnClient::frame_channel_data_for(0x4000, b"do par", &mut quadro);
        servidor.send_to(&quadro, destino).await.unwrap();

        let (de, carga) = timeout(ESPERA, chegadas.recv()).await.unwrap().unwrap();
        assert_eq!(de, par);
        assert_eq!(carga, b"do par");
        assert!(entrada.try_recv().is_err(), "só a resposta entrou na caixa");
        assert!(
            chegadas.try_recv().is_err(),
            "só o ChannelData do par chegou"
        );
        assert_eq!(
            indicacoes.load(Ordering::SeqCst),
            (INBOX_CAPACITY * 2) as u64
        );
    }

    #[tokio::test]
    async fn recv_devolve_none_quando_o_dono_acaba() {
        with_fake_turn(HONEST, |servidor| async move {
            let caminho = RelayPath::open(&config(servidor), PRAZO).await.unwrap();
            let (mut io, _upkeep) = caminho.start(LONGE);
            io._owner.0.abort();

            let fim = timeout(ESPERA, io.recv()).await.expect("recv() não acabou");

            assert_eq!(fim, None);
        })
        .await;
    }

    #[tokio::test]
    async fn largar_os_handles_solta_o_socket_e_para_de_renovar() {
        let servidor = Servidor::subir(Options {
            lifetime: 2,
            ..HONEST
        })
        .await;
        let mut caminho = RelayPath::open(&config(servidor.endereco), PRAZO)
            .await
            .unwrap();
        caminho
            .bind_peers(&[endereco("127.0.0.1:40001")])
            .await
            .unwrap();
        let socket = Arc::downgrade(&caminho.socket);
        let (io, upkeep) = caminho.start(Duration::from_millis(500));

        drop(io);
        drop(upkeep);
        sleep(Duration::from_millis(200)).await;

        assert!(
            socket.upgrade().is_none(),
            "o socket sobreviveu aos handles"
        );
        let antes = (servidor.refreshes(), servidor.channel_binds());
        sleep(Duration::from_millis(2500)).await;
        assert_eq!((servidor.refreshes(), servidor.channel_binds()), antes);
        servidor.parar().await;
    }

    #[tokio::test]
    async fn largar_o_caminho_sem_start_solta_o_socket() {
        with_fake_turn(HONEST, |servidor| async move {
            let caminho = RelayPath::open(&config(servidor), PRAZO).await.unwrap();
            let socket = Arc::downgrade(&caminho.socket);

            drop(caminho);
            sleep(Duration::from_millis(200)).await;

            assert!(socket.upgrade().is_none(), "o socket sobreviveu ao caminho");
        })
        .await;
    }
}
