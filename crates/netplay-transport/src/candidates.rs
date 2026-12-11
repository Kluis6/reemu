//! Candidatos de caminho da partida: o tipo, o texto que vai no código de conexão, o parse dos
//! candidatos do outro jogador e o levantamento dos nossos.
//!
//! Um candidato é um endereço por onde o outro jogador pode tentar nos alcançar, com a classe do
//! caminho: direto por IPv6, direto por IPv4, ou pelo relay TURN. No texto ele é
//! `d6:[endereço]:porta`, `d4:a.b.c.d:porta` ou `relay:` seguido do endereço de relay (IPv4, ou
//! IPv6 entre colchetes). Todo endereço é guardado na forma canônica: um IPv4 escrito como IPv6
//! (`::ffff:a.b.c.d`) vira o IPv4 que é.
//!
//! O levantamento junta os endereços locais (o truque do `connect` UDP, sem mandar nada), os
//! refletidos que os servidores STUN veem e o endereço de relay que o TURN aloca, tudo dentro de
//! um orçamento de tempo. Enquanto ele dura, uma task é a única leitora do socket da partida e
//! entrega o STUN de cada servidor à caixa de entrada da transação daquele servidor; ela sai antes
//! de o levantamento devolver.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use core_ipc::RelayCredentials;
use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio::time::{timeout_at, Instant};

use crate::stun::{is_stale_receive_error, reflexive_address_with_inbox, RECV_BUFFER};
use crate::turn::TurnClient;

/// Teto de candidatos aceitos do outro jogador.
pub const MAX_CANDIDATES: usize = 16;

/// Capacidade de cada caixa de entrada: cheia, a mensagem é descartada e o reenvio da transação
/// cobre.
const INBOX_CAPACITY: usize = 32;
/// Destinos do truque do `connect`: os DNS públicos do Google, que nunca recebem nada.
const ROUTE_PROBE_V6: Ipv6Addr = Ipv6Addr::new(0x2001, 0x4860, 0x4860, 0, 0, 0, 0, 0x8888);
const ROUTE_PROBE_V4: Ipv4Addr = Ipv4Addr::new(8, 8, 8, 8);
const ROUTE_PROBE_PORT: u16 = 53;

/// A classe do caminho, na ordem de preferência da sonda (D209).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CandidateKind {
    /// Direto por IPv6.
    Direct6,
    /// Direto por IPv4.
    Direct4,
    /// Pelo relay TURN: o endereço é o de relay, alocado no servidor.
    Relay,
}

impl CandidateKind {
    fn tag(self) -> &'static str {
        match self {
            CandidateKind::Direct6 => "d6",
            CandidateKind::Direct4 => "d4",
            CandidateKind::Relay => "relay",
        }
    }
}

/// Um endereço por onde o outro jogador pode tentar nos alcançar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    pub kind: CandidateKind,
    pub addr: SocketAddr,
}

/// Texto que não é candidato: prefixo desconhecido, endereço sem porta ou que não parseia,
/// família que não bate com o prefixo, ou endereço que não recebe sonda.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("candidato inválido")]
pub struct CandidateParseError;

impl fmt::Display for Candidate {
    /// `d6:[endereço]:porta`, `d4:a.b.c.d:porta` ou `relay:` seguido do endereço.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.kind.tag(), self.addr)
    }
}

impl FromStr for Candidate {
    type Err = CandidateParseError;

    /// Lê o texto do [`fmt::Display`]. O endereço vira canônico antes de tudo; depois `d6` exige
    /// IPv6 e `d4` exige IPv4 (um `d4:[::ffff:a.b.c.d]:p` passa, um `d6` com IPv4 mapeado não), e
    /// o endereço tem de receber sonda: porta diferente de 0, nem não especificado, nem multicast,
    /// nem broadcast. Loopback passa.
    fn from_str(texto: &str) -> Result<Self, Self::Err> {
        let (prefixo, endereco) = texto.split_once(':').ok_or(CandidateParseError)?;
        let addr = endereco
            .parse::<SocketAddr>()
            .map(canonical)
            .map_err(|_| CandidateParseError)?;
        let kind = match (prefixo, addr.ip()) {
            ("d6", IpAddr::V6(_)) => CandidateKind::Direct6,
            ("d4", IpAddr::V4(_)) => CandidateKind::Direct4,
            ("relay", _) => CandidateKind::Relay,
            _ => return Err(CandidateParseError),
        };
        if !usable(addr) {
            return Err(CandidateParseError);
        }
        Ok(Self { kind, addr })
    }
}

