//! Regras puras de casamento entre processos do sistema e jogos de PC
//! instalados ou cadastrados manualmente.

use crate::discover::{InstalledGame, Store};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// Foto imutável de um processo coletada do SO (`sysinfo` em produção ou
/// construída diretamente nos testes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessSnapshot {
    pub pid: u32,
    pub name: OsString,
    pub exe: Option<PathBuf>,
    pub cmd: Vec<OsString>,
    pub cwd: Option<PathBuf>,
    pub run_time_secs: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetectionSource {
    SteamRegistry,
    ProcessPath,
    ProcessNameFallback,
    CustomExecutable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningGame {
    pub key: String,
    pub store: Store,
    pub store_id: String,
    pub title: String,
    pub install_dir: PathBuf,
    pub source: DetectionSource,
    pub matched_process: Option<String>,
    #[serde(default)]
    pub process_run_secs: u64,
}

/// Processos auxiliares que costumam morar dentro da pasta de um jogo mas
/// **não** significam que a pessoa está jogando (anti-cheat, crash reporters,
/// instaladores de runtime, launchers intermediários).
const IGNORED_PROCESS_NAMES: &[&str] = &[
    "activationui.exe",
    "crashreportclient.exe",
    "crashhandler.exe",
    "crashhandler64.exe",
    "unitycrashhandler32.exe",
    "unitycrashhandler64.exe",
    "easyanticheat.exe",
    "easyanticheat_eos.exe",
    "easyanticheat_setup.exe",
    "eaanticheat.gameservice.exe",
    "eaanticheat.gameserviceui.exe",
    "beservice.exe",
    "bedaisy.exe",
    "battleye.exe",
    "gamelaunchhelper.exe",
    "game configurator.exe",
    "riotclientcrashhandler.exe",
    "riotclientservices.exe",
    "riotclientux.exe",
    "setup.exe",
    "ubisoftgamelauncher.exe",
    "upc.exe",
    "ueprereqsetup_x64.exe",
    "vc_redist.x64.exe",
    "vc_redist.x86.exe",
    "vc_redist.arm64.exe",
    "dxsetup.exe",
    "dotnetfx35.exe",
    "unins000.exe",
    "uninstall.exe",
    "updater.exe",
    "launcherpatcher.exe",
    "reemu.exe",
    "reemu-desktop.exe",
];

/// Executáveis genéricos de runtime que só valem quando casam pelo caminho da
/// pasta do jogo (`ProcessPath`), nunca apenas pelo nome solto do processo.
const GENERIC_RUNTIME_PROCESS_NAMES: &[&str] = &[
    "dosbox.exe",
    "dosbox_with_debugger.exe",
    "electron.exe",
    "java.exe",
    "javaw.exe",
    "nw.exe",
    "python.exe",
    "pythonw.exe",
    "scummvm.exe",
];

pub fn is_ignored_process_name(name: &OsStr) -> bool {
    let lower = name.to_string_lossy().to_ascii_lowercase();
    if IGNORED_PROCESS_NAMES.contains(&lower.as_str()) {
        return true;
    }
    lower.contains("crashreport")
        || lower.contains("crashhandler")
        || lower.contains("unins00")
        || lower.contains("vcredist")
}

/// Normaliza um caminho em componentes minúsculos para comparação independente
/// de barras (`\` vs `/`), prefixo verbatim Windows (`\\?\`) e unidade `Z:` do
/// Wine/Proton.
pub fn norm_components(p: &str) -> Vec<String> {
    let s = p.trim().trim_matches('"').replace('\\', "/");
    let s = s.strip_prefix("//?/").unwrap_or(&s);
    let lower = s.to_lowercase();
    let lower = lower.strip_prefix("z:").unwrap_or(&lower);
    lower
        .split('/')
        .filter(|c| !c.is_empty() && *c != ".")
        .map(str::to_owned)
        .collect()
}

fn is_under(path: &[String], dir: &[String]) -> bool {
    !dir.is_empty() && path.len() >= dir.len() && path[..dir.len()] == dir[..]
}

fn fallback_exe_names(game: &InstalledGame) -> Vec<String> {
    if !game.launch_exes.is_empty() {
        return game
            .launch_exes
            .iter()
            .filter_map(|p| norm_components(&p.to_string_lossy()).pop())
            .collect();
    }
    if game.install_dir.as_os_str().is_empty() {
        return Vec::new();
    }
    std::fs::read_dir(&game.install_dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .map(|e| e.file_name().to_string_lossy().to_ascii_lowercase())
                .filter(|n| n.ends_with(".exe") && !is_ignored_process_name(OsStr::new(n)))
                .collect()
        })
        .unwrap_or_default()
}

