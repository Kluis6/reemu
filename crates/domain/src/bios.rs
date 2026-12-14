//! Arquivos de sistema (BIOS) que alguns cores libretro exigem ou aceitam
//! opcionalmente, além da ROM em si. Tabela pura — sem I/O; quem confere o
//! que está de fato no disco é o adapter (`apps/desktop/src-tauri/src/bios.rs`).
//!
//! Convenção de pasta = a mesma do RetroArch: os arquivos ficam em
//! `<system_dir>/[subfolder/]<filename>`, onde `system_dir` é o que o core lê
//! via `RETRO_ENVIRONMENT_GET_SYSTEM_DIRECTORY`.
//!
//! Nomes de arquivo e MD5 conferidos em `docs.libretro.com/library/<core>/`
//! (não de memória — ver `docs/ai-context/REFERENCES.md`): Beetle PSX,
//! Kronos (Saturn), Flycast (Dreamcast), FBNeo, Genesis Plus GX + PicoDrive
//! (Sega CD), Beetle PCE Fast (PC Engine CD), Beetle PC-FX. Os nomes também
//! batem com as strings dos próprios `.so` desses cores. Amiga (PUAE), Atari
//! 5200/8-bit (atari800 + a5200), MSX (fMSX) e DS (melonDS/DeSmuME) foram
//! conferidos nos mesmos docs E nos `firmwareN_path`/`firmwareN_opt` do
//! `libretro-core-info` (o a5200 e o melonDS DS não têm página nos docs).
//!
//! `required` só é `true` quando TODOS os cores do sistema no catálogo
//! exigem o arquivo — o `RomDetail` avisa quando falta um obrigatório, e um
//! aviso falso pra quem usa o outro core confunde mais do que ajuda. O
//! requisito de um core específico é consultado por
//! `bios_required_for_core`.
//!
//! PSP não entra aqui: o PPSSPP não usa BIOS, e sim a pasta `assets` do
//! projeto PPSSPP (GPL) em `<system_dir>/PPSSPP/` — outro tipo de coisa.

/// Um arquivo de sistema esperado por um core, pra um `system_id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BiosFile {
    pub filename: &'static str,
    /// Subpasta dentro de `system_dir` (ex: `"dc"`, `"kronos"`, `"fbneo"`).
    /// `None` = direto na raiz de `system_dir`.
    pub subfolder: Option<&'static str>,
    /// MD5s aceitos (qualquer um vale — cores diferentes documentam
    /// revisões diferentes do mesmo arquivo, ex: `bios_CD_U.bin`). Vazio =
    /// só confere presença (ex: arcade, onde cada jogo pede um BIOS
    /// diferente).
    pub md5: &'static [&'static str],
    /// O core recusa rodar sem isso (`true`) ou tem fallback HLE (`false`).
    pub required: bool,
    /// Região/variante ou observação (mostrado na UI).
    pub note: &'static str,
    /// Não vazio = entrada "qualquer um destes": vários dumps equivalentes
    /// (nome, MD5) na pasta `subfolder`, e basta um (o PS2: qualquer BIOS em
    /// `pcsx2/bios/`). `filename` vira só a chave da entrada (`"*"`).
    pub any_of: &'static [(&'static str, &'static str)],
}

const PSX: &[BiosFile] = &[
    BiosFile {
        filename: "scph5500.bin",
        subfolder: None,
        md5: &["8dd7d5296a650fac7319bce665a6a53c"],
        required: false,
        note: "NTSC-J (Japão) — Beetle PSX cai pro OpenBIOS embutido se faltar",
        any_of: &[],
    },
    BiosFile {
        filename: "scph5501.bin",
        subfolder: None,
        md5: &["490f666e1afb15b7362b406ed1cea246"],
        required: false,
        note: "NTSC-U (EUA) — Beetle PSX cai pro OpenBIOS embutido se faltar",
        any_of: &[],
    },
    BiosFile {
        filename: "scph5502.bin",
        subfolder: None,
        md5: &["32736f17079d0b2b7024407c39bd3050"],
        required: false,
        note: "PAL (Europa) — Beetle PSX cai pro OpenBIOS embutido se faltar",
        any_of: &[],
    },
];

const SATURN: &[BiosFile] = &[BiosFile {
    filename: "saturn_bios.bin",
    subfolder: Some("kronos"),
    md5: &["af5828fdff51384f99b3c4926be27762"],
    required: true,
    note: "Kronos NÃO faz HLE — precisa de um BIOS real de Saturn pra rodar",
    any_of: &[],
}];

const DREAMCAST: &[BiosFile] = &[BiosFile {
    filename: "dc_boot.bin",
    subfolder: Some("dc"),
    md5: &["e10c53c2f8b90bab96ead2d368858623"],
    required: false,
    note: "Flycast tem opção \"Enable HLE BIOS\" — roda sem, com menos precisão",
    any_of: &[],
}];

/// NAOMI / NAOMI 2 no Flycast: BIOS do MAME em `dc/` (docs.libretro.com,
/// library/flycast — "BIOS from MAME"). Opcionais pra Dreamcast, mas o jogo
/// de NAOMI não roda sem a da placa; as de jogo específico só valem pra ele.
/// Sem MD5: os sets do MAME variam de versão.
const NAOMI: &[BiosFile] = &[
    BiosFile {
        filename: "naomi.zip",
        subfolder: Some("dc"),
        md5: &[],
        required: true,
        note: "BIOS da placa NAOMI (set do MAME) — os jogos de NAOMI não rodam sem",
        any_of: &[],
    },
    BiosFile {
        filename: "naomi2.zip",
        subfolder: Some("dc"),
        md5: &[],
        required: false,
        note: "BIOS da NAOMI 2 (set do MAME) — só pros jogos de NAOMI 2",
        any_of: &[],
    },
    BiosFile {
        filename: "hod2bios.zip",
        subfolder: Some("dc"),
        md5: &[],
        required: false,
        note: "BIOS própria de The House of the Dead 2",
        any_of: &[],
    },
    BiosFile {
        filename: "f355bios.zip",
        subfolder: Some("dc"),
        md5: &[],
        required: false,
        note: "BIOS de Ferrari F355 Challenge (twin/deluxe)",
        any_of: &[],
    },
    BiosFile {
        filename: "f355dlx.zip",
        subfolder: Some("dc"),
        md5: &[],
        required: false,
        note: "BIOS de Ferrari F355 Challenge (deluxe)",
        any_of: &[],
    },
    BiosFile {
        filename: "airlbios.zip",
        subfolder: Some("dc"),
        md5: &[],
        required: false,
        note: "BIOS de Airline Pilots (deluxe)",
        any_of: &[],
    },
];

const ATOMISWAVE: &[BiosFile] = &[BiosFile {
    filename: "awbios.zip",
    subfolder: Some("dc"),
    md5: &[],
    required: true,
    note: "BIOS da placa Atomiswave (set do MAME) — os jogos não rodam sem",
    any_of: &[],
}];

const NEOGEO: &[BiosFile] = &[
    BiosFile {
        filename: "aes.zip",
        subfolder: None,
        md5: &[],
        required: false,
        note: "Geolith — BIOS na raiz de sistema para o modo AES (console)",
        any_of: &[],
    },
    BiosFile {
        filename: "neogeo.zip",
        subfolder: None,
        md5: &[],
        required: false,
        note: "Geolith — BIOS na raiz de sistema para os modos MVS e Universe BIOS",
        any_of: &[],
    },
    BiosFile {
        filename: "irrmaze.zip",
        subfolder: None,
        md5: &[],
        required: false,
        note: "Geolith — BIOS de trackball para The Irritating Maze",
        any_of: &[],
    },
];

