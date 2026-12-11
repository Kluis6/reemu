//! A visão local do cloud save: quais arquivos de save a conta tem neste disco
//! e o hash de cada um. Só leitura: nada aqui cria, move ou apaga arquivo.
//!
//! - arquivos de save de cada ROM da biblioteca em `<save_dir>`, com o stem que
//!   a sessão usa (`emu_session::srm_path`);
//! - memory cards do PS2 em `<system>/pcsx2/memcards/*.ps2`;
//! - VMUs do Dreamcast em `<system>/dc/vmu_save_[a-d][1-8].bin`;
//! - os save states desta máquina (`save_states` no SQLite), com a miniatura
//!   ao lado.
//!
//! Erro de leitura nunca vira "lista vazia": o motor aborta a passada, porque
//! uma lista curta demais faria a base parecer apagada. Só a pasta que não
//! existe (`NotFound`) é uma pasta vazia.

use super::platform::platform_for_system;
use domain::library::{Rom, RomRepository};
use domain::save_state::SaveStateMetadata;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Extensões de save que os cores gravam em `<save_dir>` (`GET_SAVE_DIRECTORY`).
const ROM_SAVE_EXTENSIONS: &[&str] = &[
    "srm", "sav", "rtc", "fs", "eep", "fla", "mcr", "mcd", "bsv", "mpk", "ldci", "sram", "dsv",
];

/// Pasta (relativa à de sistema) dos cartões do PS2 e `core` da linha na nuvem.
const PS2_CORE: &str = "system/pcsx2/memcards";
/// Idem, para os VMUs do Dreamcast.
const DC_CORE: &str = "system/dc";

/// Raízes de saves gravados em pastas dentro de `<save_dir>` (D171).
pub const PSP_SAVEDATA_CORE: &str = "saves/PSP/SAVEDATA";
pub const MELONDS_CORE: &str = "saves/melonDS DS";
pub const DESMUME_CORE: &str = "saves/DeSmuME";
pub const WII_NAND_CORE: &str = "saves/dolphin-emu/User/Wii/title/00010000";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveFile {
    /// `file:<plataforma>/<arquivo>` para os saves de ROM e
    /// `file:<plataforma>/<core>/<arquivo>` para cartões, VMUs e pastas.
    pub key: String,
    /// A ROM dona do arquivo; `None` para cartões, VMUs ou pastas sem par único.
    pub rom_id: Option<String>,
    /// O CRC32 dessa ROM (D113: fica ao lado da base).
    pub rom_crc32: Option<String>,
    /// O UUID do jogo no catálogo Alvanista/GameKave, quando resolvido.
    pub game_uuid: Option<String>,
    pub platform: &'static str,
    /// O campo `core` da linha na nuvem: a pasta, como a porta WebDAV do
    /// Alvanista arquiva esses arquivos, ou a raiz `saves/...` nas pastas.
    /// `None` para os saves unitários de ROM.
    pub core: Option<&'static str>,
    pub filename: String,
    pub path: PathBuf,
    /// `true` quando `path` é um diretório empacotado em `.zip` determinístico.
    pub is_folder: bool,
}

/// SHA-256 (hex minúsculo), tamanho em bytes e mtime (segundos Unix) de um
/// `SaveFile`, seja arquivo unitário ou pasta empacotada (D171).
pub fn hash_save(file: &SaveFile) -> io::Result<(String, u64, i64)> {
    if file.is_folder {
        super::folder::hash_folder(&file.path)
    } else {
        sha256_file(&file.path)
    }
}

/// SHA-256 (hex minúsculo), tamanho em bytes e mtime (segundos Unix).
pub fn sha256_file(path: &Path) -> io::Result<(String, u64, i64)> {
    let mut file = std::fs::File::open(path)?;
    let mtime = file
        .metadata()?
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        size += n as u64;
    }
    let hex = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    Ok((hex, size, mtime))
}

fn is_vmu_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("vmu_save_")
        .and_then(|r| r.strip_suffix(".bin"))
    else {
        return false;
    };
    let b = rest.as_bytes();
    b.len() == 2 && (b'a'..=b'd').contains(&b[0]) && (b'1'..=b'8').contains(&b[1])
}

fn is_ps2_card(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("ps2"))
}

fn is_gc_raw_card(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("raw") || e.eq_ignore_ascii_case("gcp"))
}

fn is_gc_gci_file(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("gci"))
}

fn join_rel_path(base: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .fold(base.to_path_buf(), |p, seg| p.join(seg))
}

fn io_err(path: &Path, e: &io::Error) -> String {
    format!("{}: {e}", path.display())
}

/// Um rótulo curto e estável para o log no lugar do nome de um save ou de
/// uma chave (NFR-4: o log, que vai para o diagnóstico, nunca leva o nome de
/// uma ROM): os 8 primeiros hex do SHA-256 do texto.
pub fn log_tag(name: &str) -> String {
    let hex: String = Sha256::digest(name.as_bytes())
        .iter()
        .take(4)
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("#{hex}")
}

/// Erro de um arquivo de save: a pasta e o rótulo do nome, nunca o nome.
fn file_err(path: &Path, e: &io::Error) -> String {
    let dir = path.parent().unwrap_or(Path::new(""));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    format!("{} {}: {e}", dir.display(), log_tag(&name))
}

/// Arquivos regulares de `dir` cujo nome passa em `accept`, em ordem de nome.
/// Pasta inexistente é lista vazia; qualquer outro erro é erro.
fn system_files(
    dir: &Path,
    accept: impl Fn(&str) -> bool,
) -> Result<Vec<(String, PathBuf)>, String> {
    #[cfg(test)]
    probe::hit(dir);
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io_err(dir, &e)),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| io_err(dir, &e))?;
        let is_file = entry.file_type().map_err(|e| file_err(&entry.path(), &e))?;
        if !is_file.is_file() {
            continue;
        }
        if let Ok(name) = entry.file_name().into_string() {
            if accept(&name) {
                found.push((name, entry.path()));
            }
        }
    }
    found.sort();
    Ok(found)
}

/// Plataforma, `core` e filtro de nome de um grupo de arquivos de sistema.
type SystemGroup = (&'static str, &'static str, fn(&str) -> bool);

const SYSTEM_GROUPS: [SystemGroup; 2] = [
    ("ps2", PS2_CORE, is_ps2_card),
    ("dreamcast", DC_CORE, is_vmu_name),
];

/// As pastas dos cartões e VMUs dentro da pasta de sistema.
pub fn system_dirs(system_dir: &Path) -> Vec<PathBuf> {
    SYSTEM_GROUPS
        .iter()
        .map(|(_, core, _)| system_dir.join(core.strip_prefix("system/").unwrap_or(core)))
        .collect()
}

/// Cartões de memória brutos (`.raw`, `.gcp`) e saves individuais (`.gci`) do
/// Dolphin GameCube dentro de `<save_dir>/dolphin-emu/User/GC`. O campo `core`
/// segue exatamente o caminho relativo à pasta `saves/` da porta WebDAV do
/// Alvanista (`savedav/path.go`), mantendo plataforma `"gcn"`.
pub const DOLPHIN_GC_GROUPS: [SystemGroup; 10] = [
    ("gcn", "dolphin-emu/User/GC", is_gc_raw_card),
    ("gcn", "dolphin-emu/User/GC/USA", is_gc_raw_card),
    ("gcn", "dolphin-emu/User/GC/EUR", is_gc_raw_card),
    ("gcn", "dolphin-emu/User/GC/JAP", is_gc_raw_card),
    ("gcn", "dolphin-emu/User/GC/USA/Card A", is_gc_gci_file),
    ("gcn", "dolphin-emu/User/GC/USA/Card B", is_gc_gci_file),
    ("gcn", "dolphin-emu/User/GC/EUR/Card A", is_gc_gci_file),
    ("gcn", "dolphin-emu/User/GC/EUR/Card B", is_gc_gci_file),
    ("gcn", "dolphin-emu/User/GC/JAP/Card A", is_gc_gci_file),
    ("gcn", "dolphin-emu/User/GC/JAP/Card B", is_gc_gci_file),
];

/// As pastas de cartões e `.gci` do Dolphin GameCube dentro de `<save_dir>`.
pub fn save_card_dirs(save_dir: &Path) -> Vec<PathBuf> {
    DOLPHIN_GC_GROUPS
        .iter()
        .map(|(_, core, _)| join_rel_path(save_dir, core))
        .collect()
}

/// Sistema do ReEmu, `core` na nuvem e subpasta relativa a `<save_dir>` para
/// saves gravados em diretórios (D171).
type FolderGroup = (&'static str, &'static str, &'static str);

const FOLDER_GROUPS: [FolderGroup; 4] = [
    ("psp", PSP_SAVEDATA_CORE, "PSP/SAVEDATA"),
    ("nds", MELONDS_CORE, "melonDS DS"),
    ("nds", DESMUME_CORE, "DeSmuME"),
    ("wii", WII_NAND_CORE, "dolphin-emu/User/Wii/title/00010000"),
];

/// As raízes de saves em pasta dentro de `<save_dir>` (onde temporários
/// `*.sync-tmp` também são varridos).
pub fn folder_group_dirs(save_dir: &Path) -> Vec<PathBuf> {
    FOLDER_GROUPS
        .iter()
        .map(|(_, _, rel)| join_rel_path(save_dir, rel))
        .collect()
}

/// O `system_id` do ReEmu ao qual pertence um `core` de save em pasta.
pub fn folder_system_for_core(core: &str) -> Option<&'static str> {
    FOLDER_GROUPS
        .iter()
        .find(|(_, grp_core, _)| *grp_core == core)
        .map(|(sys, _, _)| *sys)
}

