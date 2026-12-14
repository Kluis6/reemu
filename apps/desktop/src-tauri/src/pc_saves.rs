//! Host do motor de Cloud Save de jogos de PC (`crates/pc-saves`) dentro do
//! ReEmu. Reutiliza o mesmo token de aparelho de Cloud Save (`asv_...`) já
//! gerenciado por `sync::SyncService`, evitando criar aparelhos duplicados na
//! conta do Alvanista.

use crate::app_error::AppError;
use crate::sync::SyncService;
use pc_saves::api::HttpApi;
use pc_saves::detect::Sources;
use pc_saves::engine::{Engine, EngineConfig, Event, GameView, SysinfoProbe};
use pc_saves::manifest::Manifest;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Emitter, Manager};

pub const PC_SAVES_EVENT: &str = "pc-saves";

const CDN_BASE_DEFAULT: &str = "https://cdn.alvanista.com";
const MANIFEST_MAX_AGE: Duration = Duration::from_secs(24 * 3600);
const DEFAULT_SET_MAX_BYTES: u64 = 512 * 1024 * 1024;
const QUICK_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(5 * 60);

fn cdn_base() -> String {
    #[cfg(debug_assertions)]
    if let Ok(v) = std::env::var("REEMU_CDN_BASE") {
        let trimmed = v.trim().trim_end_matches('/').to_owned();
        if !trimmed.is_empty() {
            return trimmed;
        }
    }
    CDN_BASE_DEFAULT.to_owned()
}

fn quick_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(QUICK_TIMEOUT)
            .build()
            .expect("reqwest quick client")
    })
}

fn download_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(DOWNLOAD_TIMEOUT)
            .build()
            .expect("reqwest download client")
    })
}

#[derive(Deserialize)]
struct ManifestIndex {
    rev: String,
    sha256: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PcSavesStatusDto {
    pub running: bool,
    pub opted_in: bool,
    pub paused: Option<String>,
    pub has_sync_token: bool,
    pub companion_running: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PcSaveSnapshotRow {
    pub version_id: String,
    pub uploaded_at: String,
    pub size_bytes: u64,
    #[serde(default)]
    pub device_label: Option<String>,
}

pub struct PcSavesState {
    data_dir: PathBuf,
    engine: tokio::sync::Mutex<Option<Arc<Engine>>>,
    shutdown: tokio::sync::Mutex<Option<tokio::sync::watch::Sender<bool>>>,
    run_task: tokio::sync::Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    manifest: tokio::sync::Mutex<Option<Manifest>>,
    start_lock: tokio::sync::Mutex<()>,
}

impl PcSavesState {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            engine: tokio::sync::Mutex::new(None),
            shutdown: tokio::sync::Mutex::new(None),
            run_task: tokio::sync::Mutex::new(None),
            manifest: tokio::sync::Mutex::new(None),
            start_lock: tokio::sync::Mutex::new(()),
        }
    }

    fn opted_in_marker(&self) -> PathBuf {
        self.data_dir.join("pc_saves").join("opted-in")
    }

    fn is_opted_in(&self) -> bool {
        self.opted_in_marker().exists()
    }

