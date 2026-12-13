//! O lado de quem entra: oferece o canal do controle e manda o estado do controle ao host.
//!
//! O convidado faz a oferta, então é o lado controlador do ICE e o cliente do DTLS e do SCTP. A
//! oferta leva um único candidato, o de relay da alocação deste lado, e o canal `pad` não
//! ordenado e sem retransmissão: um estado perdido é substituído pelo seguinte, nunca reenviado.
//!
//! A thread de entrada manda por [`PadSender`], um clone que não segura o assento: o fim é o do
//! handle.

use std::time::Instant;

use str0m::change::{SdpAnswer, SdpPendingOffer};
use str0m::channel::{ChannelConfig, Reliability};
use str0m::Rtc;
use tokio::sync::{mpsc, watch};

use crate::driver::{relay_rtc, settle, Deadlines, Driver, GuestSide, Role};
use crate::error::SeatError;
use crate::pad::{PadState, RumbleState};
use crate::relay::{RelayConfig, RelayPath};
use crate::sdp::relay_only;
use crate::seat::{
    self, Command, EndMark, SeatEvent, SeatLink, SeatOptions, SeatStats, PAD_CHANNEL_LABEL,
};

/// Um convidado com a oferta feita, à espera da resposta do host.
///
/// Largar o `PendingGuest` solta a alocação TURN (o dono do socket é abortado e a alocação vence
/// sozinha no servidor). Sem `Debug`: guarda a negociação SDP em andamento.
pub struct PendingGuest {
    rtc: Rtc,
    path: RelayPath,
    pending: SdpPendingOffer,
    options: SeatOptions,
}

impl PendingGuest {
    /// Abre a alocação TURN deste lado e devolve o convidado pendente e a oferta SDP, com o
    /// endereço de relay como único candidato e o canal [`PAD_CHANNEL_LABEL`]. O prazo de cada
    /// pedido ao TURN é `options.turn_timeout`.
    pub async fn create(
        relay: &RelayConfig,
        options: SeatOptions,
    ) -> Result<(PendingGuest, String), SeatError> {
        let path = RelayPath::open(relay, options.turn_timeout).await?;
        let mut rtc = relay_rtc(path.relayed(), path.local())?;
        let mut api = rtc.sdp_api();
        api.add_channel_with_config(ChannelConfig {
            label: PAD_CHANNEL_LABEL.to_owned(),
            ordered: false,
            reliability: Reliability::MaxRetransmits { retransmits: 0 },
            ..ChannelConfig::default()
        });
        let (oferta, pending) = api.apply().ok_or(SeatError::Sdp)?;
        settle(&mut rtc)?;
        let guest = PendingGuest {
            rtc,
            path,
            pending,
            options,
        };
        Ok((guest, oferta.to_sdp_string()))
    }

    /// Aplica a resposta do host e começa o assento.
    ///
    /// Na ordem: só os candidatos de relay da resposta ficam (nenhum:
    /// [`SeatError::NoRelayCandidate`]); um canal por candidato (nenhum ligado:
    /// [`SeatError::NoRelayCandidate`]); a resposta; a task do assento. O `connect_timeout` conta
    /// da chamada.
    pub async fn start(mut self, answer_sdp: &str) -> Result<SeatGuest, SeatError> {
        let inicio = Instant::now();
        let filtrada = relay_only(answer_sdp);
        if filtrada.candidates.is_empty() {
            return Err(SeatError::NoRelayCandidate);
        }
        // O erro da biblioteca pode citar o SDP: só a variante sai daqui.
        let resposta = SdpAnswer::from_sdp_string(&filtrada.sdp).map_err(|_| SeatError::Sdp)?;
        if self.path.bind_peers(&filtrada.candidates).await? == 0 {
            return Err(SeatError::NoRelayCandidate);
        }
        self.rtc
            .sdp_api()
            .accept_answer(self.pending, resposta)
            .map_err(|_| SeatError::Sdp)?;
        let relayed = self.path.relayed();
        let relay_io = self.path.start(self.options.rebind_every);
        let (link, ponta) = seat::link();
        let (commands, ended) = link.sender_parts();
        let (rumble_tx, rumble_rx) = watch::channel(None);
        let papel = Role::Guest(GuestSide::new(self.options.keepalive, rumble_tx));
        let prazos = Deadlines::new(&self.options, inicio);
        Driver::new(self.rtc, relay_io, relayed, papel, ponta, prazos).spawn();
        Ok(SeatGuest {
            link,
            sender: PadSender {
                commands,
                ended: ended.clone(),
            },
            rumble: RumbleReader {
                rumble: rumble_rx,
                ended,
            },
        })
    }
}

