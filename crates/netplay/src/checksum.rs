//! Checksum do estado para detecção de deriva: xxh32 com seed 0 e o período
//! de checagem conforme a fonte (RAM do sistema ou estado serializado).

use crate::{Frame, CHECKSUM_EVERY, CHECKSUM_EVERY_LARGE, LARGE_STATE_BYTES};
use twox_hash::XxHash32;

/// Hash xxh32 com seed 0 dos bytes dados.
pub fn xxh32(data: &[u8]) -> u32 {
    XxHash32::oneshot(0, data)
}

/// Período, em frames, entre checagens de checksum.
///
/// Com a RAM do sistema disponível o período é sempre [`CHECKSUM_EVERY`]. Sem
/// ela, o estado serializado é usado; se ele passar de [`LARGE_STATE_BYTES`],
/// a checagem fica espaçada para [`CHECKSUM_EVERY_LARGE`] para não pesar no frame.
pub fn checksum_period(has_system_ram: bool, state_size: usize) -> Frame {
    if !has_system_ram && state_size > LARGE_STATE_BYTES {
        CHECKSUM_EVERY_LARGE
    } else {
        CHECKSUM_EVERY
    }
}

/// De onde vêm os bytes que alimentam o checksum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksumSource {
    /// Região de RAM do sistema exposta pelo núcleo.
    SystemRam,
    /// Estado serializado completo, usado quando a RAM não é exposta.
    SerializedState,
}

/// Escolhe a fonte do checksum conforme o núcleo expõe ou não a RAM do sistema.
pub fn checksum_source(has_system_ram: bool) -> ChecksumSource {
    if has_system_ram {
        ChecksumSource::SystemRam
    } else {
        ChecksumSource::SerializedState
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xxh32_matches_the_reference_vectors() {
        // vetores da suíte de referência do xxHash, seed 0; se o teste discordar,
        // confira com `xxhsum -H0` antes de trocar o valor (regra 17 do CLAUDE.md)
        assert_eq!(xxh32(b""), 0x02CC_5D05);
        assert_eq!(xxh32(b"abc"), 0x32D1_53FF);
    }

    #[test]
    fn xxh32_changes_with_one_byte() {
        assert_ne!(
            xxh32(&[0u8; 4096]),
            xxh32(&{
                let mut v = [0u8; 4096];
                v[1000] = 1;
                v
            })
        );
    }

    #[test]
    fn checksum_period_is_60_with_system_ram() {
        assert_eq!(checksum_period(true, 50 * 1024 * 1024), 60);
    }

    #[test]
    fn checksum_period_falls_back_to_state() {
        assert_eq!(checksum_period(false, 1024), 60);
        assert_eq!(checksum_period(false, 3 * 1024 * 1024), 300);
        assert_eq!(checksum_source(false), ChecksumSource::SerializedState);
    }
}