impl Candidate {
    /// O [`FromStr`] sem o erro: `None` para o que não é candidato.
    pub fn parse(s: &str) -> Option<Self> {
        s.parse().ok()
    }
}

/// Candidatos do outro jogador, na ordem em que vieram: ignora o texto que não é candidato
/// (ver [`Candidate::parse`]) e fica com os [`MAX_CANDIDATES`] primeiros válidos.
pub fn parse_candidates(raw: &[String]) -> Vec<Candidate> {
    raw.iter()
        .filter_map(|texto| Candidate::parse(texto))
        .take(MAX_CANDIDATES)
        .collect()
}

/// Os endereços locais desta máquina com `port`: no máximo um IPv6 e um IPv4, nessa ordem.
///
/// O truque do `connect` UDP: um socket descartável conectado a `[2001:4860:4860::8888]:53` e
/// outro a `8.8.8.8:53` (nada é mandado; o sistema só escolhe a rota) dizem, pelo `local_addr`,
/// qual endereço sai para a internet. Uma família sem rota não dá candidato. Nunca devolve
/// loopback, não especificado, IPv6 de enlace local nem porta 0.
pub fn local_addresses(port: u16) -> Vec<Candidate> {
    let rotas = [
        (
            CandidateKind::Direct6,
            SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)),
            SocketAddr::from((ROUTE_PROBE_V6, ROUTE_PROBE_PORT)),
        ),
        (
            CandidateKind::Direct4,
            SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
            SocketAddr::from((ROUTE_PROBE_V4, ROUTE_PROBE_PORT)),
        ),
    ];
    rotas
        .into_iter()
        .filter_map(|(kind, origem, destino)| {
            let descartavel = std::net::UdpSocket::bind(origem).ok()?;
            descartavel.connect(destino).ok()?;
            let ip = descartavel.local_addr().ok()?.ip().to_canonical();
            let candidato = Candidate {
                kind,
                addr: SocketAddr::new(ip, port),
            };
            let aceito = kind_of(candidato.addr) == kind
                && usable(candidato.addr)
                && !ip.is_loopback()
                && !matches!(ip, IpAddr::V6(v6) if v6.is_unicast_link_local());
            aceito.then_some(candidato)
        })
        .collect()
}

/// O relay alocado no TURN, com o que o próximo dono do socket precisa para servi-lo.
///
/// O cliente recebe pela caixa de entrada e nunca lê o socket: quem lê (a sonda, depois o socket
/// de relay da partida) põe em `inbox`, com `try_send`, todo datagrama STUN vindo de `server`, e
/// agenda o `Refresh` na metade de `lifetime` (ver [`TurnClient`]).
pub struct Relay {
    pub client: TurnClient,
    /// A ponta de envio da caixa de entrada do cliente.
    pub inbox: mpsc::Sender<Vec<u8>>,
    /// O servidor como o socket o alcança: num socket dual-stack um IPv4 vem mapeado
    /// (`::ffff:a.b.c.d`). Compare origens com `to_canonical` dos dois lados.
    pub server: SocketAddr,
    /// O endereço de relay, canônico: é o que o outro jogador recebe como candidato.
    pub relayed: SocketAddr,
    /// Quanto a alocação vive sem `Refresh`.
    pub lifetime: Duration,
}

/// O que o levantamento achou: os candidatos na ordem IPv6 direto, IPv4 direto, relay, e o relay.
#[derive(Default)]
pub struct Gathered {
    pub candidates: Vec<Candidate>,
    pub relay: Option<Relay>,
}

