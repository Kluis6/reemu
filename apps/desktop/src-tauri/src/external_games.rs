//! Detecção em tempo real de jogos de PC (Steam, Epic, GOG, Heroic e
//! executáveis cadastrados manualmente), integrada à presença e ao check-in
//! automático do Alvanista.

use crate::alvanista::Alvanista;
use crate::app_error::AppError;
use crate::commands::AppState;
use crate::presence::PresenceGame;
use external_games::{
    custom_game_from_exe, detect_installed, discover_screenshot_dirs_for_host, find_running_game,
    normalize_title_for_match, steam_running_app_id, DetectedScreenshot, DetectionSource,
    DetectorEvent, InstalledGame, RunningGame, ScreenshotSourceKind, ScreenshotWatcher, Sources,
    StabilityTracker, Store, SysinfoProcessProbe,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;

const STORE_FILE: &str = "external_games.json";
pub const EXTERNAL_GAMES_EVENT: &str = "external-games-changed";

const POLL_INTERVAL: Duration = Duration::from_secs(5);
const RESCAN_INTERVAL: Duration = Duration::from_secs(5 * 60);
const EXIT_GRACE: Duration = Duration::from_secs(10);
const SCREENSHOT_STABLE_AFTER: Duration = Duration::from_secs(2);
const MAX_RECENT_SCREENSHOTS: usize = 20;
const DEFAULT_MIN_STABLE_SECS: u64 = 30;
const MIN_STABLE_FLOOR_SECS: u64 = 5;
const MIN_STABLE_CEIL_SECS: u64 = 300;

fn default_true() -> bool {
    true
}

fn default_min_stable_secs() -> u64 {
    DEFAULT_MIN_STABLE_SECS
}

fn clamp_min_stable(secs: u64) -> u64 {
    secs.clamp(MIN_STABLE_FLOOR_SECS, MIN_STABLE_CEIL_SECS)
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
pub struct ExternalGamesPrefs {
    /// Desligado por padrão (pedido do usuário, 2026-12-24): o scan de jogos
    /// do PC só começa quando a pessoa liga em Configurações › Jogos do PC.
    /// Quem já tem o arquivo guarda o valor escrito nele.
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub show_in_library: bool,
    #[serde(default)]
    pub share_presence: bool,
    #[serde(default)]
    pub auto_link_catalog: bool,
    #[serde(default)]
    pub auto_checkin: bool,
    #[serde(default = "default_min_stable_secs")]
    pub min_stable_secs: u64,
    #[serde(default = "default_true")]
    pub watch_screenshots: bool,
    #[serde(default)]
    pub auto_upload_screenshots: bool,
    #[serde(default)]
    pub extra_screenshot_dirs: Vec<String>,
    #[serde(default)]
    pub extra_game_dirs: Vec<String>,
}

impl Default for ExternalGamesPrefs {
    fn default() -> Self {
        Self {
            enabled: false,
            show_in_library: true,
            share_presence: false,
            auto_link_catalog: false,
            auto_checkin: false,
            min_stable_secs: DEFAULT_MIN_STABLE_SECS,
            watch_screenshots: true,
            auto_upload_screenshots: false,
            extra_screenshot_dirs: Vec::new(),
            extra_game_dirs: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalGameLink {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(default)]
    pub ignored: bool,
    #[serde(default)]
    pub auto_matched: bool,
    #[serde(default)]
    pub auto_checked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomExternalGame {
    pub key: String,
    pub title: String,
    pub exe_path: String,
}

impl CustomExternalGame {
    fn to_installed(&self) -> InstalledGame {
        let mut g = custom_game_from_exe(Path::new(&self.exe_path), Some(&self.title));
        g.key = self.key.clone();
        g
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExternalGamesStoreFile {
    #[serde(default)]
    prefs: ExternalGamesPrefs,
    #[serde(default)]
    links: HashMap<String, ExternalGameLink>,
    #[serde(default)]
    custom_games: Vec<CustomExternalGame>,
}

fn read_store_file(data_dir: &Path) -> ExternalGamesStoreFile {
    let path = data_dir.join(STORE_FILE);
    std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<ExternalGamesStoreFile>(&b).ok())
        .map(|mut s| {
            s.prefs.min_stable_secs = clamp_min_stable(s.prefs.min_stable_secs);
            s
        })
        .unwrap_or_default()
}

fn write_store_file(data_dir: &Path, store: &ExternalGamesStoreFile) -> Result<(), String> {
    let path = data_dir.join(STORE_FILE);
    let tmp = data_dir.join(format!("{STORE_FILE}.tmp"));
    let bytes = serde_json::to_vec_pretty(store).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalRunningGameDto {
    pub key: String,
    pub store: Store,
    pub store_id: String,
    pub title: String,
    pub source: DetectionSource,
    pub matched_process: Option<String>,
    pub game_id: Option<String>,
    pub alvanista_title: Option<String>,
    pub cover: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalInstalledGameDto {
    pub key: String,
    pub store: Store,
    pub store_id: String,
    pub title: String,
    pub install_dir: String,
    pub is_custom: bool,
    pub game_id: Option<String>,
    pub alvanista_title: Option<String>,
    pub cover: Option<String>,
    pub ignored: bool,
    pub auto_matched: bool,
    pub running: bool,
    pub launchable: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalScreenshotDto {
    pub path: String,
    pub file_name: String,
    pub game_key: String,
    pub game_title: String,
    pub source: ScreenshotSourceKind,
    pub captured_at_ms: i64,
    /// `detected` | `uploaded` | `unlinked` | `error`
    pub status: String,
    pub item_id: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalGamesStateDto {
    pub prefs: ExternalGamesPrefs,
    pub running: Option<ExternalRunningGameDto>,
    pub pending_title: Option<String>,
    pub games: Vec<ExternalInstalledGameDto>,
    pub recent_screenshots: Vec<ExternalScreenshotDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalCatalogHitDto {
    pub game_id: String,
    pub title: String,
    #[serde(default)]
    pub platforms: Vec<String>,
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default)]
    pub cover: Option<String>,
}

struct RuntimeData {
    store: ExternalGamesStoreFile,
    discovered: Vec<InstalledGame>,
    active: Option<RunningGame>,
    pending_title: Option<String>,
    recent_screenshots: Vec<ExternalScreenshotDto>,
    shutting_down: bool,
}

pub struct ExternalGamesState {
    data_dir: PathBuf,
    inner: Mutex<RuntimeData>,
    wake: Notify,
}

impl ExternalGamesState {
    pub fn new(data_dir: PathBuf) -> Self {
        let store = read_store_file(&data_dir);
        Self {
            data_dir,
            inner: Mutex::new(RuntimeData {
                store,
                discovered: Vec::new(),
                active: None,
                pending_title: None,
                recent_screenshots: Vec::new(),
                shutting_down: false,
            }),
            wake: Notify::new(),
        }
    }

    fn all_games_locked(data: &RuntimeData) -> Vec<InstalledGame> {
        let mut all = Vec::with_capacity(data.discovered.len() + data.store.custom_games.len());
        all.extend(
            data.store
                .custom_games
                .iter()
                .map(CustomExternalGame::to_installed),
        );
        all.extend(data.discovered.iter().cloned());
        all
    }

    fn ignored_keys_locked(data: &RuntimeData) -> HashSet<String> {
        data.store
            .links
            .iter()
            .filter(|(_, l)| l.ignored)
            .map(|(k, _)| k.clone())
            .collect()
    }

    fn snapshot_dto(&self) -> ExternalGamesStateDto {
        let data = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let active_key = data.active.as_ref().map(|a| a.key.as_str());

        let running = data.active.as_ref().map(|r| {
            let link = data.store.links.get(&r.key);
            ExternalRunningGameDto {
                key: r.key.clone(),
                store: r.store,
                store_id: r.store_id.clone(),
                title: r.title.clone(),
                source: r.source,
                matched_process: r.matched_process.clone(),
                game_id: link.and_then(|l| l.game_id.clone()),
                alvanista_title: link.and_then(|l| l.game_title.clone()),
                cover: link.and_then(|l| l.cover.clone()),
            }
        });

        let mut games: Vec<ExternalInstalledGameDto> = Self::all_games_locked(&data)
            .into_iter()
            .map(|g| {
                let link = data.store.links.get(&g.key);
                let is_running = active_key == Some(g.key.as_str());
                let launchable = is_game_launchable(&g);
                ExternalInstalledGameDto {
                    is_custom: g.store == Store::Custom,
                    install_dir: g.install_dir.to_string_lossy().into_owned(),
                    key: g.key,
                    store: g.store,
                    store_id: g.store_id,
                    title: g.title,
                    game_id: link.and_then(|l| l.game_id.clone()),
                    alvanista_title: link.and_then(|l| l.game_title.clone()),
                    cover: link.and_then(|l| l.cover.clone()),
                    ignored: link.is_some_and(|l| l.ignored),
                    auto_matched: link.is_some_and(|l| l.auto_matched),
                    running: is_running,
                    launchable,
                }
            })
            .collect();

        games.sort_by(|a, b| {
            b.running
                .cmp(&a.running)
                .then_with(|| a.ignored.cmp(&b.ignored))
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });

        ExternalGamesStateDto {
            prefs: data.store.prefs.clone(),
            running,
            pending_title: data.pending_title.clone(),
            games,
            recent_screenshots: data.recent_screenshots.clone(),
        }
    }

    fn record_screenshot_locked(data: &mut RuntimeData, dto: ExternalScreenshotDto) {
        if let Some(existing) = data
            .recent_screenshots
            .iter_mut()
            .find(|s| s.path == dto.path)
        {
            *existing = dto;
        } else {
            data.recent_screenshots.insert(0, dto);
            if data.recent_screenshots.len() > MAX_RECENT_SCREENSHOTS {
                data.recent_screenshots.truncate(MAX_RECENT_SCREENSHOTS);
            }
        }
    }

    fn persist_locked(&self, data: &RuntimeData) -> Result<(), String> {
        write_store_file(&self.data_dir, &data.store)
    }
}

enum LaunchTarget {
    Exe(PathBuf),
    Uri(String),
}

fn is_safe_epic_id(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 120
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn resolve_game_launch_target(g: &InstalledGame) -> Option<LaunchTarget> {
    match g.store {
        Store::Steam => {
            let id = g.store_id.trim();
            if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
                return Some(LaunchTarget::Uri(format!("steam://rungameid/{id}")));
            }
            g.launch_exes
                .iter()
                .find(|p| p.is_file())
                .cloned()
                .map(LaunchTarget::Exe)
        }
        Store::Xbox => {
            let helper_content = g.install_dir.join("Content").join("gamelaunchhelper.exe");
            if helper_content.is_file() {
                return Some(LaunchTarget::Exe(helper_content));
            }
            let helper_root = g.install_dir.join("gamelaunchhelper.exe");
            if helper_root.is_file() {
                return Some(LaunchTarget::Exe(helper_root));
            }
            g.launch_exes
                .iter()
                .find(|p| p.is_file())
                .cloned()
                .map(LaunchTarget::Exe)
        }
        Store::Epic => {
            if let Some(exe) = g.launch_exes.iter().find(|p| p.is_file()) {
                return Some(LaunchTarget::Exe(exe.clone()));
            }
            let id = g.store_id.trim();
            if is_safe_epic_id(id) {
                return Some(LaunchTarget::Uri(format!(
                    "com.epicgames.launcher://apps/{id}?action=launch&silent=true"
                )));
            }
            None
        }
        _ => g
            .launch_exes
            .iter()
            .find(|p| p.is_file())
            .cloned()
            .map(LaunchTarget::Exe),
    }
}

fn is_game_launchable(g: &InstalledGame) -> bool {
    resolve_game_launch_target(g).is_some()
}

fn spawn_launch_target(g: &InstalledGame, target: LaunchTarget) -> Result<(), String> {
    use std::process::{Command, Stdio};

    match target {
        LaunchTarget::Exe(exe) => {
            let cwd = exe
                .parent()
                .filter(|p| p.is_dir())
                .unwrap_or(&g.install_dir);
            let mut cmd = Command::new(&exe);
            if cwd.is_dir() {
                cmd.current_dir(cwd);
            }
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("falha ao abrir executável: {e}"))
        }
        LaunchTarget::Uri(uri) => {
            #[cfg(target_os = "windows")]
            let mut cmd = {
                let mut c = Command::new("explorer.exe");
                c.arg(&uri);
                c
            };
            #[cfg(target_os = "macos")]
            let mut cmd = {
                let mut c = Command::new("open");
                c.arg(&uri);
                c
            };
            #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
            let mut cmd = {
                let mut c = Command::new("xdg-open");
                c.arg(&uri);
                c
            };
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("falha ao abrir protocolo da loja: {e}"))
        }
    }
}

pub(crate) fn installed_pc_games_for_sync(
    app: &AppHandle,
) -> Vec<crate::sync::device::InstalledDeviceGameItem> {
    let Some(st) = app.try_state::<Arc<ExternalGamesState>>() else {
        return Vec::new();
    };
    let data = st.inner.lock().unwrap_or_else(|p| p.into_inner());
    ExternalGamesState::all_games_locked(&data)
        .into_iter()
        .filter_map(|g| {
            let link = data.store.links.get(&g.key);
            if link.is_some_and(|l| l.ignored) {
                return None;
            }
            let title = link
                .and_then(|l| l.game_title.clone())
                .filter(|t| !t.trim().is_empty())
                .unwrap_or(g.title);
            let clean_title = crate::sync::device::clean_game_title(&title);
            if clean_title.is_empty() {
                return None;
            }
            let store_id = if matches!(g.store, Store::Local | Store::Custom) {
                None
            } else {
                let cleaned = crate::sync::device::clean_text(&g.store_id);
                (!cleaned.is_empty()).then_some(cleaned)
            };
            let game_id = link
                .and_then(|l| l.game_id.clone())
                .filter(|id| is_valid_uuid(id))
                .map(|id| id.to_ascii_lowercase());
            let cover_url = link
                .and_then(|l| l.cover.as_deref())
                .and_then(net::http::https_url);
            Some(crate::sync::device::InstalledDeviceGameItem {
                title: clean_title,
                platform: "pc".to_owned(),
                source: Some(g.store.as_str().to_owned()),
                store_id,
                game_id,
                cover_url,
            })
        })
        .collect()
}

/// Tenta vincular automaticamente em segundo plano os jogos de PC instalados
/// que ainda não foram verificados no catálogo do Alvanista, para que capas e
/// metadados já apareçam na Biblioteca e no `/sync` antes da primeira partida.
async fn auto_link_unlinked_games(app: &AppHandle, st: &Arc<ExternalGamesState>) {
    let (enabled, auto_link) = {
        let data = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        (data.store.prefs.enabled, data.store.prefs.auto_link_catalog)
    };
    if !enabled || !auto_link {
        return;
    }
    let Some(alva) = app.try_state::<Alvanista>() else {
        return;
    };
    if !alva.has_session().await {
        return;
    }
    let candidates: Vec<InstalledGame> = {
        let data = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        if !data.store.prefs.enabled || !data.store.prefs.auto_link_catalog {
            return;
        }
        ExternalGamesState::all_games_locked(&data)
            .into_iter()
            .filter(|g| {
                let link = data.store.links.get(&g.key);
                !link.is_some_and(|l| l.ignored || l.game_id.is_some() || l.auto_checked)
            })
            .take(40)
            .collect()
    };
    if candidates.is_empty() {
        return;
    }

    let mut changed = false;
    for g in candidates {
        {
            let data = st.inner.lock().unwrap_or_else(|p| p.into_inner());
            if data.shutting_down
                || !data.store.prefs.enabled
                || !data.store.prefs.auto_link_catalog
            {
                return;
            }
        }
        if let Some(hit) = resolve_partner_by_store(&alva, g.store, &g.store_id).await {
            let gid = hit.game_id.to_ascii_lowercase();
            let mut data = st.inner.lock().unwrap_or_else(|p| p.into_inner());
            let entry = data.store.links.entry(g.key.clone()).or_default();
            if entry.game_id.is_none() && !entry.ignored {
                entry.game_id = Some(gid);
                entry.game_title = Some(hit.title);
                entry.cover = hit.cover.as_deref().and_then(net::http::https_url);
                entry.auto_matched = true;
                entry.auto_checked = true;
                changed = true;
            }
        } else if let Ok(hits) = search_partner_catalog(&alva, &g.title, 5).await {
            let mut data = st.inner.lock().unwrap_or_else(|p| p.into_inner());
            let entry = data.store.links.entry(g.key.clone()).or_default();
            if entry.game_id.is_none() && !entry.ignored {
                entry.auto_checked = true;
                if let Some(hit) = pick_exact_catalog_match(&g.title, &hits) {
                    entry.game_id = Some(hit.game_id.to_ascii_lowercase());
                    entry.game_title = Some(hit.title.clone());
                    entry.cover = hit.cover.clone();
                    entry.auto_matched = true;
                }
                changed = true;
            }
        }
        tokio::time::sleep(Duration::from_millis(120)).await;
    }

    if changed {
        {
            let data = st.inner.lock().unwrap_or_else(|p| p.into_inner());
            let _ = st.persist_locked(&data);
        }
        emit_changed(app);
        crate::sync::engine::after_installed_games_changed(app);
    }
}

fn emit_changed(app: &AppHandle) {
    if let Some(st) = app.try_state::<Arc<ExternalGamesState>>() {
        let _ = app.emit(EXTERNAL_GAMES_EVENT, st.snapshot_dto());
    }
}

fn is_emulator_running(app: &AppHandle) -> bool {
    let Some(st) = app.try_state::<AppState>() else {
        return false;
    };
    st.session.loaded_core().is_some() || st.loading_game.load(std::sync::atomic::Ordering::Relaxed)
}

#[derive(Deserialize)]
struct CatalogSearchHitWire {
    #[serde(alias = "gameId", alias = "id", alias = "uuid")]
    game_id: String,
    title: String,
    #[serde(default)]
    platforms: Vec<String>,
    #[serde(default, alias = "releaseDate")]
    release_date: Option<String>,
    #[serde(default, alias = "cover_url", alias = "coverUrl")]
    cover: Option<String>,
}

impl From<CatalogSearchHitWire> for ExternalCatalogHitDto {
    fn from(w: CatalogSearchHitWire) -> Self {
        Self {
            game_id: w.game_id,
            title: w.title,
            platforms: w.platforms,
            release_date: w.release_date,
            cover: w.cover.as_deref().and_then(net::http::https_url),
        }
    }
}

#[derive(Deserialize)]
struct CatalogSearchRespWire {
    #[serde(default)]
    games: Vec<CatalogSearchHitWire>,
}

#[derive(Deserialize)]
struct ResolveStoreRespWire {
    game_id: String,
    title: String,
    #[serde(default)]
    cover: Option<String>,
}

/// Consulta `GET /api/partner/v1/games/resolve-store?store=<steam|gog|epic>&store_id=<id>`.
/// Devolve `Ok(Some(...))` quando o servidor resolve o ID exato da loja e
/// `Ok(None)` quando o jogo não está vinculado ou o servidor ainda não expõe
/// a rota (caso em que o chamador cai para a busca conservadora por título).
async fn resolve_partner_by_store(
    alva: &Alvanista,
    store: Store,
    store_id: &str,
) -> Option<ResolveStoreRespWire> {
    if matches!(store, Store::Custom | Store::Local) || store_id.trim().is_empty() {
        return None;
    }
    if !alva.has_session().await {
        return None;
    }
    let path = {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        ser.append_pair("store", store.as_str());
        ser.append_pair("store_id", store_id.trim());
        format!("/api/partner/v1/games/resolve-store?{}", ser.finish())
    };
    let Ok((status, val)) = alva.partner_json(reqwest::Method::GET, &path, None).await else {
        return None;
    };
    if !(200..300).contains(&status) {
        return None;
    }
    serde_json::from_value::<ResolveStoreRespWire>(val)
        .ok()
        .filter(|r| is_valid_uuid(&r.game_id))
}

async fn search_partner_catalog_with_platform(
    alva: &Alvanista,
    trimmed: &str,
    platform: Option<&str>,
    limit: usize,
) -> Result<Vec<ExternalCatalogHitDto>, String> {
    let path = {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        ser.append_pair("q", trimmed);
        if let Some(plat) = platform {
            ser.append_pair("platform", plat);
        }
        ser.append_pair("limit", &limit.clamp(1, 20).to_string());
        format!("/api/partner/v1/games/search?{}", ser.finish())
    };

    let (status, val) = alva
        .partner_json(reqwest::Method::GET, &path, None)
        .await
        .map_err(|e| e.to_string())?;
    if !(200..300).contains(&status) {
        return Err(format!("catalog_status_{status}"));
    }
    let parsed: CatalogSearchRespWire = serde_json::from_value(val).map_err(|e| e.to_string())?;
    Ok(parsed
        .games
        .into_iter()
        .map(ExternalCatalogHitDto::from)
        .collect())
}

async fn search_partner_catalog(
    alva: &Alvanista,
    query: &str,
    limit: usize,
) -> Result<Vec<ExternalCatalogHitDto>, String> {
    let trimmed: String = query.trim().chars().take(100).collect();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if !alva.has_session().await {
        return Err("no_account".into());
    }
    // No catálogo do GameKave/Alvanista o slug de Windows é `pc-microsoft-windows`
    // (não `pc`). Caso um jogo clássico de PC esteja cadastrado apenas em `dos`,
    // `linux` ou `mac`, faz fallback sem filtro de plataforma.
    let pc_hits =
        search_partner_catalog_with_platform(alva, &trimmed, Some("pc-microsoft-windows"), limit)
            .await?;
    if !pc_hits.is_empty() {
        return Ok(pc_hits);
    }
    search_partner_catalog_with_platform(alva, &trimmed, None, limit).await
}

/// Seleciona correspondência automática por título normalizado idêntico.
/// Quando o catálogo tem mais de uma entrada com o mesmo título exato
/// (ex.: jogo clássico + remaster no IGDB), prioriza o melhor ranqueado pelo
/// GameKave que possua capa (ou o primeiro da lista), mantendo a possibilidade
/// de troca manual na tela de configurações.
fn pick_exact_catalog_match<'a>(
    local_title: &str,
    hits: &'a [ExternalCatalogHitDto],
) -> Option<&'a ExternalCatalogHitDto> {
    let needle = normalize_title_for_match(local_title);
    if needle.is_empty() {
        return None;
    }
    let exact: Vec<&'a ExternalCatalogHitDto> = hits
        .iter()
        .filter(|h| is_valid_uuid(&h.game_id) && normalize_title_for_match(&h.title) == needle)
        .collect();
    exact
        .iter()
        .copied()
        .find(|h| h.cover.is_some())
        .or_else(|| exact.first().copied())
}

async fn resolve_link_for_running(
    app: &AppHandle,
    st: &Arc<ExternalGamesState>,
    game: &RunningGame,
) -> (Option<String>, String) {
    let (existing, auto_link) = {
        let data = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        (
            data.store.links.get(&game.key).cloned(),
            data.store.prefs.auto_link_catalog,
        )
    };
    if let Some(link) = existing {
        if let Some(gid) = link.game_id.filter(|id| is_valid_uuid(id)) {
            let title = link.game_title.unwrap_or_else(|| game.title.clone());
            return (Some(gid.to_ascii_lowercase()), title);
        }
    }
    if !auto_link {
        return (None, game.title.clone());
    }

    // Sem vínculo salvo:
    // 1. Tenta resolução direta pelo ID da loja (Steam/GOG/Epic) no Partner API.
    // 2. Se indisponível ou não encontrado, tenta correspondência exata por título.
    if let Some(alva) = app.try_state::<Alvanista>() {
        if let Some(hit) = resolve_partner_by_store(&alva, game.store, &game.store_id).await {
            let gid = hit.game_id.to_ascii_lowercase();
            {
                let mut data = st.inner.lock().unwrap_or_else(|p| p.into_inner());
                let entry = data.store.links.entry(game.key.clone()).or_default();
                if entry.game_id.is_none() {
                    entry.game_id = Some(gid.clone());
                    entry.game_title = Some(hit.title.clone());
                    entry.cover = hit.cover.clone();
                    entry.auto_matched = true;
                    let _ = st.persist_locked(&data);
                }
            }
            return (Some(gid), hit.title);
        }

        match search_partner_catalog(&alva, &game.title, 5).await {
            Ok(hits) => {
                if let Some(hit) = pick_exact_catalog_match(&game.title, &hits) {
                    let gid = hit.game_id.to_ascii_lowercase();
                    {
                        let mut data = st.inner.lock().unwrap_or_else(|p| p.into_inner());
                        let entry = data.store.links.entry(game.key.clone()).or_default();
                        if entry.game_id.is_none() {
                            entry.game_id = Some(gid.clone());
                            entry.game_title = Some(hit.title.clone());
                            entry.cover = hit.cover.clone();
                            entry.auto_matched = true;
                            let _ = st.persist_locked(&data);
                        }
                    }
                    return (Some(gid), hit.title.clone());
                }
                log::info!(
                    "external-games: sem correspondencia exata automatica para '{}' ({} candidato(s))",
                    game.title,
                    hits.len()
                );
            }
            Err(err) => {
                log::warn!(
                    "external-games: falha ao buscar '{}' no catalogo Alvanista: {err}",
                    game.title
                );
            }
        }
    }

    (None, game.title.clone())
}

async fn handle_game_started(
    app: &AppHandle,
    st: &Arc<ExternalGamesState>,
    game: RunningGame,
    started_at: Instant,
) {
    let store_slug = game.store.as_str();
    let (game_id, title) = resolve_link_for_running(app, st, &game).await;
    let (auto_checkin, share_presence) = {
        let mut data = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        data.active = Some(game.clone());
        data.pending_title = None;
        (
            data.store.prefs.auto_checkin,
            data.store.prefs.share_presence,
        )
    };

    log::info!(
        "external-games: iniciado '{}' ({}, fonte={:?}, game_id={:?})",
        game.title,
        game.key,
        game.source,
        game_id
    );

    if share_presence {
        crate::presence::on_external_game_changed(
            app,
            Some(PresenceGame {
                rom_id: None,
                game_id: game_id.clone(),
                game_title: Some(title.clone()),
                platform: Some("PC".to_owned()),
            }),
        );
    } else {
        crate::presence::on_external_game_changed(app, None);
    }
    crate::gamelog::on_external_game_started(
        app,
        &game.key,
        Some(store_slug),
        game_id,
        Some(title),
        Some(started_at),
        auto_checkin,
    );
    emit_changed(app);
}

async fn handle_game_ended(
    app: &AppHandle,
    st: &Arc<ExternalGamesState>,
    game: RunningGame,
    ended_at: Option<Instant>,
) {
    {
        let mut data = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        if data.active.as_ref().map(|a| a.key.as_str()) == Some(game.key.as_str()) {
            data.active = None;
        }
    }
    log::info!("external-games: encerrado '{}' ({})", game.title, game.key);

    crate::presence::on_external_game_changed(app, None);
    crate::gamelog::on_external_game_ended(app, &game.key, ended_at).await;
    emit_changed(app);
}

async fn handle_detected_screenshot(
    app: &AppHandle,
    st: &Arc<ExternalGamesState>,
    game: &RunningGame,
    shot: DetectedScreenshot,
) {
    let (auto_upload, game_id, display_title) = {
        let d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        let link = d.store.links.get(&game.key);
        let gid = link
            .and_then(|l| l.game_id.clone())
            .filter(|id| is_valid_uuid(id));
        let title = link
            .and_then(|l| l.game_title.clone())
            .unwrap_or_else(|| game.title.clone());
        (d.store.prefs.auto_upload_screenshots, gid, title)
    };

    let path_str = shot.path.to_string_lossy().into_owned();
    let mut dto = ExternalScreenshotDto {
        path: path_str,
        file_name: shot.file_name.clone(),
        game_key: game.key.clone(),
        game_title: display_title,
        source: shot.source,
        captured_at_ms: shot.modified_ms,
        status: if game_id.is_some() {
            "detected".to_owned()
        } else {
            "unlinked".to_owned()
        },
        item_id: None,
        error: None,
    };

    if auto_upload {
        if let Some(gid) = game_id.as_deref() {
            match crate::gamelog::upload_external_screenshot(app, gid, &shot.path, shot.modified_ms)
                .await
            {
                Ok(item_id) => {
                    dto.status = "uploaded".to_owned();
                    dto.item_id = item_id;
                    log::info!(
                        "external-games: screenshot '{}' enviada ao Meu Log ({:?})",
                        shot.file_name,
                        shot.source
                    );
                }
                Err(err) => {
                    dto.status = "error".to_owned();
                    dto.error = Some(err.clone());
                    log::debug!(
                        "external-games: falha ao enviar screenshot '{}': {err}",
                        shot.file_name
                    );
                }
            }
        }
    }

    {
        let mut d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        ExternalGamesState::record_screenshot_locked(&mut d, dto);
    }
    emit_changed(app);
}

async fn refresh_installed_list(st: &Arc<ExternalGamesState>) {
    let extra_dirs: Vec<PathBuf> = {
        let data = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        data.store
            .prefs
            .extra_game_dirs
            .iter()
            .map(PathBuf::from)
            .collect()
    };
    let found = tokio::task::spawn_blocking(move || {
        detect_installed(&Sources::discover_with_extra_dirs(&extra_dirs))
    })
    .await
    .unwrap_or_default();
    let count = found.len();
    {
        let mut data = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        data.discovered = found;
    }
    log::debug!("external-games: {count} jogos de PC encontrados");
}

pub fn init(app: &AppHandle, data_dir: PathBuf) {
    let st = Arc::new(ExternalGamesState::new(data_dir));
    app.manage(st.clone());

    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        refresh_installed_list(&st).await;
        emit_changed(&handle);
        crate::sync::engine::after_installed_games_changed(&handle);
        {
            let bg_handle = handle.clone();
            let bg_st = st.clone();
            tauri::async_runtime::spawn(async move {
                auto_link_unlinked_games(&bg_handle, &bg_st).await;
            });
        }

        let mut last_rescan = Instant::now();
        let initial_min_stable = {
            let d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
            Duration::from_secs(d.store.prefs.min_stable_secs)
        };
        let mut tracker = StabilityTracker::new(initial_min_stable, EXIT_GRACE);
        let mut shot_watcher = ScreenshotWatcher::new(SCREENSHOT_STABLE_AFTER);
        let probe = Arc::new(Mutex::new(SysinfoProcessProbe::new()));

        loop {
            let notified = st.wake.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();

            let (
                enabled,
                min_stable,
                watch_screenshots,
                extra_shot_dirs,
                shutting_down,
                installed,
                ignored,
            ) = {
                let d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
                (
                    d.store.prefs.enabled,
                    Duration::from_secs(d.store.prefs.min_stable_secs),
                    d.store.prefs.watch_screenshots,
                    d.store
                        .prefs
                        .extra_screenshot_dirs
                        .iter()
                        .map(PathBuf::from)
                        .collect::<Vec<_>>(),
                    d.shutting_down,
                    ExternalGamesState::all_games_locked(&d),
                    ExternalGamesState::ignored_keys_locked(&d),
                )
            };
            if shutting_down {
                shot_watcher.clear();
                if let Some(DetectorEvent::GameEnded { game, ended_at, .. }) = tracker.clear() {
                    handle_game_ended(&handle, &st, game, Some(ended_at)).await;
                }
                break;
            }
            tracker.set_min_stable(min_stable);

            if !enabled || is_emulator_running(&handle) {
                shot_watcher.clear();
                if let Some(DetectorEvent::GameEnded { game, ended_at, .. }) = tracker.clear() {
                    handle_game_ended(&handle, &st, game, Some(ended_at)).await;
                } else {
                    let changed = {
                        let mut d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
                        d.pending_title.take().is_some()
                    };
                    if changed {
                        emit_changed(&handle);
                    }
                }
                tokio::select! {
                    () = tokio::time::sleep(POLL_INTERVAL) => {}
                    () = &mut notified => {}
                }
                continue;
            }

            if last_rescan.elapsed() >= RESCAN_INTERVAL {
                refresh_installed_list(&st).await;
                last_rescan = Instant::now();
                let bg_handle = handle.clone();
                let bg_st = st.clone();
                tauri::async_runtime::spawn(async move {
                    auto_link_unlinked_games(&bg_handle, &bg_st).await;
                });
            }

            let probe_bg = probe.clone();
            let observed = tokio::task::spawn_blocking(move || {
                let steam_running = steam_running_app_id();
                let procs = probe_bg
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .snapshot();
                find_running_game(&installed, &procs, steam_running, &ignored)
            })
            .await
            .ok()
            .flatten();

            let events = tracker.observe(observed, Instant::now());
            let new_pending = tracker.pending().map(|g| g.title.clone());
            let pending_changed = {
                let mut d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
                if d.pending_title != new_pending {
                    d.pending_title = new_pending;
                    true
                } else {
                    false
                }
            };

            for ev in events {
                match ev {
                    DetectorEvent::GameStarted { game, started_at } => {
                        shot_watcher.start_session(SystemTime::now());
                        handle_game_started(&handle, &st, game, started_at).await;
                    }
                    DetectorEvent::GameEnded { game, ended_at, .. } => {
                        shot_watcher.clear();
                        handle_game_ended(&handle, &st, game, Some(ended_at)).await;
                    }
                }
            }

            if watch_screenshots {
                if let Some(active_game) = tracker.active().cloned() {
                    let game_for_dirs = active_game.clone();
                    let extra = extra_shot_dirs.clone();
                    let roots = tokio::task::spawn_blocking(move || {
                        discover_screenshot_dirs_for_host(&game_for_dirs, &extra)
                    })
                    .await
                    .unwrap_or_default();
                    let new_shots = shot_watcher.poll(&roots, Instant::now());
                    for shot in new_shots {
                        handle_detected_screenshot(&handle, &st, &active_game, shot).await;
                    }
                }
            }

            if pending_changed {
                emit_changed(&handle);
            }

            tokio::select! {
                () = tokio::time::sleep(POLL_INTERVAL) => {}
                () = &mut notified => {}
            }
        }
    });
}

pub async fn on_app_exit(app: &AppHandle) {
    let Some(st) = app.try_state::<Arc<ExternalGamesState>>() else {
        return;
    };
    let active = {
        let mut d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        d.shutting_down = true;
        d.active.take()
    };
    st.wake.notify_waiters();
    if let Some(game) = active {
        crate::presence::on_external_game_changed(app, None);
        crate::gamelog::on_external_game_ended(app, &game.key, None).await;
    }
}

// --- Comandos Tauri --------------------------------------------------------

#[tauri::command]
pub fn external_games_state(app: AppHandle) -> Result<ExternalGamesStateDto, AppError> {
    let st = app
        .try_state::<Arc<ExternalGamesState>>()
        .ok_or_else(|| AppError::from("detector de jogos de PC indisponível"))?;
    Ok(st.snapshot_dto())
}

#[tauri::command]
pub fn external_games_set_prefs(
    app: AppHandle,
    enabled: bool,
    auto_checkin: bool,
    min_stable_secs: u64,
    show_in_library: Option<bool>,
    share_presence: Option<bool>,
    auto_link_catalog: Option<bool>,
) -> Result<ExternalGamesStateDto, AppError> {
    let st = app
        .try_state::<Arc<ExternalGamesState>>()
        .ok_or_else(|| AppError::from("detector de jogos de PC indisponível"))?
        .inner()
        .clone();
    let (was_share_presence, now_share_presence, active_presence, trigger_auto_link) = {
        let mut d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        let prev_share = d.store.prefs.enabled && d.store.prefs.share_presence;
        let prev_auto_link = d.store.prefs.enabled && d.store.prefs.auto_link_catalog;
        d.store.prefs.enabled = enabled;
        if let Some(show) = show_in_library {
            d.store.prefs.show_in_library = show;
        }
        if let Some(share) = share_presence {
            d.store.prefs.share_presence = share;
        }
        if let Some(auto_link) = auto_link_catalog {
            d.store.prefs.auto_link_catalog = auto_link;
        }
        d.store.prefs.auto_checkin = auto_checkin;
        d.store.prefs.min_stable_secs = clamp_min_stable(min_stable_secs);
        st.persist_locked(&d).map_err(AppError::from)?;

        let next_share = d.store.prefs.enabled && d.store.prefs.share_presence;
        let next_auto_link = d.store.prefs.enabled && d.store.prefs.auto_link_catalog;
        let pg = d.active.as_ref().map(|r| {
            let link = d.store.links.get(&r.key);
            let gid = link
                .and_then(|l| l.game_id.clone())
                .filter(|id| is_valid_uuid(id))
                .map(|id| id.to_ascii_lowercase());
            let title = link
                .and_then(|l| l.game_title.clone())
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| r.title.clone());
            PresenceGame {
                rom_id: None,
                game_id: gid,
                game_title: Some(title),
                platform: Some("PC".to_owned()),
            }
        });
        (
            prev_share,
            next_share,
            pg,
            next_auto_link && !prev_auto_link,
        )
    };
    if !now_share_presence && was_share_presence {
        crate::presence::on_external_game_changed(&app, None);
    } else if now_share_presence && !was_share_presence {
        if let Some(pg) = active_presence {
            crate::presence::on_external_game_changed(&app, Some(pg));
        }
    }
    if trigger_auto_link {
        let bg_app = app.clone();
        let bg_st = st.clone();
        tauri::async_runtime::spawn(async move {
            auto_link_unlinked_games(&bg_app, &bg_st).await;
        });
    }
    st.wake.notify_waiters();
    let dto = st.snapshot_dto();
    let _ = app.emit(EXTERNAL_GAMES_EVENT, &dto);
    Ok(dto)
}

#[tauri::command]
pub fn external_games_launch(app: AppHandle, key: String) -> Result<(), AppError> {
    let st = app
        .try_state::<Arc<ExternalGamesState>>()
        .ok_or_else(|| AppError::from("detector de jogos de PC indisponível"))?;
    let game = {
        let d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        ExternalGamesState::all_games_locked(&d)
            .into_iter()
            .find(|g| g.key == key)
    }
    .ok_or_else(|| AppError::from("jogo de PC não encontrado"))?;
    let target = resolve_game_launch_target(&game)
        .ok_or_else(|| AppError::from("executável ou atalho da loja não encontrado"))?;
    spawn_launch_target(&game, target).map_err(AppError::from)
}

#[tauri::command]
pub async fn external_games_rescan(app: AppHandle) -> Result<ExternalGamesStateDto, AppError> {
    let st = app
        .try_state::<Arc<ExternalGamesState>>()
        .ok_or_else(|| AppError::from("detector de jogos de PC indisponível"))?
        .inner()
        .clone();
    refresh_installed_list(&st).await;
    st.wake.notify_waiters();
    let dto = st.snapshot_dto();
    let _ = app.emit(EXTERNAL_GAMES_EVENT, &dto);
    crate::sync::engine::after_installed_games_changed(&app);
    let bg_app = app.clone();
    let bg_st = st.clone();
    tauri::async_runtime::spawn(async move {
        auto_link_unlinked_games(&bg_app, &bg_st).await;
    });
    Ok(dto)
}

#[tauri::command]
pub async fn external_games_add_game_dir(
    app: AppHandle,
    dir_path: String,
) -> Result<ExternalGamesStateDto, AppError> {
    let trimmed = dir_path.trim();
    if trimmed.is_empty() || !Path::new(trimmed).is_dir() {
        return Err(AppError::from("pasta de jogos não encontrada"));
    }
    let st = app
        .try_state::<Arc<ExternalGamesState>>()
        .ok_or_else(|| AppError::from("detector de jogos de PC indisponível"))?
        .inner()
        .clone();
    {
        let mut d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        if !d
            .store
            .prefs
            .extra_game_dirs
            .iter()
            .any(|p| p.eq_ignore_ascii_case(trimmed))
        {
            d.store.prefs.extra_game_dirs.push(trimmed.to_owned());
            st.persist_locked(&d).map_err(AppError::from)?;
        }
    }
    refresh_installed_list(&st).await;
    st.wake.notify_waiters();
    let dto = st.snapshot_dto();
    let _ = app.emit(EXTERNAL_GAMES_EVENT, &dto);
    crate::sync::engine::after_installed_games_changed(&app);
    let bg_app = app.clone();
    let bg_st = st.clone();
    tauri::async_runtime::spawn(async move {
        auto_link_unlinked_games(&bg_app, &bg_st).await;
    });
    Ok(dto)
}

#[tauri::command]
pub async fn external_games_remove_game_dir(
    app: AppHandle,
    dir_path: String,
) -> Result<ExternalGamesStateDto, AppError> {
    let st = app
        .try_state::<Arc<ExternalGamesState>>()
        .ok_or_else(|| AppError::from("detector de jogos de PC indisponível"))?
        .inner()
        .clone();
    {
        let mut d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        d.store
            .prefs
            .extra_game_dirs
            .retain(|p| !p.eq_ignore_ascii_case(dir_path.trim()));
        st.persist_locked(&d).map_err(AppError::from)?;
    }
    refresh_installed_list(&st).await;
    st.wake.notify_waiters();
    let dto = st.snapshot_dto();
    let _ = app.emit(EXTERNAL_GAMES_EVENT, &dto);
    crate::sync::engine::after_installed_games_changed(&app);
    Ok(dto)
}

#[tauri::command]
pub fn external_games_add_custom(
    app: AppHandle,
    exe_path: String,
    title: Option<String>,
) -> Result<ExternalGamesStateDto, AppError> {
    let trimmed = exe_path.trim();
    if trimmed.is_empty() {
        return Err(AppError::from("caminho do executável inválido"));
    }
    let path = Path::new(trimmed);
    if !path.is_file() {
        return Err(AppError::from("executável não encontrado no disco"));
    }
    let game = custom_game_from_exe(path, title.as_deref());
    let st = app
        .try_state::<Arc<ExternalGamesState>>()
        .ok_or_else(|| AppError::from("detector de jogos de PC indisponível"))?;
    {
        let mut d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(existing) = d.store.custom_games.iter_mut().find(|c| c.key == game.key) {
            existing.title = game.title;
            existing.exe_path = trimmed.to_owned();
        } else {
            d.store.custom_games.push(CustomExternalGame {
                key: game.key,
                title: game.title,
                exe_path: trimmed.to_owned(),
            });
        }
        st.persist_locked(&d).map_err(AppError::from)?;
    }
    st.wake.notify_waiters();
    let dto = st.snapshot_dto();
    let _ = app.emit(EXTERNAL_GAMES_EVENT, &dto);
    crate::sync::engine::after_installed_games_changed(&app);
    let bg_app = app.clone();
    let bg_st = st.inner().clone();
    tauri::async_runtime::spawn(async move {
        auto_link_unlinked_games(&bg_app, &bg_st).await;
    });
    Ok(dto)
}

#[tauri::command]
pub fn external_games_remove_custom(
    app: AppHandle,
    key: String,
) -> Result<ExternalGamesStateDto, AppError> {
    let st = app
        .try_state::<Arc<ExternalGamesState>>()
        .ok_or_else(|| AppError::from("detector de jogos de PC indisponível"))?;
    {
        let mut d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        d.store.custom_games.retain(|c| c.key != key);
        d.store.links.remove(&key);
        st.persist_locked(&d).map_err(AppError::from)?;
    }
    st.wake.notify_waiters();
    let dto = st.snapshot_dto();
    let _ = app.emit(EXTERNAL_GAMES_EVENT, &dto);
    crate::sync::engine::after_installed_games_changed(&app);
    Ok(dto)
}

#[tauri::command]
pub fn external_games_set_link(
    app: AppHandle,
    key: String,
    game_id: Option<String>,
    game_title: Option<String>,
    cover: Option<String>,
) -> Result<ExternalGamesStateDto, AppError> {
    let clean_id = match game_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            if !is_valid_uuid(raw) {
                return Err(AppError::from("game_id inválido"));
            }
            Some(raw.to_ascii_lowercase())
        }
        None => None,
    };

    let st = app
        .try_state::<Arc<ExternalGamesState>>()
        .ok_or_else(|| AppError::from("detector de jogos de PC indisponível"))?;

    let active_match = {
        let mut d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        let entry = d.store.links.entry(key.clone()).or_default();
        entry.game_id = clean_id.clone();
        entry.game_title = game_title
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty());
        entry.cover = cover.filter(|c| !c.trim().is_empty());
        entry.auto_matched = false;
        let resolved_title = entry.game_title.clone();
        let auto_checkin = d.store.prefs.auto_checkin;
        let share_presence = d.store.prefs.enabled && d.store.prefs.share_presence;
        st.persist_locked(&d).map_err(AppError::from)?;

        d.active.as_ref().filter(|a| a.key == key).map(|a| {
            (
                a.title.clone(),
                resolved_title,
                auto_checkin,
                share_presence,
                a.store.as_str(),
            )
        })
    };

    if let Some((local_title, resolved_title, auto_checkin, share_presence, store_slug)) =
        active_match
    {
        let title = resolved_title.unwrap_or(local_title);
        if share_presence {
            crate::presence::on_external_game_changed(
                &app,
                Some(PresenceGame {
                    rom_id: None,
                    game_id: clean_id.clone(),
                    game_title: Some(title.clone()),
                    platform: Some("PC".to_owned()),
                }),
            );
        }
        crate::gamelog::on_external_game_started(
            &app,
            &key,
            Some(store_slug),
            clean_id,
            Some(title),
            None,
            auto_checkin,
        );
    }

    let dto = st.snapshot_dto();
    let _ = app.emit(EXTERNAL_GAMES_EVENT, &dto);
    crate::sync::engine::after_installed_games_changed(&app);
    Ok(dto)
}