const NEOGEO_CD: &[BiosFile] = &[
    BiosFile {
        filename: "neocd.zip",
        subfolder: None,
        md5: &[],
        required: false,
        note: "Geolith — BIOS para os modelos Neo Geo CD Front Loader e Top Loader",
        any_of: &[],
    },
    BiosFile {
        filename: "neocdz.zip",
        subfolder: None,
        md5: &[],
        required: false,
        note: "Geolith — BIOS de CDZ e dados usados pelos outros modelos Neo Geo CD",
        any_of: &[],
    },
];

const ARCADE: &[BiosFile] = &[
    BiosFile {
        filename: "neogeo.zip",
        subfolder: Some("fbneo"),
        md5: &[],
        required: false,
        note: "BIOS de Neo Geo (MVS/AES) usada pelo FBNeo. No FB Alpha 2012 Neo Geo, mantenha o ZIP da BIOS junto aos jogos quando ela vier separada.",
        any_of: &[],
    },
    BiosFile {
        filename: "neocdz.zip",
        subfolder: Some("fbneo"),
        md5: &[],
        required: false,
        note: "Neo Geo CD — precisa também do neogeo.zip",
        any_of: &[],
    },
    BiosFile {
        filename: "coleco.zip",
        subfolder: Some("fbneo"),
        md5: &[],
        required: false,
        note: "ColecoVision via FBNeo",
        any_of: &[],
    },
    BiosFile {
        filename: "pgm.zip",
        subfolder: Some("fbneo"),
        md5: &[],
        required: false,
        note: "PGM System (IGS) via FBNeo",
        any_of: &[],
    },
    BiosFile {
        filename: "decocass.zip",
        subfolder: Some("fbneo"),
        md5: &[],
        required: false,
        note: "DECO Cassette System via FBNeo",
        any_of: &[],
    },
    BiosFile {
        filename: "fdsbios.zip",
        subfolder: Some("fbneo"),
        md5: &[],
        required: false,
        note: "Famicom Disk System via FBNeo",
        any_of: &[],
    },
];

const SEGA_CD: &[BiosFile] = &[
    BiosFile {
        filename: "bios_CD_U.bin",
        subfolder: None,
        // 1º: Genesis Plus GX; 2º: PicoDrive — revisões diferentes, as duas
        // documentadas como válidas.
        md5: &[
            "854b9150240a198070150e4566ae1290",
            "2efd74e3232ff260e371b99f84024f7f",
        ],
        required: false,
        note: "Sega CD (EUA) — obrigatório pros jogos dos EUA",
        any_of: &[],
    },
    BiosFile {
        filename: "bios_CD_E.bin",
        subfolder: None,
        md5: &["e66fa1dc5820d254611fdcdba0662372"],
        required: false,
        note: "Mega-CD (Europa) — obrigatório pros jogos europeus",
        any_of: &[],
    },
    BiosFile {
        filename: "bios_CD_J.bin",
        subfolder: None,
        md5: &["278a9397d192149e84e820ac621a8edd"],
        required: false,
        note: "Mega-CD (Japão) — obrigatório pros jogos japoneses",
        any_of: &[],
    },
];

const PC_ENGINE_CD: &[BiosFile] = &[
    BiosFile {
        filename: "syscard3.pce",
        subfolder: None,
        md5: &["38179df8f4ac870017db21ebcbf53114"],
        required: true,
        note: "Super CD-ROM² System 3.x — o padrão dos cores Beetle PCE",
        any_of: &[],
    },
    BiosFile {
        filename: "syscard2.pce",
        subfolder: None,
        md5: &[],
        required: false,
        note: "CD-ROM² System 2.x — alternativa (opção \"CD BIOS\" do core)",
        any_of: &[],
    },
    BiosFile {
        filename: "syscard1.pce",
        subfolder: None,
        md5: &[],
        required: false,
        note: "CD-ROM² System 1.x — alternativa (opção \"CD BIOS\" do core)",
        any_of: &[],
    },
    BiosFile {
        filename: "gexpress.pce",
        subfolder: None,
        md5: &[],
        required: false,
        note: "Game Express CD Card — só pros jogos da Games Express",
        any_of: &[],
    },
];

const PC_FX: &[BiosFile] = &[BiosFile {
    filename: "pcfx.rom",
    subfolder: None,
    md5: &["08e36edbea28a017f79f8d4f7ff9b6d7"],
    required: true,
    note: "BIOS v1.00 — o Beetle PC-FX não roda sem",
    any_of: &[],
}];

const GAMECUBE: &[BiosFile] = &[
    BiosFile {
        filename: "USA/IPL.bin",
        subfolder: Some("dolphin-emu/Sys/GC"),
        md5: &[
            "b17148254a5799684c7d783206504926",
            "fc924a7c879b661abc37cec4f018fdf3",
        ],
        required: false,
        note: "IPL NTSC-U (EUA) - opcional; util para fontes do sistema e abertura do GameCube",
        any_of: &[],
    },
    BiosFile {
        filename: "EUR/IPL.bin",
        subfolder: Some("dolphin-emu/Sys/GC"),
        md5: &[
            "db92574caab77a7ec99d4605fd6f2450",
            "339848a0b7c2124cf155276c1e79cbd0",
        ],
        required: false,
        note: "IPL PAL (Europa) - opcional; util para fontes do sistema e abertura do GameCube",
        any_of: &[],
    },
    BiosFile {
        filename: "JAP/IPL.bin",
        subfolder: Some("dolphin-emu/Sys/GC"),
        md5: &[
            "b17148254a5799684c7d783206504926",
            "fc924a7c879b661abc37cec4f018fdf3",
        ],
        required: false,
        note: "IPL NTSC-J (Japao) - opcional; util para fontes do sistema e abertura do GameCube",
        any_of: &[],
    },
];

const TRIFORCE: &[BiosFile] = &[BiosFile {
    filename: "segaboot.gcm",
    subfolder: Some("dolphin-emu/Sys/Triforce"),
    md5: &["e35756db213e6521cd72dbaa68202f42"],
    required: false,
    note: "Menu de serviço do Triforce. Importe o segaboot.gcm ou a ISO de Virtua Striker 4.",
    any_of: &[],
}];

const AMIGA: &[BiosFile] = &[
    BiosFile {
        filename: "kick34005.A500",
        subfolder: None,
        md5: &["82a21c1890cae844b3df741f2762d48d"],
        required: false,
        note: "Kickstart 1.3 (A500) — o da maioria dos jogos. PUAE usa AROS embutido se faltar",
        any_of: &[],
    },
    BiosFile {
        filename: "kick37175.A500",
        subfolder: None,
        md5: &["dc10d7bdd1b6f450773dfb558477c230"],
        required: false,
        note: "Kickstart 2.04 (A500+)",
        any_of: &[],
    },
    BiosFile {
        filename: "kick40063.A600",
        subfolder: None,
        md5: &["e40a5dfb3d017ba8779faba30cbd1c8e"],
        required: false,
        note: "Kickstart 3.1 (A600)",
        any_of: &[],
    },
    BiosFile {
        filename: "kick40068.A1200",
        subfolder: None,
        md5: &["646773759326fbac3b2311fd8c8793ee"],
        required: false,
        note: "Kickstart 3.1 (A1200) — jogos AGA",
        any_of: &[],
    },
    BiosFile {
        filename: "kick40060.CD32",
        subfolder: None,
        // KS sozinho ou KS + extended num arquivo só — os docs listam os dois
        md5: &[
            "5f8924d013dd57a89cf349f4cdedc6b1",
            "f2f241bf094168cfb9e7805dc2856433",
        ],
        required: false,
        note: "Kickstart 3.1 do CD32 (sozinho ou já combinado com o extended)",
        any_of: &[],
    },
    BiosFile {
        filename: "kick40060.CD32.ext",
        subfolder: None,
        md5: &["bb72565701b1b6faece07d68ea5da639"],
        required: false,
        note: "CD32 extended ROM (dispensável se o kick40060.CD32 já é o combinado)",
        any_of: &[],
    },
];
const ATARI_5200: &[BiosFile] = &[BiosFile {
    filename: "5200.rom",
    subfolder: None,
    md5: &["281f20ea4320404ec820fb7ec0693b38"],
    required: false,
    note: "atari800 exige; o a5200 roda sem",
    any_of: &[],
}];
const ATARI_ST: &[BiosFile] = &[BiosFile {
    filename: "tos.img",
    subfolder: None,
    md5: &[
        "c1c57ce48e8ee4135885cee9e63a68a2", // Atari TOS 1.02 US
        "693255fbec212bde1d0054a94d6ffb28", // EmuTOS 1.4, ST/US, 192 KiB
    ],
    required: false,
    note: "Hatari e Hatari 2014 exigem TOS. O hatariB inclui EmuTOS",
    any_of: &[],
}];
pub const X68000_IPL_NAMES: &[&str] =
    &["iplrom.dat", "iplrom30.dat", "iplromco.dat", "iplromxv.dat"];
