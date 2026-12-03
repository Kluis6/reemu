//! Download automático de bezels do **The Bezel Project**
//! (github.com/thebezelproject). Cada sistema tem um repo `bezelproject-<X>`
//! no formato *overlay do RetroArch* — `retroarch/overlay/GameBezels/<Sis>/`
//! com um `.png` (+ `.cfg`) por jogo, mais uma moldura de sistema solta.
//!
//! Estratégia: baixa o zip do branch `master`, extrai só a subárvore
//! `retroarch/overlay/` — remapeada pra uma estrutura que o
//! `library_scan::scan_decoration_pack` classifica sozinho — em
//! `<dados>/decorations/bezelproject/<system_id>/`, e re-importa a árvore
//! inteira como o (único) pack de decoração. Assim vários sistemas convivem
//! sob a mesma raiz sem mexer no schema "um pack ativo".

use std::io::Write;
use std::path::{Path, PathBuf};

use library_scan::DecoScope;
use tauri::ipc::Channel;

use net::repo_version::{head_commit, installed_at, is_outdated, now_secs, refresh_latest, Commit};

/// ID usado no disco, repositório oficial e nome exibido no catálogo.
/// Usa o estilo temático quando existe e a arte individual no pacote de PSP.
const CATALOG: &[(&str, &str, &str)] = &[
    ("nes", "bezelproject-NES", "Nintendo (NES)"),
    ("snes", "bezelproject-SNES", "Super Nintendo"),
    ("n64", "bezelproject-N64", "Nintendo 64"),
    ("gb", "bezelproject-GB", "Game Boy"),
    ("gbc", "bezelproject-GBC", "Game Boy Color"),
    ("gba", "bezelproject-GBA", "Game Boy Advance"),
    ("vb", "bezelproject-Virtualboy", "Virtual Boy"),
    ("megadrive", "bezelproject-MegaDrive", "Mega Drive"),
    ("mastersystem", "bezelproject-MasterSystem", "Master System"),
    ("gamegear", "bezelproject-GameGear", "Game Gear"),
    ("sega32x", "bezelproject-Sega32X", "Sega 32X"),
    ("segacd", "bezelproject-SegaCD", "Sega CD"),
    ("saturn", "bezelproject-Saturn", "Sega Saturn"),
    ("dreamcast", "bezelproject-Dreamcast", "Dreamcast"),
    ("naomi", "bezelproject-Naomi", "NAOMI"),
    ("atomiswave", "bezelproject-Atomiswave", "Atomiswave"),
    ("neogeocd", "bezelproject-NG-CD", "Neo Geo CD"),
    ("cdi", "bezelproject-CDiMono1", "Philips CD-i"),
    ("psx", "bezelproject-PSX", "PlayStation"),
    ("pcengine", "bezelproject-PCEngine", "PC Engine"),
    ("pcenginecd", "bezelproject-PCE-CD", "PC Engine CD"),
    ("pcfx", "bezelproject-PCFX", "PC-FX"),
    ("atari2600", "bezelproject-Atari2600", "Atari 2600"),
    ("atari7800", "bezelproject-Atari7800", "Atari 7800"),
    ("lynx", "bezelproject-AtariLynx", "Atari Lynx"),
    ("wonderswan", "bezelproject-WonderSwan", "WonderSwan"),
    ("ngp", "bezelproject-NGP", "Neo Geo Pocket"),
    ("coleco", "bezelproject-ColecoVision", "ColecoVision"),
    (
        "intellivision",
        "bezelproject-Intellivision",
        "Intellivision",
    ),
    ("3do", "bezelproject-3DO", "3DO"),
    ("arcade", "bezelproject-MAME", "Arcade (MAME)"),
    ("amiga", "bezelproject-Amiga", "Commodore Amiga"),
    ("amstradcpc", "bezelproject-AmstradCPC", "Amstrad CPC"),
    (
        "amstradgx4000",
        "bezelproject-AmstradGX4000",
        "Amstrad GX4000",
    ),
    ("appleii", "bezelproject-AppleII", "Apple II"),
    (
        "arcadia",
        "bezelproject-Arcadia2001",
        "Emerson Arcadia 2001",
    ),
    ("atari5200", "bezelproject-Atari5200", "Atari 5200"),
    ("atari8bit", "bezelproject-Atari800", "Atari 800"),
    ("jaguar", "bezelproject-AtariJaguar", "Atari Jaguar"),
    ("atarist", "bezelproject-AtariST", "Atari ST"),
    ("atarixegs", "bezelproject-AtariXEGS", "Atari XEGS"),
    ("c64", "bezelproject-C64", "Commodore 64"),
    ("cd32", "bezelproject-CD32", "Amiga CD32"),
    ("cdtv", "bezelproject-CDTV", "Commodore CDTV"),
    ("channelf", "bezelproject-ChannelF", "Fairchild Channel F"),
    ("laserdisc", "bezelproject-Daphne", "Daphne (LaserDisc)"),
    ("famicom", "bezelproject-Famicom", "Famicom"),
    ("fds", "bezelproject-FDS", "Famicom Disk System"),
    (
        "fmtownsmarty",
        "bezelproject-FMTownsMarty",
        "FM Towns Marty",
    ),
    ("gamecube", "bezelproject-GC", "GameCube"),
    ("vectrex", "bezelproject-GCEVectrex", "Vectrex"),
    ("msx", "bezelproject-MSX", "MSX"),
    ("msx2", "bezelproject-MSX2", "MSX2"),
    ("msx2plus", "bezelproject-MSX2Plus", "MSX2+"),
    ("msxturbor", "bezelproject-MSXTurbo", "MSX turbo R"),
    ("n3ds", "bezelproject-N3DS", "Nintendo 3DS"),
    ("n64dd", "bezelproject-N64DD", "Nintendo 64DD"),
    ("nds", "bezelproject-NDS", "Nintendo DS"),
    ("ngpc", "bezelproject-NGPC", "Neo Geo Pocket Color"),
    ("dos", "bezelproject-PC", "MS-DOS (PC)"),
    ("pico", "bezelproject-Pico", "Sega Pico"),
    ("ps2", "bezelproject-PS2", "PlayStation 2"),
    ("psp", "bezelprojectSA-PSP", "PlayStation Portable"),
    ("scummvm", "bezelproject-ScummVM", "ScummVM"),
    ("scv", "bezelproject-SCV", "Super Cassette Vision"),
    ("sfc", "bezelproject-SFC", "Super Famicom"),
    ("sg1000", "bezelproject-SG-1000", "SG-1000"),
    ("sufamiturbo", "bezelproject-SufamiTurbo", "Sufami Turbo"),
    ("supergrafx", "bezelproject-SuperGrafx", "SuperGrafx"),
    (
        "supervision",
        "bezelproject-Supervision",
        "Watara Supervision",
    ),
    ("tgcd", "bezelproject-TG-CD", "TurboGrafx-CD"),
    ("tg16", "bezelproject-TG16", "TurboGrafx-16"),
    ("trs80", "bezelproject-TRS-80", "TRS-80"),
    ("odyssey2", "bezelproject-Videopac", "Videopac / Odyssey²"),
    ("wii", "bezelproject-Wii", "Wii"),
    (
        "wonderswancolor",
        "bezelproject-WonderSwanColor",
        "WonderSwan Color",
    ),
    ("x68000", "bezelproject-X68000", "Sharp X68000"),
    ("zx81", "bezelproject-ZX81", "Sinclair ZX81"),
    ("zxspectrum", "bezelproject-ZXSpectrum", "ZX Spectrum"),
];

