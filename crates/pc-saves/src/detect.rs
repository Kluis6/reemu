//! Installed-game detection (Steam, GOG, Epic) from launcher metadata on
//! Windows and Linux. Every I/O root is a parameter so the parsers can run
//! against `tests/fixtures/detect/` without a real launcher install.
//!
//! Sources:
//! - Valve KeyValues (`libraryfolders.vdf`, `appmanifest_*.acf`):
//!   <https://developer.valvesoftware.com/wiki/KeyValues>.
//! - Heroic Games Launcher config layout (`installed.json`, `GamesConfig`):
//!   <https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher>.
//! - Epic `Manifests/*.item` and `HKLM\SOFTWARE\WOW6432Node\GOG.com\Games`:
//!   not officially specified by Epic/GOG (`nao verificado oficialmente`);
//!   read defensively in read-only mode.
//!
//! Global constraint (spec D13, rule 16): detection only reads launcher
//! metadata; it never writes to the collection.

use crate::manifest::{game_key, Manifest, ManifestEntry};
use crate::placeholders::Roots;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Store {
    Steam,
    Gog,
    Epic,
}

impl Store {
    pub fn as_str(&self) -> &'static str {
        match self {
            Store::Steam => "steam",
            Store::Gog => "gog",
            Store::Epic => "epic",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Installed {
    pub store: Store,
    pub store_id: String,
    pub title: String,
    pub install_dir: PathBuf,
    /// Steam on Linux: `steamapps/compatdata/<appid>/pfx` when it exists.
    pub proton_pfx: Option<PathBuf>,
    /// Heroic: the Wine/Proton prefix from GamesConfig/<app>.json.
    pub wine_prefix: Option<PathBuf>,
    pub store_user_id: Option<String>,
}

/// Where the launchers keep their metadata on this machine. Built by
/// `discover()` in production and by hand in tests.
pub struct Sources {
    pub steam_root: Option<PathBuf>,
    pub heroic_config_dirs: Vec<PathBuf>,
    pub epic_manifests_dir: Option<PathBuf>,
    pub gog_registry: Box<dyn Fn() -> Vec<(String, String, PathBuf)> + Send + Sync>,
    pub home: PathBuf,
}

impl Sources {
    pub fn discover() -> Sources {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let steam_root = locate_steam_root(&home);
        let mut heroic = vec![
            home.join(".config/heroic"),
            home.join(".var/app/com.heroicgameslauncher.hgl/config/heroic"),
        ];
        if let Some(cfg) = dirs::config_dir() {
            heroic.push(cfg.join("heroic"));
        }
        heroic.dedup();
        let epic = std::env::var_os("ProgramData")
            .map(PathBuf::from)
            .map(|p| p.join("Epic/EpicGamesLauncher/Data/Manifests"));
        Sources {
            steam_root,
            heroic_config_dirs: heroic,
            epic_manifests_dir: epic,
            gog_registry: Box::new(gog_registry_windows),
            home,
        }
    }
}

/// Localiza a instalacao principal do Steam sem depender de crates externos:
/// no Windows le `HKCU\Software\Valve\Steam\SteamPath` /
/// `HKLM\SOFTWARE\WOW6432Node\Valve\Steam\InstallPath` e faz fallback para
/// `%ProgramFiles(x86)%\Steam`; no Linux/macOS verifica os caminhos padrao
/// documentados pela Valve / XDG / Flatpak.
fn locate_steam_root(home: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        use winreg::RegKey;

        if let Ok(hkcu) = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Software\\Valve\\Steam") {
            if let Ok(raw) = hkcu.get_value::<String, _>("SteamPath") {
                let p = PathBuf::from(raw.trim());
                if p.is_dir() {
                    return Some(p);
                }
            }
        }
        for sub in [
            "SOFTWARE\\WOW6432Node\\Valve\\Steam",
            "SOFTWARE\\Valve\\Steam",
        ] {
            if let Ok(hklm) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(sub) {
                if let Ok(raw) = hklm.get_value::<String, _>("InstallPath") {
                    let p = PathBuf::from(raw.trim());
                    if p.is_dir() {
                        return Some(p);
                    }
                }
            }
        }
        for env_key in ["ProgramFiles(x86)", "ProgramFiles"] {
            if let Some(base) = std::env::var_os(env_key) {
                let p = PathBuf::from(base).join("Steam");
                if p.is_dir() {
                    return Some(p);
                }
            }
        }
        let _ = home;
        None
    }
    #[cfg(not(windows))]
    {
        for cand in [
            home.join(".local/share/Steam"),
            home.join(".steam/steam"),
            home.join(".steam/root"),
            home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
            home.join("Library/Application Support/Steam"),
        ] {
            if cand.is_dir() {
                return Some(cand);
            }
        }
        None
    }
}

