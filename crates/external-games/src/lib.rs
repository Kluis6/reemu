//! Descoberta de jogos de PC instalados e detecção em tempo real do jogo em
//! execução (estilo Discord), para integrar presença e check-in automático ao
//! Alvanista.

pub mod discover;
pub mod matcher;
pub mod probe;
pub mod screenshots;
pub mod vdf;
pub mod win_registry;
pub mod xbox_local;

pub use discover::{
    detect_epic_windows, detect_gog_windows, detect_heroic, detect_installed, detect_steam,
    external_game_key, InstalledGame, Sources, Store,
};
pub use matcher::{
    custom_game_from_exe, find_running_game, is_ignored_process_name, match_process_to_game,
    norm_components, normalize_title_for_match, DetectionSource, ProcessSnapshot, RunningGame,
};
pub use probe::{DetectorEvent, StabilityTracker, SysinfoProcessProbe};
pub use screenshots::{
    discover_screenshot_dirs, discover_screenshot_dirs_for_host, DetectedScreenshot,
    ScreenshotSourceKind, ScreenshotWatcher, WatchRoot, MAX_SCREENSHOT_BYTES,
};
pub use win_registry::steam_running_app_id;
