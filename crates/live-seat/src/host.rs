//! O lado de quem transmite: aceita a oferta de quem entra e recebe o controle.
//!
//! A oferta só chega à biblioteca WebRTC depois de [`relay_only`]: sem candidato de relay, o
//! assento falha antes de alocar qualquer coisa no servidor TURN, e o host nunca manda nada ao IP
//! real de quem entra. A resposta leva um único candidato, o de relay da alocação deste lado.

use std::time::Instant;

use tokio::sync::watch;

use str0m::change::SdpOffer;

use crate::driver::{relay_rtc, Deadlines, Driver, HostSide, Role};
use crate::error::SeatError;
use crate::pad::PadState;
use crate::relay::{RelayConfig, RelayPath};
use crate::sdp::relay_only;
use crate::seat::{self, Command, SeatEvent, SeatLink, SeatOptions, SeatStats};

/// Um assento do lado do host: recebe o estado do controle de quem entrou.
///
/// Largar o `SeatHost` fecha o assento como [`SeatHost::close`]. Sem `Debug`: nada aqui deve ir
/// para um log.
pub struct SeatHost {
    link: SeatLink,
    pad: watch::Receiver<Option<PadState>>,
}

impl SeatHost {
    /// Aceita a oferta SDP de quem entra e devolve o assento e a resposta SDP.
    ///
    /// Na ordem: só os candidatos de relay da oferta ficam (nenhum: [`SeatError::NoRelayCandidate`],
    /// antes de alocar); a alocação TURN deste lado; um canal por candidato de relay da oferta
    /// (nenhum ligado: [`SeatError::NoRelayCandidate`]); o endereço de relay como único candidato
    /// local; a resposta; a task do assento. O prazo de cada pedido ao TURN é
    /// `options.turn_timeout`; o `connect_timeout` conta da chamada.
    pub async fn accept(
        offer_sdp: &str,
        relay: &RelayConfig,
        options: SeatOptions,
    ) -> Result<(SeatHost, String), SeatError> {
        let inicio = Instant::now();
        let filtrada = relay_only(offer_sdp);
        if filtrada.candidates.is_empty() {
            return Err(SeatError::NoRelayCandidate);
        }
        // O erro da biblioteca pode citar o SDP: só a variante sai daqui. A leitura vem antes da
        // alocação, para um SDP ilegível não custar uma alocação.
        let oferta = SdpOffer::from_sdp_string(&filtrada.sdp).map_err(|_| SeatError::Sdp)?;
        let mut caminho = RelayPath::open(relay, options.turn_timeout).await?;
        if caminho.bind_peers(&filtrada.candidates).await? == 0 {
            return Err(SeatError::NoRelayCandidate);
        }
        let relayed = caminho.relayed();
        let mut rtc = relay_rtc(relayed, caminho.local())?;
        let resposta = rtc
            .sdp_api()
            .accept_offer(oferta)
            .map_err(|_| SeatError::Sdp)?;
        let relay_io = caminho.start(options.rebind_every);
        let (controle, pad) = watch::channel(None);
        let (link, ponta) = seat::link();
        let papel = Role::Host(HostSide::new(controle, options.max_rate, Instant::now()));
        let prazos = Deadlines::new(&options, inicio);
        Driver::new(rtc, relay_io, relayed, papel, ponta, prazos).spawn();
        Ok((SeatHost { link, pad }, resposta.to_sdp_string()))
    }

    /// O próximo evento do assento: [`SeatEvent::Connected`] quando o canal do controle abre,
    /// [`SeatEvent::Closed`] no fim. `None` depois do `Closed`.
    pub async fn next_event(&mut self) -> Option<SeatEvent> {
        self.link.next_event().await
    }

    /// O último estado do controle aceito; `None` antes da primeira mensagem aceita e depois do
    /// fim do assento, seja qual for o motivo do fim.
    pub fn latest_pad(&self) -> Option<PadState> {
        // A task do assento pode sumir sem passar pelo fim (pânico, runtime largado): o `watch`
        // fecha junto com ela, e um controle sem dono não vale.
        if self.pad.has_changed().is_err() {
            return None;
        }
        *self.pad.borrow()
    }

    /// Os contadores do assento agora.
    pub fn stats(&self) -> SeatStats {
        self.link.stats()
    }

    /// Fecha o assento. O `Closed` chega por [`SeatHost::next_event`].
    pub fn close(&mut self) {
        self.link.command(Command::Close);
    }
}
