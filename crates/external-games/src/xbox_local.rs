//! Descoberta de jogos do Xbox App / Microsoft Store (`MicrosoftGame.Config`,
//! `.GamingRoot` e `GamingServices`), manifestos locais `goggame-*.info`,
//! Riot Games, Registro `Uninstall` (Battle.net / GOG offline) e mapeamento de
//! pastas locais de jogos e `GameConfigStore` do Windows.
//!
//! Fontes oficiais consultadas e itens sem especificação pública formal:
//! - Esquema XML `MicrosoftGame.config` (`<Identity>`, `<StoreId>`,
//!   `<ExecutableList>`, `<ShellVisuals>`) e `gamelaunchhelper.exe` no GDK:
//!   Microsoft Learn, *MicrosoftGame.config overview* e *Element reference*,
//!   <https://learn.microsoft.com/en-us/gaming/gdk/docs/gdk-dev/pc-dev/tutorials/pc-tutorial-mgc>
//!   e <https://learn.microsoft.com/en-us/gaming/gdk/_content/gc/reference/system/xgame/microsoftgameconfig/microsoftgameconfig-nav>.
//! - Chaves `Uninstall` do Windows (`DisplayName`, `InstallLocation`,
//!   `WOW6432Node`): Microsoft Learn,
//!   <https://learn.microsoft.com/en-us/windows/win32/msi/uninstall-registry-key>,
//!   e `Inno Setup: App Path` na documentação oficial do Inno Setup:
//!   <https://jrsoftware.org/ishelp/>.
//! - Cabeçalho binário `<Unidade>:\.GamingRoot` (`RGBX\x01\x00\x00\x00` +
//!   destino UTF-16LE) e chave `HKLM\SOFTWARE\Microsoft\GamingServices\PackageRepository\Root`:
//!   **não verificado oficialmente** (a Microsoft não publica especificação
//!   pública formal desses artefatos internos do Gaming Services; leitura
//!   defensiva validada pela presença real de `MicrosoftGame.config`).
//! - Manifestos locais `goggame-<id>.info` (GOG), `%ProgramData%\Riot Games\Metadata\*\*.yaml`
//!   (Riot Client) e `HKCU\System\GameConfigStore\Children` (Windows Game Bar):
//!   **não verificado oficialmente** (formatos internos sem especificação
//!   pública formal dos fabricantes; lidos de forma tolerante e validados por
//!   assinatura real de executável/engine no disco).

use crate::discover::{external_game_key, InstalledGame, Store};
use crate::matcher::{is_ignored_process_name, norm_components};
use crate::win_registry::UninstallEntry;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

const GAMING_ROOT_MAGIC: &[u8; 8] = b"RGBX\x01\x00\x00\x00";

/// Pastas típicas de ROMs, BIOS, saves, emuladores ou utilitários que não devem
/// ser tratadas como um jogo nativo de PC ao varrer diretórios gerais como `D:\games`.
const NON_PC_GAME_FOLDER_NAMES: &[&str] = &[
    "3do",
    "3ds",
    "amiga",
    "amstrad",
    "arcade",
    "atari",
    "atari2600",
    "atari5200",
    "atari7800",
    "atarilynx",
    "bios",
    "c64",
    "captures",
    "cdi",
    "channelf",
    "coleco",
    "colecovision",
    "commonredist",
    "config",
    "directx",
    "disc",
    "dos",
    "downloads",
    "dreamcast",
    "fbneo",
    "fds",
    "gamecube",
    "gamegear",
    "gamesave",
    "gb",
    "gba",
    "gbc",
    "gc",
    "genesis",
    "gg",
    "intellivision",
    "jaguar",
    "lynx",
    "mame",
    "maps",
    "mastersystem",
    "md",
    "megacd",
    "megadrive",
    "mods",
    "msx",
    "msx2",
    "n64",
    "naomi",
    "nds",
    "neogeo",
    "neogeocd",
    "nes",
    "ngp",
    "ngpc",
    "odyssey2",
    "pcengine",
    "pcenginecd",
    "pce",
    "pico8",
    "pokemini",
    "ps1",
    "ps2",
    "ps3",
    "ps4",
    "psp",
    "psvita",
    "psx",
    "redist",
    "roms",
    "saturn",
    "saves",
    "savestates",
    "screenshots",
    "scummvm",
    "segacd",
    "sg1000",
    "shaders",
    "sinclair",
    "sms",
    "snes",
    "states",
    "steamworks shared",
    "supergrafx",
    "supervision",
    "switch",
    "system",
    "temp",
    "tmp",
    "tools",
    "vectrex",
    "virtualboy",
    "wii",
    "wiiu",
    "wonderswan",
    "xbox360",
    "zmachine",
    "zxspectrum",
];