pub const X68000_FONT_NAMES: &[&str] = &["cgrom.dat", "cgrom.tmp"];
pub const X68000_IPL_SIZE: u64 = 131_072;
pub const X68000_FONT_SIZE: u64 = 786_432;
const X68000: &[BiosFile] = &[
    BiosFile {
        filename: "iplrom.dat",
        subfolder: Some("keropi"),
        md5: &["7fd4caabac1d9169e289f0f7bbf71d8e"],
        required: true,
        note: "IPL do PX68k. Também pode usar uma das revisões alternativas",
        any_of: &[],
    },
    BiosFile {
        filename: "cgrom.dat",
        subfolder: Some("keropi"),
        md5: &[
            "cb0a5cfcf7247a7eab74bb2716260269", // CGROM original
            "ed8956b00f1847f93b566ce9d41aef4d", // Shinonome, gerado pelo WebX68k
        ],
        required: true,
        note: "ROM de fontes do PX68k. Aceita a fonte Shinonome gerada pelo WebX68k",
        any_of: &[],
    },
    BiosFile {
        filename: "iplrom30.dat",
        subfolder: Some("keropi"),
        md5: &["f373003710ab4322642f527f567e020a"],
        required: false,
        note: "IPL alternativo do X68030",
        any_of: &[],
    },
    BiosFile {
        filename: "iplromco.dat",
        subfolder: Some("keropi"),
        md5: &["cc78d4f4900f622bd6de1aed7f52592f"],
        required: false,
        note: "IPL alternativo do X68000 Compact",
        any_of: &[],
    },
    BiosFile {
        filename: "iplromxv.dat",
        subfolder: Some("keropi"),
        md5: &["0617321daa182c3f3d6f41fd02fb3275"],
        required: false,
        note: "IPL alternativo do X68000 XVI",
        any_of: &[],
    },
];
const ATARI_8BIT: &[BiosFile] = &[
    BiosFile {
        filename: "ATARIXL.ROM",
        subfolder: None,
        md5: &["06daac977823773a3eea3422fd26a703"],
        required: false,
        note: "OS do Atari XL/XE — o atari800 pede pra jogos de XL/XE",
        any_of: &[],
    },
    BiosFile {
        filename: "ATARIBAS.ROM",
        subfolder: None,
        md5: &["0bac0c6a50104045d902df4503a4c30b"],
        required: false,
        note: "Interpretador BASIC",
        any_of: &[],
    },
    BiosFile {
        filename: "ATARIOSA.ROM",
        subfolder: None,
        md5: &["eb1f32f5d9f382db1bbfb8d7f9cb343a"],
        required: false,
        note: "OS do Atari 400/800 (PAL)",
        any_of: &[],
    },
    BiosFile {
        filename: "ATARIOSB.ROM",
        subfolder: None,
        md5: &["a3e8d617c95d08031fe1b20d541434b2"],
        required: false,
        note: "OS do Atari 400/800 (NTSC)",
        any_of: &[],
    },
];
const MSX: &[BiosFile] = &[
    BiosFile {
        filename: "MSX.ROM",
        subfolder: None,
        md5: &["364a1a579fe5cb8dba54519bcfcdac0d"],
        required: false,
        note: "MSX1 — fMSX exige; o blueMSX usa as pastas Machines/Databases",
        any_of: &[],
    },
    BiosFile {
        filename: "MSX2.ROM",
        subfolder: None,
        md5: &["ec3a01c91f24fbddcbcab0ad301bc9ef"],
        required: false,
        note: "MSX2 — fMSX exige",
        any_of: &[],
    },
    BiosFile {
        filename: "MSX2EXT.ROM",
        subfolder: None,
        md5: &["2183c2aff17cf4297bdb496de78c2e8a"],
        required: false,
        note: "MSX2 ExtROM — fMSX exige",
        any_of: &[],
    },
    BiosFile {
        filename: "MSX2P.ROM",
        subfolder: None,
        md5: &["847cc025ffae665487940ff2639540e5"],
        required: false,
        note: "MSX2+ — fMSX exige",
        any_of: &[],
    },
    BiosFile {
        filename: "MSX2PEXT.ROM",
        subfolder: None,
        md5: &["7c8243c71d8f143b2531f01afa6a05dc"],
        required: false,
        note: "MSX2+ ExtROM — fMSX exige",
        any_of: &[],
    },
    BiosFile {
        filename: "DISK.ROM",
        subfolder: None,
        md5: &["80dcd1ad1a4cf65d64b7ba10504e8190"],
        required: false,
        note: "DiskROM/BDOS — jogos em disquete no fMSX",
        any_of: &[],
    },
];
const NDS: &[BiosFile] = &[
    BiosFile {
        filename: "bios7.bin",
        subfolder: None,
        md5: &["df692a80a5b1bc90728bc3dfc76cd948"],
        required: false,
        note: "ARM7 — melonDS tem BIOS livre embutida; DeSmuME só usa com a opção de BIOS externa",
        any_of: &[],
    },
    BiosFile {
        filename: "bios9.bin",
        subfolder: None,
        md5: &["a392174eb3e572fed6447e956bde4b25"],
        required: false,
        note: "ARM9 — mesma situação do bios7.bin",
        any_of: &[],
    },
    BiosFile {
        filename: "firmware.bin",
        subfolder: None,
        // o MD5 muda de dump pra dump (guarda configurações do console)
        md5: &[],
        required: false,
        note: "Firmware do DS — opcional; o MD5 varia por console",
        any_of: &[],
    },
];

const SNES: &[BiosFile] = &[
    BiosFile {
        filename: "BS-X.bin",
        subfolder: None,
        md5: &[
            "fed4d8242cfbed61343d53d48432aced", // Japão, rev. 1
            "4ed9648505ab33a4daec93707b16caba", // tradução DRM-Free do System.dat
        ],
        required: false,
        note: "Firmware BS-X para Satellaview",
        any_of: &[],
    },
    BiosFile {
        filename: "SufamiTurbo.sfc",
        subfolder: None,
        md5: &["d3a44ba7d42a74d3ac58cb9c14c6a5ca"],
        required: false,
        note: "Firmware Sufami Turbo para o Mesen2",
        any_of: &[],
    },
];

