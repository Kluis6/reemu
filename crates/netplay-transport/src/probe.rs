//! A sonda que escolhe o caminho da partida entre os candidatos dos dois lados (D209).
//!
//! Três palavras de 16 bytes, todas derivadas do nonce da sessão, passam pelo socket:
//!
//! - **sonda**: o próprio nonce, mandado a cada 200 ms para cada candidato remoto de uma classe
//!   que os dois lados publicaram;
//! - **resposta**: o nonce com o byte 0 XOR `0xff`, devolvida pelo mesmo caminho a cada sonda que
//!   chega de um candidato remoto conhecido;
//! - **escolha**: o nonce com o byte 1 XOR `0xff`, que o host manda pelo caminho escolhido.
//!
//! O caminho é do host; o convidado segue. Os dois lados sondam e respondem do mesmo jeito, mas só
//! o host fecha a escolha: a primeira resposta abre uma espera de 300 ms por uma classe melhor, na
//! ordem IPv6 direto > IPv4 direto > relay (uma resposta da melhor classe ainda possível encerra a
//! espera na hora), e então vem a carência de 500 ms, em que o host para de sondar, segue
//! respondendo sondas e manda a escolha a cada 100 ms. O convidado nunca fecha sozinho: devolve na
//! primeira escolha válida, apontando para o candidato remoto de onde ela veio (o relay do outro
//! lado, quando ela chega dentro de ChannelData), com o RTT que ele mesmo mediu para esse
//! candidato; sem RTT medido, sonda só esse candidato por mais 300 ms atrás de uma resposta.
//!
//! Os prazos contam do primeiro contato, qualquer sonda, resposta ou escolha de um candidato
//! remoto ou do canal no relay. Antes dele a sonda espera no máximo a paciência pedida, sondando
//! a cada 200 ms: o código da partida passa de mão em mão pelo chat, e os dois lados começam com
//! dezenas de segundos de diferença. Depois do contato, o host procura a primeira resposta por
//! 3 s; o convidado espera a escolha por 3,8 s (3 s de busca, 300 ms de espera e 500 ms de
//! carência do host).
//!
//! O relay só sonda relay com relay: o cliente TURN liga o canal ao candidato relay do outro lado
//! (o que também abre a permissão) e as três palavras vão e voltam dentro de ChannelData. Enquanto
//! o laço lê o socket, ele é o dono do socket para o cliente TURN: o STUN que chega do servidor
//! vai para a caixa de entrada do cliente com `try_send`.
//!
//! O laço lê o socket sozinho e separa o que chega pela origem, nunca pelo primeiro byte (o
//! cabeçalho curto do QUIC cai na mesma faixa do ChannelData). O que não é uma das três palavras
//! nem STUN do servidor TURN é descartado: um Initial do QUIC que chegue antes da hora é reenviado
//! pelo próprio QUIC. Ao devolver, o socket fica sem leitor nenhum, pronto para o próximo dono.

use std::net::SocketAddr;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use netplay::Role;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::time::{interval, sleep_until, Instant, MissedTickBehavior};

use crate::candidates::{
    canonical, send_address, usable, Candidate, CandidateKind, Relay, MAX_CANDIDATES,
};
use crate::stun::{is_stale_receive_error, RECV_BUFFER};
use crate::turn::TurnClient;

/// Tamanho da sonda, da resposta e da escolha: os 16 bytes do nonce da sessão.
pub const PROBE_BYTES: usize = 16;
/// Por quanto tempo o host procura a primeira resposta, contado do primeiro contato.
pub const PROBE_WINDOW: Duration = Duration::from_secs(3);
/// Intervalo entre as rodadas de sondas.
pub const PROBE_INTERVAL: Duration = Duration::from_millis(200);
/// Espera por uma classe melhor depois da primeira resposta (D209); é também quanto o convidado
/// sonda o candidato escolhido atrás de um RTT que ainda não mediu.
pub const BETTER_CLASS_WAIT: Duration = Duration::from_millis(300);
/// Quanto o host segue respondendo sondas e anunciando a escolha depois de escolher.
pub const PROBE_GRACE: Duration = Duration::from_millis(500);
/// Intervalo entre as escolhas que o host manda durante a carência.
pub const CHOICE_INTERVAL: Duration = Duration::from_millis(100);

