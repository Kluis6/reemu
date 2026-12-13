//! A task do assento: uma task do tokio por assento, dona do `Rtc` do `str0m`, do envio e da
//! recepção pelo relay ([`RelayIo`]) e da manutenção da alocação ([`Upkeep`]).
//!
//! O laço segue a regra do `str0m` ("Run loop", <https://docs.rs/str0m/0.26.0/str0m/#run-loop>):
//! cada mutação do `Rtc` (hora, datagrama, escrita no canal) é seguida de `poll_output` até o
//! `Output::Timeout`. Cada `Transmit` sai por [`RelayIo::send`] para o par dele (o `source` é
//! sempre o endereço de relay, base do único candidato local); o `Timeout` arma o relógio. Entre
//! uma volta e outra, um `select!` espera o que vier primeiro: o relógio (`Input::Timeout`), um
//! datagrama do relay (`Input::Receive`, com o endereço de relay como destino), um comando do
//! handle ou a falha da manutenção.
//!
//! O canal do controle é o primeiro que abre com o rótulo [`PAD_CHANNEL_LABEL`]; ao abrir, sai o
//! [`SeatEvent::Connected`]. No host, cada mensagem desse canal passa pelo teto de taxa, pela
//! leitura do formato e pela porta de sequência, e a aceita vai, com a hora em que foi aceita,
//! para o `watch` que o leitor do controle lê (`PadReader`, por trás de `latest_pad`). No
//! convidado, a partir da conexão, o estado atual sai a cada `send` com estado diferente do último
//! mandado e, com o controle parado, a cada `keepalive`; a sequência começa em 1 e anda a cada
//! mensagem que sai, keepalive incluído, então um keepalive passa pela porta de sequência do host
//! e renova a hora do estado aceito: um botão segurado não envelhece.
//!
//! O assento acaba pelo primeiro motivo que aparecer ([`CloseReason`]): os prazos ([`Deadlines`]:
//! conexão, silêncio do host, teto de duração), a manutenção da alocação ou o socket do relay que
//! param (`RelayLost`), o `str0m` que dá a conexão, o canal do controle ou o ICE por encerrados
//! (`PeerClosed`), ou o handle que pede o fim ou some (`Local`). Os prazos são conferidos a cada
//! volta do laço, contra o mesmo relógio monotônico que o `Rtc` recebe; o relógio do laço acorda
//! no mais próximo deles. No fim, o host solta o controle (`latest_pad` volta a `None`) antes de o
//! `Closed` sair, e a task acaba levando junto o dono do socket e a manutenção.
//!
//! Nada daqui escreve em log o SDP, as credenciais ou endereços: só eventos, em DEBUG.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use str0m::channel::{ChannelData, ChannelId};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc};
use tokio::sync::watch;
use tokio::time;

use crate::error::SeatError;
use crate::gate::{RateCap, SeqGate};
use crate::pad::{
    decode, decode_rumble, encode, encode_rumble, PadMessage, PadState, RumbleMessage, RumbleState,
};
use crate::relay::{RelayIo, Upkeep};
use crate::seat::{
    Applied, CloseReason, Command, DriverLink, SeatEvent, SeatOptions, PAD_CHANNEL_LABEL,
};

/// Piso do `keepalive` do convidado: com zero, o laço mandaria o estado a cada volta do relógio.
const PISO_DO_KEEPALIVE: Duration = Duration::from_millis(20);
/// Intervalo mínimo entre atualizações não-zero de vibração (~30 Hz).
const RUMBLE_MIN_INTERVAL: Duration = Duration::from_millis(33);
/// Keepalive de vibração enquanto os motores estiverem ligados (menor que a janela de 350 ms do navegador).
const RUMBLE_KEEPALIVE: Duration = Duration::from_millis(200);

