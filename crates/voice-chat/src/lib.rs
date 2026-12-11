//! Voz da sala. Por enquanto so prova que o SDK do LiveKit compila e liga.

/// Versao do SDK fixada em `Cargo.toml` (`=0.13.0`); o SDK nao exporta constante.
const SDK_VERSION: &str = "0.13.0";

/// Referencia tipos do SDK e do cpal para o linker de fato trazer os dois.
#[doc(hidden)]
pub fn linked_defaults() -> (livekit::RoomOptions, cpal::SupportedStreamConfigRange) {
    unimplemented!("so garante a ligacao dos tipos; nunca e chamada")
}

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
