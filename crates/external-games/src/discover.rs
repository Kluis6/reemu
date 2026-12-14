//! Descoberta somente-leitura de jogos de PC instalados (Steam, Xbox / Microsoft
//! Store, Epic, GOG, Heroic, EA, Ubisoft, Battle.net, Riot e pastas locais /
//! `GameConfigStore`) no Windows e no Linux. Todo diretório raiz entra por
//! `Sources`, para permitir testes determinísticos sem launcher instalado.
//!
//! Fontes oficiais consultadas e itens não verificados oficialmente:
//! - Formato Valve KeyValues (`libraryfolders.vdf`, `appmanifest_*.acf`) e
//!   protocolo `steam://rungameid/<AppID>` / `steam://run/<AppID>`:
//!   Valve Developer Community, <https://developer.valvesoftware.com/wiki/KeyValues>
//!   e <https://developer.valvesoftware.com/wiki/Steam_browser_protocol>.
//! - Heroic Games Launcher (`installed.json`, `gog_store/installed.json`,
//!   `GamesConfig/<app>.json`): repositório upstream oficial
//!   <https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher>.
//! - Manifestos locais `Epic\EpicGamesLauncher\Data\Manifests\*.item` e chaves
//!   de Registro de GOG Galaxy (`GOG.com\Games`), EA/Origin e Ubisoft Connect:
//!   **não verificado oficialmente** (metadados internos dos clientes sem
//!   especificação pública formal dos fabricantes; leitura defensiva).

use crate::matcher::norm_components;
use crate::vdf::{parse_vdf_pairs, vdf_get};
use crate::win_registry::{self, UninstallEntry};
use crate::xbox_local::{
    detect_game_config_store, detect_local_folders, detect_riot, detect_uninstall_entries,
    detect_xbox, discover_default_game_roots,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Store {
    Steam,
    Epic,
    Gog,
    Xbox,
    Ea,
    Ubisoft,
    Battlenet,
    Amazon,
    Riot,
    Local,
    Custom,
}

impl Store {
    pub fn as_str(&self) -> &'static str {
        match self {
            Store::Steam => "steam",
            Store::Epic => "epic",
            Store::Gog => "gog",
            Store::Xbox => "xbox",
            Store::Ea => "ea",
            Store::Ubisoft => "ubisoft",
            Store::Battlenet => "battlenet",
            Store::Amazon => "amazon",
            Store::Riot => "riot",
            Store::Local => "local",
            Store::Custom => "custom",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "steam" => Some(Store::Steam),
            "epic" => Some(Store::Epic),
            "gog" => Some(Store::Gog),
            "xbox" => Some(Store::Xbox),
            "ea" => Some(Store::Ea),
            "ubisoft" => Some(Store::Ubisoft),
            "battlenet" => Some(Store::Battlenet),
            "amazon" => Some(Store::Amazon),
            "riot" => Some(Store::Riot),
            "local" => Some(Store::Local),
            "custom" => Some(Store::Custom),
            _ => None,
        }
    }
}

