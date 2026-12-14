//! Catálogo de cores libretro (etapa 10): lista curada baixada do buildbot
//! oficial.
//!
//! O buildbot serve `<stem>.<ext>.zip` em
//! `https://buildbot.libretro.com/nightly/<os>/<arch>/latest/`. Baixar =
//! pegar o zip, extrair o dylib pra `<dados>/cores/`. `<stem>` (ex:
//! `fceumm_libretro`) é o mesmo id que `discover_cores` e `load_game` usam.
//!
//! `hw` diz o que o core exige de render:
//! - `Software` — buffer de pixels cru.
//! - `OpenGl` — renderiza num FBO; o frontend cria um contexto GL offscreen
//!   (etapa 02 passo 4) e traz o frame por interop dma_buf zero-cópia (padrão,
//!   `REEMU_GL_INTEROP=0` força readback; a fence `sync_file` do fim do frame
//!   substitui o `glFinish`). Precisa de `libEGL` + GPU.
//! - `Vulkan` — o core roda in-process e adota o `VkDevice` do compositor
//!   (etapa 12); o `VkImage` do scanout vira textura do wgpu sem cópia. Cai
//!   pro processo filho (GL/sw) se a negociação Vulkan não rolar.

use crate::error::CatalogError;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CoreHw {
    Software,
    OpenGl,
    /// Renderiza em Vulkan. O ReEmu roda esses cores in-process, adotando o
    /// `VkDevice` do compositor (etapa 12) — zero cópia. Cai pro processo filho
    /// (GL/sw) se a negociação Vulkan falhar.
    Vulkan,
}

/// Cores que o buildbot só publica para Linux x64 (`.index-extended` de
/// `nightly/linux/x86_64`; no de Windows o pacote dá 404). Ficam fora da lista
/// e do download nos outros sistemas.
const LINUX_ONLY: &[&str] = &["omicron_libretro"];

impl CatalogEntry {
    /// O buildbot tem pacote deste core para o sistema em que o app roda.
    pub fn available_here(&self) -> bool {
        cfg!(target_os = "linux") || !LINUX_ONLY.contains(&self.id)
    }

    /// Renderizadores de GPU (`opengl`, `vulkan`, `directx`), na ordem dos
    /// selos da lista de cores. Vazio para core só por software.
    pub fn renderers(&self) -> &'static [&'static str] {
        if let Some((_, r)) = MORE_RENDERERS.iter().find(|(id, _)| *id == self.id) {
            return r;
        }
        match self.hw {
            CoreHw::Software => &[],
            CoreHw::OpenGl => &["opengl"],
            CoreHw::Vulkan => &["vulkan"],
        }
    }
}

impl CoreHw {
    pub fn as_str(self) -> &'static str {
        match self {
            CoreHw::Software => "software",
            CoreHw::OpenGl => "opengl",
            CoreHw::Vulkan => "vulkan",
        }
    }
}

/// Renderizadores de GPU que o core oferece e que o ReEmu já roda, além do
/// principal (`hw`). Mantida junto com as rotas do app:
/// `VK_CAPABLE_CORES` (Vulkan) em `emu-session/src/session.rs` e
/// `D3D11_BY_OPTION` (Direct3D 11) em `core-loader-desktop/src/ffi_state.rs`.
/// Flycast e Dolphin escolhem a API pelo que o app responde em
/// `GET_PREFERRED_HW_RENDER`: a escolha fica na opção do app
/// [`APP_RENDERER_OPTION`].
const MORE_RENDERERS: &[(&str, &[&str])] = &[
    ("mednafen_psx_hw_libretro", &["opengl", "vulkan"]),
    ("flycast_libretro", &["opengl", "vulkan", "directx"]),
    // ParaLLEl DC: Direct3D 11 e 12 pela opção do app.
    ("parallel_dc_libretro", &["opengl", "vulkan", "directx"]),
    ("dolphin_libretro", &["opengl", "vulkan", "directx"]),
    // `cemu_gpu_api`: `Vulkan` (o padrão declarado) ou `OpenGL`.
    ("cemu_libretro", &["vulkan", "opengl"]),
    // `rpcs3_renderer`: `vulkan` (o padrão declarado) ou `opengl`.
    ("rpcs3_libretro", &["vulkan", "opengl"]),
    // `vita3k_backend_renderer`: `auto` (o padrão declarado, segue o que o
    // app responde em `GET_PREFERRED_HW_RENDER`), `Vulkan` ou `OpenGL`.
    ("vita3k_libretro", &["vulkan", "opengl"]),
    // `xemu_renderer`: `vulkan` (o padrão declarado) ou `opengl`.
    ("xemu_libretro", &["vulkan", "opengl"]),
    // Vulkan com o plugin de vídeo ParaLLEl-RDP.
    ("mupen64plus_next_libretro", &["opengl", "vulkan"]),
    ("ppsspp_libretro", &["opengl", "vulkan", "directx"]),
    ("swanstation_libretro", &["opengl", "vulkan", "directx"]),
    // `pcsx2_renderer`: `Vulkan`, `paraLLEl-GS`, `D3D11` ou `D3D12`.
    ("pcsx2_libretro", &["opengl", "vulkan", "directx"]),
    // Vulkan com o plugin de vídeo ParaLLEl-RDP.
    ("parallel_n64_libretro", &["opengl", "vulkan"]),
];

/// Opções de core que o ReEmu define quando o usuário não as mudou: o app só
/// manda ao core as opções salvas, e sem isto o core usaria o padrão dele. A
/// lista de opções mostra este valor como o padrão.
/// - PCEE2: memory cards em `<system>/pcsx2/memcards`, a pasta do LRPS2 e a
///   que o save na nuvem lê, em vez de `<saves>/pcsx2/memcards`, o padrão
///   `saves` da opção (`pcee2-libretro/libretro_core_options.h`, `36de3ed`).
///   Os dois cores usam o cartão `.ps2` do PCSX2 (decisão do dono do projeto,
///   2026-12-13).
const APP_OPTION_DEFAULTS: &[(&str, &str, &str)] =
    &[("pcee2_libretro", "pcsx2_memcard_folder", "system")];

/// O padrão do ReEmu para a opção `key` do core, quando ele difere do padrão
/// do core ([`APP_OPTION_DEFAULTS`]).
pub fn app_option_default(core_id: &str, key: &str) -> Option<&'static str> {
    APP_OPTION_DEFAULTS
        .iter()
        .find(|(core, k, _)| *core == core_id && *k == key)
        .map(|(_, _, value)| *value)
}

/// Põe em `values` os padrões do ReEmu que o usuário não mudou.
pub fn apply_app_option_defaults(
    core_id: &str,
    values: &mut std::collections::HashMap<String, String>,
) {
    for (core, key, value) in APP_OPTION_DEFAULTS {
        if *core == core_id && !values.contains_key(*key) {
            values.insert((*key).to_string(), (*value).to_string());
        }
    }
}

/// Opção do ReEmu (não do core) que escolhe a API gráfica dos cores que
/// perguntam ao app (`GET_PREFERRED_HW_RENDER`, `libretro.h`) em vez de ter
/// uma opção própria. Fica guardada com as opções do core, por core e por
/// jogo, e só vale ao abrir o jogo.
pub const APP_RENDERER_OPTION: &str = "reemu_renderer";

/// Valores de [`APP_RENDERER_OPTION`] para `core_id`, ou `None` se o core
/// escolhe a API sozinho. `default` mantém a rota de sempre do core
/// (Flycast em Vulkan, Dolphin e ParaLLEl DC em OpenGL). `d3d11` só no
/// Windows; `d3d12` só no Windows e só para Dolphin e ParaLLEl DC (Fase 4
/// do plano 24): o Flycast não implementa Direct3D 12 (Fase 0).
pub fn app_renderer_choices(core_id: &str) -> Option<Vec<&'static str>> {
    let base = core_id.rsplit(['/', '\\']).next().unwrap_or(core_id);
    let stem = base.split('.').next().unwrap_or(base);
    if !matches!(
        stem,
        "flycast_libretro" | "dolphin_libretro" | "parallel_dc_libretro"
    ) {
        return None;
    }
    let mut out = vec!["default", "opengl", "vulkan"];
    if cfg!(windows) {
        out.push("d3d11");
        if matches!(stem, "dolphin_libretro" | "parallel_dc_libretro") {
            out.push("d3d12");
        }
    }
    Some(out)
}

pub struct CatalogEntry {
    /// Stem do arquivo, sem extensão (ex: `fceumm_libretro`).
    pub id: &'static str,
    pub name: &'static str,
    pub systems: &'static str,
    pub license: &'static str,
    pub hw: CoreHw,
}

const fn sw(
    id: &'static str,
    name: &'static str,
    systems: &'static str,
    license: &'static str,
) -> CatalogEntry {
    CatalogEntry {
        id,
        name,
        systems,
        license,
        hw: CoreHw::Software,
    }
}

const fn gl(
    id: &'static str,
    name: &'static str,
    systems: &'static str,
    license: &'static str,
) -> CatalogEntry {
    CatalogEntry {
        id,
        name,
        systems,
        license,
        hw: CoreHw::OpenGl,
    }
}

const fn vk(
    id: &'static str,
    name: &'static str,
    systems: &'static str,
    license: &'static str,
) -> CatalogEntry {
    CatalogEntry {
        id,
        name,
        systems,
        license,
        hw: CoreHw::Vulkan,
    }
}

pub const CATALOG: &[CatalogEntry] = &[
    // --- Nintendo 8/16 bits ---
    sw("fceumm_libretro", "FCEUmm", "NES / Famicom", "GPLv2"),
    sw("nestopia_libretro", "Nestopia UE", "NES / Famicom", "GPLv2"),
    sw("mesen_libretro", "Mesen", "NES / Famicom", "GPLv3"),
    sw(
        "mesen2_libretro",
        "Mesen 2 (MesenCE)",
        "NES / SNES / Game Boy / Color / GBA / PC Engine / SuperGrafx / CD / Master System / Game Gear / WonderSwan",
        "GPLv3",
    ),
    sw("quicknes_libretro", "QuickNES", "NES / Famicom", "LGPLv2.1"),
    sw(
        "snes9x_libretro",
        "Snes9x",
        "Super Nintendo",
        "Non-commercial",
    ),
    sw(
        "snes9x2010_libretro",
        "Snes9x 2010",
        "Super Nintendo",
        "Non-commercial",
    ),
    sw(
        "snes9x2005_libretro",
        "Snes9x 2005",
        "Super Nintendo",
        "Non-commercial",
    ),
    sw(
        "bsnes_mercury_performance_libretro",
        "bsnes-mercury Performance",
        "Super Nintendo",
        "GPLv3",
    ),
    sw(
        "bsnes_mercury_balanced_libretro",
        "bsnes-mercury Balanced",
        "Super Nintendo",
        "GPLv3",
    ),
    // --- Game Boy / GBA ---
    sw("gambatte_libretro", "Gambatte", "Game Boy / Color", "GPLv2"),
    sw("sameboy_libretro", "SameBoy", "Game Boy / Color", "MIT"),
    sw("tgbdual_libretro", "TGB Dual", "Game Boy / Color", "GPLv2"),
    sw(
        "DoubleCherryGB_libretro",
        "DoubleCherryGB",
        "Game Boy / Color",
        "AGPLv3",
    ),
    sw("gearboy_libretro", "Gearboy", "Game Boy / Color", "GPLv3"),
    sw(
        "mgba_libretro",
        "mGBA",
        "Game Boy Advance / GB / GBC",
        "MPL-2.0",
    ),
    sw("vba_next_libretro", "VBA Next", "Game Boy Advance", "GPLv2"),
    sw("gpsp_libretro", "gpSP", "Game Boy Advance", "GPLv2"),
    // --- Nintendo DS / Virtual Boy ---
    sw("desmume_libretro", "DeSmuME", "Nintendo DS", "GPLv2"),
    sw("melonds_libretro", "melonDS", "Nintendo DS", "GPLv3"),
    sw("mednafen_vb_libretro", "Beetle VB", "Virtual Boy", "GPLv2"),
    // --- Nintendo 3DS (GL) ---
    // Pergunta GET_PREFERRED_HW_RENDER e pede OpenGL core 4.3; só abre ROMs
    // descriptografadas.
    gl("azahar_libretro", "Azahar", "Nintendo 3DS", "GPLv3+"),
    // Pede OpenGL core 3.3, mas o renderizador usa funções do 4.x: depende de
    // o contexto subir até a versão mais alta do driver (`gl_context.rs`).
    // Só abre ROMs descriptografadas.
    gl("citra_libretro", "Citra", "Nintendo 3DS", "GPLv2+"),
    // Citra de 2018 (libretro/citra2018): mesmo pedido de OpenGL core 3.3 e
    // sem save state (`retro_serialize_size` devolve 0).
    gl("citra2018_libretro", "Citra 2018", "Nintendo 3DS", "GPLv2+"),
    // Experimental pelo Core Info. Pergunta GET_PREFERRED_HW_RENDER e pede
    // OpenGL core 4.1; sem save state (`retro_serialize_size` devolve 0) e
    // com toque só por mouse ou pointer, que o ReEmu ainda não repassa.
    gl("panda3ds_libretro", "Panda3DS", "Nintendo 3DS", "GPLv3"),
    // --- Nintendo 64 (GL) ---
    gl(
        "mupen64plus_next_libretro",
        "Mupen64Plus-Next",
        "Nintendo 64",
        "GPLv3",
    ),
    gl(
        "parallel_n64_libretro",
        "ParaLLEl N64",
        "Nintendo 64",
        "GPLv3",
    ),
    // --- Nintendo GameCube (GL) ---
    gl("dolphin_libretro", "Dolphin", "Nintendo GameCube / Wii / Triforce", "GPLv2+"),
    // --- Nintendo Wii U ---
    // Cemu (WizzardSK/cemu-libretro): Vulkan 1.1 com a negociação de
    // contexto por padrão (`cemu_gpu_api` declara `Vulkan`), ou OpenGL core
    // 4.5 com contexto compartilhado. Sem save state: o Cemu não serializa a
    // máquina (`retro_serialize_size` devolve 0). Discos criptografados
    // (`.wud`, `.wux`) precisam de `Cemu/keys.txt`; a memória do console
    // (`mlc01`) fica em `<saves>/Cemu/mlc01`.
    vk("cemu_libretro", "Cemu", "Nintendo Wii U", "MPL-2.0"),
    // --- Sega ---
    sw(
        "genesis_plus_gx_libretro",
        "Genesis Plus GX",
        "Mega Drive / Master System / Game Gear / SG-1000 / Sega CD",
        "Non-commercial",
    ),
    sw(
        "picodrive_libretro",
        "PicoDrive",
        "Mega Drive / 32X / Sega CD",
        "MAME-like",
    ),
    sw(
        "blastem_libretro",
        "BlastEm",
        "Mega Drive / Genesis",
        "GPLv3",
    ),
    sw(
        "gearsystem_libretro",
        "Gearsystem",
        "Master System / Game Gear / SG-1000",
        "GPLv3",
    ),
    gl("kronos_libretro", "Kronos", "Sega Saturn", "GPLv2"),
    sw(
        "mednafen_saturn_libretro",
        "Beetle Saturn",
        "Sega Saturn",
        "GPLv2",
    ),
    gl(
        "flycast_libretro",
        "Flycast",
        "Dreamcast / NAOMI / Atomiswave",
        "GPLv2",
    ),
    // Fork do Flycast mantido pelo libretro (libretro/parallel-dc). Usa a API
    // que o frontend prefere (`GET_PREFERRED_HW_RENDER`): OpenGL por padrão;
    // Vulkan, Direct3D 11 e 12 pela opção do app. Roda sem BIOS (HLE).
    gl(
        "parallel_dc_libretro",
        "ParaLLEl DC",
        "Dreamcast / NAOMI / Atomiswave",
        "GPLv2",
    ),
    // OpenGL 4.1 core (New3D) ou compatibilidade (Legacy3D); sets do MAME em ZIP.
    gl("supermodel_libretro", "Supermodel", "Sega Model 3", "GPLv3"),
    // --- NEC ---
    sw(
        "mednafen_pce_libretro",
        "Beetle PCE",
        "PC Engine / SuperGrafx / CD",
        "GPLv2",
    ),
    sw(
        "mednafen_pce_fast_libretro",
        "Beetle PCE Fast",
        "PC Engine / TurboGrafx-16",
        "GPLv2",
    ),
    sw(
        "mednafen_supergrafx_libretro",
        "Beetle SuperGrafx",
        "SuperGrafx",
        "GPLv2",
    ),
    sw("mednafen_pcfx_libretro", "Beetle PC-FX", "PC-FX", "GPLv2"),
    // --- Sony ---
    sw(
        "pcsx_rearmed_libretro",
        "PCSX-ReARMed",
        "PlayStation",
        "GPLv2",
    ),
    sw(
        "mednafen_psx_libretro",
        "Beetle PSX",
        "PlayStation",
        "GPLv2",
    ),
    vk(
        "mednafen_psx_hw_libretro",
        "Beetle PSX HW",
        "PlayStation",
        "GPLv2",
    ),
    gl(
        "swanstation_libretro",
        "SwanStation",
        "PlayStation",
        "GPLv3",
    ),
    gl("pcsx2_libretro", "LRPS2", "PlayStation 2", "GPLv3"),
    // PCEE2: o PCSX2 atual (v2.9) pelo libretro, em Vulkan por padrão
    // (`pcsx2_renderer`). Exige uma BIOS em `pcsx2/bios`, como o LRPS2.
    vk("pcee2_libretro", "PCEE2", "PlayStation 2", "GPLv3"),
    // Play!: OpenGL core 3.2, BIOS emulada (HLE). Grava config e memory cards
    // na pasta do usuário; o ReEmu dá a ele uma pasta pessoal dentro dos saves
    // (`core_loader_desktop::core_home_env`).
    gl("play_libretro", "Play!", "PlayStation 2", "BSD-2-Clause"),
    // --- Sony PlayStation 3 ---
    // RPCS3 (WizzardSK/rpcs3-libretro): Vulkan 1.2 com a negociação de
    // contexto v1 por padrão (`rpcs3_renderer` declara `vulkan`), quadro
    // entregue por `set_image`; ou OpenGL core 4.6 a 3.3. Exige o firmware
    // `PS3UPDAT.PUP` (instalado no 1º jogo, em `rpcs3/dev_flash`). O HD do
    // console e os saves ficam em `<system>/rpcs3/dev_hdd0`. Sem save state.
    vk("rpcs3_libretro", "RPCS3", "PlayStation 3", "GPLv2"),
    gl("ppsspp_libretro", "PPSSPP", "PSP", "GPLv2"),
    // --- Sony PlayStation Vita ---
    // Vita3K (WizzardSK/vita3k-libretro): `vita3k_backend_renderer=auto`
    // segue o `GET_PREFERRED_HW_RENDER`; em Vulkan 1.1 cria o device no
    // `create_device` da negociação v1, em OpenGL pede core 4.4. Exige o
    // firmware do sistema e o pacote preinst (fontes opcionais) em
    // `<system>/vita3k`, instalados no 1º jogo. O cartão de memória emulado
    // (`ux0`, com os saves) fica em `<system>/vita3k/ux0`. Sem save state.
    vk("vita3k_libretro", "Vita3K", "PlayStation Vita", "GPLv2+"),
    // --- Microsoft Xbox ---
    // xemu (WizzardSK/xemu-libretro): Vulkan 1.3 com a negociação v1 por
    // padrão (`xemu_renderer` declara `vulkan`); ou OpenGL core 4.0 com
    // `SET_HW_SHARED_CONTEXT`. Exige o boot ROM `mcpx_1.0.bin` e a BIOS
    // flash em `<system>/xemu`; o HD (`xbox_hdd.qcow2`, com os saves) e a
    // EEPROM são criados lá quando faltam. Jogos em XISO.
    vk("xemu_libretro", "xemu", "Xbox", "GPLv2"),
    // --- Microsoft Xbox 360 ---
    // Xenia Edge (WizzardSK/xenia-libretro): Vulkan com a negociação v1 —
    // o jogo só começa no `context_reset`, no device que o `create_device`
    // do core cria. Direct3D 12 (`xenia_graphics_api=d3d12`) fica com o
    // roteiro de GPU (`docs/ai-context/24-direct3d-por-core.md`). Sem BIOS;
    // saves, TUs, DLC e caches em `<system>/Xenia-Edge`. Sem save state.
    vk("xenia_edge_libretro", "Xenia Edge", "Xbox 360", "BSD"),
    // --- SNK / Arcade ---
    sw(
        "fbneo_libretro",
        "FinalBurn Neo",
        "Neo Geo / CPS / arcade",
        "Non-commercial",
    ),
    sw(
        "fbalpha2012_libretro",
        "FB Alpha 2012",
        "Neo Geo / CPS / arcade",
        "Non-commercial",
    ),
    sw(
        "fbalpha2012_cps1_libretro",
        "FB Alpha 2012 CPS-1",
        "Arcade / Capcom CPS-1",
        "Non-commercial",
    ),
    sw(
        "fbalpha2012_cps2_libretro",
        "FB Alpha 2012 CPS-2",
        "Arcade / Capcom CPS-2",
        "Non-commercial",
    ),
    sw(
        "fbalpha2012_cps3_libretro",
        "FB Alpha 2012 CPS-3",
        "Arcade / Capcom CPS-3",
        "Non-commercial",
    ),
    sw(
        "fbalpha2012_neogeo_libretro",
        "FB Alpha 2012 Neo Geo",
        "Arcade / Neo Geo MVS / AES",
        "Non-commercial",
    ),
    sw(
        "mame2003_plus_libretro",
        "MAME 2003-Plus",
        "Arcade (0.78+)",
        "Non-commercial",
    ),
    sw(
        "mame2010_libretro",
        "MAME 2010",
        "Arcade (0.139)",
        "Non-commercial",
    ),
    sw("neocd_libretro", "NeoCD", "Neo Geo CD", "GPLv3"),
    sw(
        "geolith_libretro",
        "Geolith",
        "Neo Geo AES / MVS and Neo Geo CD",
        "BSD-3-Clause / MIT",
    ),
    sw(
        "mednafen_ngp_libretro",
        "Beetle NeoPop",
        "Neo Geo Pocket / Color",
        "GPLv2",
    ),
    // --- Atari ---
    sw(
        "hatari_libretro",
        "Hatari",
        "Atari ST / STE / TT / Falcon",
        "GPLv2",
    ),
    sw(
        "hatari2014_libretro",
        "Hatari 2014",
        "Atari ST / STE / TT / Falcon",
        "GPLv2",
    ),
    sw(
        "hatarib_libretro",
        "hatariB",
        "Atari ST / STE / TT / Falcon",
        "GPLv2",
    ),
    sw("stella2014_libretro", "Stella 2014", "Atari 2600", "GPLv2"),
    sw("stella_libretro", "Stella", "Atari 2600", "GPLv2"),
    sw("prosystem_libretro", "ProSystem", "Atari 7800", "GPLv2"),
    sw(
        "atari800_libretro",
        "Atari800",
        "Atari 8-bit / 5200",
        "GPLv2",
    ),
    sw("handy_libretro", "Handy", "Atari Lynx", "Zlib"),
    sw(
        "mednafen_lynx_libretro",
        "Beetle Lynx",
        "Atari Lynx",
        "GPLv2",
    ),
    sw(
        "virtualjaguar_libretro",
        "Virtual Jaguar",
        "Atari Jaguar",
        "GPLv3",
    ),
    // --- Bandai / outros portáteis ---
    sw(
        "mednafen_wswan_libretro",
        "Beetle WonderSwan",
        "WonderSwan / Color",
        "GPLv2",
    ),
    sw("pokemini_libretro", "PokeMini", "Pokémon Mini", "GPLv3"),
    sw("potator_libretro", "Potator", "Watara Supervision", "GPLv2"),
    // --- Home computers ---
    sw(
        "bluemsx_libretro",
        "blueMSX",
        "MSX / ColecoVision / SG-1000",
        "GPLv2",
    ),
    sw("fmsx_libretro", "fMSX", "MSX", "Non-commercial"),
    sw(
        "openmsx_libretro",
        "openMSX",
        "MSX / MSX2 / MSX2+ / turbo R",
        "GPLv2",
    ),
    sw("gearcoleco_libretro", "Gearcoleco", "ColecoVision", "GPLv3"),
    sw("vice_x64sc_libretro", "VICE x64sc", "Commodore 64", "GPLv2"),
    sw("puae_libretro", "PUAE", "Commodore Amiga", "GPLv2"),
    sw("px68k_libretro", "PX68k", "Sharp X68000", "GPLv2"),
    sw("dirksimple_libretro", "DirkSimple", "LaserDisc", "zlib"),
    gl("hypseushw_libretro", "HypseusHW", "LaserDisc", "GPLv3"),
    sw("fuse_libretro", "Fuse", "ZX Spectrum", "GPLv3"),
    sw("81_libretro", "EightyOne", "Sinclair ZX81", "GPLv3"),
    sw("cap32_libretro", "Caprice32", "Amstrad CPC", "GPLv2"),
    sw("dosbox_pure_libretro", "DOSBox-Pure", "MS-DOS", "GPLv2"),
    sw(
        "jaxe_libretro",
        "JAXE",
        "CHIP-8 / Super CHIP / XO-CHIP",
        "MIT",
    ),
    sw("ardens_libretro", "Ardens", "Arduboy / Arduboy FX", "MIT"),
    sw("arduous_libretro", "Arduous", "Arduboy", "GPLv3"),
    sw("uzem_libretro", "Uzem", "Uzebox", "MIT"),
    sw("vaporspec_libretro", "VaporSpec", "VaporSpec", "MIT"),
    sw("gametank_libretro", "GameTank", "GameTank", "MIT"),
    sw(
        "sameduck_libretro",
        "SameDuck",
        "Mega Duck / Cougar Boy",
        "MIT",
    ),
    sw("gw_libretro", "GW", "Handheld Electronic", "zlib"),
    sw(
        "amiarcadia_libretro",
        "AmiArcadia",
        "Emerson Arcadia 2001 / Interton VC 4000 / Elektor TV Games Computer",
        "Non-commercial",
    ),
    sw(
        "scummvm_libretro",
        "ScummVM",
        "ScummVM (adventure games)",
        "GPLv3",
    ),
    // --- Consoles diversos ---
    sw("opera_libretro", "Opera", "3DO", "LGPLv2.1"),
    // Pede OpenGL 2.1 de compatibilidade e a BIOS do próprio emulador em `nuance/`.
    gl("nuance_libretro", "Nuance", "VM Labs NUON", "Non-commercial"),
    sw("freeintv_libretro", "FreeIntv", "Intellivision", "GPLv3"),
    sw("o2em_libretro", "O2EM", "Magnavox Odyssey 2", "Artistic"),
    sw("vecx_libretro", "vecx", "Vectrex", "GPLv3"),
    sw("prboom_libretro", "PrBoom", "Doom (WAD)", "GPLv2"),
    // Porte do GZDoom; pede OpenGL de compatibilidade sem versão, depois de
    // perguntar `GET_PREFERRED_HW_RENDER`. O `uzdoom.pk3` vem embutido.
    gl(
        "uzdoom_libretro",
        "UZDoom",
        "Doom / Heretic / Hexen / Strife (WAD)",
        "GPLv3+",
    ),
    // Motor do Tomb Raider clássico; o build do Windows pede OpenGL de compatibilidade.
    gl("openlara_libretro", "OpenLara", "Tomb Raider (OpenLara)", "BSD-2-Clause"),
    // dhewm3; escolhe o renderizador pelo `GET_PREFERRED_HW_RENDER`.
    gl("boom3_libretro", "Boom 3", "Doom 3 (PK4)", "GPLv3"),
    // Build Engine; pede OpenGL de compatibilidade 3.0. Licença do Core Info:
    // "GPLv2, Ken Silverman" (o motor do Build vem sob a BUILDLIC).
    gl(
        "eduke32_libretro",
        "EDuke32",
        "Duke Nukem 3D (Build Engine)",
        "GPLv2 + BUILDLIC",
    ),
    // Demonstração técnica do libretro GL: modelos .obj e imagens .png/.jpg.
    // Pede OpenGL de compatibilidade sem versão.
    gl("3dengine_libretro", "3D Engine", "3D Engine (demo técnica)", "GPLv3"),
    sw(
        "tic80_libretro",
        "TIC-80",
        "TIC-80 (fantasy console)",
        "MIT",
    ),
    // Console virtual; pede OpenGL core 3.0 e traz a BIOS padrão embutida.
    gl(
        "vircon32_libretro",
        "Vircon32",
        "Vircon32 (console virtual)",
        "BSD-3-Clause",
    ),
    // Engine do Cave Story; abre o `Doukutsu.exe` freeware com a pasta `data`
    // ao lado e pede OpenGL core 2.1.
    gl(
        "doukutsu_rs_libretro",
        "doukutsu-rs",
        "Cave Story (Doukutsu.exe)",
        "MIT",
    ),
    // Simulação de física; abre um `.cps` (save do The Powder Toy). O Core
    // Info diz `hw_render = true`, mas o port desenha por software (não chama
    // SET_HW_RENDER).
    sw(
        "thepowdertoy_libretro",
        "The Powder Toy",
        "The Powder Toy (simulação de física)",
        "GPLv3",
    ),
    // Engine de jogos em Java (experimental, só Linux x64 — `LINUX_ONLY`):
    // sobe uma JVM por JNI e precisa do `omicron.jar` do omicron-player na
    // pasta de sistema.
    gl(
        "omicron_libretro",
        "Omicron",
        "Omicron (engine de jogos em Java)",
        "Apache-2.0",
    ),
    // --- gerados por scripts/gen_core_catalog.py (libretro-core-info) ---
    sw("crocods_libretro", "CrocoDS", "Amstrad CPC", "MIT"),
    sw("dice_libretro", "DICE", "Arcade", "GPLv3"),
    sw("hbmame_libretro", "HBMAME (Git)", "Arcade", "GPLv2+"),
    sw("mame_libretro", "MAME", "Arcade", "GPLv2+"),
    sw("mame2000_libretro", "MAME 2000 (0.37b5)", "Arcade", "MAME"),
    sw("mame2003_libretro", "MAME 2003 (0.78)", "Arcade", "MAME"),
    sw(
        "mame2003_midway_libretro",
        "MAME 2003 Midway (0.78)",
        "Arcade",
        "MAME",
    ),
    sw("mame2015_libretro", "MAME 2015 (0.160)", "Arcade", "MAME"),
    sw("mame2016_libretro", "MAME 2016 (0.174)", "Arcade", "GPLv2+"),
    sw("stella2023_libretro", "Stella 2023", "Atari 2600", "GPLv2"),
    sw("tia_libretro", "Tia", "Atari 2600", "GPLv2+"),
    sw("a5200_libretro", "a5200", "Atari 5200", "GPLv2"),
    sw("gearlynx_libretro", "Gearlynx", "Atari Lynx", "GPLv3"),
    sw("holani_libretro", "Holani", "Atari Lynx", "GPLv3"),
    sw(
        "jollycv_libretro",
        "JollyCV",
        "ColecoVision/CreatiVision/My Vision",
        "BSD-3-Clause, MIT",
    ),
    sw("amiberry_libretro", "Amiberry", "Commodore Amiga", "GPLv3"),
    sw("puae2021_libretro", "PUAE 2021", "Commodore Amiga", "GPLv2"),
    sw("vice_x128_libretro", "VICE x128", "Commodore C128", "GPLv2"),
    sw("frodo_libretro", "Frodo", "Commodore C64", "GPLv2"),
    sw("vice_x64_libretro", "VICE x64", "Commodore C64", "GPLv2"),
    sw(
        "vice_xscpu64_libretro",
        "VICE xscpu64",
        "Commodore C64 SuperCPU",
        "GPLv2",
    ),
    sw("np2kai_libretro", "Neko Project II Kai", "NEC PC-98", "MIT"),
    sw("nekop2_libretro", "Neko Project II", "NEC PC-98", "MIT"),
    sw(
        "quasi88_libretro",
        "QUASI88",
        "NEC PC-88",
        "BSD-3-Clause, MAME non-commercial",
    ),
    sw("x1_libretro", "X Millennium", "Sharp X1", "BSD"),
    sw("geartowns_libretro", "Geartowns", "Fujitsu FM Towns", "GPLv3"),
    sw("minivmac_libretro", "Mini vMac", "Apple Macintosh (68k)", "GPLv2"),
    sw("theodore_libretro", "Theodore", "Thomson MO/TO", "GPLv3"),
    sw(
        "virtualxt_libretro",
        "VirtualXT",
        "IBM PC/XT",
        "zlib-acknowledgement",
    ),
    sw("x16emu_libretro", "x16emu", "Commander X16", "BSD 2-Clause"),
    sw("galaksija_libretro", "Galaksija", "Galaksija", "Public Domain"),
    sw("m2000_libretro", "M2000", "Philips P2000T", "GPLv3"),
    sw("freechaf_libretro", "FreeChaF", "Fairchild Channel F", "GPLv3"),
    sw(
        "emuscv_libretro",
        "EmuSCV",
        "Epoch Super Cassette Vision",
        "GPLv3+",
    ),
    sw("pd777_libretro", "PD777", "Epoch Cassette Vision", "MIT"),
    sw(
        "hyperscanemu_libretro",
        "HyperScanEmu",
        "Mattel HyperScan",
        "BSD-3-Clause",
    ),
    sw("playdiaemu_libretro", "PlaydiaEmu", "Bandai Playdia", "BSD-3-Clause"),
    sw("flashem_libretro", "FlashEm", "VTech V.Flash", "MIT"),
    sw("retro8_libretro", "Retro8", "PICO-8", "GPLv3"),
    sw("numero_libretro", "Numero", "Texas Instruments TI-83", "GPLv2"),
    // Mu: CC BY-NC 3.0 US (Core Info).
    sw("mu_libretro", "Mu", "Palm OS", "Non-commercial"),
    sw("pokket_libretro", "Pokket", "Sony PocketStation", "GPLv3"),
    sw(
        "tamalibretro_libretro",
        "TamaLIBretro",
        "Bandai Tamagotchi P1",
        "GPLv2",
    ),
    sw(
        "dingooemu_libretro",
        "DingooEmu",
        "Dingoo A320 / Gemei A330",
        "BSD-3-Clause",
    ),
    sw("piece_libretro", "piece-emu", "Aquaplus P/ECE", "MIT"),
    sw(
        "spmp8000emu_libretro",
        "SPMP8000Emu",
        "Sunplus SPMP8000",
        "BSD-3-Clause",
    ),
    sw(
        "native32emu_libretro",
        "Native32Emu",
        "Sunplus Native32",
        "BSD-3-Clause",
    ),
    sw("squirreljme_libretro", "SquirrelJME", "Java ME", "MPL-2.0"),
    sw("mojozork_libretro", "MojoZork", "Infocom Z-Machine", "zlib"),
    sw("vice_xvic_libretro", "VICE xvic", "Commodore VIC-20", "GPLv2"),
    sw("vice_xplus4_libretro", "VICE xplus4", "Commodore Plus/4", "GPLv2"),
    sw("vice_xpet_libretro", "VICE xpet", "Commodore PET", "GPLv2"),
    sw("vice_xcbm2_libretro", "VICE xcbm2", "Commodore CBM-II", "GPLv2"),
    sw("vice_xcbm5x0_libretro", "VICE xcbm5x0", "Commodore CBM-5x0", "GPLv2"),
    sw(
        "ep128emu_core_libretro",
        "ep128emu-core",
        "Enterprise 64/128",
        "GPLv2",
    ),
    sw(
        "geargrafx_libretro",
        "Geargrafx",
        "NEC PC Engine / SuperGrafx / CD",
        "GPLv3",
    ),
    sw(
        "desmume2015_libretro",
        "DeSmuME 2015",
        "Nintendo DS",
        "GPLv2",
    ),
    gl("melondsds_libretro", "melonDS DS", "Nintendo DS", "GPLv3+"),
    sw("noods_libretro", "NooDS", "Nintendo DS", "GPLv3"),
    sw(
        "fixgb_libretro",
        "fixGB",
        "Nintendo Game Boy / Color",
        "MIT",
    ),
    sw(
        "irogb_libretro",
        "IroGB",
        "Nintendo Game Boy / Color",
        "GPLv3",
    ),
    sw(
        "mednafen_gba_libretro",
        "Beetle GBA",
        "Nintendo Game Boy Advance",
        "GPLv2",
    ),
    sw(
        "meteor_libretro",
        "Meteor",
        "Nintendo Game Boy Advance",
        "GPLv3",
    ),
    sw(
        "vbam_libretro",
        "VBA-M",
        "Nintendo Game Boy Advance",
        "GPLv2",
    ),
    sw(
        "skyemu_libretro",
        "SkyEmu",
        "Nintendo Game Boy/GBA/NDS",
        "MIT",
    ),
    sw("fixnes_libretro", "fixNES", "Nintendo NES / Famicom", "MIT"),
    sw(
        "rustynes_libretro",
        "RustyNES",
        "Nintendo NES / Famicom",
        "GPLv3+",
    ),
    sw(
        "mednafen_snes_libretro",
        "Beetle bsnes",
        "Nintendo SNES / SFC",
        "GPLv2",
    ),
    sw(
        "mednafen_supafaust_libretro",
        "Beetle Supafaust",
        "Nintendo SNES / SFC",
        "GPLv2+",
    ),
    sw("bsnes_libretro", "bsnes", "Nintendo SNES / SFC", "GPLv3"),
    sw(
        "bsnes-jg_libretro",
        "bsnes-jg",
        "Nintendo SNES / SFC",
        "GPLv3",
    ),
    sw(
        "mesen-s_libretro",
        "Mesen-S",
        "SNES / Game Boy / Color",
        "GPLv3",
    ),
    sw(
        "bsnes2014_accuracy_libretro",
        "bsnes 2014 Accuracy",
        "Nintendo SNES / SFC",
        "GPLv3",
    ),
    sw(
        "bsnes2014_balanced_libretro",
        "bsnes 2014 Balanced",
        "Nintendo SNES / SFC",
        "GPLv3",
    ),
    sw(
        "bsnes2014_performance_libretro",
        "bsnes 2014 Performance",
        "Nintendo SNES / SFC",
        "GPLv3",
    ),
    sw(
        "bsnes_cplusplus98_libretro",
        "bsnes C++98 (v085)",
        "Nintendo SNES / SFC",
        "GPLv3",
    ),
    sw(
        "bsnes_hd_beta_libretro",
        "bsnes-hd beta",
        "Nintendo SNES / SFC",
        "GPLv3",
    ),
    sw(
        "bsnes_mercury_accuracy_libretro",
        "bsnes-mercury Accuracy",
        "Nintendo SNES / SFC",
        "GPLv3",
    ),
    sw(
        "nside_sfc_balanced_libretro",
        "nSide (Super Famicom Balanced)",
        "Nintendo SNES / SFC",
        "GPLv3",
    ),
    sw(
        "snes9x2002_libretro",
        "Snes9x 2002",
        "Nintendo SNES / SFC",
        "Non-commercial",
    ),
    sw(
        "snes9x2005_plus_libretro",
        "Snes9x 2005 Plus",
        "Nintendo SNES / SFC",
        "Non-commercial",
    ),
    sw(
        "cdi2015_libretro",
        "Philips CDi 2015",
        "Philips CDi",
        "GPLv2+",
    ),
    sw(
        "same_cdi_libretro",
        "SAME CDi (Git)",
        "Philips CDi",
        "GPLv2+",
    ),
    sw("clownmdemu_libretro", "ClownMDEmu", "Sega MD/CD", "AGPLv3"),
    sw("smsplus_libretro", "SMS Plus GX", "Sega MS/GG", "GPLv2"),
    sw(
        "genesis_plus_gx_wide_libretro",
        "Genesis Plus GX Wide",
        "Sega MS/GG/MD/CD",
        "Non-commercial",
    ),
    sw("ymir_libretro", "Emir", "Sega Saturn", "GPLv3"),
    gl(
        "yabasanshiro_libretro",
        "YabaSanshiro",
        "Sega Saturn",
        "GPLv2",
    ),
    sw("yabause_libretro", "Yabause", "Sega Saturn", "GPLv2"),
    sw(
        "race_libretro",
        "RACE",
        "SNK Neo Geo Pocket / Color",
        "GPLv2",
    ),
    sw("dosbox_libretro", "DOSBox", "DOS", "GPLv2"),
    sw("dosbox_core_libretro", "DOSBox-core", "DOS", "GPLv2"),
    sw("dosbox_svn_libretro", "DOSBox-SVN", "DOS", "GPLv2"),
    sw("rust_dos_libretro", "Rust-DOS", "MS-DOS", "GPLv2+"),
    sw("applewin_libretro", "AppleWin", "Apple II", "GPLv2"),
    sw("b2_libretro", "b2", "Acorn BBC Micro / Master", "GPLv3"),
    sw("bbkemu_libretro", "BBKEmu", "BBK Electronic Dictionary", "GPLv3+"),
    sw("gam4980_libretro", "GAM4980", "Longman 4980", "GPLv3+"),
    sw("bk_libretro", "bk", "Elektronika BK-0010 / BK-0011M", "HPND"),
    sw("coolbaremu_libretro", "CoolbarEmu", "Coolbar", "BSD-3-Clause"),
];