#[tauri::command]
pub async fn external_games_set_ignored(
    app: AppHandle,
    key: String,
    ignored: bool,
) -> Result<ExternalGamesStateDto, AppError> {
    let st = app
        .try_state::<Arc<ExternalGamesState>>()
        .ok_or_else(|| AppError::from("detector de jogos de PC indisponível"))?
        .inner()
        .clone();

    let ended_active = {
        let mut d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        let entry = d.store.links.entry(key.clone()).or_default();
        entry.ignored = ignored;
        st.persist_locked(&d).map_err(AppError::from)?;
        if ignored && d.active.as_ref().map(|a| a.key.as_str()) == Some(key.as_str()) {
            d.active.take()
        } else {
            None
        }
    };

    if let Some(game) = ended_active {
        handle_game_ended(&app, &st, game, None).await;
    }

    st.wake.notify_waiters();
    let dto = st.snapshot_dto();
    let _ = app.emit(EXTERNAL_GAMES_EVENT, &dto);
    crate::sync::engine::after_installed_games_changed(&app);
    Ok(dto)
}

#[tauri::command]
pub fn external_games_set_screenshot_prefs(
    app: AppHandle,
    watch_screenshots: bool,
    auto_upload_screenshots: bool,
) -> Result<ExternalGamesStateDto, AppError> {
    let st = app
        .try_state::<Arc<ExternalGamesState>>()
        .ok_or_else(|| AppError::from("detector de jogos de PC indisponível"))?;
    {
        let mut d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        d.store.prefs.watch_screenshots = watch_screenshots;
        d.store.prefs.auto_upload_screenshots = auto_upload_screenshots;
        st.persist_locked(&d).map_err(AppError::from)?;
    }
    st.wake.notify_waiters();
    let dto = st.snapshot_dto();
    let _ = app.emit(EXTERNAL_GAMES_EVENT, &dto);
    Ok(dto)
}