/// Chave estável de um jogo externo (ex.: `steam:1091500`, `xbox:9NC7NRD0CM11`,
/// `gog:1423049311`, `epic:Sugar`, `local:d:/games/dex`, `custom:c:/games/celeste/celeste.exe`).
pub fn external_game_key(store: Store, store_id: &str) -> String {
    format!("{}:{}", store.as_str(), store_id.trim())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledGame {
    pub key: String,
    pub store: Store,
    pub store_id: String,
    pub title: String,
    pub install_dir: PathBuf,
    /// Diretórios equivalentes de execução (ex.: montagem `WindowsApps\<Identity>_...`
    /// usada pelo `GamingServices` ao abrir jogos do Xbox App no Windows).
    #[serde(default)]
    pub extra_dirs: Vec<PathBuf>,
    /// Executáveis explicitamente conhecidos (ex.: manifestos Xbox/Epic/GOG ou manuais).
    #[serde(default)]
    pub launch_exes: Vec<PathBuf>,
    pub store_user_id: Option<String>,
}

/// Raízes de metadados dos launchers e pastas locais nesta máquina.
pub struct Sources {
    pub steam_roots: Vec<PathBuf>,
    pub heroic_config_dirs: Vec<PathBuf>,
    pub epic_manifests_dir: Option<PathBuf>,
    pub riot_metadata_dir: Option<PathBuf>,
    pub xbox_roots: Vec<PathBuf>,
    pub local_game_roots: Vec<PathBuf>,
    pub gog_registry: Box<dyn Fn() -> Vec<(String, String, PathBuf)> + Send + Sync>,
    pub xbox_package_roots: Box<dyn Fn() -> Vec<(String, PathBuf)> + Send + Sync>,
    pub ea_registry: Box<dyn Fn() -> Vec<(String, String, PathBuf)> + Send + Sync>,
    pub ubisoft_registry: Box<dyn Fn() -> Vec<(String, String, PathBuf)> + Send + Sync>,
    pub uninstall_registry: Box<dyn Fn() -> Vec<UninstallEntry> + Send + Sync>,
    pub game_config_store_exes: Box<dyn Fn() -> Vec<PathBuf> + Send + Sync>,
}

impl Sources {
    pub fn discover() -> Self {
        Self::discover_with_extra_dirs(&[])
    }

    pub fn discover_with_extra_dirs(extra_game_dirs: &[PathBuf]) -> Self {
        let home = user_home_dir().unwrap_or_else(|| PathBuf::from("."));
        let mut steam_roots = Vec::new();
        if let Some(root) = win_registry::steam_install_root() {
            steam_roots.push(root);
        }
        #[cfg(windows)]
        {
            for env_key in ["ProgramFiles(x86)", "ProgramFiles"] {
                if let Some(base) = std::env::var_os(env_key) {
                    let cand = PathBuf::from(base).join("Steam");
                    if cand.is_dir() {
                        steam_roots.push(cand);
                    }
                }
            }
        }
        #[cfg(not(windows))]
        {
            for cand in [
                home.join(".local/share/Steam"),
                home.join(".steam/steam"),
                home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
            ] {
                if cand.is_dir() {
                    steam_roots.push(cand);
                }
            }
        }
        steam_roots.dedup();

        let mut heroic = vec![
            home.join(".config/heroic"),
            home.join(".var/app/com.heroicgameslauncher.hgl/config/heroic"),
        ];
        if let Some(appdata) = std::env::var_os("APPDATA") {
            heroic.push(PathBuf::from(appdata).join("heroic"));
        }
        heroic.dedup();

        let program_data = std::env::var_os("ProgramData").map(PathBuf::from);
        let epic = program_data
            .as_ref()
            .map(|p| p.join("Epic/EpicGamesLauncher/Data/Manifests"));
        let riot = program_data.as_ref().map(|p| p.join("Riot Games/Metadata"));

        let (mut xbox_roots, mut local_game_roots) = discover_default_game_roots(&home);
        for dir in extra_game_dirs {
            if dir.is_dir() {
                let norm = norm_components(&dir.to_string_lossy());
                if !norm.is_empty() {
                    if !xbox_roots
                        .iter()
                        .any(|p| norm_components(&p.to_string_lossy()) == norm)
                    {
                        xbox_roots.push(dir.clone());
                    }
                    if !local_game_roots
                        .iter()
                        .any(|p| norm_components(&p.to_string_lossy()) == norm)
                    {
                        local_game_roots.push(dir.clone());
                    }
                }
            }
        }

        Self {
            steam_roots,
            heroic_config_dirs: heroic,
            epic_manifests_dir: epic,
            riot_metadata_dir: riot,
            xbox_roots,
            local_game_roots,
            gog_registry: Box::new(win_registry::gog_installed_games),
            xbox_package_roots: Box::new(win_registry::xbox_package_roots),
            ea_registry: Box::new(win_registry::ea_installed_games),
            ubisoft_registry: Box::new(win_registry::ubisoft_installed_games),
            uninstall_registry: Box::new(win_registry::uninstall_registered_games),
            game_config_store_exes: Box::new(win_registry::game_config_store_exes),
        }
    }
}

fn user_home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

/// Roda todos os detectores isoladamente e remove duplicatas por `(store, store_id)` e pasta.
pub fn detect_installed(src: &Sources) -> Vec<InstalledGame> {
    let mut out = Vec::new();
    for root in &src.steam_roots {
        out.extend(detect_steam(root));
    }
    for dir in &src.heroic_config_dirs {
        out.extend(detect_heroic(dir));
    }
    if let Some(dir) = &src.epic_manifests_dir {
        out.extend(detect_epic_windows(dir));
    }
    out.extend(detect_gog_windows(&*src.gog_registry));

    let xbox_pkg_roots = (src.xbox_package_roots)();
    out.extend(detect_xbox(&src.xbox_roots, &xbox_pkg_roots));

    out.extend(detect_ea_windows(&*src.ea_registry));
    out.extend(detect_ubisoft_windows(&*src.ubisoft_registry));

    if let Some(dir) = &src.riot_metadata_dir {
        out.extend(detect_riot(dir));
    }

    let uninstall_entries = (src.uninstall_registry)();
    out.extend(detect_uninstall_entries(&uninstall_entries));

    // Remove duplicatas de loja primeiro e coleta diretórios já cobertos.
    let mut seen_store_ids = HashSet::new();
    let mut seen_install_dirs = Vec::new();
    out.retain(|g| {
        if !seen_store_ids.insert((g.store, g.store_id.clone())) {
            return false;
        }
        let norm = norm_components(&g.install_dir.to_string_lossy());
        if !norm.is_empty() && seen_install_dirs.contains(&norm) {
            return false;
        }
        if !norm.is_empty() {
            seen_install_dirs.push(norm);
        }
        for extra in &g.extra_dirs {
            let enorm = norm_components(&extra.to_string_lossy());
            if !enorm.is_empty() && !seen_install_dirs.contains(&enorm) {
                seen_install_dirs.push(enorm);
            }
        }
        true
    });

    let local_found =
        detect_local_folders(&src.local_game_roots, &xbox_pkg_roots, &seen_install_dirs);
    for g in local_found {
        if seen_store_ids.insert((g.store, g.store_id.clone())) {
            let norm = norm_components(&g.install_dir.to_string_lossy());
            if !norm.is_empty() {
                seen_install_dirs.push(norm);
            }
            out.push(g);
        }
    }

    let gcs_exes = (src.game_config_store_exes)();
    let gcs_found = detect_game_config_store(&gcs_exes, &seen_install_dirs);
    for g in gcs_found {
        if seen_store_ids.insert((g.store, g.store_id.clone())) {
            let norm = norm_components(&g.install_dir.to_string_lossy());
            if !norm.is_empty() {
                seen_install_dirs.push(norm);
            }
            out.push(g);
        }
    }

    out.sort_by_key(|a| a.title.to_lowercase());
    out
}

pub fn detect_steam(root: &Path) -> Vec<InstalledGame> {
    let mut out = Vec::new();
    let user = steam_most_recent_user(root);
    let mut libraries = Vec::new();

    if let Ok(lib_text) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
        let pairs = parse_vdf_pairs(&lib_text);
        for (k, v) in &pairs {
            if k.ends_with("/path") {
                let p = PathBuf::from(v.replace("\\\\", "\\"));
                if !libraries.contains(&p) {
                    libraries.push(p);
                }
            }
        }
    }
    if !libraries.iter().any(|p| p == root) {
        libraries.push(root.to_path_buf());
    }

    for lib in libraries {
        let apps = lib.join("steamapps");
        let Ok(rd) = std::fs::read_dir(&apps) else {
            continue;
        };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("appmanifest_") || !name.ends_with(".acf") {
                continue;
            }
            let Ok(acf) = std::fs::read_to_string(entry.path()) else {
                continue;
            };
            let pairs = parse_vdf_pairs(&acf);
            let (Some(appid), Some(title), Some(dir)) = (
                vdf_get(&pairs, "AppState/appid"),
                vdf_get(&pairs, "AppState/name"),
                vdf_get(&pairs, "AppState/installdir"),
            ) else {
                continue;
            };
            if is_steam_tool(title) {
                continue;
            }
            let install_dir = apps.join("common").join(dir);
            if !install_dir.is_dir() {
                continue;
            }
            out.push(InstalledGame {
                key: external_game_key(Store::Steam, appid),
                store: Store::Steam,
                store_id: appid.to_owned(),
                title: title.to_owned(),
                install_dir,
                extra_dirs: Vec::new(),
                launch_exes: Vec::new(),
                store_user_id: user.clone(),
            });
        }
    }
    out
}