fn norm_alnum_upper(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Converte um Title ID Low da NAND do Wii (`524d4345`, 8 dígitos hex) nos 4
/// caracteres ASCII maiúsculos do código do disco (`RMCE`).
fn decode_wii_title_code(slot_name: &str) -> Option<String> {
    if slot_name.len() != 8 || !slot_name.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut code = String::with_capacity(4);
    for chunk in slot_name.as_bytes().chunks_exact(2) {
        let hex_str = std::str::from_utf8(chunk).ok()?;
        let byte = u8::from_str_radix(hex_str, 16).ok()?;
        if !byte.is_ascii_alphanumeric() {
            return None;
        }
        code.push((byte as char).to_ascii_uppercase());
    }
    Some(code)
}

/// Nome de pasta extraído de `<SLOT>.zip`: exige `plain_name`, sufixo `.zip` e
/// proíbe `.`, `..` ou `.sync-tmp`.
fn folder_slot_dir_name(filename: &str) -> Option<&str> {
    if !plain_name(filename) || filename.len() <= 4 {
        return None;
    }
    let (slot, ext) = filename.split_at(filename.len() - 4);
    if !ext.eq_ignore_ascii_case(".zip") {
        return None;
    }
    if slot.is_empty()
        || slot == "."
        || slot == ".."
        || slot.ends_with(super::folder::TMP_SUFFIX)
        || !plain_name(slot)
    {
        return None;
    }
    Some(slot)
}

/// Subpastas imediatas de `dir` que contêm pelo menos um arquivo regular.
fn folder_dirs(dir: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io_err(dir, &e)),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| io_err(dir, &e))?;
        let path = entry.path();
        let ft = entry.file_type().map_err(|e| file_err(&path, &e))?;
        if ft.is_symlink() || !ft.is_dir() {
            continue;
        }
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.ends_with(super::folder::TMP_SUFFIX) || !plain_name(&name) {
            continue;
        }
        if super::folder::has_regular_files(&path).map_err(|e| file_err(&path, &e))? {
            found.push((name, path));
        }
    }
    found.sort();
    Ok(found)
}

/// Nome de arquivo sem pasta: nada de `/`, `\`, `:` nem `..`. Um nome que vem
/// da nuvem nunca escolhe a pasta onde o arquivo vai parar.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':', '\0'])
        && Path::new(name).file_name().is_some_and(|n| n == name)
}

/// Plataforma, `core` (só cartões e VMUs) e nome de arquivo de uma chave
/// `file:<plataforma>/<arquivo>` ou `file:<plataforma>/<core>/<arquivo>`.
pub fn parse_key(key: &str) -> Option<(&str, Option<&str>, &str)> {
    let rest = key.strip_prefix("file:")?;
    let (platform, path) = rest.split_once('/')?;
    Some(match path.rsplit_once('/') {
        Some((core, filename)) => (platform, Some(core), filename),
        None => (platform, None, path),
    })
}

/// UUID canônico (36 caracteres hex minúsculos separados por hífens).
pub fn clean_uuid(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.len() != 36 {
        return None;
    }
    for (idx, b) in s.bytes().enumerate() {
        if matches!(idx, 8 | 13 | 18 | 23) {
            if b != b'-' {
                return None;
            }
        } else if !b.is_ascii_hexdigit() {
            return None;
        }
    }
    Some(s.to_ascii_lowercase())
}

/// CRC32 canônico de 8 dígitos hexadecimais minúsculos.
pub fn clean_crc32_hex(raw: &str) -> Option<String> {
    let s = raw.trim();
    (s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| s.to_ascii_lowercase())
}

/// O `slug` enviado nos saves unitários de ROM quando o CRC32 é válido.
pub fn crc32_slug(raw: &str) -> Option<String> {
    clean_crc32_hex(raw).map(|h| format!("crc32:{h}"))
}

/// Extrai os 8 dígitos hex minúsculos de um `slug` no formato `crc32:<8hex>`.
pub fn parse_crc32_slug(slug: &str) -> Option<String> {
    let s = slug.trim();
    if s.len() == 14 && s[..6].eq_ignore_ascii_case("crc32:") {
        clean_crc32_hex(&s[6..])
    } else {
        None
    }
}

/// `rom_id -> game_uuid` canônico, combinando `game_metadata` e `rom_resolution`.
pub async fn rom_game_uuids(db: &db::Db) -> Result<HashMap<String, String>, String> {
    let mut out = HashMap::new();
    let summaries = db::MetadataRepo::new(db.clone())
        .library_summaries()
        .await
        .map_err(|e| format!("metadados de ROMs: {e}"))?;
    for (rom_id, sum) in summaries {
        if let Some(u) = sum.game_uuid.as_deref().and_then(clean_uuid) {
            out.insert(rom_id, u);
        }
    }
    let found = db::RomResolutionRepo::new(db.clone())
        .all_found()
        .await
        .map_err(|e| format!("resolução de ROMs: {e}"))?;
    for res in found {
        if let Some(u) = res.game_uuid.as_deref().and_then(clean_uuid) {
            out.insert(res.rom_id, u);
        }
    }
    Ok(out)
}

/// Uma ROM da biblioteca, pelo que o cloud save precisa dela.
#[derive(Debug, Clone)]
struct RomRef {
    id: String,
    stem: String,
    crc32: String,
    game_uuid: Option<String>,
    platform: &'static str,
}

#[derive(Debug, Clone)]
struct FolderRomRef {
    id: String,
    crc32: String,
    system_id: String,
    stem: Option<String>,
    norm_serial: Option<String>,
}

/// O que `account_saves` achou: os arquivos de save em disco agora e, para
/// cada ROM da biblioteca, onde o save dela fica (exista ou não), para um
/// save que só a nuvem tem saber onde descer.
#[derive(Debug, Default)]
pub struct LocalSaves {
    /// Os arquivos em disco, na ordem das ROMs da biblioteca e depois cartões,
    /// VMUs e pastas. Chave ou caminho repetido fica uma vez só (duas ROMs de
    /// mesmo stem dividem o mesmo arquivo).
    pub files: Vec<SaveFile>,
    save_dir: PathBuf,
    system_dir: PathBuf,
    /// Stem do save -> as ROMs com esse stem, na ordem da biblioteca.
    stems: HashMap<String, Vec<RomRef>>,
    /// Plataforma da nuvem -> ROMs dessa plataforma com stem válido, na ordem da biblioteca.
    roms_by_platform: HashMap<&'static str, Vec<RomRef>>,
    /// Id da ROM -> `game_uuid` resolvido no catálogo.
    game_uuids: HashMap<String, String>,
    /// Id da ROM -> plataforma da nuvem.
    platforms: HashMap<String, &'static str>,
    /// Id da ROM -> `system_id` do ReEmu.
    systems: HashMap<String, String>,
    /// ROMs candidatas a donas de saves em pasta (`psp`, `nds`).
    folder_roms: Vec<FolderRomRef>,
}

impl LocalSaves {
    fn owner_for_folder(
        &self,
        system_id: &str,
        slot_name: &str,
    ) -> (Option<String>, Option<String>) {
        if system_id == "wii" {
            if let Some(code4) = decode_wii_title_code(slot_name) {
                if let Some(r) = self.folder_roms.iter().find(|r| {
                    r.system_id == "wii"
                        && r.norm_serial
                            .as_deref()
                            .is_some_and(|ser| ser.starts_with(&code4))
                }) {
                    return (Some(r.id.clone()), Some(r.crc32.clone()));
                }
            }
        }
        let norm_slot = norm_alnum_upper(slot_name);
        if norm_slot.len() >= 8 {
            if let Some(r) = self.folder_roms.iter().find(|r| {
                r.system_id == system_id
                    && r.norm_serial
                        .as_deref()
                        .is_some_and(|ser| ser.len() >= 8 && norm_slot.starts_with(ser))
            }) {
                return (Some(r.id.clone()), Some(r.crc32.clone()));
            }
        }
        let folded = fold(slot_name);
        if let Some(r) = self.folder_roms.iter().find(|r| {
            r.system_id == system_id && r.stem.as_deref().is_some_and(|st| fold(st) == folded)
        }) {
            return (Some(r.id.clone()), Some(r.crc32.clone()));
        }
        (None, None)
    }

    fn folder_saves_for_system(&self, only_system: Option<&str>) -> Result<Vec<SaveFile>, String> {
        let mut out = Vec::new();
        for (sys, core, rel) in FOLDER_GROUPS {
            if only_system.is_some_and(|s| s != sys) {
                continue;
            }
            let platform = platform_for_system(sys);
            for (slot_name, path) in folder_dirs(&join_rel_path(&self.save_dir, rel))? {
                let filename = format!("{slot_name}.zip");
                let (rom_id, rom_crc32) = self.owner_for_folder(sys, &slot_name);
                let game_uuid = rom_id
                    .as_deref()
                    .and_then(|id| self.rom_game_uuid(id))
                    .map(str::to_owned);
                out.push(SaveFile {
                    key: format!("file:{platform}/{core}/{filename}"),
                    rom_id,
                    rom_crc32,
                    game_uuid,
                    platform,
                    core: Some(core),
                    filename,
                    path,
                    is_folder: true,
                });
            }
        }
        Ok(out)
    }

    /// Onde fica, neste disco, o save de ROM chamado `filename`: um por
    /// plataforma das ROMs com esse stem, exista o arquivo ou não. Nome com
    /// pasta ou extensão que não é de save não tem lugar.
    pub fn rom_slots(&self, filename: &str) -> Vec<SaveFile> {
        let Some((stem, ext)) = filename.rsplit_once('.') else {
            return Vec::new();
        };
        if !plain_name(filename) || !ROM_SAVE_EXTENSIONS.contains(&ext) {
            return Vec::new();
        }
        let Some(stem_roms) = self.stems.get(stem) else {
            return Vec::new();
        };
        let mut platforms = HashSet::new();
        stem_roms
            .iter()
            .filter(|r| platforms.insert(r.platform))
            .map(|r| {
                let game_uuid = r.game_uuid.clone().or_else(|| {
                    stem_roms
                        .iter()
                        .filter(|o| o.platform == r.platform)
                        .find_map(|o| o.game_uuid.clone())
                });
                SaveFile {
                    key: format!("file:{}/{filename}", r.platform),
                    rom_id: Some(r.id.clone()),
                    rom_crc32: Some(r.crc32.clone()),
                    game_uuid,
                    platform: r.platform,
                    core: None,
                    filename: filename.to_owned(),
                    path: self.save_dir.join(filename),
                    is_folder: false,
                }
            })
            .collect()
    }

    /// Há uma ROM local nesta plataforma com exatamente este stem?
    pub fn has_exact_rom_stem(&self, platform: &str, stem: &str) -> bool {
        self.stems.get(stem).is_some_and(|list| {
            list.iter()
                .any(|r| platform == "other" || r.platform == platform)
        })
    }

