//! Integracao nativa do "Meu Log" (Alvanista / GameKave) e da thread automatica
//! de check-in da sessao (conquistas RetroAchievements + capturas de tela,
//! notas de audio e gravacoes de video).
//!
//! Funciona para qualquer jogo mapeado no catalogo GameKave/Alvanista
//! (`game_uuid`), com ou sem RetroAchievements, e tambem salva todas as
//! capturas localmente em `<dados>/screenshots` e `<dados>/recordings`.

use crate::alvanista::client::{partner_error_code, ClientError};
use crate::alvanista::Alvanista;
use crate::app_error::AppError;
use crate::commands::{AppState, VideoMenu};
use achievements::RaLoadedSnapshot;
use audio_desktop::mic::{start_mic_recording, MicRecorderHandle};
use domain::hotkeys::{HotkeyBinding, SystemAction, SystemHotkeyRepository};
use domain::library::RomRepository;
use domain::metadata::MetadataRepository;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};

const PREFS_FILE: &str = "gamelog_prefs.json";
const LOCAL_UPLOADS_LEDGER_FILE: &str = "gamelog_local_uploads.json";
const MAX_LOCAL_SCREENSHOT_BYTES: u64 = 25 * 1024 * 1024;
/// Limite de nota de audio no GameKave e 15 min (900_000 ms). Paramos com folga.
const MAX_AUDIO_NOTE_DURATION: Duration = Duration::from_secs(895);
/// Intervalo entre amostras de quadro durante gravacao de video (~30 fps).
const VIDEO_FRAME_INTERVAL_MS: u64 = 33;
/// Resolucao maxima de gravacao de video em tempo real.
const MAX_VIDEO_WIDTH: u32 = 1280;
const MAX_VIDEO_HEIGHT: u32 = 720;
/// Batimento periodico da sessao de check-in ativo para atualizar tempo jogado
/// e sincronizar trofeus ganhos durante a partida.
const PLAY_SESSION_HEARTBEAT_INTERVAL: Duration = Duration::from_secs(120);
const ACHIEVEMENTS_REFRESH_EVENT: &str = "alvanista-achievements-refresh";

type VideoFramePacket = (u32, u32, Vec<u8>);

static VIDEO_TAP_ACTIVE: AtomicBool = AtomicBool::new(false);
static LAST_VIDEO_SAMPLE_MS: AtomicU64 = AtomicU64::new(0);
static VIDEO_FRAME_TX: Mutex<Option<SyncSender<VideoFramePacket>>> = Mutex::new(None);

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Fast-path chamado no `reemu-video-pump` e no `poll_frame`.
/// Quando nao ha gravacao ativa, faz apenas uma leitura atomica `Relaxed`.
pub fn should_sample_video_frame() -> bool {
    if !VIDEO_TAP_ACTIVE.load(Ordering::Relaxed) {
        return false;
    }
    let now = now_epoch_ms();
    let prev = LAST_VIDEO_SAMPLE_MS.load(Ordering::Relaxed);
    if now.saturating_sub(prev) < VIDEO_FRAME_INTERVAL_MS {
        return false;
    }
    LAST_VIDEO_SAMPLE_MS
        .compare_exchange(prev, now, Ordering::Relaxed, Ordering::Relaxed)
        .is_ok()
}

pub fn push_video_frame(w: u32, h: u32, rgba: Vec<u8>) {
    if !VIDEO_TAP_ACTIVE.load(Ordering::Relaxed) || w == 0 || h == 0 {
        return;
    }
    if let Ok(guard) = VIDEO_FRAME_TX.try_lock() {
        if let Some(tx) = guard.as_ref() {
            let _ = tx.try_send((w, h, rgba));
        }
    }
}

fn apply_no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

fn probe_ffmpeg(candidate: &Path) -> bool {
    let mut cmd = Command::new(candidate);
    apply_no_window(&mut cmd);
    cmd.arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

pub fn discover_ffmpeg_bin(data_dir: &Path) -> Option<PathBuf> {
    if let Some(env_bin) = std::env::var_os("FFMPEG_BIN") {
        let p = PathBuf::from(env_bin);
        if probe_ffmpeg(&p) {
            return Some(p);
        }
    }

    let local_tool = if cfg!(windows) {
        data_dir.join("tools").join("ffmpeg.exe")
    } else {
        data_dir.join("tools").join("ffmpeg")
    };
    if local_tool.is_file() && probe_ffmpeg(&local_tool) {
        return Some(local_tool);
    }

    let path_cmd = PathBuf::from(if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    });
    if probe_ffmpeg(&path_cmd) {
        return Some(path_cmd);
    }

    #[cfg(windows)]
    {
        if let Some(local_app) = std::env::var_os("LOCALAPPDATA") {
            let base = PathBuf::from(local_app);
            let winget_link = base
                .join("Microsoft")
                .join("WinGet")
                .join("Links")
                .join("ffmpeg.exe");
            if winget_link.is_file() && probe_ffmpeg(&winget_link) {
                return Some(winget_link);
            }
            let packages = base.join("Microsoft").join("WinGet").join("Packages");
            if packages.is_dir() {
                for entry in walkdir::WalkDir::new(packages)
                    .max_depth(4)
                    .into_iter()
                    .flatten()
                {
                    if entry.file_type().is_file()
                        && entry
                            .file_name()
                            .to_str()
                            .is_some_and(|n| n.eq_ignore_ascii_case("ffmpeg.exe"))
                        && probe_ffmpeg(entry.path())
                    {
                        return Some(entry.path().to_path_buf());
                    }
                }
            }
        }
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            let scoop = PathBuf::from(profile)
                .join("scoop")
                .join("shims")
                .join("ffmpeg.exe");
            if scoop.is_file() && probe_ffmpeg(&scoop) {
                return Some(scoop);
            }
        }
        let choco = PathBuf::from(r"C:\ProgramData\chocolatey\bin\ffmpeg.exe");
        if choco.is_file() && probe_ffmpeg(&choco) {
            return Some(choco);
        }
    }

    None
}

fn normalize_visibility(raw: Option<&str>, fallback: &str) -> String {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("public") => "public".to_owned(),
        Some("friends") => "friends".to_owned(),
        Some("private") => "private".to_owned(),
        _ => fallback.to_owned(),
    }
}