/// Um assento do lado do convidado: manda o estado do controle ao host e recebe vibração.
///
/// Largar o `SeatGuest` fecha o assento como [`SeatGuest::close`], mesmo com [`PadSender`]
/// clonados vivos.
pub struct SeatGuest {
    link: SeatLink,
    sender: PadSender,
    rumble: RumbleReader,
}

/// Leitor de vibração recebida do host no lado do convidado.
#[derive(Clone)]
pub struct RumbleReader {
    rumble: watch::Receiver<Option<RumbleState>>,
    ended: EndMark,
}

impl RumbleReader {
    /// Último estado de vibração aceito do host, ou `None` após encerramento.
    pub fn latest(&self) -> Option<RumbleState> {
        if self.ended.is_set() || self.rumble.has_changed().is_err() {
            return None;
        }
        *self.rumble.borrow()
    }
}

/// O remetente do controle de um assento do convidado, para quem lê o controle (a thread de
/// entrada), separado do handle que espera os eventos.
///
/// Clonável e de qualquer thread. Não segura o assento: largar o [`SeatGuest`] fecha o assento
/// com clones vivos ou não, e depois do fim (pedido por este lado ou não) o `send` de um clone
/// não faz nada, sem erro e sem pânico.
#[derive(Clone)]
pub struct PadSender {
    commands: mpsc::UnboundedSender<Command>,
    ended: EndMark,
}

impl PadSender {
    /// O estado atual do controle. Conectado o canal, cada `send` com estado diferente do último
    /// mandado vira uma mensagem, nunca fundida com outra; antes, só o último estado conta, e ele
    /// sai na conexão. Com o controle parado, o estado atual sai de novo a cada `keepalive`.
    /// Depois do fim, não faz nada.
    pub fn send(&self, pad: PadState) {
        if self.ended.is_set() {
            return;
        }
        // Com a task já acabada, o canal está fechado e o envio falha: nada a fazer.
        let _ = self.commands.send(Command::Pad(pad));
    }
}

impl SeatGuest {
    /// O estado atual do controle, como [`PadSender::send`].
    pub fn send(&self, pad: PadState) {
        self.sender.send(pad);
    }

    /// Um remetente do controle para a thread de entrada, que manda enquanto uma task espera os
    /// eventos neste handle. Ver [`PadSender`].
    pub fn sender(&self) -> PadSender {
        self.sender.clone()
    }

    /// Último comando de vibração recebido do host.
    pub fn latest_rumble(&self) -> Option<RumbleState> {
        self.rumble.latest()
    }

    /// Leitor clonável de vibração do host.
    pub fn rumble_reader(&self) -> RumbleReader {
        self.rumble.clone()
    }

    /// O próximo evento do assento: [`SeatEvent::Connected`] quando o canal do controle abre,
    /// [`SeatEvent::Closed`] no fim. `None` depois do `Closed`.
    pub async fn next_event(&mut self) -> Option<SeatEvent> {
        self.link.next_event().await
    }

    /// Os contadores do assento agora.
    pub fn stats(&self) -> SeatStats {
        self.link.stats()
    }

    /// Fecha o assento. Daqui em diante o `send` deste handle e de todo [`PadSender`] não faz
    /// nada; o `Closed` chega por [`SeatGuest::next_event`].
    pub fn close(&mut self) {
        self.link.close();
    }
}