/// Um `Rtc` com o endereço de relay como único candidato local (`Candidate::relayed`: a base é o
/// próprio endereço de relay, e todo `Transmit` sai com ele como `source`). `local` é o endereço
/// do socket que fala com o servidor TURN. O candidato entra antes da oferta ou da resposta, que
/// o levam escrito (os candidatos vão dentro do SDP, sem trickle).
pub(crate) fn relay_rtc(relayed: SocketAddr, local: SocketAddr) -> Result<Rtc, SeatError> {
    crate::ensure_crypto();
    let mut rtc = Rtc::builder().build(Instant::now());
    let candidato = Candidate::relayed(relayed, local, "udp").map_err(|_| SeatError::Rtc)?;
    if rtc.add_local_candidate(candidato).is_none() {
        return Err(SeatError::Rtc);
    }
    settle(&mut rtc)?;
    Ok(rtc)
}

/// Esgota a saída de um `Rtc` que ainda não conhece a outra ponta (nada a mandar a ninguém),
/// para a próxima mutação vir depois de um esgotamento, como o `str0m` pede.
pub(crate) fn settle(rtc: &mut Rtc) -> Result<(), SeatError> {
    loop {
        match rtc.poll_output() {
            Ok(Output::Timeout(_)) => return Ok(()),
            Ok(_) => {}
            Err(_) => return Err(SeatError::Rtc),
        }
    }
}

/// O lado do assento: o que muda entre host e convidado.
pub(crate) enum Role {
    Host(HostSide),
    Guest(GuestSide),
}

/// O host recebe o controle e envia comandos de vibração.
pub(crate) struct HostSide {
    /// O teto de taxa, antes da leitura: o que passa dele nem é lido.
    rate: RateCap,
    gate: SeqGate,
    /// O último estado aceito e a hora em que foi aceito, lidos pelo `PadReader`.
    pad: watch::Sender<Option<Applied>>,
    /// Estado de vibração desejado pelo emulador para esta porta.
    current_rumble: RumbleState,
    /// Último estado de vibração efetivamente escrito no data channel.
    last_sent_rumble: Option<RumbleState>,
    /// Sequência monotônica das mensagens de vibração.
    rumble_seq: u32,
    /// Momento do último envio de vibração.
    last_rumble_sent_at: Option<Instant>,
    /// Próximo envio pendente (throttle ou keepalive enquanto vibrando).
    next_rumble_at: Option<Instant>,
}

impl HostSide {
    /// `max_rate` mensagens por segundo no canal do controle, com o balde de
    /// [`rajada_do_teto`], a contar de `now`.
    pub(crate) fn new(pad: watch::Sender<Option<Applied>>, max_rate: u32, now: Instant) -> Self {
        Self {
            rate: RateCap::new(max_rate, rajada_do_teto(max_rate), now),
            gate: SeqGate::default(),
            pad,
            current_rumble: RumbleState::default(),
            last_sent_rumble: None,
            rumble_seq: 1,
            last_rumble_sent_at: None,
            next_rumble_at: None,
        }
    }
}

/// O balde do teto de taxa do host: meio segundo de mensagens, com pelo menos uma ficha quando o
/// teto não é zero.
///
/// O balde guarda as mais antigas de um grupo e descarta as que vêm depois, e a mais nova é a que
/// importa: um balde curto demais faria um atraso comum da rede (que entrega de uma vez o que
/// segurou) jogar fora o estado atual. Meio segundo deixa passar inteiro um atraso de 2 s a 60
/// mensagens por segundo e limita uma rajada a `max_rate / 2` mensagens de uma vez.
fn rajada_do_teto(max_rate: u32) -> u32 {
    if max_rate == 0 {
        0
    } else {
        (max_rate / 2).max(1)
    }
}