/// Levanta os candidatos do socket da partida em até `budget`, resolução de nomes incluída.
///
/// - Locais: [`local_addresses`] com a porta do socket, só da família que o socket alcança (um
///   socket IPv4 não publica IPv6).
/// - Refletidos: um Binding por servidor de `stun_servers` (`host:porta`), todos ao mesmo tempo.
///   Um refletido igual a um local ou a outro refletido sai uma vez só.
/// - Relay: as `urls` de `relay` (`turn:host:porta`, com `?transport=udp` opcional; `turns:` e
///   outro transporte são pulados) são tentadas em ordem até uma alocar, cada uma com uma fatia
///   igual do que resta do orçamento. O cliente guarda `budget` como prazo das transações seguintes
///   (`channel_bind`, `refresh`).
///
/// Cada nome resolve para o primeiro endereço que o sistema der, IPv4 primeiro quando há os dois; o
/// que não resolve no prazo é pulado. Com `relay_only` só o relay é publicado e o STUN nem é
/// consultado, mas a alocação acontece do mesmo jeito.
///
/// Enquanto dura, uma task é a única leitora do socket: o STUN de cada servidor vai para a caixa
/// da transação daquele servidor (para todas, quando dois servidores resolvem para o mesmo
/// endereço), e o resto é descartado. Ela é abortada e esperada antes do retorno, e o socket volta
/// sem leitor nenhum; um levantamento cancelado no meio também a aborta.
pub async fn gather(
    socket: Arc<UdpSocket>,
    stun_servers: &[String],
    relay: Option<&RelayCredentials>,
    relay_only: bool,
    budget: Duration,
) -> Gathered {
    let prazo = Instant::now() + budget;
    let Ok(proprio) = socket.local_addr() else {
        return Gathered::default();
    };
    let stun_nomes: &[String] = if relay_only { &[] } else { stun_servers };
    let turn_nomes = relay
        .map(|credenciais| credenciais.urls.iter().filter_map(|url| turn_host(url)))
        .into_iter()
        .flatten();
    let nomes: Vec<String> = stun_nomes
        .iter()
        .map(String::as_str)
        .chain(turn_nomes)
        .map(str::to_owned)
        .collect();
    let enderecos = resolve_all(nomes, prazo).await;
    let (stun_enderecos, turn_enderecos) = enderecos.split_at(stun_nomes.len());

    let mut rotas = Vec::new();
    let stun = inboxes(proprio, stun_enderecos, &mut rotas);
    let turn = inboxes(proprio, turn_enderecos, &mut rotas);
    // Num JoinSet, a task leitora é abortada também se o levantamento for cancelado no meio.
    let mut leitor = JoinSet::new();
    leitor.spawn(route_stun(Arc::clone(&socket), rotas));

    let mut bindings = JoinSet::new();
    for (ordem, (servidor, _, mut entrada)) in stun.into_iter().enumerate() {
        let socket = Arc::clone(&socket);
        let restante = prazo.saturating_duration_since(Instant::now());
        bindings.spawn(async move {
            let refletido = reflexive_address_with_inbox(&socket, &mut entrada, servidor, restante);
            (ordem, refletido.await.ok())
        });
    }
    let refletir = async {
        let mut refletidos = Vec::new();
        while let Some(feito) = bindings.join_next().await {
            if let Ok((ordem, Some(endereco))) = feito {
                refletidos.push((ordem, endereco));
            }
        }
        refletidos.sort_unstable_by_key(|(ordem, _)| *ordem);
        refletidos
    };
    let alocar = async {
        let credenciais = relay?;
        allocate_first(&socket, turn, credenciais, prazo, budget).await
    };
    let (refletidos, relay) = tokio::join!(refletir, alocar);
    leitor.abort_all();
    // Esperar a task garante que ela não lê mais nada depois do retorno.
    while leitor.join_next().await.is_some() {}

    let mut candidates = Vec::new();
    if !relay_only {
        let locais = local_addresses(proprio.port())
            .into_iter()
            .filter(|local| send_address(proprio, local.addr).is_some());
        let refletidos = refletidos
            .into_iter()
            .map(|(_, endereco)| canonical(endereco))
            .filter(|endereco| usable(*endereco))
            .map(|addr| Candidate {
                kind: kind_of(addr),
                addr,
            });
        let achados: Vec<Candidate> = locais.chain(refletidos).collect();
        for classe in [CandidateKind::Direct6, CandidateKind::Direct4] {
            for candidato in achados.iter().filter(|c| c.kind == classe) {
                if !candidates.contains(candidato) {
                    candidates.push(*candidato);
                }
            }
        }
    }
    if let Some(relay) = &relay {
        candidates.push(Candidate {
            kind: CandidateKind::Relay,
            addr: relay.relayed,
        });
    }
    Gathered { candidates, relay }
}