fn is_valid_uuid(raw: &str) -> bool {
    let s = raw.trim();
    if s.len() != 36 {
        return false;
    }
    for (idx, b) in s.bytes().enumerate() {
        let hyphen = matches!(idx, 8 | 13 | 18 | 23);
        if hyphen {
            if b != b'-' {
                return false;
            }
        } else if !b.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GamelogPrefsFile {
    #[serde(default = "default_true")]
    pub auto_session_checkin: bool,
    #[serde(default = "default_true")]
    pub auto_attach_captures: bool,
    #[serde(default = "default_visibility")]
    pub visibility: String,
    /// Flag da primeira versao da semeadura (so os atalhos do Meu Log). Uma
    /// instalacao com ela ligada e sem `seeded_hotkeys` ja recebeu
    /// `LEGACY_SEEDED_HOTKEYS`.
    #[serde(default)]
    pub hotkeys_seeded: bool,
    /// Nomes (`SystemAction::as_wire`) dos atalhos padrao ja tratados, para
    /// que um atalho novo chegue a quem ja tinha semeado e um que a pessoa
    /// apagou nao volte.
    #[serde(default)]
    pub seeded_hotkeys: Vec<String>,
}

/// O que a semeadura de uma unica vez cobria antes de ser por acao.
const LEGACY_SEEDED_HOTKEYS: [SystemAction; 3] = [
    SystemAction::CaptureScreenshot,
    SystemAction::ToggleAudioNote,
    SystemAction::ToggleVideoRecording,
];

fn default_true() -> bool {
    true
}

fn default_visibility() -> String {
    "friends".to_owned()
}

impl Default for GamelogPrefsFile {
    fn default() -> Self {
        Self {
            auto_session_checkin: true,
            auto_attach_captures: true,
            visibility: default_visibility(),
            hotkeys_seeded: false,
            seeded_hotkeys: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GamelogPrefsDto {
    pub auto_session_checkin: bool,
    pub auto_attach_captures: bool,
    pub visibility: String,
}

impl From<&GamelogPrefsFile> for GamelogPrefsDto {
    fn from(p: &GamelogPrefsFile) -> Self {
        Self {
            auto_session_checkin: p.auto_session_checkin,
            auto_attach_captures: p.auto_attach_captures,
            visibility: p.visibility.clone(),
        }
    }
}

fn read_prefs_file(data_dir: &Path) -> GamelogPrefsFile {
    let path = data_dir.join(PREFS_FILE);
    std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<GamelogPrefsFile>(&b).ok())
        .unwrap_or_default()
}

fn write_prefs_file(data_dir: &Path, prefs: &GamelogPrefsFile) -> Result<(), String> {
    let path = data_dir.join(PREFS_FILE);
    let bytes = serde_json::to_vec_pretty(prefs).map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

/// Semeia os atalhos padrao do Meu Log (`F8`, `F9`, `F10`) e o do microfone da
/// ligacao (`F7`), cada um uma unica vez por instalacao: so entra o padrao cuja
/// acao ainda nao esta em `seeded_hotkeys`, sem sobrescrever tecla ocupada nem
/// acao que a pessoa ja gravou, e todo padrao tratado fica registrado (apagado
/// depois, nao volta).
pub async fn seed_default_hotkeys_once(data_dir: &Path, pool: &db::Db) {
    let mut prefs = read_prefs_file(data_dir);
    if prefs.hotkeys_seeded && prefs.seeded_hotkeys.is_empty() {
        prefs.seeded_hotkeys = LEGACY_SEEDED_HOTKEYS
            .iter()
            .map(|a| a.as_wire().to_owned())
            .collect();
    }
    let defaults = [
        (SystemAction::CaptureScreenshot, "F8"),
        (SystemAction::ToggleAudioNote, "F9"),
        (SystemAction::ToggleVideoRecording, "F10"),
        (SystemAction::ToggleMicMute, "F7"),
    ];
    let pending: Vec<_> = defaults
        .iter()
        .filter(|(a, _)| !prefs.seeded_hotkeys.iter().any(|w| w == a.as_wire()))
        .collect();
    if pending.is_empty() {
        return;
    }
    let repo = db::SystemHotkeysRepo::new(pool.clone());
    let Ok(mut existing) = repo.list().await else {
        return;
    };

    // Garante F1 pro menu caso o banco esteja completamente vazio, para que
    // `load_system_hotkeys` nao deixe de adicionar F1 por encontrarmos a tabela populada.
    if !prefs.hotkeys_seeded && existing.is_empty() {
        let f1 = HotkeyBinding {
            action: SystemAction::ToggleMenuOverlay,
            trigger: vec![domain::input::RawInputEvent::Keyboard {
                scancode: input_desktop::keymap::key_scancode("F1"),
            }],
            device_guid: None,
        };
        if repo.set(&f1).await.is_ok() {
            existing.push(f1);
        }
    }

    for (action, key_code) in pending.iter().map(|d| **d) {
        let sc = input_desktop::keymap::key_scancode(key_code);
        let trigger = vec![domain::input::RawInputEvent::Keyboard { scancode: sc }];
        let taken = existing.iter().any(|b| b.action == action)
            || existing.iter().any(|b| b.trigger == trigger);
        if !taken {
            let binding = HotkeyBinding {
                action,
                trigger,
                device_guid: None,
            };
            if repo.set(&binding).await.is_err() {
                continue;
            }
            existing.push(binding);
        }
        prefs.seeded_hotkeys.push(action.as_wire().to_owned());
    }

    prefs.hotkeys_seeded = true;
    let _ = write_prefs_file(data_dir, &prefs);
}

#[derive(Debug, Clone, Default)]
struct ActivePlaySession {
    rom_id: Option<String>,
    /// Chave de jogo externo de PC (`steam:<id>`, `xbox:<id>`, `epic:<id>`, `gog:<id>`, `custom:<path>`).
    /// `None` quando a sessão pertence a um core emulado pelo ReEmu.
    external_key: Option<String>,
    /// Loja de origem do jogo externo (`xbox`, `steam`, `gog`, `epic`, etc.).
    external_store: Option<String>,
    game_id: Option<String>,
    game_title: Option<String>,
    system_id: Option<String>,
    ra_game_id: u32,
    hardcore: bool,
    session_id: Option<i64>,
    checkin_id: Option<String>,
    post_id: Option<String>,
    started_at: Option<Instant>,
    /// Partida marcada armada para esta ROM; vai em todo `sync` e no `end`.
    party_id: Option<String>,
}

struct ActiveMicNote {
    handle: MicRecorderHandle,
    rom_id: Option<String>,
    game_id: Option<String>,
    system_id: Option<String>,
    title: Option<String>,
    caption: Option<String>,
}

struct ActiveVideoCapture {
    started_at: Instant,
    rom_id: Option<String>,
    game_id: Option<String>,
    system_id: Option<String>,
    caption: Option<String>,
    ffmpeg_bin: PathBuf,
    temp_video_mp4: PathBuf,
    final_mp4: PathBuf,
    encoder_thread: Option<JoinHandle<Result<u64, String>>>,
}

/// A sessão de jogo como a transmissão ao vivo a vê (`GamelogState::live_session_facts`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LiveSessionFacts {
    pub in_game: bool,
    pub catalog_game: bool,
    pub auto_checkin: bool,
    /// A visibilidade das preferências é `private` (o seletor do painel é a do cartão).
    pub visibility_private: bool,
    pub session_id: Option<i64>,
    pub has_card: bool,
}

pub struct GamelogState {
    data_dir: PathBuf,
    ffmpeg_bin: Mutex<Option<PathBuf>>,
    prefs: Mutex<GamelogPrefsFile>,
    session: Mutex<ActivePlaySession>,
    heartbeat_task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    mic: Mutex<Option<ActiveMicNote>>,
    video: Mutex<Option<ActiveVideoCapture>>,
    uploads_ledger_lock: Mutex<()>,
    sync_lock: tokio::sync::Mutex<()>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocalUploadsLedger {
    #[serde(default)]
    items: HashMap<String, String>,
}

fn is_safe_screenshot_segment(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 180
        || trimmed.starts_with('.')
        || trimmed == ".."
        || trimmed
            .chars()
            .any(|c| matches!(c, '/' | '\\' | ':' | '\0'))
    {
        return false;
    }
    let mut comps = Path::new(trimmed).components();
    matches!(comps.next(), Some(std::path::Component::Normal(_))) && comps.next().is_none()
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn extract_screenshot_timestamp_ms(path: &Path, meta: &std::fs::Metadata) -> i64 {
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
        if let Some(rest) = stem.strip_prefix("shot-") {
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(parsed) = digits.parse::<i64>() {
                if parsed > 0 {
                    return parsed;
                }
            }
        }
    }
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn rfc3339_from_epoch_ms(ms: i64) -> Option<String> {
    if ms <= 0 {
        return None;
    }
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms)
        .map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

fn resolve_local_screenshot_file(
    data_dir: &Path,
    rel_path: &str,
) -> Result<(String, String, &'static str, PathBuf), String> {
    let normalized = rel_path.trim().replace('\\', "/");
    let mut parts = normalized.split('/');
    let (Some(folder), Some(file_name), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err("invalid_request".into());
    };
    if !is_safe_screenshot_segment(folder) || !is_safe_screenshot_segment(file_name) {
        return Err("invalid_request".into());
    }
    let (kind, mime) = infer_media_kind_and_mime(Path::new(file_name), None)?;
    if kind != "screenshot" {
        return Err("unsupported_media".into());
    }
    let full = data_dir.join("screenshots").join(folder).join(file_name);
    let meta = std::fs::metadata(&full).map_err(|_| "not_found".to_owned())?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_LOCAL_SCREENSHOT_BYTES {
        return Err("not_found".into());
    }
    Ok((folder.to_owned(), file_name.to_owned(), mime, full))
}

impl GamelogState {
    pub fn new(data_dir: PathBuf) -> Self {
        let prefs = read_prefs_file(&data_dir);
        let ffmpeg = discover_ffmpeg_bin(&data_dir);
        if let Some(p) = &ffmpeg {
            log::info!("meu-log: ffmpeg detectado em {}", p.display());
        } else {
            log::info!("meu-log: ffmpeg nao encontrado no PATH (gravacao de video indisponivel ate instalar)");
        }
        Self {
            data_dir,
            ffmpeg_bin: Mutex::new(ffmpeg),
            prefs: Mutex::new(prefs),
            session: Mutex::new(ActivePlaySession::default()),
            heartbeat_task: Mutex::new(None),
            mic: Mutex::new(None),
            video: Mutex::new(None),
            uploads_ledger_lock: Mutex::new(()),
            sync_lock: tokio::sync::Mutex::new(()),
        }
    }

    fn read_uploads_ledger(&self) -> LocalUploadsLedger {
        let path = self.data_dir.join(LOCAL_UPLOADS_LEDGER_FILE);
        std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<LocalUploadsLedger>(&b).ok())
            .unwrap_or_default()
    }

    fn write_uploads_ledger(&self, ledger: &LocalUploadsLedger) {
        let path = self.data_dir.join(LOCAL_UPLOADS_LEDGER_FILE);
        if let Ok(bytes) = serde_json::to_vec_pretty(ledger) {
            let _ = std::fs::write(path, bytes);
        }
    }

    pub fn record_local_upload(
        &self,
        game_id: &str,
        rel_path: Option<&str>,
        bytes: &[u8],
        item_id: &str,
    ) {
        let clean_gid = game_id.trim().to_ascii_lowercase();
        let clean_item = item_id.trim();
        if !is_valid_uuid(&clean_gid) || clean_item.is_empty() || bytes.is_empty() {
            return;
        }
        let hash = sha256_hex(bytes);
        let _guard = self
            .uploads_ledger_lock
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let mut ledger = self.read_uploads_ledger();
        ledger
            .items
            .insert(format!("{clean_gid}:sha256:{hash}"), clean_item.to_owned());
        if let Some(rp) = rel_path.map(str::trim).filter(|s| !s.is_empty()) {
            ledger
                .items
                .insert(format!("{clean_gid}:path:{rp}"), clean_item.to_owned());
        }
        self.write_uploads_ledger(&ledger);
    }

    pub fn forget_uploaded_item(&self, item_id: &str) {
        let target = item_id.trim();
        if target.is_empty() {
            return;
        }
        let _guard = self
            .uploads_ledger_lock
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let mut ledger = self.read_uploads_ledger();
        let before = ledger.items.len();
        ledger.items.retain(|_, v| v != target);
        if ledger.items.len() != before {
            self.write_uploads_ledger(&ledger);
        }
    }

    pub fn list_local_screenshots_for_folders(
        &self,
        folders: &[String],
        game_id: Option<&str>,
    ) -> Vec<LocalGameScreenshotDto> {
        let clean_gid = game_id
            .map(|g| g.trim().to_ascii_lowercase())
            .filter(|g| is_valid_uuid(g));
        let ledger = if clean_gid.is_some() {
            let _guard = self
                .uploads_ledger_lock
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            self.read_uploads_ledger()
        } else {
            LocalUploadsLedger::default()
        };

        let mut seen_folders = std::collections::HashSet::new();
        let mut out = Vec::new();
        let shots_root = self.data_dir.join("screenshots");

        for raw_folder in folders {
            let folder = raw_folder.trim();
            if !is_safe_screenshot_segment(folder) || !seen_folders.insert(folder.to_owned()) {
                continue;
            }
            let dir = shots_root.join(folder);
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if !is_safe_screenshot_segment(file_name) {
                    continue;
                }
                let Ok(("screenshot", _)) = infer_media_kind_and_mime(&path, None) else {
                    continue;
                };
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_LOCAL_SCREENSHOT_BYTES {
                    continue;
                }
                let rel_path = format!("{folder}/{file_name}");
                let captured_at_ms = extract_screenshot_timestamp_ms(&path, &meta);
                let uploaded_item_id = clean_gid.as_deref().and_then(|gid| {
                    if let Some(by_path) = ledger.items.get(&format!("{gid}:path:{rel_path}")) {
                        return Some(by_path.clone());
                    }
                    if ledger.items.is_empty() {
                        return None;
                    }
                    let bytes = std::fs::read(&path).ok()?;
                    let hash = sha256_hex(&bytes);
                    ledger.items.get(&format!("{gid}:sha256:{hash}")).cloned()
                });
                out.push(LocalGameScreenshotDto {
                    rel_path,
                    file_name: file_name.to_owned(),
                    rom_id: folder.to_owned(),
                    size_bytes: meta.len(),
                    captured_at_ms,
                    uploaded_item_id,
                });
            }
        }

        out.sort_by(|a, b| {
            b.captured_at_ms
                .cmp(&a.captured_at_ms)
                .then_with(|| b.file_name.cmp(&a.file_name))
        });
        out
    }

    fn ensure_ffmpeg(&self) -> Option<PathBuf> {
        let mut g = self.ffmpeg_bin.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(p) = g.as_ref() {
            return Some(p.clone());
        }
        let found = discover_ffmpeg_bin(&self.data_dir);
        *g = found.clone();
        found
    }

    pub fn prefs_snapshot(&self) -> GamelogPrefsFile {
        self.prefs.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// O que a transmissão ao vivo precisa saber da sessão de jogo, sem rede. Em jogo é a
    /// sessão aberta por `on_game_launched` (e zerada no descarregar); do catálogo é a que tem
    /// `game_id`; com cartão é a que já tem o post do check-in.
    pub(crate) fn live_session_facts(&self) -> LiveSessionFacts {
        let prefs = self.prefs_snapshot();
        let auto_checkin = prefs.auto_session_checkin;
        let visibility_private = prefs.visibility == PRIVATE_VISIBILITY;
        let s = self.session.lock().unwrap_or_else(|p| p.into_inner());
        LiveSessionFacts {
            in_game: s.started_at.is_some(),
            catalog_game: s.game_id.is_some(),
            auto_checkin,
            visibility_private,
            session_id: s.session_id,
            has_card: s.post_id.is_some(),
        }
    }

    /// A ROM da sessão de jogo aberta, se houver.
    pub(crate) fn active_rom_id(&self) -> Option<String> {
        self.session
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .rom_id
            .clone()
    }

    pub fn runtime_dto(&self) -> GamelogRuntimeStateDto {
        let prefs = self.prefs_snapshot();
        let (audio_recording, audio_elapsed_ms) = {
            let g = self.mic.lock().unwrap_or_else(|p| p.into_inner());
            match g.as_ref() {
                Some(m) => (true, m.handle.elapsed_ms()),
                None => (false, 0),
            }
        };
        let (video_recording, video_elapsed_ms) = {
            let g = self.video.lock().unwrap_or_else(|p| p.into_inner());
            match g.as_ref() {
                Some(v) => (true, v.started_at.elapsed().as_millis() as u64),
                None => (false, 0),
            }
        };
        let sess = self
            .session
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let ffmpeg_available = self
            .ffmpeg_bin
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some();

        GamelogRuntimeStateDto {
            audio_recording,
            audio_elapsed_ms,
            video_recording,
            video_elapsed_ms,
            ffmpeg_available,
            active_rom_id: sess.rom_id,
            active_game_id: sess.game_id,
            active_session_post_id: sess.post_id,
            active_ra_game_id: sess.ra_game_id,
            prefs: GamelogPrefsDto::from(&prefs),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GamelogRuntimeStateDto {
    pub audio_recording: bool,
    pub audio_elapsed_ms: u64,
    pub video_recording: bool,
    pub video_elapsed_ms: u64,
    pub ffmpeg_available: bool,
    pub active_rom_id: Option<String>,
    pub active_game_id: Option<String>,
    pub active_session_post_id: Option<String>,
    pub active_ra_game_id: u32,
    pub prefs: GamelogPrefsDto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GamelogUsageDto {
    pub used_bytes: i64,
    pub quota_bytes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GamelogMediaDto {
    pub key: String,
    pub url: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub duration_ms: Option<i32>,
    pub poster_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GamelogItemDto {
    pub id: String,
    pub game_id: String,
    pub kind: String,
    pub title: Option<String>,
    pub body: String,
    pub platform_id: Option<String>,
    pub visibility: String,
    pub state: String,
    pub taken_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub media: Vec<GamelogMediaDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GamelogListDto {
    pub items: Vec<GamelogItemDto>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GamelogCaptureResultDto {
    pub local_path: String,
    pub uploaded_item: Option<GamelogItemDto>,
    pub attached_post_id: Option<String>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalGameScreenshotDto {
    pub rel_path: String,
    pub file_name: String,
    pub rom_id: String,
    pub size_bytes: u64,
    pub captured_at_ms: i64,
    pub uploaded_item_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalScreenshotsUploadReportDto {
    pub uploaded: Vec<GamelogItemDto>,
    pub failed_count: u32,
    pub last_error: Option<String>,
}

// --- Wire structs do backend Alvanista / GameKave --------------------------

// A cota segue o `Usage` do GameKave: bytes usados e cota em MiB. Ele nao
// conta itens. Os campos sao obrigatorios para que um formato diferente vire
// erro, e nao uma cota zero que esconde a barra sem avisar.
#[derive(Deserialize)]
struct UsageWire {
    bytes_used: i64,
    quota_mb: i64,
}

impl From<UsageWire> for GamelogUsageDto {
    fn from(u: UsageWire) -> Self {
        const MIB: i64 = 1024 * 1024;
        Self {
            used_bytes: u.bytes_used,
            quota_bytes: u.quota_mb.saturating_mul(MIB),
        }
    }
}

// O item segue o `LogItem` do GameKave (`gamekave-gamelog/src/models.rs`),
// que o proxy partner do Alvanista repassa sem mudar: o jogo vem em
// `game_uuid`, `body` pode ser nulo, `platform_id` e numero e a midia e um
// objeto unico com as URLs assinadas em `urls`.

#[derive(Deserialize)]
struct MediaUrlsWire {
    master: String,
    #[serde(default)]
    poster: Option<String>,
}

#[derive(Deserialize)]
struct MediaWire {
    #[serde(default)]
    content_type: String,
    #[serde(default)]
    size_bytes: i64,
    #[serde(default)]
    width: Option<i32>,
    #[serde(default)]
    height: Option<i32>,
    #[serde(default)]
    duration_ms: Option<i32>,
    urls: MediaUrlsWire,
}

#[derive(Deserialize)]
struct LogItemWire {
    id: String,
    game_uuid: String,
    kind: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    platform_id: Option<i64>,
    #[serde(default)]
    visibility: String,
    #[serde(default)]
    taken_at: Option<String>,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    media: Option<MediaWire>,
}

impl From<LogItemWire> for GamelogItemDto {
    fn from(w: LogItemWire) -> Self {
        // O GameKave nunca expoe a chave de armazenamento; um item tem no
        // maximo uma midia, entao o id do item a identifica.
        let media_key = w.id.clone();
        Self {
            id: w.id,
            game_id: w.game_uuid,
            kind: w.kind,
            title: w.title,
            body: w.body.unwrap_or_default(),
            platform_id: w.platform_id.map(|p| p.to_string()),
            visibility: if w.visibility.is_empty() {
                "private".to_owned()
            } else {
                w.visibility
            },
            // As leituras do GameKave so devolvem itens prontos; o envio
            // ainda em processamento responde 202 em `.../complete`.
            state: "ready".to_owned(),
            taken_at: w.taken_at,
            created_at: w.created_at,
            updated_at: w.updated_at,
            media: w
                .media
                .into_iter()
                .map(|m| GamelogMediaDto {
                    key: media_key.clone(),
                    url: m.urls.master,
                    mime_type: m.content_type,
                    size_bytes: m.size_bytes,
                    width: m.width,
                    height: m.height,
                    duration_ms: m.duration_ms,
                    poster_url: m.urls.poster,
                })
                .collect(),
        }
    }
}

#[derive(Deserialize)]
struct ListWire {
    #[serde(default)]
    items: Vec<LogItemWire>,
    #[serde(default)]
    next_cursor: Option<String>,
}

#[derive(Deserialize)]
struct ReserveUploadWire {
    item_id: String,
    upload_url: String,
    #[serde(default)]
    upload_headers: HashMap<String, String>,
}

#[derive(Deserialize)]
struct PlaySessionSyncRespWire {
    #[serde(default)]
    session_id: Option<i64>,
    #[serde(default, deserialize_with = "de_opt_id_as_string")]
    checkin_id: Option<String>,
    #[serde(default)]
    post_id: Option<String>,
}

/// O Alvanista devolve `checkin_id` como numero. Declarado so como texto, o
/// parse da resposta inteira falhava sempre que a sessao ja tinha cartao, e
/// `session_id` e `post_id` se perdiam junto. Aceita numero, texto ou nulo.
fn de_opt_id_as_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum IdWire {
        Num(i64),
        Text(String),
    }
    Ok(
        Option::<IdWire>::deserialize(deserializer)?.map(|id| match id {
            IdWire::Num(n) => n.to_string(),
            IdWire::Text(s) => s,
        }),
    )
}

fn map_client_error(err: ClientError) -> String {
    match err {
        ClientError::AuthEnded => "no_account".to_owned(),
        ClientError::Transient(_) => "offline".to_owned(),
        ClientError::Rejected(code) => {
            if code == "insufficient_scope" {
                "needs_consent".to_owned()
            } else {
                code
            }
        }
    }
}

fn map_non_success(status: u16, body: &serde_json::Value) -> String {
    match partner_error_code(body) {
        Some("insufficient_scope") => "needs_consent".to_owned(),
        Some("quota_exceeded") => "quota_exceeded".to_owned(),
        Some("file_too_large") => "file_too_large".to_owned(),
        Some("unsupported_media" | "unsupported_codec" | "invalid_media") => {
            "unsupported_media".to_owned()
        }
        Some(code) if !code.is_empty() => code.to_owned(),
        _ if status == 403 => "needs_consent".to_owned(),
        _ if status == 507 => "quota_exceeded".to_owned(),
        _ if status == 413 => "file_too_large".to_owned(),
        _ => "failed".to_owned(),
    }
}

async fn has_gamelog_scope(alva: &Alvanista) -> bool {
    if !alva.has_session().await {
        return false;
    }
    let st = alva.cached_status().await;
    st.connected && !st.ended && st.scopes.iter().any(|s| s == "gamelog")
}

/// A ROM da sessão de jogo aberta agora (a que está carregada).
pub(crate) fn active_session_rom_id<R: tauri::Runtime>(app: &AppHandle<R>) -> Option<String> {
    app.try_state::<Arc<GamelogState>>()?.active_rom_id()
}

pub(crate) async fn resolve_rom_mapping(
    pool: &db::Db,
    rom_id: &str,
) -> (Option<String>, Option<String>, Option<String>) {
    let rom = db::RomsRepo::new(pool.clone())
        .get(rom_id)
        .await
        .ok()
        .flatten();
    let system_id = rom.as_ref().map(|r| r.system_id.clone());
    let fallback_title = rom.as_ref().and_then(|r| {
        r.user_title.clone().or_else(|| {
            Path::new(&r.file_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_owned)
        })
    });

    let meta = db::MetadataRepo::new(pool.clone())
        .get_metadata(rom_id)
        .await
        .ok()
        .flatten();
    let mut game_uuid = meta
        .as_ref()
        .and_then(|m| m.game_uuid.clone())
        .filter(|u| is_valid_uuid(u));
    let title = meta
        .as_ref()
        .map(|m| m.title.clone())
        .filter(|t| !t.trim().is_empty())
        .or(fallback_title);

    if game_uuid.is_none() {
        if let Some(res) = db::RomResolutionRepo::new(pool.clone())
            .get(rom_id)
            .await
            .ok()
            .flatten()
        {
            game_uuid = res.game_uuid.filter(|u| is_valid_uuid(u));
        }
    }

    (game_uuid.map(|u| u.to_ascii_lowercase()), title, system_id)
}

fn emit_state<R: tauri::Runtime>(app: &AppHandle<R>) {
    if let Some(gl) = app.try_state::<Arc<GamelogState>>() {
        let _ = app.emit("gamelog-state-changed", gl.runtime_dto());
    }
}

fn emit_items_updated<R: tauri::Runtime>(app: &AppHandle<R>, game_id: Option<&str>) {
    let _ = app.emit("gamelog-updated", serde_json::json!({ "gameId": game_id }));
}

fn emit_achievements_refresh<R: tauri::Runtime>(app: &AppHandle<R>, game_id: Option<&str>) {
    let _ = app.emit(
        ACHIEVEMENTS_REFRESH_EVENT,
        serde_json::json!({ "gameId": game_id }),
    );
}

fn schedule_delayed_achievements_refresh(
    app: &AppHandle,
    game_id: Option<String>,
    delay: Duration,
) {
    let app_bg = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(delay).await;
        emit_achievements_refresh(&app_bg, game_id.as_deref());
    });
}

fn stop_play_session_heartbeat(gl: &GamelogState) {
    if let Some(task) = gl
        .heartbeat_task
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take()
    {
        task.abort();
    }
}

fn start_play_session_heartbeat(app: &AppHandle) {
    let Some(gl) = app.try_state::<Arc<GamelogState>>() else {
        return;
    };
    stop_play_session_heartbeat(&gl);
    let app_loop = app.clone();
    let task = tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(PLAY_SESSION_HEARTBEAT_INTERVAL).await;
            let Some(gl_loop) = app_loop.try_state::<Arc<GamelogState>>() else {
                break;
            };
            let (still_active, is_rom_session, active_gid) = {
                let s = gl_loop.session.lock().unwrap_or_else(|p| p.into_inner());
                (
                    s.started_at.is_some() && (s.game_id.is_some() || s.ra_game_id > 0),
                    s.rom_id.is_some(),
                    s.game_id.clone(),
                )
            };
            if !still_active {
                break;
            }
            if is_rom_session {
                let paused = app_loop.try_state::<AppState>().is_some_and(|st| {
                    matches!(st.session.state(), emu_session::SessionState::Paused)
                });
                if paused {
                    continue;
                }
            }
            if sync_active_play_session(&app_loop, Vec::new())
                .await
                .is_ok()
            {
                emit_achievements_refresh(&app_loop, active_gid.as_deref());
                schedule_delayed_achievements_refresh(
                    &app_loop,
                    active_gid,
                    Duration::from_secs(10),
                );
            }
        }
    });
    *gl.heartbeat_task.lock().unwrap_or_else(|p| p.into_inner()) = Some(task);
}

fn compute_ended_playtime_min(started_at: Option<Instant>, ended_at: Instant) -> i64 {
    let Some(start) = started_at else {
        return 0;
    };
    let elapsed_secs = ended_at.saturating_duration_since(start).as_secs();
    if elapsed_secs == 0 {
        return 0;
    }
    (((elapsed_secs + 30) / 60).clamp(1, 720)) as i64
}

fn build_end_payload(
    prev: &ActivePlaySession,
    playtime_min: i64,
) -> serde_json::Map<String, serde_json::Value> {
    let mut payload = serde_json::Map::new();
    if let Some(sid) = prev.session_id.filter(|&id| id > 0) {
        payload.insert("session_id".into(), serde_json::json!(sid));
    }
    if let Some(gid) = &prev.game_id {
        payload.insert("game_id".into(), serde_json::Value::String(gid.clone()));
    }
    if prev.ra_game_id > 0 {
        payload.insert("ra_game_id".into(), serde_json::json!(prev.ra_game_id));
    }
    if let Some(store) = &prev.external_store {
        payload.insert(
            "platform_store".into(),
            serde_json::Value::String(store.clone()),
        );
    }
    payload.insert("playtime_min".into(), serde_json::json!(playtime_min));
    if let Some(party_id) = &prev.party_id {
        payload.insert(
            "party_id".into(),
            serde_json::Value::String(party_id.clone()),
        );
    }
    payload
}

// --- Sincronia da sessao unificada (Check-in + RetroAchievements + Midia) --

#[derive(Default, Clone)]
struct SyncUnlockPayload {
    id: u32,
    title: String,
    description: String,
    points: u32,
    badge_name: String,
    hardcore: bool,
    unlocked_at: String,
}

/// O `sync` recusou o `party_id`: o chamador não é o anfitrião daquela partida.
fn is_party_mismatch(status: u16, body: &serde_json::Value) -> bool {
    status == 409 && partner_error_code(body) == Some("party_mismatch")
}

/// O corpo do `sync` da sessão de jogo. `party_id` vem depois de
/// `netplay_session_id` e só quando a sessão guarda uma partida armada.
fn sync_payload_for(
    snap: &ActivePlaySession,
    visibility: &str,
    playtime_min: i64,
    netplay_sid: Option<String>,
    unlocks: Vec<SyncUnlockPayload>,
) -> serde_json::Map<String, serde_json::Value> {
    let mut payload = serde_json::Map::new();
    if let Some(gid) = &snap.game_id {
        payload.insert("game_id".into(), serde_json::Value::String(gid.clone()));
    }
    if snap.ra_game_id > 0 {
        payload.insert("ra_game_id".into(), serde_json::json!(snap.ra_game_id));
    }
    if let Some(title) = &snap.game_title {
        payload.insert(
            "game_title".into(),
            serde_json::Value::String(title.clone()),
        );
    }
    if let Some(sys) = &snap.system_id {
        payload.insert(
            "platform_slug".into(),
            serde_json::Value::String(sys.clone()),
        );
    }
    if let Some(store) = &snap.external_store {
        payload.insert(
            "platform_store".into(),
            serde_json::Value::String(store.clone()),
        );
    }
    payload.insert("hardcore".into(), serde_json::Value::Bool(snap.hardcore));
    payload.insert(
        "playtime_min".into(),
        serde_json::json!(playtime_min.clamp(0, 720)),
    );
    payload.insert(
        "visibility".into(),
        serde_json::Value::String(visibility.to_owned()),
    );
    if let Some(netplay_sid) = netplay_sid {
        payload.insert(
            "netplay_session_id".into(),
            serde_json::Value::String(netplay_sid),
        );
    }
    if let Some(party_id) = &snap.party_id {
        payload.insert(
            "party_id".into(),
            serde_json::Value::String(party_id.clone()),
        );
    }
    if !unlocks.is_empty() {
        let arr: Vec<serde_json::Value> = unlocks
            .into_iter()
            .map(|u| {
                serde_json::json!({
                    "id": u.id,
                    "title": u.title,
                    "description": u.description,
                    "points": u.points,
                    "badge_name": u.badge_name,
                    "hardcore": u.hardcore,
                    "unlocked_at": u.unlocked_at,
                })
            })
            .collect();
        payload.insert(
            "unlocked_achievements".into(),
            serde_json::Value::Array(arr),
        );
    }
    payload
}

/// Envia o `sync`; se o servidor recusa o `party_id` com `409 party_mismatch`,
/// limpa a partida da sessão e repete uma vez como sync comum, para o check-in
/// nunca se perder.
async fn send_sync_with_party_retry<F, Fut>(
    gl: &GamelogState,
    mut snap: ActivePlaySession,
    visibility: &str,
    playtime_min: i64,
    netplay_sid: Option<String>,
    unlocks: &[SyncUnlockPayload],
    mut send: F,
) -> Result<serde_json::Value, String>
where
    F: FnMut(serde_json::Map<String, serde_json::Value>) -> Fut,
    Fut: std::future::Future<Output = Result<(u16, serde_json::Value), String>>,
{
    let mut attempt = 0;
    loop {
        attempt += 1;
        let payload = sync_payload_for(
            &snap,
            visibility,
            playtime_min,
            netplay_sid.clone(),
            unlocks.to_vec(),
        );
        let (status, val) = send(payload).await?;
        if (200..300).contains(&status) {
            return Ok(val);
        }
        if attempt == 1 && snap.party_id.is_some() && is_party_mismatch(status, &val) {
            gl.session
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .party_id = None;
            snap.party_id = None;
            continue;
        }
        return Err(map_non_success(status, &val));
    }
}

/// A sessão de jogo nova de `on_game_launched`. O arme só vale para a mesma
/// ROM (`take_armed` recebe a ROM lançada); o `ra_game_id` e o hardcore da
/// sessão anterior ficam quando é a mesma ROM.
fn begin_play_session(
    prev: &ActivePlaySession,
    rom_id: Option<&str>,
    game_id: Option<String>,
    game_title: Option<String>,
    system_id: Option<String>,
    take_armed: impl FnOnce(Option<&str>) -> Option<crate::parties::ArmedParty>,
) -> ActivePlaySession {
    let same_rom = prev.rom_id.as_deref() == rom_id && rom_id.is_some();
    ActivePlaySession {
        rom_id: rom_id.map(str::to_owned),
        external_key: None,
        external_store: None,
        game_id,
        game_title,
        system_id,
        ra_game_id: if same_rom { prev.ra_game_id } else { 0 },
        hardcore: same_rom && prev.hardcore,
        session_id: None,
        checkin_id: None,
        post_id: None,
        started_at: Some(Instant::now()),
        party_id: take_armed(rom_id).map(|a| a.party_id),
    }
}

async fn sync_active_play_session<R: tauri::Runtime>(
    app: &AppHandle<R>,
    unlocks: Vec<SyncUnlockPayload>,
) -> Result<Option<String>, String> {
    let Some(gl) = app.try_state::<Arc<GamelogState>>() else {
        return Ok(None);
    };
    let Some(alva) = app.try_state::<Alvanista>() else {
        return Ok(None);
    };
    let _guard = gl.sync_lock.lock().await;

    let prefs = gl.prefs_snapshot();
    if !prefs.auto_session_checkin && unlocks.is_empty() {
        return Ok(None);
    }
    if !has_gamelog_scope(&alva).await {
        return Ok(None);
    }

    let snap = gl.session.lock().unwrap_or_else(|p| p.into_inner()).clone();
    if snap.game_id.is_none() && snap.ra_game_id == 0 {
        return Ok(None);
    }

    let playtime_min = snap
        .started_at
        .map(|t| (t.elapsed().as_secs() / 60) as i64)
        .unwrap_or(0);

    let netplay_sid = crate::netplay::active_session_id(app);
    let val = send_sync_with_party_retry(
        &gl,
        snap,
        &prefs.visibility,
        playtime_min,
        netplay_sid,
        &unlocks,
        |payload| async {
            alva.partner_json(
                reqwest::Method::POST,
                "/api/partner/v1/play-sessions/sync",
                Some(&serde_json::Value::Object(payload)),
            )
            .await
            .map_err(map_client_error)
        },
    )
    .await?;
    let parsed: PlaySessionSyncRespWire =
        serde_json::from_value(val).map_err(|_| "failed".to_owned())?;
    {
        let mut s = gl.session.lock().unwrap_or_else(|p| p.into_inner());
        if parsed.session_id.is_some() {
            s.session_id = parsed.session_id;
        }
        if parsed.checkin_id.as_deref().is_some_and(|c| !c.is_empty()) {
            s.checkin_id = parsed.checkin_id;
        }
        if parsed.post_id.as_deref().is_some_and(|p| !p.is_empty()) {
            s.post_id = parsed.post_id.clone();
        }
    }
    emit_state(app);
    Ok(parsed.post_id)
}

/// Dispara uma sincronia imediata da sessao de jogo quando a partida online
/// entra em `Running`, para amarrar o `netplay_session_id` ao check-in.
pub(crate) fn notify_netplay_connected(app: &AppHandle) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = sync_active_play_session(&handle, Vec::new()).await;
    });
}

/// A sincronização da sessão de jogo, sem conquistas, para a transmissão ao vivo: a mesma de
/// sempre, inclusive a regra de não chamar o servidor com o check-in automático desligado.
pub(crate) async fn sync_play_session_for_live<R: tauri::Runtime>(
    app: &AppHandle<R>,
) -> Result<(), String> {
    sync_active_play_session(app, Vec::new()).await.map(|_| ())
}

async fn attach_item_to_active_session<R: tauri::Runtime>(
    app: &AppHandle<R>,
    item_id: &str,
    explicit_game_id: Option<&str>,
    caption: Option<&str>,
    visibility: Option<&str>,
) -> Result<Option<String>, String> {
    let Some(gl) = app.try_state::<Arc<GamelogState>>() else {
        return Err("failed".into());
    };
    let Some(alva) = app.try_state::<Alvanista>() else {
        return Err("no_account".into());
    };
    if !has_gamelog_scope(&alva).await {
        return Err("needs_consent".into());
    }

    let _ = sync_active_play_session(app, Vec::new()).await;

    let snap = gl.session.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let prefs = gl.prefs_snapshot();

    let game_id = explicit_game_id
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| is_valid_uuid(s))
        .or(snap.game_id.clone());

    let mut payload = serde_json::Map::new();
    payload.insert(
        "item_id".into(),
        serde_json::Value::String(item_id.trim().to_owned()),
    );
    if let Some(gid) = &game_id {
        payload.insert("game_id".into(), serde_json::Value::String(gid.clone()));
    }
    if snap.ra_game_id > 0 {
        payload.insert("ra_game_id".into(), serde_json::json!(snap.ra_game_id));
    }
    if let Some(title) = &snap.game_title {
        payload.insert(
            "game_title".into(),
            serde_json::Value::String(title.clone()),
        );
    }
    if let Some(sys) = &snap.system_id {
        payload.insert(
            "platform_slug".into(),
            serde_json::Value::String(sys.clone()),
        );
    }
    if let Some(cap) = caption.map(str::trim).filter(|s| !s.is_empty()) {
        payload.insert("caption".into(), serde_json::Value::String(cap.to_owned()));
    }
    payload.insert(
        "visibility".into(),
        serde_json::Value::String(normalize_visibility(visibility, &prefs.visibility)),
    );

    let (status, val) = alva
        .partner_json(
            reqwest::Method::POST,
            "/api/partner/v1/play-sessions/attach-media",
            Some(&serde_json::Value::Object(payload)),
        )
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    let post_id = val
        .get("post_id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if let Some(pid) = &post_id {
        gl.session.lock().unwrap_or_else(|p| p.into_inner()).post_id = Some(pid.clone());
        emit_state(app);
    }
    Ok(post_id)
}

/// Chamado em `load_game` quando qualquer ROM abre.
pub async fn on_game_launched(app: &AppHandle, rom_id: Option<&str>) {
    let state = app.state::<AppState>();
    let (mut game_id, game_title, system_id) = match (state.db.as_ref(), rom_id) {
        (Some(pool), Some(rid)) => resolve_rom_mapping(pool, rid).await,
        _ => (None, None, None),
    };
    if let Some(host_gid) = crate::netplay::invited_guest_game_id(app, rom_id) {
        game_id = Some(host_gid);
    }
    let ra_hardcore = app
        .try_state::<crate::ra::RaState>()
        .is_some_and(|r| r.is_hardcore_active());
    crate::gas::on_game_launched(app, rom_id, game_id.clone(), system_id.clone(), ra_hardcore);
    crate::presence::on_game_launched(
        app,
        rom_id,
        game_id.clone(),
        game_title.clone(),
        system_id.clone(),
    );

    let Some(gl) = app.try_state::<Arc<GamelogState>>() else {
        return;
    };

    {
        let mut s = gl.session.lock().unwrap_or_else(|p| p.into_inner());
        *s = begin_play_session(&s, rom_id, game_id, game_title, system_id, |r| {
            crate::parties::take_armed_for(app, r)
        });
    }
    emit_state(app);
    start_play_session_heartbeat(app);

    let app_bg = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = sync_active_play_session(&app_bg, Vec::new()).await {
            log::debug!("meu-log: sync inicial da sessao ignorado: {e}");
        }
    });
}

/// Chamado em `ra.rs` quando o RetroAchievements identifica o jogo.
pub fn on_ra_game_loaded(app: &AppHandle, rom_id: Option<String>, snapshot: &RaLoadedSnapshot) {
    if snapshot.incompatible_version || achievements::is_incompatible_game_id(snapshot.game_id) {
        return;
    }
    if !snapshot.title.trim().is_empty() {
        crate::presence::on_game_title_fallback(app, &snapshot.title);
    }
    let Some(gl) = app.try_state::<Arc<GamelogState>>() else {
        return;
    };
    {
        let mut s = gl.session.lock().unwrap_or_else(|p| p.into_inner());
        if s.rom_id.is_none() {
            s.rom_id = rom_id;
        }
        s.ra_game_id = snapshot.game_id;
        s.hardcore = snapshot.hardcore;
        if s.game_title.is_none() && !snapshot.title.trim().is_empty() {
            s.game_title = Some(snapshot.title.clone());
        }
        if s.started_at.is_none() {
            s.started_at = Some(Instant::now());
        }
    }
    emit_state(app);

    let app_bg = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = sync_active_play_session(&app_bg, Vec::new()).await {
            log::debug!("meu-log: upgrade RA da sessao ignorado: {e}");
        }
    });
}

/// Chamado em `ra.rs` a cada conquista desbloqueada na partida.
pub fn on_ra_achievement_unlocked(
    app: &AppHandle,
    id: u32,
    title: &str,
    description: &str,
    points: u32,
    hardcore: bool,
    badge_url: Option<&str>,
) {
    if achievements::is_warning_achievement_id(id) {
        return;
    }
    let badge_name = badge_url
        .and_then(|u| u.rsplit('/').next())
        .map(|seg| {
            seg.split('?')
                .next()
                .unwrap_or(seg)
                .trim_end_matches(".png")
                .trim_end_matches(".jpg")
                .trim_end_matches("_lock")
                .to_owned()
        })
        .unwrap_or_default();

    let unlock = SyncUnlockPayload {
        id,
        title: title.to_owned(),
        description: description.to_owned(),
        points,
        badge_name,
        hardcore,
        unlocked_at: now_rfc3339(),
    };
    let app_bg = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = sync_active_play_session(&app_bg, vec![unlock]).await {
            log::debug!("meu-log: sync de conquista na sessao ignorado: {e}");
        }
    });
}