    fn mark_opted_in(&self) -> Result<(), String> {
        let path = self.opted_in_marker();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, b"").map_err(|e| e.to_string())
    }

    fn clear_opted_in(&self) {
        let _ = std::fs::remove_file(self.opted_in_marker());
    }

    fn manifest_cache_paths(&self) -> (PathBuf, PathBuf) {
        let dir = self.data_dir.join("pc_saves").join("manifest");
        (dir.join("manifest.v1.json.gz"), dir.join("index.json"))
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut tmp_os = path.as_os_str().to_os_string();
    tmp_os.push(".tmp");
    let tmp = PathBuf::from(tmp_os);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

async fn refresh_manifest_cache(gz_path: &Path, idx_path: &Path) -> Result<(), String> {
    let base = cdn_base();
    let idx_resp = quick_client()
        .get(format!("{base}/ludusavi/index.json"))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let idx_text = idx_resp.text().await.map_err(|e| e.to_string())?;
    let idx: ManifestIndex = serde_json::from_str(&idx_text).map_err(|e| e.to_string())?;

    let cached_rev = std::fs::read_to_string(idx_path)
        .ok()
        .and_then(|t| serde_json::from_str::<ManifestIndex>(&t).ok())
        .map(|i| i.rev);
    if cached_rev.as_deref() == Some(idx.rev.as_str()) && gz_path.exists() {
        let _ = std::fs::OpenOptions::new()
            .append(true)
            .open(gz_path)
            .and_then(|f| f.set_modified(SystemTime::now()));
        return Ok(());
    }

    let gz_resp = download_client()
        .get(format!("{base}/ludusavi/manifest.v1.json.gz"))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let bytes = gz_resp.bytes().await.map_err(|e| e.to_string())?;
    if !sha256_hex(&bytes).eq_ignore_ascii_case(idx.sha256.trim()) {
        return Err("manifest_sha256_mismatch".into());
    }
    if let Some(dir) = gz_path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    write_atomic(gz_path, &bytes).map_err(|e| e.to_string())?;
    write_atomic(idx_path, idx_text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(())
}

async fn load_manifest(state: &PcSavesState) -> Result<Manifest, String> {
    let (gz_path, idx_path) = state.manifest_cache_paths();
    let fresh = std::fs::metadata(&gz_path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|m| SystemTime::now().duration_since(m).ok())
        .is_some_and(|age| age < MANIFEST_MAX_AGE);

    if !fresh {
        if let Err(e) = refresh_manifest_cache(&gz_path, &idx_path).await {
            log::warn!("pc-saves: falha ao atualizar manifesto Ludusavi: {e}");
        }
    }
    let bytes = std::fs::read(&gz_path).map_err(|_| "manifest_unavailable".to_owned())?;
    Manifest::parse_gzip(&bytes).map_err(|e| e.to_string())
}

fn is_companion_running() -> bool {
    let Ok(mut sys) = sysinfo::System::new() else {
        return false;
    };
    sys.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing(),
    );
    sys.processes().values().any(|p| {
        let name = p.name().to_string_lossy().to_ascii_lowercase();
        name == "alvanista.exe" || name == "alvanista-companion"
    })
}

fn sync_token_from_app(app: &AppHandle) -> Result<Option<String>, String> {
    let Some(sync) = app.try_state::<Arc<SyncService>>() else {
        return Ok(None);
    };
    sync.current_device_token().map_err(|e| e.to_string())
}

async fn shutdown_engine(state: &PcSavesState) {
    if let Some(tx) = state.shutdown.lock().await.take() {
        let _ = tx.send(true);
    }
    if let Some(task) = state.run_task.lock().await.take() {
        let _ = tokio::time::timeout(Duration::from_secs(3), task).await;
    }
    *state.engine.lock().await = None;
    *state.manifest.lock().await = None;
}

async fn start_engine_with_token(
    app: &AppHandle,
    state: &PcSavesState,
    token: String,
    device_label: String,
) -> Result<(), String> {
    let manifest = load_manifest(state).await?;
    *state.manifest.lock().await = Some(manifest.clone());

    let api_base = crate::alvanista::config::base_urls().1;
    let api = Arc::new(HttpApi::new(&api_base, &token));
    let (tx, mut rx) = tokio::sync::broadcast::channel::<Event>(256);
    let cfg = EngineConfig {
        state_dir: state.data_dir.join("pc_saves").join("state"),
        manifest,
        sources: Sources::discover(),
        set_max_bytes: DEFAULT_SET_MAX_BYTES,
        device_label,
        pulse_every: Duration::from_secs(600),
        debounce: Duration::from_secs(60),
        stable_gap: Duration::from_secs(2),
        roots_override: None,
    };

    let engine = Arc::new(Engine::new(cfg, api, Arc::new(SysinfoProbe), tx));
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);

    let forward = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    let _ = forward.emit(PC_SAVES_EVENT, &ev);
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                    log::debug!("pc-saves: {n} evento(s) descartados por atraso no listener");
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    let run_task = tauri::async_runtime::spawn(engine.clone().run(stop_rx));
    *state.engine.lock().await = Some(engine);
    *state.shutdown.lock().await = Some(stop_tx);
    *state.run_task.lock().await = Some(run_task);
    Ok(())
}

async fn running_engine(state: &PcSavesState) -> Result<Arc<Engine>, AppError> {
    state
        .engine
        .lock()
        .await
        .clone()
        .ok_or_else(|| AppError::from("pc_saves_not_started"))
}

pub fn init(app: &AppHandle, data_dir: PathBuf) {
    let st = Arc::new(PcSavesState::new(data_dir));
    app.manage(st.clone());

    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        if !st.is_opted_in() {
            return;
        }
        let _guard = st.start_lock.lock().await;
        if st.engine.lock().await.is_some() {
            return;
        }
        let Ok(Some(token)) = sync_token_from_app(&handle) else {
            return;
        };
        let label = match handle.try_state::<Arc<SyncService>>() {
            Some(s) => s.current_device_label().await,
            None => crate::alvanista::config::device_label().to_owned(),
        };
        if let Err(e) = start_engine_with_token(&handle, &st, token, label).await {
            log::warn!("pc-saves: início automático falhou: {e}");
        }
    });
}

