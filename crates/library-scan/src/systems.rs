//! Inferência de sistema a partir da extensão do arquivo (e, quando a
//! extensão é ambígua, da pasta) — palpite pro agrupamento inicial da
//! biblioteca; o match real de metadata é por hash.

use domain::library::{
    is_neo_geo_cartridge, is_zx81_program, system_for_st, APPLE_II_DISK_EXTS, ST_HEADER_LEN,
    ZX81_P_HEADER_LEN,
};
use std::io::Read;

/// Extensões de imagem de disco — compartilhadas por vários sistemas (PS1,
/// PS2, Saturn, Dreamcast, PSP, Sega CD, PC Engine CD, PC-FX, 3DO...). A
/// extensão sozinha não dá pra saber qual; `system_for_extension` devolve o
/// balde genérico `"disc"` pra elas, e quem escaneia (`scan.rs`) tenta
/// desambiguar pelo nome da pasta antes de aceitar esse fallback (ver
/// `system_from_folder_name`). Deliberadamente **sem** `.bin` — usado por
/// lixo demais fora de contexto de disco pra arriscar reconhecer sozinho.
pub const AMBIGUOUS_DISC_EXTS: &[&str] = &[
    "iso", "cue", "chd", "pbp", "gdi", "cdi", "mdf", "m3u", "img", "ccd", "nrg", "cso", "ciso",
    "rvz", "wia",
];

pub(crate) const X68000_DISK_EXTS: &[&str] = &[
    "dim", "img", "d88", "88d", "hdm", "dup", "2hd", "xdf", "hdf",
];

const MSX_FOLDER_EXTS: &[&str] = &["rom", "ri", "dsk", "di1", "di2", "dmk", "xsa", "cas", "wav"];

/// `system_id` canônico pra uma extensão (sem o ponto, minúsculo). `None` se
/// não reconhecida. Pras extensões de disco (`AMBIGUOUS_DISC_EXTS`) isso é
/// só o fallback genérico — `scan.rs` tenta a pasta primeiro.
pub fn system_for_extension(ext: &str) -> Option<&'static str> {
    Some(match ext.to_ascii_lowercase().as_str() {
        "nes" | "fds" | "unif" | "unf" => "nes",
        "sfc" | "smc" | "swc" | "fig" | "bs" => "snes",
        "gb" => "gb",
        "gbc" => "gbc",
        "gba" | "srl" => "gba",
        "n64" | "z64" | "v64" | "ndd" => "n64",
        "md" | "smd" | "gen" | "sgd" => "megadrive",
        "sms" => "mastersystem",
        "gg" => "gamegear",
        "pce" => "pcengine",
        "sgx" => "supergrafx",
        "a26" => "atari2600",
        "a78" => "atari7800",
        "lnx" => "lynx",
        "ws" | "wsc" => "wonderswan",
        "ngp" | "ngc" => "ngp",
        "neo" => "neogeo",
        "32x" => "sega32x",
        "vb" => "vb",
        "col" => "coleco",
        "int" => "intellivision",
        // Extensões exclusivas de um sistema, tiradas do `supported_extensions`
        // do `.info` oficial de cada core do catálogo (`libretro-core-info`).
        // As genéricas desses mesmos cores (`.bin`/`.rom`/`.dsk`/`.tap`/`.cas`)
        // ficam em `folder_only_exts`: só valem com a pasta dizendo o sistema.
        "nds" | "dsi" | "ids" => "nds",
        "sg" => "sg1000",
        "a52" => "atari5200",
        "atr" | "xfd" | "atx" | "xex" => "atari8bit",
        "msa" | "stx" => "atarist",
        "j64" | "jag" => "jaguar",
        "min" => "pokemini",
        "sv" => "supervision",
        "mx1" | "mx2" => "msx",
        "woz" => "apple_ii",
        "ssd" | "dsd" => "bbcmicro",
        "ch8" | "sc8" | "xo8" | "hc8" => "chip8",
        "arduboy" => "arduboy",
        "uze" => "uzebox",
        "vaporbin" => "vaporspec",
        "gtr" => "gametank",
        "duck" => "megaduck",
        "mgw" => "handheld_electronic",
        "tvc" => "elektor",
        "vec" => "vectrex",
        "d64" | "d71" | "d81" | "g64" | "t64" | "x64" | "crt" => "c64",
        "adf" | "adz" | "dms" | "hdf" => "amiga",
        "tzx" | "z80" | "rzx" | "szx" | "scl" | "trd" => "zxspectrum",
        "t81" => "zx81",
        "cdt" | "cpr" => "amstradcpc",
        // `.scummvm`: arquivo de texto com o id do jogo, dentro da pasta do
        // jogo (convenção do core ScummVM do libretro). `.dosz`: zip de jogo
        // de DOS do DOSBox Pure. Os dois só existem pra esses sistemas.
        "scummvm" => "scummvm",
        "tic" => "tic80",
        "dirksimple" => "laserdisc",
        "dosz" => "dos",
        // `.gdi`/`.cdi` são GD-ROM → Dreamcast por padrão (NAOMI/Atomiswave a
        // pasta desambigua); `.pbp`/`.cso` são de PSP. As outras seguem ambíguas
        // (`scan.rs` tenta a pasta, depois fareja o conteúdo).
        "gdi" | "cdi" => "dreamcast",
        "pbp" | "cso" => "psp",
        "gcm" | "gcz" | "tgc" => "gamecube",
        "iso" | "cue" | "chd" | "mdf" | "m3u" | "img" | "ccd" | "nrg" | "ciso" | "rvz" | "wia" => {
            "disc"
        }
        _ => return crate::libretro_platforms::by_extension(ext),
    })
}