/// Chamado em `unload_game` e no fechamento do app.
/// Finaliza gravacoes pendentes e encerra o check-in da sessao no Alvanista.
pub async fn on_game_unloaded(app: &AppHandle) {
    crate::gas::on_game_unloaded(app);
    crate::presence::on_game_unloaded(app);
    let Some(gl) = app.try_state::<Arc<GamelogState>>() else {
        return;
    };
    stop_play_session_heartbeat(&gl);

    let has_mic = gl.mic.lock().unwrap_or_else(|p| p.into_inner()).is_some();
    if has_mic {
        let _ = stop_audio_note_inner(app, None, None, None).await;
    }
    let has_video = gl.video.lock().unwrap_or_else(|p| p.into_inner()).is_some();
    if has_video {
        let _ = stop_video_recording_inner(app, None, None).await;
    }

    let ended_at = Instant::now();
    let prev = {
        let _guard = gl.sync_lock.lock().await;
        let mut s = gl.session.lock().unwrap_or_else(|p| p.into_inner());
        std::mem::take(&mut *s)
    };
    emit_state(app);

    if prev.game_id.is_none() && prev.ra_game_id == 0 {
        return;
    }
    let Some(alva) = app.try_state::<Alvanista>() else {
        return;
    };
    if !has_gamelog_scope(&alva).await {
        return;
    }

    let playtime_min = compute_ended_playtime_min(prev.started_at, ended_at);
    let ended_gid = prev.game_id.clone();
    let payload = build_end_payload(&prev, playtime_min);

    let alva_owned = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(a) = alva_owned.try_state::<Alvanista>() {
            let _ = a
                .partner_json(
                    reqwest::Method::POST,
                    "/api/partner/v1/play-sessions/end",
                    Some(&serde_json::Value::Object(payload)),
                )
                .await;
            emit_achievements_refresh(&alva_owned, ended_gid.as_deref());
            schedule_delayed_achievements_refresh(&alva_owned, ended_gid, Duration::from_secs(10));
        }
    });
}

/// Inicia (ou atualiza) a sessão de check-in de um jogo externo de PC detectado
/// pelo ReEmu. Nunca sobrescreve uma sessão de jogo emulado ativa.
pub fn on_external_game_started(
    app: &AppHandle,
    external_key: &str,
    external_store: Option<&str>,
    game_id: Option<String>,
    game_title: Option<String>,
    started_at: Option<Instant>,
    auto_checkin: bool,
) {
    let Some(gl) = app.try_state::<Arc<GamelogState>>() else {
        return;
    };
    let clean_id = game_id
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| is_valid_uuid(s));
    let clean_store = external_store
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let mut is_new_session = false;
    {
        let mut s = gl.session.lock().unwrap_or_else(|p| p.into_inner());
        if s.rom_id.is_some() {
            return;
        }
        let same_ext = s.external_key.as_deref() == Some(external_key);
        if same_ext {
            if clean_id.is_some() {
                s.game_id = clean_id.clone();
            }
            if clean_store.is_some() {
                s.external_store = clean_store;
            }
            if let Some(t) = game_title.filter(|t| !t.trim().is_empty()) {
                s.game_title = Some(t);
            }
            if let Some(earlier) = started_at {
                if s.started_at.map(|cur| earlier < cur).unwrap_or(true) {
                    s.started_at = Some(earlier);
                }
            }
        } else {
            is_new_session = true;
            *s = ActivePlaySession {
                rom_id: None,
                external_key: Some(external_key.to_owned()),
                external_store: clean_store,
                game_id: clean_id.clone(),
                game_title: game_title.filter(|t| !t.trim().is_empty()),
                system_id: Some("PC".to_owned()),
                ra_game_id: 0,
                hardcore: false,
                session_id: None,
                checkin_id: None,
                post_id: None,
                started_at: Some(started_at.unwrap_or_else(Instant::now)),
                party_id: None,
            };
        }
    }
    if is_new_session && auto_checkin {
        crate::gas::on_game_launched(app, None, clean_id.clone(), Some("pc".to_owned()), false);
    }
    emit_state(app);

    if auto_checkin && clean_id.is_some() {
        start_play_session_heartbeat(app);
        let app_bg = app.clone();
        let refresh_gid = clean_id;
        tauri::async_runtime::spawn(async move {
            match sync_active_play_session(&app_bg, Vec::new()).await {
                Ok(Some(post_id)) => {
                    log::info!(
                        "meu-log: check-in automatico de jogo PC criado (post_id={post_id})"
                    );
                    schedule_delayed_achievements_refresh(
                        &app_bg,
                        refresh_gid,
                        Duration::from_secs(10),
                    );
                }
                Ok(None) => {
                    log::info!(
                        "meu-log: sessao de jogo PC ativa sem post de check-in (verifique autoSessionCheckin ou escopo gamelog)"
                    );
                }
                Err(e) => {
                    log::warn!("meu-log: falha no check-in automatico de jogo PC: {e}");
                }
            }
        });
    }
}

/// Encerra a sessão de check-in de um jogo externo de PC se ela ainda for a
/// sessão ativa no `GamelogState`.
pub async fn on_external_game_ended(
    app: &AppHandle,
    external_key: &str,
    ended_at: Option<Instant>,
) {
    let Some(gl) = app.try_state::<Arc<GamelogState>>() else {
        return;
    };
    stop_play_session_heartbeat(&gl);
    crate::gas::on_game_unloaded(app);

    let end_instant = ended_at.unwrap_or_else(Instant::now);
    let prev = {
        let _guard = gl.sync_lock.lock().await;
        let mut s = gl.session.lock().unwrap_or_else(|p| p.into_inner());
        if s.external_key.as_deref() != Some(external_key) {
            return;
        }
        std::mem::take(&mut *s)
    };
    emit_state(app);

    let Some(gid) = prev.game_id.clone() else {
        return;
    };
    if prev.session_id.is_none() && prev.checkin_id.is_none() && prev.post_id.is_none() {
        return;
    }
    let Some(alva) = app.try_state::<Alvanista>() else {
        return;
    };
    if !has_gamelog_scope(&alva).await {
        return;
    }

    let playtime_min = compute_ended_playtime_min(prev.started_at, end_instant);
    let payload = build_end_payload(&prev, playtime_min);

    match alva
        .partner_json(
            reqwest::Method::POST,
            "/api/partner/v1/play-sessions/end",
            Some(&serde_json::Value::Object(payload)),
        )
        .await
    {
        Ok((status, _)) if (200..300).contains(&status) => {
            log::info!(
                "meu-log: check-in automatico de jogo PC encerrado (session_id={:?}, playtime_min={playtime_min})",
                prev.session_id
            );
            emit_achievements_refresh(app, Some(&gid));
            schedule_delayed_achievements_refresh(app, Some(gid), Duration::from_secs(12));
        }
        Ok((status, _)) => {
            log::warn!(
                "meu-log: servidor respondeu {status} ao encerrar check-in de jogo PC (session_id={:?})",
                prev.session_id
            );
        }
        Err(err) => {
            log::warn!(
                "meu-log: falha de rede ao encerrar check-in de jogo PC: {}",
                map_client_error(err)
            );
        }
    }
}