// As ROMs obrigatórias dependem da opção bk_model.
const BK: &[BiosFile] = &[
    BiosFile {
        filename: "MONIT10.ROM",
        subfolder: Some("bk"),
        md5: &["95f8c41c6abf7640e35a6a03cecebd01"],
        required: false,
        note: "Monitor do BK-0010 e BK-0010.01",
        any_of: &[],
    },
    BiosFile {
        filename: "FOCAL10.ROM",
        subfolder: Some("bk"),
        md5: &["5737f972e8638831ab71e9139abae052"],
        required: false,
        note: "ROM FOCAL do BK-0010",
        any_of: &[],
    },
    BiosFile {
        filename: "BASIC10.ROM",
        subfolder: Some("bk"),
        md5: &["3fa774326d75410a065659aea80252f0"],
        required: false,
        note: "ROM BASIC do BK-0010.01",
        any_of: &[],
    },
    BiosFile {
        filename: "DISK_327.ROM",
        subfolder: Some("bk"),
        md5: &["5015228eeeb238e65da8edcd1b6dfac7"],
        required: false,
        note: "Controlador de disquete dos modelos com FDD",
        any_of: &[],
    },
    BiosFile {
        filename: "B11M_BOS.ROM",
        subfolder: Some("bk"),
        md5: &["fe4627d1e3a1535874085050733263e7"],
        required: false,
        note: "ROM de sistema do BK-0011M",
        any_of: &[],
    },
    BiosFile {
        filename: "B11M_EXT.ROM",
        subfolder: Some("bk"),
        md5: &["dc52f365d56fa1951f5d35b1101b9e3f"],
        required: false,
        note: "Extensão da ROM de sistema do BK-0011M",
        any_of: &[],
    },
    BiosFile {
        filename: "BAS11M_0.ROM",
        subfolder: Some("bk"),
        md5: &["946f6f23ded03c0e26187f0b3ca75993"],
        required: false,
        note: "Primeira ROM BASIC do BK-0011M",
        any_of: &[],
    },
    BiosFile {
        filename: "BAS11M_1.ROM",
        subfolder: Some("bk"),
        md5: &["1e6637f32aa7d1de03510030cac40bcf"],
        required: false,
        note: "Segunda ROM BASIC do BK-0011M",
        any_of: &[],
    },
    BiosFile {
        filename: "TERAK.ROM",
        subfolder: Some("bk"),
        md5: &[],
        required: false,
        note: "ROM de inicialização do Terak 8510/a",
        any_of: &[],
    },
];

// O core exige o par do modelo selecionado em bbkemu_model. Os caminhos
// completos permitem importar arquivos de mesmo nome sem misturar os modelos.
const BBK: &[BiosFile] = &[
    BiosFile {
        filename: "a4980/8.BIN",
        subfolder: Some("bbkemu"),
        md5: &[],
        required: false,
        note: "ROM de fontes obrigatória para o modelo A4980 do BBKEmu",
        any_of: &[],
    },
    BiosFile {
        filename: "a4980/E.BIN",
        subfolder: Some("bbkemu"),
        md5: &[],
        required: false,
        note: "ROM do sistema obrigatória para o modelo A4980 do BBKEmu",
        any_of: &[],
    },
    BiosFile {
        filename: "a4988/8.BIN",
        subfolder: Some("bbkemu"),
        md5: &[],
        required: false,
        note: "ROM de fontes obrigatória para o modelo A4988 do BBKEmu",
        any_of: &[],
    },
    BiosFile {
        filename: "a4988/E.BIN",
        subfolder: Some("bbkemu"),
        md5: &[],
        required: false,
        note: "ROM do sistema obrigatória para o modelo A4988 do BBKEmu",
        any_of: &[],
    },
];

// https://docs.libretro.com/library/gam4980/#bios
const GAM4980: &[BiosFile] = &[
    BiosFile {
        filename: "8.BIN",
        subfolder: Some("gam4980"),
        md5: &[],
        required: true,
        note: "ROM de fontes do Longman 4980 (2 MiB)",
        any_of: &[],
    },
    BiosFile {
        filename: "E.BIN",
        subfolder: Some("gam4980"),
        md5: &[],
        required: true,
        note: "ROM do sistema do Longman 4980 (2 MiB)",
        any_of: &[],
    },
];

// np2kai: todos opcionais; sem a BIOS o core usa a BIOS própria.
const PC98: &[BiosFile] = &[
    BiosFile {
        filename: "font.bmp",
        subfolder: Some("np2kai"),
        md5: &["7da1e5b7c482d4108d22a5b09631d967"],
        required: false,
        note: "Fonte para exibir texto no np2kai",
        any_of: &[],
    },
    BiosFile {
        filename: "FONT.ROM",
        subfolder: Some("np2kai"),
        md5: &["38d32748ae49d1815b0614970849fd40"],
        required: false,
        note: "Fonte alternativa ao font.bmp",
        any_of: &[],
    },
    BiosFile {
        filename: "bios.rom",
        subfolder: Some("np2kai"),
        md5: &["cd237e16e7e77c06bb58540e9e9fca68"],
        required: false,
        note: "BIOS do PC-98; sem ela o np2kai usa a BIOS própria",
        any_of: &[],
    },
    BiosFile {
        filename: "itf.rom",
        subfolder: Some("np2kai"),
        md5: &["72ea51443070f0e9212bfc9b793ee28e"],
        required: false,
        note: "ROM ITF do PC-98",
        any_of: &[],
    },
    BiosFile {
        filename: "sound.rom",
        subfolder: Some("np2kai"),
        md5: &["524473c1a5a03b17e21d86a0408ff827"],
        required: false,
        note: "ROM da placa de som",
        any_of: &[],
    },
    BiosFile {
        filename: "2608_BD.WAV",
        subfolder: Some("np2kai"),
        md5: &["d94546e70f17fd899be8df3544ab6cbb"],
        required: false,
        note: "Amostra de bumbo do YM2608",
        any_of: &[],
    },
    BiosFile {
        filename: "2608_SD.WAV",
        subfolder: Some("np2kai"),
        md5: &["d71004351c8bbfdad53b18222c061d49"],
        required: false,
        note: "Amostra de caixa do YM2608",
        any_of: &[],
    },
    BiosFile {
        filename: "2608_TOP.WAV",
        subfolder: Some("np2kai"),
        md5: &["593cff6597ab9380d822b8f824fd2c28"],
        required: false,
        note: "Amostra de prato do YM2608",
        any_of: &[],
    },
    BiosFile {
        filename: "2608_HH.WAV",
        subfolder: Some("np2kai"),
        md5: &["08c54a0c1f774a5538a848a6665a34b4"],
        required: false,
        note: "Amostra de chimbal do YM2608",
        any_of: &[],
    },
    BiosFile {
        filename: "2608_TOM.WAV",
        subfolder: Some("np2kai"),
        md5: &["96a4ead13f364734f79b0c58af2f0e1f"],
        required: false,
        note: "Amostra de tom do YM2608",
        any_of: &[],
    },
    BiosFile {
        filename: "2608_RIM.WAV",
        subfolder: Some("np2kai"),
        md5: &["465ea0768b27da404aec45dfc501404b"],
        required: false,
        note: "Amostra de aro do YM2608",
        any_of: &[],
    },
];