pub(crate) fn system_for_rom_entry(
    ext: &str,
    size: u64,
    mut reader: impl Read,
) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "xex" => {
            let mut header = [0; 4];
            let xbox =
                reader.read_exact(&mut header).is_ok() && matches!(&header, b"XEX1" | b"XEX2");
            Some(if xbox { "xbox360" } else { "atari8bit" })
        }
        "neo" => {
            let mut header = [0; 4];
            reader.read_exact(&mut header).ok()?;
            is_neo_geo_cartridge(size, &header).then_some("neogeo")
        }
        "st" => {
            let mut header = [0; ST_HEADER_LEN];
            reader.read_exact(&mut header).ok()?;
            system_for_st(size, &header)
        }
        "p" => {
            let mut header = [0; ZX81_P_HEADER_LEN];
            reader.read_exact(&mut header).ok()?;
            is_zx81_program(size, &header).then_some("zx81")
        }
        "xdf" => (size == 77 * 2 * 8 * 1024).then_some("x68000"),
        "dim" => {
            let mut header = [0; 256];
            reader.read_exact(&mut header).ok()?;
            // DIM do X68000 guarda o tipo de mídia e um mapa de 170 trilhas.
            // O mesmo sufixo, em Atari ST, tem outro layout.
            let track_size = match header[0] {
                0 => 8192,
                1 | 3 | 9 => 9216,
                2 => 7680,
                _ => return None,
            };
            let tracks = header[1..=170].iter().filter(|&&flag| flag != 0).count() as u64;
            (tracks > 0 && size == 256 + tracks * track_size).then_some("x68000")
        }
        _ => system_for_extension(ext),
    }
}

fn arcade_board_folder(name: &str) -> Option<&'static str> {
    match name {
        "cps1" | "cps-1" | "cps 1" => Some("cps1"),
        "cps2" | "cps-2" | "cps 2" => Some("cps2"),
        "cps3" | "cps-3" | "cps 3" => Some("cps3"),
        "neogeo" | "neo geo" | "neo-geo" => Some("neogeo"),
        "pgm" | "igs pgm" | "igs - pgm" => Some("pgm"),
        "midway" | "midway arcade" => Some("midway"),
        _ => None,
    }
}

/// Identifica a placa pela pasta mais próxima que a menciona explicitamente.
pub fn arcade_board_from_path(path: &std::path::Path) -> Option<&'static str> {
    category_from_folders(path, arcade_board_folder)
}

fn category_from_folders(
    path: &std::path::Path,
    category: fn(&str) -> Option<&'static str>,
) -> Option<&'static str> {
    path.ancestors().skip(1).find_map(|dir| {
        let name = dir.file_name()?.to_str()?.to_ascii_lowercase();
        category(name.trim())
    })
}

fn msx_variant_folder(name: &str) -> Option<&'static str> {
    match name {
        "msx1" | "msx 1" | "microsoft - msx1" => Some("msx1"),
        "msx2" | "msx 2" | "microsoft - msx2" => Some("msx2"),
        "msx2+" | "msx2plus" | "microsoft - msx2+" => Some("msx2plus"),
        "msx turbo r" | "msxturbor" | "microsoft - msx turbo r" => Some("msxturbor"),
        _ => None,
    }
}

fn is_wonderswan_color_folder(name: &str) -> bool {
    matches!(
        name,
        "wsc" | "wonderswancolor" | "wonderswan color" | "bandai - wonderswan color"
    )
}

fn is_naomi2_folder(name: &str) -> bool {
    matches!(
        name,
        "naomi2" | "naomi 2" | "sega naomi 2" | "sega - naomi 2"
    )
}

/// Seções visuais baseadas na mídia e na pasta. O sistema canônico continua
/// sendo usado para abrir o conteúdo e consultar BIOS e metadados.
pub fn library_system_variant(
    system_id: &str,
    path: &std::path::Path,
    extension: &str,
) -> Option<&'static str> {
    match (system_id, extension) {
        ("nes", "fds") => Some("fds"),
        ("snes", "bs") => Some("satellaview"),
        ("snes", "st") => Some("sufamiturbo"),
        ("wonderswan", "wsc") => Some("wonderswancolor"),
        ("wonderswan", _) => category_from_folders(path, |name| {
            is_wonderswan_color_folder(name).then_some("wonderswancolor")
        }),
        ("msx", _) => category_from_folders(path, msx_variant_folder).or(match extension {
            "mx1" => Some("msx1"),
            "mx2" => Some("msx2"),
            _ => None,
        }),
        ("naomi", _) => {
            category_from_folders(path, |name| is_naomi2_folder(name).then_some("naomi2"))
        }
        _ => None,
    }
}