/// Envia uma screenshot detectada em jogo externo de PC para o Meu Log e a
/// anexa à sessão de check-in ativa (quando a preferência de anexo automático
/// estiver ligada e a visibilidade não for `private`). Deduplica por SHA-256
/// no ledger local para nunca subir o mesmo arquivo duas vezes.
pub async fn upload_external_screenshot(
    app: &AppHandle,
    game_id: &str,
    file_path: &Path,
    taken_at_ms: i64,
) -> Result<Option<String>, String> {
    let clean_gid = game_id.trim().to_ascii_lowercase();
    if !is_valid_uuid(&clean_gid) {
        return Err("game_not_mapped".into());
    }
    let Some(gl) = app.try_state::<Arc<GamelogState>>() else {
        return Err("failed".into());
    };
    let (kind, mime_type) = infer_media_kind_and_mime(file_path, None)?;
    if kind != "screenshot" {
        return Err("unsupported_media".into());
    }
    let meta_fs = std::fs::metadata(file_path).map_err(|_| "not_found".to_owned())?;
    if !meta_fs.is_file() || meta_fs.len() == 0 || meta_fs.len() > MAX_LOCAL_SCREENSHOT_BYTES {
        return Err("file_too_large".into());
    }
    let bytes = std::fs::read(file_path).map_err(|_| "not_found".to_owned())?;
    let hash = sha256_hex(&bytes);
    {
        let _guard = gl
            .uploads_ledger_lock
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let ledger = gl.read_uploads_ledger();
        if let Some(existing_id) = ledger.items.get(&format!("{clean_gid}:sha256:{hash}")) {
            return Ok(Some(existing_id.clone()));
        }
    }

    let file_name = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("screenshot.png")
        .to_owned();
    let taken_at = rfc3339_from_epoch_ms(taken_at_ms).unwrap_or_else(now_rfc3339);
    let bytes_for_ledger = bytes.clone();

    let (item_opt, _post_id, err_opt) = upload_and_maybe_attach(
        app,
        Some(&clean_gid),
        Some("pc"),
        "screenshot",
        None,
        None,
        None,
        Some(&taken_at),
        None,
        &file_name,
        mime_type,
        bytes,
    )
    .await;

    if let Some(item) = item_opt {
        gl.record_local_upload(&clean_gid, None, &bytes_for_ledger, &item.id);
        return Ok(Some(item.id));
    }
    Err(err_opt.unwrap_or_else(|| "failed".into()))
}

// --- Captura de tela em resolucao cheia ------------------------------------

fn capture_full_rgba(state: &AppState) -> Option<(u32, u32, Vec<u8>)> {
    if let Some(c) = state
        .last_frame
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
    {
        if c.w > 0 && c.h > 0 && c.rgba.len() == (c.w * c.h * 4) as usize {
            return Some((c.w, c.h, c.rgba.clone()));
        }
    }

    let menu_up = matches!(
        *state.video_menu.lock().unwrap_or_else(|p| p.into_inner()),
        VideoMenu::MenuUp
    );
    if menu_up {
        if let Some((w, h, rgba)) = state
            .pause_bg
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
        {
            if w > 0 && h > 0 && rgba.len() == (w * h * 4) as usize {
                return Some((w, h, rgba));
            }
        }
    }

    if let Some((w, h, rgba)) = state
        .gpu
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_mut()
        .and_then(|fp| fp.capture_surface_frame())
    {
        if w > 0 && h > 0 && rgba.len() == (w * h * 4) as usize {
            return Some((w, h, rgba));
        }
    }

    state
        .pause_bg
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
        .filter(|(w, h, rgba)| *w > 0 && *h > 0 && rgba.len() == (*w * *h * 4) as usize)
}

fn encode_png_rgba(w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if w == 0 || h == 0 || rgba.len() != (w * h * 4) as usize {
        return Err("quadro invalido para gerar PNG".into());
    }
    let mut out = Vec::with_capacity((w * h) as usize);
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc
            .write_header()
            .map_err(|e| format!("cabecalho PNG: {e}"))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| format!("dados PNG: {e}"))?;
    }
    Ok(out)
}

fn resize_rgba_nearest(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32, dst: &mut Vec<u8>) {
    let needed = (dw * dh * 4) as usize;
    dst.resize(needed, 0);
    if sw == dw && sh == dh && src.len() == needed {
        dst.copy_from_slice(src);
        return;
    }
    for y in 0..dh {
        let sy = ((u64::from(y) * u64::from(sh)) / u64::from(dh.max(1))) as u32;
        let sy = sy.min(sh.saturating_sub(1));
        for x in 0..dw {
            let sx = ((u64::from(x) * u64::from(sw)) / u64::from(dw.max(1))) as u32;
            let sx = sx.min(sw.saturating_sub(1));
            let si = ((sy * sw + sx) * 4) as usize;
            let di = ((y * dw + x) * 4) as usize;
            if si + 4 <= src.len() && di + 4 <= dst.len() {
                dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
            }
        }
    }
}

fn compute_recording_dimensions(w: u32, h: u32) -> (u32, u32) {
    let scale_w = MAX_VIDEO_WIDTH as f32 / w.max(1) as f32;
    let scale_h = MAX_VIDEO_HEIGHT as f32 / h.max(1) as f32;
    let scale = scale_w.min(scale_h).min(1.0);
    let rw = ((w as f32 * scale) as u32).max(2) & !1;
    let rh = ((h as f32 * scale) as u32).max(2) & !1;
    (rw.max(2), rh.max(2))
}

// --- Upload pro Meu Log (screenshot / audio multipart + video 3 passos) ----

/// O GameKave guarda `platform_id` como o id numerico da plataforma no
/// catalogo dele e recusa qualquer outra coisa com 400 `validation_failed`.
/// O ReEmu so conhece o slug do sistema (`snes`, `ps2`), entao o slug fica de
/// fora e o item segue sem plataforma; o campo e opcional.
fn gamekave_platform_id(raw: Option<&str>) -> Option<i32> {
    raw.and_then(|s| s.trim().parse::<i32>().ok())
        .filter(|id| *id > 0)
}

struct UploadMeta<'a> {
    game_id: &'a str,
    kind: &'a str,
    title: Option<&'a str>,
    body: Option<&'a str>,
    platform_id: Option<&'a str>,
    visibility: &'a str,
    taken_at: Option<&'a str>,
}

async fn upload_multipart_item(
    alva: &Alvanista,
    meta: &UploadMeta<'_>,
    filename: &str,
    mime_type: &str,
    bytes: Vec<u8>,
) -> Result<GamelogItemDto, String> {
    let clean_gid = meta.game_id.trim().to_ascii_lowercase();
    if !is_valid_uuid(&clean_gid) {
        return Err("game_not_mapped".into());
    }
    let path = format!("/api/partner/v1/gamelog/games/{clean_gid}/items");
    let kind = meta.kind.to_owned();
    let title = meta
        .title
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let body = meta
        .body
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let platform_id = gamekave_platform_id(meta.platform_id);
    let visibility = meta.visibility.to_owned();
    let taken_at = meta
        .taken_at
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let fname = filename.to_owned();
    let mime = mime_type.to_owned();

    let (status, val) = alva
        .partner_multipart(reqwest::Method::POST, &path, move || {
            let part = reqwest::multipart::Part::bytes(bytes.clone())
                .file_name(fname.clone())
                .mime_str(&mime)
                .map_err(|e| e.to_string())?;
            let mut form = reqwest::multipart::Form::new()
                .text("kind", kind.clone())
                .text("visibility", visibility.clone());
            if let Some(t) = &title {
                form = form.text("title", t.clone());
            }
            if let Some(b) = &body {
                form = form.text("body", b.clone());
            }
            if let Some(p) = platform_id {
                form = form.text("platform_id", p.to_string());
            }
            if let Some(ta) = &taken_at {
                form = form.text("taken_at", ta.clone());
            }
            Ok(form.part("file", part))
        })
        .await
        .map_err(map_client_error)?;

    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    let parsed: LogItemWire = serde_json::from_value(val).map_err(|_| "failed".to_owned())?;
    Ok(parsed.into())
}

async fn upload_video_three_step(
    alva: &Alvanista,
    meta: &UploadMeta<'_>,
    mime_type: &str,
    bytes: Vec<u8>,
) -> Result<GamelogItemDto, String> {
    let clean_gid = meta.game_id.trim().to_ascii_lowercase();
    if !is_valid_uuid(&clean_gid) {
        return Err("game_not_mapped".into());
    }
    if bytes.is_empty() {
        return Err("invalid_media".into());
    }

    let mut reserve = serde_json::Map::new();
    reserve.insert("kind".into(), serde_json::Value::String("video".into()));
    reserve.insert("size_bytes".into(), serde_json::json!(bytes.len() as i64));
    reserve.insert(
        "content_type".into(),
        serde_json::Value::String(mime_type.to_owned()),
    );
    reserve.insert(
        "visibility".into(),
        serde_json::Value::String(meta.visibility.to_owned()),
    );
    if let Some(b) = meta.body.map(str::trim).filter(|s| !s.is_empty()) {
        reserve.insert("body".into(), serde_json::Value::String(b.to_owned()));
    }
    if let Some(p) = gamekave_platform_id(meta.platform_id) {
        reserve.insert("platform_id".into(), serde_json::json!(p));
    }
    if let Some(ta) = meta.taken_at.map(str::trim).filter(|s| !s.is_empty()) {
        reserve.insert("taken_at".into(), serde_json::Value::String(ta.to_owned()));
    }

    let reserve_path = format!("/api/partner/v1/gamelog/games/{clean_gid}/uploads");
    let (status, val) = alva
        .partner_json(
            reqwest::Method::POST,
            &reserve_path,
            Some(&serde_json::Value::Object(reserve)),
        )
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    let reserved: ReserveUploadWire =
        serde_json::from_value(val).map_err(|_| "failed".to_owned())?;

    alva.put_presigned_bytes(&reserved.upload_url, &reserved.upload_headers, bytes)
        .await?;

    let complete_path = format!(
        "/api/partner/v1/gamelog/items/{}/complete",
        reserved.item_id
    );
    for _ in 0..24 {
        let (c_status, c_val) = alva
            .partner_json(reqwest::Method::POST, &complete_path, None)
            .await
            .map_err(map_client_error)?;
        if c_status == 202 {
            tokio::time::sleep(Duration::from_secs(2)).await;
            continue;
        }
        if !(200..300).contains(&c_status) {
            return Err(map_non_success(c_status, &c_val));
        }
        let item: LogItemWire = serde_json::from_value(c_val).map_err(|_| "failed".to_owned())?;
        return Ok(item.into());
    }

    Err("processing_timeout".into())
}

#[allow(clippy::too_many_arguments)]
async fn upload_and_maybe_attach<R: tauri::Runtime>(
    app: &AppHandle<R>,
    game_id: Option<&str>,
    system_id: Option<&str>,
    kind: &str,
    title: Option<&str>,
    caption: Option<&str>,
    visibility: Option<&str>,
    taken_at_override: Option<&str>,
    attach_override: Option<bool>,
    filename: &str,
    mime_type: &str,
    bytes: Vec<u8>,
) -> (Option<GamelogItemDto>, Option<String>, Option<String>) {
    let Some(gl) = app.try_state::<Arc<GamelogState>>() else {
        return (None, None, None);
    };
    let Some(alva) = app.try_state::<Alvanista>() else {
        return (None, None, Some("no_account".into()));
    };
    if !alva.has_session().await {
        return (None, None, Some("no_account".into()));
    }
    if !has_gamelog_scope(&alva).await {
        return (None, None, Some("needs_consent".into()));
    }
    let Some(gid) = game_id.filter(|g| is_valid_uuid(g)) else {
        return (None, None, Some("game_not_mapped".into()));
    };

    let prefs = gl.prefs_snapshot();
    let vis = normalize_visibility(visibility, &prefs.visibility);
    // A API de anexos gera uma cópia da mídia para o post da sessão.
    let should_attach = vis != "private" && attach_override.unwrap_or(prefs.auto_attach_captures);
    let fallback_now = now_rfc3339();
    let taken_at = taken_at_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&fallback_now);
    let meta = UploadMeta {
        game_id: gid,
        kind,
        title,
        body: caption,
        platform_id: system_id,
        visibility: &vis,
        taken_at: Some(taken_at),
    };

    let uploaded = if kind == "video" {
        upload_video_three_step(&alva, &meta, mime_type, bytes).await
    } else {
        upload_multipart_item(&alva, &meta, filename, mime_type, bytes).await
    };

    match uploaded {
        Ok(item) => {
            emit_items_updated(app, Some(gid));
            if should_attach {
                match attach_item_to_active_session(app, &item.id, Some(gid), caption, Some(&vis))
                    .await
                {
                    Ok(post_id) => (Some(item), post_id, None),
                    Err(err) => (Some(item), None, Some(err)),
                }
            } else {
                (Some(item), None, None)
            }
        }
        Err(err) => (None, None, Some(err)),
    }
}

// --- Implementacao interna das acoes de captura ----------------------------

async fn capture_screenshot_inner<R: tauri::Runtime>(
    app: &AppHandle<R>,
    caption: Option<String>,
    attach_to_session: Option<bool>,
) -> Result<GamelogCaptureResultDto, String> {
    let state = app.state::<AppState>();
    let gl = app
        .try_state::<Arc<GamelogState>>()
        .ok_or_else(|| "failed".to_owned())?;

    let (w, h, rgba) = capture_full_rgba(&state)
        .ok_or_else(|| "nenhum quadro de jogo disponivel para captura".to_owned())?;
    let png_bytes = encode_png_rgba(w, h, &rgba)?;

    let sess = gl.session.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let fallback_rom = state
        .current_rom
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let active_rom = sess
        .rom_id
        .as_deref()
        .or(fallback_rom.as_deref())
        .filter(|s| !s.is_empty() && is_safe_screenshot_segment(s));
    let folder = active_rom.unwrap_or("avulsas");
    let shots_dir = gl.data_dir.join("screenshots").join(folder);
    std::fs::create_dir_all(&shots_dir)
        .map_err(|e| format!("nao foi possivel criar pasta de capturas: {e}"))?;
    let ts = now_epoch_ms();
    let filename = format!("shot-{ts}.png");
    let local_file = shots_dir.join(&filename);
    std::fs::write(&local_file, &png_bytes)
        .map_err(|e| format!("nao foi possivel salvar captura: {e}"))?;
    let rel_path = format!("{folder}/{filename}");
    let png_for_ledger = png_bytes.clone();

    let (uploaded_item, attached_post_id, warning) = upload_and_maybe_attach(
        app,
        sess.game_id.as_deref(),
        sess.system_id.as_deref(),
        "screenshot",
        None,
        caption.as_deref(),
        None,
        None,
        attach_to_session,
        &filename,
        "image/png",
        png_bytes,
    )
    .await;

    if let (Some(gid), Some(it)) = (sess.game_id.as_deref(), uploaded_item.as_ref()) {
        gl.record_local_upload(gid, Some(&rel_path), &png_for_ledger, &it.id);
    }

    Ok(GamelogCaptureResultDto {
        local_path: local_file.to_string_lossy().into_owned(),
        uploaded_item,
        attached_post_id,
        warning,
    })
}

async fn start_audio_note_inner<R: tauri::Runtime>(
    app: &AppHandle<R>,
    rom_id: Option<String>,
    game_id: Option<String>,
    title: Option<String>,
    caption: Option<String>,
) -> Result<GamelogRuntimeStateDto, String> {
    let gl = app
        .try_state::<Arc<GamelogState>>()
        .ok_or_else(|| "failed".to_owned())?;
    if gl.mic.lock().unwrap_or_else(|p| p.into_inner()).is_some() {
        return Err("already_recording".into());
    }

    let sess = gl.session.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let eff_rom = rom_id.or(sess.rom_id);
    let mut eff_game = game_id
        .filter(|g| is_valid_uuid(g))
        .map(|g| g.to_ascii_lowercase())
        .or(sess.game_id);
    let mut eff_sys = sess.system_id;

    if eff_game.is_none() {
        if let (Some(pool), Some(rid)) = (app.state::<AppState>().db.as_ref(), eff_rom.as_deref()) {
            let (gid, _, sys) = resolve_rom_mapping(pool, rid).await;
            eff_game = gid;
            if eff_sys.is_none() {
                eff_sys = sys;
            }
        }
    }

    let folder = eff_rom.as_deref().unwrap_or("avulsas");
    let rec_dir = gl.data_dir.join("recordings").join(folder);
    let wav_path = rec_dir.join(format!("audiolog-{}.wav", now_epoch_ms()));

    let handle = start_mic_recording(wav_path, MAX_AUDIO_NOTE_DURATION)?;
    *gl.mic.lock().unwrap_or_else(|p| p.into_inner()) = Some(ActiveMicNote {
        handle,
        rom_id: eff_rom,
        game_id: eff_game,
        system_id: eff_sys,
        title,
        caption,
    });
    let dto = gl.runtime_dto();
    let _ = app.emit("gamelog-state-changed", &dto);
    Ok(dto)
}

async fn stop_audio_note_inner<R: tauri::Runtime>(
    app: &AppHandle<R>,
    title_override: Option<String>,
    caption_override: Option<String>,
    attach_to_session: Option<bool>,
) -> Result<GamelogCaptureResultDto, String> {
    let gl = app
        .try_state::<Arc<GamelogState>>()
        .ok_or_else(|| "failed".to_owned())?;
    let active = gl
        .mic
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take()
        .ok_or_else(|| "not_recording".to_owned())?;
    emit_state(app);

    let done = tauri::async_runtime::spawn_blocking(move || active.handle.stop())
        .await
        .map_err(|e| e.to_string())??;

    let wav_bytes = std::fs::read(&done.path)
        .map_err(|e| format!("nao foi possivel ler a nota de audio gravada: {e}"))?;
    let filename = done
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("audiolog.wav")
        .to_owned();

    let final_title = title_override.or(active.title);
    let final_caption = caption_override.or(active.caption);
    let same_active_rom = gl
        .session
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .rom_id
        .as_deref()
        == active.rom_id.as_deref()
        && active.rom_id.is_some();
    let attach = attach_to_session.or_else(|| (!same_active_rom).then_some(false));

    let (uploaded_item, attached_post_id, warning) = upload_and_maybe_attach(
        app,
        active.game_id.as_deref(),
        active.system_id.as_deref(),
        "audio",
        final_title.as_deref(),
        final_caption.as_deref(),
        None,
        None,
        attach,
        &filename,
        "audio/wav",
        wav_bytes,
    )
    .await;

    Ok(GamelogCaptureResultDto {
        local_path: done.path.to_string_lossy().into_owned(),
        uploaded_item,
        attached_post_id,
        warning,
    })
}