/// O que a sonda precisa saber da partida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbeSpec {
    /// O nonce da sessão: a sonda, e a base da resposta e da escolha.
    pub nonce: [u8; PROBE_BYTES],
    /// O host escolhe o caminho; o convidado segue a escolha dele.
    pub role: Role,
    /// Quanto esperar pelo primeiro contato do outro lado. O teto de um ano só vale quando somar
    /// a espera ao relógio transbordaria.
    pub patience: Duration,
}

/// O caminho escolhido: o candidato remoto, o nosso candidato da mesma classe (o nosso relay,
/// quando a classe é relay) e o tempo de ida e volta.
///
/// O RTT é uma estimativa por baixo: as sondas são idênticas e saem a cada 200 ms, então uma
/// resposta é medida contra a sonda mais recente mandada ao candidato, e qualquer RTT acima de
/// 200 ms aparece como o tempo desde essa sonda. Zero quer dizer "não medido" (o convidado seguiu
/// uma escolha sem ter resposta daquele candidato).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selected {
    pub local: Candidate,
    pub remote: Candidate,
    pub rtt: Duration,
}

/// Sonda os candidatos remotos e devolve o caminho da partida: o host escolhe e anuncia, o
/// convidado segue o anúncio. `None` quando o outro lado não aparece dentro de
/// `spec.patience`, quando o host não recebe resposta em [`PROBE_WINDOW`] depois do primeiro
/// contato, quando o convidado não recebe a escolha em 3,8 s depois dele, ou na hora se nenhuma
/// classe puder ser sondada.
///
/// Uma classe só é sondada quando `local` e `remote` têm candidato dela: os dois lados escolhem
/// entre as mesmas classes. Candidatos que não recebem sonda (porta 0, não especificado, multicast,
/// broadcast) e os de família que o socket não alcança ficam de fora; os alvos diretos param em
/// [`MAX_CANDIDATES`]. O relay entra só com `relay` presente, um candidato relay em `local` e outro
/// em `remote` (o primeiro deles): o canal é ligado a ele durante a sonda, e a classe sai se a
/// ligação falhar. O convidado só segue uma escolha que chega de um desses alvos.
///
/// Recepção: um erro que fala de envio anterior (ICMP de porta fechada no Windows) é pulado;
/// outro erro encerra com `None`.
pub async fn probe(
    socket: Arc<UdpSocket>,
    spec: ProbeSpec,
    local: &[Candidate],
    remote: &[Candidate],
    relay: Option<&mut Relay>,
) -> Option<Selected> {
    let proprio = socket.local_addr().ok()?;
    let publicada = |kind: CandidateKind| local.iter().any(|c| c.kind == kind);
    let targets: Vec<Target> = remote
        .iter()
        .filter(|c| c.kind != CandidateKind::Relay && publicada(c.kind) && usable(c.addr))
        .filter_map(|c| {
            Some(Target {
                candidate: Candidate {
                    kind: c.kind,
                    addr: canonical(c.addr),
                },
                destination: send_address(proprio, c.addr)?,
                last_sent: None,
                rtt: None,
            })
        })
        .take(MAX_CANDIDATES)
        .collect();

    let (cliente, inbox, server) = match relay {
        Some(Relay {
            client,
            inbox,
            server,
            ..
        }) => (Some(client), Some(&*inbox), Some(*server)),
        None => (None, None, None),
    };
    let alvo_relay = remote
        .iter()
        .find(|c| c.kind == CandidateKind::Relay && usable(c.addr))
        .filter(|_| cliente.is_some() && publicada(CandidateKind::Relay))
        .map(|c| Candidate {
            kind: CandidateKind::Relay,
            addr: canonical(c.addr),
        });
    // A ligação do canal roda dentro do laço, que é quem alimenta a caixa de entrada do cliente.
    // O cliente entra na future e volta na saída dela, já com o canal ligado.
    let mut ligar = pin!(async move {
        let (cliente, par) = cliente.zip(alvo_relay)?;
        let resultado = cliente.channel_bind(par.addr).await;
        Some((cliente, resultado))
    });

    let mut estado = Prober {
        socket: &socket,
        role: spec.role,
        words: Words::new(spec.nonce),
        local,
        remote,
        targets,
        relay: RelayPath {
            server,
            inbox,
            target: alvo_relay,
            last_sent: None,
            rtt: None,
            bind: if alvo_relay.is_some() {
                Bind::Pending
            } else {
                Bind::Unused
            },
            frame: Vec::new(),
        },
        chosen: None,
        phase: Phase::Patience(until(spec.patience)),
        next_choice: None,
    };
    let mut rodadas = interval(PROBE_INTERVAL);
    rodadas.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut buf = [0u8; RECV_BUFFER];
    loop {
        if let Step::Finish(escolha) = estado.settle() {
            return escolha;
        }
        let sondando = !matches!(estado.phase, Phase::Grace(_));
        let anuncio = estado.next_choice;
        tokio::select! {
            () = sleep_until(estado.phase.deadline()) => {
                if let Step::Finish(escolha) = estado.expire() {
                    return escolha;
                }
            }
            () = sleep_until(anuncio.unwrap_or_else(Instant::now)), if anuncio.is_some() => {
                estado.announce().await;
            }
            _ = rodadas.tick(), if sondando => estado.send_round().await,
            ligado = &mut ligar, if matches!(estado.relay.bind, Bind::Pending) => {
                estado.relay.bind = match ligado {
                    Some((cliente, Ok(canal))) => Bind::Bound(cliente, canal),
                    Some((_, Err(erro))) => {
                        log::debug!("sonda: channel bind no relay falhou: {erro}");
                        Bind::Failed
                    }
                    None => Bind::Failed,
                };
                estado.send_relay_probe().await;
            }
            recebido = socket.recv_from(&mut buf) => match recebido {
                Ok((n, origem)) => {
                    if let Step::Finish(escolha) = estado.receive(&buf[..n], origem).await {
                        return escolha;
                    }
                }
                Err(erro) if is_stale_receive_error(&erro) => {}
                Err(erro) => {
                    log::debug!("sonda: recepção falhou: {erro}");
                    return None;
                }
            },
        }
    }
}

