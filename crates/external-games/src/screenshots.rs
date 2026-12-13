//! Descoberta de pastas de screenshots de jogos de PC (Steam, Windows Game Bar,
//! NVIDIA, AMD, capturas do sistema e pastas customizadas) e observador com
//! verificação de estabilidade de escrita (nunca emite imagem pela metade).

use crate::discover::{Sources, Store};
use crate::matcher::RunningGame;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Limite compatível com o upload de screenshots do `gamelog.rs` (25 MiB).
pub const MAX_SCREENSHOT_BYTES: u64 = 25 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenshotSourceKind {
    Steam,
    WindowsCaptures,
    Nvidia,
    Amd,
    SystemScreenshots,
    CustomFolder,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchRoot {
    pub path: PathBuf,
    pub kind: ScreenshotSourceKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedScreenshot {
    pub path: PathBuf,
    pub file_name: String,
    pub size_bytes: u64,
    pub modified_ms: i64,
    pub source: ScreenshotSourceKind,
}

fn is_supported_screenshot_ext(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp"
    )
}

fn system_time_to_ms(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn sanitize_folder_candidate(title: &str) -> String {
    title
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Descobre todas as pastas de screenshots relevantes para o jogo de PC ativo.
/// Apenas pastas que já existem no disco entram na lista retornada.
pub fn discover_screenshot_dirs(
    steam_roots: &[PathBuf],
    home_dir: Option<&Path>,
    active_game: &RunningGame,
    extra_dirs: &[PathBuf],
) -> Vec<WatchRoot> {
    let mut out = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    let mut push_if_dir = |path: PathBuf, kind: ScreenshotSourceKind| {
        if path.is_dir() && seen.insert(path.clone()) {
            out.push(WatchRoot { path, kind });
        }
    };

    // 1. Steam: `<SteamRoot>/userdata/<account_id>/760/remote/<appId>/screenshots/`
    //    (caminho determinístico por AppID - melhor precisão possível).
    if active_game.store == Store::Steam && !active_game.store_id.trim().is_empty() {
        for root in steam_roots {
            let userdata = root.join("userdata");
            let Ok(rd) = std::fs::read_dir(&userdata) else {
                continue;
            };
            for entry in rd.flatten() {
                if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                    continue;
                }
                let shots = entry
                    .path()
                    .join("760")
                    .join("remote")
                    .join(&active_game.store_id)
                    .join("screenshots");
                push_if_dir(shots, ScreenshotSourceKind::Steam);
            }
        }
    }

    // 2. Pastas padrão do sistema operacional (Windows Game Bar, NVIDIA, AMD, PrintScreen).
    if let Some(home) = home_dir {
        let videos = home.join("Videos");
        let pictures = home.join("Pictures");
        let game_folder = sanitize_folder_candidate(&active_game.title);

        push_if_dir(
            videos.join("Captures"),
            ScreenshotSourceKind::WindowsCaptures,
        );

        if !game_folder.is_empty() {
            push_if_dir(videos.join(&game_folder), ScreenshotSourceKind::Nvidia);
            push_if_dir(
                videos.join("Radeon ReLive").join(&game_folder),
                ScreenshotSourceKind::Amd,
            );
        }
        push_if_dir(videos.join("Radeon ReLive"), ScreenshotSourceKind::Amd);
        push_if_dir(
            pictures.join("Screenshots"),
            ScreenshotSourceKind::SystemScreenshots,
        );
    }

    // 3. Pastas customizadas cadastradas pela pessoa.
    for dir in extra_dirs {
        push_if_dir(dir.clone(), ScreenshotSourceKind::CustomFolder);
    }

    out
}

/// Atalho que usa `Sources::discover()` e `USERPROFILE`/`HOME` da máquina atual.
pub fn discover_screenshot_dirs_for_host(
    active_game: &RunningGame,
    extra_dirs: &[PathBuf],
) -> Vec<WatchRoot> {
    let sources = Sources::discover();
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    discover_screenshot_dirs(
        &sources.steam_roots,
        home.as_deref(),
        active_game,
        extra_dirs,
    )
}

#[derive(Clone, Debug)]
struct PendingFile {
    size: u64,
    modified_ms: i64,
    stable_since: Instant,
    source: ScreenshotSourceKind,
}

/// Observador de screenshots por sessão:
/// - Ignora arquivos com `mtime` anterior ao início da sessão (menos uma folga
///   de 2 s para diferença de granularidade de relógio do filesystem).
/// - Exige que `(size, modified_ms)` fique inalterado por `stable_after` antes
///   de emitir o arquivo (evita ler PNG/JPG pela metade durante o flush do jogo).
/// - Nunca emite o mesmo caminho duas vezes na mesma sessão.
pub struct ScreenshotWatcher {
    stable_after: Duration,
    min_mtime_ms: i64,
    pending: HashMap<PathBuf, PendingFile>,
    emitted: HashSet<PathBuf>,
}

impl ScreenshotWatcher {
    pub fn new(stable_after: Duration) -> Self {
        Self {
            stable_after,
            min_mtime_ms: i64::MAX,
            pending: HashMap::new(),
            emitted: HashSet::new(),
        }
    }

    pub fn start_session(&mut self, started_at: SystemTime) {
        self.pending.clear();
        self.emitted.clear();
        self.min_mtime_ms = system_time_to_ms(started_at).saturating_sub(2_000);
    }

    pub fn clear(&mut self) {
        self.pending.clear();
        self.emitted.clear();
        self.min_mtime_ms = i64::MAX;
    }

    pub fn poll(&mut self, roots: &[WatchRoot], now: Instant) -> Vec<DetectedScreenshot> {
        let mut ready = Vec::new();
        let mut seen_this_tick: HashSet<PathBuf> = HashSet::new();

        for root in roots {
            let Ok(rd) = std::fs::read_dir(&root.path) else {
                continue;
            };
            for entry in rd.flatten() {
                let path = entry.path();
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                // Ignora subdiretórios (como `thumbnails/` da Steam) e arquivos ocultos/temporários.
                if !ft.is_file() || !is_supported_screenshot_ext(&path) {
                    continue;
                }
                let Some(file_name) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned)
                else {
                    continue;
                };
                if file_name.starts_with('.') {
                    continue;
                }
                if self.emitted.contains(&path) {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                let size = meta.len();
                if size == 0 || size > MAX_SCREENSHOT_BYTES {
                    continue;
                }
                let modified_ms = meta.modified().map(system_time_to_ms).unwrap_or(0);
                if modified_ms < self.min_mtime_ms {
                    continue;
                }

                seen_this_tick.insert(path.clone());

                let should_emit = match self.pending.get_mut(&path) {
                    Some(prev) if prev.size == size && prev.modified_ms == modified_ms => {
                        now.saturating_duration_since(prev.stable_since) >= self.stable_after
                    }
                    _ => {
                        self.pending.insert(
                            path.clone(),
                            PendingFile {
                                size,
                                modified_ms,
                                stable_since: now,
                                source: root.kind,
                            },
                        );
                        self.stable_after.is_zero()
                    }
                };

                if should_emit {
                    let source = self
                        .pending
                        .remove(&path)
                        .map(|p| p.source)
                        .unwrap_or(root.kind);
                    self.emitted.insert(path.clone());
                    ready.push(DetectedScreenshot {
                        path,
                        file_name,
                        size_bytes: size,
                        modified_ms,
                        source,
                    });
                }
            }
        }

        // Remove da fila de pendência arquivos que sumiram antes de estabilizar.
        self.pending.retain(|p, _| seen_this_tick.contains(p));
        ready.sort_by_key(|s| s.modified_ms);
        ready
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matcher::DetectionSource;
    use tempfile::tempdir;

    fn sample_running_steam() -> RunningGame {
        RunningGame {
            key: "steam:1145360".into(),
            store: Store::Steam,
            store_id: "1145360".into(),
            title: "Hades".into(),
            install_dir: PathBuf::from("/games/Hades"),
            source: DetectionSource::SteamRegistry,
            matched_process: None,
            process_run_secs: 0,
        }
    }

    #[test]
    fn discovers_steam_windows_nvidia_and_custom_dirs() {
        let dir = tempdir().unwrap();
        let steam_root = dir.path().join("Steam");
        let steam_shots = steam_root.join("userdata/123456/760/remote/1145360/screenshots");
        let home = dir.path().join("Home");
        let captures = home.join("Videos/Captures");
        let nvidia = home.join("Videos/Hades");
        let custom = dir.path().join("MyShots");

        std::fs::create_dir_all(&steam_shots).unwrap();
        std::fs::create_dir_all(&captures).unwrap();
        std::fs::create_dir_all(&nvidia).unwrap();
        std::fs::create_dir_all(&custom).unwrap();

        let found = discover_screenshot_dirs(
            &[steam_root],
            Some(&home),
            &sample_running_steam(),
            std::slice::from_ref(&custom),
        );
        let kinds: Vec<ScreenshotSourceKind> = found.iter().map(|w| w.kind).collect();
        assert_eq!(
            kinds,
            vec![
                ScreenshotSourceKind::Steam,
                ScreenshotSourceKind::WindowsCaptures,
                ScreenshotSourceKind::Nvidia,
                ScreenshotSourceKind::CustomFolder,
            ]
        );
    }

    #[test]
    fn waits_for_write_stability_ignores_thumbnails_and_never_emits_twice() {
        let dir = tempdir().unwrap();
        let shots = dir.path().join("screenshots");
        let thumbs = shots.join("thumbnails");
        std::fs::create_dir_all(&thumbs).unwrap();

        let mut watcher = ScreenshotWatcher::new(Duration::from_secs(2));
        watcher.start_session(SystemTime::now());

        let shot_path = shots.join("20261212_1.png");
        let thumb_path = thumbs.join("20261212_1.png");
        let temp_path = shots.join("in_progress.tmp");
        std::fs::write(&shot_path, b"fake-png-bytes").unwrap();
        std::fs::write(&thumb_path, b"thumb-bytes").unwrap();
        std::fs::write(&temp_path, b"temp-bytes").unwrap();

        let roots = vec![WatchRoot {
            path: shots,
            kind: ScreenshotSourceKind::Steam,
        }];
        let t0 = Instant::now();

        // Primeiro poll registra pendência.
        assert!(watcher.poll(&roots, t0).is_empty());
        // 1s depois ainda não estabilizou.
        assert!(watcher.poll(&roots, t0 + Duration::from_secs(1)).is_empty());

        // Aos 2s emite apenas a screenshot principal (ignora thumbnail e .tmp).
        let emitted = watcher.poll(&roots, t0 + Duration::from_secs(2));
        assert_eq!(emitted.len(), 1);
        assert_eq!(emitted[0].file_name, "20261212_1.png");
        assert_eq!(emitted[0].source, ScreenshotSourceKind::Steam);

        // Próximo poll não emite novamente.
        assert!(watcher.poll(&roots, t0 + Duration::from_secs(5)).is_empty());
    }

    #[test]
    fn ignores_old_screenshots_from_before_session() {
        let dir = tempdir().unwrap();
        let shots = dir.path().join("Captures");
        std::fs::create_dir_all(&shots).unwrap();
        std::fs::write(shots.join("old.png"), b"old-shot").unwrap();

        let mut watcher = ScreenshotWatcher::new(Duration::ZERO);
        // Sessão começou 10 minutos no futuro em relação ao arquivo existente.
        watcher.start_session(SystemTime::now() + Duration::from_secs(600));

        let roots = vec![WatchRoot {
            path: shots,
            kind: ScreenshotSourceKind::WindowsCaptures,
        }];
        assert!(watcher.poll(&roots, Instant::now()).is_empty());
    }
}