fn is_steam_tool(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.starts_with("proton")
        || l.starts_with("steam linux runtime")
        || l.starts_with("steamworks common")
        || l.contains("redistributable")
        || l == "steam controller configs"
}

fn steam_most_recent_user(root: &Path) -> Option<String> {
    let text = std::fs::read_to_string(root.join("config/loginusers.vdf")).ok()?;
    let pairs = parse_vdf_pairs(&text);
    pairs
        .iter()
        .find(|(k, v)| k.ends_with("/MostRecent") && v == "1")
        .map(|(k, _)| {
            k.trim_end_matches("/MostRecent")
                .rsplit('/')
                .next()
                .unwrap_or("")
                .to_owned()
        })
        .filter(|s| !s.is_empty())
}

pub fn detect_epic_windows(manifests_dir: &Path) -> Vec<InstalledGame> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(manifests_dir) else {
        return out;
    };
    for entry in rd.flatten() {
        if entry.path().extension().and_then(|x| x.to_str()) != Some("item") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let (Some(app), Some(title), Some(loc)) = (
            v["AppName"].as_str(),
            v["DisplayName"].as_str(),
            v["InstallLocation"].as_str(),
        ) else {
            continue;
        };
        let install_dir = PathBuf::from(loc);
        if !install_dir.is_dir() {
            continue;
        }
        let mut launch_exes = Vec::new();
        if let Some(exe) = v["LaunchExecutable"].as_str().filter(|s| !s.is_empty()) {
            launch_exes.push(install_dir.join(exe));
        }
        out.push(InstalledGame {
            key: external_game_key(Store::Epic, app),
            store: Store::Epic,
            store_id: app.to_owned(),
            title: title.to_owned(),
            install_dir,
            extra_dirs: Vec::new(),
            launch_exes,
            store_user_id: None,
        });
    }
    out
}