pub async fn on_app_exit(app: &AppHandle) {
    if let Some(st) = app.try_state::<Arc<PcSavesState>>() {
        shutdown_engine(&st).await;
    }
}

// --- Comandos Tauri --------------------------------------------------------

#[tauri::command]
pub async fn pc_saves_status(app: AppHandle) -> Result<PcSavesStatusDto, AppError> {
    let st = app
        .try_state::<Arc<PcSavesState>>()
        .ok_or_else(|| AppError::from("pc_saves_unavailable"))?;
    let engine = st.engine.lock().await.clone();
    let running = engine.is_some();
    let paused = engine.and_then(|e| e.paused());
    let has_sync_token = sync_token_from_app(&app).unwrap_or(None).is_some();
    let companion_running = tokio::task::spawn_blocking(is_companion_running)
        .await
        .unwrap_or(false);
    Ok(PcSavesStatusDto {
        running,
        opted_in: st.is_opted_in(),
        paused,
        has_sync_token,
        companion_running,
    })
}

#[tauri::command]
pub async fn pc_saves_start(app: AppHandle) -> Result<PcSavesStatusDto, AppError> {
    let st = app
        .try_state::<Arc<PcSavesState>>()
        .ok_or_else(|| AppError::from("pc_saves_unavailable"))?
        .inner()
        .clone();

    let _guard = st.start_lock.lock().await;
    if st.engine.lock().await.is_none() {
        let token = sync_token_from_app(&app)
            .map_err(AppError::from)?
            .ok_or_else(|| AppError::from("sync_not_enabled"))?;
        let label = match app.try_state::<Arc<SyncService>>() {
            Some(s) => s.current_device_label().await,
            None => crate::alvanista::config::device_label().to_owned(),
        };
        start_engine_with_token(&app, &st, token, label)
            .await
            .map_err(AppError::from)?;
    }
    let _ = st.mark_opted_in();
    pc_saves_status(app).await
}

#[tauri::command]
pub async fn pc_saves_stop(app: AppHandle) -> Result<PcSavesStatusDto, AppError> {
    let st = app
        .try_state::<Arc<PcSavesState>>()
        .ok_or_else(|| AppError::from("pc_saves_unavailable"))?
        .inner()
        .clone();
    let _guard = st.start_lock.lock().await;
    shutdown_engine(&st).await;
    st.clear_opted_in();
    pc_saves_status(app).await
}

#[tauri::command]
pub async fn pc_saves_list(app: AppHandle) -> Result<Vec<GameView>, AppError> {
    let st = app
        .try_state::<Arc<PcSavesState>>()
        .ok_or_else(|| AppError::from("pc_saves_unavailable"))?;
    let engine = running_engine(&st).await?;
    engine
        .rescan()
        .await
        .map_err(|e| AppError::from(e.to_string()))
}

#[tauri::command]
pub async fn pc_saves_rescan(app: AppHandle) -> Result<Vec<GameView>, AppError> {
    pc_saves_list(app).await
}

#[tauri::command]
pub async fn pc_saves_sync_now(app: AppHandle) -> Result<(), AppError> {
    let st = app
        .try_state::<Arc<PcSavesState>>()
        .ok_or_else(|| AppError::from("pc_saves_unavailable"))?;
    let engine = running_engine(&st).await?;
    engine
        .sync_now()
        .await
        .map_err(|e| AppError::from(e.to_string()))
}

#[tauri::command]
pub async fn pc_saves_set_enabled(app: AppHandle, key: String, on: bool) -> Result<(), AppError> {
    let st = app
        .try_state::<Arc<PcSavesState>>()
        .ok_or_else(|| AppError::from("pc_saves_unavailable"))?;
    let engine = running_engine(&st).await?;
    engine
        .set_enabled(&key, on)
        .await
        .map_err(|e| AppError::from(e.to_string()))
}

#[tauri::command]
pub async fn pc_saves_set_include_config(
    app: AppHandle,
    key: String,
    on: bool,
) -> Result<(), AppError> {
    let st = app
        .try_state::<Arc<PcSavesState>>()
        .ok_or_else(|| AppError::from("pc_saves_unavailable"))?;
    let engine = running_engine(&st).await?;
    engine
        .set_include_config(&key, on)
        .await
        .map_err(|e| AppError::from(e.to_string()))
}