/// Nomes de pasta comuns em bibliotecas RetroBat/ES-DE e packs de bezel →
/// `system_id` canônico do ReEmu. Usado tanto pro scan de ROMs (desambiguar
/// disco/arcade) quanto pro scan de decoração (`decoration.rs`).
pub fn system_from_folder_name(name: &str) -> Option<&'static str> {
    let n = name.to_ascii_lowercase();
    let n = n.trim();
    if arcade_board_folder(n).is_some() {
        return Some("arcade");
    }
    if msx_variant_folder(n).is_some() {
        return Some("msx");
    }
    if is_wonderswan_color_folder(n) {
        return Some("wonderswan");
    }
    if is_naomi2_folder(n) {
        return Some("naomi");
    }
    Some(match n {
        "nes"
        | "famicom"
        | "fc"
        | "nintendo entertainment system"
        | "nintendo - nintendo entertainment system" => "nes",
        "snes"
        | "sfc"
        | "super famicom"
        | "super nintendo"
        | "supernintendo"
        | "super nintendo entertainment system"
        | "nintendo - super nintendo entertainment system" => "snes",
        "gb" | "gameboy" | "game boy" | "nintendo - game boy" => "gb",
        "gbc" | "game boy color" | "gameboycolor" | "nintendo - game boy color" => "gbc",
        "gba" | "game boy advance" | "gameboyadvance" | "nintendo - game boy advance" => "gba",
        "n64" | "nintendo 64" | "nintendo64" | "nintendo - nintendo 64" => "n64",
        "gamecube" | "gc" | "ngc" | "nintendo gamecube" | "nintendo - gamecube" => "gamecube",
        "triforce" | "sega triforce" => "triforce",
        "genesis"
        | "megadrive"
        | "mega drive"
        | "sega genesis"
        | "sega mega drive"
        | "sega - mega drive - genesis"
        | "md" => "megadrive",
        "sms"
        | "mastersystem"
        | "master system"
        | "sega master system"
        | "sega - master system - mark iii" => "mastersystem",
        "gg" | "gamegear" | "game gear" | "sega game gear" | "sega - game gear" => "gamegear",
        "32x" | "sega32x" | "sega 32x" | "sega - 32x" => "sega32x",
        "pce"
        | "pcengine"
        | "pc engine"
        | "turbografx"
        | "turbografx-16"
        | "turbografx 16"
        | "tg16"
        | "nec - pc engine - turbografx 16" => "pcengine",
        "atari2600" | "atari 2600" | "2600" | "atari - 2600" => "atari2600",
        "atari7800" | "atari 7800" | "7800" | "atari - 7800" => "atari7800",
        "lynx" | "atari lynx" | "atari - lynx" => "lynx",
        "wonderswan" | "ws" | "bandai - wonderswan" => "wonderswan",
        "ngp" | "neo geo pocket" | "neogeopocket" | "snk - neo geo pocket" => "ngp",
        "virtualboy" | "virtual boy" | "vb" | "nintendo - virtual boy" => "vb",
        "colecovision" | "coleco" | "coleco - colecovision" => "coleco",
        "intellivision" | "intv" | "mattel - intellivision" => "intellivision",
        "nds"
        | "nintendo ds"
        | "nintendods"
        | "nintendo - nintendo ds"
        | "dsi"
        | "nintendo dsi"
        | "nintendo - nintendo dsi" => "nds",
        "sg1000" | "sg-1000" | "sega sg-1000" | "sega - sg-1000" => "sg1000",
        "supergrafx" | "sgx" | "pc engine supergrafx" | "nec - pc engine supergrafx" => {
            "supergrafx"
        }
        "atari5200" | "atari 5200" | "5200" | "atari - 5200" => "atari5200",
        "atari800"
        | "atari8bit"
        | "atari 8-bit"
        | "atari 800"
        | "atarixl"
        | "atari - 8-bit family" => "atari8bit",
        "atarist" | "atari_st" | "atari-st" | "atari st" | "atari - st" | "atariste"
        | "atari ste" | "atari tt" | "atari falcon" => "atarist",
        "jaguar" | "atarijaguar" | "atari jaguar" | "atari - jaguar" => "jaguar",
        "pokemini" | "pokemon mini" | "nintendo - pokemon mini" => "pokemini",
        "supervision" | "watara supervision" | "watara - supervision" => "supervision",
        "msx" | "microsoft - msx" => "msx",
        "chip8" | "chip-8" | "schip" | "super chip" | "xochip" | "xo-chip" => "chip8",
        "arduboy" | "arduboy fx" | "arduboy inc - arduboy" => "arduboy",
        "uzebox" => "uzebox",
        "vaporspec" | "vapor spec" => "vaporspec",
        "gametank" | "game tank" | "clydeware - gametank" => "gametank",
        "handheld_electronic"
        | "handheld electronic"
        | "handheld electronic game"
        | "gameandwatch"
        | "game & watch" => "handheld_electronic",
        "megaduck"
        | "mega_duck"
        | "mega duck"
        | "cougarboy"
        | "cougar boy"
        | "mega duck - cougar boy"
        | "welback - mega duck"
        | "welback holdings - mega duck" => "megaduck",
        "arcadia" | "arcadia 2001" | "emerson arcadia 2001" | "emerson - arcadia 2001" => "arcadia",
        "vc4000" | "vc 4000" | "interton" | "interton vc 4000" | "interton - vc 4000" => "vc4000",
        "elektor" | "elektor tv games computer" | "elektor - tv games computer" => "elektor",
        "zx81"
        | "zx 81"
        | "sinclair zx81"
        | "sinclair zx 81"
        | "sinclair - zx81"
        | "sinclair - zx 81"
        | "ts1000"
        | "timex sinclair 1000" => "zx81",
        "vectrex" | "gce - vectrex" => "vectrex",
        "odyssey2" | "odyssey 2" | "videopac" | "magnavox - odyssey2" => "odyssey2",
        "c64" | "commodore 64" | "commodore64" | "commodore - 64" => "c64",
        "amiga" | "commodore amiga" | "commodore - amiga" => "amiga",
        "x68000" | "x68k" | "sharp x68000" | "sharp - x68000" => "x68000",
        "zxspectrum" | "zx spectrum" | "spectrum" | "sinclair - zx spectrum" => "zxspectrum",
        "amstradcpc" | "cpc" | "amstrad cpc" | "amstrad - cpc" => "amstradcpc",
        "dos" | "msdos" | "ms-dos" | "pc" => "dos",
        "scummvm" => "scummvm",
        "doom" | "prboom" => "doom",
        "tic-80" | "tic80" => "tic80",
        "c128" | "commodore 128" | "commodore - 128" => "c128",
        "apple_ii" | "apple2" | "apple ii" | "apple - ii" | "apple - apple ii" | "apple iie" => {
            "apple_ii"
        }
        "enterprise" | "ep128" | "enterprise 64" | "enterprise 128" => "enterprise",
        "bbcmicro" | "bbc micro" | "acorn bbc micro" | "acorn - bbc micro" | "bbc master"
        | "acorn bbc master" => "bbcmicro",
        "laserdisc" | "laser disc" | "laser-disc" | "dirksimple" | "daphne" | "hypseus"
        | "hypseushw" => "laserdisc",
        // --- disco (AMBIGUOUS_DISC_EXTS) ---
        "psx" | "playstation" | "ps1" | "sony - playstation" => "psx",
        "ps2" | "playstation2" | "playstation 2" | "sony - playstation 2" => "ps2",
        "saturn" | "sega saturn" | "sega - saturn" => "saturn",
        "dreamcast" | "dc" | "sega dreamcast" | "sega - dreamcast" => "dreamcast",
        "naomi" | "sega naomi" | "sega - naomi" => "naomi",
        "atomiswave" | "aw" | "sammy atomiswave" | "sammy - atomiswave" => "atomiswave",
        "psp" | "playstationportable" | "sony - playstation portable" => "psp",
        "segacd" | "mega-cd" | "megacd" | "sega cd" | "sega - mega-cd - sega cd" => "segacd",
        "pcenginecd"
        | "turbografxcd"
        | "turbografx-cd"
        | "tgcd"
        | "pce-cd"
        | "pcecd"
        | "nec - pc engine cd - turbografx-cd" => "pcenginecd",
        "neogeocd" | "neo geo cd" | "neogeo cd" | "ngcd" | "snk - neo geo cd" => "neogeocd",
        "cdi" | "cd-i" | "cdimono1" | "philips cd-i" | "philips - cd-i" => "cdi",
        "3do" | "the 3do company - 3do" => "3do",
        "pcfx" | "pc-fx" | "pc fx" | "nec - pc-fx" => "pcfx",
        // --- arcade ---
        // Nomes de pasta dos romsets do FBNeo/FB Alpha e das versões do MAME
        // que o libretro distribui (mame2003, mame2003-plus, mame2010…).
        "arcade" | "mame" | "fbneo" | "fba" | "finalburn neo" | "fbn" | "fb neo"
        | "finalburnneo" | "finalburn" | "fbalpha" | "fb alpha" | "fba2012" | "fbalpha2012"
        | "mame2000" | "mame2003" | "mame 2003" | "mame2003-plus" | "mame2003plus"
        | "mame 2003-plus" | "mame2010" | "mame2015" | "mame2016" | "mamearcade" => "arcade",
        _ => return crate::libretro_platforms::by_folder(n),
    })
}

