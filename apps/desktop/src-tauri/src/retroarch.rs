//! Pareamento e configuração de Cloud Sync WebDAV no RetroArch (`retroarch.cfg`),
//! portado do Alvanista Companion para o ReEmu.
//!
//! Suporta dois modos:
//! 1. **1 clique (recomendado no ReEmu)**: emite um token `asv_...` próprio e
//!    exclusivo para o RetroArch (`client_kind: "retroarch"` em
//!    `POST /api/partner/v1/save-devices`), sem jamais expor no `retroarch.cfg`
//!    o token do próprio ReEmu guardado no chaveiro do sistema.
//! 2. **Código de pareamento de uso único** (fluxo `POST /api/v1/sync/pair/exchange`
//!    vindo do site do Alvanista).
//!
//! Chaves `cloud_sync_*` e `network_cmd_*` seguem o formato `key = "value"` de
//! `config.def.h` / `configuration.c` do RetroArch upstream:
//! <https://github.com/libretro/RetroArch/blob/master/config.def.h>.
//! Nunca grava enquanto o RetroArch estiver em execução, porque o RetroArch
//! sobrescreve `retroarch.cfg` ao fechar. O backup original `.alvanista.bak` é
//! preservado intacto e reconfigurações seguintes geram backup datado.

use crate::app_error::AppError;
use crate::sync::SyncService;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Manager};

const DAV_USERNAME: &str = "alvanista";
const CACHED_PATH_FILE: &str = "retroarch_cfg_path.txt";

#[derive(Deserialize, Clone)]
struct PairCredentials {
    token: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    username: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetroArchStatusDto {
    pub installed: bool,
    pub running: bool,
    pub connected: bool,
    pub has_sync_token: bool,
    pub configs: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetroArchAppliedDto {
    pub path: String,
    pub backup: String,
    pub label: String,
}

pub struct RetroArchState {
    data_dir: PathBuf,
}

impl RetroArchState {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { data_dir }
    }

    fn cached_file(&self) -> PathBuf {
        self.data_dir.join(CACHED_PATH_FILE)
    }

    fn read_cached(&self) -> Option<PathBuf> {
        let s = std::fs::read_to_string(self.cached_file()).ok()?;
        let p = PathBuf::from(s.trim());
        p.is_file().then_some(p)
    }

    fn save_cached(&self, path: &Path) {
        if let Some(parent) = self.cached_file().parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(self.cached_file(), path.to_string_lossy().as_bytes());
    }
}

fn cloud_sync_lines(dav_url: &str, username: &str, token: &str) -> Vec<(&'static str, String)> {
    vec![
        ("cloud_sync_enable", "true".into()),
        ("cloud_sync_driver", "webdav".into()),
        ("cloud_sync_url", dav_url.to_owned()),
        ("cloud_sync_username", username.to_owned()),
        ("cloud_sync_password", token.to_owned()),
        ("cloud_sync_sync_saves", "true".into()),
        ("cloud_sync_sync_configs", "true".into()),
        ("cloud_sync_sync_system", "true".into()),
        ("cloud_sync_sync_thumbs", "false".into()),
        ("cloud_sync_sync_mode", "0".into()),
        ("cloud_sync_destructive", "false".into()),
        ("network_cmd_enable", "true".into()),
        ("network_cmd_port", "55355".into()),
    ]
}

/// Reescreve linhas `chave = "valor"` preservando comentários, ordem e demais
/// chaves do `retroarch.cfg`.
pub fn rewrite_cfg(contents: &str, lines: &[(&str, String)]) -> String {
    let mut seen = vec![false; lines.len()];
    let mut out = String::with_capacity(contents.len() + 512);
    let newline = if contents.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };

    for raw in contents.split_inclusive('\n') {
        let line = raw.trim_end_matches(['\r', '\n']);
        let key = line.split('=').next().map(str::trim).unwrap_or("");
        if let Some(i) = lines.iter().position(|(k, _)| *k == key) {
            seen[i] = true;
            out.push_str(&format!("{} = \"{}\"{newline}", lines[i].0, lines[i].1));
        } else {
            out.push_str(raw);
        }
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(newline);
    }
    for (i, (k, v)) in lines.iter().enumerate() {
        if !seen[i] {
            out.push_str(&format!("{k} = \"{v}\"{newline}"));
        }
    }
    out
}

fn is_cfg_connected(path: &Path, dav_url: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let mut enabled = false;
    let mut url_ok = false;
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim().trim_matches('"');
        if key == "cloud_sync_enable" && val.eq_ignore_ascii_case("true") {
            enabled = true;
        }
        if key == "cloud_sync_url" && val.starts_with(dav_url.trim_end_matches('/')) {
            url_ok = true;
        }
    }
    enabled && url_ok
}