/// Verifica se `proc` pertence a `game`.
///
/// Ordem:
/// 1. `exe`, `cmd` (inclui argumentos Wine/Proton) ou `cwd` dentro de
///    `install_dir` ou igual a um dos `launch_exes`.
/// 2. Quando `exe` e `cmd` vêm vazios (ex.: processo protegido por anti-cheat ou
///    elevado no Windows onde `PROCESS_VM_READ` falha), cai no fallback pelo nome
///    do executável.
pub fn match_process_to_game(
    proc: &ProcessSnapshot,
    game: &InstalledGame,
    fallback_names: &[String],
) -> Option<DetectionSource> {
    if is_ignored_process_name(&proc.name) {
        return None;
    }

    let dir = norm_components(&game.install_dir.to_string_lossy());
    let extra_dirs: Vec<Vec<String>> = game
        .extra_dirs
        .iter()
        .map(|d| norm_components(&d.to_string_lossy()))
        .filter(|c| !c.is_empty())
        .collect();
    let launches: Vec<Vec<String>> = game
        .launch_exes
        .iter()
        .map(|l| norm_components(&l.to_string_lossy()))
        .filter(|c| !c.is_empty())
        .collect();

    let hits = |raw: &str| {
        let c = norm_components(raw);
        if c.is_empty() {
            return false;
        }
        is_under(&c, &dir) || extra_dirs.iter().any(|d| is_under(&c, d)) || launches.contains(&c)
    };

    let exe_str = proc
        .exe
        .as_deref()
        .map(|p| p.to_string_lossy())
        .filter(|s| !s.is_empty());

    if let Some(s) = exe_str.as_deref() {
        if hits(s) {
            return Some(if game.store == Store::Custom {
                DetectionSource::CustomExecutable
            } else {
                DetectionSource::ProcessPath
            });
        }
    }

    if proc.cmd.iter().any(|arg| hits(&arg.to_string_lossy())) {
        return Some(if game.store == Store::Custom {
            DetectionSource::CustomExecutable
        } else {
            DetectionSource::ProcessPath
        });
    }

    if let Some(cwd) = proc.cwd.as_deref() {
        let s = cwd.to_string_lossy();
        if !s.is_empty() && hits(&s) {
            return Some(if game.store == Store::Custom {
                DetectionSource::CustomExecutable
            } else {
                DetectionSource::ProcessPath
            });
        }
    }

    // Fallback para processos cujo caminho/args não puderam ser lidos (anti-cheat / elevado).
    if exe_str.is_none() && proc.cmd.is_empty() {
        let proc_name = proc.name.to_string_lossy().to_ascii_lowercase();
        if !proc_name.is_empty()
            && !GENERIC_RUNTIME_PROCESS_NAMES.contains(&proc_name.as_str())
            && fallback_names.iter().any(|n| n == &proc_name)
        {
            return Some(if game.store == Store::Custom {
                DetectionSource::CustomExecutable
            } else {
                DetectionSource::ProcessNameFallback
            });
        }
    }

    None
}

/// Determina qual jogo externo está rodando neste instante.
///
/// Prioridade:
/// 1. `steam_running_app_id` (sinal imediato do Registro da Steam no Windows)
///    quando existir na lista de jogos instalados e não estiver na lista de
///    ignorados.
/// 2. Jogos customizados cadastrados manualmente pelo usuário.
/// 3. Jogos instalados (Steam/Epic/GOG/Heroic) casados contra a lista de
///    processos em execução.
pub fn find_running_game(
    installed: &[InstalledGame],
    processes: &[ProcessSnapshot],
    steam_running_app_id: Option<u32>,
    ignored_keys: &HashSet<String>,
) -> Option<RunningGame> {
    if let Some(app_id) = steam_running_app_id.filter(|&id| id > 0) {
        let app_id_str = app_id.to_string();
        if let Some(game) = installed.iter().find(|g| {
            g.store == Store::Steam && g.store_id == app_id_str && !ignored_keys.contains(&g.key)
        }) {
            let fallback_names = fallback_exe_names(game);
            let matched = processes.iter().find_map(|proc| {
                match_process_to_game(proc, game, &fallback_names)
                    .map(|_| (proc.name.to_string_lossy().into_owned(), proc.run_time_secs))
            });
            return Some(RunningGame {
                key: game.key.clone(),
                store: game.store,
                store_id: game.store_id.clone(),
                title: game.title.clone(),
                install_dir: game.install_dir.clone(),
                source: DetectionSource::SteamRegistry,
                matched_process: matched.as_ref().map(|(n, _)| n.clone()),
                process_run_secs: matched.map(|(_, secs)| secs).unwrap_or(0),
            });
        }
    }

    // Custom executables primeiro, depois lojas.
    let ordered = installed
        .iter()
        .filter(|g| g.store == Store::Custom)
        .chain(installed.iter().filter(|g| g.store != Store::Custom));

    for game in ordered {
        if ignored_keys.contains(&game.key) {
            continue;
        }
        let fallback_names = fallback_exe_names(game);
        for proc in processes {
            if let Some(source) = match_process_to_game(proc, game, &fallback_names) {
                return Some(RunningGame {
                    key: game.key.clone(),
                    store: game.store,
                    store_id: game.store_id.clone(),
                    title: game.title.clone(),
                    install_dir: game.install_dir.clone(),
                    source,
                    matched_process: Some(proc.name.to_string_lossy().into_owned()),
                    process_run_secs: proc.run_time_secs,
                });
            }
        }
    }

    None
}