pub fn find(core_id: &str) -> Option<&'static CatalogEntry> {
    CATALOG.iter().find(|c| c.id == core_id)
}

/// Cores locais / fora do buildbot oficial cujos sistemas o ReEmu conhece
/// mesmo sem entrada em [`CATALOG`] (evita que a aba Cores tente baixá-los do
/// buildbot quando não existem lá).
const LOCAL_CORE_SYSTEMS: &[(&str, &str)] = &[("frotz_libretro", "Infocom Z-Machine")];

/// Ids de sistema (os da varredura, `library_scan::systems`) que um core do
/// catálogo atende, tirados do texto `systems` dele. Serve pra escolher o
/// core de um jogo pelo SISTEMA antes da extensão — `.bin` é aceito por
/// dezenas de cores, e a ordem alfabética mandava jogo de Mega Drive pro
/// a5200. Core fora do catálogo (e fora de [`LOCAL_CORE_SYSTEMS`]) → vazio.
pub fn system_ids(core_id: &str) -> Vec<&'static str> {
    if let Some(c) = find(core_id) {
        return systems_from_text(c.systems);
    }
    LOCAL_CORE_SYSTEMS
        .iter()
        .find(|(id, _)| *id == core_id)
        .map_or_else(Vec::new, |(_, systems)| systems_from_text(systems))
}

fn systems_from_text(text: &str) -> Vec<&'static str> {
    let t = text.to_lowercase();
    // palavra inteira (separada por espaço, `/`, `(`…): "nes" não casa
    // "genesis", "md" não casa "mdx"
    let words: Vec<&str> = t
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|w| !w.is_empty())
        .collect();
    let word = |w: &str| words.contains(&w);
    let has = |s: &str| t.contains(s);
    // "Game Boy Advance" não é Game Boy
    let without_gba = t.replace("game boy advance", "");
    let mut out = Vec::new();
    let mut add = |cond: bool, id: &'static str| {
        if cond && !out.contains(&id) {
            out.push(id);
        }
    };
    add(has("snes") || has("super nintendo") || word("sfc"), "snes");
    add(word("nes") || has("famicom"), "nes");
    add(has("game boy advance") || word("gba"), "gba");
    let gb = without_gba.contains("game boy") || word("gb") || word("gbc");
    add(gb, "gb");
    add(gb, "gbc");
    add(has("nintendo ds") || word("nds"), "nds");
    add(has("nintendo 3ds"), "n3ds");
    add(has("virtual boy"), "vb");
    add(has("nintendo 64"), "n64");
    add(has("gamecube") || word("ngc"), "gamecube");
    // "Wii U" é outro sistema.
    add(word("wii") && !has("wii u"), "wii");
    add(has("wii u"), "wiiu");
    add(word("triforce"), "triforce");
    add(
        has("mega drive") || has("genesis") || word("md"),
        "megadrive",
    );
    add(has("master system") || word("ms"), "mastersystem");
    add(has("game gear") || word("gg"), "gamegear");
    add(has("sg-1000"), "sg1000");
    add(
        has("sega") && (has("sega cd") || word("cd")) || has("mega-cd"),
        "segacd",
    );
    add(word("32x"), "sega32x");
    add(has("saturn"), "saturn");
    add(has("dreamcast"), "dreamcast");
    add(has("naomi"), "naomi");
    add(has("atomiswave"), "atomiswave");
    add(has("model 3"), "model3");
    let pce = has("pc engine") || has("turbografx") || has("supergrafx");
    add(pce, "pcengine");
    add(pce && word("cd"), "pcenginecd");
    add(has("supergrafx"), "supergrafx");
    add(has("pc-fx"), "pcfx");
    add(has("playstation 2"), "ps2");
    add(has("playstation 3"), "ps3");
    add(has("playstation vita"), "psvita");
    add(
        has("playstation")
            && !has("playstation 2")
            && !has("playstation 3")
            && !has("playstation vita"),
        "psx",
    );
    add(word("psp"), "psp");
    add(word("xbox") && !has("xbox 360"), "xbox");
    add(has("xbox 360"), "xbox360");
    add(has("neo geo cd"), "neogeocd");
    add(
        !word("arcade") && (has("neo geo aes") || has("neo geo mvs")),
        "neogeo",
    );
    add(has("neo geo pocket"), "ngp");
    add(
        has("arcade") || word("cps") || word("mame") || has("neo geo /"),
        "arcade",
    );
    add(has("atari 2600"), "atari2600");
    add(has("5200"), "atari5200");
    add(has("7800"), "atari7800");
    add(has("atari 8-bit"), "atari8bit");
    add(has("atari st"), "atarist");
    add(has("lynx"), "lynx");
    add(has("jaguar"), "jaguar");
    add(has("wonderswan"), "wonderswan");
    add(has("pokémon mini") || has("pokemon mini"), "pokemini");
    add(has("supervision"), "supervision");
    add(word("msx"), "msx");
    add(has("chip-8"), "chip8");
    add(word("arduboy"), "arduboy");
    add(word("uzebox"), "uzebox");
    add(word("vaporspec"), "vaporspec");
    add(word("gametank"), "gametank");
    add(has("mega duck") || has("cougar boy"), "megaduck");
    add(has("handheld electronic"), "handheld_electronic");
    add(has("arcadia 2001"), "arcadia");
    add(has("interton vc 4000"), "vc4000");
    add(has("elektor tv games computer"), "elektor");
    add(has("colecovision"), "coleco");
    add(has("commodore 64") || has("c64"), "c64");
    add(has("commodore 128") || word("c128"), "c128");
    add(has("vic-20"), "vic20");
    add(has("plus/4"), "plus4");
    add(has("commodore pet"), "pet");
    add(has("cbm-ii"), "cbm2");
    add(has("cbm-5x0"), "cbm5x0");
    add(has("pc-98"), "pc98");
    add(has("pc-88"), "pc88");
    add(has("sharp x1"), "sharp_x1");
    add(has("fm towns"), "fm_towns");
    add(has("macintosh"), "mac68k");
    add(has("thomson mo/to"), "thomson_moto");
    add(has("pc/xt"), "pcxt");
    add(has("commander x16"), "commander_x16");
    add(word("galaksija"), "galaksija");
    add(has("p2000t"), "p2000t");
    add(has("channel f"), "channelf");
    add(has("super cassette vision"), "scv");
    add(
        has("cassette vision") && !has("super cassette vision"),
        "cassettevision",
    );
    add(has("hyperscan"), "hyperscan");
    add(has("playdia"), "playdia");
    add(has("v.flash"), "vflash");
    add(word("pico-8"), "pico8");
    add(has("ti-83"), "ti83");
    add(has("palm os"), "palm_os");
    add(has("pocketstation"), "pocketstation");
    add(has("tamagotchi"), "tamagotchi");
    add(has("dingoo"), "dingoo");
    add(has("p/ece"), "piece");
    add(word("spmp8000"), "spmp8000");
    add(word("native32"), "native32");
    add(has("java me"), "j2me");
    add(has("z-machine"), "zmachine");
    add(has("enterprise"), "enterprise");
    add(has("apple ii"), "apple_ii");
    add(has("bbc micro"), "bbcmicro");
    add(has("bbk electronic dictionary"), "bbk");
    add(has("longman 4980"), "gam4980");
    add(has("elektronika bk"), "bk");
    add(word("coolbar"), "coolbar");
    // "Doom 3" é o motor do boom3, não o Doom do PrBoom.
    add(word("doom") && !has("doom 3"), "doom");
    add(has("doom 3"), "doom3");
    add(has("tomb raider"), "openlara");
    add(has("3d engine"), "3dengine");
    add(word("nuon"), "nuon");
    add(has("duke nukem 3d"), "duke3d");
    add(word("vircon32"), "vircon32");
    add(has("cave story"), "cavestory");
    add(has("powder toy"), "powdertoy");
    add(word("omicron"), "omicron");
    add(word("tic-80"), "tic80");
    add(has("amiga"), "amiga");
    add(word("x68000"), "x68000");
    add(word("laserdisc"), "laserdisc");
    add(has("zx spectrum"), "zxspectrum");
    add(word("zx81") || has("zx 81"), "zx81");
    add(has("amstrad cpc"), "amstradcpc");
    add(word("dos") || has("ms-dos"), "dos");
    add(has("scummvm"), "scummvm");
    add(word("3do"), "3do");
    add(has("intellivision"), "intellivision");
    add(has("odyssey"), "odyssey2");
    add(has("vectrex"), "vectrex");
    add(word("cdi"), "cdi");
    out
}

pub(crate) fn buildbot_os() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "apple/osx"
    } else {
        "linux"
    }
}

pub(crate) fn dylib_ext() -> &'static str {
    if cfg!(target_os = "windows") {
        "dll"
    } else if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    }
}

fn download_url(core_id: &str) -> String {
    format!(
        "https://buildbot.libretro.com/nightly/{}/x86_64/latest/{}.{}.zip",
        buildbot_os(),
        core_id,
        dylib_ext()
    )
}

/// Baixa o `<core_id>` do buildbot e extrai o dylib pra `cores_dir`.
/// Devolve o caminho instalado.
pub async fn download(cores_dir: &Path, core_id: &str) -> Result<PathBuf, CatalogError> {
    match find(core_id) {
        None => return Err(format!("`{core_id}` não está no catálogo").into()),
        Some(entry) if !entry.available_here() => {
            return Err(format!("`{core_id}` só tem pacote para Linux x64").into())
        }
        Some(_) => {}
    }
    let url = download_url(core_id);
    log::info!("baixando core: {url}");
    let resp = net::http::client()
        .get(&url)
        .send()
        .await
        .map_err(|e| CatalogError::http("download", e))?
        .error_for_status()
        .map_err(|e| CatalogError::http("download", e))?;
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| CatalogError::http("download", e))?;

    let cores_dir = cores_dir.to_path_buf();
    let so_name = format!("{core_id}.{}", dylib_ext());
    tokio::task::spawn_blocking(move || -> Result<PathBuf, CatalogError> {
        std::fs::create_dir_all(&cores_dir)?;
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .map_err(|e| CatalogError::Corrupt(format!("zip inválido: {e}")))?;
        let mut entry = zip
            .by_name(&so_name)
            .map_err(|_| CatalogError::Corrupt(format!("`{so_name}` não está no zip")))?;
        let tmp = cores_dir.join(format!("{so_name}.part"));
        let mut out = std::fs::File::create(&tmp)?;
        std::io::copy(&mut entry, &mut out)?;
        drop(out);
        install_keeping_previous(&cores_dir, &so_name, &tmp)
    })
    .await
    .map_err(|e| CatalogError::Other(e.to_string()))?
}

/// Pasta da versão anterior de cada core. A descoberta não entra em subpastas.
fn previous_dir(cores_dir: &Path) -> PathBuf {
    cores_dir.join("previous")
}

/// Põe `tmp` no lugar do core e guarda o que estava lá como versão anterior: o
/// buildbot só tem a última compilação, então é a única volta possível. Mover
/// funciona mesmo com a DLL carregada; sobrescrever, no Windows, não.
fn install_keeping_previous(
    cores_dir: &Path,
    so_name: &str,
    tmp: &Path,
) -> Result<PathBuf, CatalogError> {
    let dest = cores_dir.join(so_name);
    if !dest.is_file() {
        std::fs::rename(tmp, &dest)?;
        return Ok(dest);
    }
    let previous = previous_dir(cores_dir);
    std::fs::create_dir_all(&previous)?;
    let kept = previous.join(so_name);
    // a anterior da anterior não fica: uma cópia por core
    let aside = previous.join(format!("{so_name}.old"));
    let had_kept = kept.is_file();
    if had_kept {
        std::fs::rename(&kept, &aside)?;
    }
    let swapped = std::fs::rename(&dest, &kept).and_then(|()| std::fs::rename(tmp, &dest));
    if let Err(e) = swapped {
        // desfaz: o core instalado continua o que estava
        if !dest.is_file() {
            let _ = std::fs::rename(&kept, &dest);
        }
        if had_kept {
            let _ = std::fs::rename(&aside, &kept);
        }
        let _ = std::fs::remove_file(tmp);
        return Err(e.into());
    }
    let _ = std::fs::remove_file(&aside);
    Ok(dest)
}

/// Tem versão anterior guardada?
pub fn has_previous(cores_dir: &Path, core_id: &str) -> bool {
    previous_dir(cores_dir)
        .join(format!("{core_id}.{}", dylib_ext()))
        .is_file()
}

/// Volta para a versão anterior; a que estava instalada passa a ser a anterior.
pub fn restore_previous(cores_dir: &Path, core_id: &str) -> Result<(), CatalogError> {
    let so_name = format!("{core_id}.{}", dylib_ext());
    let kept = previous_dir(cores_dir).join(&so_name);
    if !kept.is_file() {
        return Err(CatalogError::NotFound("não há versão anterior".into()));
    }
    let tmp = cores_dir.join(format!("{so_name}.part"));
    std::fs::rename(&kept, &tmp)?;
    install_keeping_previous(cores_dir, &so_name, &tmp).map(|_| ())
}