/// O convidado manda o controle e pode receber vibração do host.
pub(crate) struct GuestSide {
    /// O estado mais novo pedido pelo handle (o neutro até o primeiro `send`).
    current: PadState,
    /// O último estado que saiu, para não mandar de novo um `send` igual.
    last_sent: Option<PadState>,
    /// A sequência da próxima mensagem.
    next_seq: u32,
    keepalive: Duration,
    /// Quando o estado atual sai de novo se nada mudar; `None` antes da conexão.
    next_keepalive: Option<Instant>,
    /// Porta de sequência para mensagens de vibração recebidas do host.
    rumble_gate: SeqGate,
    /// Último estado de vibração aceito do host.
    rumble: watch::Sender<Option<RumbleState>>,
}

impl GuestSide {
    /// `keepalive` abaixo de [`PISO_DO_KEEPALIVE`] vale o piso.
    pub(crate) fn new(keepalive: Duration, rumble: watch::Sender<Option<RumbleState>>) -> Self {
        Self {
            current: PadState::default(),
            last_sent: None,
            next_seq: 1,
            keepalive: keepalive.max(PISO_DO_KEEPALIVE),
            next_keepalive: None,
            rumble_gate: SeqGate::default(),
            rumble,
        }
    }
}

/// Os prazos do assento, no relógio da task (o `Instant` monotônico que o `Rtc` também recebe).
///
/// Até o canal do controle abrir vale só o prazo de conexão. Na abertura ele sai e entram o teto
/// de duração e, no host, o silêncio, que cada mensagem do canal do controle empurra para a
/// frente. Uma duração zero vence na primeira volta do laço depois de começar a contar; uma que
/// não cabe num `Instant` nunca vence.
pub(crate) struct Deadlines {
    silence_timeout: Duration,
    max_duration: Duration,
    /// Antes da conexão: quando o assento desiste de conectar.
    connect: Option<Instant>,
    /// Host conectado: quando o silêncio fecha o assento.
    silence: Option<Instant>,
    /// Depois da conexão: o teto de duração.
    max: Option<Instant>,
    /// Este lado conta o silêncio (o host, depois da conexão).
    listening: bool,
}

impl Deadlines {
    /// Os prazos de `options`, com o de conexão contado de `start` (o começo de `accept` ou de
    /// `start`).
    pub(crate) fn new(options: &SeatOptions, start: Instant) -> Self {
        Self {
            silence_timeout: options.silence_timeout,
            max_duration: options.max_duration,
            connect: start.checked_add(options.connect_timeout),
            silence: None,
            max: None,
            listening: false,
        }
    }

    /// O canal do controle abriu em `now`; `listens` diz se este lado conta o silêncio.
    fn connected(&mut self, now: Instant, listens: bool) {
        self.connect = None;
        self.max = now.checked_add(self.max_duration);
        self.listening = listens;
        self.heard(now);
    }

    /// Chegou uma mensagem no canal do controle em `now`: o silêncio recomeça.
    fn heard(&mut self, now: Instant) {
        if self.listening {
            self.silence = now.checked_add(self.silence_timeout);
        }
    }

    /// O prazo mais próximo, se houver algum.
    fn next(&self) -> Option<Instant> {
        [self.connect, self.silence, self.max]
            .into_iter()
            .flatten()
            .min()
    }

    /// O motivo do fim, se algum prazo já venceu em `now`.
    fn expired(&self, now: Instant) -> Option<CloseReason> {
        let vencido = |prazo: Option<Instant>| prazo.is_some_and(|quando| quando <= now);
        if vencido(self.connect) {
            Some(CloseReason::ConnectTimeout)
        } else if vencido(self.max) {
            Some(CloseReason::MaxDuration)
        } else if vencido(self.silence) {
            Some(CloseReason::Silent)
        } else {
            None
        }
    }
}