pub fn repo_for(system_id: &str) -> Option<&'static str> {
    CATALOG
        .iter()
        .find(|(id, _, _)| *id == system_id)
        .map(|(_, repo, _)| *repo)
}

/// Alguns pacotes do projeto dividem a mesma plataforma no ReEmu.
pub(crate) fn overlay_system(pack: &str) -> &str {
    match pack {
        "amstradgx4000" => "amstradcpc",
        "appleii" => "apple_ii",
        "atarixegs" => "atari8bit",
        "cd32" | "cdtv" => "amiga",
        "fmtownsmarty" => "fm_towns",
        "famicom" | "fds" => "nes",
        "sfc" | "sufamiturbo" => "snes",
        "msx2" | "msx2plus" | "msxturbor" => "msx",
        "n64dd" => "n64",
        "ngpc" => "ngp",
        "tg16" => "pcengine",
        "tgcd" => "pcenginecd",
        "wonderswancolor" => "wonderswan",
        _ => pack,
    }
}

pub(crate) fn overlay_variant(pack: &str) -> Option<&str> {
    match pack {
        "fds" | "sufamiturbo" | "msx2" | "msx2plus" | "msxturbor" | "wonderswancolor" => Some(pack),
        _ => None,
    }
}

/// Reconhece a estrutura atual e a pasta repetida dos downloads anteriores.
pub(crate) fn downloaded_scope(relative: &Path) -> Option<(&str, DecoScope)> {
    let mut parts = relative.iter();
    let pack = parts.next()?.to_str()?;
    repo_for(pack)?;
    let system = overlay_system(pack).to_string();
    let inside = parts.as_path();
    let inside = inside.strip_prefix(pack).unwrap_or(inside);
    let stem = inside.file_stem()?.to_str()?;
    if inside.parent()?.as_os_str().is_empty() && stem == pack {
        return Some((pack, DecoScope::System(system)));
    }
    Some((
        pack,
        DecoScope::Rom {
            system: Some(system),
            stem: stem.to_string(),
        },
    ))
}