// QUASI88: sem n88.rom e n88_0.rom a máquina para em HALT.
const PC88: &[BiosFile] = &[
    BiosFile {
        filename: "n88.rom",
        subfolder: Some("quasi88"),
        md5: &["4f984e04a99d56c4cfe36115415d6eb8"],
        required: true,
        note: "BIOS principal do PC-8801",
        any_of: &[],
    },
    BiosFile {
        filename: "n88_0.rom",
        subfolder: Some("quasi88"),
        md5: &["e28fe3f520bea594350ea8fb00395370"],
        required: true,
        note: "Primeira BIOS de extensão",
        any_of: &[],
    },
    BiosFile {
        filename: "n88_1.rom",
        subfolder: Some("quasi88"),
        md5: &["a8e298da7ac947669bcb1ff25cee0a83"],
        required: false,
        note: "Segunda BIOS de extensão",
        any_of: &[],
    },
    BiosFile {
        filename: "n88_2.rom",
        subfolder: Some("quasi88"),
        md5: &["9d03154fd9abfc28c4e6d4dc705e6e23"],
        required: false,
        note: "Terceira BIOS de extensão",
        any_of: &[],
    },
    BiosFile {
        filename: "n88_3.rom",
        subfolder: Some("quasi88"),
        md5: &["e1791f8154f1cdf22b576a1a365b6e1f"],
        required: false,
        note: "Quarta BIOS de extensão",
        any_of: &[],
    },
    BiosFile {
        filename: "n88n.rom",
        subfolder: Some("quasi88"),
        md5: &["2ff07b8769367321128e03924af668a0"],
        required: false,
        note: "BIOS do N-BASIC",
        any_of: &[],
    },
    BiosFile {
        filename: "disk.rom",
        subfolder: Some("quasi88"),
        md5: &["793f86784e5608352a5d7f03f03e0858"],
        required: false,
        note: "Sub-BIOS da unidade de disquete",
        any_of: &[],
    },
    BiosFile {
        filename: "n88knj1.rom",
        subfolder: Some("quasi88"),
        md5: &["d81c6d5d7ad1a4bbbd6ae22a01257603"],
        required: false,
        note: "Primeira fonte kanji",
        any_of: &[],
    },
    BiosFile {
        filename: "n88knj2.rom",
        subfolder: Some("quasi88"),
        md5: &["898a3b7b6c3326e8b2069765bca2b944"],
        required: false,
        note: "Segunda fonte kanji",
        any_of: &[],
    },
    BiosFile {
        filename: "n88jisho.rom",
        subfolder: Some("quasi88"),
        md5: &["2e548679423370262f36cbde38a22789"],
        required: false,
        note: "Dicionário kanji",
        any_of: &[],
    },
];

// X Millennium: a IPL interna procura o registro de boot no disquete.
const SHARP_X1: &[BiosFile] = &[
    BiosFile {
        filename: "IPLROM.X1",
        subfolder: Some("xmil"),
        md5: &["eeeea1cd29c6e0e8b094790ae969bfa7"],
        required: false,
        note: "IPL do X1; sem ela o core usa a IPL própria do X Millennium",
        any_of: &[],
    },
    BiosFile {
        filename: "IPLROM.X1T",
        subfolder: Some("xmil"),
        md5: &["851e4a5936f17d13f8c39a980cf00d77"],
        required: false,
        note: "Fonte 8x8 do X1",
        any_of: &[],
    },
];

// Geartowns recusa o conteúdo sem o conjunto do FM Towns Model 1/2. Os
// conjuntos UX, HR, V10 e Marty ficam em subpastas próprias de `geartowns/`.
const FM_TOWNS: &[BiosFile] = &[
    BiosFile {
        filename: "FMT_SYS.ROM",
        subfolder: Some("geartowns"),
        md5: &["feaf8c5675151e00cfe3ad27673bff29"],
        required: true,
        note: "ROM de sistema do FM Towns Model 1/2",
        any_of: &[],
    },
    BiosFile {
        filename: "FMT_DOS.ROM",
        subfolder: Some("geartowns"),
        md5: &["0585b19930d4a7f4c71bcc8a33746588"],
        required: true,
        note: "ROM do sistema operacional do FM Towns",
        any_of: &[],
    },
    BiosFile {
        filename: "FMT_FNT.ROM",
        subfolder: Some("geartowns"),
        md5: &["eb44f2093f51eb7159f03e170b13af76"],
        required: true,
        note: "ROM de fontes do FM Towns",
        any_of: &[],
    },
    BiosFile {
        filename: "FMT_DIC.ROM",
        subfolder: Some("geartowns"),
        md5: &["34847786d7de94b5d1133c956ab1d75d"],
        required: true,
        note: "ROM de dicionário do FM Towns",
        any_of: &[],
    },
    BiosFile {
        filename: "FMT_F20.ROM",
        subfolder: Some("geartowns"),
        md5: &[],
        required: false,
        note: "Fonte de 20 pontos; sem ela o core usa uma ROM vazia",
        any_of: &[],
    },
];

// Mini vMac (Mac II): sem a ROM o core roda sem imagem nenhuma. MD5 do
// `notes` do Core Info (libretro-core-info eac3a2784d42).
const MAC68K: &[BiosFile] = &[BiosFile {
    filename: "MacII.ROM",
    subfolder: None,
    md5: &["66223be1497460f1e60885eeb35e03cc"],
    required: true,
    note: "ROM do Macintosh II, obrigatória para o Mini vMac",
    any_of: &[],
}];

// x16emu: a ROM do KERNAL vem de uma versão do x16emu
// (github.com/X16Community/x16-emulator/releases) e muda a cada versão,
// por isso sem MD5.
const COMMANDER_X16: &[BiosFile] = &[BiosFile {
    filename: "rom.bin",
    subfolder: Some("x16"),
    md5: &[],
    required: true,
    note: "ROM do KERNAL do Commander X16, de uma versão do x16emu",
    any_of: &[],
}];

// Galaksija: as três são opcionais; sem elas o core usa as ROMs embutidas.
const GALAKSIJA: &[BiosFile] = &[
    BiosFile {
        filename: "CHRGEN.BIN",
        subfolder: Some("galaksija"),
        md5: &[],
        required: false,
        note: "ROM de caracteres; sem ela o core usa a embutida",
        any_of: &[],
    },
    BiosFile {
        filename: "ROM1.BIN",
        subfolder: Some("galaksija"),
        md5: &[],
        required: false,
        note: "ROM básica; sem ela o core usa a embutida",
        any_of: &[],
    },
    BiosFile {
        filename: "ROM2.BIN",
        subfolder: Some("galaksija"),
        md5: &[],
        required: false,
        note: "ROM de extensões; sem ela o core usa a embutida",
        any_of: &[],
    },
];

// FreeChaF (libretro/FreeChaF `src/libretro.c`): tenta a sl90025 (Channel F
// II) e depois a sl31253 para a primeira ROM, e a sl31254 para a segunda.
// Faltando uma delas, liga a BIOS experimental (HLE); a fumaça do ReEmu roda
// o cartucho de teste nos dois modos. MD5 do `notes` do Core Info.
const CHANNELF: &[BiosFile] = &[
    BiosFile {
        filename: "sl31253.bin",
        subfolder: None,
        md5: &["ac9804d4c0e9d07e33472e3726ed15c3"],
        required: false,
        note: "Primeira ROM da BIOS do Channel F; sem ela (e sem a sl90025) o FreeChaF usa uma BIOS experimental",
        any_of: &[],
    },
    BiosFile {
        filename: "sl31254.bin",
        subfolder: None,
        md5: &["da98f4bb3242ab80d76629021bb27585"],
        required: false,
        note: "Segunda ROM da BIOS do Channel F; sem ela o FreeChaF usa uma BIOS experimental",
        any_of: &[],
    },
    BiosFile {
        filename: "sl90025.bin",
        subfolder: None,
        md5: &["95d339631d867c8f1d15a5f2ec26069d"],
        required: false,
        note: "Primeira ROM do Channel F System II; se existir, o FreeChaF a usa no lugar da sl31253",
        any_of: &[],
    },
];

// EmuSCV: sem a BIOS o core abre e mostra só uma tela cinza (testado com o
// 0.15). MD5 do `notes` do Core Info.
const SCV: &[BiosFile] = &[BiosFile {
    filename: "upd7801g.s01",
    subfolder: None,
    md5: &["635a978fd40db9a18ee44eff449fc126"],
    required: true,
    note: "BIOS do Super Cassette Vision, obrigatória para o EmuSCV",
    any_of: &[],
}];

