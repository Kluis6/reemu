//! Formato v2 da mensagem de controle: 19 bytes, little-endian.
//!
//! `[0]` versão (2), `[1..5]` seq `u32`, `[5..7]` botões `u16` (máscara RetroPad),
//! `[7..15]` `lx`, `ly`, `rx`, `ry` (`i16`), `[15..19]` `l2`, `r2` (`u16`).

use thiserror::Error;

/// Versão do formato no primeiro byte.
pub const PAD_WIRE_VERSION: u8 = 2;
/// Tamanho fixo da mensagem, em bytes.
pub const PAD_MESSAGE_LEN: usize = 19;

/// Tag do formato de vibração (host → convidado) no primeiro byte.
pub const RUMBLE_WIRE_TAG: u8 = 0x81;
/// Tamanho fixo da mensagem de vibração, em bytes:
/// `[0]` tag (`0x81`), `[1..5]` seq `u32` LE, `[5..7]` strong `u16` LE, `[7..9]` weak `u16` LE.
pub const RUMBLE_MESSAGE_LEN: usize = 9;

/// Estado de vibração (motores forte e fraco do libretro: `0..=65535`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RumbleState {
    pub strong: u16,
    pub weak: u16,
}

impl RumbleState {
    pub fn is_zero(self) -> bool {
        self.strong == 0 && self.weak == 0
    }
}

/// Uma mensagem de vibração: número de sequência e intensidades.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RumbleMessage {
    pub seq: u32,
    pub rumble: RumbleState,
}

/// Serializa a mensagem de vibração nos 9 bytes little-endian.
pub fn encode_rumble(msg: &RumbleMessage) -> [u8; RUMBLE_MESSAGE_LEN] {
    let mut b = [0u8; RUMBLE_MESSAGE_LEN];
    b[0] = RUMBLE_WIRE_TAG;
    b[1..5].copy_from_slice(&msg.seq.to_le_bytes());
    b[5..7].copy_from_slice(&msg.rumble.strong.to_le_bytes());
    b[7..9].copy_from_slice(&msg.rumble.weak.to_le_bytes());
    b
}

/// Lê uma mensagem de vibração nos 9 bytes little-endian.
pub fn decode_rumble(bytes: &[u8]) -> Result<RumbleMessage, PadError> {
    if bytes.len() != RUMBLE_MESSAGE_LEN {
        return Err(PadError::Length(bytes.len()));
    }
    if bytes[0] != RUMBLE_WIRE_TAG {
        return Err(PadError::Version(bytes[0]));
    }
    Ok(RumbleMessage {
        seq: u32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]),
        rumble: RumbleState {
            strong: u16::from_le_bytes([bytes[5], bytes[6]]),
            weak: u16::from_le_bytes([bytes[7], bytes[8]]),
        },
    })
}

/// Estado de um controle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PadState {
    /// Máscara RetroPad: bit = `RETRO_DEVICE_ID_JOYPAD_*`.
    pub buttons: u16,
    /// Analógico esquerdo (x, y).
    pub left: (i16, i16),
    /// Analógico direito (x, y).
    pub right: (i16, i16),
    /// Gatilhos analógicos (l2, r2).
    pub triggers: (u16, u16),
}

/// Uma mensagem de controle: número de sequência e estado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PadMessage {
    /// Número de sequência, crescente com volta no `u32`.
    pub seq: u32,
    /// Estado do controle.
    pub pad: PadState,
}

/// Erros ao ler uma mensagem.
#[derive(Debug, PartialEq, Eq, Error)]
pub enum PadError {
    /// A mensagem não tem 19 bytes.
    #[error("tamanho {0}, esperado 19")]
    Length(usize),
    /// O primeiro byte não é a versão 2.
    #[error("versão {0}, esperada 2")]
    Version(u8),
}