/// `<dados>/decorations/bezelproject` — raiz do pack acumulado.
pub fn pack_root(decorations_dir: &Path) -> PathBuf {
    decorations_dir.join("bezelproject")
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "BezelCatalogItem"))]
pub struct CatalogItem {
    pub system_id: String,
    /// `true` se já há `<pack_root>/<system_id>/` com conteúdo.
    pub installed: bool,
    pub label: String,
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "BezelProgress"))]
pub struct DownloadProgress {
    pub system_id: String,
    pub received: u64,
    /// 0 se o servidor não mandou `Content-Length`.
    pub total: u64,
    /// `"download"` | `"extract"` | `"import"`.
    #[cfg_attr(test, ts(type = "'download' | 'extract' | 'import'"))]
    pub phase: &'static str,
}

/// Catálogo completo com o estado de cada sistema.
pub fn catalog(decorations_dir: &Path) -> Vec<CatalogItem> {
    let root = pack_root(decorations_dir);
    CATALOG
        .iter()
        .map(|(sid, _, label)| CatalogItem {
            system_id: (*sid).to_string(),
            label: (*label).to_string(),
            installed: dir_has_files(&root.join(sid)),
        })
        .collect()
}

fn dir_has_files(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|mut rd| rd.next().is_some())
        .unwrap_or(false)
}

fn archive_url(repo: &str) -> String {
    format!("https://codeload.github.com/thebezelproject/{repo}/zip/refs/heads/master")
}

async fn fetch(url: &str) -> Result<reqwest::Response, String> {
    net::http::client()
        .get(url)
        .send()
        .await
        .map_err(|e| format!("download: {e}"))?
        .error_for_status()
        .map_err(|e| format!("download: {e}"))
}

static DOWNLOAD_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Baixa o pack de `system_id` e re-importa a árvore. Devolve o total de
/// atribuições de decoração gravadas (todos os sistemas baixados).
pub async fn download(
    decorations_dir: &Path,
    pool: &db::Db,
    system_id: &str,
    progress: Channel<DownloadProgress>,
) -> Result<usize, String> {
    let repo = repo_for(system_id)
        .ok_or_else(|| format!("`{system_id}` não tem bezel no The Bezel Project"))?;
    let _download = DOWNLOAD_LOCK.lock().await;
    let root = pack_root(decorations_dir);
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;

    // 0. o commit do `master` agora: é o que o zip vai trazer, e fica
    //    registrado pra saber depois se o repositório mudou. Sem a API (limite
    //    do GitHub, sem rede), o download segue sem registrar.
    let head = head_commit("thebezelproject", repo).await;
    if head.is_none() {
        log::warn!("bezel: commit de {repo} não consultado");
    }

    // 1. baixa o zip pra um arquivo temporário (packs passam de 500 MB — não
    //    dá pra segurar tudo na RAM como o slang-shaders).
    let url = archive_url(repo);
    log::info!("bezel: baixando {url}");
    let mut resp = fetch(&url).await?;
    let total = resp.content_length().unwrap_or(0);
    let zip_tmp = root.join(format!(".{system_id}.zip.part"));
    let mut file = std::fs::File::create(&zip_tmp).map_err(|e| e.to_string())?;
    let mut received = 0u64;
    let mut last = std::time::Instant::now();
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("download: {e}"))? {
        file.write_all(&chunk).map_err(|e| e.to_string())?;
        received += chunk.len() as u64;
        if last.elapsed().as_millis() >= 200 {
            let _ = progress.send(DownloadProgress {
                system_id: system_id.to_string(),
                received,
                total,
                phase: "download",
            });
            last = std::time::Instant::now();
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);
    let _ = progress.send(DownloadProgress {
        system_id: system_id.to_string(),
        received,
        total,
        phase: "extract",
    });

    // 2. extrai `retroarch/overlay/**` remapeado pra `<root>/<system_id>/`.
    let dest = root.join(system_id);
    let sid = system_id.to_string();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let f = std::fs::File::open(&zip_tmp).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipArchive::new(f).map_err(|e| format!("zip inválido: {e}"))?;
        let tmp = dest.with_extension("part");
        let _ = std::fs::remove_dir_all(&tmp);
        let mut has_image = false;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
            // pasta ou link simbólico: nada a gravar
            if !entry.is_file() {
                continue;
            }
            let Some(name) = entry.enclosed_name() else {
                continue;
            };
            let Some(rel) = remap_entry(name.as_ref(), &sid) else {
                continue;
            };
            has_image |= rel
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"));
            let out = tmp.join(&rel);
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut w = std::fs::File::create(&out).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut w).map_err(|e| e.to_string())?;
        }
        let _ = std::fs::remove_file(&zip_tmp);
        if !has_image {
            return Err(format!("nenhuma imagem de moldura encontrada em {sid}"));
        }
        std::fs::remove_dir_all(&dest).ok();
        std::fs::rename(&tmp, &dest).map_err(|e| format!("mover pra {}: {e}", dest.display()))?;
        log::info!("bezel: pack de {sid} extraído em {}", dest.display());
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;

    if let Some(head) = head {
        let mut v = Versions::load(&root);
        v.installed.insert(system_id.to_string(), head.clone());
        v.latest.insert(system_id.to_string(), head);
        v.save(&root);
    }

    // 3. re-importa a árvore inteira (todos os sistemas já baixados).
    let _ = progress.send(DownloadProgress {
        system_id: system_id.to_string(),
        received,
        total,
        phase: "import",
    });
    crate::decoration::import_downloaded_pack(pool, &root).await
}