// HyperScanEmu (AloysHF/HyperScanEmu, `docs/Game-File-Formats.md`): os dois
// arquivos em `hyperscanemu/`, nomes exatos, conferidos só pelo tamanho. O
// core recusa o conteúdo sem eles.
const HYPERSCAN: &[BiosFile] = &[
    BiosFile {
        filename: "spg290.bin",
        subfolder: Some("hyperscanemu"),
        md5: &[],
        required: true,
        note: "ROM interna do SPG290 (32 KiB), obrigatória para o HyperScanEmu",
        any_of: &[],
    },
    BiosFile {
        filename: "hyperscan.bin",
        subfolder: Some("hyperscanemu"),
        md5: &[],
        required: true,
        note: "BIOS do HyperScan (1 MiB), obrigatória para o HyperScanEmu",
        any_of: &[],
    },
];

// FlashEm (WizzardSK/flashem-libretro, README e `flashem_libretro.info`):
// basta uma das duas boot ROMs, em `flashem/` ou na raiz. O core recusa o
// conteúdo sem nenhuma.
const VFLASH: &[BiosFile] = &[BiosFile {
    filename: "*",
    subfolder: Some("flashem"),
    md5: &[],
    required: true,
    note: "Boot ROM do V.Flash (alemã ou americana), obrigatória para o FlashEm",
    any_of: &[
        ("70004.bin", "f19e090723accb3353a7c4bef342af71"),
        ("vflash_us.bin", "60b1ef08a7f3a795d66f2cf41140901b"),
    ],
}];

// Numero (nbarkhina/numero, `libretronew.cpp`): procura `ti83se.rom`,
// `ti83plus.rom` e `ti83.rom`, nessa ordem. O Core Info marca as três como
// opcionais, mas sem nenhuma o core só mostra um aviso e o save state
// derruba o processo; o loader recusa o conteúdo nesse caso. MD5 do `notes`.
const TI83: &[BiosFile] = &[
    BiosFile {
        filename: "ti83se.rom",
        subfolder: None,
        md5: &["c6ff8204c5c81b7be34614dbbd690c8b"],
        required: false,
        note: "ROM da TI-83 Silver Edition (a recomendada); o Numero precisa de uma das três ROMs",
        any_of: &[],
    },
    BiosFile {
        filename: "ti83plus.rom",
        subfolder: None,
        md5: &["8011181f810b5ec4e9d6a03f0e14257a"],
        required: false,
        note: "ROM da TI-83 Plus; o Numero precisa de uma das três ROMs",
        any_of: &[],
    },
    BiosFile {
        filename: "ti83.rom",
        subfolder: None,
        md5: &["d4448d09bbfde687c04f9e3310e023ab"],
        required: false,
        note: "ROM da TI-83; o Numero precisa de uma das três ROMs",
        any_of: &[],
    },
];

// Mu (libretro/Mu, `libretroBuildSystem/libretro.c`): abre
// `<sistema>/<versão do Palm OS>.rom` do modelo escolhido nas opções e
// recusa o conteúdo sem ela. O padrão é o Palm m515 com o Palm OS 4.1, a
// única obrigatória no Core Info. Sem MD5 no Core Info.
const PALM_OS: &[BiosFile] = &[
    BiosFile {
        filename: "palmos41-en-m515.rom",
        subfolder: None,
        md5: &[],
        required: true,
        note: "ROM do Palm m515 (Palm OS 4.1), obrigatória para o Mu no modelo padrão",
        any_of: &[],
    },
    BiosFile {
        filename: "palmos40-en-m500.rom",
        subfolder: None,
        md5: &[],
        required: false,
        note: "ROM do Palm m500 (Palm OS 4.0), para esse modelo nas opções do Mu",
        any_of: &[],
    },
    BiosFile {
        filename: "palmos52-en-t3.rom",
        subfolder: None,
        md5: &[],
        required: false,
        note: "ROM do Tungsten T3 (Palm OS 5.2.1), para esse modelo nas opções do Mu",
        any_of: &[],
    },
    BiosFile {
        filename: "palmos60-en-t3.rom",
        subfolder: None,
        md5: &[],
        required: false,
        note: "ROM do Tungsten T3 com Palm OS 6.0, para esse modelo nas opções do Mu",
        any_of: &[],
    },
    BiosFile {
        filename: "bootloader-dbvz.rom",
        subfolder: None,
        md5: &[],
        required: false,
        note: "Bootloader UART do MC68VZ328; o Mu roda sem ele",
        any_of: &[],
    },
];

// Pokket (mentalfoundry/Pokket, `docs/libretro_readme.md`): só abre
// `pocketstation.bin`, com esse nome; sem ela o conteúdo não carrega (o Core
// Info marca como opcional). MD5 do `notes`.
const POCKETSTATION: &[BiosFile] = &[BiosFile {
    filename: "pocketstation.bin",
    subfolder: None,
    md5: &["987d643809d84631677c7b897858c892"],
    required: true,
    note: "BIOS da PocketStation, obrigatória para o Pokket",
    any_of: &[],
}];

// SquirrelJME (`nanocoat/src/boot.c`): procura a biblioteca de classes na
// pasta de sistema, primeiro com a versão do core no nome
// (`squirreljme-<versão>-fast.jar`...) e depois sem versão
// (`squirreljme-fast.jar`, `squirreljme.jar`...). O Core Info lista os nomes
// da 0.3.0, mas o build instalado é o 0.3.1; o nome sem versão vale para
// qualquer build. Sem checksum, como no Core Info. Não verificado: sem a
// biblioteca não deu para conferir se o core recusa o jogo.
const J2ME: &[BiosFile] = &[BiosFile {
    filename: "squirreljme-fast.jar",
    subfolder: None,
    md5: &[],
    required: false,
    note: "Biblioteca de classes do SquirrelJME (otimizada); serve também squirreljme.jar ou o nome com a versão do core",
    any_of: &[],
}];

// Nuance (NUON): os três `.cof` são rotinas de BIOS escritas para o próprio
// emulador, não cópias do firmware da VM Labs (`notes` do Core Info). Vêm com
// o código do Nuance, não no pacote do buildbot, e sem qualquer um deles o
// core recusa o conteúdo. Sem MD5: o Core Info não traz, e os arquivos mudam
// com o emulador.
const NUON: &[BiosFile] = &[
    BiosFile {
        filename: "bios.cof",
        subfolder: Some("nuance"),
        md5: &[],
        required: true,
        note: "BIOS principal do Nuance, distribuída com o código do emulador",
        any_of: &[],
    },
    BiosFile {
        filename: "minibios.cof",
        subfolder: Some("nuance"),
        md5: &[],
        required: true,
        note: "Minibios dos MPEs 0 a 2, distribuída com o código do Nuance",
        any_of: &[],
    },
    BiosFile {
        filename: "minibiosX.cof",
        subfolder: Some("nuance"),
        md5: &[],
        required: true,
        note: "Minibios estendida, distribuída com o código do Nuance",
        any_of: &[],
    },
];

// Omicron: o `retro_load_game` do core devolve `false` sem
// `<sistema>/omicron/omicron.jar` (`omicron_libretro.c`), embora o Core Info
// diga `firmware_count = 0`. O jar é o omicron-player, gerado por
// `mvn clean package` no código do Omicron (`libretro/README.md`); não vem no
// pacote do buildbot nem nas releases. Sem MD5: muda a cada compilação.
const OMICRON: &[BiosFile] = &[BiosFile {
    filename: "omicron.jar",
    subfolder: Some("omicron"),
    md5: &[],
    required: true,
    note: "Omicron player, gerado com mvn clean package no código do Omicron",
    any_of: &[],
}];