/// Normaliza título para comparação exata conservadora com resultados de busca
/// do catálogo do Alvanista (remove pontuação/símbolos e colapsa espaços).
pub fn normalize_title_for_match(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_owned()
}

/// Utilitário para construir um `InstalledGame` a partir de um executável
/// selecionado manualmente pelo usuário.
pub fn custom_game_from_exe(exe_path: &Path, title: Option<&str>) -> InstalledGame {
    let norm_id = norm_components(&exe_path.to_string_lossy()).join("/");
    let fallback_title = exe_path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "PC Game".to_owned());
    let final_title = title
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&fallback_title)
        .to_owned();
    let install_dir = exe_path.parent().map(Path::to_path_buf).unwrap_or_default();
    InstalledGame {
        key: crate::discover::external_game_key(Store::Custom, &norm_id),
        store: Store::Custom,
        store_id: norm_id,
        title: final_title,
        install_dir,
        extra_dirs: Vec::new(),
        launch_exes: vec![exe_path.to_path_buf()],
        store_user_id: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_steam_game() -> InstalledGame {
        InstalledGame {
            key: "steam:1091500".into(),
            store: Store::Steam,
            store_id: "1091500".into(),
            title: "Cyberpunk 2077".into(),
            install_dir: PathBuf::from(r"D:\SteamLibrary\steamapps\common\Cyberpunk 2077"),
            extra_dirs: Vec::new(),
            launch_exes: vec![PathBuf::from(
                r"D:\SteamLibrary\steamapps\common\Cyberpunk 2077\bin\x64\Cyberpunk2077.exe",
            )],
            store_user_id: None,
        }
    }

    #[test]
    fn prefers_steam_running_app_id() {
        let games = vec![sample_steam_game()];
        let found = find_running_game(&games, &[], Some(1091500), &HashSet::new()).unwrap();
        assert_eq!(found.key, "steam:1091500");
        assert_eq!(found.source, DetectionSource::SteamRegistry);
    }

    #[test]
    fn skips_ignored_games_even_when_steam_registry_reports_them() {
        let games = vec![sample_steam_game()];
        let ignored = HashSet::from(["steam:1091500".to_owned()]);
        assert!(find_running_game(&games, &[], Some(1091500), &ignored).is_none());
    }

    #[test]
    fn matches_process_under_install_dir_and_ignores_crash_reporter() {
        let games = vec![sample_steam_game()];
        let crash = ProcessSnapshot {
            pid: 1,
            name: "CrashReportClient.exe".into(),
            exe: Some(PathBuf::from(
                r"D:\SteamLibrary\steamapps\common\Cyberpunk 2077\CrashReportClient.exe",
            )),
            cmd: vec![],
            cwd: None,
            run_time_secs: 5,
        };
        assert!(find_running_game(&games, &[crash], None, &HashSet::new()).is_none());

        let game_proc = ProcessSnapshot {
            pid: 2,
            name: "Cyberpunk2077.exe".into(),
            exe: Some(PathBuf::from(
                r"\\?\D:\SteamLibrary\steamapps\common\Cyberpunk 2077\bin\x64\Cyberpunk2077.exe",
            )),
            cmd: vec![],
            cwd: None,
            run_time_secs: 185,
        };
        let found = find_running_game(&games, &[game_proc], None, &HashSet::new()).unwrap();
        assert_eq!(found.source, DetectionSource::ProcessPath);
        assert_eq!(found.matched_process.as_deref(), Some("Cyberpunk2077.exe"));
        assert_eq!(found.process_run_secs, 185);
    }

    #[test]
    fn matches_anticheat_protected_process_by_name_fallback() {
        let games = vec![sample_steam_game()];
        let protected = ProcessSnapshot {
            pid: 99,
            name: "Cyberpunk2077.exe".into(),
            exe: None,
            cmd: vec![],
            cwd: None,
            run_time_secs: 42,
        };
        let found = find_running_game(&games, &[protected], None, &HashSet::new()).unwrap();
        assert_eq!(found.source, DetectionSource::ProcessNameFallback);
        assert_eq!(found.process_run_secs, 42);
    }

    #[test]
    fn matches_proton_cmdline_with_z_drive() {
        let game = InstalledGame {
            key: "steam:1145360".into(),
            store: Store::Steam,
            store_id: "1145360".into(),
            title: "Hades".into(),
            install_dir: PathBuf::from("/home/deck/.local/share/Steam/steamapps/common/Hades"),
            extra_dirs: Vec::new(),
            launch_exes: vec![],
            store_user_id: None,
        };
        let proc = ProcessSnapshot {
            pid: 42,
            name: "wine64-preloader".into(),
            exe: Some(PathBuf::from("/usr/bin/wine64-preloader")),
            cmd: vec![
                "wine64-preloader".into(),
                r"Z:\home\deck\.local\share\Steam\steamapps\common\Hades\x64\Hades.exe".into(),
            ],
            cwd: None,
            run_time_secs: 0,
        };
        let found = find_running_game(&[game], &[proc], None, &HashSet::new()).unwrap();
        assert_eq!(found.key, "steam:1145360");
    }

    #[test]
    fn normalizes_titles_for_conservative_matching() {
        assert_eq!(
            normalize_title_for_match("Cyberpunk 2077™: Phantom Liberty"),
            "cyberpunk 2077 phantom liberty"
        );
        assert_eq!(
            normalize_title_for_match("  Hades  "),
            normalize_title_for_match("HADES")
        );
    }

    #[test]
    fn matches_xbox_windows_apps_redirected_dir_and_blocks_bare_dosbox_fallback() {
        let xbox = InstalledGame {
            key: "xbox:9NC7NRD0CM11".into(),
            store: Store::Xbox,
            store_id: "9NC7NRD0CM11".into(),
            title: "Heretic + Hexen".into(),
            install_dir: PathBuf::from(r"D:\games\Heretic + Hexen"),
            extra_dirs: vec![PathBuf::from(
                r"D:\WindowsApps\BethesdaSoftworks.Medusa_1.0.4790.0_x64__3275kfvn8vcwc",
            )],
            launch_exes: vec![PathBuf::from(
                r"D:\games\Heretic + Hexen\Content\medusa_WinStore.exe",
            )],
            store_user_id: None,
        };
        let proc = ProcessSnapshot {
            pid: 77,
            name: "medusa_WinStore.exe".into(),
            exe: Some(PathBuf::from(
                r"\\?\D:\WindowsApps\BethesdaSoftworks.Medusa_1.0.4790.0_x64__3275kfvn8vcwc\medusa_WinStore.exe",
            )),
            cmd: vec![],
            cwd: None,
            run_time_secs: 90,
        };
        let found = find_running_game(&[xbox], &[proc], None, &HashSet::new()).unwrap();
        assert_eq!(found.key, "xbox:9NC7NRD0CM11");
        assert_eq!(found.source, DetectionSource::ProcessPath);
        assert_eq!(found.process_run_secs, 90);

        let gog_dos = InstalledGame {
            key: "gog:1207661913".into(),
            store: Store::Gog,
            store_id: "1207661913".into(),
            title: "Bloodnet".into(),
            install_dir: PathBuf::from(r"D:\games\Bloodnet"),
            extra_dirs: Vec::new(),
            launch_exes: vec![PathBuf::from(r"D:\games\Bloodnet\DOSBOX\dosbox.exe")],
            store_user_id: None,
        };
        let bare_dosbox = ProcessSnapshot {
            pid: 88,
            name: "dosbox.exe".into(),
            exe: None,
            cmd: vec![],
            cwd: None,
            run_time_secs: 0,
        };
        assert!(find_running_game(
            std::slice::from_ref(&gog_dos),
            &[bare_dosbox],
            None,
            &HashSet::new()
        )
        .is_none());

        let path_dosbox = ProcessSnapshot {
            pid: 89,
            name: "dosbox.exe".into(),
            exe: Some(PathBuf::from(r"D:\games\Bloodnet\DOSBOX\dosbox.exe")),
            cmd: vec![],
            cwd: None,
            run_time_secs: 0,
        };
        assert_eq!(
            find_running_game(&[gog_dos], &[path_dosbox], None, &HashSet::new())
                .unwrap()
                .key,
            "gog:1207661913"
        );
    }
}