/// Sistemas cujas extensões de `folder_only_exts` só valem para arquivo
/// SOLTO direto na pasta do sistema, não em subpastas. DOS: a pasta de um
/// jogo tem vários `.exe`/`.bat` (instalador, setup, o jogo) e cada um viraria
/// uma entrada na biblioteca — o jogo fica como `.zip` ou executável na raiz
/// da pasta `dos/`.
pub fn folder_only_flat(system_id: &str) -> bool {
    system_id == "dos"
}

/// Extensões genéricas (usadas por vários sistemas, ou por arquivo que não é
/// ROM) que só contam como ROM de `system_id` quando uma pasta ancestral já
/// identifica esse sistema (ex: `<roms>/msx/jogo.rom`). Fora dessa pasta o
/// scan continua ignorando — um `.bin` solto não vira ROM de nada. Tiradas
/// do `supported_extensions` do `.info` oficial dos cores do catálogo.
pub fn folder_only_exts(system_id: &str) -> &'static [&'static str] {
    match system_id {
        "msx" => MSX_FOLDER_EXTS,
        "doom" => &["wad", "iwad", "pwad"],
        "arduboy" => &["hex"],
        "odyssey2" | "megaduck" | "arcadia" | "vc4000" => &["bin"],
        "vectrex" => &["bin"],
        "supervision" => &["bin"],
        "sg1000" => &["bin", "rom"],
        // stella/stella2014: "a26|bin"; prosystem: "a78|bin|cdf" (.info)
        "atari2600" => &["bin"],
        "atari7800" => &["bin", "cdf"],
        "atari5200" => &["bin", "rom", "car"],
        "atari8bit" => &["bin", "rom", "car", "cas", "com"],
        "atarist" => &["dim", "ipf", "vhd", "gem", "ide", "m3u8"],
        "x68000" => &["dim", "d88", "88d", "hdm", "dup", "2hd", "xdf", "cmd"],
        "laserdisc" => &["ogv"],
        "jaguar" => &["bin", "rom", "abs", "cof"],
        "c64" => &["prg", "p00", "tap"],
        "zxspectrum" => &["tap", "dsk", "sna", "dck"],
        "amstradcpc" => &["dsk", "sna", "tap"],
        // Jogo de DOS: um .zip (recomendado pelo DOSBox Pure), ou o
        // executável/config SOLTO na pasta — ver `folder_only_flat`.
        "dos" => &["zip", "exe", "com", "bat", "conf"],
        _ => &[],
    }
}