/// A task de um assento.
pub(crate) struct Driver {
    rtc: Rtc,
    io: RelayIo,
    upkeep: Upkeep,
    /// O endereço de relay deste lado: o destino de tudo o que chega pelo relay.
    relayed: SocketAddr,
    role: Role,
    link: DriverLink,
    /// O canal do controle, depois que ele abre.
    pad_channel: Option<ChannelId>,
    /// Houve `Event::Connected` (ICE e DTLS de pé): o fim pode ser educado.
    dtls_up: bool,
    /// O último `Output::Timeout` do `Rtc`.
    wake_at: Instant,
    /// Os prazos de conexão, silêncio e duração.
    deadlines: Deadlines,
    /// O motivo do fim, quando o assento já decidiu acabar.
    end: Option<CloseReason>,
}

impl Driver {
    /// `rtc` já com o candidato local de relay e o SDP aplicado; `relay` é o par devolvido por
    /// `RelayPath::start`.
    pub(crate) fn new(
        rtc: Rtc,
        relay: (RelayIo, Upkeep),
        relayed: SocketAddr,
        role: Role,
        link: DriverLink,
        deadlines: Deadlines,
    ) -> Self {
        let (io, upkeep) = relay;
        Self {
            rtc,
            io,
            upkeep,
            relayed,
            role,
            link,
            pad_channel: None,
            dtls_up: false,
            wake_at: Instant::now(),
            deadlines,
            end: None,
        }
    }

    /// Põe o assento para rodar numa task própria. A task acaba quando o assento fecha, e com
    /// ela o `Rtc`, o dono do socket e a manutenção da alocação.
    pub(crate) fn spawn(self) {
        tokio::spawn(self.run());
    }

    async fn run(mut self) {
        // O SDP recém-aplicado é uma mutação: a saída dele sai antes de qualquer espera.
        self.drain();
        loop {
            self.check_alive();
            self.check_deadlines();
            if let Some(motivo) = self.end {
                self.shutdown(motivo);
                return;
            }
            let acordar = time::Instant::from_std(self.next_deadline());
            tokio::select! {
                comando = self.link.commands.recv() => self.on_command(comando),
                _erro = self.upkeep.failed() => {
                    log::debug!("live-seat: a manutenção da alocação parou");
                    self.finish(CloseReason::RelayLost);
                }
                chegada = self.io.recv() => match chegada {
                    Some((par, dados)) => self.on_datagram(par, &dados),
                    None => self.finish(CloseReason::RelayLost),
                },
                () = time::sleep_until(acordar) => self.on_clock(),
            }
        }
    }

    /// A hora em que a task acorda sem nada chegar: o `Timeout` do `Rtc`, o próximo keepalive do
    /// convidado ou o prazo mais próximo do assento, o que vier antes.
    fn next_deadline(&self) -> Instant {
        let periodic = match &self.role {
            Role::Guest(convidado) => convidado.next_keepalive,
            Role::Host(host) => host.next_rumble_at,
        };
        [periodic, self.deadlines.next()]
            .into_iter()
            .flatten()
            .fold(self.wake_at, Instant::min)
    }

    fn on_command(&mut self, comando: Option<Command>) {
        match comando {
            Some(Command::Pad(pad)) => {
                let Role::Guest(convidado) = &mut self.role else {
                    return;
                };
                convidado.current = pad;
                if self.pad_channel.is_some() && convidado.last_sent != Some(pad) {
                    self.send_pad(Instant::now());
                }
            }
            Some(Command::Rumble(rumble)) => {
                let Role::Host(host) = &mut self.role else {
                    return;
                };
                host.current_rumble = rumble;
                if self.pad_channel.is_none() {
                    return;
                }
                let agora = Instant::now();
                let changed = host.last_sent_rumble != Some(rumble);
                if !changed {
                    return;
                }
                let can_send_now = rumble.is_zero()
                    || host.last_rumble_sent_at.is_none_or(|prev| {
                        agora.saturating_duration_since(prev) >= RUMBLE_MIN_INTERVAL
                    });
                if can_send_now {
                    self.send_rumble(agora);
                } else if let Some(prev) = host.last_rumble_sent_at {
                    host.next_rumble_at = prev.checked_add(RUMBLE_MIN_INTERVAL);
                }
            }
            // `Close` vem de `close()` e do `drop` do handle (um `PadSender` vivo segura o canal
            // aberto); o canal sem nenhum remetente dá no mesmo.
            Some(Command::Close) | None => self.finish(CloseReason::Local),
        }
    }