/// `<pack_root>/.versions.json`: o commit de cada sistema baixado e a última
/// consulta ao GitHub. O scan de decorações só lê `.png`, então o arquivo não
/// atrapalha a importação.
#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Versions {
    #[serde(default)]
    installed: std::collections::BTreeMap<String, Commit>,
    #[serde(default)]
    latest: std::collections::BTreeMap<String, Commit>,
    /// Epoch em segundos da última consulta (todas as instaladas).
    #[serde(default)]
    checked_at: u64,
}

impl Versions {
    fn path(root: &Path) -> PathBuf {
        root.join(".versions.json")
    }
    fn load(root: &Path) -> Self {
        std::fs::read(Self::path(root))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    fn save(&self, root: &Path) {
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::write(Self::path(root), b);
        }
    }
}

/// A API do GitHub sem login aceita 60 consultas por hora por IP; com o
/// resultado guardado por 6 h, abrir Molduras não gasta consultas.
const CHECK_EVERY_SECS: u64 = 6 * 60 * 60;

/// Sistemas baixados com versão nova no The Bezel Project. Consulta o GitHub
/// no máximo a cada 6 h (`force` ignora o prazo); sem rede, usa a última
/// consulta guardada.
pub async fn updates(decorations_dir: &Path, force: bool) -> Vec<String> {
    let root = pack_root(decorations_dir);
    let mut v = Versions::load(&root);
    let installed: Vec<(&str, &str)> = CATALOG
        .iter()
        .filter(|(sid, _, _)| dir_has_files(&root.join(sid)))
        .map(|(sid, repo, _)| (*sid, *repo))
        .collect();
    if force || now_secs().saturating_sub(v.checked_at) >= CHECK_EVERY_SECS {
        let mut ok = true;
        for (sid, repo) in &installed {
            let got = refresh_latest(
                "thebezelproject",
                repo,
                v.installed.get(*sid),
                v.latest.get(*sid),
            )
            .await;
            match got {
                Some(c) => {
                    v.latest.insert((*sid).to_string(), c);
                }
                None => {
                    log::warn!("bezel: commit de {repo} não consultado");
                    ok = false;
                }
            }
        }
        if ok {
            v.checked_at = now_secs();
        }
        v.save(&root);
    }
    installed
        .iter()
        .filter(|(sid, _)| {
            v.latest.get(*sid).is_some_and(|latest| {
                let dir_date = installed_at(&root.join(sid));
                is_outdated(v.installed.get(*sid), latest, dir_date.as_deref())
            })
        })
        .map(|(sid, _)| (*sid).to_string())
        .collect()
}