const EMULATOR_OR_TOOL_PREFIXES: &[&str] = &[
    "antigravity",
    "ares",
    "bizhawk",
    "blastem",
    "bsnes",
    "cemu",
    "citra",
    "desmume",
    "dolphin",
    "dosbox",
    "duckstation",
    "epicgameslauncher",
    "flycast",
    "galaxyclient",
    "kega",
    "kronos",
    "launchbox",
    "mame",
    "mednafen",
    "melonds",
    "mesen",
    "mgba",
    "mupen64",
    "openmsx",
    "pcsx2",
    "playnite",
    "ppsspp",
    "project64",
    "redream",
    "reemu",
    "retroarch",
    "retrobat",
    "rpcs3",
    "ryujinx",
    "sameboy",
    "scummvm",
    "shadps4",
    "snes9x",
    "steam",
    "stella",
    "vice",
    "vita3k",
    "xemu",
    "xenia",
    "yuzu",
];

/// Decodifica `<Unidade>:\.GamingRoot` (`RGBX\x01\x00\x00\x00` + nome relativo em UTF-16LE).
pub fn parse_gaming_root(bytes: &[u8], drive_root: &Path) -> Option<PathBuf> {
    if bytes.len() < 10 || &bytes[..8] != GAMING_ROOT_MAGIC {
        return None;
    }
    let payload = &bytes[8..];
    let mut units = Vec::with_capacity(payload.len() / 2);
    for chunk in payload.chunks_exact(2) {
        let u = u16::from_le_bytes([chunk[0], chunk[1]]);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    let rel = String::from_utf16_lossy(&units)
        .trim()
        .trim_matches(['\\', '/'])
        .to_owned();
    if rel.is_empty() {
        return None;
    }
    Some(drive_root.join(rel))
}

/// Descobre raízes padrões do Xbox App e pastas comuns de jogos locais nos discos.
pub fn discover_default_game_roots(home: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut xbox_roots = Vec::new();
    let mut local_roots = Vec::new();

    #[cfg(windows)]
    {
        for letter in b'A'..=b'Z' {
            let drive_str = format!("{}:\\", letter as char);
            let drive = Path::new(&drive_str);
            if !drive.is_dir() {
                continue;
            }
            let gaming_root_file = drive.join(".GamingRoot");
            if let Ok(bytes) = std::fs::read(&gaming_root_file) {
                if let Some(target) = parse_gaming_root(&bytes, drive) {
                    if target.is_dir() {
                        push_unique_dir(&mut xbox_roots, target.clone());
                        push_unique_dir(&mut local_roots, target);
                    }
                }
            }
            let xbox_games_dir = drive.join("XboxGames");
            if xbox_games_dir.is_dir() {
                push_unique_dir(&mut xbox_roots, xbox_games_dir.clone());
                push_unique_dir(&mut local_roots, xbox_games_dir);
            }
            for cand in ["Games", "Game", "PC Games", "GOG Games"] {
                let p = drive.join(cand);
                if p.is_dir() {
                    push_unique_dir(&mut local_roots, p);
                }
            }
        }
    }

    for cand in ["Games", "PC Games", "GOG Games"] {
        let p = home.join(cand);
        if p.is_dir() {
            push_unique_dir(&mut local_roots, p);
        }
    }

    (xbox_roots, local_roots)
}

fn push_unique_dir(list: &mut Vec<PathBuf>, cand: PathBuf) {
    let cand_norm = norm_components(&cand.to_string_lossy());
    if !cand_norm.is_empty()
        && !list
            .iter()
            .any(|p| norm_components(&p.to_string_lossy()) == cand_norm)
    {
        list.push(cand);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MicrosoftGameConfig {
    pub identity_name: Option<String>,
    pub store_id: Option<String>,
    pub display_name: Option<String>,
    pub executables: Vec<String>,
}

fn unescape_xml(raw: &str) -> String {
    raw.replace("&amp;", "&")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

fn strip_xml_comments(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start + 4..].find("-->") {
            rest = &rest[start + 4 + end + 3..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn extract_tag_blocks<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let lower = xml.to_ascii_lowercase();
    let needle = format!("<{}", tag.to_ascii_lowercase());
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find(&needle) {
        let start = pos + rel;
        let after_name = start + needle.len();
        let valid_boundary = xml[after_name..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_whitespace() || c == '>' || c == '/');
        if !valid_boundary {
            pos = after_name;
            continue;
        }
        if let Some(close_rel) = xml[after_name..].find('>') {
            let end = after_name + close_rel + 1;
            out.push(&xml[start..end]);
            pos = end;
        } else {
            break;
        }
    }
    out
}

fn extract_attr(tag_open: &str, attr_name: &str) -> Option<String> {
    let lower = tag_open.to_ascii_lowercase();
    let target = attr_name.to_ascii_lowercase();
    let bytes = tag_open.as_bytes();
    let lower_bytes = lower.as_bytes();
    let mut i = 0;
    while i < lower_bytes.len() {
        if lower_bytes[i..].starts_with(target.as_bytes()) {
            let prev_ok = i == 0 || lower_bytes[i - 1].is_ascii_whitespace();
            let mut j = i + target.len();
            while j < lower_bytes.len() && lower_bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if prev_ok && j < lower_bytes.len() && lower_bytes[j] == b'=' {
                j += 1;
                while j < lower_bytes.len() && lower_bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let quote = bytes[j];
                    let val_start = j + 1;
                    if let Some(end_rel) = bytes[val_start..].iter().position(|&b| b == quote) {
                        let raw = &tag_open[val_start..val_start + end_rel];
                        let clean = unescape_xml(raw).trim().to_owned();
                        if !clean.is_empty() {
                            return Some(clean);
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn extract_element_text(xml: &str, tag: &str) -> Option<String> {
    let lower = xml.to_ascii_lowercase();
    let open = format!("<{}>", tag.to_ascii_lowercase());
    let close = format!("</{}>", tag.to_ascii_lowercase());
    let start = lower.find(&open)? + open.len();
    let end = start + lower[start..].find(&close)?;
    let clean = unescape_xml(xml[start..end].trim());
    if clean.is_empty() {
        None
    } else {
        Some(clean)
    }
}

pub fn parse_microsoft_game_config(xml: &str) -> Option<MicrosoftGameConfig> {
    let cleaned = strip_xml_comments(xml);
    let identity_name = extract_tag_blocks(&cleaned, "Identity")
        .into_iter()
        .find_map(|b| extract_attr(b, "Name"));
    let store_id = extract_element_text(&cleaned, "StoreId");
    let display_name = extract_tag_blocks(&cleaned, "ShellVisuals")
        .into_iter()
        .find_map(|b| extract_attr(b, "DefaultDisplayName"))
        .filter(|d| !d.to_ascii_lowercase().starts_with("ms-resource:"));

    let mut executables = Vec::new();
    for block in extract_tag_blocks(&cleaned, "Executable") {
        if let Some(exe) = extract_attr(block, "Name") {
            let file_name = Path::new(&exe)
                .file_name()
                .unwrap_or_else(|| OsStr::new(&exe));
            if !is_ignored_process_name(file_name) && !executables.contains(&exe) {
                executables.push(exe);
            }
        }
    }

    if identity_name.is_none() && store_id.is_none() && executables.is_empty() {
        return None;
    }

    Some(MicrosoftGameConfig {
        identity_name,
        store_id,
        display_name,
        executables,
    })
}

fn find_file_case_insensitive(dir: &Path, target_lower: &str) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    for entry in rd.flatten() {
        if entry.file_type().is_ok_and(|t| t.is_file())
            && entry.file_name().to_string_lossy().to_ascii_lowercase() == target_lower
        {
            return Some(entry.path());
        }
    }
    None
}

fn find_exe_recursive(root: &Path, target_file_lower: &str, max_depth: usize) -> Option<PathBuf> {
    if max_depth == 0 {
        return None;
    }
    let rd = std::fs::read_dir(root).ok()?;
    let mut subdirs = Vec::new();
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_file()
            && entry.file_name().to_string_lossy().to_ascii_lowercase() == target_file_lower
        {
            return Some(entry.path());
        } else if ft.is_dir() {
            subdirs.push(entry.path());
        }
    }
    for sub in subdirs {
        if let Some(hit) = find_exe_recursive(&sub, target_file_lower, max_depth - 1) {
            return Some(hit);
        }
    }
    None
}

fn collect_unreal_shipping_exes(root: &Path, max_depth: usize, out: &mut Vec<PathBuf>) {
    if max_depth == 0 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(root) else {
        return;
    };
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let p = entry.path();
        if ft.is_file() {
            let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if lower.ends_with("-shipping.exe") && !out.contains(&p) {
                out.push(p);
            }
        } else if ft.is_dir() {
            collect_unreal_shipping_exes(&p, max_depth - 1, out);
        }
    }
}

pub fn detect_xbox_in_game_dir(
    game_dir: &Path,
    pkg_roots: &[(String, PathBuf)],
) -> Option<InstalledGame> {
    let content_dir = game_dir.join("Content");
    let (cfg_base, cfg_path) = if content_dir.is_dir() {
        if let Some(p) = find_file_case_insensitive(&content_dir, "microsoftgame.config") {
            (content_dir, p)
        } else {
            let p = find_file_case_insensitive(game_dir, "microsoftgame.config")?;
            (game_dir.to_path_buf(), p)
        }
    } else {
        let p = find_file_case_insensitive(game_dir, "microsoftgame.config")?;
        (game_dir.to_path_buf(), p)
    };

    let xml = std::fs::read_to_string(&cfg_path).ok()?;
    let parsed = parse_microsoft_game_config(&xml)?;

    let folder_title = game_dir
        .file_name()
        .map(|s| s.to_string_lossy().trim().to_owned())
        .filter(|s| !s.is_empty())?;
    if is_non_pc_game_folder_name(&folder_title) {
        return None;
    }

    let store_id = parsed
        .store_id
        .clone()
        .or_else(|| parsed.identity_name.clone())
        .unwrap_or_else(|| folder_title.clone());
    let title = parsed.display_name.unwrap_or(folder_title);

    let mut extra_dirs = Vec::new();
    if let Some(id_lower) = parsed
        .identity_name
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
    {
        for (pkg_id, pkg_path) in pkg_roots {
            if pkg_id == &id_lower && !extra_dirs.contains(pkg_path) {
                extra_dirs.push(pkg_path.clone());
            }
        }
    }

    let mut launch_exes = Vec::new();
    for exe_rel in &parsed.executables {
        let normalized_rel = exe_rel.replace('\\', "/");
        let direct = cfg_base.join(&normalized_rel);
        if direct.is_file() {
            launch_exes.push(direct);
        } else if let Some(base_name) = Path::new(&normalized_rel)
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
        {
            if let Some(found) = find_exe_recursive(&cfg_base, &base_name, 4) {
                launch_exes.push(found);
            } else {
                // Mantém o caminho esperado mesmo se o WindowsApps proteger a leitura direta.
                launch_exes.push(direct);
            }
        }
        for pkg_dir in &extra_dirs {
            let redirected = pkg_dir.join(&normalized_rel);
            if !launch_exes.contains(&redirected) {
                launch_exes.push(redirected);
            }
        }
    }
    collect_unreal_shipping_exes(&cfg_base, 4, &mut launch_exes);

    Some(InstalledGame {
        key: external_game_key(Store::Xbox, &store_id),
        store: Store::Xbox,
        store_id,
        title,
        install_dir: game_dir.to_path_buf(),
        extra_dirs,
        launch_exes,
        store_user_id: None,
    })
}

pub fn detect_xbox(roots: &[PathBuf], pkg_roots: &[(String, PathBuf)]) -> Vec<InstalledGame> {
    let mut out = Vec::new();
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in rd.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                if let Some(game) = detect_xbox_in_game_dir(&entry.path(), pkg_roots) {
                    out.push(game);
                }
            }
        }
    }
    out
}

/// Detecta um jogo instalado do GOG pelo manifesto local `goggame-<id>.info`
/// presente na pasta (cobre instaladores offline do GOG e pastas movidas sem chave no Registro).
pub fn detect_gog_info_in_dir(game_dir: &Path) -> Option<InstalledGame> {
    let rd = std::fs::read_dir(game_dir).ok()?;
    for entry in rd.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let fname = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if !fname.starts_with("goggame-") || !fname.ends_with(".info") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let Some(game_id) = v["gameId"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let title = v["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                game_dir
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
            })?;

        let mut launch_exes = Vec::new();
        if let Some(tasks) = v["playTasks"].as_array() {
            for task in tasks {
                let category = task["category"].as_str().unwrap_or("game");
                let is_primary = task["isPrimary"].as_bool().unwrap_or(false);
                if category != "game" && !is_primary {
                    continue;
                }
                if let Some(rel_path) = task["path"].as_str().filter(|s| !s.is_empty()) {
                    let exe_path = game_dir.join(rel_path.replace('\\', "/"));
                    if let Some(name) = exe_path.file_name() {
                        if !is_ignored_process_name(name) && !launch_exes.contains(&exe_path) {
                            launch_exes.push(exe_path);
                        }
                    }
                }
            }
        }

        return Some(InstalledGame {
            key: external_game_key(Store::Gog, game_id),
            store: Store::Gog,
            store_id: game_id.to_owned(),
            title,
            install_dir: game_dir.to_path_buf(),
            extra_dirs: Vec::new(),
            launch_exes,
            store_user_id: None,
        });
    }
    None
}

/// Detecta jogos da Riot Games via `%ProgramData%\Riot Games\Metadata\*\*.live.product_settings.yaml`.
pub fn detect_riot(metadata_dir: &Path) -> Vec<InstalledGame> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(metadata_dir) else {
        return out;
    };
    for entry in rd.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let product_folder = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if product_folder.contains("riot_client") || product_folder == "riot client" {
            continue;
        }
        let Ok(files) = std::fs::read_dir(entry.path()) else {
            continue;
        };
        for file in files.flatten() {
            let fname = file.file_name().to_string_lossy().to_ascii_lowercase();
            if !fname.ends_with(".yaml") && !fname.ends_with(".yml") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(file.path()) else {
                continue;
            };
            let Some(install_raw) = extract_yaml_scalar(&text, "product_install_full_path") else {
                continue;
            };
            let install_dir = PathBuf::from(install_raw);
            if !install_dir.is_dir() {
                continue;
            }
            let base_id = product_folder
                .split('.')
                .next()
                .unwrap_or(&product_folder)
                .trim()
                .to_owned();
            if base_id.is_empty() {
                continue;
            }
            let title = match base_id.as_str() {
                "valorant" => "VALORANT".to_owned(),
                "league_of_legends" => "League of Legends".to_owned(),
                "bacon" => "Legends of Runeterra".to_owned(),
                "lion" => "2XKO".to_owned(),
                _ => install_dir
                    .parent()
                    .and_then(|p| p.file_name())
                    .or_else(|| install_dir.file_name())
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| base_id.clone()),
            };
            out.push(InstalledGame {
                key: external_game_key(Store::Riot, &base_id),
                store: Store::Riot,
                store_id: base_id,
                title,
                install_dir,
                extra_dirs: Vec::new(),
                launch_exes: Vec::new(),
                store_user_id: None,
            });
            break;
        }
    }
    out
}

fn extract_yaml_scalar(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(key) {
            let rest = rest.trim_start();
            if let Some(val) = rest.strip_prefix(':') {
                let clean = val.trim().trim_matches(['"', '\'']).trim();
                if !clean.is_empty() {
                    return Some(clean.to_owned());
                }
            }
        }
    }
    None
}