#[tauri::command]
pub fn external_games_add_screenshot_dir(
    app: AppHandle,
    dir_path: String,
) -> Result<ExternalGamesStateDto, AppError> {
    let trimmed = dir_path.trim();
    if trimmed.is_empty() || !Path::new(trimmed).is_dir() {
        return Err(AppError::from("pasta de screenshots não encontrada"));
    }
    let st = app
        .try_state::<Arc<ExternalGamesState>>()
        .ok_or_else(|| AppError::from("detector de jogos de PC indisponível"))?;
    {
        let mut d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        if !d
            .store
            .prefs
            .extra_screenshot_dirs
            .iter()
            .any(|p| p.eq_ignore_ascii_case(trimmed))
        {
            d.store.prefs.extra_screenshot_dirs.push(trimmed.to_owned());
            st.persist_locked(&d).map_err(AppError::from)?;
        }
    }
    st.wake.notify_waiters();
    let dto = st.snapshot_dto();
    let _ = app.emit(EXTERNAL_GAMES_EVENT, &dto);
    Ok(dto)
}

#[tauri::command]
pub fn external_games_remove_screenshot_dir(
    app: AppHandle,
    dir_path: String,
) -> Result<ExternalGamesStateDto, AppError> {
    let st = app
        .try_state::<Arc<ExternalGamesState>>()
        .ok_or_else(|| AppError::from("detector de jogos de PC indisponível"))?;
    {
        let mut d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        d.store
            .prefs
            .extra_screenshot_dirs
            .retain(|p| !p.eq_ignore_ascii_case(dir_path.trim()));
        st.persist_locked(&d).map_err(AppError::from)?;
    }
    st.wake.notify_waiters();
    let dto = st.snapshot_dto();
    let _ = app.emit(EXTERNAL_GAMES_EVENT, &dto);
    Ok(dto)
}