/// As três palavras da sonda, derivadas do nonce da sessão.
struct Words {
    probe: [u8; PROBE_BYTES],
    reply: [u8; PROBE_BYTES],
    choice: [u8; PROBE_BYTES],
}

/// Qual das três palavras chegou.
#[derive(Clone, Copy)]
enum Word {
    Probe,
    Reply,
    Choice,
}

impl Words {
    fn new(nonce: [u8; PROBE_BYTES]) -> Self {
        let mut reply = nonce;
        reply[0] ^= 0xff;
        let mut choice = nonce;
        choice[1] ^= 0xff;
        Words {
            probe: nonce,
            reply,
            choice,
        }
    }

    /// A palavra que `carga` é, conferida nos 16 bytes; `None` para qualquer outra coisa.
    fn classify(&self, carga: &[u8]) -> Option<Word> {
        if carga == self.probe {
            Some(Word::Probe)
        } else if carga == self.reply {
            Some(Word::Reply)
        } else if carga == self.choice {
            Some(Word::Choice)
        } else {
            None
        }
    }
}

/// Um candidato remoto direto que recebe sondas.
struct Target {
    candidate: Candidate,
    /// O endereço como o socket o alcança (IPv4 mapeado num socket dual-stack).
    destination: SocketAddr,
    last_sent: Option<Instant>,
    /// O RTT da resposta mais recente dele.
    rtt: Option<Duration>,
}