/// Um servidor do levantamento: o endereço com que o socket o alcança e a caixa de entrada.
type Server = (SocketAddr, mpsc::Sender<Vec<u8>>, mpsc::Receiver<Vec<u8>>);

/// Cria a caixa de entrada de cada servidor resolvido e alcançável e registra a rota dela (origem
/// canônica e ponta de envio) para o leitor.
fn inboxes(
    proprio: SocketAddr,
    enderecos: &[Option<SocketAddr>],
    rotas: &mut Vec<(SocketAddr, mpsc::Sender<Vec<u8>>)>,
) -> Vec<Server> {
    enderecos
        .iter()
        .filter_map(|endereco| send_address(proprio, (*endereco)?))
        .map(|servidor| {
            let (caixa, entrada) = mpsc::channel(INBOX_CAPACITY);
            rotas.push((canonical(servidor), caixa.clone()));
            (servidor, caixa, entrada)
        })
        .collect()
}

/// Tenta os servidores TURN em ordem até um alocar. Cada tentativa tem uma fatia igual do que
/// resta até `prazo`, para um servidor mudo não comer o orçamento dos seguintes.
async fn allocate_first(
    socket: &Arc<UdpSocket>,
    servidores: Vec<Server>,
    credenciais: &RelayCredentials,
    prazo: Instant,
    budget: Duration,
) -> Option<Relay> {
    let mut restantes = servidores.len();
    for (servidor, caixa, entrada) in servidores {
        let agora = Instant::now();
        let fatia = prazo.saturating_duration_since(agora) / u32::try_from(restantes).ok()?;
        restantes -= 1;
        if fatia.is_zero() {
            return None;
        }
        let tentativa = TurnClient::allocate_with_inbox(
            Arc::clone(socket),
            entrada,
            servidor,
            &credenciais.username,
            &credenciais.credential,
            budget,
        );
        match timeout_at(agora + fatia, tentativa).await {
            Ok(Ok((client, alocacao))) if usable(alocacao.relayed) => {
                return Some(Relay {
                    client,
                    inbox: caixa,
                    server: servidor,
                    relayed: canonical(alocacao.relayed),
                    lifetime: alocacao.lifetime,
                });
            }
            Ok(Ok(_)) => log::debug!("turn {servidor}: endereço de relay inutilizável"),
            Ok(Err(erro)) => log::debug!("turn {servidor}: {erro}"),
            Err(_) => log::debug!("turn {servidor}: sem alocação em {fatia:?}"),
        }
    }
    None
}

/// O leitor único do socket durante o levantamento: cada datagrama STUN vai para todas as caixas
/// registradas na origem dele, com `try_send` (cheia ou fechada, a caixa só deixa de receber
/// aquela mensagem). O resto é descartado. Erros de recepção que falam de envios anteriores
/// (ICMP de porta fechada no Windows) são pulados; outro erro encerra a leitura, e as transações
/// esgotam o prazo delas.
async fn route_stun(socket: Arc<UdpSocket>, rotas: Vec<(SocketAddr, mpsc::Sender<Vec<u8>>)>) {
    let mut buf = [0u8; RECV_BUFFER];
    loop {
        let (n, origem) = match socket.recv_from(&mut buf).await {
            Ok(chegada) => chegada,
            Err(erro) if is_stale_receive_error(&erro) => continue,
            Err(erro) => {
                log::debug!("levantamento: recepção falhou: {erro}");
                return;
            }
        };
        let dados = &buf[..n];
        if !TurnClient::is_stun(dados) {
            continue;
        }
        let origem = canonical(origem);
        for (servidor, caixa) in &rotas {
            if *servidor == origem {
                let _ = caixa.try_send(dados.to_vec());
            }
        }
    }
}