#[tauri::command]
pub async fn external_games_upload_screenshot(
    app: AppHandle,
    path: String,
) -> Result<ExternalGamesStateDto, AppError> {
    let st = app
        .try_state::<Arc<ExternalGamesState>>()
        .ok_or_else(|| AppError::from("detector de jogos de PC indisponível"))?
        .inner()
        .clone();

    let (shot_meta, game_id) = {
        let d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        let shot = d
            .recent_screenshots
            .iter()
            .find(|s| s.path == path)
            .cloned()
            .ok_or_else(|| AppError::from("screenshot não encontrada na fila recente"))?;
        let gid = d
            .store
            .links
            .get(&shot.game_key)
            .and_then(|l| l.game_id.clone())
            .filter(|id| is_valid_uuid(id))
            .ok_or_else(|| AppError::from("vincule o jogo ao Alvanista antes de enviar"))?;
        (shot, gid)
    };

    let mut updated = shot_meta.clone();
    match crate::gamelog::upload_external_screenshot(
        &app,
        &game_id,
        Path::new(&shot_meta.path),
        shot_meta.captured_at_ms,
    )
    .await
    {
        Ok(item_id) => {
            updated.status = "uploaded".to_owned();
            updated.item_id = item_id;
            updated.error = None;
        }
        Err(err) => {
            updated.status = "error".to_owned();
            updated.error = Some(err.clone());
            {
                let mut d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
                ExternalGamesState::record_screenshot_locked(&mut d, updated);
            }
            emit_changed(&app);
            return Err(AppError::from(err));
        }
    }

    {
        let mut d = st.inner.lock().unwrap_or_else(|p| p.into_inner());
        ExternalGamesState::record_screenshot_locked(&mut d, updated);
    }
    let dto = st.snapshot_dto();
    let _ = app.emit(EXTERNAL_GAMES_EVENT, &dto);
    Ok(dto)
}