/// Mídias compartilhadas só indicam a plataforma quando a pasta informa a
/// máquina, inclusive dentro de ZIP e 7z.
pub(crate) fn explicit_folder_media(
    folder_system: Option<&str>,
    ext: &str,
) -> Option<&'static str> {
    let (system, extensions): (&str, &[&str]) = match folder_system? {
        "c128" => (
            "c128",
            &[
                "d64", "d71", "d80", "d81", "d82", "g64", "g41", "x64", "t64", "tap", "prg", "p00",
                "crt", "bin", "nib", "nbz", "d2m", "d4m", "m3u",
            ],
        ),
        "enterprise" => (
            "enterprise",
            &[
                "img", "dsk", "tap", "dtf", "com", "trn", "128", "bas", "cas", "cdt", "tzx",
            ],
        ),
        "apple_ii" => ("apple_ii", APPLE_II_DISK_EXTS),
        _ => return crate::libretro_platforms::folder_media(folder_system, ext),
    };
    extensions
        .iter()
        .any(|candidate| ext.eq_ignore_ascii_case(candidate))
        .then_some(system)
}

/// Pasta do sistema no servidor de thumbnails da libretro
/// (`thumbnails.libretro.com`). `None` = sem cobertura conhecida. Nomes
/// conferidos contra os repositórios do org `libretro-thumbnails` no GitHub
/// (o `_` do nome do repo é o espaço da pasta real) — não de memória.
fn libretro_thumbnail_system(system_id: &str) -> Option<&'static str> {
    Some(match system_id {
        "nes" => "Nintendo - Nintendo Entertainment System",
        "snes" => "Nintendo - Super Nintendo Entertainment System",
        "gb" => "Nintendo - Game Boy",
        "gbc" => "Nintendo - Game Boy Color",
        "gba" => "Nintendo - Game Boy Advance",
        "n64" => "Nintendo - Nintendo 64",
        "gamecube" => "Nintendo - GameCube",
        "wii" => "Nintendo - Wii",
        "vb" => "Nintendo - Virtual Boy",
        "megadrive" => "Sega - Mega Drive - Genesis",
        "mastersystem" => "Sega - Master System - Mark III",
        "gamegear" => "Sega - Game Gear",
        "sega32x" => "Sega - 32X",
        "saturn" => "Sega - Saturn",
        "dreamcast" => "Sega - Dreamcast",
        "naomi" => "Sega - Naomi",
        "atomiswave" => "Atomiswave",
        "segacd" => "Sega - Mega-CD - Sega CD",
        "neogeocd" => "SNK - Neo Geo CD",
        "neogeo" => "SNK - Neo Geo",
        "cdi" => "Philips - CD-i",
        "pcengine" => "NEC - PC Engine - TurboGrafx 16",
        "pcenginecd" => "NEC - PC Engine CD - TurboGrafx-CD",
        "pcfx" => "NEC - PC-FX",
        "atari2600" => "Atari - 2600",
        "atari7800" => "Atari - 7800",
        "lynx" => "Atari - Lynx",
        "wonderswan" => "Bandai - WonderSwan",
        "ngp" => "SNK - Neo Geo Pocket",
        "coleco" => "Coleco - ColecoVision",
        "intellivision" => "Mattel - Intellivision",
        "3do" => "The 3DO Company - 3DO",
        "psx" => "Sony - PlayStation",
        "ps2" => "Sony - PlayStation 2",
        "psp" => "Sony - PlayStation Portable",
        "nds" => "Nintendo - Nintendo DS",
        "sg1000" => "Sega - SG-1000",
        "supergrafx" => "NEC - PC Engine SuperGrafx",
        "atari5200" => "Atari - 5200",
        "atari8bit" => "Atari - 8-bit Family",
        "atarist" => "Atari - ST",
        "jaguar" => "Atari - Jaguar",
        "pokemini" => "Nintendo - Pokemon Mini",
        "supervision" => "Watara - Supervision",
        "msx" => "Microsoft - MSX",
        "vectrex" => "GCE - Vectrex",
        "odyssey2" => "Magnavox - Odyssey2",
        "c64" => "Commodore - 64",
        "amiga" => "Commodore - Amiga",
        "x68000" => "Sharp - X68000",
        "zxspectrum" => "Sinclair - ZX Spectrum",
        "amstradcpc" => "Amstrad - CPC",
        "dos" => "DOS",
        "scummvm" => "ScummVM",
        // "arcade": sem cobertura de boxart 1:1 (MAME/FBNeo são sets separados
        // no thumbnails.libretro.com, não um sistema único) — fica sem, o
        // frontend já cai nas iniciais no `onerror`.
        _ => return None,
    })
}