fn start_video_recording_inner<R: tauri::Runtime>(
    app: &AppHandle<R>,
    caption: Option<String>,
) -> Result<GamelogRuntimeStateDto, String> {
    let gl = app
        .try_state::<Arc<GamelogState>>()
        .ok_or_else(|| "failed".to_owned())?;
    if gl.video.lock().unwrap_or_else(|p| p.into_inner()).is_some() {
        return Err("already_recording".into());
    }

    let state = app.state::<AppState>();
    if state.session.loaded_core().is_none() {
        return Err("nenhum jogo aberto para gravar video".into());
    }

    let ffmpeg_bin = gl.ensure_ffmpeg().ok_or_else(|| {
        "ffmpeg nao encontrado no sistema. Instale o FFmpeg para gravar videos MP4.".to_owned()
    })?;

    let (first_w, first_h, first_rgba) = capture_full_rgba(&state).ok_or_else(|| {
        "aguarde o primeiro quadro do jogo antes de iniciar a gravacao".to_owned()
    })?;
    let (rec_w, rec_h) = compute_recording_dimensions(first_w, first_h);

    let sess = gl.session.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let folder = sess.rom_id.as_deref().unwrap_or("avulsas");
    let rec_dir = gl.data_dir.join("recordings").join(folder);
    std::fs::create_dir_all(&rec_dir)
        .map_err(|e| format!("nao foi possivel criar pasta de gravacoes: {e}"))?;

    let ts = now_epoch_ms();
    let temp_video_mp4 = rec_dir.join(format!(".raw-video-{ts}.mp4"));
    let temp_audio_wav = rec_dir.join(format!(".raw-audio-{ts}.wav"));
    let final_mp4 = rec_dir.join(format!("video-{ts}.mp4"));

    audio_desktop::tap::start_game_audio_capture(&temp_audio_wav)?;

    let size_arg = format!("{rec_w}x{rec_h}");
    let mut cmd = Command::new(&ffmpeg_bin);
    apply_no_window(&mut cmd);
    cmd.args([
        "-y",
        "-loglevel",
        "error",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgba",
        "-s",
        &size_arg,
        "-r",
        "30",
        "-i",
        "pipe:0",
        "-an",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-crf",
        "23",
        "-pix_fmt",
        "yuv420p",
    ])
    .arg(&temp_video_mp4)
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .stderr(Stdio::piped());

    let mut child: Child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let _ = audio_desktop::tap::stop_game_audio_capture();
            let _ = std::fs::remove_file(&temp_audio_wav);
            return Err(format!("falha ao iniciar ffmpeg: {e}"));
        }
    };

    let Some(mut stdin) = child.stdin.take() else {
        let _ = child.kill();
        let _ = audio_desktop::tap::stop_game_audio_capture();
        let _ = std::fs::remove_file(&temp_audio_wav);
        return Err("stdin do ffmpeg indisponivel".into());
    };

    let (tx, rx) = mpsc::sync_channel::<(u32, u32, Vec<u8>)>(8);
    let _ = tx.try_send((first_w, first_h, first_rgba));

    let encoder_thread = std::thread::Builder::new()
        .name("reemu-video-encoder".into())
        .spawn(move || -> Result<u64, String> {
            let mut scaled = Vec::with_capacity((rec_w * rec_h * 4) as usize);
            let mut last_scaled: Option<Vec<u8>> = None;
            let mut written_frames: u64 = 0;
            let tick = Duration::from_millis(33);

            loop {
                match rx.recv_timeout(tick) {
                    Ok((fw, fh, rgba)) => {
                        resize_rgba_nearest(&rgba, fw, fh, rec_w, rec_h, &mut scaled);
                        if stdin.write_all(&scaled).is_err() {
                            break;
                        }
                        last_scaled = Some(scaled.clone());
                        written_frames += 1;
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if let Some(prev) = last_scaled.as_ref() {
                            if stdin.write_all(prev).is_err() {
                                break;
                            }
                            written_frames += 1;
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            let _ = stdin.flush();
            drop(stdin);
            let output = child
                .wait_with_output()
                .map_err(|e| format!("aguardando ffmpeg: {e}"))?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                return Err(format!("ffmpeg encerrou com erro: {stderr}"));
            }
            Ok(written_frames)
        })
        .map_err(|e| format!("falha na thread de video: {e}"))?;

    *VIDEO_FRAME_TX.lock().unwrap_or_else(|p| p.into_inner()) = Some(tx);
    LAST_VIDEO_SAMPLE_MS.store(0, Ordering::Relaxed);
    VIDEO_TAP_ACTIVE.store(true, Ordering::Release);

    *gl.video.lock().unwrap_or_else(|p| p.into_inner()) = Some(ActiveVideoCapture {
        started_at: Instant::now(),
        rom_id: sess.rom_id,
        game_id: sess.game_id,
        system_id: sess.system_id,
        caption,
        ffmpeg_bin,
        temp_video_mp4,
        final_mp4,
        encoder_thread: Some(encoder_thread),
    });

    let dto = gl.runtime_dto();
    let _ = app.emit("gamelog-state-changed", &dto);
    Ok(dto)
}

async fn stop_video_recording_inner<R: tauri::Runtime>(
    app: &AppHandle<R>,
    caption_override: Option<String>,
    attach_to_session: Option<bool>,
) -> Result<GamelogCaptureResultDto, String> {
    let gl = app
        .try_state::<Arc<GamelogState>>()
        .ok_or_else(|| "failed".to_owned())?;
    let mut active = gl
        .video
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take()
        .ok_or_else(|| "not_recording".to_owned())?;

    VIDEO_TAP_ACTIVE.store(false, Ordering::Release);
    let _ = VIDEO_FRAME_TX
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take();
    let finished_audio = audio_desktop::tap::stop_game_audio_capture();
    emit_state(app);

    let ffmpeg_bin = active.ffmpeg_bin.clone();
    let temp_video_mp4 = active.temp_video_mp4.clone();
    let final_mp4 = active.final_mp4.clone();
    let encoder = active.encoder_thread.take();

    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        if let Some(handle) = encoder {
            let frames = handle
                .join()
                .map_err(|_| "thread de video interrompida".to_owned())??;
            if frames == 0 {
                let _ = std::fs::remove_file(&temp_video_mp4);
                if let Some(a) = &finished_audio {
                    let _ = std::fs::remove_file(&a.path);
                }
                return Err("nenhum quadro capturado na gravacao".into());
            }
        }

        let has_audio = finished_audio.as_ref().is_some_and(|a| a.frames > 0);
        let mut mux = Command::new(&ffmpeg_bin);
        apply_no_window(&mut mux);
        mux.args(["-y", "-loglevel", "error", "-i"])
            .arg(&temp_video_mp4);
        if let (true, Some(audio)) = (has_audio, finished_audio.as_ref()) {
            mux.arg("-i").arg(&audio.path).args([
                "-c:v",
                "copy",
                "-c:a",
                "aac",
                "-b:a",
                "128k",
                "-shortest",
                "-movflags",
                "+faststart",
            ]);
        } else {
            mux.args(["-c:v", "copy", "-movflags", "+faststart"]);
        }
        mux.arg(&final_mp4)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        let out = mux
            .output()
            .map_err(|e| format!("falha ao finalizar MP4: {e}"))?;
        let _ = std::fs::remove_file(&temp_video_mp4);
        if let Some(a) = &finished_audio {
            let _ = std::fs::remove_file(&a.path);
        }
        if !out.status.success() {
            let err_txt = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            return Err(format!("falha ao empacotar MP4: {err_txt}"));
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;

    let mp4_bytes = std::fs::read(&active.final_mp4)
        .map_err(|e| format!("nao foi possivel ler o video gravado: {e}"))?;
    let filename = active
        .final_mp4
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("video.mp4")
        .to_owned();
    let final_caption = caption_override.or(active.caption);
    let same_active_rom = gl
        .session
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .rom_id
        .as_deref()
        == active.rom_id.as_deref()
        && active.rom_id.is_some();
    let attach = attach_to_session.or_else(|| (!same_active_rom).then_some(false));

    let (uploaded_item, attached_post_id, warning) = upload_and_maybe_attach(
        app,
        active.game_id.as_deref(),
        active.system_id.as_deref(),
        "video",
        None,
        final_caption.as_deref(),
        None,
        None,
        attach,
        &filename,
        "video/mp4",
        mp4_bytes,
    )
    .await;

    Ok(GamelogCaptureResultDto {
        local_path: active.final_mp4.to_string_lossy().into_owned(),
        uploaded_item,
        attached_post_id,
        warning,
    })
}

// --- Atalhos de sistema (teclado / gamepad) --------------------------------

#[derive(Serialize, Clone)]
struct HotkeyToastPayload {
    action: &'static str,
    ok: bool,
    message: String,
}

fn describe_capture_toast(kind_label: &str, res: &GamelogCaptureResultDto) -> String {
    if res.attached_post_id.is_some() {
        format!("{kind_label} salva no Meu Log e publicada na sessao!")
    } else if res.uploaded_item.is_some() {
        format!("{kind_label} salva e enviada ao Meu Log!")
    } else if res.warning.as_deref() == Some("needs_consent") {
        format!("{kind_label} salva localmente (autorize Meu Log para enviar ao Alvanista).")
    } else if res.warning.as_deref() == Some("game_not_mapped") {
        format!(
            "{kind_label} salva localmente (vincule o jogo ao catalogo para enviar ao Meu Log)."
        )
    } else {
        format!("{kind_label} salva localmente.")
    }
}

pub fn hotkey_capture_screenshot<R: tauri::Runtime>(app: AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        let (ok, message) = match capture_screenshot_inner(&app, None, None).await {
            Ok(res) => (true, describe_capture_toast("Captura de tela", &res)),
            Err(e) => (false, e),
        };
        let _ = app.emit(
            "hotkey-action",
            HotkeyToastPayload {
                action: "capture_screenshot",
                ok,
                message,
            },
        );
    });
}

pub fn hotkey_toggle_audio_note<R: tauri::Runtime>(app: AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        let recording_now = app
            .try_state::<Arc<GamelogState>>()
            .is_some_and(|gl| gl.mic.lock().unwrap_or_else(|p| p.into_inner()).is_some());

        let (ok, message) = if recording_now {
            match stop_audio_note_inner(&app, None, None, None).await {
                Ok(res) => (true, describe_capture_toast("Nota de audio", &res)),
                Err(e) => (false, e),
            }
        } else {
            match start_audio_note_inner(&app, None, None, None, None).await {
                Ok(_) => (
                    true,
                    "Gravando nota de audio... Pressione o atalho novamente para concluir.".into(),
                ),
                Err(e) => (false, e),
            }
        };

        let _ = app.emit(
            "hotkey-action",
            HotkeyToastPayload {
                action: "toggle_audio_note",
                ok,
                message,
            },
        );
    });
}

pub fn hotkey_toggle_video_recording<R: tauri::Runtime>(app: AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        let recording_now = app
            .try_state::<Arc<GamelogState>>()
            .is_some_and(|gl| gl.video.lock().unwrap_or_else(|p| p.into_inner()).is_some());

        let (ok, message) = if recording_now {
            let _ = app.emit(
                "hotkey-action",
                HotkeyToastPayload {
                    action: "toggle_video_recording",
                    ok: true,
                    message: "Finalizando e enviando video ao Meu Log...".into(),
                },
            );
            match stop_video_recording_inner(&app, None, None).await {
                Ok(res) => (true, describe_capture_toast("Gravacao de video", &res)),
                Err(e) => (false, e),
            }
        } else {
            match start_video_recording_inner(&app, None) {
                Ok(_) => (
                    true,
                    "Gravando video da partida... Pressione o atalho novamente para parar.".into(),
                ),
                Err(e) => (false, e),
            }
        };

        let _ = app.emit(
            "hotkey-action",
            HotkeyToastPayload {
                action: "toggle_video_recording",
                ok,
                message,
            },
        );
    });
}

// --- Comandos Tauri expostos para React (`PauseMenu` + `RomDetail`) --------

#[tauri::command]
pub fn gamelog_state(app: AppHandle) -> Result<GamelogRuntimeStateDto, AppError> {
    let gl = app
        .try_state::<Arc<GamelogState>>()
        .ok_or_else(|| AppError::from("Meu Log indisponivel"))?;
    Ok(gl.runtime_dto())
}

/// A visibilidade que bloqueia a transmissão: o servidor recusa começar num cartão privado.
const PRIVATE_VISIBILITY: &str = "private";

/// Uma mudança de preferências interessa ao portão da transmissão quando traz o check-in
/// automático ou a visibilidade.
fn prefs_change_concerns_live_gate(
    auto_session_checkin: Option<bool>,
    visibility: Option<&str>,
) -> bool {
    auto_session_checkin.is_some() || visibility.is_some()
}

/// Aplica a visibilidade pedida à preferência, com a mesma normalização de sempre (valor
/// inválido mantém o atual), e diz se o valor mudou de verdade.
fn apply_visibility_pref(prefs: &mut GamelogPrefsFile, requested: Option<&str>) -> bool {
    let Some(requested) = requested else {
        return false;
    };
    let next = normalize_visibility(Some(requested), &prefs.visibility);
    let changed = next != prefs.visibility;
    prefs.visibility = next;
    changed
}

/// Aplica as mudanças pedidas a uma cópia das preferências, grava a cópia no arquivo e só então
/// a guarda na memória: se a gravação falhar, a memória (que o portão e as sincronizações leem)
/// segue com os valores de antes. Devolve as preferências novas e se a visibilidade mudou.
fn store_prefs(
    prefs: &Mutex<GamelogPrefsFile>,
    data_dir: &Path,
    auto_session_checkin: Option<bool>,
    auto_attach_captures: Option<bool>,
    visibility: Option<&str>,
) -> Result<(GamelogPrefsFile, bool), String> {
    let mut held = prefs.lock().unwrap_or_else(|p| p.into_inner());
    let mut next = held.clone();
    if let Some(v) = auto_session_checkin {
        next.auto_session_checkin = v;
    }
    if let Some(v) = auto_attach_captures {
        next.auto_attach_captures = v;
    }
    let visibility_changed = apply_visibility_pref(&mut next, visibility);
    write_prefs_file(data_dir, &next)?;
    *held = next.clone();
    Ok((next, visibility_changed))
}

#[tauri::command]
pub fn gamelog_set_prefs(
    app: AppHandle,
    auto_session_checkin: Option<bool>,
    auto_attach_captures: Option<bool>,
    visibility: Option<String>,
) -> Result<GamelogPrefsDto, AppError> {
    let gl = app
        .try_state::<Arc<GamelogState>>()
        .ok_or_else(|| AppError::from("Meu Log indisponivel"))?;
    let (next, visibility_changed) = store_prefs(
        &gl.prefs,
        &gl.data_dir,
        auto_session_checkin,
        auto_attach_captures,
        visibility.as_deref(),
    )
    .map_err(AppError::from)?;
    let next = GamelogPrefsDto::from(&next);
    emit_state(&app);
    // O check-in automático e a visibilidade são fatos do portão da transmissão: o cartão
    // acompanha a mudança sem esperar o painel abrir de novo.
    if prefs_change_concerns_live_gate(auto_session_checkin, visibility.as_deref()) {
        crate::live::notify_gamelog_prefs_changed(&app);
    }
    // Só uma troca de verdade da visibilidade leva o valor novo ao servidor na hora, em
    // segundo plano e depois de gravada a preferência; o comando não espera por isso.
    if visibility_changed {
        let app_bg = app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = sync_active_play_session(&app_bg, Vec::new()).await {
                log::debug!("meu-log: sync da troca de visibilidade ignorado: {e}");
            }
        });
    }
    Ok(next)
}

#[tauri::command]
pub async fn gamelog_usage(app: AppHandle) -> Result<GamelogUsageDto, String> {
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| "no_account".to_owned())?;
    let (status, val) = alva
        .partner_json(reqwest::Method::GET, "/api/partner/v1/gamelog/usage", None)
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    let u: UsageWire = serde_json::from_value(val).map_err(|_| "failed".to_owned())?;
    Ok(u.into())
}

#[tauri::command]
pub async fn gamelog_list_items(
    app: AppHandle,
    game_id: String,
    cursor: Option<String>,
    limit: Option<u32>,
) -> Result<GamelogListDto, String> {
    let clean_gid = game_id.trim().to_ascii_lowercase();
    if !is_valid_uuid(&clean_gid) {
        return Err("invalid_request".into());
    }
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| "no_account".to_owned())?;
    let lim = limit.unwrap_or(20).clamp(1, 50);
    let path = match cursor.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(c) => {
            let mut u = url::Url::parse("http://localhost").unwrap();
            u.query_pairs_mut()
                .append_pair("limit", &lim.to_string())
                .append_pair("cursor", c);
            format!(
                "/api/partner/v1/gamelog/games/{clean_gid}/items?{}",
                u.query().unwrap_or_default()
            )
        }
        None => format!("/api/partner/v1/gamelog/games/{clean_gid}/items?limit={lim}"),
    };
    let (status, val) = alva
        .partner_json(reqwest::Method::GET, &path, None)
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    let parsed: ListWire = serde_json::from_value(val).map_err(|_| "failed".to_owned())?;
    Ok(GamelogListDto {
        items: parsed.items.into_iter().map(Into::into).collect(),
        next_cursor: parsed.next_cursor,
    })
}