#[tauri::command]
pub async fn external_games_search_catalog(
    app: AppHandle,
    query: String,
) -> Result<Vec<ExternalCatalogHitDto>, AppError> {
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| AppError::from("conta Alvanista indisponível"))?;
    search_partner_catalog(&alva, &query, 10)
        .await
        .map_err(AppError::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(id: &str, title: &str) -> ExternalCatalogHitDto {
        ExternalCatalogHitDto {
            game_id: id.into(),
            title: title.into(),
            platforms: vec!["pc".into()],
            release_date: None,
            cover: None,
        }
    }

    #[test]
    fn exact_catalog_match_deserializes_snake_case_wire_and_picks_top_exact_hit() {
        let raw = serde_json::json!({
            "games": [
                {
                    "game_id": "fcee163d-89e1-4c78-b122-3f806166159f",
                    "title": "Heretic + Hexen",
                    "platforms": ["pc-microsoft-windows", "xbox-series-x-s"],
                    "release_date": "2025-08-07",
                    "cover": "https://cdn.gamekave.net/igdb-assets/covers/coa91h.jpg"
                },
                {
                    "game_id": "6debaac9-ee52-48af-a6b4-def337a10167",
                    "title": "Heretic + Hexen Collection",
                    "platforms": ["pc-microsoft-windows"],
                    "release_date": null,
                    "cover": "https://cdn.gamekave.net/igdb-assets/covers/co3cut.jpg"
                }
            ]
        });
        let parsed: CatalogSearchRespWire = serde_json::from_value(raw).unwrap();
        let hits: Vec<ExternalCatalogHitDto> = parsed
            .games
            .into_iter()
            .map(ExternalCatalogHitDto::from)
            .collect();
        assert_eq!(
            pick_exact_catalog_match("Heretic + Hexen", &hits).map(|h| h.game_id.as_str()),
            Some("fcee163d-89e1-4c78-b122-3f806166159f")
        );

        let id1 = "550e8400-e29b-41d4-a716-446655440000";
        let id2 = "550e8400-e29b-41d4-a716-446655440001";
        let unique = vec![
            hit(id1, "Cyberpunk 2077"),
            hit(id2, "Cyberpunk 2077: Phantom Liberty"),
        ];
        assert_eq!(
            pick_exact_catalog_match("Cyberpunk 2077™", &unique).map(|h| h.game_id.as_str()),
            Some(id1)
        );

        let mut second_with_cover = hit(id2, "Quake");
        second_with_cover.cover = Some("https://cdn.gamekave.net/covers/quake.jpg".into());
        let duplicate_igdb = vec![hit(id1, "Quake"), second_with_cover];
        assert_eq!(
            pick_exact_catalog_match("QUAKE", &duplicate_igdb).map(|h| h.game_id.as_str()),
            Some(id2)
        );
        assert!(pick_exact_catalog_match("Quake III Arena", &duplicate_igdb).is_none());
    }

    #[test]
    fn store_file_round_trips_and_clamps_min_stable() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = ExternalGamesStoreFile::default();
        s.prefs.min_stable_secs = 1;
        s.custom_games.push(CustomExternalGame {
            key: "custom:c:/games/celeste.exe".into(),
            title: "Celeste".into(),
            exe_path: r"C:\Games\Celeste.exe".into(),
        });
        write_store_file(dir.path(), &s).unwrap();

        let loaded = read_store_file(dir.path());
        assert_eq!(loaded.prefs.min_stable_secs, MIN_STABLE_FLOOR_SECS);
        assert!(!loaded.prefs.share_presence);
        assert!(!loaded.prefs.auto_link_catalog);
        assert!(!loaded.prefs.auto_checkin);
        assert!(!loaded.prefs.auto_upload_screenshots);
        assert_eq!(loaded.custom_games.len(), 1);
        assert_eq!(loaded.custom_games[0].title, "Celeste");
    }

    #[test]
    fn default_prefs_keep_all_network_exports_disabled_until_user_opts_in() {
        let p = ExternalGamesPrefs::default();
        assert!(!p.enabled);
        assert!(!p.share_presence);
        assert!(!p.auto_link_catalog);
        assert!(!p.auto_checkin);
        assert!(!p.auto_upload_screenshots);
        let from_empty: ExternalGamesPrefs = serde_json::from_str("{}").unwrap();
        assert!(!from_empty.enabled);
        assert!(!from_empty.share_presence);
        assert!(!from_empty.auto_link_catalog);
        assert!(!from_empty.auto_checkin);
        assert!(!from_empty.auto_upload_screenshots);
    }
}