/// Extrai jogos da Battle.net e instaladores offline do GOG a partir das chaves `Uninstall`.
pub fn detect_uninstall_entries(entries: &[UninstallEntry]) -> Vec<InstalledGame> {
    let mut out = Vec::new();
    for entry in entries {
        if !entry.install_location.is_dir() {
            continue;
        }
        if let Some(gog) = detect_gog_info_in_dir(&entry.install_location) {
            out.push(gog);
            continue;
        }
        if let Some(gog_id) = entry.key_name.strip_suffix("_is1") {
            if !gog_id.is_empty() && gog_id.chars().all(|c| c.is_ascii_digit()) {
                out.push(InstalledGame {
                    key: external_game_key(Store::Gog, gog_id),
                    store: Store::Gog,
                    store_id: gog_id.to_owned(),
                    title: entry.display_name.clone(),
                    install_dir: entry.install_location.clone(),
                    extra_dirs: Vec::new(),
                    launch_exes: Vec::new(),
                    store_user_id: None,
                });
                continue;
            }
        }
        let pub_lower = entry
            .publisher
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase();
        if pub_lower.contains("blizzard entertainment") {
            let name_lower = entry.display_name.to_ascii_lowercase();
            if name_lower == "battle.net" || name_lower.contains("blizzard battle.net") {
                continue;
            }
            let store_id = entry.key_name.trim().to_owned();
            out.push(InstalledGame {
                key: external_game_key(Store::Battlenet, &store_id),
                store: Store::Battlenet,
                store_id,
                title: entry.display_name.clone(),
                install_dir: entry.install_location.clone(),
                extra_dirs: Vec::new(),
                launch_exes: Vec::new(),
                store_user_id: None,
            });
        }
    }
    out
}

