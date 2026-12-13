//! O lado de quem transmite: aceita a oferta de quem entra e recebe o controle.
//!
//! A oferta só chega à biblioteca WebRTC depois de [`relay_only`]: sem candidato de relay, o
//! assento falha antes de alocar qualquer coisa no servidor TURN, e o host nunca manda nada ao IP
//! real de quem entra. A resposta leva um único candidato, o de relay da alocação deste lado.
//!
//! O controle chega ao emulador por [`PadReader`]: o laço de quadros, síncrono, lê com um clone
//! enquanto uma task espera os eventos no [`SeatHost`]. O handle e todo clone leem pela mesma
//! regra, e o estado só vale enquanto o assento está vivo, este lado não pediu o fim e a última
//! mensagem aceita tem menos de `stale_after`.

use std::time::{Duration, Instant};

use tokio::sync::{mpsc, watch};
use tokio::time;

use str0m::change::SdpOffer;

use crate::driver::{relay_rtc, Deadlines, Driver, HostSide, Role};
use crate::error::SeatError;
use crate::pad::{PadState, RumbleState};
use crate::relay::{RelayConfig, RelayPath};
use crate::sdp::relay_only;
use crate::seat::{self, Applied, Command, EndMark, SeatEvent, SeatLink, SeatOptions, SeatStats};

/// Um assento do lado do host: recebe o estado do controle de quem entrou e pode enviar vibração.
///
/// Largar o `SeatHost` fecha o assento como [`SeatHost::close`], e os [`PadReader`] clonados
/// soltam o controle na hora. Sem `Debug`: nada aqui deve ir para um log.
pub struct SeatHost {
    link: SeatLink,
    reader: PadReader,
    rumble: RumbleSender,
}

/// Remetente de vibração (host → convidado), clonável e seguro de qualquer thread.
/// Não segura o assento vivo: largar o [`SeatHost`] fecha o assento e torna `send` um no-op.
#[derive(Clone)]
pub struct RumbleSender {
    commands: mpsc::UnboundedSender<Command>,
    ended: EndMark,
}

impl RumbleSender {
    /// Envia o estado atual de vibração ao convidado; no-op após o encerramento do assento.
    pub fn send(&self, rumble: RumbleState) {
        if self.ended.is_set() {
            return;
        }
        let _ = self.commands.send(Command::Rumble(rumble));
    }
}

/// O leitor do controle de um assento do host, para quem aplica o controle no emulador (o laço
/// de quadros), separado do handle que espera os eventos.
///
/// Clonável e de qualquer thread. Não segura nada vivo: só guarda o lado de leitura do `watch`
/// do controle e a marca de fim do handle, e largar o [`SeatHost`] fecha o assento com clones
/// vivos ou não. Sem `Debug`, como o handle.
#[derive(Clone)]
pub struct PadReader {
    pad: watch::Receiver<Option<Applied>>,
    ended: EndMark,
    stale_after: Duration,
}

impl PadReader {
    /// O último estado do controle aceito, o mesmo de [`SeatHost::latest_pad`].
    ///
    /// `None` antes da primeira mensagem aceita; quando a última aceita tem `stale_after` ou mais
    /// (a rede do convidado parou; a próxima aceita volta a valer); logo depois de
    /// [`SeatHost::close`] ou do `drop` do handle, sem esperar a task; e depois de qualquer fim,
    /// até um pânico da task ou o runtime dela largado.
    pub fn latest(&self) -> Option<PadState> {
        if self.ended.is_set() {
            return None;
        }
        // A task do assento pode sumir sem passar pelo fim (pânico, runtime largado): o `watch`
        // fecha junto com ela, e um controle sem dono não vale.
        if self.pad.has_changed().is_err() {
            return None;
        }
        let aplicado = (*self.pad.borrow())?;
        fresh(aplicado.at, time::Instant::now(), self.stale_after).then_some(aplicado.pad)
    }
}

/// Um estado aceito em `at` ainda vale em `now`: passou menos de `stale_after` desde então.
/// Com zero, nunca vale. Um `now` antes de `at` conta como idade zero.
fn fresh(at: time::Instant, now: time::Instant, stale_after: Duration) -> bool {
    now.saturating_duration_since(at) < stale_after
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
        let (commands, ended) = link.sender_parts();
        let reader = PadReader {
            pad,
            ended: ended.clone(),
            stale_after: options.stale_after,
        };
        let rumble = RumbleSender { commands, ended };
        let papel = Role::Host(HostSide::new(controle, options.max_rate, Instant::now()));
        let prazos = Deadlines::new(&options, inicio);
        Driver::new(rtc, relay_io, relayed, papel, ponta, prazos).spawn();
        Ok((
            SeatHost {
                link,
                reader,
                rumble,
            },
            resposta.to_sdp_string(),
        ))
    }

    /// O próximo evento do assento: [`SeatEvent::Connected`] quando o canal do controle abre,
    /// [`SeatEvent::Closed`] no fim. `None` depois do `Closed`.
    pub async fn next_event(&mut self) -> Option<SeatEvent> {
        self.link.next_event().await
    }

    /// O último estado do controle aceito, pela mesma regra de [`PadReader::latest`]: `None`
    /// antes da primeira mensagem aceita, com a última aceita mais velha que `stale_after`, logo
    /// depois de [`SeatHost::close`] e depois do fim do assento, seja qual for o motivo do fim.
    pub fn latest_pad(&self) -> Option<PadState> {
        self.reader.latest()
    }

    /// Um leitor do controle para o laço de quadros, que lê enquanto uma task espera os eventos
    /// neste handle. Ver [`PadReader`].
    pub fn pad_reader(&self) -> PadReader {
        self.reader.clone()
    }

    /// Envia um comando de vibração para o convidado.
    pub fn set_rumble(&self, rumble: RumbleState) {
        self.rumble.send(rumble);
    }

    /// Remetente de vibração clonável para o laço de emulação. Ver [`RumbleSender`].
    pub fn rumble_sender(&self) -> RumbleSender {
        self.rumble.clone()
    }

    /// Os contadores do assento agora.
    pub fn stats(&self) -> SeatStats {
        self.link.stats()
    }

    /// Fecha o assento. O controle solta na hora, aqui e em todo [`PadReader`], antes de a task
    /// ver o pedido; o `Closed` chega depois, por [`SeatHost::next_event`].
    pub fn close(&mut self) {
        self.link.close();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::Instant;

    use super::fresh;

    #[test]
    fn velho_zero_nunca_vale() {
        let t0 = Instant::now();

        assert!(!fresh(t0, t0, Duration::ZERO));
        assert!(!fresh(t0, t0 + Duration::from_secs(1), Duration::ZERO));
    }

    #[test]
    fn velho_conta_da_ultima_aceita() {
        let t0 = Instant::now();
        let meio = Duration::from_millis(500);

        assert!(fresh(t0, t0, meio));
        assert!(fresh(t0, t0 + Duration::from_millis(499), meio));
        assert!(!fresh(t0, t0 + meio, meio));
        // Um relógio que anda para trás não faz o estado envelhecer.
        assert!(fresh(t0 + meio, t0, meio));
    }

    #[test]
    fn velho_enorme_nunca_envelhece() {
        let t0 = Instant::now();

        assert!(fresh(
            t0,
            t0 + Duration::from_secs(1_000_000),
            Duration::MAX
        ));
    }
}