    /// Casamento de fallback para um save unitário de ROM (`core == None`,
    /// extensão em `ROM_SAVE_EXTENSIONS`) quando não existe ROM local na mesma
    /// plataforma com o stem exato de `remote_filename`: casa por `crc32`
    /// (`slug == "crc32:<8hex>"`) ou por `game_uuid` na plataforma remota e
    /// devolve a vaga local com o stem da ROM encontrada aqui.
    pub fn fallback_rom_slot(
        &self,
        remote_platform: &str,
        remote_filename: &str,
        remote_game_uuid: Option<&str>,
        remote_slug: Option<&str>,
    ) -> Option<SaveFile> {
        if !plain_name(remote_filename) {
            return None;
        }
        let (remote_stem, raw_ext) = remote_filename.rsplit_once('.')?;
        let ext = ROM_SAVE_EXTENSIONS
            .iter()
            .copied()
            .find(|e| e.eq_ignore_ascii_case(raw_ext))?;
        if self.has_exact_rom_stem(remote_platform, remote_stem) {
            return None;
        }
        let want_uuid = remote_game_uuid.and_then(clean_uuid);
        let want_crc = remote_slug.and_then(parse_crc32_slug);
        if want_uuid.is_none() && want_crc.is_none() {
            return None;
        }
        let candidates = self.roms_by_platform.get(remote_platform)?;
        let matched = want_crc
            .as_deref()
            .and_then(|crc| {
                candidates.iter().find(|r| {
                    clean_crc32_hex(&r.crc32).as_deref() == Some(crc)
                        && !(want_uuid.is_some()
                            && r.game_uuid.is_some()
                            && r.game_uuid != want_uuid)
                })
            })
            .or_else(|| {
                let uid = want_uuid.as_deref()?;
                candidates
                    .iter()
                    .find(|r| r.game_uuid.as_deref() == Some(uid))
            })?;
        let local_filename = format!("{}.{ext}", matched.stem);
        self.rom_slots(&local_filename)
            .into_iter()
            .find(|s| s.platform == matched.platform)
    }

    /// Onde fica um cartão do PS2 ou um VMU (`core` é a pasta, como na nuvem).
    /// `None` para nome que não é de cartão ou VMU, ou que traz pasta.
    pub fn system_slot(&self, core: &str, filename: &str) -> Option<SaveFile> {
        if !plain_name(filename) {
            return None;
        }
        let (platform, core, accept) = SYSTEM_GROUPS.iter().find(|g| g.1 == core)?;
        if !accept(filename) {
            return None;
        }
        let rel = core.strip_prefix("system/").unwrap_or(core);
        Some(SaveFile {
            key: format!("file:{platform}/{core}/{filename}"),
            rom_id: None,
            rom_crc32: None,
            game_uuid: None,
            platform,
            core: Some(core),
            filename: filename.to_owned(),
            path: self.system_dir.join(rel).join(filename),
            is_folder: false,
        })
    }

    /// Onde fica um cartão ou `.gci` do Dolphin GameCube dentro de `<save_dir>`.
    pub fn save_card_slot(&self, core: &str, filename: &str) -> Option<SaveFile> {
        if !plain_name(filename) {
            return None;
        }
        let (platform, grp_core, accept) = DOLPHIN_GC_GROUPS.iter().find(|g| g.1 == core)?;
        if !accept(filename) {
            return None;
        }
        Some(SaveFile {
            key: format!("file:{platform}/{grp_core}/{filename}"),
            rom_id: None,
            rom_crc32: None,
            game_uuid: None,
            platform,
            core: Some(grp_core),
            filename: filename.to_owned(),
            path: join_rel_path(&self.save_dir, grp_core).join(filename),
            is_folder: false,
        })
    }

    /// Onde fica uma pasta de save empacotada em `.zip` (`saves/PSP/SAVEDATA`,
    /// `saves/melonDS DS`, `saves/DeSmuME` ou `saves/dolphin-emu/User/Wii/title/00010000`).
    /// `None` para `core` desconhecido ou nome que não termina em `.zip` limpo.
    pub fn folder_slot(&self, core: &str, filename: &str) -> Option<SaveFile> {
        let slot_name = folder_slot_dir_name(filename)?;
        let (sys, grp_core, rel) = FOLDER_GROUPS.iter().find(|g| g.1 == core)?;
        let platform = platform_for_system(sys);
        let (rom_id, rom_crc32) = self.owner_for_folder(sys, slot_name);
        let game_uuid = rom_id
            .as_deref()
            .and_then(|id| self.rom_game_uuid(id))
            .map(str::to_owned);
        Some(SaveFile {
            key: format!("file:{platform}/{grp_core}/{filename}"),
            rom_id,
            rom_crc32,
            game_uuid,
            platform,
            core: Some(grp_core),
            filename: filename.to_owned(),
            path: join_rel_path(&self.save_dir, rel).join(slot_name),
            is_folder: true,
        })
    }

    /// O arquivo de uma chave, exista ou não; `None` quando a chave não é de
    /// nenhuma ROM da biblioteca nem de cartão, VMU ou pasta suportada.
    pub fn slot_for_key(&self, key: &str) -> Option<SaveFile> {
        let (platform, core, filename) = parse_key(key)?;
        match core {
            Some(core) if core.starts_with("saves/") => self
                .folder_slot(core, filename)
                .filter(|s| s.platform == platform),
            Some(core) if core.starts_with("dolphin-emu/") => self
                .save_card_slot(core, filename)
                .filter(|s| s.platform == platform),
            Some(core) => self
                .system_slot(core, filename)
                .filter(|s| s.platform == platform),
            None => self
                .rom_slots(filename)
                .into_iter()
                .find(|s| s.platform == platform),
        }
    }

    /// A plataforma da nuvem de uma ROM da biblioteca.
    pub fn rom_platform(&self, rom_id: &str) -> Option<&'static str> {
        self.platforms.get(rom_id).copied()
    }

    /// O `game_uuid` resolvido no catálogo para uma ROM da biblioteca.
    pub fn rom_game_uuid(&self, rom_id: &str) -> Option<&str> {
        self.game_uuids.get(rom_id).map(String::as_str)
    }

    /// Um save sem `rom_id` (cartão, VMU ou pasta sem serial casado) pertence
    /// ao escopo de `rom_id`? Nas pastas `other`, restringe pelo `system_id`
    /// exato (`psp` vs `nds`), nunca misturando com outros sistemas `other`.
    pub fn rom_matches_unowned_save(&self, rom_id: &str, file: &SaveFile) -> bool {
        if let Some(req_sys) = file.core.and_then(folder_system_for_core) {
            self.systems.get(rom_id).map(String::as_str) == Some(req_sys)
        } else {
            self.rom_platform(rom_id) == Some(file.platform)
        }
    }
}

/// O stem dos saves de uma ROM: o mesmo que a sessão usa para o `.srm`, e o
/// mesmo dos states dela na nuvem.
fn save_stem(rom: &Rom) -> Option<String> {
    rom_stem(&rom.file_path)
}

/// Onde os saves de uma ROM ficam neste disco, existam ou não: um por
/// extensão de save, na ordem de `ROM_SAVE_EXTENSIONS`.
pub fn rom_slot_files(rom: &Rom, save_dir: &Path) -> Vec<SaveFile> {
    rom_slot_files_with_uuid(rom, None, save_dir)
}

pub fn rom_slot_files_with_uuid(
    rom: &Rom,
    game_uuid: Option<&str>,
    save_dir: &Path,
) -> Vec<SaveFile> {
    let Some(stem) = save_stem(rom) else {
        return Vec::new();
    };
    let clean_game_uuid = game_uuid.and_then(clean_uuid);
    let platform = platform_for_system(&rom.system_id);
    ROM_SAVE_EXTENSIONS
        .iter()
        .map(|ext| {
            let filename = format!("{stem}.{ext}");
            SaveFile {
                key: format!("file:{platform}/{filename}"),
                rom_id: Some(rom.id.clone()),
                rom_crc32: Some(rom.crc32.clone()),
                game_uuid: clean_game_uuid.clone(),
                platform,
                core: None,
                path: save_dir.join(&filename),
                filename,
                is_folder: false,
            }
        })
        .collect()
}

/// Os cartões e `.gci` do Dolphin GameCube em `<save_dir>/dolphin-emu/User/GC`
/// para `platform` (`"gcn"`). Erro de leitura é erro.
pub fn save_card_saves(save_dir: &Path, platform: &str) -> Result<Vec<SaveFile>, String> {
    let mut out = Vec::new();
    for (p, core, accept) in DOLPHIN_GC_GROUPS {
        if p != platform {
            continue;
        }
        let dir = join_rel_path(save_dir, core);
        for (filename, path) in system_files(&dir, accept)? {
            out.push(SaveFile {
                key: format!("file:{p}/{core}/{filename}"),
                rom_id: None,
                rom_crc32: None,
                game_uuid: None,
                platform: p,
                core: Some(core),
                filename,
                path,
                is_folder: false,
            });
        }
    }
    Ok(out)
}

/// Os cartões e VMUs em disco da plataforma `platform` (nenhum para as
/// plataformas sem arquivo de sistema). Erro de leitura é erro.
pub fn system_saves(system_dir: &Path, platform: &str) -> Result<Vec<SaveFile>, String> {
    let mut out = Vec::new();
    for (p, core, accept) in SYSTEM_GROUPS {
        if p != platform {
            continue;
        }
        // `core` é "system/<pasta>": a pasta no disco é relativa à de sistema.
        let rel = core.strip_prefix("system/").unwrap_or(core);
        for (filename, path) in system_files(&system_dir.join(rel), accept)? {
            out.push(SaveFile {
                key: format!("file:{p}/{core}/{filename}"),
                rom_id: None,
                rom_crc32: None,
                game_uuid: None,
                platform: p,
                core: Some(core),
                filename,
                path,
                is_folder: false,
            });
        }
    }
    Ok(out)
}

/// Como o disco compara os nomes dos arquivos. Os testes escolhem a regra,
/// e assim a do Linux também roda no Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameCase {
    /// Sem maiúsculas: `Game.srm` e `game.srm` são o mesmo arquivo.
    Fold,
    /// Exato: são dois arquivos.
    Exact,
}

