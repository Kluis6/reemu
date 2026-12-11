//! Publicador WebRTC (WHIP) da transmissão ao vivo do ReEmu.
//!
//! Esta crate recebe RTP local (vídeo H.264 e áudio Opus) e o envia a um servidor de mídia
//! por WebRTC. Ela não captura, não codifica e não fala HTTP: quem a usa entrega pacotes RTP
//! prontos e a oferta/resposta SDP é trocada por quem chama.
//!
//! A API pública não expõe o str0m: nenhum tipo da biblioteca aparece em assinaturas públicas,
//! de modo que trocá-la não quebra os chamadores.
//!
//! # Uso
//!
//! As portas locais vêm primeiro e vivem mais que qualquer sessão; cada sessão (ou reconexão)
//! é um `PendingPublisher` novo no mesmo `RtpIntake`. A troca de SDP com o servidor (o POST do
//! WHIP, RFC 9725) é de quem chama.
//!
//! Um remetente só por porta em cada sessão: cada trilha trava na origem (o SSRC) do primeiro
//! pacote que envia, e os de outra origem são descartados e contados em `dropped`. Depois de
//! reiniciar o codificador (que escolhe outra origem), abra um `RtpIntake` novo e uma sessão nova
//! nele: a contagem do tempo de mídia e a origem do tempo de mídia são do par de portas.
//!
//! Os registros de TRACE da biblioteca WebRTC levam as credenciais do ICE: o app nunca deve
//! ligar o TRACE dos alvos `str0m` e `is`.
//!
//! ```text
//! let intake = RtpIntake::bind()?;
//! // O codificador escreve RTP em 127.0.0.1:intake.video_port() e :intake.audio_port().
//!
//! let pending = PendingPublisher::new(PublisherConfig::new(server_ip))?;
//! let answer_sdp = /* quem chama: POST de pending.offer_sdp() ao recurso WHIP */;
//! let publisher = pending.start(&answer_sdp, &intake)?;
//!
//! // Stats a cada intervalo desde o start, também antes da conexão (com nada enviado);
//! // depois Connected, Disconnected, Failed(motivo). O prazo de conexão é de quem chama e se
//! // mede até o Connected: um Stats não é sinal de progresso.
//! while !conectou && agora < prazo_de_conexao {
//!     match publisher.events().recv_timeout(pouco) { ... }
//! }
//!
//! publisher.stop();
//! // Para reconectar: outro PendingPublisher::new e start, no mesmo intake.
//! ```

mod clock;
mod error;
mod events;
mod intake;
mod negotiate;
mod net;
mod publisher;
mod rtp;
mod session;

#[cfg(test)]
mod testkit;

pub use error::PublishError;
pub use events::{FailReason, PublishStats, PublisherEvent};
pub use intake::RtpIntake;
pub use publisher::{PendingPublisher, Publisher, PublisherConfig};

/// Uma das duas trilhas de mídia que a crate publica.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Track {
    /// A trilha de vídeo (H.264).
    Video,
    /// A trilha de áudio (Opus).
    Audio,
}

/// Instala o provedor de criptografia do processo (DTLS/SRTP).
///
/// Pode ser chamada várias vezes: a segunda instalação é ignorada.
pub(crate) fn ensure_crypto() {
    str0m::crypto::from_feature_flags().install_process_default();
}
