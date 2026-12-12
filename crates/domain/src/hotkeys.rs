//! Hotkeys de sistema (ex: ToggleMenuOverlay), configuráveis pelo usuário.
//! Suportam combinação (janela hold+press) — decisão tomada especificamente
//! para hotkeys, diferente do mapeamento de controle (tecla única).
//! Camada de prioridade acima da resolução normal de RetroPad.

use crate::error::RepoError;
use crate::input::RawInputEvent;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum SystemAction {
    ToggleMenuOverlay,
    QuickSave,
    QuickLoad,
    Rewind,
    CaptureScreenshot,
    ToggleAudioNote,
    ToggleVideoRecording,
    ToggleMicMute,
}

impl SystemAction {
    /// Identificador estável usado como chave nas tabelas (`system_hotkeys`)
    /// e nos comandos do shell. Não muda entre versões.
    pub fn as_wire(&self) -> &'static str {
        match self {
            SystemAction::ToggleMenuOverlay => "toggle_menu_overlay",
            SystemAction::QuickSave => "quick_save",
            SystemAction::QuickLoad => "quick_load",
            SystemAction::Rewind => "rewind",
            SystemAction::CaptureScreenshot => "capture_screenshot",
            SystemAction::ToggleAudioNote => "toggle_audio_note",
            SystemAction::ToggleVideoRecording => "toggle_video_recording",
            SystemAction::ToggleMicMute => "toggle_mic_mute",
        }
    }

    pub fn from_wire(s: &str) -> Option<Self> {
        Some(match s {
            "toggle_menu_overlay" => SystemAction::ToggleMenuOverlay,
            "quick_save" => SystemAction::QuickSave,
            "quick_load" => SystemAction::QuickLoad,
            "rewind" => SystemAction::Rewind,
            "capture_screenshot" => SystemAction::CaptureScreenshot,
            "toggle_audio_note" => SystemAction::ToggleAudioNote,
            "toggle_video_recording" => SystemAction::ToggleVideoRecording,
            "toggle_mic_mute" => SystemAction::ToggleMicMute,
            _ => return None,
        })
    }

    pub const ALL: [SystemAction; 8] = [
        SystemAction::ToggleMenuOverlay,
        SystemAction::QuickSave,
        SystemAction::QuickLoad,
        SystemAction::Rewind,
        SystemAction::CaptureScreenshot,
        SystemAction::ToggleAudioNote,
        SystemAction::ToggleVideoRecording,
        SystemAction::ToggleMicMute,
    ];
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotkeyBinding {
    pub action: SystemAction,
    /// Um ou dois eventos (combinação hold+press). Tecla única = Vec de 1.
    pub trigger: Vec<RawInputEvent>,
    pub device_guid: Option<String>,
}

pub trait HotkeyResolver: Send + Sync {
    fn resolve(&self, events: &[RawInputEvent]) -> Option<SystemAction>;
    fn set_binding(&mut self, binding: HotkeyBinding) -> Result<(), String>;
}

/// Persistência das hotkeys de sistema (tabela `system_hotkeys`). Uma linha
/// por `SystemAction` — `set` substitui o binding anterior da mesma ação.
/// Implementado pelo crate `db`.
#[async_trait]
pub trait SystemHotkeyRepository: Send + Sync {
    async fn list(&self) -> Result<Vec<HotkeyBinding>, RepoError>;
    async fn set(&self, binding: &HotkeyBinding) -> Result<(), RepoError>;
    async fn delete(&self, action: SystemAction) -> Result<(), RepoError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn toggle_mic_mute_round_trips_on_the_wire() {
        assert_eq!(SystemAction::ToggleMicMute.as_wire(), "toggle_mic_mute");
        assert_eq!(
            SystemAction::from_wire("toggle_mic_mute"),
            Some(SystemAction::ToggleMicMute)
        );
    }

    #[test]
    fn all_lists_every_action_once() {
        assert_eq!(SystemAction::ALL.len(), 8);
        let wires: HashSet<&str> = SystemAction::ALL.iter().map(|a| a.as_wire()).collect();
        assert_eq!(wires.len(), SystemAction::ALL.len());
        for a in SystemAction::ALL {
            assert_eq!(SystemAction::from_wire(a.as_wire()), Some(a));
        }
        assert!(SystemAction::ALL.contains(&SystemAction::ToggleMicMute));
    }
}
