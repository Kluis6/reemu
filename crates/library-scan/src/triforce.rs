//! Identificação pelo arquivo boot.id na raiz do disco, como no Dolphin.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

struct Disc {
    file: File,
    size: u64,
    header: [u8; 0x430],
    fst: Vec<u8>,
    entries: usize,
}

impl Disc {
    fn open(path: &Path) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        let metadata = file.metadata().ok()?;
        if !metadata.is_file() {
            return None;
        }
        let size = metadata.len();
        let mut header = [0; 0x430];
        file.read_exact(&mut header).ok()?;
        if crate::disc_sniff::is_rvz_or_wia(&header)
            || crate::disc_sniff::gc_disc_header(&header).is_none()
        {
            return None;
        }
        let offset = word(&header, 0x424)? as u64;
        let length = word(&header, 0x428)? as usize;
        if !(12..=2 * 1024 * 1024).contains(&length) || offset + length as u64 > size {
            return None;
        }
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut fst = vec![0; length];
        file.read_exact(&mut fst).ok()?;
        let entries = word(&fst, 8)? as usize;
        if fst[0] != 1 || entries == 0 || entries > length / 12 {
            return None;
        }
        Some(Self {
            file,
            size,
            header,
            fst,
            entries,
        })
    }

    fn find(&self, mut i: usize, end: usize, name: &[u8], directory: bool) -> Option<(usize, u32)> {
        while i < end {
            let entry = i * 12;
            let kind = word(&self.fst, entry)?;
            let is_dir = kind >> 24 == 1;
            let name_at = self.entries * 12 + (kind & 0x00ff_ffff) as usize;
            let tail = self.fst.get(name_at..)?;
            let label = tail.get(..tail.iter().position(|byte| *byte == 0)?)?;
            let length_or_end = word(&self.fst, entry + 8)?;
            let next = if is_dir {
                length_or_end as usize
            } else {
                i + 1
            };
            if next <= i || next > end {
                return None;
            }
            if directory == is_dir && label.eq_ignore_ascii_case(name) {
                return Some((i, length_or_end));
            }
            i = next;
        }
        None
    }

    fn read_entry(&mut self, index: usize, bytes: &mut [u8]) -> Option<()> {
        let offset = word(&self.fst, index * 12 + 4)? as u64;
        if offset + bytes.len() as u64 > self.size {
            return None;
        }
        self.file.seek(SeekFrom::Start(offset)).ok()?;
        self.file.read_exact(bytes).ok()
    }

    fn boot_id(&mut self) -> Option<[u8; 0x3c]> {
        let (entry, size) = self.find(1, self.entries, b"boot.id", false)?;
        let mut boot = [0; 0x3c];
        if size < 4 {
            return None;
        }
        let length = (size as usize).min(boot.len());
        self.read_entry(entry, &mut boot[..length])?;
        boot.starts_with(b"BTID").then_some(boot)
    }
}

fn word(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        data.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

/// Identifica a mídia original no formato ISO/GCM, sem usar nome de pasta ou jogo.
pub fn is_triforce_disc(path: &Path) -> bool {
    Disc::open(path)
        .and_then(|mut disc| disc.boot_id())
        .is_some()
}

/// O ID do cabeçalho pode ser sintético. Confere também código da placa,
/// data do boot.id e byte de revisão da imagem verificada do GP americano.
pub fn is_mario_kart_arcade_gp_usa(path: &Path) -> bool {
    let Some(mut disc) = Disc::open(path) else {
        return false;
    };
    disc.header.starts_with(b"GGPE01\0\0")
        && disc.boot_id().is_some_and(|boot| {
            boot[0x28..0x2c] == [0x07, 0xd3, 0x05, 0x0f]
                && &boot[0x30..0x34] == b"SBKP"
                && boot[0x38] == 2
        })
}

/// Extrai o firmware dos discos de Virtua Striker documentados pelo Dolphin.
pub fn extract_segaboot(path: &Path) -> Option<Vec<u8>> {
    let mut disc = Disc::open(path)?;
    let boot = disc.boot_id()?;
    if !matches!(&boot[0x30..0x34], b"SBHZ" | b"SBJA" | b"SBLK" | b"SBLL") {
        return None;
    }
    let (directory, end) = disc.find(1, disc.entries, b"firm", true)?;
    let (entry, _) = [
        b"segaboot.img01".as_slice(),
        b"segaboot.img1",
        b"segaboot.img",
    ]
    .iter()
    .filter_map(|name| disc.find(directory + 1, end as usize, name, false))
    .find(|(_, size)| *size == 2 * 1024 * 1024)?;
    let mut bytes = vec![0; 2 * 1024 * 1024];
    disc.read_entry(entry, &mut bytes)?;
    is_segaboot(&bytes).then_some(bytes)
}

pub fn is_segaboot(bytes: &[u8]) -> bool {
    bytes.len() == 2 * 1024 * 1024
        && bytes.starts_with(b"RELSAB")
        && crate::disc_sniff::gc_disc_header(bytes).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<u8> {
        let mut bytes = vec![0; 0x500];
        bytes[..6].copy_from_slice(b"GGPE01");
        bytes[0x1c..0x20].copy_from_slice(&0xc2339f3du32.to_be_bytes());
        for (offset, value) in [
            (0x424, 0x440u32),
            (0x428, 32),
            (0x440, 0x0100_0000),
            (0x448, 2),
            (0x450, 0x480),
            (0x454, 0x3c),
        ] {
            bytes[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
        }
        bytes[0x458..0x460].copy_from_slice(b"boot.id\0");
        bytes[0x480..0x484].copy_from_slice(b"BTID");
        bytes[0x4a8..0x4ac].copy_from_slice(&[0x07, 0xd3, 0x05, 0x0f]);
        bytes[0x4b0..0x4b4].copy_from_slice(b"SBKP");
        bytes[0x4b8] = 2;
        bytes
    }

    #[test]
    fn detects_triforce_from_boot_id_but_limits_gp_patch_to_known_revision() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("renamed.iso");
        let mut image = fixture();
        std::fs::write(&path, &image).unwrap();
        assert!(is_triforce_disc(&path));
        assert!(is_mario_kart_arcade_gp_usa(&path));

        image[7] = 1;
        std::fs::write(&path, &image).unwrap();
        assert!(is_triforce_disc(&path));
        assert!(!is_mario_kart_arcade_gp_usa(&path));

        image[0x480] = 0;
        std::fs::write(&path, &image).unwrap();
        assert!(!is_triforce_disc(&path));
    }
}