/// Resolve os nomes ao mesmo tempo; o que não resolver até `prazo` fica `None`.
async fn resolve_all(nomes: Vec<String>, prazo: Instant) -> Vec<Option<SocketAddr>> {
    let mut enderecos = vec![None; nomes.len()];
    let mut tarefas = JoinSet::new();
    for (ordem, nome) in nomes.into_iter().enumerate() {
        tarefas.spawn(async move { (ordem, first_address(nome).await) });
    }
    let _ = timeout_at(prazo, async {
        while let Some(feito) = tarefas.join_next().await {
            if let Ok((ordem, endereco)) = feito {
                enderecos[ordem] = endereco;
            }
        }
    })
    .await;
    enderecos
}

/// O primeiro IPv4 que `nome` (`host:porta`) resolve, ou o primeiro IPv6 se não houver IPv4.
pub(crate) async fn first_address(nome: String) -> Option<SocketAddr> {
    let mut ipv6 = None;
    for endereco in tokio::net::lookup_host(nome).await.ok()? {
        if endereco.is_ipv4() {
            return Some(endereco);
        }
        ipv6.get_or_insert(endereco);
    }
    ipv6
}

/// O `host:porta` de uma URL `turn:host:porta[?transport=udp]`; `None` para `turns:` (TLS), para
/// outro transporte e para qualquer outro parâmetro.
fn turn_host(url: &str) -> Option<&str> {
    let resto = url.strip_prefix("turn:")?;
    let endereco = match resto.split_once('?') {
        None => resto,
        Some((endereco, consulta)) if consulta.eq_ignore_ascii_case("transport=udp") => endereco,
        Some(_) => return None,
    };
    (!endereco.is_empty()).then_some(endereco)
}

/// O endereço com o IP na forma canônica (`::ffff:a.b.c.d` vira `a.b.c.d`).
pub(crate) fn canonical(addr: SocketAddr) -> SocketAddr {
    SocketAddr::new(addr.ip().to_canonical(), addr.port())
}

/// Diz se o endereço pode receber uma sonda: porta diferente de 0 e IP que não é não
/// especificado, multicast nem broadcast. Loopback passa.
pub(crate) fn usable(addr: SocketAddr) -> bool {
    let ip = addr.ip().to_canonical();
    let broadcast = matches!(ip, IpAddr::V4(v4) if v4.is_broadcast());
    addr.port() != 0 && !ip.is_unspecified() && !ip.is_multicast() && !broadcast
}

/// O endereço com que um socket de endereço local `local` alcança `addr`: num socket IPv6 (o
/// dual-stack da partida) um IPv4 vai mapeado (`::ffff:a.b.c.d`), que é como o Windows aceita;
/// num socket IPv4, um IPv6 não tem caminho.
pub(crate) fn send_address(local: SocketAddr, addr: SocketAddr) -> Option<SocketAddr> {
    let ip = match (local.ip(), addr.ip().to_canonical()) {
        (IpAddr::V4(_), IpAddr::V6(_)) => return None,
        (IpAddr::V6(_), IpAddr::V4(v4)) => IpAddr::V6(v4.to_ipv6_mapped()),
        (_, ip) => ip,
    };
    Some(SocketAddr::new(ip, addr.port()))
}

/// A classe direta da família do endereço canônico.
fn kind_of(addr: SocketAddr) -> CandidateKind {
    match addr.ip().to_canonical() {
        IpAddr::V6(_) => CandidateKind::Direct6,
        IpAddr::V4(_) => CandidateKind::Direct4,
    }
}