/// Convenção de nome de arquivo da libretro: alguns caracteres viram `_`.
fn sanitize_thumb_name(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '&' | '*' | '/' | ':' | '`' | '<' | '>' | '?' | '\\' | '|' => '_',
            _ => c,
        })
        .collect()
}

fn percent_encode(s: &str) -> String {
    s.bytes()
        .flat_map(|b| {
            if b.is_ascii_alphanumeric()
                || matches!(b, b'-' | b'_' | b'.' | b'(' | b')' | b'!' | b',')
            {
                vec![b as char]
            } else {
                format!("%{b:02X}").chars().collect()
            }
        })
        .collect()
}

/// URL do boxart da libretro pra `(system_id, título da ROM)`. O título deve
/// ser o nome do arquivo sem extensão (ex: `Super Mario Bros. (World)`); casa
/// melhor se as ROMs seguem a nomenclatura No-Intro. `None` se o sistema não
/// tem cobertura. Não faz requisição — o `<img>` do frontend carrega (e cai
/// num placeholder no `onerror`).
pub fn libretro_boxart_url(system_id: &str, rom_title: &str) -> Option<String> {
    let sys = libretro_thumbnail_system(system_id)?;
    Some(format!(
        "https://thumbnails.libretro.com/{}/Named_Boxarts/{}.png",
        percent_encode(sys),
        percent_encode(&sanitize_thumb_name(rom_title)),
    ))
}

/// Pastas candidatas em `libretro-database/cht/<Sistema>` para um `system_id`
/// do ReEmu (levando em conta a extensão da ROM quando um mesmo `system_id`
/// agrupa duas variantes, como `.wsc` em `wonderswan`, `.ngc` em `ngp` e
/// `.fds` em `nes`).
pub fn libretro_cht_systems(system_id: &str, rom_ext: Option<&str>) -> &'static [&'static str] {
    let ext = rom_ext.unwrap_or_default();
    match system_id {
        "nes" if ext.eq_ignore_ascii_case("fds") => &[
            "Nintendo - Family Computer Disk System",
            "Nintendo - Nintendo Entertainment System",
        ],
        "nes" => &[
            "Nintendo - Nintendo Entertainment System",
            "Nintendo - Family Computer Disk System",
        ],
        "snes" => &["Nintendo - Super Nintendo Entertainment System"],
        "gb" => &["Nintendo - Game Boy"],
        "gbc" => &["Nintendo - Game Boy Color"],
        "gba" => &["Nintendo - Game Boy Advance"],
        "n64" => &["Nintendo - Nintendo 64"],
        "vb" => &["Nintendo - Virtual Boy"],
        "nds" => &["Nintendo - Nintendo DS"],
        "pokemini" => &["Nintendo - Pokemon Mini"],
        "megadrive" => &["Sega - Mega Drive - Genesis"],
        "mastersystem" => &["Sega - Master System - Mark III"],
        "gamegear" => &["Sega - Game Gear"],
        "sega32x" => &["Sega - 32X"],
        "segacd" => &["Sega - Mega-CD - Sega CD"],
        "saturn" => &["Sega - Saturn"],
        "dreamcast" => &["Sega - Dreamcast"],
        "sg1000" => &["Sega - SG-1000"],
        "psx" => &["Sony - PlayStation"],
        "ps2" => &["Sony - PlayStation 2"],
        "psp" => &["Sony - PlayStation Portable"],
        "pcengine" => &["NEC - PC Engine - TurboGrafx 16"],
        "pcenginecd" => &["NEC - PC Engine CD - TurboGrafx-CD"],
        "supergrafx" => &["NEC - PC Engine SuperGrafx"],
        "pcfx" => &["NEC - PC-FX"],
        "atari2600" => &["Atari - 2600"],
        "atari5200" => &["Atari - 5200"],
        "atari7800" => &["Atari - 7800"],
        "atari8bit" => &["Atari - 8-bit", "Atari - 8-bit Family"],
        "atarist" => &["Atari - ST"],
        "jaguar" => &["Atari - Jaguar"],
        "lynx" => &["Atari - Lynx"],
        "wonderswan" if ext.eq_ignore_ascii_case("wsc") => {
            &["Bandai - WonderSwan Color", "Bandai - WonderSwan"]
        }
        "wonderswan" => &["Bandai - WonderSwan", "Bandai - WonderSwan Color"],
        "ngp" if ext.eq_ignore_ascii_case("ngc") => {
            &["SNK - Neo Geo Pocket Color", "SNK - Neo Geo Pocket"]
        }
        "ngp" => &["SNK - Neo Geo Pocket", "SNK - Neo Geo Pocket Color"],
        "neogeocd" => &["SNK - Neo Geo CD"],
        "coleco" => &["Coleco - ColecoVision"],
        "intellivision" => &["Mattel - Intellivision"],
        "3do" => &["The 3DO Company - 3DO"],
        "cdi" => &["Philips - CD-i"],
        "supervision" => &["Watara - Supervision"],
        "msx" => &["Microsoft - MSX", "Microsoft - MSX2"],
        "vectrex" => &["GCE - Vectrex"],
        "c64" => &["Commodore - 64"],
        "amiga" => &["Commodore - Amiga"],
        "zxspectrum" => &["Sinclair - ZX Spectrum"],
        "amstradcpc" => &["Amstrad - CPC"],
        "dos" => &["DOS"],
        "arcade" => &["FBNeo - Arcade Games", "MAME"],
        _ => &[],
    }
}

