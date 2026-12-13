//! Canal de controle de um assento da live: um data channel WebRTC que só passa por um relay TURN.
//!
//! Esta crate guarda as peças do canal. Ela não fala HTTP, não conhece o Tauri e não sabe nada
//! da porta do jogo: quem aplica o estado do controle no emulador é o host que a usa.
//!
//! O campo de botões da mensagem é a máscara RetroPad: cada bit é um `RETRO_DEVICE_ID_JOYPAD_*`
//! (B=0, Y=1, SELECT=2, START=3, UP=4, DOWN=5, LEFT=6, RIGHT=7, A=8, X=9, L=10, R=11, L2=12,
//! R2=13, L3=14, R3=15), a mesma dos bytes `[2..4]` do pacote v1 do Remote Play na rede local
//! (`handle_ws_input`, em `crates/remote-play/src/lan_server.rs`). Não existe campo de menu:
//! o botão Guide não tem como ser dito por este canal.
//!
//! Todo datagrama do canal vai como ChannelData de uma única alocação TURN ([`RelayConfig`]): o
//! host nunca manda nada ao IP real de quem entra, e só candidatos de relay da outra ponta são
//! aceitos.

mod driver;
mod error;
mod gate;
mod guest;
mod host;
mod pad;
mod relay;
mod sdp;
mod seat;

#[cfg(test)]
#[allow(dead_code, unused_imports)]
#[path = "../../netplay-transport/tests/common/fake_turn.rs"]
mod fake_turn;

pub use error::SeatError;
pub use guest::{PadSender, PendingGuest, RumbleReader, SeatGuest};
pub use host::{PadReader, RumbleSender, SeatHost};
pub use pad::{
    decode, decode_rumble, encode, encode_rumble, PadError, PadMessage, PadState, RumbleMessage,
    RumbleState, PAD_MESSAGE_LEN, PAD_WIRE_VERSION, RUMBLE_MESSAGE_LEN, RUMBLE_WIRE_TAG,
};
pub use relay::RelayConfig;
pub use seat::{CloseReason, SeatEvent, SeatOptions, SeatStats, PAD_CHANNEL_LABEL};

/// Instala o provedor de criptografia do processo (DTLS), como o `live-publish`, antes de criar
/// um `Rtc`. Pode ser chamada várias vezes: a segunda instalação é ignorada.
pub(crate) fn ensure_crypto() {
    str0m::crypto::from_feature_flags().install_process_default();
}