/// Every detector runs, none can take the scan down with it.
pub fn detect_all(src: &Sources) -> Vec<Installed> {
    let mut out = Vec::new();
    if let Some(root) = &src.steam_root {
        out.extend(detect_steam(root, &src.home));
    }
    for dir in &src.heroic_config_dirs {
        out.extend(detect_heroic(dir, &src.home));
    }
    if let Some(dir) = &src.epic_manifests_dir {
        out.extend(detect_epic_windows(dir));
    }
    out.extend(detect_gog_windows(&*src.gog_registry));
    // The same game found twice (Heroic and a manual Epic install) keeps one.
    let mut seen = std::collections::HashSet::new();
    out.retain(|g| seen.insert((g.store, g.store_id.clone())));
    out
}

// ---- Valve KeyValues: enough of the format for libraryfolders/appmanifest/loginusers.

/// Flattens a VDF into (path, value) pairs where path is "a/b/c". Inside a
/// quoted string, `\"` and `\\` are unescaped; any other backslash pair is
/// passed through literally (Valve's format has no other escapes).
fn vdf_pairs(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut pending: Option<String> = None;
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_str = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_str {
            match c {
                '"' => {
                    in_str = false;
                    tokens.push(std::mem::take(&mut cur));
                }
                '\\' => match chars.peek().copied() {
                    Some('"') => {
                        cur.push('"');
                        chars.next();
                    }
                    Some('\\') => {
                        cur.push('\\');
                        chars.next();
                    }
                    Some(other) => {
                        cur.push('\\');
                        cur.push(other);
                        chars.next();
                    }
                    None => cur.push('\\'),
                },
                _ => cur.push(c),
            }
        } else {
            match c {
                '"' => in_str = true,
                '{' => tokens.push("{".into()),
                '}' => tokens.push("}".into()),
                _ => {}
            }
        }
    }
    for t in tokens {
        match t.as_str() {
            "{" => {
                if let Some(k) = pending.take() {
                    stack.push(k);
                }
            }
            "}" => {
                stack.pop();
            }
            _ => match pending.take() {
                None => pending = Some(t),
                Some(k) => {
                    let mut path = stack.clone();
                    path.push(k);
                    out.push((path.join("/"), t));
                }
            },
        }
    }
    out
}

fn vdf_get<'a>(pairs: &'a [(String, String)], path: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(k, _)| k == path)
        .map(|(_, v)| v.as_str())
}