    /// Um datagrama do par pelo relay. O que não é STUN, DTLS, RTP nem RTCP, ou não é desta
    /// conexão (`Rtc::accepts`), fica de fora sem encerrar nada.
    fn on_datagram(&mut self, par: SocketAddr, dados: &[u8]) {
        let Ok(datagrama) = Receive::new(Protocol::Udp, par, self.relayed, dados) else {
            return;
        };
        let entrada = Input::Receive(Instant::now(), datagrama);
        if !self.rtc.accepts(&entrada) {
            return;
        }
        if self.rtc.handle_input(entrada).is_err() {
            self.rtc_failed();
            return;
        }
        self.drain();
    }

    /// O relógio: a hora para o `Rtc` e, no convidado conectado, o keepalive vencido.
    fn on_clock(&mut self) {
        let agora = Instant::now();
        if self.rtc.handle_input(Input::Timeout(agora)).is_err() {
            self.rtc_failed();
            return;
        }
        self.drain();
        let vencido = matches!(
            &self.role,
            Role::Guest(GuestSide { next_keepalive: Some(quando), .. }) if *quando <= agora
        );
        if vencido {
            self.send_pad(agora);
        }
        let rumble_due = matches!(
            &self.role,
            Role::Host(HostSide { next_rumble_at: Some(quando), .. }) if *quando <= agora
        );
        if rumble_due {
            self.send_rumble(agora);
        }
    }

    /// Manda o estado atual de vibração do host no canal `pad` e esgota a saída.
    fn send_rumble(&mut self, agora: Instant) {
        if self.end.is_some() {
            return;
        }
        let (Role::Host(host), Some(canal)) = (&mut self.role, self.pad_channel) else {
            return;
        };
        let rumble = host.current_rumble;
        let mensagem = RumbleMessage {
            seq: host.rumble_seq,
            rumble,
        };
        let escrito = match self.rtc.channel(canal) {
            Some(mut escrita) => escrita.write(true, &encode_rumble(&mensagem)),
            None => Ok(false),
        };
        match escrito {
            Ok(true) => {
                host.rumble_seq = host.rumble_seq.wrapping_add(1);
                if host.rumble_seq == 0 {
                    host.rumble_seq = 1;
                }
                host.last_sent_rumble = Some(rumble);
                host.last_rumble_sent_at = Some(agora);
                host.next_rumble_at = if rumble.is_zero() {
                    None
                } else {
                    agora.checked_add(RUMBLE_KEEPALIVE)
                };
            }
            Ok(false) => {
                host.next_rumble_at = agora.checked_add(RUMBLE_MIN_INTERVAL);
            }
            Err(_) => {
                host.next_rumble_at = None;
                log::debug!("live-seat: canal recusou envio de vibração");
            }
        }
        self.drain();
    }

    /// Manda o estado atual do convidado no canal do controle e esgota a saída.
    fn send_pad(&mut self, agora: Instant) {
        if self.end.is_some() {
            return;
        }
        let (Role::Guest(convidado), Some(canal)) = (&mut self.role, self.pad_channel) else {
            return;
        };
        let mensagem = PadMessage {
            seq: convidado.next_seq,
            pad: convidado.current,
        };
        let escrito = match self.rtc.channel(canal) {
            Some(mut escrita) => escrita.write(true, &encode(&mensagem)),
            None => Ok(false),
        };
        match escrito {
            Ok(true) => {
                convidado.next_seq = convidado.next_seq.wrapping_add(1);
                convidado.last_sent = Some(convidado.current);
                self.link.stats.send_modify(|stats| stats.sent += 1);
            }
            // Buffer cheio ou canal indisponível: nada saiu, o próximo keepalive tenta de novo.
            Ok(false) => {}
            Err(_) => log::debug!("live-seat: o canal do controle recusou a escrita"),
        }
        // Um keepalive que não cabe no relógio nunca sai.
        convidado.next_keepalive = agora.checked_add(convidado.keepalive);
        self.drain();
    }