fn user_home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn candidate_configs_in(home: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if cfg!(windows) {
        if let Ok(appdata) = std::env::var("APPDATA") {
            out.push(Path::new(&appdata).join("RetroArch").join("retroarch.cfg"));
        }
        for env_key in ["ProgramFiles(x86)", "ProgramFiles"] {
            if let Ok(base) = std::env::var(env_key) {
                out.push(
                    Path::new(&base)
                        .join("Steam")
                        .join("steamapps")
                        .join("common")
                        .join("RetroArch")
                        .join("retroarch.cfg"),
                );
            }
        }
        for extra in [
            r"C:\RetroArch-Win64\retroarch.cfg",
            r"C:\RetroArch\retroarch.cfg",
            r"D:\RetroArch-Win64\retroarch.cfg",
            r"D:\RetroArch\retroarch.cfg",
            r"D:\SteamLibrary\steamapps\common\RetroArch\retroarch.cfg",
            r"E:\SteamLibrary\steamapps\common\RetroArch\retroarch.cfg",
        ] {
            out.push(PathBuf::from(extra));
        }
    } else {
        out.push(home.join(".config/retroarch/retroarch.cfg"));
        out.push(home.join(".var/app/org.libretro.RetroArch/config/retroarch/retroarch.cfg"));
        out.push(home.join(".local/share/Steam/steamapps/common/RetroArch/retroarch.cfg"));
        out.push(home.join(".steam/steam/steamapps/common/RetroArch/retroarch.cfg"));
    }
    out
}

fn scan_running_retroarch() -> (bool, Option<PathBuf>) {
    let Ok(mut sys) = sysinfo::System::new() else {
        return (false, None);
    };
    sys.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing().with_exe(sysinfo::UpdateKind::OnlyIfNotSet),
    );
    for p in sys.processes().values() {
        let name = p.name().to_string_lossy().to_ascii_lowercase();
        if name == "retroarch.exe" || name == "retroarch" || name.contains("org.libretro.retroarch")
        {
            let cfg = p
                .exe()
                .and_then(|e| e.parent())
                .map(|d| d.join("retroarch.cfg"))
                .filter(|c| c.is_file());
            return (true, cfg);
        }
    }
    (false, None)
}

fn discover_configs(st: &RetroArchState) -> (bool, Vec<PathBuf>) {
    let mut out = Vec::new();
    let (running, running_cfg) = scan_running_retroarch();
    if let Some(cfg) = running_cfg {
        st.save_cached(&cfg);
        out.push(cfg);
    }
    if let Some(cached) = st.read_cached() {
        if !out.contains(&cached) {
            out.push(cached);
        }
    }
    for p in candidate_configs_in(&user_home_dir()) {
        if p.is_file() && !out.contains(&p) {
            out.push(p);
        }
    }
    (running, out)
}

fn dav_root() -> String {
    let api = crate::alvanista::config::base_urls().1;
    format!("{}/dav/", api.trim_end_matches('/'))
}

fn read_existing_cfg_token(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        if k.trim() == "cloud_sync_password" {
            let val = v.trim().trim_matches('"').trim();
            if !val.is_empty() {
                return Some(val.to_owned());
            }
        }
    }
    None
}

fn write_non_destructive_backup(config_path: &Path, original: &str) -> Result<PathBuf, String> {
    let primary = PathBuf::from(format!("{}.alvanista.bak", config_path.display()));
    if !primary.exists() {
        std::fs::write(&primary, original).map_err(|e| e.to_string())?;
        return Ok(primary);
    }
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let dated = PathBuf::from(format!("{}.alvanista.{stamp}.bak", config_path.display()));
    std::fs::write(&dated, original).map_err(|e| e.to_string())?;
    Ok(dated)
}

fn apply_credentials_to_file(
    st: &RetroArchState,
    config_path: &Path,
    username: &str,
    token: &str,
    label: String,
) -> Result<RetroArchAppliedDto, String> {
    if !config_path.is_file() {
        return Err("retroarch_cfg_not_found".into());
    }
    if scan_running_retroarch().0 {
        return Err("retroarch_running".into());
    }
    let original = std::fs::read_to_string(config_path).map_err(|e| e.to_string())?;
    let backup_path = write_non_destructive_backup(config_path, &original)?;

    let lines = cloud_sync_lines(&dav_root(), username, token);
    let updated = rewrite_cfg(&original, &lines);
    let tmp = PathBuf::from(format!("{}.alvanista.tmp", config_path.display()));
    std::fs::write(&tmp, updated.as_bytes()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, config_path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })?;
    st.save_cached(config_path);

    Ok(RetroArchAppliedDto {
        path: config_path.to_string_lossy().into_owned(),
        backup: backup_path.to_string_lossy().into_owned(),
        label,
    })
}