pub fn is_non_pc_game_folder_name(folder_name: &str) -> bool {
    let clean: String = folder_name
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == ' ')
        .collect();
    let compact = clean.replace(' ', "");
    if clean.is_empty()
        || NON_PC_GAME_FOLDER_NAMES.contains(&clean.as_str())
        || NON_PC_GAME_FOLDER_NAMES.contains(&compact.as_str())
    {
        return true;
    }
    EMULATOR_OR_TOOL_PREFIXES.iter().any(|pref| {
        compact == *pref
            || compact.starts_with(&format!("{pref}win"))
            || clean.starts_with(&format!("{pref} "))
    })
}

fn is_candidate_game_binary(path: &Path) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    if is_ignored_process_name(name) {
        return false;
    }
    let lower = name.to_string_lossy().to_ascii_lowercase();
    let stem = Path::new(&lower)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    if EMULATOR_OR_TOOL_PREFIXES.contains(&stem.as_str()) {
        return false;
    }
    lower.ends_with(".exe") || lower.ends_with(".appimage")
}

fn collect_game_executables(dir: &Path, max_depth: usize, out: &mut Vec<PathBuf>) {
    if max_depth == 0 || out.len() >= 12 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut subdirs = Vec::new();
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if ft.is_file() {
            if is_candidate_game_binary(&path) {
                out.push(path);
            }
        } else if ft.is_dir() {
            let sub_name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !matches!(
                sub_name.as_str(),
                "__installer"
                    | "_commonredist"
                    | "redist"
                    | "directx"
                    | "vcredist"
                    | "support"
                    | "docs"
                    | "manual"
                    | "configurator"
            ) {
                subdirs.push(path);
            }
        }
    }
    for sub in subdirs {
        collect_game_executables(&sub, max_depth - 1, out);
    }
}

