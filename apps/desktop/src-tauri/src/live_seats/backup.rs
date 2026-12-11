//! Copia automatica do save e de um save state antes de abrir um assento da live
//! (decisao D349, secao 6.3 do spec).
//!
//! Regras:
//! - Nenhum assento abre sem copia gravada em disco antes do `POST .../ready`.
//! - Ficam as [`KEEP_PER_ROM`] (3) copias mais recentes por jogo em
//!   `<data_dir>/save-backups/live-seats/<rom_id>/<carimbo>/`, fora dos slots do
//!   usuario.
//! - Se o jogo nao tiver SRAM/arquivo de save conhecido nem suporte a save state no
//!   core, `supports_seat_backup` responde `false` e o host anuncia `supported: false`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::dto::HostSeatBackupDto;

pub const KEEP_PER_ROM: usize = 3;
const META_FILE: &str = "meta.json";
const SRAM_FILE: &str = "sram.bin";
const STATE_FILE: &str = "state.bin";
const TMP_SUFFIX: &str = ".tmp";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupMeta {
    backup_id: String,
    rom_id: String,
    seat_id: String,
    guest_username: String,
    created_at_ms: i64,
    has_sram: bool,
    has_state: bool,
    srm_disk_path: Option<String>,
}

fn sanitize_segment(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    if cleaned.is_empty() {
        "unknown".into()
    } else {
        cleaned
    }
}

pub fn rom_backups_root(data_dir: &Path, rom_id: &str) -> PathBuf {
    data_dir
        .join("save-backups")
        .join("live-seats")
        .join(sanitize_segment(rom_id))
}

/// Verifica se o jogo carregado suporta copia de seguranca (SRAM, `.srm` em disco
/// ou `save_state` do core). Sem ao menos um deles, o jogo nao aceita assentos (6.3).
pub fn supports_seat_backup(
    has_sram_memory: bool,
    srm_disk_path: Option<&Path>,
    can_save_state: bool,
) -> bool {
    has_sram_memory || srm_disk_path.is_some() || can_save_state
}

/// Grava atomicamente uma copia do save antes de confirmar `ready` para `seat_id`
/// e poda as copias acima de [`KEEP_PER_ROM`].
#[allow(clippy::too_many_arguments)]
pub fn write_backup(
    data_dir: &Path,
    rom_id: &str,
    seat_id: &str,
    guest_username: &str,
    now_ms: i64,
    sram_bytes: Option<&[u8]>,
    srm_disk_path: Option<&Path>,
    state_bytes: Option<&[u8]>,
) -> io::Result<HostSeatBackupDto> {
    let disk_sram = match (sram_bytes, srm_disk_path) {
        (Some(mem), _) if !mem.is_empty() => Some(mem.to_vec()),
        (_, Some(p)) if p.is_file() => Some(fs::read(p)?),
        (Some(mem), _) => Some(mem.to_vec()),
        _ => None,
    };

    // Mesmo quando a SRAM ainda nao existe em disco mas o jogo tem caminho `.srm`
    // conhecido, guardamos `sram.bin` vazio para permitir restaurar ao estado limpo
    // de antes da entrada do convidado.
    let effective_sram = match (&disk_sram, srm_disk_path) {
        (Some(bytes), _) => Some(bytes.as_slice()),
        (None, Some(_)) => Some(&[][..]),
        (None, None) => None,
    };

    if effective_sram.is_none() && state_bytes.is_none() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "jogo sem arquivo de save nem save state para copia",
        ));
    }

    let root = rom_backups_root(data_dir, rom_id);
    fs::create_dir_all(&root)?;

    let safe_seat = sanitize_segment(seat_id);
    let mut folder_name = format!("{now_ms:015}_{safe_seat}");
    let mut seq = 2usize;
    while root.join(&folder_name).exists()
        || root.join(format!("{folder_name}{TMP_SUFFIX}")).exists()
    {
        folder_name = format!("{now_ms:015}_{safe_seat}_{seq}");
        seq += 1;
    }

    let tmp_dir = root.join(format!("{folder_name}{TMP_SUFFIX}"));
    fs::create_dir_all(&tmp_dir)?;

    if let Some(bytes) = effective_sram {
        fs::write(tmp_dir.join(SRAM_FILE), bytes)?;
    }
    if let Some(bytes) = state_bytes {
        fs::write(tmp_dir.join(STATE_FILE), bytes)?;
    }

    let meta = BackupMeta {
        backup_id: folder_name.clone(),
        rom_id: rom_id.to_owned(),
        seat_id: seat_id.to_owned(),
        guest_username: guest_username.trim().to_owned(),
        created_at_ms: now_ms,
        has_sram: effective_sram.is_some(),
        has_state: state_bytes.is_some(),
        srm_disk_path: srm_disk_path.map(|p| p.to_string_lossy().into_owned()),
    };
    let meta_bytes = serde_json::to_vec_pretty(&meta)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    fs::write(tmp_dir.join(META_FILE), meta_bytes)?;

    let final_dir = root.join(&folder_name);
    fs::rename(&tmp_dir, &final_dir)?;
    prune_old(&root)?;

    Ok(to_dto(&meta))
}