#[tauri::command]
pub async fn gamelog_create_note(
    app: AppHandle,
    game_id: String,
    rom_id: Option<String>,
    title: Option<String>,
    body: String,
    visibility: Option<String>,
    attach_to_session: Option<bool>,
) -> Result<GamelogItemDto, String> {
    let clean_gid = game_id.trim().to_ascii_lowercase();
    if !is_valid_uuid(&clean_gid) {
        return Err("invalid_request".into());
    }
    let clean_body = body.trim();
    if clean_body.is_empty() {
        return Err("invalid_request".into());
    }
    let gl = app
        .try_state::<Arc<GamelogState>>()
        .ok_or_else(|| "failed".to_owned())?;
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| "no_account".to_owned())?;

    let prefs = gl.prefs_snapshot();
    let vis = normalize_visibility(visibility.as_deref(), &prefs.visibility);

    let mut platform_id: Option<String> = None;
    if let (Some(pool), Some(rid)) = (app.state::<AppState>().db.as_ref(), rom_id.as_deref()) {
        let (_, _, sys) = resolve_rom_mapping(pool, rid).await;
        platform_id = sys;
    }

    let mut payload = serde_json::Map::new();
    payload.insert("kind".into(), serde_json::Value::String("note".into()));
    payload.insert(
        "body".into(),
        serde_json::Value::String(clean_body.to_owned()),
    );
    payload.insert("visibility".into(), serde_json::Value::String(vis.clone()));
    if let Some(t) = title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        payload.insert("title".into(), serde_json::Value::String(t.to_owned()));
    }
    if let Some(p) = gamekave_platform_id(platform_id.as_deref()) {
        payload.insert("platform_id".into(), serde_json::json!(p));
    }

    let path = format!("/api/partner/v1/gamelog/games/{clean_gid}/items");
    let (status, val) = alva
        .partner_json(
            reqwest::Method::POST,
            &path,
            Some(&serde_json::Value::Object(payload)),
        )
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    let item: GamelogItemDto = serde_json::from_value::<LogItemWire>(val)
        .map_err(|_| "failed".to_owned())?
        .into();

    emit_items_updated(&app, Some(&clean_gid));

    let same_active_game = gl
        .session
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .game_id
        .as_deref()
        == Some(clean_gid.as_str());
    if vis != "private"
        && attach_to_session.unwrap_or(same_active_game && prefs.auto_attach_captures)
    {
        let _ =
            attach_item_to_active_session(&app, &item.id, Some(&clean_gid), None, Some(&vis)).await;
    }

    Ok(item)
}

fn infer_media_kind_and_mime(
    path: &Path,
    explicit_kind: Option<&str>,
) -> Result<(&'static str, &'static str), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match (explicit_kind, ext.as_str()) {
        (Some("screenshot"), _) | (None, "png") => Ok(("screenshot", "image/png")),
        (None, "jpg" | "jpeg") => Ok(("screenshot", "image/jpeg")),
        (None, "webp") => Ok(("screenshot", "image/webp")),
        (None, "gif") => Ok(("screenshot", "image/gif")),
        (Some("video"), "webm") | (None, "webm") => Ok(("video", "video/webm")),
        (Some("video"), "mov") | (None, "mov") => Ok(("video", "video/quicktime")),
        (Some("video"), _) | (None, "mp4" | "m4v") => Ok(("video", "video/mp4")),
        (Some("audio"), "mp3") | (None, "mp3") => Ok(("audio", "audio/mpeg")),
        (Some("audio"), "ogg" | "oga") | (None, "ogg" | "oga") => Ok(("audio", "audio/ogg")),
        (Some("audio"), "m4a" | "aac") | (None, "m4a" | "aac") => Ok(("audio", "audio/mp4")),
        (Some("audio"), "flac") | (None, "flac") => Ok(("audio", "audio/flac")),
        (Some("audio"), _) | (None, "wav") => Ok(("audio", "audio/wav")),
        _ => Err("unsupported_media".into()),
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn gamelog_upload_file(
    app: AppHandle,
    game_id: String,
    rom_id: Option<String>,
    file_path: String,
    kind: Option<String>,
    title: Option<String>,
    caption: Option<String>,
    visibility: Option<String>,
    attach_to_session: Option<bool>,
) -> Result<GamelogItemDto, String> {
    let clean_gid = game_id.trim().to_ascii_lowercase();
    if !is_valid_uuid(&clean_gid) {
        return Err("invalid_request".into());
    }
    let path = PathBuf::from(&file_path);
    let (resolved_kind, mime_type) = infer_media_kind_and_mime(&path, kind.as_deref())?;
    let bytes = std::fs::read(&path).map_err(|_| "not_found".to_owned())?;
    let bytes_for_ledger = if resolved_kind == "screenshot" {
        bytes.clone()
    } else {
        Vec::new()
    };
    let taken_at_override = std::fs::metadata(&path)
        .ok()
        .map(|m| extract_screenshot_timestamp_ms(&path, &m))
        .and_then(rfc3339_from_epoch_ms);
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("upload.bin")
        .to_owned();

    let mut platform_id: Option<String> = None;
    if let (Some(pool), Some(rid)) = (app.state::<AppState>().db.as_ref(), rom_id.as_deref()) {
        let (_, _, sys) = resolve_rom_mapping(pool, rid).await;
        platform_id = sys;
    }

    let same_active_game = app.try_state::<Arc<GamelogState>>().is_some_and(|gl| {
        gl.session
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .game_id
            .as_deref()
            == Some(clean_gid.as_str())
    });
    let attach = attach_to_session.or_else(|| (!same_active_game).then_some(false));

    let (item, _, warn) = upload_and_maybe_attach(
        &app,
        Some(&clean_gid),
        platform_id.as_deref(),
        resolved_kind,
        title.as_deref(),
        caption.as_deref(),
        visibility.as_deref(),
        taken_at_override.as_deref(),
        attach,
        &filename,
        mime_type,
        bytes,
    )
    .await;

    match item {
        Some(it) => {
            if resolved_kind == "screenshot" {
                if let Some(gl) = app.try_state::<Arc<GamelogState>>() {
                    gl.record_local_upload(&clean_gid, None, &bytes_for_ledger, &it.id);
                }
            }
            Ok(it)
        }
        None => Err(warn.unwrap_or_else(|| "failed".into())),
    }
}

#[tauri::command]
pub async fn gamelog_patch_item(
    app: AppHandle,
    item_id: String,
    title: Option<String>,
    body: Option<String>,
    visibility: Option<String>,
) -> Result<GamelogItemDto, String> {
    let clean_id = item_id.trim();
    if clean_id.is_empty() {
        return Err("invalid_request".into());
    }
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| "no_account".to_owned())?;

    let mut payload = serde_json::Map::new();
    if let Some(t) = title {
        payload.insert("title".into(), serde_json::Value::String(t));
    }
    if let Some(b) = body {
        payload.insert("body".into(), serde_json::Value::String(b));
    }
    if let Some(v) = visibility {
        payload.insert(
            "visibility".into(),
            serde_json::Value::String(normalize_visibility(Some(&v), "private")),
        );
    }

    let path = format!("/api/partner/v1/gamelog/items/{clean_id}");
    let (status, val) = alva
        .partner_json(
            reqwest::Method::PATCH,
            &path,
            Some(&serde_json::Value::Object(payload)),
        )
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    let item: GamelogItemDto = serde_json::from_value::<LogItemWire>(val)
        .map_err(|_| "failed".to_owned())?
        .into();
    emit_items_updated(&app, Some(&item.game_id));
    Ok(item)
}

#[tauri::command]
pub async fn gamelog_delete_item(app: AppHandle, item_id: String) -> Result<(), String> {
    let clean_id = item_id.trim();
    if clean_id.is_empty() {
        return Err("invalid_request".into());
    }
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| "no_account".to_owned())?;
    let path = format!("/api/partner/v1/gamelog/items/{clean_id}");
    let (status, val) = alva
        .partner_json(reqwest::Method::DELETE, &path, None)
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    if let Some(gl) = app.try_state::<Arc<GamelogState>>() {
        gl.forget_uploaded_item(clean_id);
    }
    emit_items_updated(&app, None);
    Ok(())
}

#[tauri::command]
pub async fn gamelog_attach_to_session(
    app: AppHandle,
    item_id: String,
    game_id: Option<String>,
    caption: Option<String>,
    visibility: Option<String>,
) -> Result<Option<String>, String> {
    attach_item_to_active_session(
        &app,
        &item_id,
        game_id.as_deref(),
        caption.as_deref(),
        visibility.as_deref(),
    )
    .await
}

#[tauri::command]
pub async fn gamelog_capture_screenshot(
    app: AppHandle,
    caption: Option<String>,
    attach_to_session: Option<bool>,
) -> Result<GamelogCaptureResultDto, String> {
    capture_screenshot_inner(&app, caption, attach_to_session).await
}

#[tauri::command]
pub async fn gamelog_start_audio_note(
    app: AppHandle,
    rom_id: Option<String>,
    game_id: Option<String>,
    title: Option<String>,
    caption: Option<String>,
) -> Result<GamelogRuntimeStateDto, String> {
    start_audio_note_inner(&app, rom_id, game_id, title, caption).await
}

#[tauri::command]
pub async fn gamelog_stop_audio_note(
    app: AppHandle,
    title: Option<String>,
    caption: Option<String>,
    attach_to_session: Option<bool>,
) -> Result<GamelogCaptureResultDto, String> {
    stop_audio_note_inner(&app, title, caption, attach_to_session).await
}

#[tauri::command]
pub fn gamelog_cancel_audio_note(app: AppHandle) -> Result<GamelogRuntimeStateDto, String> {
    let gl = app
        .try_state::<Arc<GamelogState>>()
        .ok_or_else(|| "failed".to_owned())?;
    let active = gl.mic.lock().unwrap_or_else(|p| p.into_inner()).take();
    if let Some(m) = active {
        m.handle.cancel();
    }
    let dto = gl.runtime_dto();
    let _ = app.emit("gamelog-state-changed", &dto);
    Ok(dto)
}

#[tauri::command]
pub fn gamelog_start_video_recording(
    app: AppHandle,
    caption: Option<String>,
) -> Result<GamelogRuntimeStateDto, String> {
    start_video_recording_inner(&app, caption)
}

#[tauri::command]
pub async fn gamelog_stop_video_recording(
    app: AppHandle,
    caption: Option<String>,
    attach_to_session: Option<bool>,
) -> Result<GamelogCaptureResultDto, String> {
    stop_video_recording_inner(&app, caption, attach_to_session).await
}

#[tauri::command]
pub fn gamelog_open_captures_dir(app: AppHandle, rom_id: Option<String>) -> Result<(), String> {
    let gl = app
        .try_state::<Arc<GamelogState>>()
        .ok_or_else(|| "failed".to_owned())?;
    let base = match rom_id.as_deref().filter(|s| !s.is_empty()) {
        Some(rid) => {
            let shots = gl.data_dir.join("screenshots").join(rid);
            let recs = gl.data_dir.join("recordings").join(rid);
            if recs.exists() {
                recs
            } else {
                let _ = std::fs::create_dir_all(&shots);
                shots
            }
        }
        None => {
            let shots = gl.data_dir.join("screenshots");
            let _ = std::fs::create_dir_all(&shots);
            shots
        }
    };
    open::that_detached(base).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn gamelog_open_session_post(post_id: String) -> Result<(), String> {
    let clean = post_id.trim();
    if clean.is_empty()
        || clean.len() > 120
        || !clean
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err("invalid_request".into());
    }
    let url = format!("{}/posts/{clean}", crate::alvanista::config::base_urls().0);
    crate::alvanista::open_in_browser(&url)
}

async fn collect_screenshot_folders_for_game(
    data_dir: &Path,
    pool: Option<&db::Db>,
    rom_id: &str,
    explicit_game_id: Option<&str>,
) -> (Vec<String>, Option<String>) {
    let clean_rom = rom_id.trim();
    let mut folders = Vec::new();
    if is_safe_screenshot_segment(clean_rom) {
        folders.push(clean_rom.to_owned());
    }

    let mut eff_gid = explicit_game_id
        .map(|g| g.trim().to_ascii_lowercase())
        .filter(|g| is_valid_uuid(g));

    if eff_gid.is_none() {
        if let (Some(p), false) = (pool, clean_rom.is_empty()) {
            eff_gid = resolve_rom_mapping(p, clean_rom).await.0;
        }
    }

    if let (Some(p), Some(gid)) = (pool, eff_gid.as_deref()) {
        if let Ok(entries) = std::fs::read_dir(data_dir.join("screenshots")) {
            for entry in entries.flatten() {
                if !entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false) {
                    continue;
                }
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                if !is_safe_screenshot_segment(&name) || name == clean_rom || name == "avulsas" {
                    continue;
                }
                if resolve_rom_mapping(p, &name).await.0.as_deref() == Some(gid) {
                    folders.push(name);
                }
            }
        }
    }

    (folders, eff_gid)
}

#[allow(clippy::too_many_arguments)]
async fn upload_local_screenshots_batch(
    gl: &GamelogState,
    alva: &Alvanista,
    pool: Option<&db::Db>,
    game_id: &str,
    fallback_rom_id: Option<&str>,
    rel_paths: &[String],
    caption: Option<&str>,
    visibility: Option<&str>,
) -> Result<(LocalScreenshotsUploadReportDto, String), String> {
    let clean_gid = game_id.trim().to_ascii_lowercase();
    if !is_valid_uuid(&clean_gid) {
        return Err("game_not_mapped".into());
    }
    if rel_paths.is_empty() {
        return Err("invalid_request".into());
    }
    if !alva.has_session().await {
        return Err("no_account".into());
    }
    if !has_gamelog_scope(alva).await {
        return Err("needs_consent".into());
    }

    let prefs = gl.prefs_snapshot();
    let vis = normalize_visibility(visibility, &prefs.visibility);

    let mut fallback_sys: Option<String> = None;
    if let (Some(p), Some(rid)) = (
        pool,
        fallback_rom_id.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        fallback_sys = resolve_rom_mapping(p, rid).await.2;
    }

    let mut platform_cache: HashMap<String, Option<String>> = HashMap::new();
    let mut seen_rel = std::collections::HashSet::new();
    let mut uploaded = Vec::new();
    let mut failed_count: u32 = 0;
    let mut last_error: Option<String> = None;

    for raw_rel in rel_paths {
        let (folder, file_name, mime_type, full_path) =
            match resolve_local_screenshot_file(&gl.data_dir, raw_rel) {
                Ok(v) => v,
                Err(e) => {
                    failed_count += 1;
                    last_error = Some(e);
                    continue;
                }
            };
        let canonical_rel = format!("{folder}/{file_name}");
        if !seen_rel.insert(canonical_rel.clone()) {
            continue;
        }

        let Ok(meta_fs) = std::fs::metadata(&full_path) else {
            failed_count += 1;
            last_error = Some("not_found".into());
            continue;
        };
        let Ok(bytes) = std::fs::read(&full_path) else {
            failed_count += 1;
            last_error = Some("not_found".into());
            continue;
        };

        let captured_ms = extract_screenshot_timestamp_ms(&full_path, &meta_fs);
        let taken_at = rfc3339_from_epoch_ms(captured_ms).unwrap_or_else(now_rfc3339);

        let sys_id = if let Some(cached) = platform_cache.get(&folder) {
            cached.clone()
        } else {
            let resolved = if let Some(p) = pool {
                resolve_rom_mapping(p, &folder).await.2
            } else {
                None
            };
            let chosen = resolved.or_else(|| fallback_sys.clone());
            platform_cache.insert(folder.clone(), chosen.clone());
            chosen
        };

        let bytes_for_ledger = bytes.clone();
        let meta = UploadMeta {
            game_id: &clean_gid,
            kind: "screenshot",
            title: None,
            body: caption,
            platform_id: sys_id.as_deref(),
            visibility: &vis,
            taken_at: Some(&taken_at),
        };

        match upload_multipart_item(alva, &meta, &file_name, mime_type, bytes).await {
            Ok(item) => {
                gl.record_local_upload(
                    &clean_gid,
                    Some(&canonical_rel),
                    &bytes_for_ledger,
                    &item.id,
                );
                uploaded.push(item);
            }
            Err(err) => {
                failed_count += 1;
                let fatal = matches!(
                    err.as_str(),
                    "no_account" | "needs_consent" | "quota_exceeded"
                );
                last_error = Some(err);
                if fatal {
                    break;
                }
            }
        }
    }

    if uploaded.is_empty() {
        return Err(last_error.unwrap_or_else(|| "invalid_request".into()));
    }

    Ok((
        LocalScreenshotsUploadReportDto {
            uploaded,
            failed_count,
            last_error,
        },
        vis,
    ))
}

#[tauri::command]
pub async fn gamelog_list_local_screenshots(
    state: tauri::State<'_, AppState>,
    gl: tauri::State<'_, Arc<GamelogState>>,
    rom_id: String,
    game_id: Option<String>,
) -> Result<Vec<LocalGameScreenshotDto>, AppError> {
    let (folders, eff_gid) = collect_screenshot_folders_for_game(
        &gl.data_dir,
        state.db.as_ref(),
        &rom_id,
        game_id.as_deref(),
    )
    .await;
    Ok(gl.list_local_screenshots_for_folders(&folders, eff_gid.as_deref()))
}