pub fn init(app: &AppHandle, data_dir: PathBuf) {
    app.manage(Arc::new(RetroArchState::new(data_dir)));
}

#[tauri::command]
pub async fn retroarch_status(app: AppHandle) -> Result<RetroArchStatusDto, AppError> {
    let st = app
        .try_state::<Arc<RetroArchState>>()
        .ok_or_else(|| AppError::from("retroarch_unavailable"))?
        .inner()
        .clone();
    let dav = dav_root();
    let has_sync_token = match (
        app.try_state::<Arc<SyncService>>(),
        app.try_state::<crate::alvanista::Alvanista>(),
    ) {
        (Some(sync), Some(alva)) => sync.can_mint_retroarch_token(&alva).await,
        _ => false,
    };

    let (running, configs) = tokio::task::spawn_blocking(move || discover_configs(&st))
        .await
        .map_err(|e| AppError::from(e.to_string()))?;

    let connected = configs.iter().any(|p| is_cfg_connected(p, &dav));
    Ok(RetroArchStatusDto {
        installed: !configs.is_empty(),
        running,
        connected,
        has_sync_token,
        configs: configs
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
    })
}

#[tauri::command]
pub async fn retroarch_pick_config(
    app: AppHandle,
    config_path: String,
) -> Result<RetroArchStatusDto, AppError> {
    let trimmed = config_path.trim();
    let path = Path::new(trimmed);
    if !path.is_file() {
        return Err(AppError::from("retroarch_cfg_not_found"));
    }
    let st = app
        .try_state::<Arc<RetroArchState>>()
        .ok_or_else(|| AppError::from("retroarch_unavailable"))?
        .inner()
        .clone();
    st.save_cached(path);

    let dav = dav_root();
    let has_sync_token = match (
        app.try_state::<Arc<SyncService>>(),
        app.try_state::<crate::alvanista::Alvanista>(),
    ) {
        (Some(sync), Some(alva)) => sync.can_mint_retroarch_token(&alva).await,
        _ => false,
    };
    let (running, configs) = tokio::task::spawn_blocking(move || discover_configs(&st))
        .await
        .map_err(|e| AppError::from(e.to_string()))?;
    let connected = configs.iter().any(|p| is_cfg_connected(p, &dav));
    Ok(RetroArchStatusDto {
        installed: !configs.is_empty(),
        running,
        connected,
        has_sync_token,
        configs: configs
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
    })
}

#[tauri::command]
pub async fn retroarch_apply_reemu_token(
    app: AppHandle,
    config_path: String,
) -> Result<RetroArchAppliedDto, AppError> {
    let sync = app
        .try_state::<Arc<SyncService>>()
        .ok_or_else(|| AppError::from("sync_not_enabled"))?
        .inner()
        .clone();
    let alva = app
        .try_state::<crate::alvanista::Alvanista>()
        .ok_or_else(|| AppError::from("no_account"))?;
    let st = app
        .try_state::<Arc<RetroArchState>>()
        .ok_or_else(|| AppError::from("retroarch_unavailable"))?
        .inner()
        .clone();

    let path = PathBuf::from(config_path.trim());
    if !path.is_file() {
        return Err(AppError::from("retroarch_cfg_not_found"));
    }
    if tokio::task::spawn_blocking(|| scan_running_retroarch().0)
        .await
        .unwrap_or(false)
    {
        return Err(AppError::from("retroarch_running"));
    }

    let previous_token = read_existing_cfg_token(&path);
    let minted = sync
        .mint_retroarch_device(&alva)
        .await
        .map_err(|e| AppError::from(e.to_string()))?;
    let minted_token = minted.token.clone();
    let minted_label = minted.label;

    let write_path = path.clone();
    let applied = tokio::task::spawn_blocking(move || {
        apply_credentials_to_file(&st, &write_path, DAV_USERNAME, &minted_token, minted_label)
    })
    .await
    .map_err(|e| AppError::from(e.to_string()))?;

    match applied {
        Ok(dto) => {
            if let Some(old) = previous_token {
                if old != minted.token {
                    sync.revoke_external_device_token(&old).await;
                }
            }
            Ok(dto)
        }
        Err(err) => {
            sync.revoke_external_device_token(&minted.token).await;
            Err(AppError::from(err))
        }
    }
}