/// Fase do laço, cada uma com o instante em que acaba.
#[derive(Debug, Clone, Copy)]
enum Phase {
    /// Nenhum contato do outro lado ainda; no fim da paciência a sonda desiste.
    Patience(Instant),
    /// Host com contato e sem resposta; no fim da janela desiste.
    Searching(Instant),
    /// Host com resposta; espera uma classe melhor até o instante.
    Waiting(Instant),
    /// Host com o caminho escolhido; responde sondas e anuncia a escolha até o instante, e então
    /// devolve.
    Grace(Instant),
    /// Convidado com contato; espera a escolha do host até o instante, e então desiste.
    Following(Instant),
    /// Convidado com a escolha e sem RTT medido para ela; sonda só o escolhido até o instante.
    Measuring(Instant),
}

impl Phase {
    fn deadline(self) -> Instant {
        match self {
            Phase::Patience(fim)
            | Phase::Searching(fim)
            | Phase::Waiting(fim)
            | Phase::Grace(fim)
            | Phase::Following(fim)
            | Phase::Measuring(fim) => fim,
        }
    }
}

/// O que o laço faz depois de um evento.
enum Step {
    Continue,
    /// Devolve isto e larga o socket.
    Finish(Option<Selected>),
}

/// A ligação do canal TURN ao candidato relay do outro lado.
#[derive(Clone, Copy)]
enum Bind<'a> {
    /// A classe relay não é sondada.
    Unused,
    Pending,
    Bound(&'a TurnClient, u16),
    Failed,
}

/// O caminho pelo relay: o servidor (e a caixa de entrada do cliente, que o laço alimenta), o
/// candidato relay do outro lado e a ligação do canal a ele.
struct RelayPath<'a> {
    /// O servidor TURN como o socket o alcança.
    server: Option<SocketAddr>,
    inbox: Option<&'a mpsc::Sender<Vec<u8>>>,
    target: Option<Candidate>,
    last_sent: Option<Instant>,
    /// O RTT da resposta mais recente pelo relay.
    rtt: Option<Duration>,
    bind: Bind<'a>,
    /// Buffer do ChannelData, reaproveitado a cada envio.
    frame: Vec<u8>,
}

/// O caminho por onde um datagrama chegou e por onde a resposta volta.
#[derive(Clone, Copy)]
enum Via {
    /// Direto, da origem dada (na forma em que o socket a entregou).
    Direct(SocketAddr),
    /// Dentro de ChannelData, pelo servidor TURN.
    Relay,
}

/// Estado da sonda entre um evento e outro.
struct Prober<'a> {
    socket: &'a UdpSocket,
    role: Role,
    words: Words,
    local: &'a [Candidate],
    remote: &'a [Candidate],
    targets: Vec<Target>,
    relay: RelayPath<'a>,
    /// Host: a melhor resposta até aqui, e na carência a escolha. Convidado: a escolha do host.
    chosen: Option<Selected>,
    phase: Phase,
    /// Host na carência: quando sai a próxima escolha.
    next_choice: Option<Instant>,
}