    /// Esgota a saída do `Rtc` até o `Output::Timeout`.
    fn drain(&mut self) {
        loop {
            match self.rtc.poll_output() {
                Ok(Output::Timeout(quando)) => {
                    self.wake_at = quando;
                    return;
                }
                Ok(Output::Transmit(envio)) => {
                    // Um datagrama que não sai (par sem canal, socket cheio) se perde como
                    // qualquer UDP; o ICE e o SCTP retransmitem o que precisa.
                    let _ = self.io.send(envio.destination, &envio.contents);
                }
                Ok(Output::Event(evento)) => self.on_event(evento),
                Err(_) => {
                    self.rtc_failed();
                    return;
                }
            }
        }
    }

    fn on_event(&mut self, evento: Event) {
        if self.end.is_some() {
            return;
        }
        match evento {
            Event::Connected => {
                log::debug!("live-seat: ICE e DTLS de pé");
                self.dtls_up = true;
            }
            Event::ChannelOpen(id, rotulo) => {
                if rotulo != PAD_CHANNEL_LABEL || self.pad_channel.is_some() {
                    return;
                }
                log::debug!("live-seat: canal do controle aberto");
                self.pad_channel = Some(id);
                let agora = Instant::now();
                let escuta = matches!(self.role, Role::Host(_));
                self.deadlines.connected(agora, escuta);
                let _ = self.link.events.send(SeatEvent::Connected);
                match &mut self.role {
                    Role::Guest(convidado) => {
                        // O estado atual sai já na primeira volta do relógio, fora deste esgotamento.
                        convidado.next_keepalive = Some(agora);
                    }
                    Role::Host(host) => {
                        if !host.current_rumble.is_zero() {
                            host.next_rumble_at = Some(agora);
                        }
                    }
                }
            }
            Event::ChannelData(dados) => self.on_channel_data(dados),
            Event::ChannelClose(id) if Some(id) == self.pad_channel => {
                log::debug!("live-seat: canal do controle fechado");
                self.finish(CloseReason::PeerClosed);
            }
            Event::IceConnectionStateChange(IceConnectionState::Disconnected) => {
                log::debug!("live-seat: ICE desconectado");
                self.finish(CloseReason::PeerClosed);
            }
            Event::Closed => self.finish(CloseReason::PeerClosed),
            _ => {}
        }
    }

    /// Uma mensagem de um canal. Só o host lê, e só o canal do controle conta.
    ///
    /// Toda mensagem do canal do controle afasta o silêncio, até a atrasada, a ilegível e a que
    /// passa do teto: o silêncio mede a outra ponta viva, não o controle aplicado. O teto vem
    /// antes da leitura; o que passa dele conta em `rate_dropped` e não chega à porta de
    /// sequência.
    fn on_channel_data(&mut self, dados: ChannelData) {
        if Some(dados.id) != self.pad_channel {
            return;
        }
        match &mut self.role {
            Role::Guest(convidado) => {
                if let Ok(msg) = decode_rumble(&dados.data) {
                    if convidado.rumble_gate.accept(msg.seq) {
                        convidado.rumble.send_replace(Some(msg.rumble));
                    }
                }
                return;
            }
            Role::Host(_) => {}
        }
        let Role::Host(host) = &mut self.role else {
            return;
        };
        let agora = Instant::now();
        self.deadlines.heard(agora);
        if !host.rate.allow(agora) {
            self.link.stats.send_modify(|stats| {
                stats.received += 1;
                stats.rate_dropped += 1;
            });
            return;
        }
        let lida = decode(&dados.data);
        let aceita = match &lida {
            Ok(mensagem) if host.gate.accept(mensagem.seq) => Some(mensagem.pad),
            _ => None,
        };
        // Os contadores antes do estado: quem vê o estado novo já vê a mensagem contada.
        self.link.stats.send_modify(|stats| {
            stats.received += 1;
            match (lida.is_ok(), aceita.is_some()) {
                (false, _) => stats.malformed += 1,
                (true, false) => stats.stale += 1,
                (true, true) => stats.accepted += 1,
            }
        });
        if let Some(pad) = aceita {
            // A hora no relógio do tokio, o mesmo que o leitor usa para a idade.
            let at = time::Instant::now();
            host.pad.send_replace(Some(Applied { pad, at }));
        }
    }