#[tauri::command]
pub async fn retroarch_pair_with_code(
    app: AppHandle,
    code: String,
    config_path: String,
) -> Result<RetroArchAppliedDto, AppError> {
    let trimmed_code = code.trim().to_owned();
    if trimmed_code.is_empty() {
        return Err(AppError::from("pair_code_invalid"));
    }
    let path = PathBuf::from(config_path.trim());
    if !path.is_file() {
        return Err(AppError::from("retroarch_cfg_not_found"));
    }
    if tokio::task::spawn_blocking(|| scan_running_retroarch().0)
        .await
        .unwrap_or(false)
    {
        return Err(AppError::from("retroarch_running"));
    }

    let api = crate::alvanista::config::base_urls().1;
    let url = format!("{}/api/v1/sync/pair/exchange", api.trim_end_matches('/'));
    let resp = reqwest::Client::new()
        .post(&url)
        .json(&serde_json::json!({ "code": trimmed_code }))
        .send()
        .await
        .map_err(|e| AppError::from(e.to_string()))?;

    let creds: PairCredentials = match resp.status().as_u16() {
        200 => resp
            .json()
            .await
            .map_err(|e| AppError::from(e.to_string()))?,
        404 => return Err(AppError::from("pair_code_invalid")),
        s => return Err(AppError::from(format!("exchange_failed_{s}"))),
    };

    let username = if creds.username.trim().is_empty() {
        DAV_USERNAME.to_owned()
    } else {
        creds.username
    };
    let label = if creds.label.trim().is_empty() {
        "RetroArch".to_owned()
    } else {
        creds.label
    };
    let st = app
        .try_state::<Arc<RetroArchState>>()
        .ok_or_else(|| AppError::from("retroarch_unavailable"))?
        .inner()
        .clone();

    tokio::task::spawn_blocking(move || {
        apply_credentials_to_file(&st, &path, &username, &creds.token, label)
    })
    .await
    .map_err(|e| AppError::from(e.to_string()))?
    .map_err(AppError::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_existing_keys_in_place_and_appends_missing_ones() {
        let initial =
            "# Comentario\r\nvideo_driver = \"vulkan\"\r\ncloud_sync_enable = \"false\"\r\n";
        let lines = cloud_sync_lines("https://api.alvanista.com/dav/", "alvanista", "tok123");
        let out = rewrite_cfg(initial, &lines);
        assert!(out.contains("# Comentario\r\n"));
        assert!(out.contains("video_driver = \"vulkan\"\r\n"));
        assert!(out.contains("cloud_sync_enable = \"true\"\r\n"));
        assert!(out.contains("cloud_sync_driver = \"webdav\"\r\n"));
        assert!(out.contains("cloud_sync_url = \"https://api.alvanista.com/dav/\"\r\n"));
        assert!(out.contains("cloud_sync_password = \"tok123\"\r\n"));
        assert!(out.contains("network_cmd_port = \"55355\"\r\n"));
        assert_eq!(out.matches("cloud_sync_enable").count(), 1);
    }

    #[test]
    fn detects_connected_cfg_from_enable_and_dav_url() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("retroarch.cfg");
        let lines = cloud_sync_lines("https://api.alvanista.com/dav/", "alvanista", "tok");
        std::fs::write(&cfg, rewrite_cfg("", &lines)).unwrap();
        assert!(is_cfg_connected(&cfg, "https://api.alvanista.com/dav/"));
        assert!(!is_cfg_connected(&cfg, "https://other.example/dav/"));
    }

    #[test]
    fn non_destructive_backup_preserves_original_alvanista_bak_on_second_apply() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("retroarch.cfg");
        std::fs::write(&cfg, "video_driver = \"vulkan\"\n").unwrap();

        let first = write_non_destructive_backup(&cfg, "video_driver = \"vulkan\"\n").unwrap();
        assert_eq!(first, dir.path().join("retroarch.cfg.alvanista.bak"));
        assert_eq!(
            std::fs::read_to_string(&first).unwrap(),
            "video_driver = \"vulkan\"\n"
        );

        // Segunda aplicacao grava um backup datado separado sem sobrescrever o .alvanista.bak original.
        let second =
            write_non_destructive_backup(&cfg, "cloud_sync_password = \"asv_edited\"\n").unwrap();
        assert_ne!(second, first);
        assert_eq!(
            std::fs::read_to_string(&first).unwrap(),
            "video_driver = \"vulkan\"\n"
        );
        assert_eq!(
            std::fs::read_to_string(&second).unwrap(),
            "cloud_sync_password = \"asv_edited\"\n"
        );
    }
}