fn overlaps_known(cand: &[String], known_dirs: &[Vec<String>]) -> bool {
    if cand.is_empty() {
        return true;
    }
    known_dirs.iter().any(|k| {
        !k.is_empty()
            && ((cand.len() >= k.len() && cand[..k.len()] == k[..])
                || (k.len() >= cand.len() && k[..cand.len()] == cand[..]))
    })
}

/// Varre diretórios locais de jogos (ex.: `D:\games`, `C:\Game` e pastas adicionadas
/// pelo usuário), classificando automaticamente subpastas Xbox (`MicrosoftGame.Config`),
/// GOG (`goggame-*.info`), Steam (`steam_appid.txt`) ou jogos standalone (`Store::Local`).
pub fn detect_local_folders(
    roots: &[PathBuf],
    pkg_roots: &[(String, PathBuf)],
    known_dirs: &[Vec<String>],
) -> Vec<InstalledGame> {
    let mut out = Vec::new();
    let mut seen_dirs: Vec<Vec<String>> = known_dirs.to_vec();

    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in rd.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let sub_dir = entry.path();
            let sub_norm = norm_components(&sub_dir.to_string_lossy());
            if overlaps_known(&sub_norm, &seen_dirs) {
                continue;
            }

            let folder_name = entry.file_name().to_string_lossy().trim().to_owned();
            if folder_name.starts_with('.') || is_non_pc_game_folder_name(&folder_name) {
                continue;
            }

            if let Some(xbox) = detect_xbox_in_game_dir(&sub_dir, pkg_roots) {
                seen_dirs.push(sub_norm);
                out.push(xbox);
                continue;
            }
            if let Some(gog) = detect_gog_info_in_dir(&sub_dir) {
                seen_dirs.push(sub_norm);
                out.push(gog);
                continue;
            }

            let mut exes = Vec::new();
            collect_game_executables(&sub_dir, 4, &mut exes);
            if exes.is_empty() {
                continue;
            }

            if let Ok(appid_raw) = std::fs::read_to_string(sub_dir.join("steam_appid.txt")) {
                let appid = appid_raw.trim();
                if !appid.is_empty() && appid.chars().all(|c| c.is_ascii_digit()) {
                    seen_dirs.push(sub_norm);
                    out.push(InstalledGame {
                        key: external_game_key(Store::Steam, appid),
                        store: Store::Steam,
                        store_id: appid.to_owned(),
                        title: folder_name,
                        install_dir: sub_dir,
                        extra_dirs: Vec::new(),
                        launch_exes: exes,
                        store_user_id: None,
                    });
                    continue;
                }
            }

            let store_id = sub_norm.join("/");
            seen_dirs.push(sub_norm);
            out.push(InstalledGame {
                key: external_game_key(Store::Local, &store_id),
                store: Store::Local,
                store_id,
                title: folder_name,
                install_dir: sub_dir,
                extra_dirs: Vec::new(),
                launch_exes: exes,
                store_user_id: None,
            });
        }
    }
    out
}