    /// O `Rtc` parou sozinho (a outra ponta fechou, ou o DTLS acabou): o assento acaba.
    fn check_alive(&mut self) {
        if self.end.is_none() && !self.rtc.is_alive() {
            self.finish(CloseReason::PeerClosed);
        }
    }

    /// Algum prazo do assento venceu: o assento acaba com o motivo dele.
    fn check_deadlines(&mut self) {
        if let Some(motivo) = self.deadlines.expired(Instant::now()) {
            self.finish(motivo);
        }
    }

    /// Erro da biblioteca: o `Rtc` para de vez. O texto do erro, que pode citar o SDP, não sai
    /// daqui.
    fn rtc_failed(&mut self) {
        log::debug!("live-seat: a conexão WebRTC falhou");
        self.rtc.disconnect();
        self.finish(CloseReason::PeerClosed);
    }

    /// Decide o fim; o primeiro motivo vale. O laço fecha o assento antes da próxima espera.
    fn finish(&mut self, motivo: CloseReason) {
        if self.end.is_none() {
            self.end = Some(motivo);
        }
    }

    /// Fecha o `Rtc` (educado com o DTLS de pé, seco antes), solta o controle do host e avisa o
    /// handle. Quem chama sai do laço logo depois: largar a task larga o `RelayIo` e o `Upkeep`,
    /// que abortam o dono do socket e a manutenção.
    fn shutdown(&mut self, motivo: CloseReason) {
        log::debug!(
            "live-seat: assento encerrado ({motivo:?}); indicações STUN descartadas no relay: {}",
            self.io.indications()
        );
        if self.rtc.is_alive() {
            // Se o host encerrou enquanto os motores estavam ligados, manda um zero rápido antes de fechar.
            if let (Role::Host(host), Some(canal)) = (&mut self.role, self.pad_channel) {
                if host.last_sent_rumble.is_some_and(|r| !r.is_zero()) {
                    let msg = RumbleMessage {
                        seq: host.rumble_seq,
                        rumble: RumbleState::default(),
                    };
                    if let Some(mut escrita) = self.rtc.channel(canal) {
                        let _ = escrita.write(true, &encode_rumble(&msg));
                    }
                }
            }
            if !self.dtls_up || self.rtc.close().is_err() {
                self.rtc.disconnect();
            }
            // Leva o close_notify, se houver; os eventos daqui em diante são ignorados.
            self.drain();
        }
        match &self.role {
            Role::Host(host) => {
                host.pad.send_replace(None);
            }
            Role::Guest(convidado) => {
                convidado.rumble.send_replace(None);
            }
        }
        let _ = self.link.events.send(SeatEvent::Closed(motivo));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UM_SEGUNDO: Duration = Duration::from_secs(1);

    fn opcoes(connect: Duration, silence: Duration, max: Duration) -> SeatOptions {
        SeatOptions {
            connect_timeout: connect,
            silence_timeout: silence,
            max_duration: max,
            ..SeatOptions::default()
        }
    }

    #[test]
    fn keepalive_zero_vira_o_piso() {
        let (tx, _rx) = watch::channel(None);
        let convidado = GuestSide::new(Duration::ZERO, tx);

        assert_eq!(convidado.keepalive, Duration::from_millis(20));
    }

    #[test]
    fn rajada_e_meio_segundo_do_teto() {
        assert_eq!(rajada_do_teto(250), 125);
        assert_eq!(rajada_do_teto(1), 1);
        assert_eq!(rajada_do_teto(0), 0);
    }

    #[test]
    fn conexao_zero_vence_na_hora() {
        let t0 = Instant::now();
        let prazos = Deadlines::new(&opcoes(Duration::ZERO, UM_SEGUNDO, UM_SEGUNDO), t0);

        assert_eq!(prazos.next(), Some(t0));
        assert_eq!(prazos.expired(t0), Some(CloseReason::ConnectTimeout));
    }

    #[test]
    fn silencio_e_teto_zero_vencem_na_conexao() {
        let t0 = Instant::now();
        let t1 = t0 + Duration::from_millis(300);

        let mut calado = Deadlines::new(&opcoes(UM_SEGUNDO, Duration::ZERO, UM_SEGUNDO), t0);
        calado.connected(t1, true);
        assert_eq!(calado.expired(t1), Some(CloseReason::Silent));

        let mut curto = Deadlines::new(&opcoes(UM_SEGUNDO, UM_SEGUNDO, Duration::ZERO), t0);
        curto.connected(t1, true);
        assert_eq!(curto.expired(t1), Some(CloseReason::MaxDuration));
    }

    #[test]
    fn prazo_enorme_nunca_vence() {
        let t0 = Instant::now();
        let mut prazos = Deadlines::new(&opcoes(Duration::MAX, Duration::MAX, Duration::MAX), t0);
        assert_eq!(prazos.next(), None);

        prazos.connected(t0, true);
        prazos.heard(t0);

        assert_eq!(prazos.next(), None);
        assert_eq!(prazos.expired(t0 + 1000 * UM_SEGUNDO), None);
    }

    #[test]
    fn conexao_troca_o_prazo_de_conexao_pelo_teto_e_pelo_silencio() {
        let t0 = Instant::now();
        let mut prazos = Deadlines::new(&opcoes(UM_SEGUNDO, 2 * UM_SEGUNDO, 5 * UM_SEGUNDO), t0);
        let t1 = t0 + Duration::from_millis(500);

        prazos.connected(t1, true);

        assert_eq!(
            prazos.expired(t0 + 2 * UM_SEGUNDO),
            None,
            "sem prazo de conexão"
        );
        assert_eq!(prazos.next(), Some(t1 + 2 * UM_SEGUNDO));
        assert_eq!(
            prazos.expired(t1 + 2 * UM_SEGUNDO),
            Some(CloseReason::Silent)
        );
    }

    #[test]
    fn mensagem_empurra_o_silencio() {
        let t0 = Instant::now();
        let mut prazos = Deadlines::new(&opcoes(UM_SEGUNDO, UM_SEGUNDO, 60 * UM_SEGUNDO), t0);
        prazos.connected(t0, true);

        prazos.heard(t0 + Duration::from_millis(800));

        assert_eq!(prazos.expired(t0 + Duration::from_millis(1500)), None);
        assert_eq!(
            prazos.expired(t0 + Duration::from_millis(1800)),
            Some(CloseReason::Silent)
        );
    }

    #[test]
    fn convidado_nao_conta_silencio() {
        let t0 = Instant::now();
        let mut prazos = Deadlines::new(&opcoes(UM_SEGUNDO, UM_SEGUNDO, 60 * UM_SEGUNDO), t0);

        prazos.connected(t0, false);
        prazos.heard(t0);

        assert_eq!(prazos.next(), Some(t0 + 60 * UM_SEGUNDO));
        assert_eq!(prazos.expired(t0 + 30 * UM_SEGUNDO), None);
    }
}