// Cemu (Wii U): as chaves de disco que o usuário tira do próprio console, em
// `system/Cemu/keys.txt` (docs.libretro.com/library/cemu e as `notes` do
// `cemu_libretro.info`). Só os discos criptografados (`.wud`, `.wux`) precisam
// delas; `.wua`, `.rpx` e jogos instalados abrem sem. O Core Info diz
// `firmware_count = 0`, por isso a entrada fica opcional e sem MD5: cada
// usuário tem o seu arquivo.
const WIIU: &[BiosFile] = &[BiosFile {
    filename: "keys.txt",
    subfolder: Some("Cemu"),
    md5: &[],
    required: false,
    note: "Chaves de disco do Wii U; o Cemu precisa delas para abrir .wud e .wux",
    any_of: &[],
}];

// RPCS3 (PlayStation 3): o firmware do console, `PS3UPDAT.PUP`, da página de
// atualização de sistema da Sony; obrigatório (`firmware0_opt = "false"` no
// `rpcs3_libretro.info`). O core o procura em `system/rpcs3/`, na raiz do
// `system` e em `system/rpcs3/firmware/` (`find_firmware_pup` em
// `rpcs3/libretro/libretro_core.cpp`) e o instala em `rpcs3/dev_flash` no 1º
// jogo. Sem MD5: cada versão do firmware tem o seu.
const PS3: &[BiosFile] = &[BiosFile {
    filename: "PS3UPDAT.PUP",
    subfolder: Some("rpcs3"),
    md5: &[],
    required: true,
    note: "Firmware do PS3, da página de atualização de sistema da Sony",
    any_of: &[],
}];

/// PS Vita (Vita3K): o core separa os três `.pup` pelo nome, porque a Sony
/// publica todos como `PSP2UPDAT.PUP`: "preinst" no nome é o pacote
/// preinst, "font" o de fontes, qualquer outro o firmware do sistema
/// (`pup_kind` em `vita3k/libretro/libretro_installer.cpp`, `9e0f0fd`).
/// O Core Info exige firmware e preinst; as fontes são opcionais. MD5 das
/// versões 3.74, conferidos com o código que as URLs oficiais da Sony
/// trazem (`rel_…`, `pre_…`, `sd_…`).
const PSVITA: &[BiosFile] = &[
    BiosFile {
        filename: "PSVUPDAT.PUP",
        subfolder: Some("vita3k"),
        md5: &["f2c7b12fe85496ec88a0391b514d6e3b"],
        required: true,
        note: "Firmware do sistema do PS Vita, da página de atualização de sistema da Sony",
        any_of: &[],
    },
    BiosFile {
        filename: "preinst.pup",
        subfolder: Some("vita3k"),
        md5: &["efd1ef6c1cc2fe92e72e9e783e421237"],
        required: true,
        note:
            "Pacote preinst do firmware do PS Vita; a Sony o publica como PSP2UPDAT.PUP, renomeie",
        any_of: &[],
    },
    BiosFile {
        filename: "font.pup",
        subfolder: Some("vita3k"),
        md5: &["59dcf059d3328fb67be7e51f8aa33418"],
        required: false,
        note:
            "Pacote de fontes do firmware do PS Vita; a Sony o publica como PSP2UPDAT.PUP, renomeie",
        any_of: &[],
    },
];

/// Xbox (xemu): boot ROM e BIOS flash em `xemu/`, com os nomes e MD5 do
/// `System.dat` do libretro-database. O core também acha a BIOS como
/// `Complex_4627.bin` e as duas na raiz de `system`
/// (`retro_load_game` em `ui/libretro.c` de `xemu-libretro`, `5bf7ad7`);
/// o HD (`xbox_hdd.qcow2`) e a EEPROM ele cria quando faltam.
const XBOX: &[BiosFile] = &[
    BiosFile {
        filename: "mcpx_1.0.bin",
        subfolder: Some("xemu"),
        md5: &["d49c52a4102f6df7bcf8d0617ac475ed"],
        required: true,
        note: "Boot ROM (MCPX) do Xbox, extraída do seu console",
        any_of: &[],
    },
    BiosFile {
        filename: "Complex_4627v1.03.bin",
        subfolder: Some("xemu"),
        md5: &["39cee882148a87f93cb440b99dde3ceb"],
        required: true,
        note:
            "BIOS flash do Xbox, extraída do seu console; também vale com o nome Complex_4627.bin",
        any_of: &[],
    },
];

/// Arquivos de sistema conhecidos pra um `system_id`: a tabela à mão (com
/// as notas conferidas core a core) e, depois, o que só a gerada tem
/// (`bios_generated.rs`, de `scripts/gen_bios_table.py` — System.dat +
/// libretro-core-info). Vazio = o sistema não precisa de nada além da ROM.
pub fn bios_files_for_system(system_id: &str) -> Vec<BiosFile> {
    let mut out = handwritten(system_id).to_vec();
    out.extend(
        crate::bios_generated::GENERATED
            .iter()
            .filter(|(s, _)| *s == system_id)
            .map(|(_, f)| *f),
    );
    out
}

/// Requisito específico para um arquivo opcional na visão por plataforma.
pub fn bios_required_for_core(system_id: &str, filename: &str, core_id: &str) -> bool {
    matches!(
        (system_id, filename, core_id),
        (
            "atarist",
            "tos.img",
            "hatari_libretro" | "hatari2014_libretro"
        ) | ("neogeocd", "neocdz.zip", "geolith_libretro")
            // O LRPS2 e o PCEE2 exigem uma BIOS do PS2, em `pcsx2/bios`; o
            // Play! roda sem (HLE) e o `play_libretro.info` não declara
            // firmware.
            | ("ps2", "*", "pcsx2_libretro" | "pcee2_libretro")
    )
}

/// Todos os `system_id` com algum BIOS conhecido (os da tabela à mão
/// primeiro, na ordem dela) — pro painel de Configurações varrer tudo.
pub fn known_systems() -> Vec<&'static str> {
    let mut out = HANDWRITTEN_SYSTEMS.to_vec();
    out.extend_from_slice(crate::bios_generated::GENERATED_SYSTEMS);
    out
}

fn handwritten(system_id: &str) -> &'static [BiosFile] {
    match system_id {
        "snes" => SNES,
        "psx" => PSX,
        "saturn" => SATURN,
        "dreamcast" => DREAMCAST,
        "naomi" => NAOMI,
        "atomiswave" => ATOMISWAVE,
        "arcade" => ARCADE,
        "neogeo" => NEOGEO,
        "neogeocd" => NEOGEO_CD,
        "segacd" => SEGA_CD,
        "pcenginecd" => PC_ENGINE_CD,
        "pcfx" => PC_FX,
        "amiga" => AMIGA,
        "atari5200" => ATARI_5200,
        "atarist" => ATARI_ST,
        "x68000" => X68000,
        "atari8bit" => ATARI_8BIT,
        "msx" => MSX,
        "nds" => NDS,
        "gamecube" => GAMECUBE,
        "triforce" => TRIFORCE,
        "bbk" => BBK,
        "gam4980" => GAM4980,
        "bk" => BK,
        "pc98" => PC98,
        "pc88" => PC88,
        "sharp_x1" => SHARP_X1,
        "fm_towns" => FM_TOWNS,
        "mac68k" => MAC68K,
        "commander_x16" => COMMANDER_X16,
        "galaksija" => GALAKSIJA,
        "channelf" => CHANNELF,
        "scv" => SCV,
        "hyperscan" => HYPERSCAN,
        "vflash" => VFLASH,
        "ti83" => TI83,
        "palm_os" => PALM_OS,
        "pocketstation" => POCKETSTATION,
        "j2me" => J2ME,
        "nuon" => NUON,
        "omicron" => OMICRON,
        "wiiu" => WIIU,
        "ps3" => PS3,
        "psvita" => PSVITA,
        "xbox" => XBOX,
        _ => &[],
    }
}