/// Codifica segmento de URL de `libretro-database` (`cht/<Sistema>/<Jogo>.cht`).
pub fn libretro_cht_url(system_folder: &str, game_stem: &str) -> String {
    format!(
        "https://raw.githubusercontent.com/libretro/libretro-database/master/cht/{}/{}.cht",
        percent_encode(system_folder),
        percent_encode(game_stem),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxart_url_shape() {
        let u = libretro_boxart_url("nes", "Super Mario Bros. (World)").unwrap();
        assert_eq!(
            u,
            "https://thumbnails.libretro.com/Nintendo%20-%20Nintendo%20Entertainment%20System/Named_Boxarts/Super%20Mario%20Bros.%20(World).png"
        );
        assert!(libretro_boxart_url("arcade", "whatever").is_none());
        // caracteres proibidos viram _
        assert!(libretro_boxart_url("snes", "Tom & Jerry")
            .unwrap()
            .contains("Tom%20_%20Jerry"));
    }

    #[test]
    fn new_disc_systems_have_boxart_coverage() {
        for sys in ["psx", "ps2", "saturn", "dreamcast", "psp"] {
            assert!(
                libretro_boxart_url(sys, "Game").is_some(),
                "esperava cobertura de thumbnail pra {sys}"
            );
        }
    }

    #[test]
    fn maps_common_extensions() {
        assert_eq!(system_for_extension("nes"), Some("nes"));
        assert_eq!(system_for_extension("SFC"), Some("snes"));
        assert_eq!(system_for_extension("gba"), Some("gba"));
        assert_eq!(system_for_extension("md"), Some("megadrive"));
        assert_eq!(system_for_extension("vb"), Some("vb"));
        assert_eq!(system_for_extension("a78"), Some("atari7800"));
        assert_eq!(system_for_extension("col"), Some("coleco"));
        assert_eq!(system_for_extension("int"), Some("intellivision"));
        assert_eq!(system_for_extension("iso"), Some("disc")); // fallback genérico
        assert_eq!(system_for_extension("gdi"), Some("dreamcast")); // GD-ROM
        assert_eq!(system_for_extension("cdi"), Some("dreamcast"));
        assert_eq!(system_for_extension("pbp"), Some("psp"));
        assert_eq!(system_for_extension("xyz"), None);
    }

    #[test]
    fn ambiguous_disc_exts_resolve_to_a_disc_system() {
        // toda extensão de disco cai num sistema de disco conhecido (genérico
        // `disc`, ou já específico quando a extensão não é de fato ambígua).
        const DISC_SYSTEMS: &[&str] = &["disc", "dreamcast", "psp"];
        for ext in AMBIGUOUS_DISC_EXTS {
            let sys = system_for_extension(ext).unwrap_or("?");
            assert!(DISC_SYSTEMS.contains(&sys), "{ext} -> {sys}");
        }
    }

    #[test]
    fn folder_name_disambiguates_disc_systems() {
        assert_eq!(system_from_folder_name("psx"), Some("psx"));
        assert_eq!(system_from_folder_name("PlayStation"), Some("psx"));
        assert_eq!(system_from_folder_name("ps1"), Some("psx"));
        assert_eq!(system_from_folder_name("Saturn"), Some("saturn"));
        assert_eq!(system_from_folder_name("dreamcast"), Some("dreamcast"));
        assert_eq!(system_from_folder_name("dc"), Some("dreamcast"));
        assert_eq!(system_from_folder_name("naomi"), Some("naomi"));
        assert_eq!(system_from_folder_name("atomiswave"), Some("atomiswave"));
        assert_eq!(system_from_folder_name("neogeocd"), Some("neogeocd"));
        assert_eq!(system_from_folder_name("psp"), Some("psp"));
        assert_eq!(system_from_folder_name("segacd"), Some("segacd"));
        assert_eq!(system_from_folder_name("not-a-system"), None);
    }

    /// Sistemas do catálogo com uma pasta confirmada no libretro-thumbnails.
    const CATALOG_SYSTEMS: &[&str] = &[
        "nds",
        "sg1000",
        "supergrafx",
        "atari5200",
        "atari8bit",
        "atarist",
        "jaguar",
        "pokemini",
        "supervision",
        "msx",
        "vectrex",
        "odyssey2",
        "c64",
        "amiga",
        "x68000",
        "zxspectrum",
        "amstradcpc",
        "dos",
        "scummvm",
    ];

    #[test]
    fn catalog_systems_are_recognized_and_have_boxart() {
        for sys in CATALOG_SYSTEMS {
            assert_eq!(system_from_folder_name(sys), Some(*sys), "pasta {sys}");
            assert!(libretro_boxart_url(sys, "Game").is_some(), "capa {sys}");
        }
    }

    #[test]
    fn maps_catalog_system_extensions() {
        assert_eq!(system_for_extension("nds"), Some("nds"));
        assert_eq!(system_for_extension("sg"), Some("sg1000"));
        assert_eq!(system_for_extension("sgx"), Some("supergrafx"));
        assert_eq!(system_for_extension("pce"), Some("pcengine"));
        assert_eq!(system_for_extension("a52"), Some("atari5200"));
        assert_eq!(system_for_extension("xex"), Some("atari8bit"));
        assert_eq!(system_for_extension("msa"), Some("atarist"));
        assert_eq!(system_for_extension("stx"), Some("atarist"));
        assert_eq!(system_for_extension("j64"), Some("jaguar"));
        assert_eq!(system_for_extension("min"), Some("pokemini"));
        assert_eq!(system_for_extension("sv"), Some("supervision"));
        assert_eq!(system_for_extension("mx2"), Some("msx"));
        assert_eq!(system_for_extension("vec"), Some("vectrex"));
        assert_eq!(system_for_extension("d64"), Some("c64"));
        assert_eq!(system_for_extension("adf"), Some("amiga"));
        assert_eq!(system_for_extension("tzx"), Some("zxspectrum"));
        assert_eq!(system_for_extension("cdt"), Some("amstradcpc"));
        assert_eq!(system_for_extension("scummvm"), Some("scummvm"));
        assert_eq!(system_for_extension("dirksimple"), Some("laserdisc"));
        assert_eq!(system_for_extension("dosz"), Some("dos"));
    }

    #[test]
    fn generic_exts_never_recognized_without_folder() {
        for sys in CATALOG_SYSTEMS {
            for ext in folder_only_exts(sys) {
                assert_eq!(system_for_extension(ext), None, "{sys}: .{ext}");
            }
        }
        assert_eq!(system_for_extension("ogv"), None);
    }

    #[test]
    fn folder_name_recognizes_arcade_aliases() {
        for alias in [
            "arcade",
            "mame",
            "fbneo",
            "FBA",
            "neogeo",
            "cps2",
            "CPS-1",
            "CPS 3",
            "Neo-Geo",
            "fbalpha",
            "mame2003-plus",
            "MAME 2003-Plus",
            "fba2012",
        ] {
            assert_eq!(system_from_folder_name(alias), Some("arcade"), "{alias}");
        }
    }

    #[test]
    fn arcade_board_uses_the_nearest_explicit_folder() {
        use std::path::Path;

        for (path, board) in [
            ("ROMs/CPS-1/USA/game.zip", Some("cps1")),
            ("ROMs/Arcade/cps2/game.zip", Some("cps2")),
            ("ROMs/CPS1/CPS 3/game.zip", Some("cps3")),
            ("ROMs/Neo Geo/game.zip", Some("neogeo")),
            ("ROMs/IGS PGM/game.zip", Some("pgm")),
            ("ROMs/Midway/game.zip", Some("midway")),
            ("ROMs/Neo Geo CD/game.zip", None),
            ("ROMs/FBNeo/cps2.zip", None),
        ] {
            assert_eq!(arcade_board_from_path(Path::new(path)), board, "{path}");
        }
    }

    #[test]
    fn library_variants_preserve_the_canonical_system() {
        use std::path::Path;
        for (system, path, ext, expected) in [
            ("nes", "ROMs/NES/game.zip", "fds", Some("fds")),
            ("snes", "ROMs/SNES/game.zip", "bs", Some("satellaview")),
            ("snes", "ROMs/SNES/game.st", "st", Some("sufamiturbo")),
            ("atarist", "ROMs/Atari ST/game.st", "st", None),
            ("msx", "ROMs/MSX/game.mx2", "mx2", Some("msx2")),
            ("msx", "ROMs/MSX/game.mx1", "mx1", Some("msx1")),
            ("msx", "ROMs/MSX2+/game.rom", "rom", Some("msx2plus")),
            ("msx", "ROMs/MSX turbo R/game.dsk", "dsk", Some("msxturbor")),
            (
                "wonderswan",
                "ROMs/WS/game.zip",
                "wsc",
                Some("wonderswancolor"),
            ),
            ("wonderswan", "ROMs/WS/game.ws", "ws", None),
            ("naomi", "ROMs/NAOMI/naomi2.zip", "zip", None),
            (
                "naomi",
                "ROMs/SEGA NAOMI 2/Japan/game.zip",
                "zip",
                Some("naomi2"),
            ),
            (
                "atomiswave",
                "ROMs/NAOMI 2/Atomiswave/game.zip",
                "zip",
                None,
            ),
        ] {
            assert_eq!(
                library_system_variant(system, Path::new(path), ext),
                expected,
                "{path}"
            );
        }
    }
}