#[tauri::command]
pub async fn pc_saves_resolve_conflict(
    app: AppHandle,
    key: String,
    keep_cloud: bool,
) -> Result<(), AppError> {
    let st = app
        .try_state::<Arc<PcSavesState>>()
        .ok_or_else(|| AppError::from("pc_saves_unavailable"))?;
    let engine = running_engine(&st).await?;
    engine
        .resolve_conflict(&key, keep_cloud)
        .await
        .map_err(|e| AppError::from(e.to_string()))
}

#[tauri::command]
pub async fn pc_saves_restore(
    app: AppHandle,
    key: String,
    version_id: String,
) -> Result<(), AppError> {
    let st = app
        .try_state::<Arc<PcSavesState>>()
        .ok_or_else(|| AppError::from("pc_saves_unavailable"))?;
    let engine = running_engine(&st).await?;
    engine
        .restore(&key, &version_id)
        .await
        .map_err(|e| AppError::from(e.to_string()))
}

#[tauri::command]
pub async fn pc_saves_search_manifest(
    app: AppHandle,
    query: String,
) -> Result<Vec<String>, AppError> {
    let st = app
        .try_state::<Arc<PcSavesState>>()
        .ok_or_else(|| AppError::from("pc_saves_unavailable"))?;
    let guard = st.manifest.lock().await;
    let manifest = guard
        .as_ref()
        .ok_or_else(|| AppError::from("pc_saves_not_started"))?;
    Ok(manifest
        .search(&query, 20)
        .into_iter()
        .map(str::to_owned)
        .collect())
}

#[tauri::command]
pub async fn pc_saves_pick_manifest(
    app: AppHandle,
    store: String,
    store_id: String,
    manifest_name: String,
) -> Result<(), AppError> {
    let st = app
        .try_state::<Arc<PcSavesState>>()
        .ok_or_else(|| AppError::from("pc_saves_unavailable"))?;
    let engine = running_engine(&st).await?;
    engine
        .pick_manifest(&store, &store_id, &manifest_name)
        .await
        .map_err(|e| AppError::from(e.to_string()))
}

#[derive(Deserialize)]
struct SaveRowWire {
    save_id: String,
    #[serde(default)]
    core: String,
}

#[derive(Deserialize)]
struct SnapshotRowWire {
    version_id: String,
    server_created_at: String,
    #[serde(default)]
    size_bytes: u64,
    #[serde(default)]
    device_token_id: Option<String>,
}

#[tauri::command]
pub async fn pc_saves_snapshots(
    app: AppHandle,
    key: String,
) -> Result<Vec<PcSaveSnapshotRow>, AppError> {
    let token = sync_token_from_app(&app)
        .map_err(AppError::from)?
        .ok_or_else(|| AppError::from("sync_not_enabled"))?;
    let api_base = crate::alvanista::config::base_urls().1;
    let list_url = format!("{api_base}/api/v1/saves?platform=pc&filename=snapshot.json");
    let list_resp = quick_client()
        .get(&list_url)
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| AppError::from(e.to_string()))?;
    if !list_resp.status().is_success() {
        return Err(AppError::from(format!(
            "saves_list_status_{}",
            list_resp.status().as_u16()
        )));
    }
    let rows: Vec<SaveRowWire> = list_resp
        .json()
        .await
        .map_err(|e| AppError::from(e.to_string()))?;
    let Some(row) = rows.into_iter().find(|s| s.core == key) else {
        return Ok(Vec::new());
    };

    let vers_url = format!("{api_base}/api/v1/saves/{}/versions", row.save_id);
    let vers_resp = quick_client()
        .get(&vers_url)
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| AppError::from(e.to_string()))?;
    if !vers_resp.status().is_success() {
        return Err(AppError::from(format!(
            "saves_versions_status_{}",
            vers_resp.status().as_u16()
        )));
    }
    let versions: Vec<SnapshotRowWire> = vers_resp
        .json()
        .await
        .map_err(|e| AppError::from(e.to_string()))?;
    Ok(versions
        .into_iter()
        .map(|v| PcSaveSnapshotRow {
            version_id: v.version_id,
            uploaded_at: v.server_created_at,
            size_bytes: v.size_bytes,
            device_label: v.device_token_id,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opt_in_marker_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let st = PcSavesState::new(dir.path().to_path_buf());
        assert!(!st.is_opted_in());
        st.mark_opted_in().unwrap();
        assert!(st.is_opted_in());
        st.clear_opted_in();
        assert!(!st.is_opted_in());
    }
}