fn to_dto(m: &BackupMeta) -> HostSeatBackupDto {
    HostSeatBackupDto {
        backup_id: m.backup_id.clone(),
        rom_id: m.rom_id.clone(),
        seat_id: m.seat_id.clone(),
        guest_username: m.guest_username.clone(),
        created_at_ms: m.created_at_ms,
        has_sram: m.has_sram,
        has_state: m.has_state,
    }
}

fn complete_dirs(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .filter(|p| !p.to_string_lossy().ends_with(TMP_SUFFIX) && p.join(META_FILE).is_file())
        .collect();
    dirs.sort();
    dirs
}

fn prune_old(root: &Path) -> io::Result<()> {
    if let Ok(entries) = fs::read_dir(root) {
        for e in entries.flatten() {
            let p = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) && p.to_string_lossy().ends_with(TMP_SUFFIX)
            {
                let _ = fs::remove_dir_all(&p);
            }
        }
    }
    let dirs = complete_dirs(root);
    if dirs.len() > KEEP_PER_ROM {
        for old in &dirs[..dirs.len() - KEEP_PER_ROM] {
            let _ = fs::remove_dir_all(old);
        }
    }
    Ok(())
}

/// Lista ate [`KEEP_PER_ROM`] copias completas de `rom_id`, da mais recente para a mais antiga.
pub fn list_backups(data_dir: &Path, rom_id: &str) -> Vec<HostSeatBackupDto> {
    let root = rom_backups_root(data_dir, rom_id);
    let mut out: Vec<HostSeatBackupDto> = complete_dirs(&root)
        .into_iter()
        .filter_map(|dir| {
            let raw = fs::read(dir.join(META_FILE)).ok()?;
            let meta: BackupMeta = serde_json::from_slice(&raw).ok()?;
            Some(to_dto(&meta))
        })
        .collect();
    out.reverse();
    out
}

pub struct LoadedBackupPayloads {
    pub sram: Option<Vec<u8>>,
    pub srm_disk_path: Option<PathBuf>,
    pub state: Option<Vec<u8>>,
}

pub fn read_backup_payloads(
    data_dir: &Path,
    rom_id: &str,
    backup_id: &str,
) -> io::Result<LoadedBackupPayloads> {
    if backup_id.is_empty()
        || backup_id.contains('/')
        || backup_id.contains('\\')
        || backup_id.contains("..")
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "identificador de copia invalido",
        ));
    }
    let dir = rom_backups_root(data_dir, rom_id).join(backup_id);
    let meta_raw = fs::read(dir.join(META_FILE))?;
    let meta: BackupMeta = serde_json::from_slice(&meta_raw)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let sram = if meta.has_sram {
        Some(fs::read(dir.join(SRAM_FILE))?)
    } else {
        None
    };
    let state = if meta.has_state {
        Some(fs::read(dir.join(STATE_FILE))?)
    } else {
        None
    };
    Ok(LoadedBackupPayloads {
        sram,
        srm_disk_path: meta.srm_disk_path.map(PathBuf::from),
        state,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_three_most_recent_backups_and_reads_payloads() {
        let dir = tempfile::tempdir().expect("tempdir");
        let srm = dir.path().join("Mario.srm");
        fs::write(&srm, b"sram-0").expect("write srm");

        for i in 1..=4 {
            let sram_data = format!("sram-{i}");
            let state_data = format!("state-{i}");
            write_backup(
                dir.path(),
                "rom-123",
                &format!("seat-{i}"),
                &format!("guest{i}"),
                1000 + i,
                Some(sram_data.as_bytes()),
                Some(&srm),
                Some(state_data.as_bytes()),
            )
            .expect("write backup");
        }

        let listed = list_backups(dir.path(), "rom-123");
        assert_eq!(listed.len(), 3, "mantem apenas as 3 copias mais recentes");
        assert_eq!(listed[0].seat_id, "seat-4");
        assert_eq!(listed[1].seat_id, "seat-3");
        assert_eq!(listed[2].seat_id, "seat-2");

        let payloads =
            read_backup_payloads(dir.path(), "rom-123", &listed[0].backup_id).expect("read");
        assert_eq!(payloads.sram.as_deref(), Some(&b"sram-4"[..]));
        assert_eq!(payloads.state.as_deref(), Some(&b"state-4"[..]));
    }

    #[test]
    fn refuses_backup_when_neither_sram_nor_state_exists() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(!supports_seat_backup(false, None, false));
        let err = write_backup(dir.path(), "rom-x", "seat-1", "lu", 100, None, None, None)
            .expect_err("sem save nem state deve recusar");
        assert_eq!(err.kind(), io::ErrorKind::Unsupported);
    }
}