/// Remove o dylib de um core instalado e a versão anterior dele.
pub fn remove(cores_dir: &Path, core_id: &str) -> Result<(), CatalogError> {
    let path = cores_dir.join(format!("{core_id}.{}", dylib_ext()));
    if !path.is_file() {
        return Err(CatalogError::NoCore("core não está instalado".into()));
    }
    std::fs::remove_file(&path)?;
    let _ =
        std::fs::remove_file(previous_dir(cores_dir).join(format!("{core_id}.{}", dylib_ext())));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_keeps_one_previous_and_restores() {
        let dir = std::env::temp_dir().join(format!("reemu-core-prev-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let so = format!("x_libretro.{}", dylib_ext());
        let install = |content: &str| {
            let tmp = dir.join("novo.part");
            std::fs::write(&tmp, content).unwrap();
            install_keeping_previous(&dir, &so, &tmp).unwrap();
        };
        let read = |p: PathBuf| std::fs::read_to_string(p).unwrap();

        install("v1");
        assert!(!has_previous(&dir, "x_libretro"));
        install("v2");
        install("v3");
        assert_eq!(read(dir.join(&so)), "v3");
        assert_eq!(read(previous_dir(&dir).join(&so)), "v2");
        assert_eq!(std::fs::read_dir(previous_dir(&dir)).unwrap().count(), 1);

        // voltar troca as duas, então dá para desfazer
        restore_previous(&dir, "x_libretro").unwrap();
        assert_eq!(read(dir.join(&so)), "v2");
        assert_eq!(read(previous_dir(&dir).join(&so)), "v3");

        remove(&dir, "x_libretro").unwrap();
        assert!(!has_previous(&dir, "x_libretro"));
        assert_eq!(
            restore_previous(&dir, "x_libretro")
                .unwrap_err()
                .to_string(),
            "não há versão anterior"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn catalog_ids_are_libretro_stems_and_unique() {
        let mut ids: Vec<&str> = CATALOG.iter().map(|c| c.id).collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n, "ids duplicados no catálogo");
        assert!(CATALOG.iter().all(|c| c.id.ends_with("_libretro")));
        // nomes de sistema não-vazios
        assert!(CATALOG
            .iter()
            .all(|c| !c.systems.is_empty() && !c.name.is_empty()));
    }

    #[test]
    fn url_shape() {
        let u = download_url("fceumm_libretro");
        assert!(u.starts_with("https://buildbot.libretro.com/nightly/"));
        assert!(u.ends_with("/fceumm_libretro.so.zip") || u.ends_with("/fceumm_libretro.dll.zip"));
    }

    #[test]
    fn linux_only_cores_stay_out_of_other_systems() {
        let omicron = find("omicron_libretro").unwrap();
        assert_eq!(omicron.available_here(), cfg!(target_os = "linux"));
        assert!(find("fceumm_libretro").unwrap().available_here());
        assert!(
            LINUX_ONLY.iter().all(|id| find(id).is_some()),
            "{LINUX_ONLY:?}"
        );
    }

    #[test]
    fn pcee2_keeps_memory_cards_with_lrps2_unless_the_user_chose() {
        use std::collections::HashMap;
        assert_eq!(
            app_option_default("pcee2_libretro", "pcsx2_memcard_folder"),
            Some("system")
        );
        assert_eq!(
            app_option_default("pcsx2_libretro", "pcsx2_memcard_folder"),
            None
        );
        let mut v = HashMap::new();
        apply_app_option_defaults("pcee2_libretro", &mut v);
        assert_eq!(
            v.get("pcsx2_memcard_folder").map(String::as_str),
            Some("system")
        );
        // a escolha do usuário fica
        let mut v = HashMap::from([("pcsx2_memcard_folder".to_string(), "saves".to_string())]);
        apply_app_option_defaults("pcee2_libretro", &mut v);
        assert_eq!(
            v.get("pcsx2_memcard_folder").map(String::as_str),
            Some("saves")
        );
        // outros cores não recebem nada
        let mut v = HashMap::new();
        apply_app_option_defaults("pcsx2_libretro", &mut v);
        assert!(v.is_empty());
    }

    #[test]
    fn renderers_list_every_api_the_app_runs() {
        let of = |id: &str| CATALOG.iter().find(|e| e.id == id).unwrap().renderers();
        assert_eq!(of("ppsspp_libretro"), ["opengl", "vulkan", "directx"]);
        assert_eq!(of("swanstation_libretro"), ["opengl", "vulkan", "directx"]);
        assert_eq!(of("mednafen_psx_hw_libretro"), ["opengl", "vulkan"]);
        assert_eq!(of("pcsx2_libretro"), ["opengl", "vulkan", "directx"]);
        assert_eq!(of("parallel_n64_libretro"), ["opengl", "vulkan"]);
        assert_eq!(of("dolphin_libretro"), ["opengl", "vulkan", "directx"]);
        assert_eq!(of("flycast_libretro"), ["opengl", "vulkan", "directx"]);
        assert_eq!(of("parallel_dc_libretro"), ["opengl", "vulkan", "directx"]);
        assert!(of("fceumm_libretro").is_empty());
        // Toda entrada da tabela existe no catálogo.
        for (id, _) in MORE_RENDERERS {
            assert!(CATALOG.iter().any(|e| e.id == *id), "{id}");
        }
    }

    #[test]
    fn dolphin_maps_to_gamecube_wii_and_triforce_opengl() {
        let entry = find("dolphin_libretro").expect("dolphin no catalogo");
        assert!(matches!(entry.hw, CoreHw::OpenGl));
        assert_eq!(
            system_ids("dolphin_libretro"),
            vec!["gamecube", "wii", "triforce"]
        );
        assert!(!systems_from_text("Nintendo Wii U").contains(&"wii"));
    }

    #[test]
    fn app_renderer_option_only_for_cores_that_ask_the_app() {
        let flycast = app_renderer_choices("flycast_libretro").unwrap();
        assert_eq!(&flycast[..3], ["default", "opengl", "vulkan"]);
        assert_eq!(flycast.contains(&"d3d11"), cfg!(windows));
        assert!(!flycast.contains(&"d3d12"), "o Flycast não tem Direct3D 12");
        let pdc = app_renderer_choices("parallel_dc_libretro").unwrap();
        assert_eq!(&pdc[..3], ["default", "opengl", "vulkan"]);
        assert_eq!(pdc.contains(&"d3d11"), cfg!(windows));
        assert_eq!(pdc.contains(&"d3d12"), cfg!(windows));
        let dolphin = app_renderer_choices("C:/cores/dolphin_libretro.dll").unwrap();
        assert_eq!(&dolphin[..3], ["default", "opengl", "vulkan"]);
        assert_eq!(dolphin.contains(&"d3d12"), cfg!(windows));
        assert!(app_renderer_choices("pcsx2_libretro").is_none());
    }

    /// **Teste de fumaça do catálogo** (fora do `cargo test` normal —
    /// baixa ~1-2 GB). Pra cada core: baixa pelo mesmo `download` do app e
    /// abre com `reemu-core-host --probe` num processo à parte (core que
    /// cai no `retro_init` derruba só o probe). Roda no workflow
    /// `catalog-smoke.yml` (Linux e Windows); à mão:
    ///
    /// ```text
    /// cargo build -p core-host-desktop
    /// cargo test -p reemu-desktop --lib catalog_smoke -- --ignored --nocapture
    /// ```
    ///
    /// `REEMU_SMOKE_ONLY=fceumm_libretro,vbam_libretro` restringe a lista;
    /// `REEMU_CORE_HOST` aponta outro binário. `REEMU_HATARI_TOS` aponta
    /// o firmware local para a fumaça de Atari ST. `REEMU_PX68K_BIOS_DIR` aponta
    /// uma pasta com IPL e CGROM para o PX68k. Com `GITHUB_STEP_SUMMARY`
    /// escreve a tabela no resumo do job.
    /// Onde cada thread do probe travado está parada no kernel (Linux:
    /// `/proc/<pid>/task/*/{comm,wchan,syscall}`) — pra falha que só
    /// acontece no runner do CI dizer a causa sem precisar de gdb lá.
    fn hang_diagnostics(pid: u32) -> String {
        let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) else {
            return String::new();
        };
        let read = |p: std::path::PathBuf| {
            std::fs::read_to_string(p)
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };
        let threads: Vec<String> = tasks
            .flatten()
            .map(|t| {
                let d = t.path();
                let syscall = read(d.join("syscall"));
                let nr = syscall.split(' ').next().unwrap_or("?").to_string();
                format!(
                    "{} (wchan {}, syscall {nr})",
                    read(d.join("comm")),
                    read(d.join("wchan"))
                )
            })
            .collect();
        format!(" — threads: {}", threads.join("; "))
    }

    #[test]
    fn system_ids_from_catalog_text() {
        let ids = |t| systems_from_text(t);
        assert_eq!(ids("NES / Famicom"), vec!["nes"]);
        assert_eq!(ids("Mega Drive / Genesis"), vec!["megadrive"]);
        assert_eq!(ids("Super Nintendo"), vec!["snes"]);
        assert_eq!(ids("Game Boy Advance / GB / GBC"), vec!["gba", "gb", "gbc"]);
        assert_eq!(ids("Nintendo Game Boy Advance"), vec!["gba"]);
        assert_eq!(ids("Game Boy / Color"), vec!["gb", "gbc"]);
        assert_eq!(system_ids("DoubleCherryGB_libretro"), vec!["gb", "gbc"]);
        assert_eq!(system_ids("hatari_libretro"), vec!["atarist"]);
        assert_eq!(system_ids("hatari2014_libretro"), vec!["atarist"]);
        assert_eq!(system_ids("hatarib_libretro"), vec!["atarist"]);
        assert_eq!(system_ids("px68k_libretro"), vec!["x68000"]);
        assert_eq!(system_ids("dirksimple_libretro"), vec!["laserdisc"]);
        assert_eq!(system_ids("hypseushw_libretro"), vec!["laserdisc"]);
        assert_eq!(system_ids("openmsx_libretro"), vec!["msx"]);
        assert_eq!(system_ids("jaxe_libretro"), vec!["chip8"]);
        assert_eq!(system_ids("ardens_libretro"), vec!["arduboy"]);
        assert_eq!(system_ids("arduous_libretro"), vec!["arduboy"]);
        assert_eq!(system_ids("uzem_libretro"), vec!["uzebox"]);
        assert_eq!(system_ids("vaporspec_libretro"), vec!["vaporspec"]);
        assert_eq!(system_ids("gametank_libretro"), vec!["gametank"]);
        assert_eq!(system_ids("sameduck_libretro"), vec!["megaduck"]);
        assert_eq!(system_ids("gw_libretro"), vec!["handheld_electronic"]);
        assert_eq!(
            system_ids("amiarcadia_libretro"),
            vec!["arcadia", "vc4000", "elektor"]
        );
        assert_eq!(system_ids("81_libretro"), vec!["zx81"]);
        assert_eq!(system_ids("mesen-s_libretro"), vec!["snes", "gb", "gbc"]);
        assert_eq!(
            system_ids("mesen2_libretro"),
            vec![
                "snes",
                "nes",
                "gba",
                "gb",
                "gbc",
                "mastersystem",
                "gamegear",
                "pcengine",
                "pcenginecd",
                "supergrafx",
                "wonderswan"
            ]
        );
        assert_eq!(
            ids("Mega Drive / Master System / Game Gear / SG-1000 / Sega CD"),
            vec!["megadrive", "mastersystem", "gamegear", "sg1000", "segacd"]
        );
        assert_eq!(ids("Sega MD/CD"), vec!["megadrive", "segacd"]);
        assert_eq!(ids("Atari 5200"), vec!["atari5200"]);
        assert_eq!(ids("Atari 2600"), vec!["atari2600"]);
        assert_eq!(ids("PlayStation"), vec!["psx"]);
        assert_eq!(ids("PlayStation 2"), vec!["ps2"]);
        assert_eq!(ids("PlayStation 3"), vec!["ps3"]);
        assert_eq!(ids("PlayStation Vita"), vec!["psvita"]);
        assert_eq!(ids("Xbox"), vec!["xbox"]);
        assert_eq!(ids("Xbox 360"), vec!["xbox360"]);
        assert_eq!(
            ids("Dreamcast / NAOMI / Atomiswave"),
            vec!["dreamcast", "naomi", "atomiswave"]
        );
        assert_eq!(
            ids("PC Engine / SuperGrafx / CD"),
            vec!["pcengine", "pcenginecd", "supergrafx"]
        );
        assert_eq!(ids("Neo Geo / CPS / arcade"), vec!["arcade"]);
        assert_eq!(system_ids("fbalpha2012_cps1_libretro"), vec!["arcade"]);
        assert_eq!(system_ids("fbalpha2012_cps2_libretro"), vec!["arcade"]);
        assert_eq!(system_ids("fbalpha2012_cps3_libretro"), vec!["arcade"]);
        assert_eq!(system_ids("fbalpha2012_neogeo_libretro"), vec!["arcade"]);
        assert_eq!(system_ids("geolith_libretro"), vec!["neogeocd", "neogeo"]);
        assert_eq!(system_ids("rust_dos_libretro"), vec!["dos"]);
        assert_eq!(system_ids("applewin_libretro"), vec!["apple_ii"]);
        assert_eq!(system_ids("b2_libretro"), vec!["bbcmicro"]);
        assert_eq!(system_ids("bbkemu_libretro"), vec!["bbk"]);
        assert_eq!(system_ids("gam4980_libretro"), vec!["gam4980"]);
        assert_eq!(system_ids("bk_libretro"), vec!["bk"]);
        assert_eq!(system_ids("coolbaremu_libretro"), vec!["coolbar"]);
        assert_eq!(system_ids("supermodel_libretro"), vec!["model3"]);
        assert_eq!(system_ids("prboom_libretro"), vec!["doom"]);
        assert_eq!(system_ids("openlara_libretro"), vec!["openlara"]);
        assert_eq!(system_ids("boom3_libretro"), vec!["doom3"]);
        assert_eq!(system_ids("3dengine_libretro"), vec!["3dengine"]);
        assert_eq!(system_ids("nuance_libretro"), vec!["nuon"]);
        assert_eq!(system_ids("eduke32_libretro"), vec!["duke3d"]);
        assert_eq!(system_ids("uzdoom_libretro"), vec!["doom"]);
        assert_eq!(system_ids("vircon32_libretro"), vec!["vircon32"]);
        assert_eq!(system_ids("doukutsu_rs_libretro"), vec!["cavestory"]);
        assert_eq!(system_ids("thepowdertoy_libretro"), vec!["powdertoy"]);
        assert_eq!(system_ids("omicron_libretro"), vec!["omicron"]);
        assert_eq!(system_ids("azahar_libretro"), vec!["n3ds"]);
        assert_eq!(
            system_ids("parallel_dc_libretro"),
            vec!["dreamcast", "naomi", "atomiswave"]
        );
        assert_eq!(system_ids("citra_libretro"), vec!["n3ds"]);
        assert_eq!(system_ids("citra2018_libretro"), vec!["n3ds"]);
        assert_eq!(system_ids("panda3ds_libretro"), vec!["n3ds"]);
        assert_eq!(system_ids("play_libretro"), vec!["ps2"]);
        assert_eq!(system_ids("pcee2_libretro"), vec!["ps2"]);
        assert_eq!(system_ids("cemu_libretro"), vec!["wiiu"]);
        assert_eq!(system_ids("rpcs3_libretro"), vec!["ps3"]);
        assert_eq!(system_ids("vita3k_libretro"), vec!["psvita"]);
        assert_eq!(system_ids("xemu_libretro"), vec!["xbox"]);
        assert_eq!(system_ids("xenia_edge_libretro"), vec!["xbox360"]);
        assert_eq!(system_ids("tic80_libretro"), vec!["tic80"]);
        assert_eq!(system_ids("vice_x128_libretro"), vec!["c128"]);
        assert_eq!(system_ids("vice_xvic_libretro"), vec!["vic20"]);
        assert_eq!(system_ids("vice_xplus4_libretro"), vec!["plus4"]);
        assert_eq!(system_ids("vice_xpet_libretro"), vec!["pet"]);
        assert_eq!(system_ids("vice_xcbm2_libretro"), vec!["cbm2"]);
        assert_eq!(system_ids("vice_xcbm5x0_libretro"), vec!["cbm5x0"]);
        assert_eq!(system_ids("np2kai_libretro"), vec!["pc98"]);
        assert_eq!(system_ids("nekop2_libretro"), vec!["pc98"]);
        assert_eq!(system_ids("quasi88_libretro"), vec!["pc88"]);
        assert_eq!(system_ids("x1_libretro"), vec!["sharp_x1"]);
        assert_eq!(system_ids("geartowns_libretro"), vec!["fm_towns"]);
        assert_eq!(system_ids("minivmac_libretro"), vec!["mac68k"]);
        assert_eq!(system_ids("theodore_libretro"), vec!["thomson_moto"]);
        assert_eq!(system_ids("virtualxt_libretro"), vec!["pcxt"]);
        assert_eq!(system_ids("x16emu_libretro"), vec!["commander_x16"]);
        assert_eq!(system_ids("galaksija_libretro"), vec!["galaksija"]);
        assert_eq!(system_ids("m2000_libretro"), vec!["p2000t"]);
        assert_eq!(system_ids("freechaf_libretro"), vec!["channelf"]);
        assert_eq!(system_ids("emuscv_libretro"), vec!["scv"]);
        assert_eq!(system_ids("pd777_libretro"), vec!["cassettevision"]);
        assert_eq!(system_ids("hyperscanemu_libretro"), vec!["hyperscan"]);
        assert_eq!(system_ids("playdiaemu_libretro"), vec!["playdia"]);
        assert_eq!(system_ids("flashem_libretro"), vec!["vflash"]);
        assert_eq!(system_ids("retro8_libretro"), vec!["pico8"]);
        assert_eq!(system_ids("numero_libretro"), vec!["ti83"]);
        assert_eq!(system_ids("mu_libretro"), vec!["palm_os"]);
        assert_eq!(system_ids("pokket_libretro"), vec!["pocketstation"]);
        assert_eq!(system_ids("tamalibretro_libretro"), vec!["tamagotchi"]);
        assert_eq!(system_ids("dingooemu_libretro"), vec!["dingoo"]);
        assert_eq!(system_ids("piece_libretro"), vec!["piece"]);
        assert_eq!(system_ids("spmp8000emu_libretro"), vec!["spmp8000"]);
        assert_eq!(system_ids("native32emu_libretro"), vec!["native32"]);
        assert_eq!(system_ids("squirreljme_libretro"), vec!["j2me"]);
        assert_eq!(system_ids("mojozork_libretro"), vec!["zmachine"]);
        assert_eq!(system_ids("frotz_libretro"), vec!["zmachine"]);
        assert_eq!(system_ids("ep128emu_core_libretro"), vec!["enterprise"]);
        let sem: Vec<_> = CATALOG
            .iter()
            .filter(|c| systems_from_text(c.systems).is_empty())
            .map(|c| (c.id, c.systems))
            .collect();
        assert!(sem.is_empty(), "sem sistema: {sem:?}");
    }

    /// Falhas conhecidas e explicadas: aparecem na tabela como
    /// "conhecido" e não derrubam o job. Tirar daqui quando resolver.
    const KNOWN_BROKEN: &[(&str, &str)] = &[(
        "ep128emu_core_libretro",
        "cai numa thread de emulação que o próprio core sobe no retro_init \
             (sem jogo, sem as ROMs opcionais do Enterprise) — binário sem símbolos",
    )];

    /// Só no Windows (no Linux rodam os 180 quadros). Desde 2026-09-28 a fumaça
    /// semanal ficava vermelha toda segunda por causa deles, e uma regressão
    /// real passaria batida (TASKS.md, "Stella trava no Windows na fumaça do
    /// catálogo"). Continuam na tabela como "conhecido"; a investigação segue
    /// no TASKS.
    const KNOWN_BROKEN_WINDOWS: &[(&str, &str)] = &[
        (
            "stella_libretro",
            "passa de 60 s rodando a ROM de teste só no Windows (desde o VFS v3, 2026-09-26)",
        ),
        (
            "stella2023_libretro",
            "passa de 60 s rodando a ROM de teste só no Windows (desde o VFS v3, 2026-09-26)",
        ),
    ];

    /// Motivo conhecido de falha de `core_id` neste sistema, se houver.
    fn known_broken(core_id: &str) -> Option<&'static str> {
        KNOWN_BROKEN
            .iter()
            .chain(if cfg!(windows) {
                KNOWN_BROKEN_WINDOWS
            } else {
                &[]
            })
            .find(|k| k.0 == core_id)
            .map(|k| k.1)
    }

    /// Roda o `reemu-core-host` com `args` (probe ou run) e espera até 60 s.
    /// Devolve o status (`None` = travou e foi morto), o stdout e, se travou,
    /// o diagnóstico das threads.
    fn run_host(
        host: &std::path::Path,
        core: &std::path::Path,
        args: &[&std::ffi::OsStr],
        out_path: &std::path::Path,
    ) -> (Option<std::process::ExitStatus>, String, String) {
        run_host_env(host, core, args, out_path, &[])
    }

    /// `run_host` com variáveis de ambiente para o processo (ex.:
    /// `REEMU_RUN_DUMP`).
    fn run_host_env(
        host: &std::path::Path,
        core: &std::path::Path,
        args: &[&std::ffi::OsStr],
        out_path: &std::path::Path,
        envs: &[(&str, &std::ffi::OsStr)],
    ) -> (Option<std::process::ExitStatus>, String, String) {
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};
        // Caminho absoluto: a pasta de trabalho do filho muda logo abaixo.
        let host = std::path::absolute(host).unwrap_or_else(|_| host.to_path_buf());
        let mut cmd = Command::new(host);
        cmd.envs(envs.iter().copied());
        // Pasta de trabalho temporária (a do arquivo de saída): cores gravam
        // arquivos nela (`grpfiles.cache` do EDuke32, `imgui.ini` do
        // doukutsu-rs), e a pasta do teste é a do crate, dentro do repositório.
        if let Some(dir) = out_path.parent() {
            cmd.current_dir(dir);
        }
        // mesmo tratamento do app pra core que pede pilha executável
        if let Some((k, v)) = core_loader_desktop::exec_stack_env(core) {
            cmd.env(k, v);
        }
        // e pra core que grava na pasta do usuário (Play!): pasta pessoal
        // própria ao lado do arquivo de saída, nunca a do usuário
        if let Some(dir) = out_path.parent() {
            if let Some((k, v)) = core_loader_desktop::core_home_env(dir, &core.to_string_lossy()) {
                let _ = std::fs::create_dir_all(&v);
                cmd.env(k, v);
            }
        }
        // stdout num ARQUIVO, não pipe: core que imprime muito enchia o pipe
        // (lido só no fim) e travava o processo
        let out_file = std::fs::File::create(out_path).expect("arquivo de saída");
        let mut child = cmd
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::from(out_file))
            .stderr(Stdio::null())
            .spawn()
            .expect("rodar reemu-core-host");
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut hang_info = String::new();
        let status = loop {
            if let Some(st) = child.try_wait().unwrap() {
                break Some(st);
            }
            if Instant::now() > deadline {
                hang_info = hang_diagnostics(child.id());
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let out = std::fs::read(out_path)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        let _ = std::fs::remove_file(out_path);
        (status, out, hang_info)
    }

    fn smoke_has_av_and_state(output: &str) -> bool {
        output.lines().any(|line| {
            let parts: Vec<_> = line.split('\t').collect();
            matches!(parts.as_slice(), ["REEMU_RUN_OK", "180", "180", audio, "ok"]
                if audio.parse::<usize>().is_ok_and(|n| n > 0))
        })
    }

    fn hatari_smoke(host: &Path, core: &Path, cores_dir: &Path, id: &str) -> String {
        use std::ffi::OsStr;
        use std::io::Write;

        let media = cores_dir.join(format!("{id}-media"));
        std::fs::create_dir_all(&media).expect("pasta de teste do Hatari");
        // Exercita o EmuTOS embutido no hatariB.
        if id != "hatarib_libretro" {
            let Some(tos) = std::env::var_os("REEMU_HATARI_TOS") else {
                return "boot de disquete pendente (REEMU_HATARI_TOS)".into();
            };
            std::fs::copy(tos, media.join("tos.img"))
                .expect("copiar o firmware de teste do Hatari");
        }
        let disk = media.join("smoke.st");
        let archive = media.join("smoke.zip");
        let image = crate::smoke_roms::atari_st_media();
        std::fs::write(&disk, &image).expect("gravar disquete Atari ST de teste");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        zip.start_file("smoke.st", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&image).unwrap();
        drop(zip.finish().unwrap());

        for path in [disk, archive] {
            let args = [
                OsStr::new("--run"),
                cores_dir.as_os_str(),
                OsStr::new(id),
                path.as_os_str(),
                OsStr::new("360"),
                media.as_os_str(),
            ];
            let (status, output, detail) = run_host(host, core, &args, &media.join("run.txt"));
            let ran = output.lines().any(|line| {
                let fields: Vec<_> = line.split('\t').collect();
                matches!(fields.as_slice(), ["REEMU_RUN_OK", "360", colored, audio, "ok" | "diferente"]
                    if colored.parse::<usize>().is_ok_and(|n| n > 0)
                        && audio.parse::<usize>().is_ok_and(|n| n > 0))
            });
            let booted = output.lines().any(|line| {
                matches!(
                    line,
                    "REEMU_RUN_CENTER\t238\t0\t238" | "REEMU_RUN_CENTER\t239\t0\t239"
                )
            });
            if !status.is_some_and(|s| s.success()) || !ran || !booted {
                return format!(
                    "FALHA: boot Atari ST ({}): {output}{detail}",
                    path.display()
                );
            }
        }
        "360 quadros com boot de .st e ZIP, áudio; save state restaura".into()
    }

    fn px68k_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::ffi::OsStr;
        use std::io::Write;

        let Some(firmware) = std::env::var_os("REEMU_PX68K_BIOS_DIR").map(PathBuf::from) else {
            return "boot de disquete pendente (REEMU_PX68K_BIOS_DIR)".into();
        };
        let media = cores_dir.join("px68k-media");
        let keropi = media.join("keropi");
        std::fs::create_dir_all(&keropi).expect("pasta de teste do PX68k");
        for name in ["iplrom.dat", "cgrom.dat"] {
            std::fs::copy(firmware.join(name), keropi.join(name))
                .unwrap_or_else(|e| panic!("copiar {name} para a fumaça do PX68k: {e}"));
        }
        let (xdf, dim) = crate::smoke_roms::x68000_media();
        let xdf_path = media.join("boot.xdf");
        let dim_path = media.join("boot.dim");
        let zip_path = media.join("boot.zip");
        let playlist = media.join("boot.m3u");
        std::fs::write(&xdf_path, xdf).expect("gravar disquete XDF");
        std::fs::write(&dim_path, &dim).expect("gravar disquete DIM");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        zip.start_file("boot.dim", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&dim).unwrap();
        drop(zip.finish().unwrap());
        std::fs::write(&playlist, b"boot.dim\nboot.xdf\n").expect("gravar M3U");

        for path in [xdf_path, dim_path, zip_path, playlist] {
            let args = [
                OsStr::new("--run"),
                cores_dir.as_os_str(),
                OsStr::new("px68k_libretro"),
                path.as_os_str(),
                OsStr::new("360"),
                media.as_os_str(),
            ];
            let (status, output, detail) = run_host(host, core, &args, &media.join("run.txt"));
            let ran = output.lines().any(|line| {
                let fields: Vec<_> = line.split('\t').collect();
                matches!(fields.as_slice(), ["REEMU_RUN_OK", "359" | "360", _, audio, "ok" | "diferente"]
                    if audio.parse::<usize>().is_ok_and(|n| n > 0))
            });
            let booted = output
                .lines()
                .any(|line| line == "REEMU_RUN_CENTER\t230\t0\t230");
            if !status.is_some_and(|s| s.success()) || !ran || !booted {
                return format!(
                    "FALHA: boot Sharp X68000 ({}): {output}{detail}",
                    path.display()
                );
            }
        }
        "359 quadros com boot de XDF, DIM, ZIP e M3U, áudio; save state restaura".into()
    }

    fn dirksimple_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::ffi::OsStr;
        let Some(video) = std::env::var_os("REEMU_DIRKSIMPLE_OGV") else {
            return "vídeo de teste pendente (REEMU_DIRKSIMPLE_OGV)".into();
        };
        let system = cores_dir.join("dirksimple-system");
        let data = system.join("DirkSimple/data/games/reemu-smoke");
        std::fs::create_dir_all(&data).expect("criar pasta de teste do DirkSimple");
        std::fs::write(data.join("game.lua"), crate::smoke_roms::DIRKSIMPLE_LUA)
            .expect("gravar dados de teste do DirkSimple");
        for ext in ["ogv", "dirksimple"] {
            let media = cores_dir.join(format!("reemu-smoke.{ext}"));
            std::fs::copy(&video, &media).expect("copiar o vídeo de teste do DirkSimple");
            let args = [
                OsStr::new("--run"),
                cores_dir.as_os_str(),
                OsStr::new("dirksimple_libretro"),
                media.as_os_str(),
                OsStr::new("120"),
                system.as_os_str(),
                OsStr::new("--paced"),
            ];
            let (status, output, detail) =
                run_host(host, core, &args, &cores_dir.join("dirksimple.log"));
            let ran = output.lines().any(|line| {
                let fields: Vec<_> = line.split('\t').collect();
                matches!(fields.as_slice(), ["REEMU_RUN_OK", "120", color, _, "ok" | "diferente"]
                    if color.parse::<u32>().is_ok_and(|n| n >= 60))
            });
            let advanced = output.lines().any(|line| {
                let fields: Vec<_> = line.split('\t').collect();
                matches!(fields.as_slice(), ["REEMU_RUN_CENTER", red, green, blue]
                    if red.parse::<u8>().is_ok_and(|v| v > 220)
                    && green.parse::<u8>().is_ok_and(|v| v < 32)
                    && blue.parse::<u8>().is_ok_and(|v| v > 220))
            });
            if !status.is_some_and(|s| s.success())
                || !ran
                || !advanced
                || !output.lines().any(|line| line == "REEMU_RUN_AUDIBLE\ttrue")
            {
                return format!("FALHA: vídeo DirkSimple ({ext}): {output}{detail}");
            }
        }
        "120 quadros em OGV e DIRKSIMPLE, áudio e save state restaura".into()
    }

    fn hypseus_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::ffi::OsStr;
        use std::io::Write;

        let Some(media) = std::env::var_os("REEMU_HYPSEUS_MEDIA_DIR").map(PathBuf::from) else {
            return "vídeo de teste pendente (REEMU_HYPSEUS_MEDIA_DIR)".into();
        };
        let root = cores_dir.join("Daphne");
        let frames = root.join("framefile");
        let roms = root.join("roms");
        let vldp = root.join("vldp/lair");
        for dir in [&frames, &roms, &vldp] {
            std::fs::create_dir_all(dir).expect("criar layout de teste Daphne");
        }
        for name in ["color.m2v", "color.ogg"] {
            std::fs::copy(media.join(name), vldp.join(name)).expect("copiar mídia de teste");
        }
        let framefile = frames.join("lair.txt");
        std::fs::write(&framefile, b"../vldp/lair\n0 color.m2v\n").unwrap();
        // Só na fixture, para carregar o programa original de teste em vez
        // dos bytes comerciais. CHIPS 2–4 são preenchimento de tamanho fixo.
        std::fs::write(roms.join("lair.commands"), b"-nocrc").unwrap();
        let rom_path = roms.join("lair.zip");
        let mut rom = zip::ZipWriter::new(std::fs::File::create(&rom_path).unwrap());
        let program = [
            0xf3, 0x31, 0xff, 0xa7, 0x3e, 0xfd, 0x32, 0x20, 0xe0, 0x18, 0xfe,
        ];
        for chip in 1..=4 {
            let mut data = [0; 8192];
            if chip == 1 {
                data[..program.len()].copy_from_slice(&program);
            }
            rom.start_file(
                format!("dl_f2_u{chip}.bin"),
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            rom.write_all(&data).unwrap();
        }
        rom.finish().unwrap();
        let system = root.join("system");
        std::fs::create_dir_all(&system).unwrap();
        for content in [&framefile, &rom_path] {
            let args = [
                OsStr::new("--run"),
                cores_dir.as_os_str(),
                OsStr::new("hypseushw_libretro"),
                content.as_os_str(),
                OsStr::new("120"),
                system.as_os_str(),
                OsStr::new("--paced"),
            ];
            let (status, output, detail) =
                run_host(host, core, &args, &cores_dir.join("hypseus.log"));
            let video = output.lines().any(|line| {
                let fields: Vec<_> = line.split('\t').collect();
                matches!(fields.as_slice(), ["REEMU_RUN_CENTER", red, green, blue]
                    if red.parse::<u8>().is_ok_and(|r| r > 220)
                    && green.parse::<u8>().is_ok_and(|g| g < 35)
                    && blue.parse::<u8>().is_ok_and(|b| b > 220))
            });
            let audio = output.lines().any(|line| line == "REEMU_RUN_AUDIBLE\ttrue");
            if !status.is_some_and(|st| st.success()) || !video || !audio {
                return format!("FALHA: HypseusHW ({}) {output}{detail}", content.display());
            }
        }
        "120 quadros de emulação por framefile e ZIP, vídeo e áudio".into()
    }

    fn arcade_zip_smoke(
        host: &Path,
        core: &Path,
        cores_dir: &Path,
        entry: &CatalogEntry,
        rom_var: &str,
    ) -> String {
        use std::ffi::OsStr;

        let Some(rom) = std::env::var_os(rom_var) else {
            return format!("boot de Arcade pendente ({rom_var})");
        };
        let system = cores_dir.join(format!("{}-system", entry.id));
        std::fs::create_dir_all(&system).expect("pasta de sistema do teste de Arcade");
        let args = [
            OsStr::new("--run"),
            cores_dir.as_os_str(),
            OsStr::new(entry.id),
            rom.as_os_str(),
            OsStr::new("1800"),
            system.as_os_str(),
        ];
        let (status, output, detail) = run_host(host, core, &args, &system.join("run.txt"));
        if !status.is_some_and(|s| s.success()) || !restored_after_1800_frames(&output) {
            return format!("FALHA: {}: {output}{detail}", entry.id);
        }
        "1800 quadros em ZIP, vídeo, amostras de áudio e save state ok".into()
    }

    fn restored_after_1800_frames(output: &str) -> bool {
        output.lines().any(|line| {
            let fields: Vec<_> = line.split('\t').collect();
            matches!(fields.as_slice(), ["REEMU_RUN_OK", "1800", video, audio, "ok"]
                if video.parse::<u32>().is_ok_and(|n| n > 0)
                    && audio.parse::<usize>().is_ok_and(|n| n > 0))
        })
    }

    fn geolith_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::ffi::OsStr;

        let Some(system) = std::env::var_os("REEMU_GEOLITH_BIOS_DIR") else {
            return "boot pendente (REEMU_GEOLITH_BIOS_DIR)".into();
        };
        let mut tested = Vec::new();
        for (kind, var) in [
            ("cartucho", "REEMU_GEOLITH_CART"),
            ("CD", "REEMU_GEOLITH_CD"),
        ] {
            let Some(content) = std::env::var_os(var) else {
                continue;
            };
            let args = [
                OsStr::new("--run"),
                cores_dir.as_os_str(),
                OsStr::new("geolith_libretro"),
                content.as_os_str(),
                OsStr::new("1800"),
                system.as_os_str(),
            ];
            let (status, output, detail) =
                run_host(host, core, &args, &cores_dir.join("geolith.log"));
            if !status.is_some_and(|s| s.success()) || !restored_after_1800_frames(&output) {
                return format!("FALHA: Geolith ({kind}): {output}{detail}");
            }
            tested.push(kind);
        }
        if tested.is_empty() {
            return "boot pendente (REEMU_GEOLITH_CART ou REEMU_GEOLITH_CD)".into();
        }
        format!(
            "{}: 1800 quadros, vídeo, amostras de áudio e save state ok",
            tested.join(" e ")
        )
    }

    fn amiarcadia_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use crate::smoke_roms::{AMIARCADIA_BIN, AMIARCADIA_TVC};
        use std::ffi::OsStr;
        use std::io::Write;

        let system = cores_dir.join("amiarcadia-system");
        std::fs::create_dir_all(&system).unwrap();
        let bin = cores_dir.join("arcadia-smoke.bin");
        let tvc = cores_dir.join("elektor-smoke.tvc");
        let bin_zip = bin.with_extension("zip");
        let mixed_zip = tvc.with_extension("zip");
        std::fs::write(&bin, AMIARCADIA_BIN).unwrap();
        std::fs::write(&tvc, AMIARCADIA_TVC).unwrap();

        for (path, tvc_entry) in [(&bin_zip, false), (&mixed_zip, true)] {
            let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("arcadia.bin", opts).unwrap();
            zip.write_all(AMIARCADIA_BIN).unwrap();
            if tvc_entry {
                zip.start_file("elektor.tvc", opts).unwrap();
                zip.write_all(AMIARCADIA_TVC).unwrap();
            }
            zip.finish().unwrap();
        }

        for (rom, expected_color) in [
            (bin, "0\t255\t255"),
            (bin_zip, "0\t255\t255"),
            (tvc, "156\t0\t0"),
            (mixed_zip, "156\t0\t0"),
        ] {
            let args = [
                OsStr::new("--run"),
                cores_dir.as_os_str(),
                OsStr::new("amiarcadia_libretro"),
                rom.as_os_str(),
                OsStr::new("180"),
                system.as_os_str(),
            ];
            let (status, output, detail) = run_host(host, core, &args, &system.join("run.txt"));
            if !status.is_some_and(|s| s.success())
                || !smoke_has_av_and_state(&output)
                || !output.lines().any(|line| line == "REEMU_RUN_AUDIBLE\ttrue")
                || !output
                    .lines()
                    .any(|line| line.strip_prefix("REEMU_RUN_CENTER\t") == Some(expected_color))
            {
                return format!("FALHA: AmiArcadia ({}): {output}{detail}", rom.display());
            }
        }
        "180 quadros de Arcadia e Elektor, mídia avulsa e ZIP, vídeo, áudio e save state ok".into()
    }

    fn eightyone_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::ffi::OsStr;
        use std::io::Write;

        let system = cores_dir.join("zx81-system");
        std::fs::create_dir_all(&system).expect("criar pasta de sistema de teste do ZX81");
        let program = cores_dir.join("zx81-smoke.p");
        let archive = program.with_extension("zip");
        let image = crate::smoke_roms::zx81_program();
        std::fs::write(&program, &image).expect("gravar programa ZX81 de teste");

        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        zip.start_file("pascal.p", opts).unwrap();
        zip.write_all(b"program example; begin end.").unwrap();
        zip.start_file("smoke.p", opts).unwrap();
        zip.write_all(&image).unwrap();
        zip.finish().unwrap();

        for path in [program, archive] {
            let args = [
                OsStr::new("--run"),
                cores_dir.as_os_str(),
                OsStr::new("81_libretro"),
                path.as_os_str(),
                OsStr::new("180"),
                system.as_os_str(),
            ];
            let (status, output, detail) = run_host(host, core, &args, &system.join("run.txt"));
            let booted = output
                .lines()
                .any(|line| line == "REEMU_RUN_CENTER\t0\t0\t0")
                && output
                    .lines()
                    .any(|line| line == "REEMU_RUN_SIZE\t320\t240");
            if !status.is_some_and(|s| s.success()) || !smoke_has_av_and_state(&output) || !booted {
                return format!("FALHA: boot ZX81 ({}): {output}{detail}", path.display());
            }
        }
        "180 quadros com programa ZX81 avulso e em ZIP, save state ok".into()
    }

    fn arduboy_smoke(host: &Path, core: &Path, cores_dir: &Path, id: &str) -> String {
        use std::ffi::OsStr;
        use std::io::Write;

        let media = cores_dir.join(format!("{id}-media"));
        std::fs::create_dir_all(&media).expect("criar pasta de teste do Arduboy");
        let hex = media.join("smoke.hex");
        let rom = crate::smoke_roms::ARDUBOY_HEX.as_bytes();
        std::fs::write(&hex, rom).expect("gravar programa AVR de teste");

        let mut paths = vec![hex];
        if id == "ardens_libretro" {
            let package = media.join("smoke.arduboy");
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&package).unwrap());
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("info.json", opts).unwrap();
            zip.write_all(br#"{"schemaVersion":2,"title":"ReEmu Smoke","binaries":[{"title":"ReEmu Smoke","filename":"smoke.hex","device":"Arduboy"}]}"#)
                .unwrap();
            zip.start_file("smoke.hex", opts).unwrap();
            zip.write_all(rom).unwrap();
            zip.finish().unwrap();
            paths.push(package);
        }

        for path in &paths {
            let args = [
                OsStr::new("--run"),
                cores_dir.as_os_str(),
                OsStr::new(id),
                path.as_os_str(),
                OsStr::new("180"),
                media.as_os_str(),
            ];
            let (status, output, detail) = run_host(host, core, &args, &media.join("run.txt"));
            let booted = output.lines().any(|line| line == "REEMU_RUN_AUDIBLE\ttrue");
            if !status.is_some_and(|s| s.success()) || !smoke_has_av_and_state(&output) || !booted {
                return format!("FALHA: boot Arduboy ({}): {output}{detail}", path.display());
            }
        }
        let formats = if paths.len() == 2 {
            "HEX e pacote Arduboy"
        } else {
            "HEX"
        };
        format!("180 quadros com {formats}, áudio e save state ok")
    }

    fn uzem_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::ffi::OsStr;
        let Some(rom) = std::env::var_os("REEMU_UZEM_ROM") else {
            return "boot de cartucho pendente (REEMU_UZEM_ROM)".into();
        };
        let args = [
            OsStr::new("--run"),
            cores_dir.as_os_str(),
            OsStr::new("uzem_libretro"),
            rom.as_os_str(),
            OsStr::new("180"),
            cores_dir.as_os_str(),
        ];
        let (status, output, detail) = run_host(host, core, &args, &cores_dir.join("uzem.log"));
        let ran = output.lines().any(|line| {
            let fields: Vec<_> = line.split('\t').collect();
            matches!(fields.as_slice(), ["REEMU_RUN_OK", "180", video, _, "ok"]
                if video.parse::<u32>().is_ok_and(|frames| frames > 0))
        });
        if !status.is_some_and(|s| s.success())
            || !ran
            || !output.lines().any(|line| line == "REEMU_RUN_AUDIBLE\ttrue")
        {
            return format!("FALHA: boot Uzebox: {output}{detail}");
        }
        "180 quadros com cartucho UZE, áudio e save state ok".into()
    }

    fn vaporspec_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::ffi::OsStr;

        let rom = cores_dir.join("smoke.vaporbin");
        std::fs::write(&rom, crate::smoke_roms::vaporspec_program())
            .expect("gravar o programa de teste do VaporSpec");
        let args = [
            OsStr::new("--run"),
            cores_dir.as_os_str(),
            OsStr::new("vaporspec_libretro"),
            rom.as_os_str(),
            OsStr::new("180"),
            cores_dir.as_os_str(),
        ];
        let (status, output, detail) =
            run_host(host, core, &args, &cores_dir.join("vaporspec.log"));
        let drew_red = output.lines().any(|line| {
            matches!(
                line,
                "REEMU_RUN_CENTER\t252\t0\t0" | "REEMU_RUN_CENTER\t255\t0\t0"
            )
        });
        if !status.is_some_and(|status| status.success())
            || !smoke_has_av_and_state(&output)
            || !drew_red
            || !output
                .lines()
                .any(|line| line == "REEMU_RUN_SIZE\t256\t192")
        {
            return format!("FALHA: boot VaporSpec: {output}{detail}");
        }
        "180 quadros com imagem e save state ok".into()
    }

    fn gametank_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::ffi::OsStr;

        let Some(rom) = std::env::var_os("REEMU_GAMETANK_ROM") else {
            return "boot de cartucho pendente (REEMU_GAMETANK_ROM)".into();
        };
        let args = [
            OsStr::new("--run"),
            cores_dir.as_os_str(),
            OsStr::new("gametank_libretro"),
            rom.as_os_str(),
            OsStr::new("180"),
            cores_dir.as_os_str(),
        ];
        let (status, output, detail) = run_host(host, core, &args, &cores_dir.join("gametank.log"));
        if !status.is_some_and(|status| status.success())
            || !smoke_has_av_and_state(&output)
            || !output.lines().any(|line| line == "REEMU_RUN_AUDIBLE\ttrue")
        {
            return format!("FALHA: boot GameTank: {output}{detail}");
        }
        "180 quadros com imagem, áudio e save state ok".into()
    }

    fn sameduck_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::ffi::OsStr;

        let game = crate::smoke_roms::megaduck_program();
        for ext in ["duck", "bin"] {
            let rom = cores_dir.join(format!("megaduck-smoke.{ext}"));
            std::fs::write(&rom, &game).expect("gravar o programa de teste do Mega Duck");
            let args = [
                OsStr::new("--run"),
                cores_dir.as_os_str(),
                OsStr::new("sameduck_libretro"),
                rom.as_os_str(),
                OsStr::new("180"),
                cores_dir.as_os_str(),
            ];
            let (status, output, detail) =
                run_host(host, core, &args, &cores_dir.join("sameduck.log"));
            if !status.is_some_and(|status| status.success())
                || !smoke_has_av_and_state(&output)
                || !output.lines().any(|line| line == "REEMU_RUN_AUDIBLE\ttrue")
                || !output
                    .lines()
                    .any(|line| line == "REEMU_RUN_CENTER\t170\t170\t170")
            {
                return format!("FALHA: boot do Mega Duck ({ext}): {output}{detail}");
            }
        }
        "180 quadros com DUCK e BIN, áudio e save state ok".into()
    }

    fn gw_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::ffi::OsStr;

        let Some(content) = std::env::var_os("REEMU_GW_ROM") else {
            return "boot de simulador pendente (REEMU_GW_ROM)".into();
        };
        let args = [
            OsStr::new("--run"),
            cores_dir.as_os_str(),
            OsStr::new("gw_libretro"),
            content.as_os_str(),
            OsStr::new("180"),
            cores_dir.as_os_str(),
        ];
        let (status, output, detail) = run_host(host, core, &args, &cores_dir.join("gw.log"));
        let rendered = output.lines().any(|line| {
            let fields: Vec<_> = line.split('\t').collect();
            matches!(fields.as_slice(), ["REEMU_RUN_OK", "180", "180", samples, "sem"]
                if samples.parse::<usize>().is_ok_and(|count| count > 0))
        });
        if !status.is_some_and(|status| status.success()) || !rendered {
            return format!("FALHA: boot Handheld Electronic: {output}{detail}");
        }
        "180 quadros com imagem, sem suporte a save state".into()
    }

    /// Resultado de `reemu-core-host --run` com pasta de sistema: o processo
    /// saiu bem, o pixel central do último quadro e o resultado do save state.
    struct HostRun {
        ok: bool,
        center: Option<String>,
        state: Option<String>,
        log: String,
    }

    fn run_frames(
        host: &Path,
        core: &Path,
        cores_dir: &Path,
        core_id: &str,
        content: &Path,
        frames: u32,
        system: &Path,
    ) -> HostRun {
        let frames = frames.to_string();
        let (status, output, detail) = run_host(
            host,
            core,
            &[
                "--run".as_ref(),
                cores_dir.as_os_str(),
                core_id.as_ref(),
                content.as_os_str(),
                frames.as_ref(),
                system.as_os_str(),
            ],
            &system.join("run.txt"),
        );
        let center = output
            .lines()
            .find_map(|line| line.strip_prefix("REEMU_RUN_CENTER\t"))
            .map(str::to_owned);
        let state = output.lines().find_map(|line| {
            let fields: Vec<_> = line.split('\t').collect();
            match fields.as_slice() {
                ["REEMU_RUN_OK", _, _, _, state] => Some(state.to_string()),
                _ => None,
            }
        });
        HostRun {
            ok: status.is_some_and(|status| status.success()),
            center,
            state,
            log: format!("{output}{detail}"),
        }
    }

    /// Roda o conteúdo de controle e cada mídia; o pixel central precisa
    /// mudar em todas. Devolve os resultados de save state ou a falha.
    #[allow(clippy::too_many_arguments)]
    fn boot_against_control(
        host: &Path,
        core: &Path,
        cores_dir: &Path,
        core_id: &str,
        system: &Path,
        frames: u32,
        control: &Path,
        media: &[PathBuf],
    ) -> Result<Vec<String>, String> {
        let base = run_frames(host, core, cores_dir, core_id, control, frames, system);
        let Some(base_center) = base.center.filter(|_| base.ok) else {
            return Err(format!(
                "FALHA: {core_id} sem conteúdo de controle: {}",
                base.log
            ));
        };
        let mut states = Vec::new();
        for content in media {
            let run = run_frames(host, core, cores_dir, core_id, content, frames, system);
            let name = content.file_name().unwrap_or_default().to_string_lossy();
            let (Some(center), Some(state)) = (run.center.filter(|_| run.ok), run.state) else {
                return Err(format!("FALHA: boot {core_id} ({name}): {}", run.log));
            };
            if center == base_center {
                return Err(format!("FALHA: {core_id} não executou {name}: {}", run.log));
            }
            states.push(state);
        }
        Ok(states)
    }

    fn state_summary(core_id: &str, states: &[String]) -> Result<&'static str, String> {
        if states.iter().all(|state| state == "sem") {
            Ok("sem save state")
        } else if states
            .iter()
            .all(|state| matches!(state.as_str(), "ok" | "diferente"))
        {
            Ok("save state aceito")
        } else {
            Err(format!("FALHA: save state do {core_id}: {states:?}"))
        }
    }

    /// Grava `media` e um ZIP com um arquivo auxiliar antes dela.
    fn write_with_zip(media: &Path, inner_name: &str, bytes: &[u8]) -> PathBuf {
        use std::io::Write;

        std::fs::write(media, bytes).unwrap();
        let zip_path = media.with_extension("zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("leia.txt", options).unwrap();
        zip.write_all(b"auxiliar").unwrap();
        zip.start_file(inner_name, options).unwrap();
        zip.write_all(bytes).unwrap();
        zip.finish().unwrap();
        zip_path
    }

    /// VIC-20, Plus/4, PET e CBM-II pelo autostart do VICE. O programa em
    /// BASIC cobre a tela; o de controle não pinta nada. O pixel central dos
    /// dois precisa ser diferente, em PRG avulso e em ZIP.
    fn vice_smoke(host: &Path, core: &Path, cores_dir: &Path, core_id: &str) -> String {
        // Endereço do texto BASIC de cada máquina sem expansão.
        let load_address = match core_id {
            "vice_xvic_libretro" | "vice_xplus4_libretro" => 0x1001,
            "vice_xpet_libretro" => 0x0401,
            _ => 0x0003,
        };
        let system = cores_dir.join(format!("{core_id}-system"));
        std::fs::create_dir_all(&system).unwrap();
        let prg = cores_dir.join(format!("{core_id}-smoke.prg"));
        let program = crate::smoke_roms::commodore_basic(load_address, true);
        let zip = write_with_zip(&prg, "TESTE.PRG", &program);
        let control = cores_dir.join(format!("{core_id}-controle.prg"));
        let control_program = crate::smoke_roms::commodore_basic(load_address, false);
        std::fs::write(&control, control_program).unwrap();
        let media = [prg, zip];
        let result = boot_against_control(
            host, core, cores_dir, core_id, &system, 1200, &control, &media,
        )
        .and_then(|states| state_summary(core_id, &states));
        match result {
            // O xpet 3.10 não serializa; os demais restauram com contadores diferentes.
            Ok(state) => format!("1200 quadros em PRG e ZIP pelo autostart, {state}"),
            Err(failure) => failure,
        }
    }

    /// PC-98 e X1: um disquete D88 com setor de boot próprio, que cobre a
    /// tela, comparado a um disquete vazio do mesmo formato.
    fn japanese_disk_smoke(host: &Path, core: &Path, cores_dir: &Path, core_id: &str) -> String {
        let (disk, blank) = if core_id == "x1_libretro" {
            let x1 = crate::smoke_roms::D88Format::X1_2D;
            (
                crate::smoke_roms::d88(x1, &crate::smoke_roms::x1_boot()),
                crate::smoke_roms::d88(x1, &[]),
            )
        } else {
            let pc98 = crate::smoke_roms::D88Format::PC98_2HD;
            (
                crate::smoke_roms::d88(pc98, &crate::smoke_roms::pc98_boot()),
                crate::smoke_roms::d88(pc98, &[]),
            )
        };
        let system = cores_dir.join(format!("{core_id}-system"));
        std::fs::create_dir_all(&system).unwrap();
        let image = cores_dir.join(format!("{core_id}-smoke.d88"));
        let zip = write_with_zip(&image, "DISCO.D88", &disk);
        let control = cores_dir.join(format!("{core_id}-vazio.d88"));
        std::fs::write(&control, blank).unwrap();
        let media = [image, zip];
        let result = boot_against_control(
            host, core, cores_dir, core_id, &system, 900, &control, &media,
        )
        .and_then(|states| state_summary(core_id, &states));
        match result {
            Ok(state) => format!("900 quadros em D88 e ZIP pelo setor de boot, {state}"),
            Err(failure) => failure,
        }
    }

    /// QUASI88 sem as ROMs do PC-8801: abre o D88, avulso e em ZIP, e para
    /// em HALT. O boot depende das ROMs reais.
    fn quasi88_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let core_id = "quasi88_libretro";
        let system = cores_dir.join("quasi88-system");
        std::fs::create_dir_all(&system).unwrap();
        let disk = crate::smoke_roms::d88(crate::smoke_roms::D88Format::PC88_2D, &[]);
        let image = cores_dir.join("quasi88-smoke.d88");
        let zip = write_with_zip(&image, "DISCO.D88", &disk);
        let mut states = Vec::new();
        for content in [&image, &zip] {
            let run = run_frames(host, core, cores_dir, core_id, content, 300, &system);
            match run.state.filter(|_| run.ok) {
                Some(state) => states.push(state),
                None => return format!("FALHA: QUASI88 ({}): {}", content.display(), run.log),
            }
        }
        match state_summary(core_id, &states) {
            Ok(state) => format!("300 quadros em D88 e ZIP sem ROMs (HALT), {state}"),
            Err(failure) => failure,
        }
    }

    /// Geartowns recusa o conteúdo sem firmware e abre com o conjunto Model
    /// 1/2 sintético (ROMs zeradas nos tamanhos do MAME).
    fn geartowns_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let core_id = "geartowns_libretro";
        let system = cores_dir.join("geartowns-system");
        let firmware = system.join("geartowns");
        std::fs::create_dir_all(&firmware).unwrap();
        let disk = crate::smoke_roms::d88(crate::smoke_roms::D88Format::PC98_2HD, &[]);
        let image = cores_dir.join("geartowns-smoke.d88");
        std::fs::write(&image, disk).unwrap();
        let refused = run_frames(host, core, cores_dir, core_id, &image, 60, &system);
        if refused.ok || !refused.log.contains("REEMU_RUN_ERR\t") {
            return format!("FALHA: Geartowns sem firmware: {}", refused.log);
        }
        for (name, kib) in [
            ("FMT_SYS.ROM", 256),
            ("FMT_DOS.ROM", 512),
            ("FMT_FNT.ROM", 256),
            ("FMT_DIC.ROM", 512),
        ] {
            std::fs::write(firmware.join(name), vec![0; kib * 1024]).unwrap();
        }
        let run = run_frames(host, core, cores_dir, core_id, &image, 300, &system);
        match run.state.filter(|_| run.ok) {
            Some(state) => format!(
                "recusa sem firmware; 300 quadros com firmware sintético, save state {state}"
            ),
            None => format!("FALHA: Geartowns com firmware sintético: {}", run.log),
        }
    }

    /// Quadros com cor do `REEMU_RUN_OK` (`None` se o host não terminou).
    fn colored_frames(log: &str) -> Option<u32> {
        log.lines().find_map(|line| {
            let fields: Vec<_> = line.split('\t').collect();
            match fields.as_slice() {
                ["REEMU_RUN_OK", _, colored, _, _] => colored.parse().ok(),
                _ => None,
            }
        })
    }

    /// Fração de pixels claros (soma RGB acima de 600) no último quadro com
    /// cor e o resultado do save state. Serve para telas de texto, em que o
    /// pixel central pode cair no vão entre dois caracteres.
    fn bright_share(
        host: &Path,
        core: &Path,
        cores_dir: &Path,
        core_id: &str,
        content: &Path,
        frames: u32,
        system: &Path,
    ) -> Result<(f64, String), String> {
        let (pixels, state) = last_frame(host, core, cores_dir, core_id, content, frames, system)?;
        let total = pixels.len() / 3;
        let bright = pixels
            .chunks_exact(3)
            .filter(|p| p.iter().map(|&c| u32::from(c)).sum::<u32>() > 600)
            .count();
        Ok((bright as f64 / total.max(1) as f64, state))
    }

    /// Pixels RGB do último quadro com cor, pelo `REEMU_RUN_DUMP` do host, e
    /// o resultado do save state.
    fn last_frame(
        host: &Path,
        core: &Path,
        cores_dir: &Path,
        core_id: &str,
        content: &Path,
        frames: u32,
        system: &Path,
    ) -> Result<(Vec<u8>, String), String> {
        let dump = system.join("quadro.ppm");
        let _ = std::fs::remove_file(&dump);
        let frames = frames.to_string();
        let (status, output, detail) = run_host_env(
            host,
            core,
            &[
                "--run".as_ref(),
                cores_dir.as_os_str(),
                core_id.as_ref(),
                content.as_os_str(),
                frames.as_ref(),
                system.as_os_str(),
            ],
            &system.join("run.txt"),
            &[("REEMU_RUN_DUMP", dump.as_os_str())],
        );
        let name = content.file_name().unwrap_or_default().to_string_lossy();
        let state = output.lines().find_map(|line| {
            let fields: Vec<_> = line.split('\t').collect();
            match fields.as_slice() {
                ["REEMU_RUN_OK", _, _, _, state] => Some(state.to_string()),
                _ => None,
            }
        });
        let (Some(state), true) = (state, status.is_some_and(|s| s.success())) else {
            return Err(format!("FALHA: boot {core_id} ({name}): {output}{detail}"));
        };
        let ppm = std::fs::read(&dump)
            .map_err(|_| format!("FALHA: {core_id} ({name}) sem quadro com cor: {output}"))?;
        // P6\n<largura> <altura>\n255\n<RGB>
        let pixels = ppm.splitn(4, |&b| b == b'\n').nth(3).unwrap_or_default();
        Ok((pixels.to_vec(), state))
    }

    /// Roda o conteúdo de controle e cada mídia: cada mídia precisa clarear
    /// mais de um quarto da tela, e o controle, menos de 5%. Devolve os
    /// resultados de save state ou a falha.
    #[allow(clippy::too_many_arguments)]
    fn bright_against_control(
        host: &Path,
        core: &Path,
        cores_dir: &Path,
        core_id: &str,
        system: &Path,
        frames: u32,
        control: &Path,
        media: &[PathBuf],
    ) -> Result<Vec<String>, String> {
        let (base, _) = bright_share(host, core, cores_dir, core_id, control, frames, system)?;
        if base >= 0.05 {
            return Err(format!(
                "FALHA: {core_id}: o controle já clareia {:.0}% da tela",
                base * 100.0
            ));
        }
        let mut states = Vec::new();
        for content in media {
            let (share, state) =
                bright_share(host, core, cores_dir, core_id, content, frames, system)?;
            if share <= 0.25 {
                let name = content.file_name().unwrap_or_default().to_string_lossy();
                return Err(format!(
                    "FALHA: {core_id} não executou {name}: {:.0}% da tela clara",
                    share * 100.0
                ));
            }
            states.push(state);
        }
        Ok(states)
    }

    /// Mini vMac (Mac II): sem a MacII.ROM o core abre e roda sem imagem. Com
    /// a ROM de `REEMU_MACII_ROM`, os blocos de boot do disquete pintam a
    /// tela, em DSK e em ZIP (o loader extrai o disco).
    fn minivmac_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let core_id = "minivmac_libretro";
        let system = cores_dir.join("minivmac-system");
        std::fs::create_dir_all(&system).unwrap();
        let disk = cores_dir.join("minivmac-smoke.dsk");
        let zip = write_with_zip(&disk, "TESTE.DSK", &crate::smoke_roms::mac_boot_disk(true));
        let control = cores_dir.join("minivmac-controle.dsk");
        std::fs::write(&control, crate::smoke_roms::mac_boot_disk(false)).unwrap();
        let blank = run_frames(host, core, cores_dir, core_id, &control, 120, &system);
        if !blank.ok || colored_frames(&blank.log) != Some(0) {
            return format!("FALHA: Mini vMac sem a MacII.ROM: {}", blank.log);
        }
        let Some(rom) = std::env::var_os("REEMU_MACII_ROM") else {
            return "sem a MacII.ROM, 120 quadros sem imagem; boot pendente (REEMU_MACII_ROM)"
                .into();
        };
        std::fs::copy(rom, system.join("MacII.ROM")).expect("copiar a MacII.ROM");
        let media = [disk, zip];
        let result = boot_against_control(
            host, core, cores_dir, core_id, &system, 900, &control, &media,
        )
        .and_then(|states| state_summary(core_id, &states));
        match result {
            Ok(state) => format!(
                "sem a MacII.ROM, sem imagem; com ela, 900 quadros em DSK e ZIP pelos blocos de boot, {state}"
            ),
            Err(failure) => failure,
        }
    }

    /// Theodore: as ROMs dos Thomson vêm no core. Com um disquete FD vazio,
    /// o TO8 mostra o menu inicial. Programa sintético não verificado: o
    /// cartucho de MO5 gerado à mão não executou.
    fn theodore_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let core_id = "theodore_libretro";
        let system = cores_dir.join("theodore-system");
        std::fs::create_dir_all(&system).unwrap();
        let disk = cores_dir.join("theodore-smoke.fd");
        std::fs::write(&disk, vec![0; 80 * 16 * 256]).unwrap();
        let run = run_frames(host, core, cores_dir, core_id, &disk, 600, &system);
        match (run.ok, run.center, run.state) {
            (true, Some(_), Some(state)) if colored_frames(&run.log).is_some_and(|n| n > 0) => {
                format!("600 quadros com FD vazio no menu do TO8, save state {state}")
            }
            _ => format!("FALHA: Theodore com FD vazio: {}", run.log),
        }
    }

    /// VirtualXT: o setor de boot do disquete pinta a tela de texto do CGA,
    /// em IMG e em ZIP (o loader extrai o disco). O core não serializa.
    fn virtualxt_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let core_id = "virtualxt_libretro";
        let system = cores_dir.join("virtualxt-system");
        std::fs::create_dir_all(&system).unwrap();
        let disk = cores_dir.join("virtualxt-smoke.img");
        let zip = write_with_zip(
            &disk,
            "TESTE.IMG",
            &crate::smoke_roms::pcxt_boot_floppy(true),
        );
        let control = cores_dir.join("virtualxt-controle.img");
        std::fs::write(&control, crate::smoke_roms::pcxt_boot_floppy(false)).unwrap();
        let media = [disk, zip];
        let result = boot_against_control(
            host, core, cores_dir, core_id, &system, 900, &control, &media,
        )
        .and_then(|states| state_summary(core_id, &states));
        match result {
            Ok(state) => format!("900 quadros em IMG e ZIP pelo setor de boot, {state}"),
            Err(failure) => failure,
        }
    }

    /// x16emu: recusa o conteúdo sem `x16/rom.bin`. Com a ROM, o programa
    /// BASIC cobre a tela em PRG e em ZIP (o core abre o ZIP).
    fn x16emu_smoke(
        host: &Path,
        core: &Path,
        cores_dir: &Path,
        rom: Result<PathBuf, String>,
    ) -> String {
        let core_id = "x16emu_libretro";
        let system = cores_dir.join("x16emu-system");
        std::fs::create_dir_all(&system).unwrap();
        let prg = cores_dir.join("x16emu-smoke.prg");
        let zip = write_with_zip(
            &prg,
            "TESTE.PRG",
            &crate::smoke_roms::commodore_basic(0x0801, true),
        );
        let control = cores_dir.join("x16emu-controle.prg");
        std::fs::write(&control, crate::smoke_roms::commodore_basic(0x0801, false)).unwrap();
        let refused = run_frames(host, core, cores_dir, core_id, &control, 60, &system);
        if refused.ok || !refused.log.contains("REEMU_RUN_ERR\t") {
            return format!("FALHA: x16emu sem a ROM: {}", refused.log);
        }
        let rom = match rom {
            Ok(rom) => rom,
            Err(why) => return format!("recusa sem a ROM; boot pendente ({why})"),
        };
        std::fs::create_dir_all(system.join("x16")).unwrap();
        std::fs::copy(rom, system.join("x16").join("rom.bin")).expect("copiar a ROM do X16");
        let media = [prg, zip];
        let result = boot_against_control(
            host, core, cores_dir, core_id, &system, 900, &control, &media,
        )
        .and_then(|states| state_summary(core_id, &states));
        match result {
            Ok(state) => {
                format!("recusa sem a ROM; com ela, 900 quadros em PRG e ZIP pelo BASIC, {state}")
            }
            Err(failure) => failure,
        }
    }

    /// ROM do KERNAL do X16: `REEMU_X16_ROM` ou a `rom.bin` do pacote r49 do
    /// x16emu (X16Community/x16-emulator), a versão estável de 2025-11-19.
    async fn x16_rom(cores_dir: &Path) -> Result<PathBuf, String> {
        use std::io::Read;

        if let Some(rom) = std::env::var_os("REEMU_X16_ROM") {
            return Ok(PathBuf::from(rom));
        }
        const URL: &str = "https://github.com/X16Community/x16-emulator/releases/download/r49/x16emu_linux-x86_64-r49.zip";
        let bytes = async {
            net::http::client()
                .get(URL)
                .send()
                .await?
                .error_for_status()?
                .bytes()
                .await
        }
        .await
        .map_err(|e| format!("REEMU_X16_ROM; download da r49: {e}"))?;
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .map_err(|e| format!("REEMU_X16_ROM; pacote r49: {e}"))?;
        let mut rom = Vec::new();
        zip.by_name("rom.bin")
            .and_then(|mut entry| Ok(entry.read_to_end(&mut rom)?))
            .map_err(|e| format!("REEMU_X16_ROM; rom.bin da r49: {e}"))?;
        let path = cores_dir.join("x16-r49-rom.bin");
        std::fs::write(&path, rom).map_err(|e| format!("REEMU_X16_ROM: {e}"))?;
        Ok(path)
    }

    /// Galaksija: o estado `.gal` gerado põe um programa na RAM que enche a
    /// tela de caracteres; o de controle a deixa vazia. As ROMs vêm no core.
    fn galaksija_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let core_id = "galaksija_libretro";
        let system = cores_dir.join("galaksija-system");
        std::fs::create_dir_all(&system).unwrap();
        let snapshot = cores_dir.join("galaksija-smoke.gal");
        std::fs::write(&snapshot, crate::smoke_roms::galaksija_snapshot(true)).unwrap();
        let control = cores_dir.join("galaksija-controle.gal");
        std::fs::write(&control, crate::smoke_roms::galaksija_snapshot(false)).unwrap();
        let result = bright_against_control(
            host,
            core,
            cores_dir,
            core_id,
            &system,
            300,
            &control,
            &[snapshot],
        )
        .and_then(|states| state_summary(core_id, &states));
        match result {
            Ok(state) => format!("300 quadros pelo estado GAL, tela cheia contra a vazia, {state}"),
            Err(failure) => failure,
        }
    }

    /// M2000: o BASIC carrega e executa a fita ao ligar. O programa da fita
    /// gerada cobre a tela com `PRINT`; o de controle só repete `GOTO`.
    fn m2000_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let core_id = "m2000_libretro";
        let system = cores_dir.join("m2000-system");
        std::fs::create_dir_all(&system).unwrap();
        let tape = cores_dir.join("m2000-smoke.cas");
        std::fs::write(&tape, crate::smoke_roms::p2000t_cassette(true)).unwrap();
        let control = cores_dir.join("m2000-controle.cas");
        std::fs::write(&control, crate::smoke_roms::p2000t_cassette(false)).unwrap();
        let result = bright_against_control(
            host,
            core,
            cores_dir,
            core_id,
            &system,
            1500,
            &control,
            &[tape],
        )
        .and_then(|states| state_summary(core_id, &states));
        match result {
            Ok(state) => format!("1500 quadros pela fita CAS com programa BASIC, {state}"),
            Err(failure) => failure,
        }
    }

    /// FreeChaF: o cartucho gerado pinta a tela pelas portas de vídeo do F8;
    /// o de controle só para. Sem as ROMs, o core usa a BIOS experimental
    /// (HLE). Com `REEMU_CHANNELF_BIOS_DIR`, roda de novo com sl31253 e
    /// sl31254. BIN e ZIP (o loader extrai o cartucho).
    fn freechaf_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let core_id = "freechaf_libretro";
        let system = cores_dir.join("freechaf-system");
        std::fs::create_dir_all(&system).unwrap();
        let cart = cores_dir.join("freechaf-smoke.bin");
        let zip = write_with_zip(&cart, "TESTE.BIN", &crate::smoke_roms::channelf_cart(true));
        let control = cores_dir.join("freechaf-controle.bin");
        std::fs::write(&control, crate::smoke_roms::channelf_cart(false)).unwrap();
        let media = [cart, zip];
        let run = |system: &Path| {
            boot_against_control(
                host, core, cores_dir, core_id, system, 300, &control, &media,
            )
            .and_then(|states| state_summary(core_id, &states))
        };
        let hle = match run(&system) {
            Ok(state) => state,
            Err(failure) => return failure,
        };
        let Some(bios) = std::env::var_os("REEMU_CHANNELF_BIOS_DIR").map(PathBuf::from) else {
            return format!(
                "300 quadros em BIN e ZIP com a BIOS HLE, {hle}; BIOS real pendente (REEMU_CHANNELF_BIOS_DIR)"
            );
        };
        let real = cores_dir.join("freechaf-bios");
        std::fs::create_dir_all(&real).unwrap();
        for name in ["sl31253.bin", "sl31254.bin"] {
            std::fs::copy(bios.join(name), real.join(name))
                .unwrap_or_else(|e| panic!("copiar {name} para a fumaça do FreeChaF: {e}"));
        }
        match run(&real) {
            Ok(state) => {
                format!("300 quadros em BIN e ZIP com a BIOS HLE e com a real, {state}")
            }
            Err(failure) => failure,
        }
    }

    /// EmuSCV: sem a BIOS upd7801g.s01 o core abre e mostra só uma tela
    /// cinza. Com a de `REEMU_SCV_BIOS`, o `.cart` gerado enche a tela de
    /// blocos brancos e o de controle só para, em CART e em ZIP (o core abre
    /// o ZIP e procura a entrada com o nome do próprio ZIP).
    fn emuscv_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let core_id = "emuscv_libretro";
        let system = cores_dir.join("emuscv-system");
        std::fs::create_dir_all(&system).unwrap();
        let cart = cores_dir.join("emuscv-smoke.cart");
        let zip = write_with_zip(
            &cart,
            "emuscv-smoke.cart",
            &crate::smoke_roms::scv_cart(true),
        );
        let control = cores_dir.join("emuscv-controle.cart");
        std::fs::write(&control, crate::smoke_roms::scv_cart(false)).unwrap();
        let without = run_frames(host, core, cores_dir, core_id, &cart, 60, &system);
        if !without.ok {
            return format!("FALHA: EmuSCV sem a BIOS: {}", without.log);
        }
        let Some(bios) = std::env::var_os("REEMU_SCV_BIOS") else {
            return "abre sem a BIOS (tela cinza); boot pendente (REEMU_SCV_BIOS)".into();
        };
        std::fs::copy(bios, system.join("upd7801g.s01")).expect("copiar a BIOS do SCV");
        let media = [cart, zip];
        let result = boot_against_control(
            host, core, cores_dir, core_id, &system, 300, &control, &media,
        )
        .and_then(|states| state_summary(core_id, &states));
        match result {
            Ok(state) => {
                format!(
                    "300 quadros em CART e ZIP com a BIOS, tela de blocos contra a parada, {state}"
                )
            }
            Err(failure) => failure,
        }
    }

    /// PD777: sem código válido, o core roda o jogo embutido no `rom.cpp`. O
    /// BIN777 de 0F00h bytes zerados (NOPs no formato "raw order" do
    /// `romSetup.cpp`) toma o lugar dele e a tela fica preta. No ZIP, o
    /// loader extrai o BIN777 e o PTN777 de mesmo nome; o padrão zerado
    /// (0x4D0 bytes, "raw bit stream") deixa o jogo embutido sem caracteres,
    /// com uma cor só na tela. O código de tom escreve no FLS e precisa
    /// soar (o core só entrega áudio pelo `SET_AUDIO_CALLBACK`); o de NOPs,
    /// não.
    fn pd777_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::io::Write;

        let core_id = "pd777_libretro";
        let system = cores_dir.join("pd777-system");
        std::fs::create_dir_all(&system).unwrap();
        let embedded = cores_dir.join("pd777-embutido.bin777");
        std::fs::write(&embedded, [0; 100]).unwrap();
        let nop = cores_dir.join("pd777-nop.bin777");
        std::fs::write(&nop, crate::smoke_roms::pd777_code(false)).unwrap();
        let tone = cores_dir.join("pd777-tom.bin777");
        std::fs::write(&tone, crate::smoke_roms::pd777_code(true)).unwrap();
        let zip_path = cores_dir.join("pd777-padrao.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("jogo.bin777", options).unwrap();
        zip.write_all(&[0; 100]).unwrap();
        zip.start_file("jogo.ptn777", options).unwrap();
        zip.write_all(&[0; 0x4d0]).unwrap();
        zip.finish().unwrap();

        let colors = |content: &Path| {
            last_frame(host, core, cores_dir, core_id, content, 300, &system).map(|(pixels, _)| {
                pixels
                    .chunks_exact(3)
                    .collect::<std::collections::HashSet<_>>()
                    .len()
            })
        };
        let base = match colors(&embedded) {
            Ok(n) if n > 1 => n,
            Ok(n) => return format!("FALHA: PD777 sem o jogo embutido ({n} cor)"),
            Err(failure) => return failure,
        };
        let audible = |run: &HostRun| run.log.lines().any(|line| line == "REEMU_RUN_AUDIBLE	true");
        let blank = run_frames(host, core, cores_dir, core_id, &nop, 300, &system);
        if !blank.ok || colored_frames(&blank.log) != Some(0) || audible(&blank) {
            return format!("FALHA: PD777 não trocou o programa embutido: {}", blank.log);
        }
        // O áudio só sai pelo `SET_AUDIO_CALLBACK`.
        let sound = run_frames(host, core, cores_dir, core_id, &tone, 120, &system);
        if !sound.ok || !audible(&sound) {
            return format!("FALHA: PD777 sem o tom do FLS: {}", sound.log);
        }
        match colors(&zip_path) {
            Ok(1) => format!(
                "300 quadros: BIN777 de NOPs apaga o jogo embutido ({base} cores) e fica mudo; o de tom toca pelo SET_AUDIO_CALLBACK; ZIP com PTN777 zerado deixa 1 cor; sem save state"
            ),
            Ok(n) => format!("FALHA: PD777 não aplicou o PTN777 do ZIP ({n} cores)"),
            Err(failure) => failure,
        }
    }

    /// O core recusa `content` sem o firmware, com `REEMU_RUN_ERR`.
    fn refuses_without_firmware(
        host: &Path,
        core: &Path,
        cores_dir: &Path,
        core_id: &str,
        content: &Path,
    ) -> Result<(), String> {
        let system = cores_dir.join(format!("{core_id}-vazio"));
        std::fs::create_dir_all(&system).unwrap();
        let refused = run_frames(host, core, cores_dir, core_id, content, 60, &system);
        if refused.ok || !refused.log.contains("REEMU_RUN_ERR\t") {
            return Err(format!("FALHA: {core_id} sem o firmware: {}", refused.log));
        }
        Ok(())
    }

    /// Boot com firmware e disco do usuário: `firmware_var` aponta para
    /// os arquivos de `firmware` (nome, subpasta da pasta de sistema), que
    /// vão para uma pasta de teste; `disc_var` é o disco. Precisa de quadros
    /// com cor.
    fn boot_with_user_firmware(
        host: &Path,
        core: &Path,
        cores_dir: &Path,
        core_id: &str,
        firmware: &[(&str, &str)],
        firmware_var: &str,
        disc_var: &str,
    ) -> String {
        let (Some(source), Some(disc)) =
            (std::env::var_os(firmware_var), std::env::var_os(disc_var))
        else {
            return format!("recusa sem o firmware; boot pendente ({firmware_var} e {disc_var})");
        };
        let run = run_with_firmware(
            host,
            core,
            cores_dir,
            core_id,
            firmware,
            Path::new(&source),
            Path::new(&disc),
            900,
        );
        match (run.ok, colored_frames(&run.log), run.state) {
            (true, Some(n), Some(state)) if n > 0 => {
                format!(
                    "recusa sem o firmware; com ele, 900 quadros com imagem, save state {state}"
                )
            }
            _ => format!("FALHA: boot {core_id} com firmware: {}", run.log),
        }
    }

    /// HyperScanEmu: recusa o conteúdo sem `hyperscanemu/spg290.bin` e
    /// `hyperscanemu/hyperscan.bin`. O boot precisa do firmware e de um disco
    /// de verdade (o core confere ISO 9660 e UDF).
    fn hyperscanemu_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let core_id = "hyperscanemu_libretro";
        let disc = cores_dir.join("hyperscan-smoke.bin");
        std::fs::write(&disc, vec![0; 20 * 2352]).unwrap();
        if let Err(failure) = refuses_without_firmware(host, core, cores_dir, core_id, &disc) {
            return failure;
        }
        boot_with_user_firmware(
            host,
            core,
            cores_dir,
            core_id,
            &[
                ("spg290.bin", "hyperscanemu"),
                ("hyperscan.bin", "hyperscanemu"),
            ],
            "REEMU_HYPERSCAN_FIRMWARE_DIR",
            "REEMU_HYPERSCAN_DISC",
        )
    }

    /// PlaydiaEmu (HLE, sem BIOS): o disco gerado só tem áudio XA. O de
    /// teste toca uma onda quadrada e o de controle fica em silêncio, em BIN,
    /// CUE e ZIP (o core abre o ZIP).
    fn playdiaemu_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::io::Write;

        let core_id = "playdiaemu_libretro";
        let system = cores_dir.join("playdia-system");
        std::fs::create_dir_all(&system).unwrap();
        let disc = crate::smoke_roms::playdia_xa_disc(true);
        let bin = cores_dir.join("playdia-smoke.bin");
        std::fs::write(&bin, &disc).unwrap();
        let cue_text =
            "FILE \"playdia-smoke.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";
        let cue = cores_dir.join("playdia-smoke.cue");
        std::fs::write(&cue, cue_text).unwrap();
        let zip_path = cores_dir.join("playdia-smoke.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("playdia-smoke.cue", options).unwrap();
        zip.write_all(cue_text.as_bytes()).unwrap();
        zip.start_file("playdia-smoke.bin", options).unwrap();
        zip.write_all(&disc).unwrap();
        zip.finish().unwrap();
        let control = cores_dir.join("playdia-controle.bin");
        std::fs::write(&control, crate::smoke_roms::playdia_xa_disc(false)).unwrap();

        let audible = |run: &HostRun| {
            run.log
                .lines()
                .any(|line| line == "REEMU_RUN_AUDIBLE\ttrue")
        };
        let silent = run_frames(host, core, cores_dir, core_id, &control, 120, &system);
        if !silent.ok || audible(&silent) {
            return format!("FALHA: PlaydiaEmu com o disco em silêncio: {}", silent.log);
        }
        let mut states = Vec::new();
        for content in [&bin, &cue, &zip_path] {
            let run = run_frames(host, core, cores_dir, core_id, content, 120, &system);
            match run.state.clone() {
                Some(state) if run.ok && audible(&run) => states.push(state),
                _ => return format!("FALHA: PlaydiaEmu sem o áudio XA: {}", run.log),
            }
        }
        match state_summary(core_id, &states) {
            Ok(state) => {
                format!("120 quadros em BIN, CUE e ZIP com áudio XA contra o silêncio, {state}")
            }
            Err(failure) => failure,
        }
    }

    /// FlashEm: recusa o conteúdo sem a boot ROM (70004.bin ou
    /// vflash_us.bin). O boot precisa dela e de um disco de verdade; a
    /// fumaça usa a 70004.bin de `REEMU_VFLASH_BIOS_DIR`.
    fn flashem_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let core_id = "flashem_libretro";
        let bin = cores_dir.join("flashem-smoke.bin");
        std::fs::write(&bin, vec![0; 20 * 2352]).unwrap();
        let cue = cores_dir.join("flashem-smoke.cue");
        std::fs::write(
            &cue,
            "FILE \"flashem-smoke.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n",
        )
        .unwrap();
        if let Err(failure) = refuses_without_firmware(host, core, cores_dir, core_id, &cue) {
            return failure;
        }
        boot_with_user_firmware(
            host,
            core,
            cores_dir,
            core_id,
            &[("70004.bin", "flashem")],
            "REEMU_VFLASH_BIOS_DIR",
            "REEMU_VFLASH_DISC",
        )
    }

    /// Copia `firmware` (nome, subpasta da pasta de sistema) de `source` para
    /// uma pasta de sistema de teste e roda `content` nela.
    #[allow(clippy::too_many_arguments)]
    fn run_with_firmware(
        host: &Path,
        core: &Path,
        cores_dir: &Path,
        core_id: &str,
        firmware: &[(&str, &str)],
        source: &Path,
        content: &Path,
        frames: u32,
    ) -> HostRun {
        let system = cores_dir.join(format!("{core_id}-system"));
        for (name, folder) in firmware {
            let dir = system.join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::copy(source.join(name), dir.join(name))
                .unwrap_or_else(|e| panic!("copiar {name} para a fumaça do {core_id}: {e}"));
        }
        run_frames(host, core, cores_dir, core_id, content, frames, &system)
    }

    /// O core recusa `invalid` (confere o formato do conteúdo) sem derrubar
    /// o processo. Com o jogo do usuário em `content_var`, precisa de
    /// quadros com imagem.
    fn refuses_invalid_then_user_content(
        host: &Path,
        core: &Path,
        cores_dir: &Path,
        core_id: &str,
        invalid: &Path,
        content_var: &str,
    ) -> String {
        let system = cores_dir.join(format!("{core_id}-system"));
        std::fs::create_dir_all(&system).unwrap();
        let refused = run_frames(host, core, cores_dir, core_id, invalid, 60, &system);
        if refused.ok || !refused.log.contains("REEMU_RUN_ERR\t") {
            return format!("FALHA: {core_id} com conteúdo inválido: {}", refused.log);
        }
        let Some(content) = std::env::var_os(content_var) else {
            return format!("recusa conteúdo inválido; boot pendente ({content_var})");
        };
        let run = run_frames(
            host,
            core,
            cores_dir,
            core_id,
            Path::new(&content),
            900,
            &system,
        );
        match (run.ok, colored_frames(&run.log), run.state) {
            (true, Some(n), Some(state)) if n > 0 => {
                format!("recusa conteúdo inválido; o jogo roda 900 quadros com imagem, save state {state}")
            }
            _ => format!("FALHA: boot {core_id}: {}", run.log),
        }
    }

    /// Retro8: o `.p8` em texto com `cls(8)` deixa a tela vermelha contra o
    /// de `cls(0)`. O core lê o cartucho como string C; sem o `\0` depois do
    /// último byte (que o loader põe, como o `filestream_read_file` do
    /// RetroArch) a tela fica preta.
    fn retro8_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let core_id = "retro8_libretro";
        let system = cores_dir.join("retro8-system");
        std::fs::create_dir_all(&system).unwrap();
        let control = cores_dir.join("retro8-preto.p8");
        std::fs::write(&control, crate::smoke_roms::pico8_cart(0)).unwrap();
        let red = cores_dir.join("retro8-vermelho.p8");
        std::fs::write(&red, crate::smoke_roms::pico8_cart(8)).unwrap();
        match boot_against_control(
            host,
            core,
            cores_dir,
            core_id,
            &system,
            60,
            &control,
            &[red],
        ) {
            Ok(states) => match state_summary(core_id, &states) {
                Ok(state) => format!("60 quadros: cls(8) contra cls(0), {state}"),
                Err(failure) => failure,
            },
            Err(failure) => failure,
        }
    }

    /// TamaLIBretro: o programa sintético do E0C6S46 acende o LCD inteiro e
    /// o de controle o deixa apagado (branco). Um arquivo maior que o buffer
    /// de ROM do core é recusado pelo loader antes do `retro_load_game`.
    fn tamalibretro_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let core_id = "tamalibretro_libretro";
        let system = cores_dir.join("tamalibretro-system");
        std::fs::create_dir_all(&system).unwrap();
        let full = cores_dir.join("tamagotchi-cheio.b");
        std::fs::write(&full, crate::smoke_roms::tamagotchi_rom(0xf)).unwrap();
        let empty = cores_dir.join("tamagotchi-vazio.b");
        std::fs::write(&empty, crate::smoke_roms::tamagotchi_rom(0)).unwrap();
        let dark = |content: &Path| {
            last_frame(host, core, cores_dir, core_id, content, 60, &system).map(
                |(pixels, state)| {
                    let dark = pixels
                        .chunks_exact(3)
                        .filter(|p| p.iter().map(|&c| u32::from(c)).sum::<u32>() < 300)
                        .count();
                    (dark as f64 / (pixels.len() / 3).max(1) as f64, state)
                },
            )
        };
        let (lit, state) = match (dark(&full), dark(&empty)) {
            (Ok((lit, state)), Ok((off, _))) if lit > 0.3 && off == 0.0 => (lit, state),
            (Ok((lit, _)), Ok((off, _))) => {
                return format!(
                    "FALHA: TamaLIBretro não acendeu o LCD ({:.0}% contra {:.0}%)",
                    lit * 100.0,
                    off * 100.0
                )
            }
            (Err(failure), _) | (_, Err(failure)) => return failure,
        };
        let big = cores_dir.join("tamagotchi-grande.bin");
        std::fs::write(&big, vec![0; 12288 + 2]).unwrap();
        let refused = run_frames(host, core, cores_dir, core_id, &big, 10, &system);
        if refused.ok || !refused.log.contains("REEMU_RUN_ERR\t") {
            return format!(
                "FALHA: TamaLIBretro aceitou ROM maior que o buffer: {}",
                refused.log
            );
        }
        format!(
            "60 quadros: o programa sintético escurece {:.0}% da tela contra 0% do vazio, save state {state}; recusa ROM maior que 12 KiB",
            lit * 100.0
        )
    }

    /// MojoZork: a história v3 com 12 linhas de texto acende mais pixels
    /// que a vazia (que só tem a barra de status e o fim do jogo).
    fn mojozork_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let core_id = "mojozork_libretro";
        let system = cores_dir.join("mojozork-system");
        std::fs::create_dir_all(&system).unwrap();
        let text = cores_dir.join("zmachine-texto.z3");
        std::fs::write(&text, crate::smoke_roms::z3_story(12)).unwrap();
        let empty = cores_dir.join("zmachine-vazia.z3");
        std::fs::write(&empty, crate::smoke_roms::z3_story(0)).unwrap();
        match (
            bright_share(host, core, cores_dir, core_id, &text, 60, &system),
            bright_share(host, core, cores_dir, core_id, &empty, 60, &system),
        ) {
            (Ok((lit, state)), Ok((base, _))) if lit > base * 1.5 => format!(
                "60 quadros: o texto acende {:.1}% da tela contra {:.1}% da história vazia, save state {state}",
                lit * 100.0,
                base * 100.0
            ),
            (Ok((lit, _)), Ok((base, _))) => format!(
                "FALHA: MojoZork não escreveu o texto ({:.1}% contra {:.1}%)",
                lit * 100.0,
                base * 100.0
            ),
            (Err(failure), _) | (_, Err(failure)) => failure,
        }
    }

    /// Mu: recusa o conteúdo sem `palmos41-en-m515.rom`. Com a ROM de
    /// `REEMU_PALM_ROM_DIR`, instala o PDB vazio e chega ao launcher do Palm
    /// OS (o boot acontece dentro do `retro_load_game`).
    fn mu_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let core_id = "mu_libretro";
        let pdb = cores_dir.join("palm-teste.pdb");
        std::fs::write(&pdb, crate::smoke_roms::palm_pdb()).unwrap();
        if let Err(failure) = refuses_without_firmware(host, core, cores_dir, core_id, &pdb) {
            return failure;
        }
        let Some(source) = std::env::var_os("REEMU_PALM_ROM_DIR") else {
            return "recusa sem a ROM; boot pendente (REEMU_PALM_ROM_DIR)".into();
        };
        let run = run_with_firmware(
            host,
            core,
            cores_dir,
            core_id,
            &[("palmos41-en-m515.rom", "")],
            Path::new(&source),
            &pdb,
            60,
        );
        match (run.ok, colored_frames(&run.log), run.state) {
            (true, Some(60), Some(state)) => {
                format!("recusa sem a ROM; com ela, o launcher do Palm OS em 60 quadros, save state {state}")
            }
            _ => format!("FALHA: boot Mu com a ROM: {}", run.log),
        }
    }

    /// Numero: sem ROM da TI-83 o loader recusa o conteúdo (o core abriria
    /// só com um aviso e cairia no save state). O boot precisa da ROM do
    /// usuário e de um programa.
    fn numero_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let core_id = "numero_libretro";
        let program = cores_dir.join("ti83-vazio.8xp");
        std::fs::write(&program, [0; 64]).unwrap();
        if let Err(failure) = refuses_without_firmware(host, core, cores_dir, core_id, &program) {
            return failure;
        }
        boot_with_user_firmware(
            host,
            core,
            cores_dir,
            core_id,
            &[("ti83se.rom", "")],
            "REEMU_TI83_ROM_DIR",
            "REEMU_TI83_PROGRAM",
        )
    }

    /// Pokket: recusa o cartão de memória (128 KiB, o tamanho exato do
    /// flash) sem `pocketstation.bin`. O boot passa pela BIOS do usuário.
    fn pokket_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let core_id = "pokket_libretro";
        let card = cores_dir.join("pocketstation-vazio.mcd");
        std::fs::write(&card, vec![0; 128 * 1024]).unwrap();
        if let Err(failure) = refuses_without_firmware(host, core, cores_dir, core_id, &card) {
            return failure;
        }
        let Some(source) = std::env::var_os("REEMU_POCKETSTATION_BIOS_DIR") else {
            return "recusa sem a BIOS; boot pendente (REEMU_POCKETSTATION_BIOS_DIR)".into();
        };
        let run = run_with_firmware(
            host,
            core,
            cores_dir,
            core_id,
            &[("pocketstation.bin", "")],
            Path::new(&source),
            &card,
            900,
        );
        match (run.ok, colored_frames(&run.log), run.state) {
            (true, Some(n), Some(state)) if n > 0 => {
                format!("recusa sem a BIOS; com ela, 900 quadros com imagem, save state {state}")
            }
            _ => format!("FALHA: boot Pokket com a BIOS: {}", run.log),
        }
    }

    fn coolbaremu_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::io::Write;

        let system = cores_dir.join("coolbaremu-system");
        std::fs::create_dir_all(&system).unwrap();
        let media = cores_dir.join("coolbaremu-smoke");
        let program = crate::smoke_roms::coolbar_program();
        std::fs::write(media.with_extension("cbe"), &program).unwrap();
        let mut zip =
            zip::ZipWriter::new(std::fs::File::create(media.with_extension("zip")).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("auxiliar.gba", options).unwrap();
        zip.write_all(b"outra plataforma").unwrap();
        zip.start_file("teste.CBE", options).unwrap();
        zip.write_all(&program).unwrap();
        zip.finish().unwrap();

        let run = |ext| {
            let content = media.with_extension(ext);
            run_host(
                host,
                core,
                &[
                    "--run".as_ref(),
                    cores_dir.as_os_str(),
                    "coolbaremu_libretro".as_ref(),
                    content.as_os_str(),
                    "30".as_ref(),
                    system.as_os_str(),
                ],
                &system.join("run.txt"),
            )
        };
        for ext in ["cbe", "zip"] {
            let (status, output, detail) = run(ext);
            let rendered = output
                .lines()
                .any(|line| line == "REEMU_RUN_CENTER\t255\t0\t0");
            let state = output
                .lines()
                .any(|line| line.starts_with("REEMU_RUN_OK\t30\t30\t") && line.ends_with("\tok"));
            if !status.is_some_and(|status| status.success()) || !rendered || !state {
                return format!("FALHA: boot CoolbarEmu ({ext}): {output}{detail}");
            }
        }
        std::fs::write(media.with_extension("cbe"), b"CBE truncado").unwrap();
        let (status, output, detail) = run("cbe");
        if status.and_then(|status| status.code()) != Some(2) || !output.contains("REEMU_RUN_ERR\t")
        {
            return format!("FALHA: CoolbarEmu com CBE truncado: {output}{detail}");
        }
        "30 quadros em CBE e ZIP sem BIOS, save state ok".into()
    }

    /// Supermodel: sem um set de Model 3 de verdade (não há ROM livre), a
    /// fumaça usa um ZIP que não está no `Games.xml`. O `retro_load_game`
    /// negocia o contexto (`SET_HW_RENDER`) antes de procurar o jogo, então o
    /// ZIP desconhecido prova que o ReEmu aceita o OpenGL 4.1 core do New3D
    /// (`RETRO_HW_CONTEXT_OPENGL_CORE` = 3 no `libretro.h`) e que o core
    /// recusa o conteúdo sem cair.
    fn supermodel_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::io::Write;

        let system = cores_dir.join("supermodel-system");
        std::fs::create_dir_all(&system).unwrap();
        let content = cores_dir.join("supermodel-smoke.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&content).unwrap());
        zip.start_file("epr-00000.20", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"nao e um set de Model 3").unwrap();
        zip.finish().unwrap();

        let (status, output, detail) = run_host_env(
            host,
            core,
            &[
                "--run".as_ref(),
                cores_dir.as_os_str(),
                "supermodel_libretro".as_ref(),
                content.as_os_str(),
                "30".as_ref(),
                system.as_os_str(),
            ],
            &system.join("run.txt"),
            &[("REEMU_HW_TRACE", "1".as_ref())],
        );
        if !output
            .lines()
            .any(|line| line == "REEMU_HW\tset_hw_render\t3\t4.1\taceito")
        {
            return format!("FALHA: Supermodel sem OpenGL 4.1 core aceito: {output}{detail}");
        }
        if status.and_then(|status| status.code()) != Some(2) || !output.contains("REEMU_RUN_ERR\t")
        {
            return format!("FALHA: Supermodel com ZIP fora do Games.xml: {output}{detail}");
        }
        "OpenGL 4.1 core aceito; ZIP fora do Games.xml recusado sem cair".into()
    }

    /// OpenLara: sem dados livres do Tomb Raider, a fumaça cobre a recusa do
    /// loader. O core aceita qualquer caminho no `retro_load_game` e só lê a
    /// fase no `context_reset`, onde cai com um arquivo que não é fase (até
    /// com o número mágico certo e o resto zerado); por isso o ReEmu confere
    /// o número mágico antes e recusa arquivo compactado.
    fn openlara_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let system = cores_dir.join("openlara-system");
        let data = cores_dir.join("openlara-smoke").join("DATA");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let level = data.join("LEVEL1.PHD");
        std::fs::write(&level, b"nao e uma fase do Tomb Raider").unwrap();
        let archive = cores_dir.join("openlara-smoke.zip");
        std::fs::write(&archive, b"PK\x05\x06").unwrap();

        for (content, expected) in [
            (&level, "não reconheceu"),
            (&archive, "pasta do jogo extraída"),
        ] {
            let (status, output, detail) = run_host(
                host,
                core,
                &[
                    "--run".as_ref(),
                    cores_dir.as_os_str(),
                    "openlara_libretro".as_ref(),
                    content.as_os_str(),
                    "30".as_ref(),
                    system.as_os_str(),
                ],
                &system.join("run.txt"),
            );
            if status.and_then(|status| status.code()) != Some(2)
                || !output
                    .lines()
                    .any(|line| line.starts_with("REEMU_RUN_ERR\t") && line.contains(expected))
            {
                return format!(
                    "FALHA: OpenLara com {}: {output}{detail}",
                    content.display()
                );
            }
        }
        "fase inválida e ZIP recusados antes do core, sem cair".into()
    }

    /// Boom 3: sem os dados do Doom 3 (não são livres), a fumaça confere a
    /// recusa do loader quando nenhum `.pk4` traz o `default.cfg` (sem ele o
    /// dhewm3 encerra o processo com `FatalError`) e, com um `.pk4` sintético
    /// que só traz o `default.cfg`, que o ReEmu aceita o OpenGL core pedido
    /// pelo renderizador escolhido via `GET_PREFERRED_HW_RENDER`. Depois disso
    /// o motor para por falta dos materiais do jogo, o que é esperado.
    fn boom3_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::io::Write;

        let system = cores_dir.join("boom3-system");
        let base = cores_dir.join("boom3-smoke").join("base");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::create_dir_all(&base).unwrap();
        let content = base.join("pak000.pk4");
        let run = || {
            run_host_env(
                host,
                core,
                &[
                    "--run".as_ref(),
                    cores_dir.as_os_str(),
                    "boom3_libretro".as_ref(),
                    content.as_os_str(),
                    "30".as_ref(),
                    system.as_os_str(),
                ],
                &system.join("run.txt"),
                &[("REEMU_HW_TRACE", "1".as_ref())],
            )
        };

        std::fs::write(&content, b"nao e um pk4 do Doom 3").unwrap();
        let (status, output, detail) = run();
        if status.and_then(|status| status.code()) != Some(2)
            || !output
                .lines()
                .any(|line| line.starts_with("REEMU_RUN_ERR\t") && line.contains("default.cfg"))
        {
            return format!("FALHA: Boom 3 sem default.cfg: {output}{detail}");
        }

        let mut zip = zip::ZipWriter::new(std::fs::File::create(&content).unwrap());
        zip.start_file("default.cfg", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"// fumaca do ReEmu\n").unwrap();
        zip.finish().unwrap();
        let (_, output, detail) = run();
        let Some(context) = output.lines().find_map(|line| {
            line.strip_prefix("REEMU_HW\tset_hw_render\t3\t")
                .and_then(|rest| rest.strip_suffix("\taceito"))
        }) else {
            return format!("FALHA: Boom 3 sem OpenGL core aceito: {output}{detail}");
        };
        format!("sem default.cfg recusado antes do core; OpenGL {context} core aceito")
    }

    fn engine3d_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        // PNG 4x4 todo vermelho (RGB de 8 bits). O visualizador de imagens do
        // core usa a imagem como textura dos cubos.
        const RED_PNG: [u8; 74] = [
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x04, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x26, 0x93, 0x09, 0x29, 0x00, 0x00, 0x00, 0x11, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0x00, 0x47, 0x08, 0x16, 0x5e, 0x0e, 0x00, 0xae, 0x93,
            0x0f, 0xf1, 0xa6, 0x94, 0x48, 0x23, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44,
            0xae, 0x42, 0x60, 0x82,
        ];
        let system = cores_dir.join("3dengine-system");
        let media = cores_dir.join("3dengine-smoke");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::write(media.with_extension("png"), RED_PNG).unwrap();
        std::fs::write(
            media.with_extension("obj"),
            "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n",
        )
        .unwrap();
        let run = |ext| {
            run_host_env(
                host,
                core,
                &[
                    "--run".as_ref(),
                    cores_dir.as_os_str(),
                    "3dengine_libretro".as_ref(),
                    media.with_extension(ext).as_os_str(),
                    "30".as_ref(),
                    system.as_os_str(),
                ],
                &system.join("run.txt"),
                &[("REEMU_HW_TRACE", "1".as_ref())],
            )
        };

        let (status, output, detail) = run("png");
        if !status.is_some_and(|status| status.success()) {
            return format!("FALHA: 3D Engine com PNG: {output}{detail}");
        }
        let Some(context) = output.lines().find_map(|line| {
            line.strip_prefix("REEMU_HW\tset_hw_render\t1\t")
                .and_then(|rest| rest.strip_suffix("\taceito"))
        }) else {
            return format!("FALHA: 3D Engine sem OpenGL de compatibilidade aceito: {output}");
        };
        if !output
            .lines()
            .any(|line| line == "REEMU_RUN_CENTER\t255\t0\t0")
        {
            return format!("FALHA: 3D Engine não desenhou a textura vermelha: {output}");
        }

        let (status, output, detail) = run("obj");
        if !status.is_some_and(|status| status.success())
            || !output
                .lines()
                .any(|line| line.starts_with("REEMU_RUN_OK\t"))
        {
            return format!("FALHA: 3D Engine com OBJ: {output}{detail}");
        }
        format!("OpenGL de compatibilidade aceito (versão pedida {context}); PNG desenhado e OBJ aberto")
    }

    /// Sem a BIOS em `nuance/`, o Nuance recusa o conteúdo depois de pedir o
    /// contexto. Com `REEMU_NUANCE_BIOS_DIR` (os três `.cof` do repositório
    /// do Nuance), roda o `minibios.cof` como programa COFF até o fim, na
    /// resolução do NUON.
    fn nuance_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let system = cores_dir.join("nuance-system");
        std::fs::create_dir_all(&system).unwrap();
        let junk = cores_dir.join("nuance-smoke.run");
        std::fs::write(&junk, b"nao e um programa NUON").unwrap();
        let run = |content: &Path| {
            run_host_env(
                host,
                core,
                &[
                    "--run".as_ref(),
                    cores_dir.as_os_str(),
                    "nuance_libretro".as_ref(),
                    content.as_os_str(),
                    "30".as_ref(),
                    system.as_os_str(),
                ],
                &system.join("run.txt"),
                &[("REEMU_HW_TRACE", "1".as_ref())],
            )
        };

        let (status, output, detail) = run(&junk);
        if status.and_then(|status| status.code()) != Some(2)
            || !output
                .lines()
                .any(|line| line.starts_with("REEMU_RUN_ERR\t"))
        {
            return format!("FALHA: Nuance sem BIOS: {output}{detail}");
        }
        if !output
            .lines()
            .any(|line| line == "REEMU_HW\tset_hw_render\t1\t2.1\taceito")
        {
            return format!("FALHA: Nuance sem OpenGL 2.1 aceito: {output}");
        }
        let Some(bios) = std::env::var_os("REEMU_NUANCE_BIOS_DIR").map(PathBuf::from) else {
            return "OpenGL 2.1 de compatibilidade aceito; sem BIOS recusado sem cair; \
                    primeiro quadro pendente (REEMU_NUANCE_BIOS_DIR)"
                .into();
        };
        let firmware = system.join("nuance");
        std::fs::create_dir_all(&firmware).unwrap();
        for name in ["bios.cof", "minibios.cof", "minibiosX.cof"] {
            std::fs::copy(bios.join(name), firmware.join(name))
                .expect("copiar a BIOS de teste do Nuance");
        }
        let (status, output, detail) = run(&bios.join("minibios.cof"));
        if !status.is_some_and(|status| status.success())
            || !output
                .lines()
                .any(|line| line.starts_with("REEMU_RUN_OK\t"))
            || !output
                .lines()
                .any(|line| line == "REEMU_RUN_SIZE\t720\t480")
        {
            return format!("FALHA: Nuance com BIOS: {output}{detail}");
        }
        "OpenGL 2.1 de compatibilidade aceito; sem BIOS recusado sem cair; \
         com BIOS rodou a 720x480"
            .into()
    }

    /// Sem `GAME.CON` o EDuke32 encerra o processo; o loader recusa antes.
    /// Com um GRP sintético (`GAME.CON` vazio e uma `PALETTE.DAT` de 32
    /// tons), o motor sobe no OpenGL de compatibilidade e roda.
    fn eduke32_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        fn grp(path: &Path, files: &[(&str, Vec<u8>)]) {
            let mut data = b"KenSilverman".to_vec();
            data.extend((files.len() as u32).to_le_bytes());
            for (name, body) in files {
                let mut entry = [0u8; 16];
                entry[..name.len()].copy_from_slice(name.as_bytes());
                entry[12..].copy_from_slice(&(body.len() as u32).to_le_bytes());
                data.extend(entry);
            }
            for (_, body) in files {
                data.extend(body);
            }
            std::fs::write(path, data).unwrap();
        }
        let system = cores_dir.join("eduke32-system");
        let empty_dir = cores_dir.join("eduke32-vazio");
        let game_dir = cores_dir.join("eduke32-smoke");
        for dir in [&system, &empty_dir, &game_dir] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let run = |content: &Path| {
            run_host_env(
                host,
                core,
                &[
                    "--run".as_ref(),
                    cores_dir.as_os_str(),
                    "eduke32_libretro".as_ref(),
                    content.as_os_str(),
                    "30".as_ref(),
                    system.as_os_str(),
                ],
                &system.join("run.txt"),
                &[("REEMU_HW_TRACE", "1".as_ref())],
            )
        };

        let empty = empty_dir.join("EMPTY.GRP");
        grp(&empty, &[]);
        let (status, output, detail) = run(&empty);
        if status.and_then(|status| status.code()) != Some(2)
            || !output
                .lines()
                .any(|line| line.starts_with("REEMU_RUN_ERR\t") && line.contains("GAME.CON"))
        {
            return format!("FALHA: EDuke32 sem GAME.CON: {output}{detail}");
        }

        // PALETTE.DAT: 256 cores RGB de 6 bits, o número de tons (i16) e as
        // tabelas de tons e de transparência.
        let mut palette: Vec<u8> = (0..768).map(|i| (i % 64) as u8).collect();
        palette.extend(32i16.to_le_bytes());
        palette.extend(vec![0; 32 * 256 + 65_536]);
        let base = game_dir.join("DUKE3D.GRP");
        grp(
            &base,
            &[
                ("GAME.CON", b"// fumaca do ReEmu\n".to_vec()),
                ("PALETTE.DAT", palette),
            ],
        );
        let (status, output, detail) = run(&base);
        if !status.is_some_and(|status| status.success())
            || !output
                .lines()
                .any(|line| line == "REEMU_HW\tset_hw_render\t1\t3.0\taceito")
            || !output.lines().any(|line| {
                line.strip_prefix("REEMU_RUN_OK\t")
                    .and_then(|rest| rest.split('\t').next())
                    .and_then(|frames| frames.parse::<u32>().ok())
                    .is_some_and(|frames| frames > 0)
            })
        {
            return format!("FALHA: EDuke32 com GRP sintético: {output}{detail}");
        }
        "sem GAME.CON recusado antes do core; OpenGL 3.0 de compatibilidade aceito e \
         GRP sintético rodando"
            .into()
    }

    /// WAD inválido e PWAD sem IWAD são recusados antes do core. Um IWAD
    /// sintético passa pelo loader e confere o contexto. Com
    /// `REEMU_DOOM_IWAD` (o `freedoom2.wad` do Freedoom, por exemplo), roda o
    /// jogo e exige imagem com cor e áudio.
    fn uzdoom_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let system = cores_dir.join("uzdoom-system");
        let dir = cores_dir.join("uzdoom-smoke");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let wad = |path: &Path, magic: &[u8; 4]| {
            let mut data = magic.to_vec();
            data.extend(0i32.to_le_bytes());
            data.extend(12i32.to_le_bytes());
            std::fs::write(path, data).unwrap();
        };
        let run = |content: &Path, frames: &str| {
            run_host_env(
                host,
                core,
                &[
                    "--run".as_ref(),
                    cores_dir.as_os_str(),
                    "uzdoom_libretro".as_ref(),
                    content.as_os_str(),
                    frames.as_ref(),
                    system.as_os_str(),
                ],
                &system.join("run.txt"),
                &[("REEMU_HW_TRACE", "1".as_ref())],
            )
        };
        let refused = |output: &str, status: Option<std::process::ExitStatus>| {
            status.and_then(|status| status.code()) == Some(2)
                && output
                    .lines()
                    .any(|line| line.starts_with("REEMU_RUN_ERR\t"))
        };

        let junk = dir.join("junk.wad");
        std::fs::write(&junk, b"nao e um wad do Doom").unwrap();
        let (status, output, detail) = run(&junk, "10");
        if !refused(&output, status) {
            return format!("FALHA: UZDoom com WAD inválido: {output}{detail}");
        }
        std::fs::remove_file(&junk).unwrap();
        let pwad = dir.join("mod.wad");
        wad(&pwad, b"PWAD");
        let (status, output, detail) = run(&pwad, "10");
        if !refused(&output, status) {
            return format!("FALHA: UZDoom com PWAD sem IWAD: {output}{detail}");
        }
        let iwad = dir.join("doom2.wad");
        wad(&iwad, b"IWAD");
        let (status, output, detail) = run(&iwad, "10");
        if !status.is_some_and(|status| status.success())
            || !output
                .lines()
                .any(|line| line == "REEMU_HW\tset_hw_render\t1\t0.0\taceito")
        {
            return format!("FALHA: UZDoom sem OpenGL de compatibilidade aceito: {output}{detail}");
        }
        let Some(real) = std::env::var_os("REEMU_DOOM_IWAD").map(PathBuf::from) else {
            return "WAD inválido e PWAD sozinho recusados; OpenGL de compatibilidade aceito; \
                    jogo pendente (REEMU_DOOM_IWAD)"
                .into();
        };
        let (status, output, detail) = run(&real, "300");
        let played = output.lines().any(|line| {
            line.strip_prefix("REEMU_RUN_OK\t").is_some_and(|rest| {
                let fields: Vec<u64> = rest
                    .split('\t')
                    .take(3)
                    .filter_map(|f| f.parse().ok())
                    .collect();
                fields.len() == 3 && fields[1] > 0 && fields[2] > 0
            })
        });
        if !status.is_some_and(|status| status.success()) || !played {
            return format!("FALHA: UZDoom com o IWAD: {output}{detail}");
        }
        "WAD inválido e PWAD sozinho recusados; OpenGL de compatibilidade aceito; \
         IWAD com imagem e áudio"
            .into()
    }

    /// Um `.v32` sem a assinatura `V32-CART` é recusado antes do core (sem
    /// isso ele abriria só a BIOS). Com `REEMU_VIRCON32_GAME` (um cartucho de
    /// verdade, como o "Simple Tennis" do libretro-content), roda o jogo no
    /// OpenGL core 3.0 e exige imagem com cor e áudio.
    fn vircon32_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let system = cores_dir.join("vircon32-system");
        std::fs::create_dir_all(&system).unwrap();
        let run = |content: &Path, frames: &str| {
            run_host_env(
                host,
                core,
                &[
                    "--run".as_ref(),
                    cores_dir.as_os_str(),
                    "vircon32_libretro".as_ref(),
                    content.as_os_str(),
                    frames.as_ref(),
                    system.as_os_str(),
                ],
                &system.join("run.txt"),
                &[("REEMU_HW_TRACE", "1".as_ref())],
            )
        };

        let junk = cores_dir.join("vircon32-smoke.v32");
        std::fs::write(&junk, b"V32-BIOS nao e um cartucho").unwrap();
        let (status, output, detail) = run(&junk, "10");
        if status.and_then(|status| status.code()) != Some(2)
            || !output
                .lines()
                .any(|line| line.starts_with("REEMU_RUN_ERR\t") && line.contains("V32-CART"))
        {
            return format!("FALHA: Vircon32 com cartucho inválido: {output}{detail}");
        }
        let Some(game) = std::env::var_os("REEMU_VIRCON32_GAME").map(PathBuf::from) else {
            return "cartucho inválido recusado antes do core; jogo pendente (REEMU_VIRCON32_GAME)"
                .into();
        };
        let (status, output, detail) = run(&game, "300");
        let played = output.lines().any(|line| {
            line.strip_prefix("REEMU_RUN_OK\t").is_some_and(|rest| {
                let fields: Vec<u64> = rest
                    .split('\t')
                    .take(3)
                    .filter_map(|f| f.parse().ok())
                    .collect();
                fields.len() == 3 && fields[1] > 0 && fields[2] > 0
            })
        });
        if !status.is_some_and(|status| status.success())
            || !played
            || !output
                .lines()
                .any(|line| line == "REEMU_HW\tset_hw_render\t3\t3.0\taceito")
        {
            return format!("FALHA: Vircon32 com o cartucho: {output}{detail}");
        }
        "cartucho inválido recusado antes do core; OpenGL core 3.0 aceito e jogo com imagem e áudio"
            .into()
    }

    /// Um `Doukutsu.exe` sem a pasta `data` ao lado é recusado antes do core
    /// (sem ela o core abre numa tela de erro). Com `REEMU_CAVESTORY_DIR` (a
    /// pasta do Cave Story freeware, como a "Cave Story (En).zip" dos assets do
    /// buildbot), roda o jogo no ritmo real — o core conta o tempo pelo
    /// relógio, então sem `--paced` fica parado na abertura — e exige imagem
    /// e áudio audível no OpenGL core 2.1.
    fn doukutsu_rs_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let system = cores_dir.join("doukutsu-rs-system");
        let lone = cores_dir.join("doukutsu-rs-sem-data");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::create_dir_all(&lone).unwrap();
        let run = |content: &Path, frames: &str, paced: bool| {
            let mut args: Vec<&std::ffi::OsStr> = vec![
                "--run".as_ref(),
                cores_dir.as_os_str(),
                "doukutsu_rs_libretro".as_ref(),
                content.as_os_str(),
                frames.as_ref(),
                system.as_os_str(),
            ];
            if paced {
                args.push("--paced".as_ref());
            }
            run_host_env(
                host,
                core,
                &args,
                &system.join("run.txt"),
                &[("REEMU_HW_TRACE", "1".as_ref())],
            )
        };

        let exe = lone.join("Doukutsu.exe");
        std::fs::write(&exe, b"MZ sem a pasta data").unwrap();
        let (status, output, detail) = run(&exe, "10", false);
        if status.and_then(|status| status.code()) != Some(2)
            || !output
                .lines()
                .any(|line| line.starts_with("REEMU_RUN_ERR\t") && line.contains("data"))
        {
            return format!("FALHA: doukutsu-rs sem a pasta data: {output}{detail}");
        }
        let Some(game) = std::env::var_os("REEMU_CAVESTORY_DIR").map(PathBuf::from) else {
            return "sem a pasta data recusado antes do core; jogo pendente (REEMU_CAVESTORY_DIR)"
                .into();
        };
        let (status, output, detail) = run(&game.join("Doukutsu.exe"), "720", true);
        let played = output.lines().any(|line| {
            line.strip_prefix("REEMU_RUN_OK\t").is_some_and(|rest| {
                let fields: Vec<u64> = rest
                    .split('\t')
                    .take(2)
                    .filter_map(|f| f.parse().ok())
                    .collect();
                fields.len() == 2 && fields[1] > 0
            })
        });
        if !status.is_some_and(|status| status.success())
            || !played
            || !output.lines().any(|line| line == "REEMU_RUN_AUDIBLE\ttrue")
            || !output
                .lines()
                .any(|line| line == "REEMU_HW\tset_hw_render\t3\t2.1\taceito")
        {
            return format!("FALHA: doukutsu-rs com o Cave Story: {output}{detail}");
        }
        "sem a pasta data recusado antes do core; OpenGL core 2.1 aceito, título com imagem e música"
            .into()
    }

    /// Um `.cps` sem cabeçalho de save é recusado antes do core: o `GameSave`
    /// do port lança `ParseException` e o `retro_load_game` não a captura (o
    /// processo cai). Dois saves OPS1 sintéticos, gerados aqui com um
    /// documento BSON e bzip2: um vazio e um com `wallMap` todo de parede
    /// (tipo 8, `WL_WALL`). A parede pinta o centro de cinza; o vazio fica
    /// preto.
    fn powdertoy_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        // "OPS1", versão 92, CELL 4, 153x96 blocos, tamanho do BSON e o BSON
        // em bzip2. Vazio: `{}`. Parede: `{wallMap: <bin 0x80, 153*96 x 8>}`.
        const EMPTY_SAVE: [u8; 49] = [
            0x4f, 0x50, 0x53, 0x31, 0x5c, 0x04, 0x99, 0x60, 0x05, 0x00, 0x00, 0x00, 0x42, 0x5a,
            0x68, 0x39, 0x31, 0x41, 0x59, 0x26, 0x53, 0x59, 0xd1, 0x16, 0xa0, 0x6d, 0x00, 0x00,
            0x02, 0xc0, 0x00, 0x42, 0x00, 0x20, 0x00, 0x21, 0x00, 0x82, 0x93, 0x17, 0x72, 0x45,
            0x38, 0x50, 0x90, 0xd1, 0x16, 0xa0, 0x6d,
        ];
        const WALL_SAVE: [u8; 85] = [
            0x4f, 0x50, 0x53, 0x31, 0x5c, 0x04, 0x99, 0x60, 0x73, 0x39, 0x00, 0x00, 0x42, 0x5a,
            0x68, 0x39, 0x31, 0x41, 0x59, 0x26, 0x53, 0x59, 0xa9, 0xa9, 0x4b, 0x4a, 0x00, 0x00,
            0x7c, 0x4d, 0xe0, 0xc2, 0x40, 0x00, 0x20, 0x00, 0x02, 0x60, 0x04, 0x48, 0x80, 0x40,
            0x00, 0x02, 0x00, 0x00, 0x08, 0x20, 0x00, 0x21, 0x15, 0x09, 0x84, 0x3d, 0xa8, 0x40,
            0x00, 0x0c, 0x16, 0xe5, 0x5c, 0x88, 0x2c, 0xd8, 0xa8, 0x95, 0xf5, 0x6a, 0x56, 0x21,
            0xe4, 0xb7, 0x04, 0x5e, 0x8b, 0xb9, 0x22, 0x9c, 0x28, 0x48, 0x54, 0xd4, 0xa5, 0xa5,
            0x00,
        ];
        let system = cores_dir.join("powdertoy-system");
        std::fs::create_dir_all(&system).unwrap();
        let run = |name: &str, bytes: &[u8]| {
            let content = cores_dir.join(name);
            std::fs::write(&content, bytes).unwrap();
            run_host_env(
                host,
                core,
                &[
                    "--run".as_ref(),
                    cores_dir.as_os_str(),
                    "thepowdertoy_libretro".as_ref(),
                    content.as_os_str(),
                    "30".as_ref(),
                    system.as_os_str(),
                ],
                &system.join("run.txt"),
                &[("REEMU_HW_TRACE", "1".as_ref())],
            )
        };
        let center = |output: &str| {
            output.lines().find_map(|line| {
                let rgb: Vec<u8> = line
                    .strip_prefix("REEMU_RUN_CENTER\t")?
                    .split('\t')
                    .filter_map(|v| v.parse().ok())
                    .collect();
                (rgb.len() == 3).then(|| [rgb[0], rgb[1], rgb[2]])
            })
        };

        let (status, output, detail) = run("powdertoy-lixo.cps", b"nao e um save do TPT");
        if status.and_then(|status| status.code()) != Some(2)
            || !output
                .lines()
                .any(|line| line.starts_with("REEMU_RUN_ERR\t") && line.contains("OPS1"))
        {
            return format!("FALHA: The Powder Toy com save inválido: {output}{detail}");
        }
        let (status, empty, detail) = run("powdertoy-vazio.cps", &EMPTY_SAVE);
        if !status.is_some_and(|status| status.success()) || center(&empty) != Some([0, 0, 0]) {
            return format!("FALHA: The Powder Toy com save vazio: {empty}{detail}");
        }
        let (status, wall, detail) = run("powdertoy-parede.cps", &WALL_SAVE);
        let gray = center(&wall).is_some_and(|[r, g, b]| r > 0 && r == g && g == b);
        if !status.is_some_and(|status| status.success())
            || !gray
            || wall.lines().any(|line| line.starts_with("REEMU_HW\t"))
            || !wall
                .lines()
                .any(|line| line.ends_with("\tok") && line.starts_with("REEMU_RUN_OK\t"))
        {
            return format!("FALHA: The Powder Toy com save de parede: {wall}{detail}");
        }
        "save inválido recusado antes do core; save sintético desenha a parede por software e serializa"
            .into()
    }

    /// Um arquivo que não é jogo de 3DS e um NCCH sintético sem o flag
    /// `NoCrypto` são recusados no `retro_load_game`, com a mensagem do core
    /// traduzida pelo loader. Com `REEMU_3DS_GAME` (um `.3dsx` homebrew, como
    /// o Super Haxagon), roda o jogo no OpenGL core e exige imagem com cor
    /// nas duas telas empilhadas (400x480). Áudio fica de fora: homebrew só
    /// toca som com o firmware DSP copiado de um 3DS. Serve ao Azahar (pede
    /// 4.3), aos dois Citra (pedem 3.3, mas só rodam num contexto 4.x) e ao
    /// Panda3DS (pede 4.1). `refusals` é o trecho esperado na recusa do
    /// arquivo inválido e na do NCCH: o Citra dá a mesma mensagem para os
    /// dois, e o Panda3DS não dá nenhuma (o loader escreve a dele). O quadro capturado precisa
    /// ter cor na metade direita da tela de cima (x de 240 a 400): um
    /// scissor de 240x400 deixado pelo core cortava ali o quadro do Citra
    /// 2018 no blit do ReEmu.
    fn n3ds_smoke(
        host: &Path,
        core: &Path,
        cores_dir: &Path,
        (core_id, name, gl_version): (&str, &str, &str),
        refusals: (&str, &str),
    ) -> String {
        let system = cores_dir.join(format!("{core_id}-system"));
        let saves = cores_dir.join(format!("{core_id}-saves"));
        std::fs::create_dir_all(&system).unwrap();
        std::fs::create_dir_all(&saves).unwrap();
        let dump = cores_dir.join(format!("{core_id}-quadro.ppm"));
        let run = |content: &Path, frames: &str| {
            run_host_env(
                host,
                core,
                &[
                    "--run".as_ref(),
                    cores_dir.as_os_str(),
                    core_id.as_ref(),
                    content.as_os_str(),
                    frames.as_ref(),
                    system.as_os_str(),
                    "--paced".as_ref(),
                ],
                &system.join("run.txt"),
                &[
                    ("REEMU_HW_TRACE", "1".as_ref()),
                    ("REEMU_RUN_SAVE_DIR", saves.as_os_str()),
                    ("REEMU_RUN_DUMP", dump.as_os_str()),
                ],
            )
        };
        let refused = |output: &str, text: &str| {
            output
                .lines()
                .any(|line| line.starts_with("REEMU_RUN_ERR\t") && line.contains(text))
        };

        let junk = cores_dir.join(format!("{core_id}-lixo.3ds"));
        std::fs::write(&junk, b"nao e um jogo de 3DS").unwrap();
        let (status, output, detail) = run(&junk, "10");
        if status.and_then(|status| status.code()) != Some(2) || !refused(&output, refusals.0) {
            return format!("FALHA: {name} com arquivo inválido: {output}{detail}");
        }
        // NCCH na 0x100, tamanho em unidades de 0x200, `flags[7]` (0x18F) sem
        // o bit `NoCrypto` (0x04): o loader do core o trata como criptografado.
        let mut ncch = vec![0u8; 0x4000];
        ncch[0x100..0x104].copy_from_slice(b"NCCH");
        ncch[0x104..0x108].copy_from_slice(&(0x4000u32 / 0x200).to_le_bytes());
        let encrypted = cores_dir.join(format!("{core_id}-cripto.cxi"));
        std::fs::write(&encrypted, &ncch).unwrap();
        let (status, output, detail) = run(&encrypted, "10");
        if status.and_then(|status| status.code()) != Some(2) || !refused(&output, refusals.1) {
            return format!("FALHA: {name} com NCCH criptografado: {output}{detail}");
        }
        let Some(game) = std::env::var_os("REEMU_3DS_GAME").map(PathBuf::from) else {
            return "inválido e criptografado recusados com mensagem em português; jogo pendente (REEMU_3DS_GAME)"
                .into();
        };
        let (status, output, detail) = run(&game, "300");
        let played = output.lines().any(|line| {
            line.strip_prefix("REEMU_RUN_OK\t").is_some_and(|rest| {
                let fields: Vec<u64> = rest
                    .split('\t')
                    .take(2)
                    .filter_map(|f| f.parse().ok())
                    .collect();
                fields.len() == 2 && fields[1] > 0
            })
        });
        let hw = format!("REEMU_HW\tset_hw_render\t3\t{gl_version}\taceito");
        if !status.is_some_and(|status| status.success())
            || !played
            || !output
                .lines()
                .any(|line| line == "REEMU_RUN_SIZE\t400\t480")
            || !output.lines().any(|line| line == hw)
        {
            return format!("FALHA: {name} com o jogo: {output}{detail}");
        }
        // P6\n400 480\n255\n<RGB>; tela de cima nas linhas 0 a 239.
        let ppm = std::fs::read(&dump).unwrap_or_default();
        let pixels = ppm.splitn(4, |&b| b == b'\n').nth(3).unwrap_or_default();
        let (mut lit, mut total) = (0usize, 0usize);
        for y in 0..240usize {
            for x in 240..400usize {
                let i = (y * 400 + x) * 3;
                if let Some(rgb) = pixels.get(i..i + 3) {
                    total += 1;
                    lit += usize::from(rgb.iter().any(|&c| c > 16));
                }
            }
        }
        if total == 0 || lit * 4 < total {
            return format!(
                "FALHA: {name}: a metade direita da tela de cima saiu escura ({lit} de {total} pixels com cor)"
            );
        }
        format!(
            "inválido e criptografado recusados com mensagem em português; OpenGL core {gl_version} aceito e jogo nas duas telas (400x480)"
        )
    }

    /// Sem BIOS na pasta de sistema, o ParaLLEl DC usa o BIOS reimplementado
    /// (HLE, "Did not load bios, using reios"). Com `REEMU_DC_GAME` (um disco
    /// de Dreamcast em CUE, GDI, CHD ou CDI), roda o jogo no OpenGL e exige
    /// imagem com cor, som e o `SET_HW_RENDER` aceito.
    /// Play! com um jogo de PS2 (`REEMU_PS2_GAME`), sem BIOS. Confere também
    /// que a pasta do Play! (`Play Data Files`) nasceu na pasta pessoal própria
    /// do core, e não na do usuário.
    fn play_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let Some(game) = std::env::var_os("REEMU_PS2_GAME").map(PathBuf::from) else {
            return "jogo pendente (REEMU_PS2_GAME)".into();
        };
        let system = cores_dir.join("play-system");
        let saves = cores_dir.join("play-saves");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::create_dir_all(&saves).unwrap();
        let (status, output, detail) = run_host_env(
            host,
            core,
            &[
                "--run".as_ref(),
                cores_dir.as_os_str(),
                "play_libretro".as_ref(),
                game.as_os_str(),
                "1800".as_ref(),
                system.as_os_str(),
            ],
            &system.join("run.txt"),
            &[
                ("REEMU_HW_TRACE", "1".as_ref()),
                ("REEMU_RUN_SAVE_DIR", saves.as_os_str()),
            ],
        );
        let colored = output.lines().any(|line| {
            line.strip_prefix("REEMU_RUN_OK\t").is_some_and(|rest| {
                rest.split('\t')
                    .nth(1)
                    .and_then(|f| f.parse::<u64>().ok())
                    .is_some_and(|n| n > 0)
            })
        });
        let hw = output.lines().any(|line| {
            line.starts_with("REEMU_HW\tset_hw_render\t") && line.ends_with("\taceito")
        });
        if !status.is_some_and(|status| status.success())
            || !colored
            || !hw
            || !output.lines().any(|line| line == "REEMU_RUN_AUDIBLE\ttrue")
        {
            return format!("FALHA: Play! com o jogo: {output}{detail}");
        }
        let home = core_loader_desktop::core_home_dir(&system, "play_libretro").unwrap();
        let data = if cfg!(windows) {
            home.join("Documents").join("Play Data Files")
        } else {
            home.join("Play Data Files")
        };
        if !data.join("config.xml").is_file() {
            return format!(
                "FALHA: Play! não gravou na pasta pessoal própria ({})",
                data.display()
            );
        }
        "OpenGL aceito; jogo rodando sem BIOS (HLE), com imagem e som; config e memory cards na pasta própria".into()
    }

    /// PCEE2 com um jogo de PS2 (`REEMU_PS2_GAME`) e uma BIOS
    /// (`REEMU_PS2_BIOS`, o arquivo `.bin`), copiada para `pcsx2/bios`. O
    /// caminho do jogo vai com `/`, que o PCSX2 não abre no Windows sem a
    /// troca do loader (`native_content_path`). Roda pelo renderizador por
    /// software, para conferir a imagem no `--run`, e confere que o Vulkan,
    /// o padrão do core, é aceito.
    fn pcee2_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let (Some(game), Some(bios)) = (
            std::env::var_os("REEMU_PS2_GAME").map(PathBuf::from),
            std::env::var_os("REEMU_PS2_BIOS").map(PathBuf::from),
        ) else {
            return "jogo e BIOS pendentes (REEMU_PS2_GAME, REEMU_PS2_BIOS)".into();
        };
        let system = cores_dir.join("pcee2-system");
        let saves = cores_dir.join("pcee2-saves");
        let bios_dir = system.join("pcsx2").join("bios");
        std::fs::create_dir_all(&bios_dir).unwrap();
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::copy(&bios, bios_dir.join(bios.file_name().unwrap())).unwrap();
        let game = game.to_string_lossy().replace('\\', "/");
        let run = |renderer: &str, frames: &str| {
            let options = format!("pcsx2_renderer={renderer}");
            run_host_env(
                host,
                core,
                &[
                    "--run".as_ref(),
                    cores_dir.as_os_str(),
                    "pcee2_libretro".as_ref(),
                    game.as_ref(),
                    frames.as_ref(),
                    system.as_os_str(),
                ],
                &system.join(format!("run-{renderer}.txt")),
                &[
                    ("REEMU_HW_TRACE", "1".as_ref()),
                    ("REEMU_RUN_SAVE_DIR", saves.as_os_str()),
                    ("REEMU_RUN_OPTIONS", options.as_ref()),
                ],
            )
        };
        let frames_of = |output: &str, field: usize| {
            output
                .lines()
                .find_map(|line| line.strip_prefix("REEMU_RUN_OK\t"))
                .and_then(|rest| rest.split('\t').nth(field))
                .and_then(|n| n.parse::<u64>().ok())
                .unwrap_or(0)
        };
        let (status, output, detail) = run("software", "900");
        if !status.is_some_and(|status| status.success())
            || frames_of(&output, 1) == 0
            || !output.lines().any(|line| line == "REEMU_RUN_AUDIBLE\ttrue")
        {
            return format!("FALHA: PCEE2 por software: {output}{detail}");
        }
        let (status, output, detail) = run("vulkan", "600");
        let vulkan = output.lines().any(|line| {
            line.starts_with("REEMU_HW\tset_hw_render\t6\t") && line.ends_with("\taceito")
        });
        if !status.is_some_and(|status| status.success()) || !vulkan || frames_of(&output, 0) == 0 {
            return format!("FALHA: PCEE2 em Vulkan: {output}{detail}");
        }
        "BIOS em pcsx2/bios; jogo aberto por caminho com '/'; imagem e som por software; Vulkan aceito".into()
    }

    /// Cemu com um jogo de Wii U (`REEMU_WIIU_GAME`) e as chaves de disco
    /// (`REEMU_WIIU_KEYS`, o `keys.txt`), copiadas para `Cemu/keys.txt`.
    /// Roda em OpenGL, para conferir imagem e som no `--run`, confere que o
    /// Vulkan, o padrão do core, é aceito, e que a memória do console
    /// (`mlc01`) foi criada nos saves.
    fn cemu_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let (Some(game), Some(keys)) = (
            std::env::var_os("REEMU_WIIU_GAME").map(PathBuf::from),
            std::env::var_os("REEMU_WIIU_KEYS").map(PathBuf::from),
        ) else {
            return "jogo e chaves pendentes (REEMU_WIIU_GAME, REEMU_WIIU_KEYS)".into();
        };
        let system = cores_dir.join("cemu-system");
        let saves = cores_dir.join("cemu-saves");
        std::fs::create_dir_all(system.join("Cemu")).unwrap();
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::copy(&keys, system.join("Cemu").join("keys.txt")).unwrap();
        let run = |api: &str, frames: &str| {
            let options = format!("cemu_gpu_api={api}");
            run_host_env(
                host,
                core,
                &[
                    "--run".as_ref(),
                    cores_dir.as_os_str(),
                    "cemu_libretro".as_ref(),
                    game.as_os_str(),
                    frames.as_ref(),
                    system.as_os_str(),
                ],
                &system.join(format!("run-{api}.txt")),
                &[
                    ("REEMU_HW_TRACE", "1".as_ref()),
                    ("REEMU_RUN_SAVE_DIR", saves.as_os_str()),
                    ("REEMU_RUN_OPTIONS", options.as_ref()),
                ],
            )
        };
        let frames_of = |output: &str, field: usize| {
            output
                .lines()
                .find_map(|line| line.strip_prefix("REEMU_RUN_OK\t"))
                .and_then(|rest| rest.split('\t').nth(field))
                .and_then(|n| n.parse::<u64>().ok())
                .unwrap_or(0)
        };
        let (status, output, detail) = run("OpenGL", "1200");
        if !status.is_some_and(|status| status.success())
            || frames_of(&output, 1) == 0
            || !output.lines().any(|line| line == "REEMU_RUN_AUDIBLE\ttrue")
        {
            return format!("FALHA: Cemu em OpenGL: {output}{detail}");
        }
        let (status, output, detail) = run("Vulkan", "600");
        let vulkan = output.lines().any(|line| {
            line.starts_with("REEMU_HW\tset_hw_render\t6\t") && line.ends_with("\taceito")
        });
        if !status.is_some_and(|status| status.success()) || !vulkan || frames_of(&output, 0) == 0 {
            return format!("FALHA: Cemu em Vulkan: {output}{detail}");
        }
        if !saves.join("Cemu").join("mlc01").is_dir() {
            return "FALHA: o Cemu não criou Cemu/mlc01 nos saves".into();
        }
        "chaves em Cemu/keys.txt; .wux com imagem e som em OpenGL; Vulkan aceito; mlc01 nos saves"
            .into()
    }

    /// RPCS3: o `retro_run` volta na hora enquanto o jogo inicia (o boot
    /// segue nas threads dele) e o `--run` não espera pelo ritmo, então aqui
    /// não se contam quadros: confere o firmware instalado e o OpenGL
    /// aceito. O Vulkan fica de fora: o `--run` cria o device ele mesmo, sem
    /// o `create_device` da negociação que o RPCS3 precisa (sem ele o core
    /// cai em `VK_ERROR_SURFACE_LOST`). A imagem, nos dois, é conferida pelo
    /// teste do anel (`d3d11_zero_copy_frames_flow_through_the_ring`).
    fn rpcs3_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let (Some(game), Some(firmware)) = (
            std::env::var_os("REEMU_PS3_GAME").map(PathBuf::from),
            std::env::var_os("REEMU_PS3_FIRMWARE").map(PathBuf::from),
        ) else {
            return "jogo e firmware pendentes (REEMU_PS3_GAME, REEMU_PS3_FIRMWARE)".into();
        };
        let system = cores_dir.join("rpcs3-system");
        let saves = cores_dir.join("rpcs3-saves");
        std::fs::create_dir_all(system.join("rpcs3")).unwrap();
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::copy(&firmware, system.join("rpcs3").join("PS3UPDAT.PUP")).unwrap();
        let run = |renderer: &str| {
            let options = format!("rpcs3_renderer={renderer}");
            run_host_env(
                host,
                core,
                &[
                    "--run".as_ref(),
                    cores_dir.as_os_str(),
                    "rpcs3_libretro".as_ref(),
                    game.as_os_str(),
                    "600".as_ref(),
                    system.as_os_str(),
                ],
                &system.join(format!("run-{renderer}.txt")),
                &[
                    ("REEMU_HW_TRACE", "1".as_ref()),
                    ("REEMU_RUN_SAVE_DIR", saves.as_os_str()),
                    ("REEMU_RUN_OPTIONS", options.as_ref()),
                ],
            )
        };
        let accepted = |output: &str, context: &str| {
            output.lines().any(|line| {
                line.starts_with(&format!("REEMU_HW\tset_hw_render\t{context}\t"))
                    && line.ends_with("\taceito")
            })
        };
        let (status, output, detail) = run("opengl");
        if !status.is_some_and(|status| status.success()) || !accepted(&output, "3") {
            return format!("FALHA: RPCS3 em OpenGL: {output}{detail}");
        }
        if !system.join("rpcs3").join("dev_flash").is_dir() {
            return "FALHA: o RPCS3 não instalou o firmware em rpcs3/dev_flash".into();
        }
        "firmware instalado em rpcs3/dev_flash; OpenGL aceito".into()
    }

    /// Vita3K: o jogo e o firmware são preparados em segundo plano enquanto
    /// o `retro_run` roda, e o `--run` não espera pelo ritmo, então aqui só
    /// se confere o contexto OpenGL aceito (o `--run` responde OpenGL ao
    /// `GET_PREFERRED_HW_RENDER`, que o padrão `auto` segue) e os dados
    /// embutidos desempacotados em `vita3k/`. Firmware, imagem e Vulkan são
    /// conferidos pelo teste do anel (`d3d11_zero_copy_frames_flow_through_the_ring`).
    fn vita3k_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let Some(game) = std::env::var_os("REEMU_PSVITA_GAME").map(PathBuf::from) else {
            return "jogo pendente (REEMU_PSVITA_GAME)".into();
        };
        let system = cores_dir.join("vita3k-system");
        let saves = cores_dir.join("vita3k-saves");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::create_dir_all(&saves).unwrap();
        let (status, output, detail) = run_host_env(
            host,
            core,
            &[
                "--run".as_ref(),
                cores_dir.as_os_str(),
                "vita3k_libretro".as_ref(),
                game.as_os_str(),
                "600".as_ref(),
                system.as_os_str(),
            ],
            &system.join("run.txt"),
            &[
                ("REEMU_HW_TRACE", "1".as_ref()),
                ("REEMU_RUN_SAVE_DIR", saves.as_os_str()),
            ],
        );
        let opengl = output
            .lines()
            .any(|line| line == "REEMU_HW\tset_hw_render\t3\t4.4\taceito");
        if !status.is_some_and(|status| status.success()) || !opengl {
            return format!("FALHA: Vita3K em OpenGL: {output}{detail}");
        }
        if !system.join("vita3k").join("data").is_dir() {
            return "FALHA: o Vita3K não desempacotou os dados em vita3k/data".into();
        }
        "OpenGL 4.4 aceito; dados do core em vita3k/".into()
    }

    /// xemu em OpenGL pelo `--run`: imagem e o HD criado em `xemu/`. O Vulkan
    /// fica de fora: o `--run` cria o device ele mesmo, sem o
    /// `create_device` da negociação que o xemu usa; ele é conferido pelo
    /// teste do anel (`d3d11_zero_copy_frames_flow_through_the_ring`).
    fn xemu_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let (Some(game), Some(mcpx), Some(bios)) = (
            std::env::var_os("REEMU_XBOX_GAME").map(PathBuf::from),
            std::env::var_os("REEMU_XBOX_MCPX").map(PathBuf::from),
            std::env::var_os("REEMU_XBOX_BIOS").map(PathBuf::from),
        ) else {
            return "jogo e BIOS pendentes (REEMU_XBOX_GAME, REEMU_XBOX_MCPX, REEMU_XBOX_BIOS)"
                .into();
        };
        let system = cores_dir.join("xemu-system");
        let saves = cores_dir.join("xemu-saves");
        std::fs::create_dir_all(system.join("xemu")).unwrap();
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::copy(&mcpx, system.join("xemu").join("mcpx_1.0.bin")).unwrap();
        std::fs::copy(&bios, system.join("xemu").join("Complex_4627v1.03.bin")).unwrap();
        let (status, output, detail) = run_host_env(
            host,
            core,
            &[
                "--run".as_ref(),
                cores_dir.as_os_str(),
                "xemu_libretro".as_ref(),
                game.as_os_str(),
                "1200".as_ref(),
                system.as_os_str(),
            ],
            &system.join("run.txt"),
            &[
                ("REEMU_HW_TRACE", "1".as_ref()),
                ("REEMU_RUN_SAVE_DIR", saves.as_os_str()),
                ("REEMU_RUN_OPTIONS", "xemu_renderer=opengl".as_ref()),
            ],
        );
        let colored = output
            .lines()
            .find_map(|line| line.strip_prefix("REEMU_RUN_OK\t"))
            .and_then(|rest| rest.split('\t').nth(1))
            .and_then(|n| n.parse::<u64>().ok())
            .unwrap_or(0);
        let opengl = output
            .lines()
            .any(|line| line == "REEMU_HW\tset_hw_render\t3\t4.0\taceito");
        if !status.is_some_and(|status| status.success()) || !opengl || colored == 0 {
            return format!("FALHA: xemu em OpenGL: {output}{detail}");
        }
        if !system.join("xemu").join("xbox_hdd.qcow2").is_file() {
            return "FALHA: o xemu não criou xemu/xbox_hdd.qcow2".into();
        }
        "OpenGL 4.0 com imagem; HD criado em xemu/xbox_hdd.qcow2".into()
    }

    /// Xenia Edge em Vulkan pelo `--run`: o `SET_HW_RENDER` Vulkan aceito, a
    /// negociação v1 registrada e a pasta `Xenia-Edge/content` criada. O
    /// `--run` usa o device dele, sem o `create_device` do core (o core
    /// aceita: renderiza no device do frontend); o device do core é o da
    /// rota do app, conferida pelo teste do anel. Quadros com cor só são
    /// relatados: não houve jogo de Xbox 360 para conferir a imagem.
    fn xenia_edge_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let Some(game) = std::env::var_os("REEMU_XBOX360_GAME").map(PathBuf::from) else {
            return "jogo pendente (REEMU_XBOX360_GAME)".into();
        };
        let system = cores_dir.join("xenia-system");
        let saves = cores_dir.join("xenia-saves");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::create_dir_all(&saves).unwrap();
        let (status, output, detail) = run_host_env(
            host,
            core,
            &[
                "--run".as_ref(),
                cores_dir.as_os_str(),
                "xenia_edge_libretro".as_ref(),
                game.as_os_str(),
                "600".as_ref(),
                system.as_os_str(),
            ],
            &system.join("run.txt"),
            &[
                ("REEMU_HW_TRACE", "1".as_ref()),
                ("REEMU_RUN_SAVE_DIR", saves.as_os_str()),
            ],
        );
        let vulkan = output
            .lines()
            .any(|line| line == "REEMU_HW\tset_hw_render\t6\t0.0\taceito");
        let negotiation = output
            .lines()
            .any(|line| line == "REEMU_HW\tset_negotiation_interface\t0\t1");
        if !status.is_some_and(|status| status.success()) || !vulkan || !negotiation {
            return format!("FALHA: Xenia Edge em Vulkan: {output}{detail}");
        }
        if !system.join("Xenia-Edge").join("content").is_dir() {
            return "FALHA: o Xenia Edge não criou Xenia-Edge/content".into();
        }
        let colored = output
            .lines()
            .find_map(|line| line.strip_prefix("REEMU_RUN_OK\t"))
            .and_then(|rest| rest.split('\t').nth(1))
            .and_then(|n| n.parse::<u64>().ok())
            .unwrap_or(0);
        format!("Vulkan aceito com a negociação v1; Xenia-Edge/ criada; {colored} quadros com cor")
    }

    fn parallel_dc_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        let Some(game) = std::env::var_os("REEMU_DC_GAME").map(PathBuf::from) else {
            return "jogo pendente (REEMU_DC_GAME)".into();
        };
        let system = cores_dir.join("parallel_dc-system");
        let saves = cores_dir.join("parallel_dc-saves");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::create_dir_all(&saves).unwrap();
        let (status, output, detail) = run_host_env(
            host,
            core,
            &[
                "--run".as_ref(),
                cores_dir.as_os_str(),
                "parallel_dc_libretro".as_ref(),
                game.as_os_str(),
                "900".as_ref(),
                system.as_os_str(),
            ],
            &system.join("run.txt"),
            &[
                ("REEMU_HW_TRACE", "1".as_ref()),
                ("REEMU_RUN_SAVE_DIR", saves.as_os_str()),
            ],
        );
        let colored = output.lines().any(|line| {
            line.strip_prefix("REEMU_RUN_OK\t").is_some_and(|rest| {
                rest.split('\t')
                    .nth(1)
                    .and_then(|f| f.parse::<u64>().ok())
                    .is_some_and(|n| n > 0)
            })
        });
        let hw = output.lines().any(|line| {
            line.starts_with("REEMU_HW\tset_hw_render\t") && line.ends_with("\taceito")
        });
        if !status.is_some_and(|status| status.success())
            || !colored
            || !hw
            || !output.lines().any(|line| line == "REEMU_RUN_AUDIBLE\ttrue")
        {
            return format!("FALHA: ParaLLEl DC com o jogo: {output}{detail}");
        }
        "OpenGL aceito; disco rodando sem BIOS (HLE), com imagem e som".into()
    }

    fn bk_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::io::Write;

        let system = cores_dir.join("bk-system");
        let firmware = system.join("bk");
        std::fs::create_dir_all(&firmware).unwrap();
        let media = cores_dir.join("bk-smoke");
        // Cabeçalho BIN (endereço $0200, 16 bytes) e código PDP-11 que
        // preenche a memória de vídeo e trava em um branch para si mesmo.
        let words = [
            0o1000u16, 0o20, 0o12700, 0o40000, 0o12701, 0o20000, 0o12720, 0o177777, 0o77103, 0o777,
        ];
        let program: Vec<_> = words.into_iter().flat_map(u16::to_le_bytes).collect();
        std::fs::write(media.with_extension("bin"), &program).unwrap();
        let run = |ext| {
            let content = media.with_extension(ext);
            run_host(
                host,
                core,
                &[
                    "--run".as_ref(),
                    cores_dir.as_os_str(),
                    "bk_libretro".as_ref(),
                    content.as_os_str(),
                    "12".as_ref(),
                    system.as_os_str(),
                ],
                &system.join("run.txt"),
            )
        };
        let (status, output, detail) = run("bin");
        if status.and_then(|status| status.code()) != Some(2) || !output.contains("REEMU_RUN_ERR\t")
        {
            return format!("FALHA: Elektronika BK sem firmware: {output}{detail}");
        }

        // O monitor sintético espera o core instalar o programa de teste.
        let mut monitor = [0; 8192];
        monitor[..2].copy_from_slice(&0o777u16.to_le_bytes());
        std::fs::write(firmware.join("MONIT10.ROM"), monitor).unwrap();
        std::fs::write(firmware.join("FOCAL10.ROM"), [0; 24576]).unwrap();
        let mut zip =
            zip::ZipWriter::new(std::fs::File::create(media.with_extension("zip")).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("auxiliar.gba", options).unwrap();
        zip.write_all(b"outra plataforma").unwrap();
        zip.start_file("teste.BIN", options).unwrap();
        zip.write_all(&program).unwrap();
        zip.finish().unwrap();

        for ext in ["bin", "zip"] {
            let (status, output, detail) = run(ext);
            let rendered = output
                .lines()
                .any(|line| line == "REEMU_RUN_CENTER\t255\t0\t0");
            let state = output
                .lines()
                .any(|line| line.starts_with("REEMU_RUN_OK\t12\t") && line.ends_with("\tok"));
            if !status.is_some_and(|status| status.success()) || !rendered || !state {
                return format!("FALHA: boot Elektronika BK ({ext}): {output}{detail}");
            }
        }
        "12 quadros em BIN e ZIP com firmware sintético e save state ok".into()
    }

    fn bbkemu_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::io::Write;

        let system = cores_dir.join("bbkemu-system");
        let model = system.join("bbkemu/a4980");
        std::fs::create_dir_all(&model).unwrap();
        let media = cores_dir.join("bbkemu-smoke");
        // Cabeçalho GAM com entrada em $5046, seguida de JMP $5046.
        let mut program = [0; 0x49];
        program[0x40..0x42].copy_from_slice(&0x5046u16.to_le_bytes());
        program[0x46..].copy_from_slice(&[0x4c, 0x46, 0x50]);
        std::fs::write(media.with_extension("gam"), program).unwrap();
        let run = |ext| {
            let content = media.with_extension(ext);
            run_host(
                host,
                core,
                &[
                    "--run".as_ref(),
                    cores_dir.as_os_str(),
                    "bbkemu_libretro".as_ref(),
                    content.as_os_str(),
                    "60".as_ref(),
                    system.as_os_str(),
                ],
                &system.join("run.txt"),
            )
        };
        let (status, output, detail) = run("gam");
        if status.and_then(|status| status.code()) != Some(2) || !output.contains("REEMU_RUN_ERR\t")
        {
            return format!("FALHA: BBKEmu sem firmware: {output}{detail}");
        }

        // Firmware sintético para exercitar o loader sem distribuir dumps.
        let blank_rom = vec![0; 2 * 1024 * 1024];
        for filename in ["8.BIN", "E.BIN"] {
            std::fs::write(model.join(filename), &blank_rom).unwrap();
        }
        let mut zip =
            zip::ZipWriter::new(std::fs::File::create(media.with_extension("zip")).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("auxiliar.gba", options).unwrap();
        zip.write_all(b"outra plataforma").unwrap();
        zip.start_file("teste.GAM", options).unwrap();
        zip.write_all(&program).unwrap();
        zip.finish().unwrap();

        for ext in ["gam", "zip"] {
            let (status, output, detail) = run(ext);
            let ran = output.lines().any(|line| {
                let fields: Vec<_> = line.split('\t').collect();
                matches!(fields.as_slice(), ["REEMU_RUN_OK", "60", "60", audio, "ok" | "diferente"]
                    if audio.parse::<usize>().is_ok_and(|samples| samples > 0))
            });
            if !status.is_some_and(|status| status.success()) || !ran {
                return format!("FALHA: boot BBKEmu ({ext}): {output}{detail}");
            }
        }
        "60 quadros em GAM e ZIP com firmware sintético e save state aceito".into()
    }

    fn gam4980_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::io::Write;

        let system = cores_dir.join("gam4980-system");
        let firmware = system.join("gam4980");
        std::fs::create_dir_all(&firmware).unwrap();
        // Programa próprio: pinta um pixel e repete em $5046.
        let mut game = [0; 0x4e];
        game[0x40..0x42].copy_from_slice(&0x5046u16.to_le_bytes());
        game[0x46..].copy_from_slice(&[0xa9, 0xff, 0x8d, 0x01, 0x04, 0x4c, 0x46, 0x50]);
        let gam = cores_dir.join("gam4980-smoke.gam");
        std::fs::write(&gam, game).unwrap();
        let run = |content: &Path| {
            run_host(
                host,
                core,
                &[
                    "--run".as_ref(),
                    cores_dir.as_os_str(),
                    "gam4980_libretro".as_ref(),
                    content.as_os_str(),
                    "60".as_ref(),
                    system.as_os_str(),
                ],
                &system.join("run.txt"),
            )
        };

        let (status, output, detail) = run(&gam);
        if status.and_then(|s| s.code()) != Some(2) || !output.contains("gam4980/8.BIN") {
            return format!("FALHA: GAM4980 sem firmware: {output}{detail}");
        }
        let mut boot = vec![0; 0x200000];
        std::fs::write(firmware.join("8.BIN"), &boot).unwrap();
        let (status, output, detail) = run(&gam);
        if status.and_then(|s| s.code()) != Some(2) || !output.contains("gam4980/E.BIN") {
            return format!("FALHA: GAM4980 sem ROM do sistema: {output}{detail}");
        }
        // No boot, seleciona o banco D do A4980, sinaliza a inicialização
        // em $022B e ocupa o restante dos ciclos no JMP $0361.
        let init = [
            0xa9, 0x0d, 0x85, 0x0c, 0xa9, 0xa8, 0x85, 0x0d, 0xa9, 0x0e, 0x85, 0x0e, 0xa9, 0xfe,
            0x8d, 0x2b, 0x02, 0x4c, 0x61, 0x03,
        ];
        boot[0x1fff50..0x1fff50 + init.len()].copy_from_slice(&init);
        std::fs::write(firmware.join("E.BIN"), boot).unwrap();

        let truncated = cores_dir.join("gam4980-truncado.gam");
        std::fs::write(&truncated, &game[..0x45]).unwrap();
        let (status, output, detail) = run(&truncated);
        if status.and_then(|s| s.code()) != Some(2) || !output.contains("cabeçalho completo") {
            return format!("FALHA: GAM4980 com cabeçalho truncado: {output}{detail}");
        }

        let zip_path = gam.with_extension("zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("auxiliar.gba", options).unwrap();
        zip.write_all(b"outra plataforma").unwrap();
        zip.start_file("teste.GAM", options).unwrap();
        zip.write_all(&game).unwrap();
        zip.finish().unwrap();

        for content in [&gam, &zip_path] {
            let (status, output, detail) = run(content);
            let ran = output.lines().any(|line| {
                let fields: Vec<_> = line.split('\t').collect();
                matches!(fields.as_slice(), ["REEMU_RUN_OK", "60", "60", audio, "ok"]
                    if audio.parse::<usize>().is_ok())
            });
            if !status.is_some_and(|s| s.success())
                || !ran
                || !output.lines().any(|line| line == "REEMU_RUN_SIZE\t159\t96")
            {
                return format!(
                    "FALHA: boot GAM4980 ({}): {output}{detail}",
                    content.display()
                );
            }
        }
        "60 quadros em GAM e ZIP com firmware sintético e save state ok".into()
    }

    fn b2_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::ffi::OsStr;
        use std::io::Write;

        let system = cores_dir.join("b2-system");
        std::fs::create_dir_all(&system).unwrap();
        let media = cores_dir.join("b2-smoke");
        let ssd = crate::smoke_roms::bbc_micro_disk(false);
        std::fs::write(media.with_extension("ssd"), &ssd).unwrap();
        std::fs::write(
            media.with_extension("dsd"),
            crate::smoke_roms::bbc_micro_disk(true),
        )
        .unwrap();
        // Programa BBC BASIC tokenizado (MODE 2, VDU 19,0,1,0,0,0).
        let mut named_disk = ssd;
        let program = b"\r\x00\x0a\x06\xeb2\r\x00\x14\x12\xef 19,0,1,0,0,0\r\xff";
        named_disk[8..16].copy_from_slice(b"DEMO   $");
        named_disk[256 + 6] = 3; // Desliga o !BOOT. O nome do arquivo seleciona DEMO.
        named_disk[256 + 12] = program.len() as u8;
        named_disk[512..512 + program.len()].copy_from_slice(program);
        let mut zip =
            zip::ZipWriter::new(std::fs::File::create(media.with_extension("zip")).unwrap());
        zip.start_file("Demo [DEMO].ssd", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&named_disk).unwrap();
        zip.finish().unwrap();

        for ext in ["ssd", "dsd", "zip"] {
            let content = media.with_extension(ext);
            let args = [
                OsStr::new("--run"),
                cores_dir.as_os_str(),
                OsStr::new("b2_libretro"),
                content.as_os_str(),
                OsStr::new("360"),
                system.as_os_str(),
            ];
            let (status, output, detail) = run_host(host, core, &args, &system.join("run.txt"));
            let rendered = output
                .lines()
                .any(|line| line == "REEMU_RUN_CENTER\t255\t0\t0");
            let audio = output.lines().any(|line| line == "REEMU_RUN_AUDIBLE\ttrue");
            if !status.is_some_and(|s| s.success()) || !rendered || !audio {
                return format!("FALHA: boot b2 ({ext}): {output}{detail}");
            }
        }
        "360 quadros em SSD, DSD e ZIP com áudio".into()
    }

    fn applewin_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::ffi::OsStr;
        use std::io::Write;

        let system = cores_dir.join("applewin-system");
        std::fs::create_dir_all(&system).unwrap();
        let disk = crate::smoke_roms::apple_ii_disk();
        let media = cores_dir.join("applewin-smoke");
        for ext in ["dsk", "do", "po"] {
            std::fs::write(media.with_extension(ext), &disk).unwrap();
        }
        std::fs::write(media.with_extension("m3u"), "applewin-smoke.dsk\n").unwrap();
        let mut zip =
            zip::ZipWriter::new(std::fs::File::create(media.with_extension("zip")).unwrap());
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("applewin-smoke.dsk", opts).unwrap();
        zip.write_all(&disk).unwrap();
        zip.finish().unwrap();

        for ext in ["dsk", "do", "po", "zip", "m3u"] {
            let content = media.with_extension(ext);
            let args = [
                OsStr::new("--run"),
                cores_dir.as_os_str(),
                OsStr::new("applewin_libretro"),
                content.as_os_str(),
                OsStr::new("360"),
                system.as_os_str(),
            ];
            let (status, output, detail) = run_host(host, core, &args, &system.join("run.txt"));
            let restored = output.lines().any(|line| {
                let fields: Vec<_> = line.split('\t').collect();
                matches!(
                    fields.as_slice(),
                    ["REEMU_RUN_OK", "360", _, _, "ok" | "diferente"]
                )
            });
            let video = output
                .lines()
                .any(|line| line == "REEMU_RUN_CENTER\t134\t22\t115");
            let audio = output.lines().any(|line| line == "REEMU_RUN_AUDIBLE\ttrue");
            if !status.is_some_and(|s| s.success()) || !restored || !video || !audio {
                return format!("FALHA: boot AppleWin ({ext}): {output}{detail}");
            }
        }
        "360 quadros em DSK, DO, PO, ZIP e M3U, áudio e save state aceito".into()
    }

    fn rust_dos_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::ffi::OsStr;
        use std::io::Write;

        let system = cores_dir.join("rust-dos-system");
        std::fs::create_dir_all(&system).expect("criar pasta de sistema de teste do Rust-DOS");
        let program = cores_dir.join("reemu-smoke.com");
        let archive = program.with_extension("zip");
        let dosz = program.with_extension("dosz");
        let bytes = crate::smoke_roms::DOS_COM;
        std::fs::write(&program, bytes).unwrap();
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        zip.start_file("reemu-smoke.com", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
        zip.finish().unwrap();
        std::fs::copy(&archive, &dosz).unwrap();

        for content in [&program, &archive, &dosz] {
            let args = [
                OsStr::new("--run"),
                cores_dir.as_os_str(),
                OsStr::new("rust_dos_libretro"),
                content.as_os_str(),
                OsStr::new("180"),
                system.as_os_str(),
            ];
            let (status, output, detail) = run_host(host, core, &args, &system.join("run.txt"));
            // O core aceita restaurar o estado, mas não garante igualdade byte a byte.
            let restored = output.lines().any(|line| {
                let fields: Vec<_> = line.split('\t').collect();
                matches!(
                    fields.as_slice(),
                    ["REEMU_RUN_OK", "180", "180", _, "ok" | "diferente"]
                )
            });
            let red_screen = output
                .lines()
                .any(|line| line == "REEMU_RUN_CENTER\t168\t0\t0");
            let audible = output.lines().any(|line| line == "REEMU_RUN_AUDIBLE\ttrue");
            if !status.is_some_and(|s| s.success()) || !restored || !red_screen || !audible {
                return format!(
                    "FALHA: boot Rust-DOS ({}): {output}{detail}",
                    content.display()
                );
            }
        }
        "180 quadros em COM, ZIP e DOSZ, áudio e save state aceito".into()
    }

    fn jaxe_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::ffi::OsStr;
        use std::io::Write;

        let system = cores_dir.join("jaxe-system");
        std::fs::create_dir_all(&system).expect("criar pasta de sistema de teste do JAXE");
        let rom = crate::smoke_roms::CHIP8_ROM;
        let archive = cores_dir.join("jaxe-smoke.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        zip.start_file("jaxe-smoke.xo8", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(rom).unwrap();
        zip.finish().unwrap();

        for ext in ["ch8", "sc8", "xo8", "hc8", "zip"] {
            let content = archive.with_extension(ext);
            if ext != "zip" {
                std::fs::write(&content, rom).expect("gravar ROM de teste do JAXE");
            }
            let args = [
                OsStr::new("--run"),
                cores_dir.as_os_str(),
                OsStr::new("jaxe_libretro"),
                content.as_os_str(),
                OsStr::new("180"),
                system.as_os_str(),
            ];
            let (status, output, detail) = run_host(host, core, &args, &system.join("run.txt"));
            let booted = output
                .lines()
                .any(|line| line == "REEMU_RUN_CENTER\t255\t255\t255")
                && output.lines().any(|line| line == "REEMU_RUN_AUDIBLE\ttrue");
            if !status.is_some_and(|s| s.success()) || !smoke_has_av_and_state(&output) || !booted {
                return format!("FALHA: boot JAXE ({ext}): {output}{detail}");
            }
        }
        "180 quadros com CH8, SC8, XO8, HC8 e ZIP, áudio e save state ok".into()
    }

    fn openmsx_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::ffi::OsStr;
        use std::io::Write;

        let media = cores_dir.join("openmsx-media");
        let system = media.join("system");
        std::fs::create_dir_all(&system).expect("criar pasta de sistema de teste do openMSX");
        let cart = media.join("smoke.mx2");
        let archive = media.join("smoke.zip");
        let image = crate::smoke_roms::msx_cartridge();
        std::fs::write(&cart, &image).expect("gravar cartucho MSX de teste");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        zip.start_file(
            "smoke.rom",
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        zip.write_all(&image).unwrap();
        zip.finish().unwrap();

        for content in [cart, archive] {
            let args = [
                OsStr::new("--run"),
                cores_dir.as_os_str(),
                OsStr::new("openmsx_libretro"),
                content.as_os_str(),
                OsStr::new("450"),
                system.as_os_str(),
            ];
            let (status, output, detail) = run_host(host, core, &args, &media.join("run.txt"));
            let ran = output.lines().any(|line| {
                let fields: Vec<_> = line.split('\t').collect();
                matches!(
                    fields.as_slice(),
                    ["REEMU_RUN_OK", "450", _, _, "ok" | "diferente"]
                )
            });
            let booted = output.contains("REEMU_RUN_CENTER\t39\t39\t255")
                && output.contains("REEMU_RUN_AUDIBLE\ttrue");
            if !status.is_some_and(|s| s.success()) || !ran || !booted {
                return format!(
                    "FALHA: boot openMSX ({}): {output}{detail}",
                    content.display()
                );
            }
        }
        "450 quadros com cartucho MSX2 avulso e em ZIP, áudio; save state restaura".into()
    }

    fn mesen_sgb_smoke(host: &Path, core: &Path, cores_dir: &Path, id: &str) -> String {
        use std::ffi::OsStr;

        let media = cores_dir.join(format!("{id}-sgb"));
        std::fs::create_dir_all(&media).expect("pasta de teste do Super Game Boy");
        let (cart, firmware) = crate::smoke_roms::sgb2_media();
        let rom_path = media.join("smoke.gb");
        let firmware_path = media.join("SGB2.sfc");
        std::fs::write(&rom_path, cart).unwrap();
        std::fs::write(&firmware_path, &firmware).unwrap();
        let args = [
            OsStr::new("--run"),
            cores_dir.as_os_str(),
            OsStr::new(id),
            rom_path.as_os_str(),
            OsStr::new("180"),
            media.as_os_str(),
        ];
        let (status, output, detail) = run_host(host, core, &args, &media.join("run.txt"));
        if !status.is_some_and(|s| s.success())
            || !smoke_has_av_and_state(&output)
            || !output
                .lines()
                .any(|line| line == "REEMU_RUN_SIZE\t256\t239")
            || !output
                .lines()
                .any(|line| line == "REEMU_RUN_CENTER\t255\t0\t0")
        {
            return format!("FALHA: Super Game Boy 2: {output}{detail}");
        }
        if std::fs::read(firmware_path).as_deref().ok() != Some(firmware.as_slice()) {
            return "FALHA: Super Game Boy 2 deixou o firmware de teste alterado".into();
        }
        "Super Game Boy 2 com imagem, áudio e save state".into()
    }

    fn mesen2_disk_smoke(host: &Path, core: &Path, cores_dir: &Path) -> String {
        use std::ffi::OsStr;

        let media = cores_dir.join("mesen2-media");
        let system = media.join("system");
        let empty = media.join("empty");
        std::fs::create_dir_all(&system).expect("pasta de firmware de teste");
        std::fs::create_dir_all(&empty).expect("pasta de sistema vazia");
        let fds = media.join("smoke.fds");
        let cue = media.join("smoke.cue");
        let (disk, firmware) = crate::smoke_roms::fds_media();
        std::fs::write(&fds, disk).unwrap();
        std::fs::write(system.join("disksys.rom"), firmware).unwrap();
        std::fs::write(
            &cue,
            b"FILE \"track.bin\" BINARY\n  TRACK 01 MODE1/2048\n    INDEX 01 00:00:00\n",
        )
        .unwrap();
        std::fs::write(media.join("track.bin"), vec![0; 128 * 2048]).unwrap();
        let syscard = crate::smoke_roms::RomKind::PcEngine.build().repeat(32);
        std::fs::write(system.join("syscard3.pce"), &syscard).unwrap();

        let run = |rom: &Path, system: &Path| {
            let args = [
                OsStr::new("--run"),
                cores_dir.as_os_str(),
                OsStr::new("mesen2_libretro"),
                rom.as_os_str(),
                OsStr::new("180"),
                system.as_os_str(),
            ];
            run_host(host, core, &args, &media.join("run.txt"))
        };
        let (status, output, detail) = run(&cue, &empty);
        if status.and_then(|s| s.code()) != Some(2) || !output.contains("REEMU_RUN_ERR\t") {
            return format!("FALHA: PC Engine CD sem firmware: {output}{detail}");
        }
        let (status, output, detail) = run(&fds, &empty);
        if status.and_then(|s| s.code()) != Some(2)
            || !output
                .lines()
                .any(|line| line.starts_with("REEMU_RUN_ERR\t") && line.contains("disksys.rom"))
        {
            return format!("FALHA: FDS sem firmware: {output}{detail}");
        }
        for (name, rom) in [("FDS", &fds), ("PC Engine CD", &cue)] {
            let (status, output, detail) = run(rom, &system);
            if !status.is_some_and(|s| s.success()) || !smoke_has_av_and_state(&output) {
                return format!("FALHA: {name}: {output}{detail}");
            }
            if name == "FDS"
                && !output
                    .lines()
                    .any(|line| line == "REEMU_RUN_CENTER\t100\t176\t255")
            {
                return format!("FALHA: FDS não desenhou a cor do firmware de teste: {output}");
            }
        }
        if std::fs::read(system.join("syscard3.pce")).as_deref().ok() != Some(syscard.as_slice())
            || system
                .join("[BIOS] Super CD-ROM System (Japan) (v3.0).pce")
                .exists()
        {
            return "FALHA: PC Engine CD deixou o firmware de teste alterado".into();
        }
        "FDS e PC Engine CD com imagem, áudio e save state".into()
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "baixa o catálogo inteiro — rode com --ignored"]
    async fn catalog_smoke() {
        use std::fmt::Write as _;

        let host = std::env::var_os("REEMU_CORE_HOST")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                // target/<perfil>/deps/<teste> → target/<perfil>/reemu-core-host
                let exe = std::env::current_exe().unwrap();
                let dir = exe.parent().unwrap().parent().unwrap();
                dir.join(format!("reemu-core-host{}", std::env::consts::EXE_SUFFIX))
            });
        assert!(
            host.is_file(),
            "{} não existe — rode `cargo build -p core-host-desktop` antes",
            host.display()
        );
        let only: Option<Vec<String>> = std::env::var("REEMU_SMOKE_ONLY")
            .ok()
            .map(|v| v.split(',').map(|s| s.trim().to_string()).collect());
        let cores_dir = std::env::temp_dir().join(format!("reemu-smoke-{}", std::process::id()));

        // (core, sistemas, resultado do probe, detalhe, jogo)
        let mut rows: Vec<(&str, &str, &str, String, String)> = Vec::new();
        // (core, situação na tabela do aviso de atualização)
        let mut updates: Vec<(&str, String)> = Vec::new();
        for c in CATALOG {
            if only
                .as_ref()
                .is_some_and(|o| !o.iter().any(|id| id == c.id))
                || !c.available_here()
            {
                continue;
            }
            let path = match download(&cores_dir, c.id).await {
                Ok(p) => p,
                Err(e) => {
                    rows.push((c.id, c.systems, "download", e.to_string(), "—".into()));
                    continue;
                }
            };
            let out_path = cores_dir.join(format!("{}.probe.txt", c.id));
            let probe_args = [
                "--probe".as_ref(),
                cores_dir.as_os_str(),
                std::ffi::OsStr::new(c.id),
            ];
            let (status, out, hang_info) = run_host(&host, &path, &probe_args, &out_path);
            let line = out.lines().find(|l| l.starts_with("REEMU_PROBE_"));
            let probe_version = line
                .filter(|l| l.starts_with("REEMU_PROBE_OK"))
                .and_then(|l| l.split('\t').nth(2))
                .map(str::to_owned);
            if let Some(version) = &probe_version {
                if let Some(state) = crate::updates::table_check(c.id, version).await {
                    updates.push((c.id, state));
                }
            }
            let row = match (status, line) {
                (None, _) => ("travou", format!("mais de 60 s no retro_init{hang_info}")),
                (Some(st), Some(l)) if st.success() && l.starts_with("REEMU_PROBE_OK") => {
                    let f: Vec<&str> = l.split('\t').collect();
                    (
                        "ok",
                        format!("{} {}", f.get(1).unwrap_or(&""), f.get(2).unwrap_or(&"")),
                    )
                }
                (Some(_), Some(l)) => (
                    "erro",
                    l.trim_start_matches("REEMU_PROBE_ERR\t").to_string(),
                ),
                (Some(st), None) => ("caiu", format!("{st}")),
            };
            let row = match known_broken(c.id) {
                Some(why) if row.0 != "ok" => ("conhecido", format!("{}: {why}", row.1)),
                _ => row,
            };
            // Fase 2: com o core aberto, carrega uma ROM gerada do sistema
            // (`smoke_roms`) e roda alguns quadros.
            let game = match (row.0, crate::smoke_roms::RomKind::for_systems(c.systems)) {
                ("ok", Some(kind)) => {
                    let rom = cores_dir.join(format!("smoke.{}", kind.extension()));
                    std::fs::write(&rom, kind.build()).expect("gravar a ROM de teste");
                    let out_path = cores_dir.join(format!("{}.run.txt", c.id));
                    let run_args = [
                        "--run".as_ref(),
                        cores_dir.as_os_str(),
                        std::ffi::OsStr::new(c.id),
                        rom.as_os_str(),
                        std::ffi::OsStr::new("180"),
                    ];
                    let (status, out, hang) = run_host(&host, &path, &run_args, &out_path);
                    let line = out.lines().find(|l| l.starts_with("REEMU_RUN_"));
                    match (status, line) {
                        (None, _) => format!("FALHA: travou{hang}"),
                        (Some(_), Some(l)) if l.starts_with("REEMU_RUN_OK") => {
                            let f: Vec<&str> = l.split('\t').collect();
                            let n = |i: usize| f.get(i).and_then(|v| v.parse::<u64>().ok());
                            match (n(1), n(2), n(3)) {
                                (Some(0), _, _) => "FALHA: nenhum quadro de vídeo".into(),
                                (Some(v), Some(cor), Some(a)) => format!(
                                    "{v} quadros{}{}{}",
                                    if cor > 0 {
                                        ", com imagem"
                                    } else {
                                        ", tela preta"
                                    },
                                    if a > 0 { ", áudio" } else { "" },
                                    // save state: salvar, rodar, restaurar e
                                    // salvar de novo (`reemu-core-host --run`)
                                    match f.get(4).map(|s| s.trim()) {
                                        Some("ok") => "; save state ok",
                                        Some("diferente") => {
                                            "; save state restaura (estado não idêntico)"
                                        }
                                        Some("recusou") => "; save state recusado",
                                        Some("sem") => "; sem save state",
                                        _ => "",
                                    }
                                ),
                                _ => format!("FALHA: saída estranha: {l}"),
                            }
                        }
                        (Some(_), Some(l)) => {
                            format!("FALHA: {}", l.trim_start_matches("REEMU_RUN_ERR\t"))
                        }
                        (Some(st), None) => format!("FALHA: caiu ({st})"),
                    }
                }
                ("ok", None) => "sem ROM de teste".into(),
                _ => "—".into(),
            };
            let game = if c.id == "mesen2_libretro" && row.0 == "ok" && !game.starts_with("FALHA") {
                let disks = mesen2_disk_smoke(&host, &path, &cores_dir);
                if disks.starts_with("FALHA") {
                    disks
                } else {
                    format!("{game}; {disks}")
                }
            } else {
                game
            };
            let game = if matches!(c.id, "mesen2_libretro" | "mesen-s_libretro")
                && row.0 == "ok"
                && !game.starts_with("FALHA")
            {
                let sgb = mesen_sgb_smoke(&host, &path, &cores_dir, c.id);
                if sgb.starts_with("FALHA") {
                    sgb
                } else {
                    format!("{game}; {sgb}")
                }
            } else {
                game
            };
            let game = if matches!(
                c.id,
                "hatari_libretro" | "hatari2014_libretro" | "hatarib_libretro"
            ) && row.0 == "ok"
            {
                hatari_smoke(&host, &path, &cores_dir, c.id)
            } else {
                game
            };
            let game = if c.id == "px68k_libretro" && row.0 == "ok" {
                px68k_smoke(&host, &path, &cores_dir)
            } else {
                game
            };
            let game = if c.id == "dirksimple_libretro" && row.0 == "ok" {
                dirksimple_smoke(&host, &path, &cores_dir)
            } else {
                game
            };
            let game = if c.id == "hypseushw_libretro" && row.0 == "ok" {
                hypseus_smoke(&host, &path, &cores_dir)
            } else {
                game
            };
            let game = if c.id == "openmsx_libretro" && row.0 == "ok" {
                openmsx_smoke(&host, &path, &cores_dir)
            } else {
                game
            };
            let game = if c.id == "jaxe_libretro" && row.0 == "ok" {
                jaxe_smoke(&host, &path, &cores_dir)
            } else {
                game
            };
            let game = if matches!(c.id, "ardens_libretro" | "arduous_libretro") && row.0 == "ok" {
                arduboy_smoke(&host, &path, &cores_dir, c.id)
            } else {
                game
            };
            let game = if c.id == "uzem_libretro" && row.0 == "ok" {
                uzem_smoke(&host, &path, &cores_dir)
            } else {
                game
            };
            let game = if c.id == "vaporspec_libretro" && row.0 == "ok" {
                vaporspec_smoke(&host, &path, &cores_dir)
            } else {
                game
            };
            let game = if c.id == "gametank_libretro" && row.0 == "ok" {
                gametank_smoke(&host, &path, &cores_dir)
            } else {
                game
            };
            let game = if c.id == "sameduck_libretro" && row.0 == "ok" {
                sameduck_smoke(&host, &path, &cores_dir)
            } else {
                game
            };
            let game = if c.id == "gw_libretro" && row.0 == "ok" {
                gw_smoke(&host, &path, &cores_dir)
            } else {
                game
            };
            let game = if c.id == "81_libretro" && row.0 == "ok" {
                eightyone_smoke(&host, &path, &cores_dir)
            } else {
                game
            };
            let game = if c.id == "amiarcadia_libretro" && row.0 == "ok" {
                amiarcadia_smoke(&host, &path, &cores_dir)
            } else {
                game
            };
            let game = match (c.id, row.0) {
                ("fbalpha2012_cps2_libretro", "ok") => {
                    arcade_zip_smoke(&host, &path, &cores_dir, c, "REEMU_CPS2_ROM")
                }
                ("fbalpha2012_cps3_libretro", "ok") => {
                    arcade_zip_smoke(&host, &path, &cores_dir, c, "REEMU_CPS3_ROM")
                }
                ("fbalpha2012_neogeo_libretro", "ok") => {
                    arcade_zip_smoke(&host, &path, &cores_dir, c, "REEMU_FBA_NEOGEO_ROM")
                }
                ("geolith_libretro", "ok") => geolith_smoke(&host, &path, &cores_dir),
                ("rust_dos_libretro", "ok") => rust_dos_smoke(&host, &path, &cores_dir),
                ("applewin_libretro", "ok") => applewin_smoke(&host, &path, &cores_dir),
                ("b2_libretro", "ok") => b2_smoke(&host, &path, &cores_dir),
                ("bbkemu_libretro", "ok") => bbkemu_smoke(&host, &path, &cores_dir),
                ("gam4980_libretro", "ok") => gam4980_smoke(&host, &path, &cores_dir),
                ("bk_libretro", "ok") => bk_smoke(&host, &path, &cores_dir),
                ("coolbaremu_libretro", "ok") => coolbaremu_smoke(&host, &path, &cores_dir),
                ("supermodel_libretro", "ok") => supermodel_smoke(&host, &path, &cores_dir),
                ("openlara_libretro", "ok") => openlara_smoke(&host, &path, &cores_dir),
                ("boom3_libretro", "ok") => boom3_smoke(&host, &path, &cores_dir),
                ("3dengine_libretro", "ok") => engine3d_smoke(&host, &path, &cores_dir),
                ("nuance_libretro", "ok") => nuance_smoke(&host, &path, &cores_dir),
                ("eduke32_libretro", "ok") => eduke32_smoke(&host, &path, &cores_dir),
                ("uzdoom_libretro", "ok") => uzdoom_smoke(&host, &path, &cores_dir),
                ("vircon32_libretro", "ok") => vircon32_smoke(&host, &path, &cores_dir),
                ("doukutsu_rs_libretro", "ok") => doukutsu_rs_smoke(&host, &path, &cores_dir),
                ("thepowdertoy_libretro", "ok") => powdertoy_smoke(&host, &path, &cores_dir),
                ("azahar_libretro", "ok") => n3ds_smoke(
                    &host,
                    &path,
                    &cores_dir,
                    ("azahar_libretro", "Azahar", "4.3"),
                    ("formato", "criptografada"),
                ),
                ("citra_libretro", "ok") => n3ds_smoke(
                    &host,
                    &path,
                    &cores_dir,
                    ("citra_libretro", "Citra", "3.3"),
                    ("não é um jogo de 3DS", "criptografada"),
                ),
                ("citra2018_libretro", "ok") => n3ds_smoke(
                    &host,
                    &path,
                    &cores_dir,
                    ("citra2018_libretro", "Citra 2018", "3.3"),
                    ("não é um jogo de 3DS", "criptografada"),
                ),
                ("parallel_dc_libretro", "ok") => parallel_dc_smoke(&host, &path, &cores_dir),
                ("play_libretro", "ok") => play_smoke(&host, &path, &cores_dir),
                ("pcee2_libretro", "ok") => pcee2_smoke(&host, &path, &cores_dir),
                ("cemu_libretro", "ok") => cemu_smoke(&host, &path, &cores_dir),
                ("rpcs3_libretro", "ok") => rpcs3_smoke(&host, &path, &cores_dir),
                ("vita3k_libretro", "ok") => vita3k_smoke(&host, &path, &cores_dir),
                ("xemu_libretro", "ok") => xemu_smoke(&host, &path, &cores_dir),
                ("xenia_edge_libretro", "ok") => xenia_edge_smoke(&host, &path, &cores_dir),
                ("panda3ds_libretro", "ok") => n3ds_smoke(
                    &host,
                    &path,
                    &cores_dir,
                    ("panda3ds_libretro", "Panda3DS", "4.1"),
                    ("não é um jogo de 3DS", "criptografada"),
                ),
                (
                    "vice_xvic_libretro"
                    | "vice_xplus4_libretro"
                    | "vice_xpet_libretro"
                    | "vice_xcbm2_libretro"
                    | "vice_xcbm5x0_libretro",
                    "ok",
                ) => vice_smoke(&host, &path, &cores_dir, c.id),
                ("np2kai_libretro" | "nekop2_libretro" | "x1_libretro", "ok") => {
                    japanese_disk_smoke(&host, &path, &cores_dir, c.id)
                }
                ("quasi88_libretro", "ok") => quasi88_smoke(&host, &path, &cores_dir),
                ("geartowns_libretro", "ok") => geartowns_smoke(&host, &path, &cores_dir),
                ("minivmac_libretro", "ok") => minivmac_smoke(&host, &path, &cores_dir),
                ("theodore_libretro", "ok") => theodore_smoke(&host, &path, &cores_dir),
                ("virtualxt_libretro", "ok") => virtualxt_smoke(&host, &path, &cores_dir),
                ("x16emu_libretro", "ok") => {
                    let rom = x16_rom(&cores_dir).await;
                    x16emu_smoke(&host, &path, &cores_dir, rom)
                }
                ("galaksija_libretro", "ok") => galaksija_smoke(&host, &path, &cores_dir),
                ("m2000_libretro", "ok") => m2000_smoke(&host, &path, &cores_dir),
                ("freechaf_libretro", "ok") => freechaf_smoke(&host, &path, &cores_dir),
                ("emuscv_libretro", "ok") => emuscv_smoke(&host, &path, &cores_dir),
                ("pd777_libretro", "ok") => pd777_smoke(&host, &path, &cores_dir),
                ("hyperscanemu_libretro", "ok") => hyperscanemu_smoke(&host, &path, &cores_dir),
                ("playdiaemu_libretro", "ok") => playdiaemu_smoke(&host, &path, &cores_dir),
                ("flashem_libretro", "ok") => flashem_smoke(&host, &path, &cores_dir),
                ("retro8_libretro", "ok") => retro8_smoke(&host, &path, &cores_dir),
                ("tamalibretro_libretro", "ok") => tamalibretro_smoke(&host, &path, &cores_dir),
                ("mojozork_libretro", "ok") => mojozork_smoke(&host, &path, &cores_dir),
                ("mu_libretro", "ok") => mu_smoke(&host, &path, &cores_dir),
                ("numero_libretro", "ok") => numero_smoke(&host, &path, &cores_dir),
                ("pokket_libretro", "ok") => pokket_smoke(&host, &path, &cores_dir),
                ("dingooemu_libretro", "ok") => {
                    let invalid = cores_dir.join("dingoo-invalido.app");
                    std::fs::write(&invalid, [0; 4096]).unwrap();
                    refuses_invalid_then_user_content(
                        &host,
                        &path,
                        &cores_dir,
                        c.id,
                        &invalid,
                        "REEMU_DINGOO_GAME",
                    )
                }
                ("piece_libretro", "ok") => {
                    let invalid = cores_dir.join("piece-invalido.pfi");
                    std::fs::write(&invalid, [0; 4096]).unwrap();
                    refuses_invalid_then_user_content(
                        &host,
                        &path,
                        &cores_dir,
                        c.id,
                        &invalid,
                        "REEMU_PIECE_PFI",
                    )
                }
                ("spmp8000emu_libretro", "ok") => {
                    let invalid = cores_dir.join("spmp8000-invalido.bin");
                    std::fs::write(&invalid, [0; 4096]).unwrap();
                    refuses_invalid_then_user_content(
                        &host,
                        &path,
                        &cores_dir,
                        c.id,
                        &invalid,
                        "REEMU_SPMP8000_GAME",
                    )
                }
                ("native32emu_libretro", "ok") => {
                    let invalid = cores_dir.join("native32-invalido.smf");
                    std::fs::write(&invalid, [0; 4096]).unwrap();
                    refuses_invalid_then_user_content(
                        &host,
                        &path,
                        &cores_dir,
                        c.id,
                        &invalid,
                        "REEMU_NATIVE32_GAME",
                    )
                }
                ("squirreljme_libretro", "ok") => {
                    let invalid = cores_dir.join("j2me-invalido.jar");
                    std::fs::write(&invalid, [0; 4096]).unwrap();
                    refuses_invalid_then_user_content(
                        &host,
                        &path,
                        &cores_dir,
                        c.id,
                        &invalid,
                        "REEMU_J2ME_JAR",
                    )
                }
                _ => game,
            };
            let game = match known_broken(c.id) {
                Some(why) if game.starts_with("FALHA") => format!("conhecido: {why}"),
                _ => game,
            };
            rows.push((c.id, c.systems, row.0, row.1, game));
            // libera o disco (o MAME sozinho tem centenas de MB)
            let _ = std::fs::remove_file(&path);
        }
        let _ = std::fs::remove_dir_all(&cores_dir);

        let game_failed = |g: &str| g.starts_with("FALHA");
        let failed = rows
            .iter()
            .filter(|r| (r.2 != "ok" && r.2 != "conhecido") || game_failed(&r.4))
            .count();
        let ok = rows.iter().filter(|r| r.2 == "ok").count();
        let games = rows.iter().filter(|r| r.4.contains("quadros")).count();
        let states = rows
            .iter()
            .filter(|r| r.4.contains("save state ok") || r.4.contains("save state restaura"))
            .count();
        let mut md = format!(
            "## Fumaça do catálogo ({})\n\n{} de {} cores abriram; {} rodaram a ROM de teste; {} salvaram e restauraram o estado.\n\n| core | sistemas | resultado | detalhe | jogo |\n|---|---|---|---|---|\n",
            buildbot_os(),
            ok,
            rows.len(),
            games,
            states
        );
        // falhas primeiro
        rows.sort_by_key(|r| (r.2 == "ok" && !game_failed(&r.4), r.2 == "conhecido", r.0));
        for (id, sys, res, det, game) in &rows {
            let _ = writeln!(
                md,
                "| `{id}` | {sys} | {res} | {} | {} |",
                det.replace('|', "/"),
                game.replace('|', "/")
            );
        }
        let _ = writeln!(
            md,
            "\n## Aviso de atualização\n\n| core | situação |\n|---|---|"
        );
        updates.sort_by_key(|u| (!u.1.starts_with("FALHA"), u.0));
        for (id, state) in &updates {
            let _ = writeln!(md, "| `{id}` | {} |", state.replace('|', "/"));
        }
        let table_failed = updates.iter().filter(|u| u.1.starts_with("FALHA")).count();
        println!("{md}");
        if let Some(p) = std::env::var_os("GITHUB_STEP_SUMMARY") {
            let _ = std::fs::write(p, &md);
        }
        assert_eq!(
            failed, 0,
            "{failed} core(s) não abriram ou não rodaram a ROM de teste — ver a tabela acima"
        );
        assert_eq!(
            table_failed, 0,
            "{table_failed} core(s) com problema na tabela do aviso de atualização — ver acima"
        );
    }
}