pub fn detect_heroic(config_dir: &Path) -> Vec<InstalledGame> {
    let mut out = Vec::new();
    if let Ok(text) =
        std::fs::read_to_string(config_dir.join("legendaryConfig/legendary/installed.json"))
    {
        if let Ok(map) = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&text) {
            for (app, info) in map {
                let title = info["title"].as_str().unwrap_or(&app).to_owned();
                let Some(path) = info["install_path"].as_str() else {
                    continue;
                };
                let install_dir = PathBuf::from(path);
                if !install_dir.is_dir() {
                    continue;
                }
                let mut launch_exes = Vec::new();
                if let Some(exe) = info["executable"].as_str().filter(|s| !s.is_empty()) {
                    launch_exes.push(install_dir.join(exe));
                }
                out.push(InstalledGame {
                    key: external_game_key(Store::Epic, &app),
                    store: Store::Epic,
                    store_id: app,
                    title,
                    install_dir,
                    extra_dirs: Vec::new(),
                    launch_exes,
                    store_user_id: None,
                });
            }
        }
    }
    if let Ok(text) = std::fs::read_to_string(config_dir.join("gog_store/installed.json")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            let items = v["installed"]
                .as_array()
                .cloned()
                .or_else(|| v.as_array().cloned())
                .unwrap_or_default();
            for info in items {
                let Some(id) = info["appName"].as_str() else {
                    continue;
                };
                let Some(path) = info["install_path"].as_str() else {
                    continue;
                };
                let install_dir = PathBuf::from(path);
                if !install_dir.is_dir() {
                    continue;
                }
                let title = install_dir
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| id.to_owned());
                out.push(InstalledGame {
                    key: external_game_key(Store::Gog, id),
                    store: Store::Gog,
                    store_id: id.to_owned(),
                    title,
                    install_dir,
                    extra_dirs: Vec::new(),
                    launch_exes: Vec::new(),
                    store_user_id: None,
                });
            }
        }
    }
    out
}

