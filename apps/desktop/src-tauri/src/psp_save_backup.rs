//! Cópia de segurança do cartão de memória do PSP antes de cada jogo.
//!
//! O PPSSPP grava os saves em pastas, `<saves>/PSP/SAVEDATA/<SLOT>/`, e um
//! save que o jogo recusa (outro OpenPSID, ver `ppsspp_guard` no
//! `core-loader-desktop`) costuma ser sobrescrito por um perfil novo. Antes
//! de abrir um jogo no PPSSPP, a pasta inteira vai para
//! `<dados>/save-backups/psp/<carimbo>/SAVEDATA/`, só quando mudou desde a
//! última cópia. Ficam as [`KEEP`] mais recentes.
//!
//! A cópia é gravada em `<carimbo>.tmp` e renomeada no fim, com o
//! `manifest.txt` (caminho, tamanho e data de cada arquivo) por último:
//! uma pasta sem `.tmp` está completa.

use std::io;
use std::path::{Path, PathBuf};

/// Quantas cópias completas ficam.
pub const KEEP: usize = 10;
const MANIFEST: &str = "manifest.txt";
const TMP_SUFFIX: &str = ".tmp";

/// Onde ficam as cópias: `<dados>/save-backups/psp`.
pub fn backups_dir(save_dir: &Path) -> PathBuf {
    save_dir
        .parent()
        .unwrap_or(save_dir)
        .join("save-backups")
        .join("psp")
}

/// Copia `<save_dir>/PSP/SAVEDATA` se mudou desde a última cópia. Devolve a
/// pasta da cópia nova, ou `None` sem saves ou sem mudança.
pub fn backup_if_changed(save_dir: &Path, stamp: &str) -> io::Result<Option<PathBuf>> {
    let source = save_dir.join("PSP").join("SAVEDATA");
    let manifest = manifest_of(&source)?;
    if manifest.is_empty() {
        return Ok(None);
    }
    let root = backups_dir(save_dir);
    std::fs::create_dir_all(&root)?;
    let complete = complete_backups(&root)?;
    if let Some(last) = complete.last() {
        if std::fs::read_to_string(last.join(MANIFEST)).ok().as_deref() == Some(&manifest) {
            return Ok(None);
        }
    }
    let mut name = stamp.to_string();
    let mut n = 2;
    while root.join(&name).exists() || root.join(format!("{name}{TMP_SUFFIX}")).exists() {
        name = format!("{stamp}-{n}");
        n += 1;
    }
    let tmp = root.join(format!("{name}{TMP_SUFFIX}"));
    copy_tree(&source, &tmp.join("SAVEDATA"))?;
    std::fs::write(tmp.join(MANIFEST), &manifest)?;
    let done = root.join(&name);
    std::fs::rename(&tmp, &done)?;
    prune(&root)?;
    Ok(Some(done))
}

/// Uma linha por arquivo (`caminho\ttamanho\tdata em ns`), em ordem.
fn manifest_of(dir: &Path) -> io::Result<String> {
    let mut lines = Vec::new();
    collect(dir, dir, &mut lines)?;
    lines.sort();
    Ok(lines.concat())
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<String>) -> io::Result<()> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let ft = entry.file_type()?;
        if ft.is_dir() {
            collect(root, &path, out)?;
        } else if ft.is_file() {
            let meta = entry.metadata()?;
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            let rel = path.strip_prefix(root).unwrap_or(&path);
            out.push(format!(
                "{}\t{}\t{}\n",
                rel.to_string_lossy().replace('\\', "/"),
                meta.len(),
                modified
            ));
        }
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let ft = entry.file_type()?;
        let target = to.join(entry.file_name());
        if ft.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if ft.is_file() {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// As cópias completas, da mais antiga para a mais nova (o carimbo
/// `AAAAMMDD-HHMMSS` ordena pelo nome).
fn complete_backups(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .filter(|p| !p.to_string_lossy().ends_with(TMP_SUFFIX) && p.join(MANIFEST).is_file())
        .collect();
    dirs.sort();
    Ok(dirs)
}

/// Apaga as cópias além das [`KEEP`] mais novas e as `.tmp` que uma cópia
/// interrompida deixou.
fn prune(root: &Path) -> io::Result<()> {
    for entry in std::fs::read_dir(root)?.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|t| t.is_dir())
            && path.to_string_lossy().ends_with(TMP_SUFFIX)
        {
            let _ = std::fs::remove_dir_all(&path);
        }
    }
    let complete = complete_backups(root)?;
    let extra = complete.len().saturating_sub(KEEP);
    for old in &complete[..extra] {
        std::fs::remove_dir_all(old)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn copies_only_when_the_memory_stick_changed() {
        let tmp = tempfile::tempdir().unwrap();
        let saves = tmp.path().join("saves");
        let slot = saves.join("PSP/SAVEDATA/ULUS10139GAMEDATA");
        write(&slot.join("GAMEDATA"), b"perfil 1");
        write(&slot.join("PARAM.SFO"), b"sfo");

        let first = backup_if_changed(&saves, "20261203-220000")
            .unwrap()
            .unwrap();
        assert_eq!(
            std::fs::read(first.join("SAVEDATA/ULUS10139GAMEDATA/GAMEDATA")).unwrap(),
            b"perfil 1"
        );
        assert!(first.join(MANIFEST).is_file());
        // Nada mudou: sem cópia nova.
        assert!(backup_if_changed(&saves, "20261203-220100")
            .unwrap()
            .is_none());

        write(&slot.join("GAMEDATA"), b"perfil 2, maior");
        let second = backup_if_changed(&saves, "20261203-220200")
            .unwrap()
            .unwrap();
        assert_ne!(first, second);
        // A primeira cópia continua com o save antigo.
        assert_eq!(
            std::fs::read(first.join("SAVEDATA/ULUS10139GAMEDATA/GAMEDATA")).unwrap(),
            b"perfil 1"
        );
    }

    #[test]
    fn without_saves_there_is_nothing_to_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let saves = tmp.path().join("saves");
        assert!(backup_if_changed(&saves, "20261203-220000")
            .unwrap()
            .is_none());
        assert!(!backups_dir(&saves).exists());
    }

    #[test]
    fn keeps_only_the_newest_copies_and_drops_unfinished_ones() {
        let tmp = tempfile::tempdir().unwrap();
        let saves = tmp.path().join("saves");
        let file = saves.join("PSP/SAVEDATA/SLOT/DATA.BIN");
        let root = backups_dir(&saves);
        std::fs::create_dir_all(root.join("20261201-000000.tmp")).unwrap();
        for i in 0..(KEEP + 3) {
            write(&file, format!("versão {i}").as_bytes());
            backup_if_changed(&saves, &format!("20261203-22{i:04}")).unwrap();
        }
        let left = complete_backups(&root).unwrap();
        assert_eq!(left.len(), KEEP);
        assert!(left[0].ends_with("20261203-220003"));
        assert!(!root.join("20261201-000000.tmp").exists());
    }
}