pub fn detect_steam(root: &Path, _home: &Path) -> Vec<Installed> {
    let mut out = Vec::new();
    let user = steam_user(root);
    let Ok(lib_text) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) else {
        return out;
    };
    let pairs = vdf_pairs(&lib_text);
    let mut libraries: Vec<PathBuf> = pairs
        .iter()
        .filter(|(k, _)| k.ends_with("/path"))
        .map(|(_, v)| PathBuf::from(v.replace("\\\\", "\\")))
        .collect();
    if libraries.is_empty() {
        libraries.push(root.to_path_buf());
    }
    for lib in libraries {
        let apps = lib.join("steamapps");
        let Ok(rd) = std::fs::read_dir(&apps) else {
            continue;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !name.starts_with("appmanifest_") || !name.ends_with(".acf") {
                continue;
            }
            let Ok(acf) = std::fs::read_to_string(e.path()) else {
                continue;
            };
            let p = vdf_pairs(&acf);
            let (Some(appid), Some(title), Some(dir)) = (
                vdf_get(&p, "AppState/appid"),
                vdf_get(&p, "AppState/name"),
                vdf_get(&p, "AppState/installdir"),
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
            let pfx = apps.join("compatdata").join(appid).join("pfx");
            out.push(Installed {
                store: Store::Steam,
                store_id: appid.to_string(),
                title: title.to_string(),
                install_dir,
                proton_pfx: if pfx.is_dir() { Some(pfx) } else { None },
                wine_prefix: None,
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
}

/// The most recent Steam account (loginusers.vdf `MostRecent 1`), as the
/// SteamID64 the games use for `<storeUserId>` folders. `None` when no entry
/// is marked most recent: guessing (e.g. the first `AccountName` in file
/// order) risks routing cloud saves into the wrong Steam user's folder.
fn steam_user(root: &Path) -> Option<String> {
    let text = std::fs::read_to_string(root.join("config/loginusers.vdf")).ok()?;
    let pairs = vdf_pairs(&text);
    pairs
        .iter()
        .find(|(k, v)| k.ends_with("/MostRecent") && v == "1")
        .map(|(k, _)| {
            k.trim_end_matches("/MostRecent")
                .rsplit('/')
                .next()
                .unwrap_or("")
                .to_string()
        })
        .filter(|s| !s.is_empty())
}

pub fn detect_epic_windows(manifests_dir: &Path) -> Vec<Installed> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(manifests_dir) else {
        return out;
    };
    for e in rd.flatten() {
        if e.path().extension().and_then(|x| x.to_str()) != Some("item") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(e.path()) else {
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
        out.push(Installed {
            store: Store::Epic,
            store_id: app.to_string(),
            title: title.to_string(),
            install_dir,
            proton_pfx: None,
            wine_prefix: None,
            store_user_id: None,
        });
    }
    out
}

fn heroic_prefix(config_dir: &Path, app: &str) -> Option<PathBuf> {
    let text =
        std::fs::read_to_string(config_dir.join("GamesConfig").join(format!("{app}.json"))).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let pfx = v[app]["winePrefix"].as_str()?;
    let p = PathBuf::from(pfx);
    if p.as_os_str().is_empty() {
        None
    } else {
        Some(p)
    }
}

pub fn detect_heroic(config_dir: &Path, _home: &Path) -> Vec<Installed> {
    let mut out = Vec::new();
    if let Ok(text) =
        std::fs::read_to_string(config_dir.join("legendaryConfig/legendary/installed.json"))
    {
        if let Ok(map) = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&text) {
            for (app, info) in map {
                let title = info["title"].as_str().unwrap_or(&app).to_string();
                let Some(path) = info["install_path"].as_str() else {
                    continue;
                };
                let install_dir = PathBuf::from(path);
                if !install_dir.is_dir() {
                    continue;
                }
                out.push(Installed {
                    store: Store::Epic,
                    store_id: app.clone(),
                    title,
                    install_dir,
                    proton_pfx: None,
                    wine_prefix: heroic_prefix(config_dir, &app),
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
                    .unwrap_or_else(|| id.to_string());
                out.push(Installed {
                    store: Store::Gog,
                    store_id: id.to_string(),
                    title,
                    install_dir,
                    proton_pfx: None,
                    wine_prefix: heroic_prefix(config_dir, id),
                    store_user_id: None,
                });
            }
        }
    }
    out
}

pub fn detect_gog_windows(reg: &dyn Fn() -> Vec<(String, String, PathBuf)>) -> Vec<Installed> {
    reg()
        .into_iter()
        .map(|(id, name, path)| Installed {
            store: Store::Gog,
            store_id: id,
            title: name,
            install_dir: path,
            proton_pfx: None,
            wine_prefix: None,
            store_user_id: None,
        })
        .collect()
}

/// HKLM\SOFTWARE\WOW6432Node\GOG.com\Games\<id>: gameName, path. Works with or
/// without Galaxy running. Empty on non-Windows.
#[cfg(windows)]
fn gog_registry_windows() -> Vec<(String, String, PathBuf)> {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    use winreg::RegKey;
    let mut out = Vec::new();
    let Ok(games) =
        RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\WOW6432Node\GOG.com\Games")
    else {
        return out;
    };
    for id in games.enum_keys().flatten() {
        let Ok(k) = games.open_subkey(&id) else {
            continue;
        };
        let name: String = k.get_value("gameName").unwrap_or_default();
        let path: String = k.get_value("path").unwrap_or_default();
        if name.is_empty() || path.is_empty() {
            continue;
        }
        let p = PathBuf::from(path);
        if p.is_dir() {
            out.push((id, name, p));
        }
    }
    out
}

#[cfg(not(windows))]
fn gog_registry_windows() -> Vec<(String, String, PathBuf)> {
    Vec::new()
}

// ---- Matching (spec Task 3.4) and roots (spec Task 3.3).

pub struct Matched<'m> {
    pub installed: Installed,
    pub name: &'m str,
    pub entry: &'m ManifestEntry,
    pub key: String,
}

pub enum MatchOutcome<'m> {
    Matched(Matched<'m>),
    NoMatch(Installed),
}

pub fn match_installed<'m>(
    m: &'m Manifest,
    i: Installed,
    overrides: &HashMap<String, String>,
) -> MatchOutcome<'m> {
    let override_key = format!("{}:{}", i.store.as_str(), i.store_id);
    let hit: Option<(&str, &ManifestEntry)> = if let Some(name) = overrides.get(&override_key) {
        m.entries
            .get_key_value(name.as_str())
            .map(|(k, v)| (k.as_str(), v))
    } else {
        match i.store {
            Store::Steam => i.store_id.parse::<u64>().ok().and_then(|id| m.by_steam(id)),
            Store::Gog => i.store_id.parse::<u64>().ok().and_then(|id| m.by_gog(id)),
            Store::Epic => None,
        }
        .or_else(|| {
            i.install_dir
                .file_name()
                .and_then(|d| m.by_install_dir(&d.to_string_lossy()))
        })
        .or_else(|| m.by_title(&i.title))
    };
    match hit {
        Some((name, entry)) => MatchOutcome::Matched(Matched {
            key: game_key(name, entry),
            installed: i,
            name,
            entry,
        }),
        None => MatchOutcome::NoMatch(i),
    }
}

/// Which placeholder roots apply to this install: native Windows, a Proton
/// prefix (Steam compatdata or Heroic's Wine prefix on Linux), or native Linux.
pub fn roots_for(i: &Installed, _entry: &ManifestEntry) -> Roots {
    if cfg!(windows) {
        return Roots::windows_native(
            i.install_dir.clone(),
            Some(i.store_id.clone()),
            i.store_user_id.clone(),
        );
    }
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    non_windows_roots(i, home)
}

/// The Proton-vs-native-Linux decision on its own, independent of
/// `cfg!(windows)`: a Proton prefix (Steam `compatdata/<appid>/pfx` or
/// Heroic's Wine prefix) wins when present, a native Linux build otherwise.
/// Kept pure so it can be exercised by a test on any host OS, including one
/// built for Windows.
fn non_windows_roots(i: &Installed, home: PathBuf) -> Roots {
    let store_game_id = Some(i.store_id.clone());
    if let Some(pfx) = i.proton_pfx.clone().or_else(|| i.wine_prefix.clone()) {
        return Roots::proton(
            i.install_dir.clone(),
            pfx,
            home,
            store_game_id,
            i.store_user_id.clone(),
        );
    }
    Roots::linux_native(
        i.install_dir.clone(),
        home,
        store_game_id,
        i.store_user_id.clone(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn materialise(dir: &TempDir, rel: &str, template: &str) -> PathBuf {
        let root = dir.path().to_string_lossy().replace('\\', "/");
        let body = template
            .replace("__ROOT__", &root)
            .replace("__HOME__", &root);
        let p = dir.path().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, body).unwrap();
        p
    }

    fn fixture(name: &str) -> String {
        fs::read_to_string(concat_path(name)).unwrap()
    }
    fn concat_path(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/detect")
            .join(name)
    }

    #[test]
    fn steam_games_come_with_user_id_and_proton_prefix_when_present() {
        let d = TempDir::new().unwrap();
        materialise(
            &d,
            "steam/steamapps/libraryfolders.vdf",
            &fixture("steam/steamapps/libraryfolders.vdf").replace("__ROOT__", "__ROOT__/steam"),
        );
        materialise(
            &d,
            "steam/steamapps/appmanifest_1091500.acf",
            &fixture("steam/steamapps/appmanifest_1091500.acf"),
        );
        materialise(
            &d,
            "steam/config/loginusers.vdf",
            &fixture("steam/config/loginusers.vdf"),
        );
        fs::create_dir_all(d.path().join("steam/steamapps/common/Cyberpunk 2077")).unwrap();
        let found = detect_steam(&d.path().join("steam"), d.path());
        assert_eq!(found.len(), 1);
        let g = &found[0];
        assert_eq!(g.store, Store::Steam);
        assert_eq!(g.store_id, "1091500");
        assert_eq!(g.title, "Cyberpunk 2077");
        assert!(g.install_dir.ends_with("Cyberpunk 2077"));
        assert_eq!(
            g.store_user_id.as_deref(),
            Some("76561198012345"),
            "MostRecent wins"
        );
        assert!(g.proton_pfx.is_none());
        fs::create_dir_all(
            d.path()
                .join("steam/steamapps/compatdata/1091500/pfx/drive_c"),
        )
        .unwrap();
        let found = detect_steam(&d.path().join("steam"), d.path());
        assert!(found[0]
            .proton_pfx
            .as_ref()
            .unwrap()
            .ends_with("compatdata/1091500/pfx"));
    }

    #[test]
    fn epic_windows_reads_item_manifests() {
        let d = TempDir::new().unwrap();
        materialise(&d, "epic/Manifests/Kena.item", &fixture("epic/Kena.item"));
        fs::create_dir_all(d.path().join("Epic Games/Kena")).unwrap();
        let found = detect_epic_windows(&d.path().join("epic/Manifests"));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].store, Store::Epic);
        assert_eq!(found[0].store_id, "Kinglet");
        assert_eq!(found[0].title, "Kena: Bridge of Spirits");
        assert!(found[0].install_dir.ends_with("Kena"));
    }

    #[test]
    fn heroic_reads_legendary_and_gog_with_prefixes_from_games_config() {
        let d = TempDir::new().unwrap();
        for f in [
            "heroic/legendaryConfig/legendary/installed.json",
            "heroic/gog_store/installed.json",
            "heroic/GamesConfig/Kinglet.json",
            "heroic/GamesConfig/1423049311.json",
        ] {
            materialise(&d, f, &fixture(f));
        }
        fs::create_dir_all(d.path().join("Games/Heroic/Kena")).unwrap();
        fs::create_dir_all(d.path().join("Games/Heroic/Cyberpunk 2077")).unwrap();
        let mut found = detect_heroic(&d.path().join("heroic"), d.path());
        found.sort_by(|a, b| a.title.cmp(&b.title));
        assert_eq!(found.len(), 2);
        let cp = found.iter().find(|g| g.store == Store::Gog).unwrap();
        assert_eq!(cp.store_id, "1423049311");
        assert!(
            cp.wine_prefix
                .as_ref()
                .unwrap()
                .ends_with("Prefixes/default/Cyberpunk 2077"),
            "prefix read from GamesConfig, never guessed"
        );
        let kena = found.iter().find(|g| g.store == Store::Epic).unwrap();
        assert_eq!(kena.store_id, "Kinglet");
        assert!(kena
            .wine_prefix
            .as_ref()
            .unwrap()
            .ends_with("Prefixes/default/Kena"));
    }

    #[test]
    fn gog_windows_uses_the_registry_reader() {
        let reg = || {
            vec![(
                "1423049311".to_string(),
                "Cyberpunk 2077".to_string(),
                PathBuf::from(r"D:\GOG Games\Cyberpunk 2077"),
            )]
        };
        let found = detect_gog_windows(&reg);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].store, Store::Gog);
        assert_eq!(found[0].store_id, "1423049311");
    }

    #[test]
    fn a_corrupt_launcher_file_skips_that_store_only() {
        let d = TempDir::new().unwrap();
        materialise(&d, "epic/Manifests/Broken.item", "{ not json");
        materialise(&d, "epic/Manifests/Kena.item", &fixture("epic/Kena.item"));
        fs::create_dir_all(d.path().join("Epic Games/Kena")).unwrap();
        assert_eq!(
            detect_epic_windows(&d.path().join("epic/Manifests")).len(),
            1
        );
        let src = Sources {
            steam_root: Some(d.path().join("nowhere")),
            heroic_config_dirs: vec![d.path().join("nowhere")],
            epic_manifests_dir: Some(d.path().join("epic/Manifests")),
            gog_registry: Box::new(Vec::new),
            home: d.path().to_path_buf(),
        };
        assert_eq!(
            detect_all(&src).len(),
            1,
            "missing Steam and Heroic never abort the scan"
        );
    }

    #[test]
    fn matching_prefers_ids_then_install_dir_then_title_and_honours_overrides() {
        let m =
            Manifest::parse_json(include_bytes!("../tests/fixtures/manifest_small.json")).unwrap();
        let steam = Installed {
            store: Store::Steam,
            store_id: "1091500".into(),
            title: "CYBERPUNK 2077".into(),
            install_dir: PathBuf::from("/g/Cyberpunk 2077"),
            proton_pfx: None,
            wine_prefix: None,
            store_user_id: None,
        };
        match match_installed(&m, steam, &HashMap::new()) {
            MatchOutcome::Matched(x) => {
                assert_eq!(x.name, "Cyberpunk 2077");
                assert_eq!(x.key, "steam:1091500");
            }
            _ => panic!("steam id must match"),
        }
        let epic = Installed {
            store: Store::Epic,
            store_id: "Kinglet".into(),
            title: "Kena: Bridge of Spirits".into(),
            install_dir: PathBuf::from("/g/Kena"),
            proton_pfx: None,
            wine_prefix: None,
            store_user_id: None,
        };
        match match_installed(&m, epic.clone(), &HashMap::new()) {
            MatchOutcome::Matched(x) => {
                assert_eq!(x.name, "Kena: Bridge of Spirits");
                assert_eq!(x.key, "title:kena-bridge-of-spirits");
            }
            _ => panic!("epic install dir must match"),
        }
        let unknown = Installed {
            store: Store::Epic,
            store_id: "Zzz".into(),
            title: "Zzz Game".into(),
            install_dir: PathBuf::from("/g/ZzzFolder"),
            proton_pfx: None,
            wine_prefix: None,
            store_user_id: None,
        };
        assert!(matches!(
            match_installed(&m, unknown.clone(), &HashMap::new()),
            MatchOutcome::NoMatch(_)
        ));
        let mut overrides = HashMap::new();
        overrides.insert("epic:Zzz".to_string(), "Stardew Valley".to_string());
        match match_installed(&m, unknown, &overrides) {
            MatchOutcome::Matched(x) => assert_eq!(x.key, "steam:413150"),
            _ => panic!("a manual pick must win"),
        }
    }

    #[test]
    fn steam_user_is_none_without_a_most_recent_entry() {
        let d = TempDir::new().unwrap();
        materialise(
            &d,
            "steam/config/loginusers.vdf",
            &fixture("steam/config/loginusers_no_most_recent.vdf"),
        );
        assert_eq!(
            steam_user(&d.path().join("steam")),
            None,
            "no entry is marked MostRecent, so guessing the first AccountName is refused"
        );
    }

    #[test]
    fn vdf_reader_handles_escaped_quotes() {
        let text = "\"AppState\"\n{\n\t\"appid\"\t\t\"1091500\"\n\t\"name\"\t\t\"Cyber\\\"punk\\\" 2077\"\n\t\"installdir\"\t\t\"Cyberpunk 2077\"\n}\n";
        let pairs = vdf_pairs(text);
        assert_eq!(
            vdf_get(&pairs, "AppState/name"),
            Some("Cyber\"punk\" 2077"),
            "escaped quotes inside a value must not shift later tokens"
        );
        assert_eq!(vdf_get(&pairs, "AppState/appid"), Some("1091500"));
        assert_eq!(
            vdf_get(&pairs, "AppState/installdir"),
            Some("Cyberpunk 2077")
        );
    }

    #[test]
    fn a_malformed_libraryfolders_yields_no_steam_games() {
        let d = TempDir::new().unwrap();
        // Truncated mid-file: braces opened for "libraryfolders" and "0" are
        // never closed, and the "path" value's opening quote is never closed
        // either (a stray, dangling quote).
        materialise(
            &d,
            "steam/steamapps/libraryfolders.vdf",
            "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"",
        );
        assert_eq!(
            detect_steam(&d.path().join("steam"), d.path()).len(),
            0,
            "a truncated VDF must not panic and must not surface partial games"
        );

        // Other stores keep working even though Steam's library list is corrupt.
        materialise(&d, "epic/Manifests/Kena.item", &fixture("epic/Kena.item"));
        fs::create_dir_all(d.path().join("Epic Games/Kena")).unwrap();
        let src = Sources {
            steam_root: Some(d.path().join("steam")),
            heroic_config_dirs: vec![d.path().join("nowhere")],
            epic_manifests_dir: Some(d.path().join("epic/Manifests")),
            gog_registry: Box::new(Vec::new),
            home: d.path().to_path_buf(),
        };
        assert_eq!(
            detect_all(&src).len(),
            1,
            "a corrupt Steam library does not stop the other detectors"
        );
    }

    #[cfg(windows)]
    #[test]
    fn roots_for_uses_windows_native_for_a_detected_steam_game() {
        use crate::placeholders::Os;
        let d = TempDir::new().unwrap();
        materialise(
            &d,
            "steam/steamapps/libraryfolders.vdf",
            &fixture("steam/steamapps/libraryfolders.vdf").replace("__ROOT__", "__ROOT__/steam"),
        );
        materialise(
            &d,
            "steam/steamapps/appmanifest_1091500.acf",
            &fixture("steam/steamapps/appmanifest_1091500.acf"),
        );
        materialise(
            &d,
            "steam/config/loginusers.vdf",
            &fixture("steam/config/loginusers.vdf"),
        );
        fs::create_dir_all(d.path().join("steam/steamapps/common/Cyberpunk 2077")).unwrap();
        let installed = detect_steam(&d.path().join("steam"), d.path())
            .into_iter()
            .next()
            .unwrap();
        let entry = ManifestEntry::default();
        let roots = roots_for(&installed, &entry);
        assert_eq!(roots.os, Os::Windows);
        assert_eq!(roots.install_dir, installed.install_dir);
        assert_eq!(roots.store_game_id.as_deref(), Some("1091500"));
        assert_eq!(roots.store_user_id.as_deref(), Some("76561198012345"));
    }

    #[test]
    fn non_windows_roots_chooses_proton_only_when_a_compatdata_pfx_is_present() {
        use crate::placeholders::Os;
        let installed = Installed {
            store: Store::Steam,
            store_id: "1091500".into(),
            title: "Cyberpunk 2077".into(),
            install_dir: PathBuf::from(
                "/home/deck/.local/share/Steam/steamapps/common/Cyberpunk 2077",
            ),
            proton_pfx: Some(PathBuf::from(
                "/home/deck/.local/share/Steam/steamapps/compatdata/1091500/pfx",
            )),
            wine_prefix: None,
            store_user_id: Some("76561198012345".into()),
        };
        let roots = non_windows_roots(&installed, PathBuf::from("/home/deck"));
        assert_eq!(roots.os, Os::Proton);
        assert!(roots
            .win_documents
            .starts_with("/home/deck/.local/share/Steam/steamapps/compatdata/1091500/pfx"));

        let mut native = installed;
        native.proton_pfx = None;
        let roots = non_windows_roots(&native, PathBuf::from("/home/deck"));
        assert_eq!(roots.os, Os::Linux);
    }
}
