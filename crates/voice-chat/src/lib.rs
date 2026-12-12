//! Voz da sala pelo SDK do LiveKit: conecta, captura o microfone, cancela o
//! eco do que sai pela caixa de som (jogo e voz recebida), publica o microfone
//! e toca o que os outros falam. Ver `VoiceSession`.

mod apm;
mod capture;
pub mod cues;
mod engine;
pub mod frames;
mod playout;
pub mod reference;
pub mod resample;
mod ringer;
#[cfg(feature = "test-io")]
pub mod test_io;

pub use cues::Cue;
pub use engine::{list_devices, Devices, EngineEvent, VoiceError, VoiceSession};
pub use ringer::Ringer;

/// Taxa unica do caminho de voz: 48 kHz, mono, 16 bits.
pub const RATE: u32 = 48_000;
/// 10 ms mono em 48 kHz: o quadro que o processamento de audio exige.
pub const FRAME: usize = 480;

/// Versao do SDK fixada em `Cargo.toml` (`=0.13.0`); o SDK nao exporta constante.
const SDK_VERSION: &str = "0.13.0";

pub fn sdk_version() -> &'static str {
    SDK_VERSION
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sdk_links_and_reports_its_version() {
        assert!(!sdk_version().is_empty());
        let _ = livekit::RoomOptions::default();
    }

    #[test]
    fn version_matches_the_pinned_dependency() {
        let manifest = include_str!("../Cargo.toml");
        assert!(manifest.contains(&format!("version = \"={SDK_VERSION}\"")));
    }
}