pub fn detect_gog_windows(reg: &dyn Fn() -> Vec<(String, String, PathBuf)>) -> Vec<InstalledGame> {
    reg()
        .into_iter()
        .map(|(id, title, install_dir)| {
            let mut game = InstalledGame {
                key: external_game_key(Store::Gog, &id),
                store: Store::Gog,
                store_id: id,
                title,
                install_dir: install_dir.clone(),
                extra_dirs: Vec::new(),
                launch_exes: Vec::new(),
                store_user_id: None,
            };
            if let Some(from_info) = crate::xbox_local::detect_gog_info_in_dir(&install_dir) {
                game.launch_exes = from_info.launch_exes;
            }
            game
        })
        .collect()
}

pub fn detect_ea_windows(reg: &dyn Fn() -> Vec<(String, String, PathBuf)>) -> Vec<InstalledGame> {
    reg()
        .into_iter()
        .map(|(id, title, install_dir)| InstalledGame {
            key: external_game_key(Store::Ea, &id),
            store: Store::Ea,
            store_id: id,
            title,
            install_dir,
            extra_dirs: Vec::new(),
            launch_exes: Vec::new(),
            store_user_id: None,
        })
        .collect()
}

pub fn detect_ubisoft_windows(
    reg: &dyn Fn() -> Vec<(String, String, PathBuf)>,
) -> Vec<InstalledGame> {
    reg()
        .into_iter()
        .map(|(id, title, install_dir)| InstalledGame {
            key: external_game_key(Store::Ubisoft, &id),
            store: Store::Ubisoft,
            store_id: id,
            title,
            install_dir,
            extra_dirs: Vec::new(),
            launch_exes: Vec::new(),
            store_user_id: None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn discovers_steam_games_and_skips_proton_tools() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("steamapps/common/Hades")).unwrap();
        std::fs::create_dir_all(root.join("steamapps/common/Proton 9.0")).unwrap();
        std::fs::create_dir_all(root.join("config")).unwrap();

        std::fs::write(
            root.join("steamapps/libraryfolders.vdf"),
            format!(
                "\"libraryfolders\" {{ \"0\" {{ \"path\" \"{}\" }} }}",
                root.display().to_string().replace('\\', "\\\\")
            ),
        )
        .unwrap();
        std::fs::write(
            root.join("steamapps/appmanifest_1145360.acf"),
            "\"AppState\" { \"appid\" \"1145360\" \"name\" \"Hades\" \"installdir\" \"Hades\" }",
        )
        .unwrap();
        std::fs::write(
            root.join("steamapps/appmanifest_2805730.acf"),
            "\"AppState\" { \"appid\" \"2805730\" \"name\" \"Proton 9.0\" \"installdir\" \"Proton 9.0\" }",
        )
        .unwrap();
        std::fs::write(
            root.join("config/loginusers.vdf"),
            "\"users\" { \"76561198000000001\" { \"MostRecent\" \"1\" } }",
        )
        .unwrap();

        let games = detect_steam(root);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].key, "steam:1145360");
        assert_eq!(games[0].title, "Hades");
        assert_eq!(games[0].store_user_id.as_deref(), Some("76561198000000001"));
    }

    #[test]
    fn discovers_epic_manifest_with_launch_exe() {
        let dir = tempdir().unwrap();
        let manifests = dir.path().join("Manifests");
        let game_dir = dir.path().join("AlanWake2");
        std::fs::create_dir_all(&manifests).unwrap();
        std::fs::create_dir_all(&game_dir).unwrap();

        let item = serde_json::json!({
            "AppName": "Pepper",
            "DisplayName": "Alan Wake 2",
            "InstallLocation": game_dir.to_string_lossy(),
            "LaunchExecutable": "AlanWake2.exe"
        });
        std::fs::write(manifests.join("pepper.item"), item.to_string()).unwrap();

        let games = detect_epic_windows(&manifests);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].key, "epic:Pepper");
        assert_eq!(games[0].title, "Alan Wake 2");
        assert_eq!(games[0].launch_exes, vec![game_dir.join("AlanWake2.exe")]);
    }
}
