//! Detecção de relógio em tempo real (RTC) no cartucho (D225).
//!
//! Lê só os primeiros 336 bytes (`0x150`) da ROM crua ou da primeira entrada
//! reconhecida dentro de `.zip`/`.7z`, sem descomprimir o resto do arquivo:
//!
//! - Game Boy / Game Boy Color (`gb`, `gbc`): byte de tipo do cartucho em
//!   `0x0147` igual a `0x0F` (`MBC3+TIMER+BATTERY`) ou `0x10`
//!   (`MBC3+TIMER+RAM+BATTERY`).
//! - Game Boy Advance (`gba`): código de 4 letras em `0x00AC..0x00B0` cujo
//!   prefixo de título (3 bytes) pertence à lista curta de cartuchos com o
//!   chip S-3511A no GPIO (`AXV` Pokémon Ruby, `AXP` Pokémon Sapphire, `BPE`
//!   Pokémon Emerald, `U3I`/`U32`/`U33` série Boktai, `BKA` Sennen Kazoku,
//!   `BR4` Rockman EXE 4.5).

use crate::archive::{is_supported_archive, peek_archive, read_archive_entry_capped};
use std::io::Read;
use std::path::Path;

/// Quantos bytes do início da ROM bastam para GB (`0x0147`) e GBA (`0x00B2`).
const RTC_HEADER_LEN: usize = 0x0150;

/// Prefixos de 3 letras (`0x00AC..0x00AF`) dos jogos de GBA com RTC no GPIO.
const GBA_RTC_PREFIXES: &[&[u8; 3]] = &[
    b"AXV", // Pokemon Ruby
    b"AXP", // Pokemon Sapphire
    b"BPE", // Pokemon Emerald
    b"U3I", // Boktai: The Sun Is in Your Hand / Bokura no Taiyou
    b"U32", // Boktai 2: Solar Boy Django / Zoku Bokura no Taiyou
    b"U33", // Shin Bokura no Taiyou: Gyakushuu no Sabata
    b"BKA", // Sennen Kazoku
    b"BR4", // Rockman EXE 4.5: Real Operation
];

/// Parte pura: diz se os primeiros bytes da ROM indicam cartucho com RTC para
/// `system` (`gb`, `gbc` ou `gba`).
pub fn header_has_rtc(header: &[u8], system: &str) -> bool {
    match system {
        "gb" | "gbc" => header
            .get(0x0147)
            .is_some_and(|&cart_type| matches!(cart_type, 0x0f | 0x10)),
        "gba" => {
            if header.get(0x00b2).copied() != Some(0x96) {
                return false;
            }
            let Some(code) = header.get(0x00ac..0x00b0) else {
                return false;
            };
            if !code
                .iter()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            {
                return false;
            }
            GBA_RTC_PREFIXES.iter().any(|p| &code[..3] == *p)
        }
        _ => false,
    }
}

/// Lê o cabeçalho da ROM em `path` (arquivo solto, `.zip` ou `.7z`) e devolve
/// `true` quando o cartucho traz relógio em tempo real. Qualquer erro de
/// leitura ou sistema fora de `gb`/`gbc`/`gba` devolve `false`.
pub fn cartridge_has_rtc(path: &Path, system: &str) -> bool {
    if !matches!(system, "gb" | "gbc" | "gba") {
        return false;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    if is_supported_archive(ext) {
        let Some(rom) = peek_archive(path, Some(system)) else {
            return false;
        };
        let Ok(bytes) = read_archive_entry_capped(path, &rom.entry, RTC_HEADER_LEN) else {
            return false;
        };
        return header_has_rtc(&bytes, rom.system_id);
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut buf = [0u8; RTC_HEADER_LEN];
    let mut read = 0usize;
    while read < buf.len() {
        match file.read(&mut buf[read..]) {
            Ok(0) => break,
            Ok(n) => read += n,
            Err(_) => return false,
        }
    }
    header_has_rtc(&buf[..read], system)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn gb_header(cart_type: u8) -> Vec<u8> {
        let mut rom = vec![0u8; RTC_HEADER_LEN];
        rom[0x0147] = cart_type;
        rom
    }

    fn gba_header(code: &[u8; 4]) -> Vec<u8> {
        let mut rom = vec![0u8; RTC_HEADER_LEN];
        rom[0x00ac..0x00b0].copy_from_slice(code);
        rom[0x00b2] = 0x96;
        rom
    }

    #[test]
    fn gb_detects_only_mbc3_timer_variants() {
        assert!(header_has_rtc(&gb_header(0x0f), "gb"));
        assert!(header_has_rtc(&gb_header(0x10), "gbc"));
        // MBC3 sem timer (0x11..=0x13), MBC1 (0x01) e MBC5 (0x19) ficam fora
        for plain in [0x00, 0x01, 0x11, 0x12, 0x13, 0x19, 0x1b] {
            assert!(!header_has_rtc(&gb_header(plain), "gb"), "0x{plain:02x}");
            assert!(!header_has_rtc(&gb_header(plain), "gbc"), "0x{plain:02x}");
        }
        assert!(!header_has_rtc(&gb_header(0x10), "snes"));
        assert!(!header_has_rtc(&[0u8; 0x100], "gb"));
    }

    #[test]
    fn gba_detects_known_rtc_game_codes_across_regions() {
        for code in [
            b"AXVE", b"AXVP", b"AXPJ", b"BPEE", b"U3IE", b"U32P", b"U33J", b"BKAJ", b"BR4J",
        ] {
            assert!(
                header_has_rtc(&gba_header(code), "gba"),
                "{}",
                std::str::from_utf8(code).unwrap()
            );
        }
        // FireRed/LeafGreen (BPR/BPG) e Minish Cap (BZM) não têm RTC
        for plain in [b"BPRE", b"BPGE", b"BZME", b"AGBJ"] {
            assert!(
                !header_has_rtc(&gba_header(plain), "gba"),
                "{}",
                std::str::from_utf8(plain).unwrap()
            );
        }
        // sem a marca fixa 0x96 do cabeçalho GBA, não confunde lixo com código
        let mut bad = gba_header(b"AXVE");
        bad[0x00b2] = 0x00;
        assert!(!header_has_rtc(&bad, "gba"));
    }

    #[test]
    fn cartridge_has_rtc_reads_raw_files_and_zip_archives() {
        let dir = tempfile::tempdir().unwrap();

        let raw_gb = dir.path().join("crystal.gbc");
        std::fs::write(&raw_gb, gb_header(0x10)).unwrap();
        assert!(cartridge_has_rtc(&raw_gb, "gbc"));

        let raw_plain = dir.path().join("tetris.gb");
        std::fs::write(&raw_plain, gb_header(0x00)).unwrap();
        assert!(!cartridge_has_rtc(&raw_plain, "gb"));

        let zip_gba = dir.path().join("emerald.zip");
        {
            let f = std::fs::File::create(&zip_gba).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file("emerald.gba", zip::write::SimpleFileOptions::default())
                .unwrap();
            zw.write_all(&gba_header(b"BPEE")).unwrap();
            zw.finish().unwrap();
        }
        assert!(cartridge_has_rtc(&zip_gba, "gba"));
        assert!(!cartridge_has_rtc(&zip_gba, "snes"));
    }
}