impl NameCase {
    /// A deste sistema: sem maiúsculas no Windows e no macOS (os sistemas de
    /// arquivos de lá não as distinguem), exata no resto.
    pub const HERE: Self = if cfg!(any(windows, target_os = "macos")) {
        Self::Fold
    } else {
        Self::Exact
    };

    /// O nome como o disco compara.
    pub fn of(self, name: &str) -> String {
        match self {
            Self::Fold => name.to_lowercase(),
            Self::Exact => name.to_owned(),
        }
    }
}

/// O nome como o disco daqui compara.
fn fold(name: &str) -> String {
    NameCase::HERE.of(name)
}

/// Os nomes (já em `fold`) dos arquivos regulares de `dir`, numa leitura só
/// da pasta. Pasta inexistente é conjunto vazio; outro erro é erro.
fn file_names(dir: &Path) -> Result<HashSet<String>, String> {
    #[cfg(test)]
    probe::hit(dir);
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(HashSet::new()),
        Err(e) => return Err(io_err(dir, &e)),
    };
    let mut names = HashSet::new();
    for entry in entries {
        let entry = entry.map_err(|e| io_err(dir, &e))?;
        let kind = entry.file_type().map_err(|e| file_err(&entry.path(), &e))?;
        let regular = if kind.is_symlink() {
            // Um link vale pelo que ele aponta, como no `metadata` de um caminho.
            match std::fs::metadata(entry.path()) {
                Ok(m) => m.is_file(),
                Err(e) if e.kind() == io::ErrorKind::NotFound => false,
                Err(e) => return Err(file_err(&entry.path(), &e)),
            }
        } else {
            kind.is_file()
        };
        if let (true, Ok(name)) = (regular, entry.file_name().into_string()) {
            names.insert(fold(&name));
        }
    }
    Ok(names)
}

/// O arquivo existe e é regular? Só "não existe" vale `false`; outro erro é
/// erro.
fn is_file_at(path: &Path) -> Result<bool, String> {
    #[cfg(test)]
    probe::hit(path.parent().unwrap_or(path));
    match std::fs::metadata(path) {
        Ok(m) => Ok(m.is_file()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(file_err(path, &e)),
    }
}

/// Quantas vezes cada pasta foi consultada (só nos testes): prova que a
/// passada de uma ROM não lê a biblioteca inteira e que a passada completa lê
/// a pasta de saves uma vez.
#[cfg(test)]
pub(crate) mod probe {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    static HITS: Mutex<Option<HashMap<PathBuf, usize>>> = Mutex::new(None);

    pub fn hit(dir: &Path) {
        let mut hits = HITS.lock().unwrap_or_else(|p| p.into_inner());
        *hits
            .get_or_insert_with(HashMap::new)
            .entry(dir.to_owned())
            .or_default() += 1;
    }

    pub fn count(dir: &Path) -> usize {
        let hits = HITS.lock().unwrap_or_else(|p| p.into_inner());
        hits.as_ref().and_then(|h| h.get(dir).copied()).unwrap_or(0)
    }
}

/// Um arquivo por caminho e por chave: o primeiro que chega fica (duas ROMs
/// de mesmo stem dividem o mesmo arquivo).
#[derive(Default)]
struct Seen {
    keys: HashSet<String>,
    paths: HashSet<PathBuf>,
}

impl Seen {
    fn push(&mut self, files: &mut Vec<SaveFile>, file: SaveFile) {
        if self.paths.insert(file.path.clone()) && self.keys.insert(file.key.clone()) {
            files.push(file);
        }
    }
}

async fn list_roms(repo: &dyn RomRepository) -> Result<Vec<Rom>, String> {
    repo.list().await.map_err(|e| format!("lista de ROMs: {e}"))
}

/// O mapa da biblioteca (stem, serial, `game_uuid` e plataforma de cada ROM), sem tocar o disco.
fn index(
    roms: &[Rom],
    game_uuids: HashMap<String, String>,
    save_dir: &Path,
    system_dir: &Path,
) -> LocalSaves {
    let mut saves = LocalSaves {
        save_dir: save_dir.to_owned(),
        system_dir: system_dir.to_owned(),
        game_uuids,
        ..LocalSaves::default()
    };
    for rom in roms {
        let platform = platform_for_system(&rom.system_id);
        let game_uuid = saves.game_uuids.get(&rom.id).cloned();
        saves.platforms.insert(rom.id.clone(), platform);
        saves.systems.insert(rom.id.clone(), rom.system_id.clone());
        let stem = save_stem(rom);
        if let Some(ref st) = stem {
            let rom_ref = RomRef {
                id: rom.id.clone(),
                stem: st.clone(),
                crc32: rom.crc32.clone(),
                game_uuid,
                platform,
            };
            saves
                .stems
                .entry(st.clone())
                .or_default()
                .push(rom_ref.clone());
            saves
                .roms_by_platform
                .entry(platform)
                .or_default()
                .push(rom_ref);
        }
        if FOLDER_GROUPS
            .iter()
            .any(|(sys, _, _)| *sys == rom.system_id)
        {
            let norm_serial = rom
                .serial
                .as_deref()
                .map(norm_alnum_upper)
                .filter(|s| s.len() >= 8 || (rom.system_id == "wii" && s.len() >= 4));
            saves.folder_roms.push(FolderRomRef {
                id: rom.id.clone(),
                crc32: rom.crc32.clone(),
                system_id: rom.system_id.clone(),
                stem,
                norm_serial,
            });
        }
    }
    saves
}

/// Leitura de disco fora das tarefas do Tokio: o prazo de antes de abrir um
/// jogo vale no meio dela, e o app não para enquanto ela roda.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| format!("leitura dos saves interrompida: {e}"))?
}

/// O mapa da biblioteca, sem arquivo nenhum: onde o save de cada chave fica,
/// incluindo os `game_uuid` resolvidos no banco. Só o SQLite, sem tocar o disco.
pub async fn library_with_db(
    db: &db::Db,
    repo: &dyn RomRepository,
    save_dir: &Path,
    system_dir: &Path,
) -> Result<LocalSaves, String> {
    let roms = list_roms(repo).await?;
    let uuids = rom_game_uuids(db).await?;
    Ok(index(&roms, uuids, save_dir, system_dir))
}

#[cfg(test)]
pub async fn account_saves(
    repo: &dyn RomRepository,
    save_dir: &Path,
    system_dir: &Path,
) -> Result<LocalSaves, String> {
    let roms = list_roms(repo).await?;
    account_saves_from(roms, HashMap::new(), save_dir, system_dir).await
}

/// Os arquivos de save da conta que existem agora neste disco (`files`) e o
/// mapa de onde fica o save de cada ROM (com `game_uuid` resolvidos no banco).
/// A pasta de saves é lida uma vez, não um arquivo por ROM. Erro de leitura é
/// erro: o motor aborta a passada.
pub async fn account_saves_with_db(
    db: &db::Db,
    repo: &dyn RomRepository,
    save_dir: &Path,
    system_dir: &Path,
) -> Result<LocalSaves, String> {
    let roms = list_roms(repo).await?;
    let uuids = rom_game_uuids(db).await?;
    account_saves_from(roms, uuids, save_dir, system_dir).await
}

async fn account_saves_from(
    roms: Vec<Rom>,
    uuids: HashMap<String, String>,
    save_dir: &Path,
    system_dir: &Path,
) -> Result<LocalSaves, String> {
    let (save_dir, system_dir) = (save_dir.to_owned(), system_dir.to_owned());
    blocking(move || {
        let mut saves = index(&roms, uuids, &save_dir, &system_dir);
        let names = file_names(&save_dir)?;
        let mut seen = Seen::default();
        for rom in &roms {
            let game_uuid = saves.rom_game_uuid(&rom.id);
            for file in rom_slot_files_with_uuid(rom, game_uuid, &save_dir) {
                if names.contains(&fold(&file.filename)) {
                    seen.push(&mut saves.files, file);
                }
            }
        }
        for (platform, _, _) in SYSTEM_GROUPS {
            for file in system_saves(&system_dir, platform)? {
                seen.push(&mut saves.files, file);
            }
        }
        for file in save_card_saves(&save_dir, "gcn")? {
            seen.push(&mut saves.files, file);
        }
        for file in saves.folder_saves_for_system(None)? {
            seen.push(&mut saves.files, file);
        }
        Ok(saves)
    })
    .await
}

#[cfg(test)]
pub async fn rom_saves(
    repo: &dyn RomRepository,
    save_dir: &Path,
    system_dir: &Path,
    rom_id: &str,
) -> Result<Option<LocalSaves>, String> {
    let roms = list_roms(repo).await?;
    rom_saves_from(roms, HashMap::new(), save_dir, system_dir, rom_id).await
}

/// Só os saves de uma ROM: as vagas dela em `<save_dir>`, os cartões e VMUs da
/// plataforma dela e as pastas de save do sistema dela (`psp`, `nds`), com os
/// `game_uuid` resolvidos no banco. `None` quando a ROM não está na biblioteca.
pub async fn rom_saves_with_db(
    db: &db::Db,
    repo: &dyn RomRepository,
    save_dir: &Path,
    system_dir: &Path,
    rom_id: &str,
) -> Result<Option<LocalSaves>, String> {
    let roms = list_roms(repo).await?;
    let uuids = rom_game_uuids(db).await?;
    rom_saves_from(roms, uuids, save_dir, system_dir, rom_id).await
}