impl Prober<'_> {
    /// A melhor classe que ainda pode responder; `None` quando não sobra nenhuma.
    fn best_possible(&self) -> Option<u8> {
        let relay = matches!(self.relay.bind, Bind::Pending | Bind::Bound(..))
            .then_some(rank(CandidateKind::Relay));
        self.targets
            .iter()
            .map(|alvo| rank(alvo.candidate.kind))
            .chain(relay)
            .min()
    }

    /// Antes de cada espera: sem escolha e sem classe possível, desiste; com uma resposta que
    /// nenhuma classe ainda possível supera, o host fecha a escolha na hora.
    fn settle(&mut self) -> Step {
        let possivel = self.best_possible();
        match (self.phase, self.chosen) {
            (Phase::Patience(_) | Phase::Searching(_) | Phase::Following(_), None)
                if possivel.is_none() =>
            {
                return Step::Finish(None)
            }
            (Phase::Waiting(_), Some(melhor))
                if possivel.is_none_or(|classe| rank(melhor.remote.kind) <= classe) =>
            {
                self.close();
            }
            _ => {}
        }
        Step::Continue
    }

    /// O prazo da fase chegou: sem contato, sem resposta ou sem escolha, desiste; a espera por
    /// classe melhor fecha a escolha; o fim da carência, ou da medição do convidado, devolve o
    /// escolhido.
    fn expire(&mut self) -> Step {
        match self.phase {
            Phase::Patience(_) | Phase::Searching(_) | Phase::Following(_) => Step::Finish(None),
            Phase::Waiting(_) => {
                self.close();
                Step::Continue
            }
            Phase::Grace(_) | Phase::Measuring(_) => Step::Finish(self.chosen),
        }
    }

    /// O host fecha a escolha: começa a carência, e a primeira escolha sai já.
    fn close(&mut self) {
        let agora = Instant::now();
        self.phase = Phase::Grace(agora + PROBE_GRACE);
        self.next_choice = Some(agora);
    }

    /// O primeiro contato do outro lado: a janela do host e a espera do convidado contam daqui.
    fn contact(&mut self) {
        if let Phase::Patience(_) = self.phase {
            let agora = Instant::now();
            self.phase = match self.role {
                Role::Host => Phase::Searching(agora + PROBE_WINDOW),
                Role::Guest => {
                    Phase::Following(agora + PROBE_WINDOW + BETTER_CLASS_WAIT + PROBE_GRACE)
                }
            };
        }
    }

    /// Uma rodada: a sonda crua para cada alvo direto e, com o canal ligado, dentro de ChannelData
    /// para o relay do outro lado; na medição do convidado, só para o escolhido.
    async fn send_round(&mut self) {
        let (fase, escolha) = (self.phase, self.chosen);
        for alvo in &mut self.targets {
            if !probing(fase, escolha, alvo.candidate) {
                continue;
            }
            alvo.last_sent = Some(Instant::now());
            if let Err(erro) = self
                .socket
                .send_to(&self.words.probe, alvo.destination)
                .await
            {
                log::debug!("sonda: envio a {} falhou: {erro}", alvo.candidate);
            }
        }
        self.send_relay_probe().await;
    }

    /// A sonda pelo relay, se o canal já está ligado e o relay ainda é sondado.
    async fn send_relay_probe(&mut self) {
        let sondado = self
            .relay
            .target
            .is_some_and(|alvo| probing(self.phase, self.chosen, alvo));
        if sondado && matches!(self.relay.bind, Bind::Bound(..)) {
            self.relay.last_sent = Some(Instant::now());
            let sonda = self.words.probe;
            self.send_through_relay(&sonda).await;
        }
    }

    /// O host anuncia a escolha pelo caminho escolhido e marca a próxima.
    async fn announce(&mut self) {
        self.next_choice = self.next_choice.map(|_| Instant::now() + CHOICE_INTERVAL);
        let Some(escolha) = self.chosen else {
            return;
        };
        let via = if escolha.remote.kind == CandidateKind::Relay {
            Via::Relay
        } else {
            let destino = self
                .targets
                .iter()
                .find(|alvo| alvo.candidate == escolha.remote)
                .map(|alvo| alvo.destination);
            match destino {
                Some(destino) => Via::Direct(destino),
                None => return,
            }
        };
        let palavra = self.words.choice;
        self.send_back(&palavra, via).await;
    }

    /// Manda `palavra` pelo caminho `via`: direto ao endereço, ou enquadrada no canal ligado.
    async fn send_back(&mut self, palavra: &[u8], via: Via) {
        match via {
            Via::Direct(destino) => {
                if let Err(erro) = self.socket.send_to(palavra, destino).await {
                    log::debug!("sonda: envio a {destino} falhou: {erro}");
                }
            }
            Via::Relay => self.send_through_relay(palavra).await,
        }
    }

    /// Enquadra `carga` no canal ligado e manda ao servidor TURN.
    async fn send_through_relay(&mut self, carga: &[u8]) {
        let (Bind::Bound(cliente, _), Some(servidor)) = (self.relay.bind, self.relay.server) else {
            return;
        };
        cliente.frame_channel_data(carga, &mut self.relay.frame);
        if self.relay.frame.is_empty() {
            return;
        }
        if let Err(erro) = self.socket.send_to(&self.relay.frame, servidor).await {
            log::debug!("sonda: envio pelo relay falhou: {erro}");
        }
    }

    /// Um datagrama do socket, separado pela origem: do servidor TURN, STUN vai para a caixa de
    /// entrada do cliente e ChannelData no canal ligado é uma palavra pelo relay; de um candidato
    /// remoto direto é uma palavra direta; o resto é descartado.
    async fn receive(&mut self, dados: &[u8], origem: SocketAddr) -> Step {
        let origem_canonica = canonical(origem);
        if self.relay.server.map(canonical) == Some(origem_canonica) {
            if TurnClient::is_stun(dados) {
                if let Some(caixa) = self.relay.inbox {
                    let _ = caixa.try_send(dados.to_vec());
                }
                return Step::Continue;
            }
            let Bind::Bound(_, ligado) = self.relay.bind else {
                return Step::Continue;
            };
            return match TurnClient::unframe_channel_data(dados) {
                Some((canal, carga)) if canal == ligado => self.payload(carga, Via::Relay).await,
                _ => Step::Continue,
            };
        }
        let conhecido = self
            .remote
            .iter()
            .any(|c| c.kind != CandidateKind::Relay && canonical(c.addr) == origem_canonica);
        if conhecido {
            self.payload(dados, Via::Direct(origem)).await
        } else {
            Step::Continue
        }
    }

    /// A carga de um datagrama de um caminho conhecido. Qualquer das três palavras é contato; a
    /// sonda é respondida pelo mesmo caminho, a resposta mede o RTT (e conta para a escolha do
    /// host), e a escolha é seguida pelo convidado.
    async fn payload(&mut self, carga: &[u8], via: Via) -> Step {
        let Some(palavra) = self.words.classify(carga) else {
            return Step::Continue;
        };
        self.contact();
        match palavra {
            Word::Probe => {
                let resposta = self.words.reply;
                self.send_back(&resposta, via).await;
                Step::Continue
            }
            Word::Reply => self.answered(via),
            Word::Choice => self.follow(via).await,
        }
    }

    /// Uma resposta a uma sonda nossa: o host a considera enquanto a escolha está aberta; o
    /// convidado que mede o escolhido devolve com ela.
    fn answered(&mut self, via: Via) -> Step {
        let Some((remoto, rtt)) = self.measure(via) else {
            return Step::Continue;
        };
        match (self.role, self.phase, self.chosen) {
            (Role::Host, Phase::Searching(_) | Phase::Waiting(_), _) => {
                self.record(remoto, rtt);
                Step::Continue
            }
            (Role::Guest, Phase::Measuring(_), Some(escolha)) if escolha.remote == remoto => {
                Step::Finish(Some(Selected { rtt, ..escolha }))
            }
            _ => Step::Continue,
        }
    }

    /// O alvo sondado que respondeu por `via` e o RTT desde a sonda mais recente mandada a ele,
    /// que fica guardado no alvo.
    fn measure(&mut self, via: Via) -> Option<(Candidate, Duration)> {
        let agora = Instant::now();
        match via {
            Via::Direct(origem) => {
                let origem = canonical(origem);
                let alvo = self
                    .targets
                    .iter_mut()
                    .find(|alvo| alvo.candidate.addr == origem)?;
                let rtt = agora.saturating_duration_since(alvo.last_sent?);
                alvo.rtt = Some(rtt);
                Some((alvo.candidate, rtt))
            }
            Via::Relay => {
                let alvo = self.relay.target?;
                let rtt = agora.saturating_duration_since(self.relay.last_sent?);
                self.relay.rtt = Some(rtt);
                Some((alvo, rtt))
            }
        }
    }

    /// Host: guarda a resposta se ela é a primeira ou de classe melhor; a primeira abre a espera
    /// por classe melhor.
    fn record(&mut self, remoto: Candidate, rtt: Duration) {
        let Some(nosso) = self.local_of(remoto.kind) else {
            return;
        };
        let melhora = self
            .chosen
            .is_none_or(|melhor| rank(remoto.kind) < rank(melhor.remote.kind));
        if melhora {
            self.chosen = Some(Selected {
                local: nosso,
                remote: remoto,
                rtt,
            });
        }
        if let Phase::Searching(_) = self.phase {
            self.phase = Phase::Waiting(Instant::now() + BETTER_CLASS_WAIT);
        }
    }

    /// Convidado: segue a escolha que chegou por `via`, se ela vem de um alvo sondado. Com RTT
    /// medido para o escolhido, devolve na hora; sem, sonda só ele por [`BETTER_CLASS_WAIT`].
    async fn follow(&mut self, via: Via) -> Step {
        if self.role != Role::Guest || !matches!(self.phase, Phase::Following(_)) {
            return Step::Continue;
        }
        let seguido = match via {
            Via::Direct(origem) => {
                let origem = canonical(origem);
                self.targets
                    .iter()
                    .find(|alvo| alvo.candidate.addr == origem)
                    .map(|alvo| (alvo.candidate, alvo.rtt))
            }
            Via::Relay => self.relay.target.map(|alvo| (alvo, self.relay.rtt)),
        };
        let Some((remoto, rtt)) = seguido else {
            return Step::Continue;
        };
        let Some(nosso) = self.local_of(remoto.kind) else {
            return Step::Continue;
        };
        let escolha = Selected {
            local: nosso,
            remote: remoto,
            rtt: rtt.unwrap_or(Duration::ZERO),
        };
        self.chosen = Some(escolha);
        if rtt.is_some() {
            return Step::Finish(Some(escolha));
        }
        self.phase = Phase::Measuring(Instant::now() + BETTER_CLASS_WAIT);
        self.send_round().await;
        Step::Continue
    }

    /// O nosso primeiro candidato da classe.
    fn local_of(&self, kind: CandidateKind) -> Option<Candidate> {
        self.local.iter().find(|c| c.kind == kind).copied()
    }
}

/// Se `alvo` recebe sondas na fase: ninguém na carência do host, só o escolhido na medição do
/// convidado, todos no resto.
fn probing(fase: Phase, escolha: Option<Selected>, alvo: Candidate) -> bool {
    match fase {
        Phase::Grace(_) => false,
        Phase::Measuring(_) => escolha.is_some_and(|escolha| escolha.remote == alvo),
        _ => true,
    }
}

/// O instante daqui a `espera`; uma espera grande demais para o relógio vira um ano.
fn until(espera: Duration) -> Instant {
    let agora = Instant::now();
    agora
        .checked_add(espera)
        .unwrap_or_else(|| agora + Duration::from_secs(365 * 24 * 60 * 60))
}

/// A posição da classe na ordem de preferência: menor é melhor.
fn rank(kind: CandidateKind) -> u8 {
    match kind {
        CandidateKind::Direct6 => 0,
        CandidateKind::Direct4 => 1,
        CandidateKind::Relay => 2,
    }
}