#[tauri::command]
pub fn gamelog_read_local_screenshot(
    gl: tauri::State<'_, Arc<GamelogState>>,
    rel_path: String,
) -> Result<tauri::ipc::Response, AppError> {
    let (_, _, _, full_path) =
        resolve_local_screenshot_file(&gl.data_dir, &rel_path).map_err(AppError::from)?;
    let bytes = std::fs::read(full_path).map_err(|e| AppError::from(e.to_string()))?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
pub async fn gamelog_upload_local_screenshots(
    app: AppHandle,
    game_id: String,
    rom_id: Option<String>,
    rel_paths: Vec<String>,
    caption: Option<String>,
    visibility: Option<String>,
    attach_to_session: Option<bool>,
) -> Result<LocalScreenshotsUploadReportDto, String> {
    let clean_gid = game_id.trim().to_ascii_lowercase();
    let gl = app
        .try_state::<Arc<GamelogState>>()
        .ok_or_else(|| "failed".to_owned())?;
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| "no_account".to_owned())?;
    let state = app.state::<AppState>();

    let (report, vis) = upload_local_screenshots_batch(
        &gl,
        &alva,
        state.db.as_ref(),
        &clean_gid,
        rom_id.as_deref(),
        &rel_paths,
        caption.as_deref(),
        visibility.as_deref(),
    )
    .await?;

    emit_items_updated(&app, Some(&clean_gid));

    let prefs = gl.prefs_snapshot();
    let same_active_game = gl
        .session
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .game_id
        .as_deref()
        == Some(clean_gid.as_str());
    let should_attach = vis != "private"
        && attach_to_session.unwrap_or(same_active_game && prefs.auto_attach_captures);
    if should_attach {
        for item in &report.uploaded {
            let _ = attach_item_to_active_session(
                &app,
                &item.id,
                Some(&clean_gid),
                caption.as_deref(),
                Some(&vis),
            )
            .await;
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn seeded_keys(
        pre: Option<(SystemAction, &str)>,
    ) -> Vec<(SystemAction, Vec<domain::input::RawInputEvent>)> {
        let pool = db::connect_in_memory().await.unwrap();
        let repo = db::SystemHotkeysRepo::new(pool.clone());
        if let Some((action, key)) = pre {
            repo.set(&HotkeyBinding {
                action,
                trigger: vec![domain::input::RawInputEvent::Keyboard {
                    scancode: input_desktop::keymap::key_scancode(key),
                }],
                device_guid: None,
            })
            .await
            .unwrap();
        }
        let tmp = tempfile::tempdir().unwrap();
        seed_default_hotkeys_once(tmp.path(), &pool).await;
        repo.list()
            .await
            .unwrap()
            .into_iter()
            .map(|b| (b.action, b.trigger))
            .collect()
    }

    fn key_trigger(k: &str) -> Vec<domain::input::RawInputEvent> {
        vec![domain::input::RawInputEvent::Keyboard {
            scancode: input_desktop::keymap::key_scancode(k),
        }]
    }

    async fn bind(pool: &db::Db, action: SystemAction, k: &str) {
        db::SystemHotkeysRepo::new(pool.clone())
            .set(&HotkeyBinding {
                action,
                trigger: key_trigger(k),
                device_guid: None,
            })
            .await
            .unwrap();
    }

    async fn actions(pool: &db::Db) -> Vec<SystemAction> {
        db::SystemHotkeysRepo::new(pool.clone())
            .list()
            .await
            .unwrap()
            .into_iter()
            .map(|b| b.action)
            .collect()
    }

    /// Instalacao semeada antes da Task 5: a flag antiga ligada, sem a lista.
    async fn legacy_install() -> (tempfile::TempDir, db::Db) {
        let pool = db::connect_in_memory().await.unwrap();
        bind(&pool, SystemAction::ToggleMenuOverlay, "F1").await;
        bind(&pool, SystemAction::CaptureScreenshot, "F8").await;
        bind(&pool, SystemAction::ToggleAudioNote, "F9").await;
        bind(&pool, SystemAction::ToggleVideoRecording, "F10").await;
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join(PREFS_FILE),
            br#"{"autoSessionCheckin":true,"autoAttachCaptures":true,"visibility":"friends","hotkeysSeeded":true}"#,
        )
        .unwrap();
        (tmp, pool)
    }

    #[tokio::test]
    async fn an_install_seeded_before_the_mic_hotkey_gets_f7_exactly_once() {
        let (tmp, pool) = legacy_install().await;
        seed_default_hotkeys_once(tmp.path(), &pool).await;
        let list = db::SystemHotkeysRepo::new(pool.clone())
            .list()
            .await
            .unwrap();
        let mic: Vec<_> = list
            .iter()
            .filter(|b| b.action == SystemAction::ToggleMicMute)
            .collect();
        assert_eq!(mic.len(), 1);
        assert_eq!(mic[0].trigger, key_trigger("F7"));
        assert_eq!(list.len(), 5);
    }

    #[tokio::test]
    async fn an_action_the_user_unbound_after_seeding_is_not_seeded_again() {
        let (tmp, pool) = legacy_install().await;
        seed_default_hotkeys_once(tmp.path(), &pool).await;
        let repo = db::SystemHotkeysRepo::new(pool.clone());
        repo.delete(SystemAction::ToggleMicMute).await.unwrap();
        repo.delete(SystemAction::CaptureScreenshot).await.unwrap();
        seed_default_hotkeys_once(tmp.path(), &pool).await;
        let now = actions(&pool).await;
        assert!(!now.contains(&SystemAction::ToggleMicMute));
        assert!(!now.contains(&SystemAction::CaptureScreenshot));
    }

    #[tokio::test]
    async fn a_second_seeding_run_changes_nothing() {
        let (tmp, pool) = legacy_install().await;
        seed_default_hotkeys_once(tmp.path(), &pool).await;
        let first = db::SystemHotkeysRepo::new(pool.clone())
            .list()
            .await
            .unwrap();
        seed_default_hotkeys_once(tmp.path(), &pool).await;
        let second = db::SystemHotkeysRepo::new(pool.clone())
            .list()
            .await
            .unwrap();
        assert_eq!(first.len(), second.len());
        let fresh = tempfile::tempdir().unwrap();
        let pool2 = db::connect_in_memory().await.unwrap();
        seed_default_hotkeys_once(fresh.path(), &pool2).await;
        let one = actions(&pool2).await.len();
        seed_default_hotkeys_once(fresh.path(), &pool2).await;
        assert_eq!(actions(&pool2).await.len(), one);
    }

    #[tokio::test]
    async fn the_old_flag_alone_does_not_hide_the_mic_default_for_an_action_the_user_bound() {
        let (tmp, pool) = legacy_install().await;
        bind(&pool, SystemAction::ToggleMicMute, "F6").await;
        seed_default_hotkeys_once(tmp.path(), &pool).await;
        let list = db::SystemHotkeysRepo::new(pool.clone())
            .list()
            .await
            .unwrap();
        let mic: Vec<_> = list
            .iter()
            .filter(|b| b.action == SystemAction::ToggleMicMute)
            .collect();
        assert_eq!(mic.len(), 1);
        assert_eq!(mic[0].trigger, key_trigger("F6"));
    }

    #[tokio::test]
    async fn toggle_mic_default_is_f7_unless_f7_is_taken() {
        let f7 = vec![domain::input::RawInputEvent::Keyboard {
            scancode: input_desktop::keymap::key_scancode("F7"),
        }];
        let free = seeded_keys(None).await;
        assert!(free.contains(&(SystemAction::ToggleMicMute, f7.clone())));

        let taken = seeded_keys(Some((SystemAction::QuickSave, "F7"))).await;
        assert!(!taken.iter().any(|(a, _)| *a == SystemAction::ToggleMicMute));
        assert!(taken.contains(&(SystemAction::QuickSave, f7)));
    }

    #[test]
    fn a_preferences_change_with_check_in_or_visibility_concerns_the_live_gate() {
        assert!(prefs_change_concerns_live_gate(Some(false), None));
        assert!(prefs_change_concerns_live_gate(None, Some("private")));
        assert!(prefs_change_concerns_live_gate(Some(true), Some("public")));
        assert!(!prefs_change_concerns_live_gate(None, None));
    }

    #[test]
    fn a_failed_write_leaves_the_preferences_in_memory_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        // A pasta de dados não existe: a gravação falha.
        let missing = tmp.path().join("nao-existe");
        let prefs = Mutex::new(GamelogPrefsFile {
            visibility: "friends".to_owned(),
            ..GamelogPrefsFile::default()
        });
        let stored = store_prefs(&prefs, &missing, Some(false), None, Some("private"));
        assert!(stored.is_err());
        let held = prefs.lock().unwrap();
        assert_eq!(held.visibility, "friends");
        assert!(held.auto_session_checkin);
    }

    #[test]
    fn a_good_write_stores_the_new_preferences_and_reports_the_visibility_change() {
        let tmp = tempfile::tempdir().unwrap();
        let prefs = Mutex::new(GamelogPrefsFile {
            visibility: "friends".to_owned(),
            ..GamelogPrefsFile::default()
        });
        let (next, changed) =
            store_prefs(&prefs, tmp.path(), None, Some(false), Some("private")).unwrap();
        assert!(changed);
        assert_eq!(next.visibility, "private");
        assert_eq!(prefs.lock().unwrap().visibility, "private");
        assert!(!prefs.lock().unwrap().auto_attach_captures);
        let (_, again) = store_prefs(&prefs, tmp.path(), None, None, Some("private")).unwrap();
        assert!(!again);
    }

    #[test]
    fn apply_visibility_pref_reports_only_a_real_change() {
        let mut prefs = GamelogPrefsFile {
            visibility: "friends".to_owned(),
            ..GamelogPrefsFile::default()
        };
        assert!(apply_visibility_pref(&mut prefs, Some("private")));
        assert_eq!(prefs.visibility, "private");
        assert!(!apply_visibility_pref(&mut prefs, Some("private")));
        assert!(!apply_visibility_pref(&mut prefs, Some("todos")));
        assert_eq!(prefs.visibility, "private");
        assert!(!apply_visibility_pref(&mut prefs, None));
        assert_eq!(prefs.visibility, "private");
        assert!(apply_visibility_pref(&mut prefs, Some(" PUBLIC ")));
        assert_eq!(prefs.visibility, "public");
    }

    #[test]
    fn live_session_facts_follow_the_session_and_the_preference() {
        let tmp = tempfile::tempdir().unwrap();
        let gl = GamelogState::new(tmp.path().to_path_buf());
        let nothing = gl.live_session_facts();
        assert!(!nothing.in_game);
        assert!(!nothing.catalog_game);
        assert_eq!(nothing.session_id, None);
        assert!(!nothing.has_card);

        *gl.session.lock().unwrap() = ActivePlaySession {
            rom_id: Some("rom_1".into()),
            game_id: Some("11111111-2222-3333-4444-555555555555".into()),
            session_id: Some(123),
            checkin_id: Some("456".into()),
            post_id: Some("22222222-2222-2222-2222-222222222222".into()),
            started_at: Some(Instant::now()),
            ..ActivePlaySession::default()
        };
        assert_eq!(
            gl.live_session_facts(),
            LiveSessionFacts {
                in_game: true,
                catalog_game: true,
                auto_checkin: true,
                visibility_private: false,
                session_id: Some(123),
                has_card: true,
            }
        );

        gl.prefs.lock().unwrap().auto_session_checkin = false;
        assert!(!gl.live_session_facts().auto_checkin);

        gl.prefs.lock().unwrap().visibility = "private".into();
        assert!(gl.live_session_facts().visibility_private);
        gl.prefs.lock().unwrap().visibility = "friends".into();
        assert!(!gl.live_session_facts().visibility_private);

        *gl.session.lock().unwrap() = ActivePlaySession {
            rom_id: Some("rom_2".into()),
            ra_game_id: 1234,
            started_at: Some(Instant::now()),
            ..ActivePlaySession::default()
        };
        let ra_only = gl.live_session_facts();
        assert!(ra_only.in_game);
        assert!(!ra_only.catalog_game);
        assert!(!ra_only.has_card);
    }

    #[test]
    fn sync_payload_carries_party_id_after_the_netplay_session() {
        let mut snap = ActivePlaySession {
            game_id: Some("g1".into()),
            party_id: Some("p1".into()),
            ..ActivePlaySession::default()
        };
        let with = sync_payload_for(&snap, "friends", 3, Some("s1".into()), Vec::new());
        assert_eq!(with["netplay_session_id"], "s1");
        assert_eq!(with["party_id"], "p1");
        let keys: Vec<&String> = with.keys().collect();
        let pos = |k: &str| keys.iter().position(|x| x.as_str() == k).unwrap();
        assert!(pos("netplay_session_id") < pos("party_id"));
        snap.party_id = None;
        let without = sync_payload_for(&snap, "friends", 3, Some("s1".into()), Vec::new());
        assert!(without.get("party_id").is_none());
    }

    #[tokio::test]
    async fn party_mismatch_retries_once_without_party_and_clears_the_session() {
        let tmp = tempfile::tempdir().unwrap();
        let gl = GamelogState::new(tmp.path().to_path_buf());
        let snap = ActivePlaySession {
            game_id: Some("g1".into()),
            party_id: Some("p1".into()),
            ..ActivePlaySession::default()
        };
        *gl.session.lock().unwrap() = snap.clone();
        let sent = std::sync::Mutex::new(Vec::new());
        let val = send_sync_with_party_retry(&gl, snap, "friends", 1, None, &[], |payload| {
            let n = {
                let mut v = sent.lock().unwrap();
                v.push(payload);
                v.len()
            };
            async move {
                if n == 1 {
                    Ok((
                        409,
                        serde_json::json!({"error": {"code": "party_mismatch"}}),
                    ))
                } else {
                    Ok((200, serde_json::json!({"session_id": 7})))
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(val["session_id"], 7);
        let sent = sent.into_inner().unwrap();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0]["party_id"], "p1");
        assert!(sent[1].get("party_id").is_none());
        assert_eq!(gl.session.lock().unwrap().party_id, None);
    }

    #[tokio::test]
    async fn party_mismatch_twice_gives_up_and_other_errors_do_not_retry() {
        let tmp = tempfile::tempdir().unwrap();
        let gl = GamelogState::new(tmp.path().to_path_buf());
        let snap = ActivePlaySession {
            party_id: Some("p1".into()),
            ..ActivePlaySession::default()
        };
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let err = send_sync_with_party_retry(&gl, snap.clone(), "friends", 1, None, &[], |_| {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async {
                Ok((
                    409,
                    serde_json::json!({"error": {"code": "party_mismatch"}}),
                ))
            }
        })
        .await
        .unwrap_err();
        assert_eq!(err, "party_mismatch");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);

        calls.store(0, std::sync::atomic::Ordering::SeqCst);
        let err = send_sync_with_party_retry(&gl, snap, "friends", 1, None, &[], |_| {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async { Ok((500, serde_json::json!({}))) }
        })
        .await
        .unwrap_err();
        assert_eq!(err, "failed");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn arm_for_another_rom_does_not_reach_the_session() {
        let slot = crate::parties::ArmedSlot::default();
        let arm = |slot: &crate::parties::ArmedSlot| {
            slot.arm(crate::parties::ArmedParty {
                party_id: "p1".into(),
                rom_id: "rom-a".into(),
                invite_alva_id: None,
            });
        };
        let prev = ActivePlaySession::default();
        arm(&slot);
        let other =
            begin_play_session(&prev, Some("rom-b"), None, None, None, |r| slot.take_for(r));
        assert_eq!(other.party_id, None);
        arm(&slot);
        let same = begin_play_session(&prev, Some("rom-a"), None, None, None, |r| slot.take_for(r));
        assert_eq!(same.party_id.as_deref(), Some("p1"));
        arm(&slot);
        let none = begin_play_session(&prev, None, None, None, None, |r| slot.take_for(r));
        assert_eq!(none.party_id, None);
    }

    #[test]
    fn play_session_sync_response_accepts_a_numeric_checkin_id() {
        // O formato que a API devolve quando a sessao tem cartao.
        let parsed: PlaySessionSyncRespWire = serde_json::from_value(serde_json::json!({
            "session_id": 42,
            "checkin_id": 1234,
            "post_id": "11111111-2222-3333-4444-555555555555",
            "reopened": true
        }))
        .expect("resposta com checkin_id numerico");
        assert_eq!(parsed.session_id, Some(42));
        assert_eq!(parsed.checkin_id.as_deref(), Some("1234"));
        assert_eq!(
            parsed.post_id.as_deref(),
            Some("11111111-2222-3333-4444-555555555555")
        );
    }

    #[test]
    fn play_session_sync_response_accepts_text_null_and_missing_checkin_id() {
        let text: PlaySessionSyncRespWire =
            serde_json::from_value(serde_json::json!({ "session_id": 1, "checkin_id": "77" }))
                .expect("checkin_id em texto");
        assert_eq!(text.checkin_id.as_deref(), Some("77"));

        let null: PlaySessionSyncRespWire =
            serde_json::from_value(serde_json::json!({ "session_id": 1, "checkin_id": null }))
                .expect("checkin_id nulo");
        assert_eq!(null.checkin_id, None);

        // Sem cartao a API omite o campo.
        let missing: PlaySessionSyncRespWire =
            serde_json::from_value(serde_json::json!({ "session_id": 1 })).expect("sem checkin_id");
        assert_eq!(missing.session_id, Some(1));
        assert_eq!(missing.checkin_id, None);
        assert_eq!(missing.post_id, None);
    }

    #[test]
    fn local_screenshots_discovery_path_guard_and_ledger_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let gl = GamelogState::new(tmp.path().to_path_buf());
        let rom_dir = tmp.path().join("screenshots").join("rom_alpha");
        let sibling_dir = tmp.path().join("screenshots").join("rom_alpha_rev1");
        std::fs::create_dir_all(&rom_dir).unwrap();
        std::fs::create_dir_all(&sibling_dir).unwrap();

        let rgba = vec![200u8; 2 * 2 * 4];
        let png_older = encode_png_rgba(2, 2, &rgba).unwrap();
        let mut rgba2 = rgba.clone();
        rgba2[0] = 42;
        let png_newer = encode_png_rgba(2, 2, &rgba2).unwrap();

        std::fs::write(rom_dir.join("shot-1700000001000.png"), &png_older).unwrap();
        std::fs::write(sibling_dir.join("shot-1700000005000.png"), &png_newer).unwrap();
        std::fs::write(rom_dir.join("notes.txt"), b"ignorar").unwrap();

        let gid = "11111111-2222-3333-4444-555555555555";
        let listed = gl.list_local_screenshots_for_folders(
            &["rom_alpha".to_owned(), "rom_alpha_rev1".to_owned()],
            Some(gid),
        );
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].rel_path, "rom_alpha_rev1/shot-1700000005000.png");
        assert_eq!(listed[0].captured_at_ms, 1_700_000_005_000);
        assert!(listed[0].uploaded_item_id.is_none());
        assert_eq!(listed[1].rel_path, "rom_alpha/shot-1700000001000.png");

        // Rejeita path traversal ou formatos fora de screenshots.
        assert!(
            resolve_local_screenshot_file(tmp.path(), "../rom_alpha/shot-1700000001000.png")
                .is_err()
        );
        assert!(
            resolve_local_screenshot_file(tmp.path(), "rom_alpha/../shot-1700000001000.png")
                .is_err()
        );
        assert!(resolve_local_screenshot_file(tmp.path(), "rom_alpha/notes.txt").is_err());
        assert!(
            resolve_local_screenshot_file(tmp.path(), "rom_alpha/shot-1700000001000.png").is_ok()
        );

        // Registrar upload marca a captura como enviada e esquecer ao deletar libera novamente.
        gl.record_local_upload(
            gid,
            Some("rom_alpha_rev1/shot-1700000005000.png"),
            &png_newer,
            "item_uploaded_1",
        );
        let after_upload = gl.list_local_screenshots_for_folders(
            &["rom_alpha".to_owned(), "rom_alpha_rev1".to_owned()],
            Some(gid),
        );
        assert_eq!(
            after_upload[0].uploaded_item_id.as_deref(),
            Some("item_uploaded_1")
        );
        assert!(after_upload[1].uploaded_item_id.is_none());

        gl.forget_uploaded_item("item_uploaded_1");
        let after_delete = gl.list_local_screenshots_for_folders(
            &["rom_alpha".to_owned(), "rom_alpha_rev1".to_owned()],
            Some(gid),
        );
        assert!(after_delete[0].uploaded_item_id.is_none());
    }

    #[tokio::test]
    async fn batch_upload_local_screenshots_preserves_taken_at_and_marks_ledger() {
        use crate::alvanista::client::Client;
        use crate::alvanista::store::test_support::{store_with, tokens, MemSecrets, SERIAL};
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let _serial = SERIAL.lock().await;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let captured_bodies = Arc::new(Mutex::new(Vec::<String>::new()));
        let bodies_srv = Arc::clone(&captured_bodies);

        std::thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(15);
            let mut seq = 0usize;
            while Instant::now() < until {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
                let mut buf = Vec::new();
                let mut chunk = [0u8; 8192];
                loop {
                    match stream.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            if let Some(hdr_end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                let hdr_str = String::from_utf8_lossy(&buf[..hdr_end]);
                                let content_len = hdr_str
                                    .lines()
                                    .find_map(|l| {
                                        let (k, v) = l.split_once(':')?;
                                        k.trim()
                                            .eq_ignore_ascii_case("content-length")
                                            .then(|| v.trim().parse::<usize>().ok())
                                            .flatten()
                                    })
                                    .unwrap_or(0);
                                if buf.len() >= hdr_end + 4 + content_len {
                                    break;
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
                let raw = String::from_utf8_lossy(&buf).into_owned();
                let rejected = gamekave_rejects_platform_id(&raw);
                bodies_srv.lock().unwrap().push(raw);
                seq += 1;
                let (status, resp) = if rejected {
                    ("400 Bad Request", PLATFORM_ID_REJECTED.to_owned())
                } else {
                    (
                        "201 Created",
                        gamekave_item_json(
                            &format!("item_local_{seq}"),
                            "screenshot",
                            Some("Boss final"),
                            None,
                            Some(gamekave_media_json(
                                "image/png",
                                &format!("https://cdn/s{seq}.png"),
                                None,
                            )),
                        ),
                    )
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                    resp.len()
                );
                if seq >= 2 {
                    break;
                }
            }
        });

        let tmp = tempfile::tempdir().unwrap();
        let gl = GamelogState::new(tmp.path().to_path_buf());
        let rom_dir = tmp.path().join("screenshots").join("rom_snes_1");
        std::fs::create_dir_all(&rom_dir).unwrap();
        let png1 = encode_png_rgba(2, 2, &[10u8; 16]).unwrap();
        let png2 = encode_png_rgba(2, 2, &[20u8; 16]).unwrap();
        std::fs::write(rom_dir.join("shot-1700000000000.png"), &png1).unwrap();
        std::fs::write(rom_dir.join("shot-1700003600000.png"), &png2).unwrap();

        let (store, _) = store_with(MemSecrets::default()).await;
        let alva = Alvanista::new(Client::with_api(base, store));
        alva.store()
            .start_session(&tokens("gl_batch"), &["profile:read", "gamelog"])
            .await
            .unwrap();

        let gid = "11111111-2222-3333-4444-555555555555";
        let rels = vec![
            "rom_snes_1/shot-1700000000000.png".to_owned(),
            "rom_snes_1/shot-1700003600000.png".to_owned(),
        ];
        let (report, vis) = upload_local_screenshots_batch(
            &gl,
            &alva,
            None,
            gid,
            Some("rom_snes_1"),
            &rels,
            Some("Boss final"),
            Some("public"),
        )
        .await
        .unwrap();

        assert_eq!(vis, "public");
        assert_eq!(report.uploaded.len(), 2);
        assert_eq!(report.failed_count, 0);

        let raw_reqs = captured_bodies.lock().unwrap().clone();
        assert_eq!(raw_reqs.len(), 2);
        assert!(raw_reqs[0].contains("2023-11-14T22:13:20Z"));
        assert!(raw_reqs[1].contains("2023-11-14T23:13:20Z"));
        assert!(raw_reqs[0].contains("Boss final"));

        let listed = gl.list_local_screenshots_for_folders(&["rom_snes_1".to_owned()], Some(gid));
        assert_eq!(listed[0].uploaded_item_id.as_deref(), Some("item_local_2"));
        assert_eq!(listed[1].uploaded_item_id.as_deref(), Some("item_local_1"));
    }

    #[test]
    fn recording_dimensions_are_even_and_bounded() {
        assert_eq!(compute_recording_dimensions(256, 224), (256, 224));
        assert_eq!(compute_recording_dimensions(321, 241), (320, 240));
        let (w, h) = compute_recording_dimensions(1920, 1080);
        assert_eq!((w, h), (1280, 720));
        assert_eq!(w % 2, 0);
        assert_eq!(h % 2, 0);
    }

    #[test]
    fn full_png_encoder_produces_valid_png() {
        let rgba = vec![255u8; 4 * 4 * 4];
        let png = encode_png_rgba(4, 4, &rgba).unwrap();
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
    }

    #[test]
    fn infer_media_kind_supports_images_audio_and_video() {
        assert_eq!(
            infer_media_kind_and_mime(Path::new("shot.png"), None).unwrap(),
            ("screenshot", "image/png")
        );
        assert_eq!(
            infer_media_kind_and_mime(Path::new("note.wav"), None).unwrap(),
            ("audio", "audio/wav")
        );
        assert_eq!(
            infer_media_kind_and_mime(Path::new("clip.mp4"), None).unwrap(),
            ("video", "video/mp4")
        );
        assert!(infer_media_kind_and_mime(Path::new("rom.iso"), None).is_err());
    }

    #[tokio::test]
    async fn multipart_and_three_step_video_uploads_roundtrip_against_partner_api() {
        use crate::alvanista::client::Client;
        use crate::alvanista::store::test_support::{store_with, tokens, MemSecrets, SERIAL};
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let _serial = SERIAL.lock().await;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let base_for_srv = base.clone();
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen_srv = Arc::clone(&seen);
        let raw_seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let raw_seen_srv = Arc::clone(&raw_seen);

        std::thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(15);
            let mut complete_calls = 0usize;
            while Instant::now() < until {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
                let mut buf = Vec::new();
                let mut chunk = [0u8; 8192];
                loop {
                    match stream.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            if let Some(hdr_end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                let hdr_str = String::from_utf8_lossy(&buf[..hdr_end]);
                                let content_len = hdr_str
                                    .lines()
                                    .find_map(|l| {
                                        let (k, v) = l.split_once(':')?;
                                        k.trim()
                                            .eq_ignore_ascii_case("content-length")
                                            .then(|| v.trim().parse::<usize>().ok())
                                            .flatten()
                                    })
                                    .unwrap_or(0);
                                if buf.len() >= hdr_end + 4 + content_len {
                                    break;
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
                let raw = String::from_utf8_lossy(&buf);
                let first_line = raw.lines().next().unwrap_or_default().to_owned();
                seen_srv.lock().unwrap().push(first_line.clone());
                raw_seen_srv.lock().unwrap().push(raw.clone().into_owned());

                let (code, body) = if gamekave_rejects_platform_id(&raw) {
                    (400, PLATFORM_ID_REJECTED.to_owned())
                } else if first_line.starts_with(
                    "POST /api/partner/v1/gamelog/games/11111111-2222-3333-4444-555555555555/items ",
                ) {
                    (
                        201,
                        gamekave_item_json(
                            "item_shot_1",
                            "screenshot",
                            Some("Chefe"),
                            None,
                            Some(gamekave_media_json("image/png", "https://cdn/s.png", None)),
                        ),
                    )
                } else if first_line.starts_with(
                    "POST /api/partner/v1/gamelog/games/11111111-2222-3333-4444-555555555555/uploads ",
                ) {
                    (
                        201,
                        format!(
                            r#"{{"item_id":"item_vid_1","upload_url":"{base_for_srv}/r2-put/vid1","upload_headers":{{"Content-Type":"video/mp4"}}}}"#
                        ),
                    )
                } else if first_line.starts_with("PUT /r2-put/vid1 ") {
                    assert!(
                        !raw.to_ascii_lowercase().contains("\r\nauthorization:"),
                        "presigned R2 PUT must not send Authorization header"
                    );
                    (200, String::new())
                } else if first_line
                    .starts_with("POST /api/partner/v1/gamelog/items/item_vid_1/complete ")
                {
                    complete_calls += 1;
                    if complete_calls == 1 {
                        (202, r#"{"state":"processing"}"#.to_owned())
                    } else {
                        (
                            200,
                            gamekave_item_json(
                                "item_vid_1",
                                "video",
                                Some("Clip"),
                                None,
                                Some(gamekave_media_json(
                                    "video/mp4",
                                    "https://cdn/v.mp4",
                                    Some("https://cdn/p.jpg"),
                                )),
                            ),
                        )
                    }
                } else {
                    (404, r#"{"error":"not_found"}"#.to_owned())
                };

                let _ = write!(
                    stream,
                    "HTTP/1.1 {code} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });

        let (store, _) = store_with(MemSecrets::default()).await;
        let alva = Alvanista::new(Client::with_api(base, store));
        alva.store()
            .start_session(&tokens("gl1"), &["profile:read", "gamelog"])
            .await
            .unwrap();

        let game_id = "11111111-2222-3333-4444-555555555555";
        let shot = upload_multipart_item(
            &alva,
            &UploadMeta {
                game_id,
                kind: "screenshot",
                title: None,
                body: Some("Chefe"),
                platform_id: Some("ps2"),
                visibility: "friends",
                taken_at: Some("2026-11-27T01:00:00Z"),
            },
            "shot.png",
            "image/png",
            vec![1, 2, 3, 4],
        )
        .await
        .unwrap();
        assert_eq!(shot.id, "item_shot_1");
        assert_eq!(shot.kind, "screenshot");
        assert_eq!(shot.game_id, game_id);
        assert_eq!(shot.body, "Chefe");
        assert_eq!(shot.media[0].url, "https://cdn/s.png");

        // Um id numerico do catalogo do GameKave continua indo no multipart.
        upload_multipart_item(
            &alva,
            &UploadMeta {
                game_id,
                kind: "screenshot",
                title: None,
                body: None,
                platform_id: Some("12"),
                visibility: "friends",
                taken_at: None,
            },
            "shot2.png",
            "image/png",
            vec![5, 6, 7, 8],
        )
        .await
        .unwrap();
        assert!(raw_seen
            .lock()
            .unwrap()
            .iter()
            .any(|r| r.contains("name=\"platform_id\"\r\n\r\n12\r\n")));

        let vid = upload_video_three_step(
            &alva,
            &UploadMeta {
                game_id,
                kind: "video",
                title: None,
                body: Some("Clip"),
                platform_id: Some("gamecube"),
                visibility: "friends",
                taken_at: Some("2026-11-27T01:00:00Z"),
            },
            "video/mp4",
            vec![0u8; 32],
        )
        .await
        .unwrap();
        assert_eq!(vid.id, "item_vid_1");
        assert_eq!(vid.kind, "video");
        assert_eq!(
            vid.media[0].poster_url.as_deref(),
            Some("https://cdn/p.jpg")
        );
        assert!(seen.lock().unwrap().len() >= 4);
    }

    /// Item como o GameKave serializa (`LogItem` em
    /// `gamekave-gamelog/src/models.rs`); o proxy partner do Alvanista repassa
    /// o corpo sem mudar nada.
    fn gamekave_item_json(
        id: &str,
        kind: &str,
        body: Option<&str>,
        platform_id: Option<i32>,
        media: Option<serde_json::Value>,
    ) -> String {
        serde_json::json!({
            "id": id,
            "kind": kind,
            "game_uuid": "11111111-2222-3333-4444-555555555555",
            "platform_id": platform_id,
            "album_id": null,
            "title": null,
            "body": body,
            "visibility": "friends",
            "taken_at": "2026-11-27T01:00:00Z",
            "created_at": "2026-11-27T01:00:00Z",
            "updated_at": "2026-11-27T01:00:00Z",
            "deleted_at": null,
            "hidden": false,
            "media": media,
        })
        .to_string()
    }

    fn gamekave_media_json(
        content_type: &str,
        master: &str,
        poster: Option<&str>,
    ) -> serde_json::Value {
        serde_json::json!({
            "content_type": content_type,
            "width": 320,
            "height": 240,
            "size_bytes": 120,
            "duration_ms": null,
            "urls": { "master": master, "w480": null, "w960": null, "poster": poster },
        })
    }

    /// Espelha a validacao do GameKave (`gamekave-gamelog/src/handlers.rs`):
    /// `platform_id` e o id numerico da plataforma no catalogo dele. No
    /// multipart, texto que nao e inteiro vira 400 `validation_failed`; no
    /// JSON, o extrator recusa o que nao for numero.
    fn gamekave_rejects_platform_id(raw_request: &str) -> bool {
        if let Some(at) = raw_request.find("name=\"platform_id\"") {
            let value = raw_request[at..]
                .split("\r\n\r\n")
                .nth(1)
                .and_then(|rest| rest.split("\r\n").next())
                .unwrap_or_default();
            return value.trim().parse::<i32>().is_err();
        }
        raw_request
            .split_once("\r\n\r\n")
            .and_then(|(_, body)| serde_json::from_str::<serde_json::Value>(body).ok())
            .and_then(|v| v.get("platform_id").cloned())
            .is_some_and(|p| !(p.is_null() || p.is_i64()))
    }

    const PLATFORM_ID_REJECTED: &str =
        r#"{"error":{"code":"validation_failed","message":"platform_id must be an integer"}}"#;

    #[test]
    fn only_a_numeric_gamekave_platform_id_goes_on_the_wire() {
        // O ReEmu so conhece o slug do sistema, que o GameKave recusa.
        assert_eq!(gamekave_platform_id(Some("ps2")), None);
        assert_eq!(gamekave_platform_id(Some("snes")), None);
        assert_eq!(gamekave_platform_id(Some("rom_snes_1")), None);
        assert_eq!(gamekave_platform_id(Some("")), None);
        assert_eq!(gamekave_platform_id(None), None);
        assert_eq!(gamekave_platform_id(Some("0")), None);
        assert_eq!(gamekave_platform_id(Some("-4")), None);
        assert_eq!(gamekave_platform_id(Some(" 12 ")), Some(12));
    }

    #[test]
    fn gamekave_log_items_parse_into_the_panel_dto() {
        // Itens criados pelo site guardam o id numerico da plataforma; notas
        // nao tem midia e screenshots podem vir sem legenda.
        let page = format!(
            r#"{{"items":[{},{},{}],"next_cursor":null}}"#,
            gamekave_item_json(
                "item_a",
                "screenshot",
                None,
                Some(7),
                Some(gamekave_media_json("image/png", "https://cdn/s.png", None)),
            ),
            gamekave_item_json("item_b", "note", Some("Zerei"), None, None),
            gamekave_item_json(
                "item_c",
                "video",
                Some("Clip"),
                None,
                Some(gamekave_media_json(
                    "video/mp4",
                    "https://cdn/v.mp4",
                    Some("https://cdn/p.jpg"),
                )),
            ),
        );
        let list: ListWire = serde_json::from_str(&page).expect("pagina do GameKave");
        let items: Vec<GamelogItemDto> = list.items.into_iter().map(Into::into).collect();

        assert_eq!(items.len(), 3);
        assert_eq!(items[0].game_id, "11111111-2222-3333-4444-555555555555");
        assert_eq!(items[0].platform_id.as_deref(), Some("7"));
        assert_eq!(items[0].body, "");
        assert_eq!(items[0].state, "ready");
        assert_eq!(items[0].media.len(), 1);
        assert_eq!(items[0].media[0].url, "https://cdn/s.png");
        assert_eq!(items[0].media[0].mime_type, "image/png");
        assert_eq!(items[0].media[0].size_bytes, 120);
        assert_eq!(items[0].media[0].poster_url, None);

        assert_eq!(items[1].kind, "note");
        assert_eq!(items[1].body, "Zerei");
        assert_eq!(items[1].platform_id, None);
        assert!(items[1].media.is_empty());

        assert_eq!(
            items[2].media[0].poster_url.as_deref(),
            Some("https://cdn/p.jpg")
        );
    }

    #[test]
    fn gamekave_usage_parses_into_the_quota_bar() {
        // Formato do `Usage` do GameKave, repassado sem mudanca pelo proxy
        // partner: bytes usados e cota em MiB. Os limites de video e audio
        // so vem quando o proxy manda os cabecalhos de midia.
        let usage: UsageWire = serde_json::from_str(
            r#"{"bytes_used":52428800,"quota_mb":500,"object_max_mb":10,"video_max_mb":100,"audio_max_mb":25}"#,
        )
        .expect("cota do GameKave");
        let dto: GamelogUsageDto = usage.into();
        assert_eq!(dto.used_bytes, 50 * 1024 * 1024);
        assert_eq!(dto.quota_bytes, 500 * 1024 * 1024);

        let usage: UsageWire = serde_json::from_str(
            r#"{"bytes_used":0,"quota_mb":1024,"object_max_mb":10,"video_max_mb":null,"audio_max_mb":null}"#,
        )
        .expect("cota sem limites de midia");
        let dto: GamelogUsageDto = usage.into();
        assert_eq!(dto.used_bytes, 0);
        assert_eq!(dto.quota_bytes, 1024 * 1024 * 1024);

        // O formato que o ReEmu esperava antes nao existe no GameKave; lido
        // com default, virava cota zero e a barra sumia.
        assert!(serde_json::from_str::<UsageWire>(
            r#"{"used_bytes":10,"quota_bytes":20,"item_count":2}"#
        )
        .is_err());
    }

    #[test]
    fn compute_ended_playtime_and_end_payload_preserve_short_runs_and_session_id() {
        let t0 = Instant::now();
        assert_eq!(compute_ended_playtime_min(None, t0), 0);
        assert_eq!(compute_ended_playtime_min(Some(t0), t0), 0);
        assert_eq!(
            compute_ended_playtime_min(Some(t0), t0 + Duration::from_secs(15)),
            1
        );
        assert_eq!(
            compute_ended_playtime_min(Some(t0), t0 + Duration::from_secs(89)),
            1
        );
        assert_eq!(
            compute_ended_playtime_min(Some(t0), t0 + Duration::from_secs(90)),
            2
        );
        assert_eq!(
            compute_ended_playtime_min(Some(t0), t0 + Duration::from_secs(20 * 3600)),
            720
        );

        let sess = ActivePlaySession {
            external_key: Some("xbox:9NC7NRD0CM11".into()),
            external_store: Some("xbox".into()),
            game_id: Some("fcee163d-89e1-4c78-b122-3f806166159f".into()),
            game_title: Some("Heretic + Hexen".into()),
            system_id: Some("PC".into()),
            session_id: Some(987),
            started_at: Some(t0),
            ..ActivePlaySession::default()
        };
        let sync_body = sync_payload_for(&sess, "friends", 42, None, Vec::new());
        assert_eq!(sync_body["platform_store"], "xbox");
        assert_eq!(sync_body["playtime_min"], 42);

        let end_body = build_end_payload(&sess, 42);
        assert_eq!(end_body["session_id"], 987);
        assert_eq!(end_body["game_id"], "fcee163d-89e1-4c78-b122-3f806166159f");
        assert_eq!(end_body["platform_store"], "xbox");
        assert_eq!(end_body["playtime_min"], 42);
    }
}