async fn rom_saves_from(
    roms: Vec<Rom>,
    uuids: HashMap<String, String>,
    save_dir: &Path,
    system_dir: &Path,
    rom_id: &str,
) -> Result<Option<LocalSaves>, String> {
    let (save_dir, system_dir, rom_id) = (
        save_dir.to_owned(),
        system_dir.to_owned(),
        rom_id.to_owned(),
    );
    blocking(move || {
        let mut saves = index(&roms, uuids, &save_dir, &system_dir);
        let Some(rom) = roms.iter().find(|r| r.id == rom_id) else {
            return Ok(None);
        };
        let mut seen = Seen::default();
        let game_uuid = saves.rom_game_uuid(&rom.id).map(str::to_owned);
        for slot in rom_slot_files_with_uuid(rom, game_uuid.as_deref(), &save_dir) {
            let file = saves
                .rom_slots(&slot.filename)
                .into_iter()
                .next()
                .unwrap_or(slot);
            if is_file_at(&file.path)? {
                seen.push(&mut saves.files, file);
            }
        }
        let rom_platform = platform_for_system(&rom.system_id);
        for file in system_saves(&system_dir, rom_platform)? {
            seen.push(&mut saves.files, file);
        }
        for file in save_card_saves(&save_dir, rom_platform)? {
            seen.push(&mut saves.files, file);
        }
        for file in saves.folder_saves_for_system(Some(&rom.system_id))? {
            if file.rom_id.is_none() || file.rom_id.as_deref() == Some(rom_id.as_str()) {
                seen.push(&mut saves.files, file);
            }
        }
        Ok(Some(saves))
    })
    .await
}

/// Pastas de save em disco associáveis a `rom` (para a linha de estado da
/// página do jogo). Para sistemas sem pasta de save não consulta o banco nem o
/// disco.
pub async fn rom_folder_saves(
    repo: &dyn RomRepository,
    rom: &Rom,
    save_dir: &Path,
) -> Result<Vec<SaveFile>, String> {
    if !FOLDER_GROUPS
        .iter()
        .any(|(sys, _, _)| *sys == rom.system_id)
    {
        return Ok(Vec::new());
    }
    let roms = list_roms(repo).await?;
    let save_dir = save_dir.to_owned();
    let rom_id = rom.id.clone();
    let system_id = rom.system_id.clone();
    blocking(move || {
        let saves = index(&roms, HashMap::new(), &save_dir, Path::new(""));
        let found = saves.folder_saves_for_system(Some(&system_id))?;
        Ok(found
            .into_iter()
            .filter(|f| f.rom_id.is_none() || f.rom_id.as_deref() == Some(rom_id.as_str()))
            .collect())
    })
    .await
}

/// Um save state desta máquina como ele sobe (D116): o nome na nuvem é o stem
/// da ROM e a vaga, igual em toda máquina; o core vai em campo próprio. O
/// arquivo local leva o id da ROM, que só existe nesta máquina.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateFile {
    /// A linha de `save_states`: some quando a vaga é gravada de novo.
    pub id: String,
    /// `state:<plataforma>/<core>/<stem>__<vaga>.state`.
    pub key: String,
    pub rom_id: String,
    pub platform: &'static str,
    pub core: String,
    /// A versão do core que gravou; `None` quando o state é de antes do
    /// registro (D122: não sobe).
    pub core_version: Option<String>,
    /// `<stem>__<quick|slotN>.state`.
    pub filename: String,
    pub path: PathBuf,
    /// A miniatura que o save gravou ao lado (`.png`).
    pub thumbnail: Option<PathBuf>,
    /// Quando a linha foi gravada (segundos Unix), depois dos bytes.
    pub created_at: i64,
}

impl StateFile {
    /// A versão, quando conhecida: texto em branco vale por ausente.
    pub fn version(&self) -> Option<&str> {
        self.core_version
            .as_deref()
            .filter(|v| !v.trim().is_empty())
    }

    /// A chave da miniatura: a do state mais `.png`.
    pub fn thumb_key(&self) -> String {
        format!("{}.png", self.key)
    }

    /// O nome da miniatura na nuvem (D67): o do state mais `.png`.
    pub fn thumb_filename(&self) -> String {
        format!("{}.png", self.filename)
    }
}

/// O stem do arquivo de uma ROM, cru, como o `.srm` dela sobe
/// (`emu_session::srm_path`).
pub fn rom_stem(rom_path: &str) -> Option<String> {
    let srm = emu_session::srm_path(Path::new(""), rom_path);
    let name = srm.file_name()?.to_str()?;
    // `srm_path` termina sempre em `.srm`; o stem pode ter pontos
    // ("Game v1.2"), então a troca de extensão é por texto, não por `Path`.
    Some(name.strip_suffix(".srm").unwrap_or(name).to_owned())
}

/// O nome de um state na nuvem (D116): o stem cru do arquivo da ROM, o mesmo
/// do `.srm` dela, e a vaga (`quick` ou `slotN`). Nada é trocado no stem: dois
/// títulos diferentes nunca dão o mesmo nome.
pub fn state_filename(rom_path: &str, slot: Option<u32>) -> String {
    let stem = rom_stem(rom_path).unwrap_or_else(|| "game".to_owned());
    format!("{stem}__{}.state", crate::save_state::slot_name(slot))
}

/// Os states desta máquina como sobem.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DeviceStates {
    /// Um por chave: o mais novo.
    pub files: Vec<StateFile>,
    /// Os de outra ROM com a mesma chave (o mesmo stem, plataforma, core e
    /// vaga) que um mais novo: ficam só aqui.
    pub duplicates: Vec<StateFile>,
}

/// Os states como sobem, na ordem das linhas (a mais nova primeiro). A linha
/// cuja ROM não está em `roms` fica de fora. Uma chave repetida fica com a
/// primeira: a linha mais velha da mesma ROM é só uma gravação anterior da
/// vaga; a de outra ROM vai para `duplicates`.
pub fn state_files(rows: &[SaveStateMetadata], roms: &HashMap<String, Rom>) -> DeviceStates {
    let mut owner: HashMap<String, String> = HashMap::new();
    let mut out = DeviceStates::default();
    for m in rows {
        let Some(rom) = roms.get(&m.rom_id) else {
            continue;
        };
        let platform = platform_for_system(&rom.system_id);
        let filename = state_filename(&rom.file_path, m.slot);
        let key = format!("state:{platform}/{}/{filename}", m.core_id);
        let file = StateFile {
            id: m.id.clone(),
            key: key.clone(),
            rom_id: m.rom_id.clone(),
            platform,
            core: m.core_id.clone(),
            core_version: m.core_version.clone(),
            filename,
            path: PathBuf::from(&m.file_path),
            thumbnail: m.thumbnail_path.as_ref().map(PathBuf::from),
            created_at: m.created_at,
        };
        match owner.get(&key) {
            None => {
                owner.insert(key, m.rom_id.clone());
                out.files.push(file);
            }
            Some(rom_id) if *rom_id == m.rom_id => {}
            Some(_) => {
                if !out
                    .duplicates
                    .iter()
                    .any(|d| d.key == file.key && d.rom_id == file.rom_id)
                {
                    out.duplicates.push(file);
                }
            }
        }
    }
    out
}

/// Os save states desta máquina, pelo SQLite, de todas as ROMs: a chave
/// repetida entre duas ROMs só se vê olhando todas. Não lê o disco: o arquivo
/// que sumiu aparece aqui e a passada o vê ausente.
pub async fn device_states(
    states: &db::SaveStateRepo,
    roms: &dyn RomRepository,
) -> Result<DeviceStates, String> {
    let rows = states
        .all_states()
        .await
        .map_err(|e| format!("save states: {e}"))?;
    let mut by_id: HashMap<String, Rom> = HashMap::new();
    for m in &rows {
        if by_id.contains_key(&m.rom_id) {
            continue;
        }
        if let Some(rom) = roms
            .get(&m.rom_id)
            .await
            .map_err(|e| format!("ROM {}: {e}", m.rom_id))?
        {
            by_id.insert(rom.id.clone(), rom);
        }
    }
    Ok(state_files(&rows, &by_id))
}

/// O que listar na nuvem para os saves de uma ROM: os nomes das vagas dela e
/// o `core` dos cartões, VMUs e pastas de save do sistema dela.
pub fn rom_listing(rom: &Rom, save_dir: &Path) -> (Vec<String>, Vec<&'static str>) {
    let names = rom_slot_files(rom, save_dir)
        .into_iter()
        .map(|f| f.filename)
        .collect();
    let platform = platform_for_system(&rom.system_id);
    let cores = SYSTEM_GROUPS
        .iter()
        .filter(|g| g.0 == platform)
        .map(|g| g.1)
        .chain(
            DOLPHIN_GC_GROUPS
                .iter()
                .filter(|g| g.0 == platform)
                .map(|g| g.1),
        )
        .chain(
            FOLDER_GROUPS
                .iter()
                .filter(|g| g.0 == rom.system_id)
                .map(|g| g.1),
        )
        .collect();
    (names, cores)
}

#[cfg(test)]
mod tests {
    use super::*;
    use db::{connect_in_memory, RomsRepo};
    use domain::library::Rom;
    use domain::save_state::SaveStateRepository;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("reemu-sync-local-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    async fn add_roms(repo: &RomsRepo, roms: &[(&str, &str, &str)]) {
        for (id, path, system) in roms {
            repo.add(&Rom {
                id: (*id).into(),
                file_path: (*path).into(),
                crc32: "CRC".into(),
                md5: "MD5".into(),
                system_id: (*system).into(),
                added_at: 0,
                last_played_at: None,
                is_favorite: false,
                user_title: None,
                ..Default::default()
            })
            .await
            .unwrap();
        }
    }

    async fn repo_with(roms: &[(&str, &str, &str)]) -> RomsRepo {
        let repo = RomsRepo::new(connect_in_memory().await.unwrap());
        add_roms(&repo, roms).await;
        repo
    }

