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
//! [`SeatEvent::Connected`]. No host, cada mensagem desse canal passa pela leitura do formato e
//! pela porta de sequência, e a aceita vai para o `watch` que `latest_pad` lê. No convidado, a
//! partir da conexão, o estado atual sai a cada `send` com estado diferente do último mandado e,
//! com o controle parado, a cada `keepalive`; a sequência começa em 1.
//!
//! Nada daqui escreve em log o SDP, as credenciais ou endereços: só eventos, em DEBUG.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use str0m::channel::{ChannelData, ChannelId};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, Input, Output, Rtc};
use tokio::sync::watch;
use tokio::time;

use crate::error::SeatError;
use crate::gate::SeqGate;
use crate::pad::{decode, encode, PadMessage, PadState};
use crate::relay::{RelayIo, Upkeep};
use crate::seat::{CloseReason, Command, DriverLink, SeatEvent, PAD_CHANNEL_LABEL};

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

/// O host recebe o controle.
pub(crate) struct HostSide {
    gate: SeqGate,
    /// O último estado aceito, lido por `latest_pad`.
    pad: watch::Sender<Option<PadState>>,
}

impl HostSide {
    pub(crate) fn new(pad: watch::Sender<Option<PadState>>) -> Self {
        Self {
            gate: SeqGate::default(),
            pad,
        }
    }
}

/// O convidado manda o controle.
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
}

impl GuestSide {
    pub(crate) fn new(keepalive: Duration) -> Self {
        Self {
            current: PadState::default(),
            last_sent: None,
            next_seq: 1,
            keepalive,
            next_keepalive: None,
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

    /// A hora em que a task acorda sem nada chegar: o `Timeout` do `Rtc` ou o próximo
    /// keepalive do convidado, o que vier antes.
    fn next_deadline(&self) -> Instant {
        match &self.role {
            Role::Guest(GuestSide {
                next_keepalive: Some(keepalive),
                ..
            }) => self.wake_at.min(*keepalive),
            _ => self.wake_at,
        }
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
            // Sem handle (largado), o assento fecha como num `close()`.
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
        convidado.next_keepalive = Some(agora + convidado.keepalive);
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
                let _ = self.link.events.send(SeatEvent::Connected);
                if let Role::Guest(convidado) = &mut self.role {
                    // O estado atual sai já na primeira volta do relógio, fora deste esgotamento.
                    convidado.next_keepalive = Some(Instant::now());
                }
            }
            Event::ChannelData(dados) => self.on_channel_data(dados),
            Event::Closed => self.finish(CloseReason::PeerClosed),
            _ => {}
        }
    }

    /// Uma mensagem de um canal. Só o host lê, e só o canal do controle conta.
    fn on_channel_data(&mut self, dados: ChannelData) {
        if Some(dados.id) != self.pad_channel {
            return;
        }
        let Role::Host(host) = &mut self.role else {
            return;
        };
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
            host.pad.send_replace(Some(pad));
        }
    }

    /// O `Rtc` parou sozinho (a outra ponta fechou, ou o DTLS acabou): o assento acaba.
    fn check_alive(&mut self) {
        if self.end.is_none() && !self.rtc.is_alive() {
            self.finish(CloseReason::PeerClosed);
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
            if !self.dtls_up || self.rtc.close().is_err() {
                self.rtc.disconnect();
            }
            // Leva o close_notify, se houver; os eventos daqui em diante são ignorados.
            self.drain();
        }
        if let Role::Host(host) = &self.role {
            host.pad.send_replace(None);
        }
        let _ = self.link.events.send(SeatEvent::Closed(motivo));
    }
}
