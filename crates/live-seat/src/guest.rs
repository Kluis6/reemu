//! O lado de quem entra: oferece o canal do controle e manda o estado do controle ao host.
//!
//! O convidado faz a oferta, então é o lado controlador do ICE e o cliente do DTLS e do SCTP. A
//! oferta leva um único candidato, o de relay da alocação deste lado, e o canal `pad` não
//! ordenado e sem retransmissão: um estado perdido é substituído pelo seguinte, nunca reenviado.

use std::time::Instant;

use str0m::change::{SdpAnswer, SdpPendingOffer};
use str0m::channel::{ChannelConfig, Reliability};
use str0m::Rtc;

use crate::driver::{relay_rtc, settle, Deadlines, Driver, GuestSide, Role};
use crate::error::SeatError;
use crate::pad::PadState;
use crate::relay::{RelayConfig, RelayPath};
use crate::sdp::relay_only;
use crate::seat::{self, Command, SeatEvent, SeatLink, SeatOptions, SeatStats, PAD_CHANNEL_LABEL};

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
        let papel = Role::Guest(GuestSide::new(self.options.keepalive));
        let prazos = Deadlines::new(&self.options, inicio);
        Driver::new(self.rtc, relay_io, relayed, papel, ponta, prazos).spawn();
        Ok(SeatGuest { link })
    }
}

/// Um assento do lado do convidado: manda o estado do controle ao host.
///
/// Largar o `SeatGuest` fecha o assento como [`SeatGuest::close`].
pub struct SeatGuest {
    link: SeatLink,
}

impl SeatGuest {
    /// O estado atual do controle. Conectado o canal, cada `send` com estado diferente do último
    /// mandado vira uma mensagem; antes, só o último estado conta, e ele sai na conexão. Com o
    /// controle parado, o estado atual sai de novo a cada `keepalive`.
    pub fn send(&self, pad: PadState) {
        self.link.command(Command::Pad(pad));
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

    /// Fecha o assento. O `Closed` chega por [`SeatGuest::next_event`].
    pub fn close(&mut self) {
        self.link.command(Command::Close);
    }
}