/// Sistemas da tabela à mão (ver `known_systems` pra lista completa).
const HANDWRITTEN_SYSTEMS: &[&str] = &[
    "bbk",
    "gam4980",
    "bk",
    "pc98",
    "pc88",
    "sharp_x1",
    "fm_towns",
    "mac68k",
    "commander_x16",
    "galaksija",
    "channelf",
    "scv",
    "hyperscan",
    "vflash",
    "ti83",
    "palm_os",
    "pocketstation",
    "j2me",
    "nuon",
    "omicron",
    "psx",
    "saturn",
    "dreamcast",
    "naomi",
    "atomiswave",
    "arcade",
    "neogeo",
    "segacd",
    "pcenginecd",
    "pcfx",
    "amiga",
    "atari5200",
    "atarist",
    "x68000",
    "atari8bit",
    "msx",
    "nds",
    "snes",
    "gamecube",
    "triforce",
    "wiiu",
    "ps3",
    "psvita",
    "xbox",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn psx_has_three_region_variants_all_optional() {
        let files = handwritten("psx");
        assert_eq!(files.len(), 3);
        assert!(files.iter().all(|f| !f.required));
        assert!(files.iter().all(|f| !f.md5.is_empty()));
    }

    #[test]
    fn saturn_bios_is_required() {
        let files = handwritten("saturn");
        assert_eq!(files.len(), 1);
        assert!(files[0].required);
        assert_eq!(files[0].subfolder, Some("kronos"));
    }

    #[test]
    fn sega_cd_us_accepts_both_documented_revisions() {
        let us = bios_files_for_system("segacd")
            .into_iter()
            .find(|f| f.filename == "bios_CD_U.bin")
            .unwrap();
        assert_eq!(us.md5.len(), 2);
    }

    #[test]
    fn pc_engine_cd_and_pc_fx_require_their_default_bios() {
        let pce = bios_files_for_system("pcenginecd");
        assert!(pce
            .iter()
            .any(|f| f.filename == "syscard3.pce" && f.required));
        assert_eq!(pce.iter().filter(|f| f.required).count(), 1);
        assert!(bios_files_for_system("pcfx")[0].required);
    }

    #[test]
    fn systems_with_multiple_cores_only_warn_when_all_require_it() {
        // cada um desses tem um core no catálogo que roda sem o arquivo
        for sys in ["amiga", "atari5200", "atari8bit", "atarist", "msx", "nds"] {
            assert!(
                bios_files_for_system(sys).iter().all(|f| !f.required),
                "{sys}: nenhum arquivo deveria ser obrigatório"
            );
        }
    }

    #[test]
    fn atari_st_external_tos_requirement_depends_on_the_core() {
        assert!(bios_required_for_core(
            "atarist",
            "tos.img",
            "hatari_libretro"
        ));
        assert!(bios_required_for_core(
            "atarist",
            "tos.img",
            "hatari2014_libretro"
        ));
        assert!(!bios_required_for_core(
            "atarist",
            "tos.img",
            "hatarib_libretro"
        ));
    }

    #[test]
    fn wii_u_keys_are_optional_and_live_in_the_cemu_folder() {
        let wiiu = bios_files_for_system("wiiu");
        assert_eq!(wiiu.len(), 1);
        assert_eq!(wiiu[0].filename, "keys.txt");
        assert_eq!(wiiu[0].subfolder, Some("Cemu"));
        assert!(!wiiu[0].required);
        assert!(known_systems().contains(&"wiiu"));
        assert!(!bios_required_for_core("wiiu", "keys.txt", "cemu_libretro"));
    }

    #[test]
    fn ps3_firmware_is_required_in_the_rpcs3_folder() {
        let ps3 = bios_files_for_system("ps3");
        assert_eq!(ps3.len(), 1);
        assert_eq!(ps3[0].filename, "PS3UPDAT.PUP");
        assert_eq!(ps3[0].subfolder, Some("rpcs3"));
        assert!(ps3[0].required);
        assert!(known_systems().contains(&"ps3"));
    }

    #[test]
    fn ps_vita_firmware_and_preinst_are_required_in_the_vita3k_folder() {
        let vita = bios_files_for_system("psvita");
        let names: Vec<_> = vita.iter().map(|f| (f.filename, f.required)).collect();
        assert_eq!(
            names,
            vec![
                ("PSVUPDAT.PUP", true),
                ("preinst.pup", true),
                ("font.pup", false)
            ]
        );
        assert!(vita.iter().all(|f| f.subfolder == Some("vita3k")));
        assert!(known_systems().contains(&"psvita"));
    }

    #[test]
    fn xbox_boot_rom_and_bios_are_required_in_the_xemu_folder() {
        let xbox = bios_files_for_system("xbox");
        let names: Vec<_> = xbox.iter().map(|f| (f.filename, f.required)).collect();
        assert_eq!(
            names,
            vec![("mcpx_1.0.bin", true), ("Complex_4627v1.03.bin", true)]
        );
        assert!(xbox.iter().all(|f| f.subfolder == Some("xemu")));
        assert!(known_systems().contains(&"xbox"));
    }

    #[test]
    fn psp_has_no_bios_entry() {
        assert!(bios_files_for_system("psp").is_empty());
    }

    #[test]
    fn documented_md5s_are_lowercase_hex() {
        for sys in known_systems() {
            for f in bios_files_for_system(sys) {
                for h in f.md5.iter().chain(f.any_of.iter().map(|(_, h)| h)) {
                    assert_eq!(h.len(), 32, "{sys}/{}", f.filename);
                    assert!(
                        h.chars()
                            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)),
                        "{sys}/{}",
                        f.filename
                    );
                }
            }
        }
    }

    #[test]
    fn unknown_system_has_no_bios() {
        assert!(bios_files_for_system("whatever").is_empty());
        // cartucho puro: nada além da ROM
        assert!(bios_files_for_system("atari2600").is_empty());
    }

    #[test]
    fn ps2_is_one_any_of_entry_required_only_by_the_pcsx2_cores() {
        let ps2: Vec<_> = bios_files_for_system("ps2")
            .into_iter()
            .filter(|f| !f.any_of.is_empty())
            .collect();
        assert_eq!(ps2.len(), 1);
        // O Play! roda sem BIOS: no sistema ela é opcional.
        assert!(!ps2[0].required);
        assert!(bios_required_for_core(
            "ps2",
            ps2[0].filename,
            "pcsx2_libretro"
        ));
        assert!(bios_required_for_core(
            "ps2",
            ps2[0].filename,
            "pcee2_libretro"
        ));
        assert!(!bios_required_for_core(
            "ps2",
            ps2[0].filename,
            "play_libretro"
        ));
        assert_eq!(ps2[0].subfolder, Some("pcsx2/bios"));
        assert!(ps2[0].any_of.len() > 10);
    }

    #[test]
    fn generated_does_not_repeat_handwritten_files() {
        for sys in known_systems() {
            let mut seen = std::collections::HashSet::new();
            for f in bios_files_for_system(sys) {
                assert!(
                    seen.insert((f.subfolder, f.filename)),
                    "{sys}: {:?}/{} repetido",
                    f.subfolder,
                    f.filename
                );
            }
        }
    }

    #[test]
    fn odyssey2_only_requires_the_default_bios() {
        let req: Vec<_> = bios_files_for_system("odyssey2")
            .into_iter()
            .filter(|f| f.required)
            .map(|f| f.filename)
            .collect();
        assert_eq!(req, vec!["o2rom.bin"]);
    }

    #[test]
    fn known_systems_all_resolve_to_non_empty() {
        for sys in known_systems() {
            assert!(
                !bios_files_for_system(sys).is_empty(),
                "{sys} devia ter pelo menos 1 BiosFile"
            );
        }
    }
}