fn is_excluded_system_or_dev_path(norm: &[String]) -> bool {
    if norm.len() < 2 {
        return true;
    }
    let joined = format!("/{}/", norm.join("/"));
    for blocked in [
        "/windows/",
        "/appdata/",
        "/programdata/",
        "/downloads/",
        "/temp/",
        "/tmp/",
        "/target/debug/",
        "/target/release/",
        "/node_modules/",
        "/microsoft/",
        "/google/",
        "/meta horizon/",
        "/oculus/",
        "/discord/",
        "/obs-studio/",
        "/antigravity/",
        "/microsoft vs code/",
        "/docker/",
    ] {
        if joined.contains(blocked) {
            return true;
        }
    }
    false
}

fn has_game_engine_markers(exe_path: &Path) -> (bool, PathBuf) {
    let Some(exe_dir) = exe_path.parent() else {
        return (false, PathBuf::new());
    };
    let stem_lower = exe_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    // Caso Unreal Engine: `<Raiz>/<Projeto>/Binaries/Win64/<Jogo>-Win64-Shipping.exe`
    // ou `<Raiz>/Binaries/Win64/<Jogo>.exe`.
    let norm = norm_components(&exe_dir.to_string_lossy());
    if norm.iter().any(|c| c == "binaries") {
        let mut root = exe_dir.to_path_buf();
        while let Some(parent) = root.parent() {
            let name = root
                .file_name()
                .map(|s| s.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            root = parent.to_path_buf();
            if name == "binaries" {
                // Se o pai imediato tem `Engine` como irmão, sobe mais um nível até a raiz do jogo.
                if let Some(grand) = root.parent() {
                    if grand.join("Engine").is_dir() {
                        return (true, grand.to_path_buf());
                    }
                }
                return (true, root);
            }
        }
    }

    if !stem_lower.is_empty() && exe_dir.join(format!("{stem_lower}_Data")).is_dir() {
        return (true, exe_dir.to_path_buf());
    }
    // Em filesystems case-sensitive (Linux), verifica `<Qualquer>_Data` e DLLs de engine.
    if let Ok(rd) = std::fs::read_dir(exe_dir) {
        for entry in rd.flatten() {
            let fname = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if fname.ends_with("_data") && entry.file_type().is_ok_and(|t| t.is_dir()) {
                return (true, exe_dir.to_path_buf());
            }
            if matches!(
                fname.as_str(),
                "unityplayer.dll"
                    | "steam_api.dll"
                    | "steam_api64.dll"
                    | "galaxy.dll"
                    | "galaxy64.dll"
                    | "eossdk-win64-shipping.dll"
                    | "sdl2.dll"
                    | "sdl3.dll"
                    | "openal32.dll"
                    | "bink2w64.dll"
                    | "binkw32.dll"
                    | "fmod.dll"
                    | "fmod64.dll"
                    | "fmodstudio.dll"
                    | "aksoundengine.dll"
                    | "microsoftgame.config"
                    | "renpy"
            ) || fname.starts_with("goggame-") && fname.ends_with(".info")
                || fname.ends_with(".pck")
                || fname.ends_with(".wad")
                || fname.ends_with(".pk3")
            {
                return (true, exe_dir.to_path_buf());
            }
        }
    }

    (false, exe_dir.to_path_buf())
}

/// Descobre jogos standalone registrados pelo Windows em `HKCU\System\GameConfigStore\Children`
/// que continuam instalados no disco e possuem assinatura real de engine de jogo.
pub fn detect_game_config_store(
    exes: &[PathBuf],
    known_dirs: &[Vec<String>],
) -> Vec<InstalledGame> {
    detect_game_config_store_inner(exes, known_dirs, true)
}

fn detect_game_config_store_inner(
    exes: &[PathBuf],
    known_dirs: &[Vec<String>],
    exclude_system_paths: bool,
) -> Vec<InstalledGame> {
    let mut out = Vec::new();
    let mut seen_dirs: Vec<Vec<String>> = known_dirs.to_vec();
    let mut seen_keys = HashSet::new();

    for exe in exes {
        if !exe.is_file() || !is_candidate_game_binary(exe) {
            continue;
        }
        let exe_norm = norm_components(&exe.to_string_lossy());
        if (exclude_system_paths && is_excluded_system_or_dev_path(&exe_norm))
            || overlaps_known(&exe_norm, &seen_dirs)
        {
            continue;
        }
        let (has_markers, game_root) = has_game_engine_markers(exe);
        if !has_markers {
            continue;
        }
        let root_norm = norm_components(&game_root.to_string_lossy());
        if overlaps_known(&root_norm, &seen_dirs) {
            continue;
        }
        let title = game_root
            .file_name()
            .map(|s| s.to_string_lossy().trim().to_owned())
            .filter(|s| !s.is_empty() && !is_non_pc_game_folder_name(s))
            .or_else(|| {
                exe.file_stem()
                    .map(|s| s.to_string_lossy().trim().to_owned())
                    .filter(|s| !s.is_empty())
            });
        let Some(title) = title else {
            continue;
        };
        if is_non_pc_game_folder_name(&title) {
            continue;
        }

        let store_id = root_norm.join("/");
        let key = external_game_key(Store::Local, &store_id);
        if !seen_keys.insert(key.clone()) {
            continue;
        }
        seen_dirs.push(root_norm);
        out.push(InstalledGame {
            key,
            store: Store::Local,
            store_id,
            title,
            install_dir: game_root,
            extra_dirs: Vec::new(),
            launch_exes: vec![exe.clone()],
            store_user_id: None,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn parses_xbox_gaming_root_binary_header() {
        let bytes: Vec<u8> = vec![
            0x52, 0x47, 0x42, 0x58, 0x01, 0x00, 0x00, 0x00, b'g', 0, b'a', 0, b'm', 0, b'e', 0,
            b's', 0, 0, 0,
        ];
        let parsed = parse_gaming_root(&bytes, Path::new("D:\\")).unwrap();
        assert_eq!(parsed, PathBuf::from("D:\\").join("games"));
        assert!(parse_gaming_root(b"BAD!", Path::new("D:\\")).is_none());
    }

    #[test]
    fn discovers_xbox_heretic_manifest_and_windows_apps_redirect() {
        let tmp = tempdir().unwrap();
        let game_dir = tmp.path().join("Heretic + Hexen");
        let content = game_dir.join("Content");
        std::fs::create_dir_all(&content).unwrap();
        std::fs::write(content.join("gamelaunchhelper.exe"), b"helper").unwrap();
        std::fs::write(content.join("medusa_WinStore.exe"), b"game").unwrap();
        std::fs::write(
            content.join("MicrosoftGame.Config"),
            r#"<?xml version="1.0" encoding="utf-8"?>
<Game configVersion="1">
  <!-- Build comment -->
  <Identity Name="BethesdaSoftworks.Medusa"
    Publisher="CN=21E520D9"
    Version="1.0.4790.0" />
  <ExecutableList>
    <Executable Name="medusa_WinStore.exe"
      TargetDeviceFamily="PC"
      Id="Game" />
    <Executable Name="gamelaunchhelper.exe" Id="Helper" />
  </ExecutableList>
  <StoreId>9NC7NRD0CM11</StoreId>
  <ShellVisuals DefaultDisplayName="Heretic + Hexen" />
</Game>"#,
        )
        .unwrap();

        let win_apps_pkg =
            PathBuf::from(r"D:\WindowsApps\BethesdaSoftworks.Medusa_1.0.4790.0_x64__3275kfvn8vcwc");
        let pkg_roots = vec![("bethesdasoftworks.medusa".to_owned(), win_apps_pkg.clone())];

        let games = detect_xbox(&[tmp.path().to_path_buf()], &pkg_roots);
        assert_eq!(games.len(), 1);
        let g = &games[0];
        assert_eq!(g.key, "xbox:9NC7NRD0CM11");
        assert_eq!(g.store, Store::Xbox);
        assert_eq!(g.title, "Heretic + Hexen");
        assert_eq!(g.extra_dirs, vec![win_apps_pkg.clone()]);
        assert!(g.launch_exes.contains(&content.join("medusa_WinStore.exe")));
        assert!(g
            .launch_exes
            .contains(&win_apps_pkg.join("medusa_WinStore.exe")));
        assert!(!g
            .launch_exes
            .iter()
            .any(|p| p.to_string_lossy().contains("gamelaunchhelper")));
    }

    #[test]
    fn discovers_local_gog_offline_and_standalone_while_skipping_roms_and_uninstalled() {
        let tmp = tempdir().unwrap();
        let games_root = tmp.path().join("games");

        // 1. GOG offline (`goggame-1207661913.info`)
        let bloodnet = games_root.join("Bloodnet");
        std::fs::create_dir_all(bloodnet.join("DOSBOX")).unwrap();
        std::fs::write(bloodnet.join("DOSBOX/dosbox.exe"), b"dos").unwrap();
        std::fs::write(
            bloodnet.join("goggame-1207661913.info"),
            r#"{
                "gameId": "1207661913",
                "name": "Bloodnet",
                "playTasks": [
                    { "category": "game", "isPrimary": true, "path": "DOSBOX\\dosbox.exe" },
                    { "category": "tool", "path": "Configurator\\Game Configurator.exe" }
                ]
            }"#,
        )
        .unwrap();

        // 2. Jogo standalone local válido
        let indie = games_root.join("FactoryNightShift");
        std::fs::create_dir_all(&indie).unwrap();
        std::fs::write(indie.join("FactoryNightShift.exe"), b"exe").unwrap();
        std::fs::write(indie.join("unins000.exe"), b"unins").unwrap();

        // 3. Pastas que DEVEM ser ignoradas (ROMs, emulador, jogo desinstalado sem .exe)
        std::fs::create_dir_all(games_root.join("snes")).unwrap();
        std::fs::create_dir_all(games_root.join("RetroArch-Win64")).unwrap();
        std::fs::write(games_root.join("RetroArch-Win64/retroarch.exe"), b"emu").unwrap();
        std::fs::create_dir_all(games_root.join("Dex/Dex_Data")).unwrap();

        let found = detect_local_folders(&[games_root], &[], &[]);
        assert_eq!(found.len(), 2);

        let gog = found.iter().find(|g| g.store == Store::Gog).unwrap();
        assert_eq!(gog.key, "gog:1207661913");
        assert_eq!(gog.title, "Bloodnet");

        let local = found.iter().find(|g| g.store == Store::Local).unwrap();
        assert_eq!(local.title, "FactoryNightShift");
        assert_eq!(local.launch_exes, vec![indie.join("FactoryNightShift.exe")]);
    }

    #[test]
    fn game_config_store_accepts_real_game_engines_and_rejects_apps() {
        let tmp = tempdir().unwrap();

        // Jogo Unity standalone fora de `D:\games`
        let unity_dir = tmp.path().join("HollowIndie");
        std::fs::create_dir_all(unity_dir.join("HollowIndie_Data")).unwrap();
        let unity_exe = unity_dir.join("HollowIndie.exe");
        std::fs::write(&unity_exe, b"unity").unwrap();
        std::fs::write(unity_dir.join("UnityPlayer.dll"), b"dll").unwrap();

        // Aplicativo comum sem assinatura de jogo
        let app_dir = tmp.path().join("RandomTool");
        std::fs::create_dir_all(&app_dir).unwrap();
        let app_exe = app_dir.join("RandomTool.exe");
        std::fs::write(&app_exe, b"tool").unwrap();

        let found = detect_game_config_store_inner(&[unity_exe.clone(), app_exe], &[], false);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "HollowIndie");
        assert_eq!(found[0].store, Store::Local);
        assert_eq!(found[0].launch_exes, vec![unity_exe.clone()]);

        // Como `tempdir()` mora em `%TEMP%` (`AppData/Local/Temp`), o filtro padrão bloqueia:
        assert!(detect_game_config_store(&[unity_exe], &[]).is_empty());
    }
}