    #[tokio::test]
    async fn account_saves_lists_srm_by_rom_stem_and_cards_by_pattern() {
        let root = temp("list");
        let saves = root.join("saves");
        let system = root.join("system");
        std::fs::create_dir_all(&saves).unwrap();
        let cards = system.join("pcsx2").join("memcards");
        let dc = system.join("dc");
        std::fs::create_dir_all(&cards).unwrap();
        std::fs::create_dir_all(&dc).unwrap();

        std::fs::write(saves.join("Zelda.srm"), b"zelda").unwrap();
        std::fs::write(saves.join("Mario.sav"), b"mario").unwrap();
        std::fs::write(saves.join("Game v1.2.eep"), b"dotted stem").unwrap();
        std::fs::write(saves.join("Orphan.srm"), b"no rom").unwrap();
        std::fs::write(saves.join("Mario.txt"), b"wrong ext").unwrap();
        std::fs::write(cards.join("Mcd001.ps2"), b"card1").unwrap();
        std::fs::write(cards.join("Mcd002.PS2"), b"card2").unwrap();
        std::fs::write(cards.join("notes.txt"), b"x").unwrap();
        std::fs::write(dc.join("vmu_save_A1.bin"), b"vmu").unwrap();
        std::fs::write(dc.join("VMU_SAVE_D8.BIN"), b"vmu").unwrap();
        std::fs::write(dc.join("vmu_save_e1.bin"), b"no").unwrap();
        std::fs::write(dc.join("vmu_save_A9.bin"), b"no").unwrap();
        std::fs::write(dc.join("vmu_save_A1.bin.bak"), b"no").unwrap();

        // Uma ROM sem save em disco não aparece.
        let repo = repo_with(&[
            ("r1", "C:/roms/Zelda.gba", "gba"),
            ("r2", "C:/roms/Absent.nes", "nes"),
            ("r3", "C:/roms/Mario.gbc", "gbc"),
            ("r4", "C:/roms/Game v1.2.n64", "n64"),
        ])
        .await;

        let got = account_saves(&repo, &saves, &system).await.unwrap().files;
        let keys: Vec<&str> = got.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "file:gba/Zelda.srm",
                "file:gbc/Mario.sav",
                "file:n64/Game v1.2.eep",
                "file:ps2/system/pcsx2/memcards/Mcd001.ps2",
                "file:ps2/system/pcsx2/memcards/Mcd002.PS2",
                "file:dreamcast/system/dc/VMU_SAVE_D8.BIN",
                "file:dreamcast/system/dc/vmu_save_A1.bin",
            ]
        );
        assert_eq!(got[0].rom_id.as_deref(), Some("r1"));
        assert_eq!(got[0].platform, "gba");
        assert_eq!(got[0].core, None);
        assert_eq!(got[0].filename, "Zelda.srm");
        assert_eq!(got[0].path, saves.join("Zelda.srm"));
        assert!(got[..3].iter().all(|s| s.core.is_none()));
        assert!(got[3..].iter().all(|s| s.rom_id.is_none()));
        assert!(got[3..5]
            .iter()
            .all(|s| s.core == Some("system/pcsx2/memcards")));
        assert!(got[5..].iter().all(|s| s.core == Some("system/dc")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn two_roms_with_the_same_stem_share_one_file() {
        let root = temp("dedup");
        let saves = root.join("saves");
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::write(saves.join("Game.srm"), b"x").unwrap();
        let repo = repo_with(&[
            ("r1", "C:/roms/Game.gba", "gba"),
            ("r2", "C:/roms/Game.nes", "nes"),
        ])
        .await;
        let got = account_saves(&repo, &saves, &root.join("system"))
            .await
            .unwrap()
            .files;
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].key, "file:gba/Game.srm");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn slots_say_where_a_cloud_save_lands_even_without_a_file() {
        let root = temp("slots");
        let saves = root.join("saves");
        let system = root.join("system");
        let repo = repo_with(&[
            ("r1", "C:/roms/Zelda.gba", "gba"),
            ("r2", "C:/roms/Zelda.nes", "nes"),
            ("r3", "C:/roms/Chrono.sfc", "snes"),
        ])
        .await;
        let local = account_saves(&repo, &saves, &system).await.unwrap();
        assert!(local.files.is_empty());

        // Duas ROMs de mesmo stem: uma vaga por plataforma, o mesmo caminho.
        let slots = local.rom_slots("Zelda.srm");
        let keys: Vec<&str> = slots.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(keys, vec!["file:gba/Zelda.srm", "file:nes/Zelda.srm"]);
        assert!(slots.iter().all(|s| s.path == saves.join("Zelda.srm")));
        assert_eq!(slots[0].rom_id.as_deref(), Some("r1"));
        assert_eq!(slots[0].rom_crc32.as_deref(), Some("CRC"));
        // Extensão que não é de save, nome com pasta ou sem ROM: sem lugar.
        assert!(local.rom_slots("Zelda.txt").is_empty());
        assert!(local.rom_slots("../Zelda.srm").is_empty());
        assert!(local.rom_slots("sub/Zelda.srm").is_empty());
        assert!(local.rom_slots("Absent.srm").is_empty());

        let card = local
            .system_slot("system/pcsx2/memcards", "Mcd001.ps2")
            .unwrap();
        assert_eq!(card.key, "file:ps2/system/pcsx2/memcards/Mcd001.ps2");
        assert_eq!(
            card.path,
            system.join("pcsx2").join("memcards").join("Mcd001.ps2")
        );
        assert_eq!(card.core, Some("system/pcsx2/memcards"));
        let vmu = local.system_slot("system/dc", "vmu_save_A1.bin").unwrap();
        assert_eq!(vmu.platform, "dreamcast");
        assert_eq!(vmu.path, system.join("dc").join("vmu_save_A1.bin"));
        // Um nome da nuvem nunca escolhe a pasta.
        for (core, name) in [
            ("system/pcsx2/memcards", "../../evil.ps2"),
            ("system/pcsx2/memcards", "..\\evil.ps2"),
            ("system/pcsx2/memcards", "C:evil.ps2"),
            ("system/pcsx2/memcards", "notes.txt"),
            ("system/dc", "vmu_save_e1.bin"),
            ("system/other", "Mcd001.ps2"),
        ] {
            assert!(local.system_slot(core, name).is_none(), "{core} {name}");
        }

        assert_eq!(
            local.slot_for_key("file:snes/Chrono.srm").unwrap().rom_id,
            Some("r3".into())
        );
        assert!(local.slot_for_key("file:gba/Chrono.srm").is_none());
        assert_eq!(
            local
                .slot_for_key("file:ps2/system/pcsx2/memcards/Mcd001.ps2")
                .unwrap()
                .path,
            card.path
        );
        assert!(local
            .slot_for_key("file:dreamcast/system/pcsx2/memcards/Mcd001.ps2")
            .is_none());
        assert!(local.slot_for_key("state:snes/x/Chrono.state").is_none());
        assert_eq!(local.rom_platform("r3"), Some("snes"));
        assert_eq!(local.rom_platform("nope"), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parse_key_splits_platform_core_and_name() {
        assert_eq!(
            parse_key("file:gba/Zelda.srm"),
            Some(("gba", None, "Zelda.srm"))
        );
        assert_eq!(
            parse_key("file:ps2/system/pcsx2/memcards/Mcd001.ps2"),
            Some(("ps2", Some("system/pcsx2/memcards"), "Mcd001.ps2"))
        );
        assert_eq!(parse_key("state:snes/x/a.state"), None);
        assert_eq!(parse_key("file:nothing"), None);
    }

    /// I-3: a passada completa lê a pasta de saves uma vez (não 12 consultas
    /// por ROM), e a de uma ROM consulta só as 12 vagas dela, com a mesma
    /// chave que a completa daria.
    #[tokio::test]
    async fn the_full_scan_reads_the_save_dir_once_and_a_rom_scan_only_its_slots() {
        let root = temp("probe");
        let saves = root.join("saves");
        let system = root.join("system");
        std::fs::create_dir_all(&saves).unwrap();
        let mut roms = Vec::new();
        for i in 0..40 {
            roms.push((format!("r{i:02}"), format!("C:/roms/Game{i:02}.gba")));
            std::fs::write(saves.join(format!("Game{i:02}.srm")), b"x").unwrap();
        }
        // Mesmo stem em outra plataforma: a chave é a da primeira ROM.
        roms.push(("rn".into(), "C:/roms/Game07.nes".into()));
        let repo = RomsRepo::new(connect_in_memory().await.unwrap());
        for (id, path) in &roms {
            let system = if path.ends_with(".nes") { "nes" } else { "gba" };
            add_roms(&repo, &[(id.as_str(), path.as_str(), system)]).await;
        }

        let before = probe::count(&saves);
        let all = account_saves(&repo, &saves, &system).await.unwrap();
        assert_eq!(all.files.len(), 40);
        assert_eq!(probe::count(&saves) - before, 1, "uma leitura da pasta");

        let before = probe::count(&saves);
        let one = rom_saves(&repo, &saves, &system, "rn")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            probe::count(&saves) - before,
            ROM_SAVE_EXTENSIONS.len(),
            "só as vagas da ROM"
        );
        let keys: Vec<&str> = one.files.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(keys, vec!["file:gba/Game07.srm"]);
        assert_eq!(one.files[0].rom_id.as_deref(), Some("r07"));
        assert!(all.files.contains(&one.files[0]));
        // Fora da biblioteca: nada a ler.
        assert!(rom_saves(&repo, &saves, &system, "nope")
            .await
            .unwrap()
            .is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// No Windows o disco não distingue maiúsculas: `zelda.SRM` é o save da
    /// ROM `Zelda`, nas duas leituras.
    #[cfg(windows)]
    #[tokio::test]
    async fn on_windows_a_save_name_matches_without_case() {
        let root = temp("case");
        let saves = root.join("saves");
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::write(saves.join("zelda.SRM"), b"z").unwrap();
        let repo = repo_with(&[("r1", "C:/roms/Zelda.gba", "gba")]).await;
        let all = account_saves(&repo, &saves, &root.join("system"))
            .await
            .unwrap();
        assert_eq!(all.files.len(), 1);
        assert_eq!(all.files[0].key, "file:gba/Zelda.srm");
        let one = rom_saves(&repo, &saves, &root.join("system"), "r1")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(one.files, all.files);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn missing_directories_are_an_empty_list() {
        let root = temp("empty");
        let repo = repo_with(&[("r1", "C:/roms/Zelda.gba", "gba")]).await;
        let got = account_saves(&repo, &root.join("saves"), &root.join("system"))
            .await
            .unwrap()
            .files;
        assert!(got.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn a_failed_rom_listing_is_an_error_not_an_empty_list() {
        let root = temp("romfail");
        let db = connect_in_memory().await.unwrap();
        let repo = RomsRepo::new(db.clone());
        db.close().await;
        let got = account_saves(&repo, &root.join("saves"), &root.join("system")).await;
        assert!(got.is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn a_read_dir_error_other_than_not_found_is_an_error() {
        let root = temp("readdir");
        let system = root.join("system");
        std::fs::create_dir_all(system.join("pcsx2")).unwrap();
        // `memcards` existe mas é um arquivo: `read_dir` falha sem ser NotFound.
        std::fs::write(system.join("pcsx2").join("memcards"), b"not a dir").unwrap();
        let repo = repo_with(&[]).await;
        let got = account_saves(&repo, &root.join("saves"), &system).await;
        assert!(got.is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    fn state_row(
        id: &str,
        rom_id: &str,
        core: &str,
        slot: Option<u32>,
        version: Option<&str>,
    ) -> SaveStateMetadata {
        SaveStateMetadata {
            id: id.into(),
            rom_id: rom_id.into(),
            core_id: core.into(),
            slot,
            file_path: format!("/saves/{rom_id}__{core}__{id}.state"),
            thumbnail_path: (id != "nothumb").then(|| format!("/saves/{id}.png")),
            created_at: 0,
            play_time_at_save: None,
            core_version: version.map(Into::into),
        }
    }

    fn rom(id: &str, path: &str, system: &str) -> (String, Rom) {
        (
            id.into(),
            Rom {
                id: id.into(),
                file_path: path.into(),
                crc32: "CRC".into(),
                md5: "MD5".into(),
                system_id: system.into(),
                added_at: 0,
                last_played_at: None,
                is_favorite: false,
                user_title: None,
                ..Default::default()
            },
        )
    }

    /// D116: o nome na nuvem é o stem cru da ROM (o mesmo do `.srm`) e a vaga;
    /// o id da ROM, que só existe nesta máquina, não entra.
    #[test]
    fn a_state_is_named_by_the_rom_stem_and_the_slot() {
        let roms: HashMap<String, Rom> = [
            rom("6f1c-uuid", "C:/roms/Chrono Trigger (USA).sfc", "snes"),
            rom("r2", "/roms/Zelda.gba", "gba"),
        ]
        .into_iter()
        .collect();
        let rows = vec![
            state_row("a", "6f1c-uuid", "snes9x_libretro", Some(3), Some("1.63")),
            state_row("b", "6f1c-uuid", "snes9x_libretro", None, None),
            // A mesma vaga numa linha mais velha da mesma ROM: só uma gravação
            // anterior, não um duplicado.
            state_row("old", "6f1c-uuid", "snes9x_libretro", Some(3), Some("1.62")),
            state_row("nothumb", "r2", "mgba_libretro", Some(0), Some("0.10")),
            // ROM fora da biblioteca: fora.
            state_row("x", "gone", "mgba_libretro", Some(1), Some("0.10")),
        ];
        let found = state_files(&rows, &roms);
        assert!(found.duplicates.is_empty());
        let got = found.files;
        let keys: Vec<&str> = got.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "state:snes/snes9x_libretro/Chrono Trigger (USA)__slot3.state",
                "state:snes/snes9x_libretro/Chrono Trigger (USA)__quick.state",
                "state:gba/mgba_libretro/Zelda__slot0.state",
            ]
        );
        assert_eq!(got[0].filename, "Chrono Trigger (USA)__slot3.state");
        assert!(!got[0].filename.contains("6f1c"));
        assert_eq!(got[0].id, "a");
        assert_eq!(got[0].core, "snes9x_libretro");
        assert_eq!(got[0].core_version.as_deref(), Some("1.63"));
        assert_eq!(got[0].rom_id, "6f1c-uuid");
        assert_eq!(got[0].thumbnail, Some(PathBuf::from("/saves/a.png")));
        assert_eq!(
            got[0].thumb_key(),
            "state:snes/snes9x_libretro/Chrono Trigger (USA)__slot3.state.png"
        );
        assert_eq!(
            got[0].thumb_filename(),
            "Chrono Trigger (USA)__slot3.state.png"
        );
        assert_eq!(got[1].version(), None);
        assert_eq!(got[2].thumbnail, None);
        let blank = StateFile {
            core_version: Some("  ".into()),
            ..got[0].clone()
        };
        assert_eq!(blank.version(), None);
    }

    /// I1: o stem vai cru. Dois títulos diferentes de mesmo tamanho, que só
    /// diferem fora do ASCII, nunca dão o mesmo nome na nuvem; e o nome do
    /// state tem o mesmo stem que o `.srm` da mesma ROM.
    #[test]
    fn two_titles_that_differ_outside_ascii_never_share_a_cloud_name() {
        for (a, b) in [
            ("ファイナルファンタジー.sfc", "ドラゴンクエストモンス.sfc"),
            ("Pokémon Azul.gba", "Pokèmon Azul.gba"),
        ] {
            assert_eq!(a.chars().count(), b.chars().count(), "{a} {b}");
            let (na, nb) = (state_filename(a, Some(1)), state_filename(b, Some(1)));
            assert_ne!(na, nb);
            let srm = emu_session::srm_path(Path::new("/saves"), a);
            let srm_stem = srm.file_stem().unwrap().to_str().unwrap();
            assert_eq!(na, format!("{srm_stem}__slot1.state"));
        }
        assert_eq!(
            state_filename("/roms/Game v1.2.n64", None),
            "Game v1.2__quick.state"
        );
    }

    /// M8: duas ROMs com o mesmo stem na mesma plataforma, core e vaga dão o
    /// mesmo nome na nuvem: o state mais novo sobe e o outro fica só aqui,
    /// contado como duplicado.
    #[test]
    fn the_older_of_two_roms_sharing_a_cloud_name_is_a_duplicate() {
        let roms: HashMap<String, Rom> = [
            rom("eu", "C:/roms/europa/Game.sfc", "snes"),
            rom("us", "D:/outra/Game.sfc", "snes"),
        ]
        .into_iter()
        .collect();
        let rows = vec![
            state_row("new", "us", "snes9x_libretro", Some(1), Some("1")),
            state_row("old", "eu", "snes9x_libretro", Some(1), Some("1")),
            state_row("older", "eu", "snes9x_libretro", Some(1), Some("1")),
            state_row("other-slot", "eu", "snes9x_libretro", Some(2), Some("1")),
        ];
        let found = state_files(&rows, &roms);
        let files: Vec<(&str, &str)> = found
            .files
            .iter()
            .map(|f| (f.rom_id.as_str(), f.filename.as_str()))
            .collect();
        assert_eq!(
            files,
            vec![("us", "Game__slot1.state"), ("eu", "Game__slot2.state")]
        );
        let dups: Vec<(&str, &str)> = found
            .duplicates
            .iter()
            .map(|f| (f.rom_id.as_str(), f.id.as_str()))
            .collect();
        assert_eq!(dups, vec![("eu", "old")]);
    }

    #[tokio::test]
    async fn device_states_reads_every_rom_newest_first() {
        let pool = connect_in_memory().await.unwrap();
        let roms = RomsRepo::new(pool.clone());
        add_roms(
            &roms,
            &[
                ("r1", "C:/roms/Zelda.gba", "gba"),
                ("r2", "C:/roms/Chrono.sfc", "snes"),
            ],
        )
        .await;
        let states = db::SaveStateRepo::new(pool);
        for (id, rom_id, created) in [("a", "r1", 1), ("b", "r2", 2)] {
            let mut m = state_row(id, rom_id, "core", Some(1), Some("1"));
            m.created_at = created;
            states.record_state(&m).await.unwrap();
        }
        let all = device_states(&states, &roms).await.unwrap();
        assert_eq!(
            all.files
                .iter()
                .map(|s| (s.rom_id.as_str(), s.created_at))
                .collect::<Vec<_>>(),
            [("r2", 2), ("r1", 1)]
        );
        assert_eq!(all.files[1].key, "state:gba/core/Zelda__slot1.state");
    }

    #[test]
    fn sha256_file_reports_hash_size_and_mtime() {
        let root = temp("sha");
        let p = root.join("a.srm");
        std::fs::write(&p, b"abc").unwrap();
        let (hash, size, mtime) = sha256_file(&p).unwrap();
        assert_eq!(
            hash,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(size, 3);
        assert!(mtime > 1_600_000_000);
        assert!(sha256_file(&root.join("missing")).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn lists_folder_saves_for_psp_and_nds_and_dsv_battery_files() {
        let root = temp("folders");
        let saves = root.join("saves");
        let system = root.join("system");
        let psp_slot = saves.join("PSP").join("SAVEDATA").join("ULUS10041DATA00");
        let empty_slot = saves.join("PSP").join("SAVEDATA").join("ULUS99999EMPTY");
        let melon_slot = saves.join("melonDS DS").join("Pokemon Platinum");
        std::fs::create_dir_all(&psp_slot).unwrap();
        std::fs::create_dir_all(&empty_slot).unwrap();
        std::fs::create_dir_all(&melon_slot).unwrap();

        std::fs::write(psp_slot.join("DATA.BIN"), b"psp-save").unwrap();
        std::fs::write(psp_slot.join("PARAM.SFO"), b"psp-sfo").unwrap();
        std::fs::write(melon_slot.join("save.bin"), b"melon-save").unwrap();
        std::fs::write(saves.join("Castlevania.dsv"), b"desmume-battery").unwrap();

        let repo = RomsRepo::new(connect_in_memory().await.unwrap());
        repo.add(&Rom {
            id: "psp1".into(),
            file_path: "C:/roms/Lumines.iso".into(),
            crc32: "CRCPSP".into(),
            md5: "MD5".into(),
            system_id: "psp".into(),
            serial: Some("ULUS-10041".into()),
            ..Default::default()
        })
        .await
        .unwrap();
        repo.add(&Rom {
            id: "nds1".into(),
            file_path: "C:/roms/Castlevania.nds".into(),
            crc32: "CRCNDS".into(),
            md5: "MD5".into(),
            system_id: "nds".into(),
            ..Default::default()
        })
        .await
        .unwrap();

        let local = account_saves(&repo, &saves, &system).await.unwrap();
        let keys: Vec<&str> = local.files.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "file:other/Castlevania.dsv",
                "file:other/saves/PSP/SAVEDATA/ULUS10041DATA00.zip",
                "file:other/saves/melonDS DS/Pokemon Platinum.zip",
            ]
        );
        assert!(!local.files[0].is_folder);
        assert!(local.files[1].is_folder);
        assert_eq!(local.files[1].rom_id.as_deref(), Some("psp1"));
        assert_eq!(local.files[1].rom_crc32.as_deref(), Some("CRCPSP"));
        assert!(local.files[2].is_folder);
        assert_eq!(local.files[2].rom_id, None);

        // Slot remoto por chave resolve a pasta exata e rejeita nomes inválidos.
        let resolved = local
            .slot_for_key("file:other/saves/PSP/SAVEDATA/ULUS10041DATA00.zip")
            .unwrap();
        assert_eq!(resolved.path, psp_slot);
        assert!(resolved.is_folder);
        assert_eq!(resolved.rom_id.as_deref(), Some("psp1"));

        for bad in [
            "file:other/saves/PSP/SAVEDATA/../evil.zip",
            "file:other/saves/PSP/SAVEDATA/plain.txt",
            "file:other/saves/PSP/SAVEDATA/slot.sync-tmp.zip",
            "file:snes/saves/PSP/SAVEDATA/ULUS10041DATA00.zip",
        ] {
            assert!(local.slot_for_key(bad).is_none(), "{bad}");
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn fallback_rom_slot_prefers_exact_stem_and_matches_crc32_or_game_uuid() {
        use domain::metadata::{
            GameDetails, GameMetadata, MetadataRepository, ResolutionState, RomResolution,
        };

        assert_eq!(crc32_slug("2D206BF7").as_deref(), Some("crc32:2d206bf7"));
        assert_eq!(crc32_slug("CRC"), None);
        assert_eq!(
            parse_crc32_slug("CRC32:2D206BF7").as_deref(),
            Some("2d206bf7")
        );
        assert_eq!(parse_crc32_slug("other:2d206bf7"), None);

        let root = temp("fallback-slots");
        let saves = root.join("saves");
        let system = root.join("system");
        let pool = connect_in_memory().await.unwrap();
        let repo = RomsRepo::new(pool.clone());

        const CT_UUID: &str = "550e8400-e29b-41d4-a716-446655440000";
        const SM_UUID: &str = "11111111-2222-3333-4444-555555555555";

        repo.add(&Rom {
            id: "ct".into(),
            file_path: "C:/roms/Chrono_Trigger_US.sfc".into(),
            crc32: "2D206BF7".into(),
            md5: "MD5".into(),
            system_id: "snes".into(),
            ..Default::default()
        })
        .await
        .unwrap();
        repo.add(&Rom {
            id: "sm".into(),
            file_path: "C:/roms/Super Metroid (USA).sfc".into(),
            crc32: "AABBCCDD".into(),
            md5: "MD5".into(),
            system_id: "snes".into(),
            ..Default::default()
        })
        .await
        .unwrap();

        db::RomResolutionRepo::new(pool.clone())
            .put(&RomResolution {
                rom_id: "ct".into(),
                state: ResolutionState::Found,
                game_uuid: Some(CT_UUID.to_ascii_uppercase()),
                matched_by: Some("crc32".into()),
                reason: None,
                retry_after: None,
                media_pending: false,
                answer_json: None,
                resolved_at: 1,
            })
            .await
            .unwrap();
        db::MetadataRepo::new(pool.clone())
            .upsert_metadata(&GameMetadata {
                rom_id: "sm".into(),
                title: "Super Metroid".into(),
                description: None,
                cover_url: None,
                release_date: None,
                genre: None,
                provider_source: Some("gamekave".into()),
                game_uuid: Some(SM_UUID.into()),
                details: GameDetails::default(),
            })
            .await
            .unwrap();

        let local = library_with_db(&pool, &repo, &saves, &system)
            .await
            .unwrap();
        assert_eq!(local.rom_game_uuid("ct"), Some(CT_UUID));
        assert_eq!(local.rom_game_uuid("sm"), Some(SM_UUID));

        // Regra 1: stem exato na plataforma impede o fallback.
        assert!(local
            .fallback_rom_slot(
                "snes",
                "Super Metroid (USA).srm",
                Some(SM_UUID),
                Some("crc32:aabbccdd"),
            )
            .is_none());

        // Regra 2: stem diferente casa por game_uuid ou por crc32 e preserva a extensao.
        let by_uuid = local
            .fallback_rom_slot("snes", "Chrono Trigger (USA).srm", Some(CT_UUID), None)
            .unwrap();
        assert_eq!(by_uuid.key, "file:snes/Chrono_Trigger_US.srm");
        assert_eq!(by_uuid.path, saves.join("Chrono_Trigger_US.srm"));
        assert_eq!(by_uuid.rom_id.as_deref(), Some("ct"));
        assert_eq!(by_uuid.game_uuid.as_deref(), Some(CT_UUID));

        let by_crc = local
            .fallback_rom_slot(
                "snes",
                "Chrono Trigger [U].rtc",
                None,
                Some("crc32:2d206bf7"),
            )
            .unwrap();
        assert_eq!(by_crc.key, "file:snes/Chrono_Trigger_US.rtc");
        assert_eq!(by_crc.path, saves.join("Chrono_Trigger_US.rtc"));

        // Nunca casa ROM nao relacionada, plataforma errada, extensao invalida ou game_uuid contraditorio.
        assert!(local
            .fallback_rom_slot(
                "snes",
                "EarthBound.srm",
                Some("99999999-9999-9999-9999-999999999999"),
                Some("crc32:00000000"),
            )
            .is_none());
        assert!(local
            .fallback_rom_slot("gba", "Chrono Trigger (USA).srm", Some(CT_UUID), None)
            .is_none());
        assert!(local
            .fallback_rom_slot("snes", "Chrono Trigger (USA).txt", Some(CT_UUID), None)
            .is_none());
        assert!(local
            .fallback_rom_slot("snes", "../Chrono Trigger (USA).srm", Some(CT_UUID), None)
            .is_none());
        assert!(local
            .fallback_rom_slot(
                "snes",
                "Other Game.srm",
                Some("77777777-7777-7777-7777-777777777777"),
                Some("crc32:2d206bf7"),
            )
            .is_none());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn dolphin_gamecube_cards_and_wii_nand_folders_sync_cleanly() {
        let root = temp("dolphin-gc-wii");
        let saves = root.join("saves");
        let system = root.join("system");

        let gc_usa = saves
            .join("dolphin-emu")
            .join("User")
            .join("GC")
            .join("USA");
        let gc_card_a = gc_usa.join("Card A");
        let wii_title = saves
            .join("dolphin-emu")
            .join("User")
            .join("Wii")
            .join("title")
            .join("00010000")
            .join("524d4345")
            .join("data");
        std::fs::create_dir_all(&gc_card_a).unwrap();
        std::fs::create_dir_all(&wii_title).unwrap();

        std::fs::write(gc_usa.join("MemoryCardA.USA.raw"), b"raw-gc-card").unwrap();
        std::fs::write(gc_card_a.join("GALE01-smash.gci"), b"gci-save").unwrap();
        std::fs::write(gc_usa.join("ignored.txt"), b"nope").unwrap();
        std::fs::write(wii_title.join("banner.bin"), b"wii-banner").unwrap();
        std::fs::write(wii_title.join("rksys.dat"), b"wii-save").unwrap();

        let pool = connect_in_memory().await.unwrap();
        let repo = RomsRepo::new(pool);
        repo.add(&Rom {
            id: "gc1".into(),
            file_path: "C:/roms/Melee.rvz".into(),
            crc32: "11223344".into(),
            md5: "MD5".into(),
            system_id: "gamecube".into(),
            serial: Some("GALE01".into()),
            ..Default::default()
        })
        .await
        .unwrap();
        repo.add(&Rom {
            id: "wii1".into(),
            file_path: "C:/roms/Mario Kart Wii.rvz".into(),
            crc32: "55667788".into(),
            md5: "MD5".into(),
            system_id: "wii".into(),
            serial: Some("RMCE01".into()),
            ..Default::default()
        })
        .await
        .unwrap();

        let all = account_saves(&repo, &saves, &system).await.unwrap();
        let keys: Vec<&str> = all.files.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "file:gcn/dolphin-emu/User/GC/USA/MemoryCardA.USA.raw",
                "file:gcn/dolphin-emu/User/GC/USA/Card A/GALE01-smash.gci",
                "file:other/saves/dolphin-emu/User/Wii/title/00010000/524d4345.zip",
            ]
        );

        let wii_entry = &all.files[2];
        assert!(wii_entry.is_folder);
        assert_eq!(wii_entry.rom_id.as_deref(), Some("wii1"));
        assert_eq!(wii_entry.rom_crc32.as_deref(), Some("55667788"));

        let gc_only = rom_saves(&repo, &saves, &system, "gc1")
            .await
            .unwrap()
            .unwrap();
        let gc_keys: Vec<&str> = gc_only.files.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(
            gc_keys,
            vec![
                "file:gcn/dolphin-emu/User/GC/USA/MemoryCardA.USA.raw",
                "file:gcn/dolphin-emu/User/GC/USA/Card A/GALE01-smash.gci",
            ]
        );

        let wii_only = rom_saves(&repo, &saves, &system, "wii1")
            .await
            .unwrap()
            .unwrap();
        let wii_keys: Vec<&str> = wii_only.files.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(
            wii_keys,
            vec!["file:other/saves/dolphin-emu/User/Wii/title/00010000/524d4345.zip"]
        );

        // Chaves remotas resolvem para os caminhos exatos em disco e bloqueiam path traversal.
        assert_eq!(
            all.slot_for_key("file:gcn/dolphin-emu/User/GC/EUR/MemoryCardA.EUR.raw")
                .unwrap()
                .path,
            saves
                .join("dolphin-emu")
                .join("User")
                .join("GC")
                .join("EUR")
                .join("MemoryCardA.EUR.raw")
        );
        assert_eq!(
            all.slot_for_key("file:other/saves/dolphin-emu/User/Wii/title/00010000/524d4345.zip")
                .unwrap()
                .rom_id
                .as_deref(),
            Some("wii1")
        );
        for bad in [
            "file:gcn/dolphin-emu/User/GC/USA/../MemoryCardA.USA.raw",
            "file:gcn/dolphin-emu/User/GC/USA/MemoryCardA.USA.txt",
            "file:snes/dolphin-emu/User/GC/USA/MemoryCardA.USA.raw",
            "file:other/saves/dolphin-emu/User/Wii/title/00010000/../evil.zip",
        ] {
            assert!(all.slot_for_key(bad).is_none(), "{bad}");
        }

        let _ = std::fs::remove_dir_all(&root);
    }
}