/// Traduz uma entrada do zip do Bezel Project pra o caminho relativo dentro de
/// pasta de instalação do sistema. Só `retroarch/overlay/**`.
///
/// - `…/retroarch/overlay/GameBezels/<qualquer>/<...>` → `GameBezels/<sid>/<...>`
/// - `…/retroarch/overlay/<Sistema>.png|.cfg` (arquivo solto) → `<sid>.<ext>`
fn remap_entry(name: &Path, sid: &str) -> Option<PathBuf> {
    let comps: Vec<&std::ffi::OsStr> = name.iter().collect();
    // pula o dir raiz do zip (`bezelproject-X-master/`)
    let after_root = comps.get(1..)?;
    let rest = match after_root {
        [a, b, tail @ ..]
            if a.eq_ignore_ascii_case("retroarch") && b.eq_ignore_ascii_case("overlay") =>
        {
            tail
        }
        _ => return None,
    };
    match rest {
        [] => None,
        // moldura de sistema solta
        [file] => {
            let ext = Path::new(file).extension()?.to_str()?.to_ascii_lowercase();
            let stem = Path::new(file).file_stem()?.to_str()?;
            // MAME e WonderSwan publicam duas orientações. O padrão do
            // sistema usa a horizontal, como os outros pacotes.
            (!stem.to_ascii_lowercase().ends_with("-vertical") && (ext == "png" || ext == "cfg"))
                .then(|| PathBuf::from(format!("{sid}.{ext}")))
        }
        // GameBezels/<qualquer>/<...>  → normaliza a pasta de sistema pro sid
        [g, _sysdir, tail @ ..] if g.eq_ignore_ascii_case("gamebezels") && !tail.is_empty() => {
            let mut p = PathBuf::from("GameBezels").join(sid);
            for c in tail {
                p.push(c);
            }
            Some(p)
        }
        _ => Some(rest.iter().collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_maps_reemu_ids() {
        assert_eq!(repo_for("snes"), Some("bezelproject-SNES"));
        assert_eq!(repo_for("arcade"), Some("bezelproject-MAME"));
        assert_eq!(repo_for("gamecube"), Some("bezelproject-GC"));
        assert_eq!(repo_for("wii"), Some("bezelproject-Wii"));
        assert_eq!(repo_for("psp"), Some("bezelprojectSA-PSP"));
        assert_eq!(repo_for("naomi2"), None);
        let ids: std::collections::HashSet<_> = CATALOG.iter().map(|(id, _, _)| id).collect();
        assert_eq!(ids.len(), CATALOG.len());
    }

    #[test]
    fn shared_packs_map_to_the_library_platform() {
        assert_eq!(overlay_system("fmtownsmarty"), "fm_towns");
        assert_eq!(overlay_system("appleii"), "apple_ii");
        assert_eq!(overlay_system("cdtv"), "amiga");
        assert_eq!(overlay_system("x68000"), "x68000");
    }

    #[test]
    fn remaps_game_bezel_to_system_folder() {
        let p = Path::new("bezelproject-SNES-master/retroarch/overlay/GameBezels/SNES/Super Mario World (USA).png");
        assert_eq!(
            remap_entry(p, "snes").unwrap(),
            PathBuf::from("GameBezels/snes/Super Mario World (USA).png")
        );
    }

    #[test]
    fn remaps_loose_system_frame_to_default_name() {
        let p = Path::new(
            "bezelproject-SNES-master/retroarch/overlay/Super-Nintendo-Entertainment-System.png",
        );
        assert_eq!(remap_entry(p, "snes").unwrap(), PathBuf::from("snes.png"));
    }

    #[test]
    fn downloaded_scopes_support_old_and_new_layouts() {
        for path in ["gamecube/gamecube.png", "gamecube/gamecube/gamecube.png"] {
            assert_eq!(
                downloaded_scope(Path::new(path)),
                Some(("gamecube", DecoScope::System("gamecube".into())))
            );
        }
        assert_eq!(
            downloaded_scope(Path::new("fds/GameBezels/fds/Game.png")),
            Some((
                "fds",
                DecoScope::Rom {
                    system: Some("nes".into()),
                    stem: "Game".into()
                }
            ))
        );
    }

    #[test]
    fn vertical_system_art_does_not_replace_horizontal_art() {
        let path = |orientation| {
            PathBuf::from(format!(
                "bezelproject-MAME-master/retroarch/overlay/MAME-{orientation}.png"
            ))
        };
        assert_eq!(
            remap_entry(&path("Horizontal"), "arcade"),
            Some("arcade.png".into())
        );
        assert_eq!(remap_entry(&path("Vertical"), "arcade"), None);
    }

    #[test]
    fn ignores_non_overlay_paths() {
        let p = Path::new("bezelproject-SNES-master/retroarch/config/Snes9x/Foo.cfg");
        assert!(remap_entry(p, "snes").is_none());
        let p2 = Path::new("bezelproject-SNES-master/README.md");
        assert!(remap_entry(p2, "snes").is_none());
    }
}