/// Serializa a mensagem nos 19 bytes do formato v2.
pub fn encode(msg: &PadMessage) -> [u8; PAD_MESSAGE_LEN] {
    let mut b = [0u8; PAD_MESSAGE_LEN];
    b[0] = PAD_WIRE_VERSION;
    b[1..5].copy_from_slice(&msg.seq.to_le_bytes());
    b[5..7].copy_from_slice(&msg.pad.buttons.to_le_bytes());
    b[7..9].copy_from_slice(&msg.pad.left.0.to_le_bytes());
    b[9..11].copy_from_slice(&msg.pad.left.1.to_le_bytes());
    b[11..13].copy_from_slice(&msg.pad.right.0.to_le_bytes());
    b[13..15].copy_from_slice(&msg.pad.right.1.to_le_bytes());
    b[15..17].copy_from_slice(&msg.pad.triggers.0.to_le_bytes());
    b[17..19].copy_from_slice(&msg.pad.triggers.1.to_le_bytes());
    b
}

/// Lê uma mensagem do formato v2.
pub fn decode(bytes: &[u8]) -> Result<PadMessage, PadError> {
    if bytes.len() != PAD_MESSAGE_LEN {
        return Err(PadError::Length(bytes.len()));
    }
    if bytes[0] != PAD_WIRE_VERSION {
        return Err(PadError::Version(bytes[0]));
    }
    let u16_at = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let i16_at = |i: usize| i16::from_le_bytes([bytes[i], bytes[i + 1]]);
    Ok(PadMessage {
        seq: u32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]),
        pad: PadState {
            buttons: u16_at(5),
            left: (i16_at(7), i16_at(9)),
            right: (i16_at(11), i16_at(13)),
            triggers: (u16_at(15), u16_at(17)),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Cada campo tem valor distinto dos outros: uma troca de campos ou de ordem de bytes falha.
    const VETOR: [u8; 19] = [
        2, 0x04, 0x03, 0x02, 0x01, 0x01, 0x80, 0x00, 0x80, 0xFF, 0x7F, 0x34, 0x12, 0xFE, 0xFF,
        0xFF, 0x00, 0x00, 0xFF,
    ];

    fn mensagem_do_vetor() -> PadMessage {
        PadMessage {
            seq: 0x0102_0304,
            pad: PadState {
                buttons: 0x8001,
                left: (-32768, 32767),
                right: (0x1234, -2),
                triggers: (0x00FF, 0xFF00),
            },
        }
    }

    #[test]
    fn codifica_o_vetor() {
        assert_eq!(encode(&mensagem_do_vetor()), VETOR);
    }

    #[test]
    fn decodifica_o_vetor() {
        assert_eq!(decode(&VETOR), Ok(mensagem_do_vetor()));
    }

    #[test]
    fn recusa_tamanho_errado() {
        assert_eq!(decode(&VETOR[..18]), Err(PadError::Length(18)));
        let mut v = VETOR.to_vec();
        v.push(0);
        assert_eq!(decode(&v), Err(PadError::Length(20)));
    }

    #[test]
    fn recusa_versao_1() {
        let mut v = VETOR;
        v[0] = 1;
        assert_eq!(decode(&v), Err(PadError::Version(1)));
    }

    // Vetor de referência para vibração (deve bater byte a byte com `seatPad.ts` no Alvanista).
    const VETOR_RUMBLE: [u8; 9] = [0x81, 0x04, 0x03, 0x02, 0x01, 0x34, 0x12, 0xCD, 0xAB];

    #[test]
    fn codifica_e_decodifica_vetor_rumble() {
        let msg = RumbleMessage {
            seq: 0x0102_0304,
            rumble: RumbleState {
                strong: 0x1234,
                weak: 0xABCD,
            },
        };
        assert_eq!(encode_rumble(&msg), VETOR_RUMBLE);
        assert_eq!(decode_rumble(&VETOR_RUMBLE), Ok(msg));
        assert_eq!(decode_rumble(&VETOR_RUMBLE[..8]), Err(PadError::Length(8)));
        let mut bad = VETOR_RUMBLE;
        bad[0] = 2;
        assert_eq!(decode_rumble(&bad), Err(PadError::Version(2)));
    }
}
