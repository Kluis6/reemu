//! `DesktopCoreLoader`: implementa `domain::core_loader::CoreLoader` via
//! `libloading`. Caminho software-only completo; cores que exigem HW render GL
//! negociam um contexto EGL offscreen (`setup_gl_context`); HW render Vulkan
//! monta um `VkContext`/`VkFrameBridge` (`setup_vk_context`, etapa 12).

use crate::core::DesktopCore;
use crate::ffi_state::{self, HwRenderRequest};
use crate::raw::RawCore;
use crate::sys;
use crate::vk_context::{VkConfig, VkContext};
use crate::vk_frame::VkFrameBridge;
use crate::vk_sys;
use async_trait::async_trait;
use domain::core_loader::{
    CoreId, CoreLoadError, CoreLoader, CoreRenderRequirements, InstalledCoreRepository, LoadedCore,
    RenderBackend, SystemAvInfo, SystemGeometry, SystemTiming,
};
use std::collections::HashMap;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub struct DesktopCoreLoader {
    cores_dir: PathBuf,
    system_dir: PathBuf,
    save_dir: PathBuf,
    installed: Option<Arc<dyn InstalledCoreRepository>>,
    /// Cache em memória dos requisitos já descobertos nesta sessão.
    known: Mutex<HashMap<String, CoreRenderRequirements>>,
    /// `Some` = um core de HW render Vulkan (etapa 12) deve ADOTAR este
    /// `VkDevice` (o do compositor wgpu) em vez de criar um novo — é o que
    /// torna o frame zero-cópia. Só faz sentido quando o loader roda no mesmo
    /// processo do compositor (não no `reemu-core-host`).
    vk_shared_device: Option<domain::core_loader::VulkanSharedDevice>,
    /// `Some` = fábrica pra cores Vulkan que EXIGEM criar o device eles mesmos
    /// (Beetle PSX HW). Chamada durante o load quando o core registra um
    /// `create_device` na negociação — ver `docs/ai-context/12` §Beetle.
    vk_negotiator: Option<domain::core_loader::VulkanDeviceNegotiator>,
    /// `true` (só no probe do `emu-session`) = aborta o load na hora se o core
    /// não for Vulkan, SEM montar contexto GL no processo do compositor.
    vulkan_only: bool,
    /// `true` (só no `reemu-core-host`, C3) = o core Vulkan roda NESTE
    /// processo, sem compositor: `GET_PREFERRED_HW_RENDER` responde Vulkan,
    /// o device é nosso (ou do `create_device` do core) e o quadro sai pelo
    /// `vk_present::VkReadback`.
    vulkan_in_child: bool,
}

impl DesktopCoreLoader {
    pub fn new(
        cores_dir: impl Into<PathBuf>,
        system_dir: impl Into<PathBuf>,
        save_dir: impl Into<PathBuf>,
    ) -> Self {
        Self {
            cores_dir: cores_dir.into(),
            system_dir: system_dir.into(),
            save_dir: save_dir.into(),
            installed: None,
            known: Mutex::new(HashMap::new()),
            vk_shared_device: None,
            vk_negotiator: None,
            vulkan_only: false,
            vulkan_in_child: false,
        }
    }

    /// Core Vulkan no processo filho (C3) — ver `vulkan_in_child`.
    pub fn vulkan_in_child(mut self) -> Self {
        self.vulkan_in_child = true;
        self
    }

    /// Faz os cores de HW render Vulkan adotarem o `VkDevice` do compositor
    /// (`FrameProcessor::vulkan_shared_device()`) — zero-cópia. Ver
    /// `docs/ai-context/12-vulkan-hw-render-fase2.md` (fase B).
    pub fn with_vulkan_shared_device(
        mut self,
        shared: domain::core_loader::VulkanSharedDevice,
    ) -> Self {
        self.vk_shared_device = Some(shared);
        self
    }

    /// Fábrica pra cores Vulkan "donos do device" (Beetle PSX HW). Ver
    /// `docs/ai-context/12-vulkan-hw-render-fase2.md` §Beetle (D2/D3).
    pub fn with_vulkan_negotiator(
        mut self,
        negotiator: domain::core_loader::VulkanDeviceNegotiator,
    ) -> Self {
        self.vk_negotiator = Some(negotiator);
        self
    }

    /// Probe do `emu-session`: aborta o load se o core não for Vulkan, sem
    /// montar contexto GL. Ver `LocalCore::load`.
    pub fn vulkan_only(mut self) -> Self {
        self.vulkan_only = true;
        self
    }

    /// Liga o repositório de `installed_cores` (etapa 01) — os requisitos de
    /// render detectados no primeiro load são persistidos ali.
    pub fn with_installed_repo(mut self, repo: Arc<dyn InstalledCoreRepository>) -> Self {
        self.installed = Some(repo);
        self
    }

    fn resolve_path(&self, core_id: &CoreId) -> Result<PathBuf, CoreLoadError> {
        resolve_core_file(&self.cores_dir, &core_id.0)
            .ok_or_else(|| CoreLoadError::NotFound(core_id.0.clone()))
    }
}

/// `<pasta>/<id>` ou `<pasta>/<id>.<so|dll|dylib>` — ou o próprio id, se
/// ele já for um caminho.
pub(crate) fn resolve_core_file(cores_dir: &Path, core_id: &str) -> Option<PathBuf> {
    let raw = Path::new(core_id);
    let candidates = if raw.is_absolute() || raw.components().count() > 1 {
        vec![raw.to_path_buf()]
    } else {
        vec![
            cores_dir.join(core_id),
            cores_dir.join(format!("{core_id}{}", dylib_suffix())),
        ]
    };
    candidates.into_iter().find(|p| p.is_file())
}

/// Portas de controle que o ReEmu alimenta (RetroPad 0..3).
const MAX_PORTS: u32 = 4;

/// Maior ROM que o TamaLIBretro aceita: o buffer `rom[12288 / 2]` de
/// palavras de 12 bits, dois bytes por palavra no arquivo.
const TAMAGOTCHI_ROM_BYTES: u64 = 12288;

fn dylib_suffix() -> &'static str {
    if cfg!(target_os = "windows") {
        ".dll"
    } else if cfg!(target_os = "macos") {
        ".dylib"
    } else {
        ".so"
    }
}

fn map_backend(req: &HwRenderRequest) -> Result<CoreRenderRequirements, CoreLoadError> {
    let (backend, profile) = match req.context_type {
        sys::RETRO_HW_CONTEXT_NONE => (RenderBackend::Software, None),
        sys::RETRO_HW_CONTEXT_OPENGL => (RenderBackend::OpenGl, Some("compat".to_string())),
        sys::RETRO_HW_CONTEXT_OPENGL_CORE => (RenderBackend::OpenGl, Some("core".to_string())),
        sys::RETRO_HW_CONTEXT_OPENGLES2
        | sys::RETRO_HW_CONTEXT_OPENGLES3
        | sys::RETRO_HW_CONTEXT_OPENGLES_VERSION => (RenderBackend::OpenGl, Some("es".to_string())),
        sys::RETRO_HW_CONTEXT_VULKAN => (RenderBackend::Vulkan, None),
        // Só chega aqui se o `SET_HW_RENDER` aceitou (`d3d11_accepted`).
        sys::RETRO_HW_CONTEXT_D3D11 => (RenderBackend::Direct3D11, None),
        // Idem (`d3d12_accepted`).
        sys::RETRO_HW_CONTEXT_D3D12 => (RenderBackend::Direct3D12, None),
        other => {
            return Err(CoreLoadError::IncompatiblePlatform(format!(
                "retro_hw_context_type {other} não suportado no desktop"
            )))
        }
    };
    let gl_version_min = if matches!(backend, RenderBackend::OpenGl)
        && (req.version_major, req.version_minor) != (0, 0)
    {
        Some(format!("{}.{}", req.version_major, req.version_minor))
    } else {
        None
    };
    Ok(CoreRenderRequirements {
        render_backend: backend,
        gl_version_min,
        gl_profile: profile,
        needs_depth_stencil: req.depth || req.stencil,
    })
}

fn software_requirements() -> CoreRenderRequirements {
    CoreRenderRequirements {
        render_backend: RenderBackend::Software,
        gl_version_min: None,
        gl_profile: None,
        needs_depth_stencil: false,
    }
}

/// O que o core diz de si no `retro_get_system_info` — resultado de
/// [`DesktopCoreLoader::probe_core`].
#[derive(Debug, Clone)]
pub struct CoreProbe {
    pub library_name: String,
    pub library_version: String,
    /// Extensões aceitas, separadas por `|` (como o libretro manda).
    pub valid_extensions: String,
    pub need_fullpath: bool,
}

/// Inicializa o core na MESMA ordem do RetroArch (`runloop.c`,
/// `runloop_event_init_core` + `core_init_libretro_cbs`):
/// `retro_get_system_info` → `retro_set_environment` → `retro_init` → os
/// demais `retro_set_*`. O libretro.h só exige environment antes do init e
/// os callbacks antes do primeiro `retro_run`, mas os cores seguem o
/// RetroArch na prática: os feitos com `rust-libretro` (RustyNES) só criam
/// a instância no `get_system_info` e entram em pânico no
/// `set_environment` sem ela; o Mesen cai num `set_video_refresh` chamado
/// antes do `retro_init`. (Achados pelo teste de fumaça do catálogo.)
///
/// # Safety
/// `raw` precisa ser um core recém-aberto, com o `ffi_state` adquirido.
unsafe fn init_in_retroarch_order(raw: &RawCore) {
    let mut info: sys::retro_system_info = std::mem::zeroed();
    (raw.get_system_info)(&mut info);
    (raw.set_environment)(ffi_state::environment_cb);
    (raw.init)();
    (raw.set_video_refresh)(ffi_state::video_refresh_cb);
    (raw.set_audio_sample)(ffi_state::audio_sample_cb);
    (raw.set_audio_sample_batch)(ffi_state::audio_sample_batch_cb);
    (raw.set_input_poll)(ffi_state::input_poll_cb);
    (raw.set_input_state)(ffi_state::input_state_cb);
}

fn c_str(p: *const std::os::raw::c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: string C do core, válida enquanto ele está aberto.
    unsafe { std::ffi::CStr::from_ptr(p) }
        .to_string_lossy()
        .into_owned()
}

impl DesktopCoreLoader {
    fn acquire_core(&self, core_id: &CoreId) -> Result<ffi_state::CoreGuard, CoreLoadError> {
        // O Uzem monta a pasta de recursos como cartão SD dentro do jogo.
        let assets = if core_id.0 == "uzem_libretro" {
            let path = self.system_dir.join("uzem");
            std::fs::create_dir_all(&path).map_err(|err| {
                CoreLoadError::LoadFailed(format!(
                    "Não foi possível preparar o cartão SD do Uzem: {err}"
                ))
            })?;
            path
        } else {
            self.save_dir.clone()
        };
        ffi_state::acquire(&self.system_dir, &self.save_dir, &assets)
    }

    /// Abre o core SEM jogo: confere a versão da API, entrega os callbacks,
    /// roda `retro_init` e lê `retro_get_system_info`. Não chama
    /// `retro_deinit` (ver abaixo) — use num processo que vai sair. É o teste de fumaça do catálogo — pega core que não
    /// abre na plataforma ou que cai no `retro_init` (o VBA-M caía por falta
    /// de `GET_LOG_INTERFACE`). Um core que cai derruba o processo: rode
    /// isto num processo separado (`reemu-core-host --probe`).
    pub fn probe_core(&self, core_id: &CoreId) -> Result<CoreProbe, CoreLoadError> {
        self.probe(core_id, false)
    }

    /// Mantém a DLL carregada até o fim do processo de sondagem descartável.
    /// Deve ser seguida de encerramento imediato, sem descarregar as DLLs.
    #[cfg(windows)]
    pub fn probe_core_until_exit(&self, core_id: &CoreId) -> Result<CoreProbe, CoreLoadError> {
        self.probe(core_id, true)
    }

    fn probe(&self, core_id: &CoreId, keep_loaded: bool) -> Result<CoreProbe, CoreLoadError> {
        let path = self.resolve_path(core_id)?;
        let _guard = self.acquire_core(core_id)?;
        let raw = RawCore::open(&path)?;

        let api = unsafe { (raw.api_version)() };
        if api != sys::RETRO_API_VERSION {
            return Err(CoreLoadError::LoadFailed(format!(
                "RETRO_API_VERSION {api} != {} suportado",
                sys::RETRO_API_VERSION
            )));
        }
        let probe = unsafe {
            init_in_retroarch_order(&raw);
            let mut info: sys::retro_system_info = std::mem::zeroed();
            (raw.get_system_info)(&mut info);
            CoreProbe {
                library_name: c_str(info.library_name),
                library_version: c_str(info.library_version),
                valid_extensions: c_str(info.valid_extensions),
                need_fullpath: info.need_fullpath,
            }
        };
        // O VBA-M cai em retro_deinit sem jogo. O MesenCE sobe threads em
        // retro_init e fica bloqueado ao descarregar a DLL sem retro_deinit.
        if keep_loaded {
            std::mem::forget(raw);
        }
        Ok(probe)
    }

    /// Como `CoreLoader::load`, mas devolve o tipo concreto (dá acesso a
    /// `drain_audio`, `serialize_state`, ...) e persiste os requisitos de
    /// render no `InstalledCoreRepository`, se ligado.
    pub async fn load_core(
        &self,
        core_id: &CoreId,
        rom_path: &str,
    ) -> Result<DesktopCore, CoreLoadError> {
        let result = self.open_core(core_id, rom_path);
        // Persiste o que foi detectado — mesmo no caminho de rejeição de HW
        // core, o catálogo precisa saber (`known_render_requirements` guarda).
        if let (Some(repo), Some(reqs)) = (&self.installed, self.known_render_requirements(core_id))
        {
            if let Err(e) = repo.set_render_requirements(&core_id.0, &reqs).await {
                log::warn!("não persistiu render requirements de {}: {e}", core_id.0);
            }
        }
        result
    }

    /// Versão 100% síncrona (sem persistência no repo) — pra rodar de dentro
    /// da thread dedicada de emulação, que não tem executor async. Os
    /// requisitos detectados ficam em `known_render_requirements`.
    pub fn open_core(
        &self,
        core_id: &CoreId,
        rom_path: &str,
    ) -> Result<DesktopCore, CoreLoadError> {
        let path = self.resolve_path(core_id)?;

        // A ROM sumiu do lugar (mídia removível remontada com outro sufixo,
        // arquivo movido, ...). Sem isto o core só devolve
        // `retro_load_game falhou`, que não diz nada.
        if !Path::new(rom_path).exists() {
            return Err(CoreLoadError::RomNotFound(rom_path.to_string()));
        }
        if core_id.0 == "dirksimple_libretro" {
            validate_dirksimple_content(Path::new(rom_path), &self.system_dir)?;
        }
        if core_id.0 == "openlara_libretro" {
            validate_openlara_level(Path::new(rom_path))?;
        }
        if core_id.0 == "boom3_libretro" {
            validate_boom3_content(Path::new(rom_path))?;
        }
        if core_id.0 == "eduke32_libretro" {
            validate_eduke32_content(Path::new(rom_path))?;
        }
        if core_id.0 == "uzdoom_libretro" {
            validate_uzdoom_content(Path::new(rom_path))?;
        }
        if core_id.0 == "vircon32_libretro" {
            validate_vircon32_cartridge(Path::new(rom_path))?;
        }
        if core_id.0 == "doukutsu_rs_libretro" {
            validate_doukutsu_rs_content(Path::new(rom_path))?;
        }
        if core_id.0 == "thepowdertoy_libretro" {
            validate_powdertoy_save(Path::new(rom_path))?;
        }
        if core_id.0 == "omicron_libretro" {
            validate_omicron_setup(&self.system_dir, std::env::var_os("JAVA_HOME"))?;
        }
        // Sem o firmware, retro_init do GAM4980 retorna com o emulador
        // incompleto e o core pode cair ao abrir o jogo.
        if core_id.0 == "gam4980_libretro" {
            for firmware in ["8.BIN", "E.BIN"] {
                let path = self.system_dir.join("gam4980").join(firmware);
                let valid = std::fs::File::open(&path)
                    .and_then(|file| file.metadata())
                    .is_ok_and(|metadata| metadata.is_file() && metadata.len() == 0x200000);
                if !valid {
                    return Err(CoreLoadError::LoadFailed(format!(
                        "O GAM4980 precisa de gam4980/{firmware} de 2 MiB. Importe o arquivo em Configurações → BIOS."
                    )));
                }
            }
        }
        // O Numero abre sem ROM da calculadora e só mostra um aviso, mas o
        // `retro_serialize` e o `retro_deinit` dele derrubam o processo
        // nesse estado (build c0b07a3), por isso a recusa vem antes de
        // carregar a DLL. Ele procura as três nessa ordem (`retro_reset` em
        // `libretronew.cpp`).
        if core_id.0 == "numero_libretro"
            && !["ti83se.rom", "ti83plus.rom", "ti83.rom"]
                .iter()
                .any(|name| self.system_dir.join(name).is_file())
        {
            return Err(CoreLoadError::LoadFailed(
                "O Numero precisa de ti83se.rom, ti83plus.rom ou ti83.rom. Importe a ROM em Configurações → BIOS.".into(),
            ));
        }
        if core_id.0 == "openmsx_libretro"
            && Path::new(rom_path)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("7z"))
        {
            return Err(CoreLoadError::LoadFailed(
                "Extraia a mídia do arquivo 7z antes de abrir no openMSX.".into(),
            ));
        }
        if core_id.0 == "px68k_libretro" {
            if Path::new(rom_path)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("7z"))
            {
                return Err(CoreLoadError::LoadFailed(
                    "O PX68k lê disquetes avulsos, ZIP e listas M3U. Extraia o 7z ou empacote os discos em ZIP.".into(),
                ));
            }
            let keropi = self.system_dir.join("keropi");
            for (names, size, description) in [
                (
                    domain::bios::X68000_IPL_NAMES,
                    domain::bios::X68000_IPL_SIZE,
                    "IPL (iplrom.dat ou revisão alternativa)",
                ),
                (
                    domain::bios::X68000_FONT_NAMES,
                    domain::bios::X68000_FONT_SIZE,
                    "ROM de fontes (cgrom.dat)",
                ),
            ] {
                let firmware = names
                    .iter()
                    .find_map(|name| std::fs::File::open(keropi.join(name)).ok());
                if !firmware
                    .and_then(|file| file.metadata().ok())
                    .is_some_and(|metadata| metadata.is_file() && metadata.len() == size)
                {
                    return Err(CoreLoadError::LoadFailed(format!(
                        "O PX68k precisa de {description} com {size} bytes. Importe o arquivo em Configurações → BIOS, na seção Sharp X68000."
                    )));
                }
            }
        }
        if core_id.0 == "hatarib_libretro"
            && Path::new(rom_path)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("7z"))
        {
            return Err(CoreLoadError::LoadFailed(
                "O hatariB abre disquetes em ZIP, .st ou .msa. Para jogar este arquivo 7z, selecione Hatari ou Hatari 2014.".into(),
            ));
        }

        // O guard inicializa o estado global e garante um-core-por-processo.
        let guard = self.acquire_core(core_id)?;
        #[cfg(windows)]
        crate::d3d11_context::cap_feature_level_11_0(
            // O id pode vir como caminho da DLL (testes, `--run`).
            Path::new(&core_id.0)
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.starts_with("pcsx2")),
        );
        if self.vulkan_only || self.vulkan_in_child {
            // Rota in-process (etapa 12) ou Vulkan no filho (C3): só Vulkan serve aqui, então é o que
            // `GET_PREFERRED_HW_RENDER` responde — o flycast escolhe o
            // renderizador por essa resposta (libretro.cpp: `preferred ==
            // RETRO_HW_CONTEXT_VULKAN` → `set_vulkan_hw_render()`).
            if let Some(st) = ffi_state::lock().as_mut() {
                st.prefer_vulkan = true;
                // A v2 da negociação só existe no filho (`from_core_negotiation`).
                st.vk_negotiation_v2 = self.vulkan_in_child;
            }
        }
        let raw = RawCore::open(&path)?;

        let api = unsafe { (raw.api_version)() };
        if api != sys::RETRO_API_VERSION {
            return Err(CoreLoadError::LoadFailed(format!(
                "RETRO_API_VERSION {api} != {} suportado",
                sys::RETRO_API_VERSION
            )));
        }

        unsafe { init_in_retroarch_order(&raw) };

        let applewin = core_id.0 == "applewin_libretro";
        let disk_exts = archive_disk_exts(&core_id.0);

        // Info do core (need_fullpath decide se carregamos a ROM em memória).
        // `info` tem ponteiros crus — não deve cruzar um `.await`.
        //
        // `keep_archive`: o core quer o .zip/.7z INTEIRO — pede
        // `block_extract` ou lista a própria extensão do arquivo entre as que
        // aceita (mesma regra do RetroArch). É o caso do DOSBox Pure (o jogo
        // de DOS é o zip todo; extrair um `.bin` de dentro dele quebraria) e
        // dos cores de arcade (o set inteiro é a unidade).
        let (need_fullpath, keep_archive) = {
            let mut info: sys::retro_system_info = unsafe { std::mem::zeroed() };
            unsafe { (raw.get_system_info)(&mut info) };
            let ext = Path::new(rom_path)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let accepts_archive = !info.valid_extensions.is_null() && {
                // SAFETY: string C estática do core, válida enquanto ele estiver aberto.
                let exts = unsafe { std::ffi::CStr::from_ptr(info.valid_extensions) };
                exts.to_string_lossy()
                    .split('|')
                    .any(|e| e.eq_ignore_ascii_case(&ext))
            };
            // O Hatari 2014 anuncia ZIP, mas o build 1.8 abriu o TOS sem
            // executar o setor de boot do disquete. O caminho extraído funcionou.
            // X1 e nekop2 anunciam ZIP, mas abrem a primeira entrada do arquivo
            // mesmo quando ela não é um disco. O Mini vMac b36 anuncia ZIP e
            // não abre o disco de dentro. O ReEmu extrai a mídia (`disk_exts`).
            let keep_archive =
                accepts_archive && core_id.0 != "hatari2014_libretro" && disk_exts.is_none();
            // O AppleWin abre ZIP, mas seu block_extract também acaba
            // preservando 7z. O ReEmu extrai o disquete nesses arquivos.
            let extract_applewin_7z = applewin && ext == "7z";
            // O VirtualXT 3.1.0 pede `block_extract`, mas não abre ZIP: recebe
            // o arquivo inteiro e liga o FreeDOS padrão. Com `disk_exts`, o
            // ReEmu extrai o disco mesmo assim. O FlashEm 0.7 também pede e
            // também não abre ZIP ("Extract ZIP archives before loading
            // content", README do core): o ReEmu extrai o CUE e as trilhas.
            let block_extract =
                info.block_extract && disk_exts.is_none() && core_id.0 != "flashem_libretro";
            (
                info.need_fullpath,
                (block_extract || keep_archive) && !extract_applewin_7z,
            )
        };

        // ROM em .zip/.7z: extrai a entrada interna pra um arquivo temporário
        // — a não ser que o core queira o arquivo como está (`keep_archive`,
        // acima).
        // Vive (via `DesktopCore`) até o unload. Sets de arcade (MAME/FBNeo)
        // não têm "uma ROM" reconhecível dentro — só chip dumps avulsos —
        // nesse caso NÃO é erro: o core (`need_fullpath`) espera o caminho do
        // arquivo inteiro e abre sozinho, então cai pro caminho original.
        // Outros erros de IO (arquivo corrompido, permissão) continuam
        // propagando — só "não achei ROM reconhecida aí dentro" tem fallback.
        let extracted = if crate::archive::is_archive(Path::new(rom_path)) && !keep_archive {
            let archive = Path::new(rom_path);
            let temp = std::env::temp_dir();
            let preferred_cart = match core_id.0.as_str() {
                "sameduck_libretro" => Some("duck"),
                "amiarcadia_libretro" => Some("tvc"),
                "geolith_libretro" => Some("neo"),
                _ => None,
            };
            let extracted = if applewin {
                crate::archive::extract_rom(
                    archive,
                    &temp,
                    Some(domain::library::APPLE_II_DISK_EXTS),
                )
            } else if core_id.0 == "b2_libretro" {
                // b2 procura [PROGRAMA] no nome do disquete para iniciar via CHAIN.
                crate::archive::extract_rom(archive, &temp, Some(&["ssd", "dsd"]))
                    .and_then(|disk| disk.keep_entry_filename(&temp))
            } else if matches!(core_id.0.as_str(), "bbkemu_libretro" | "gam4980_libretro") {
                crate::archive::extract_rom(archive, &temp, Some(&["gam"]))
            } else if core_id.0 == "coolbaremu_libretro" {
                // O core também procura arquivos auxiliares ao lado do CBE.
                crate::archive::extract_rom(archive, &temp, Some(&["cbe"]))
                    .and_then(|media| media.keep_entry_filename(&temp))
            } else if core_id.0 == "bk_libretro" {
                // O core usa o nome original para aplicar os modos BASIC e FOCAL.
                crate::archive::extract_rom(archive, &temp, Some(&["bin", "img", "dsk", "bkd"]))
                    .and_then(|media| media.keep_entry_filename(&temp))
            } else if core_id.0 == "pd777_libretro" {
                // O PD777 1.01 não abre ZIP. Abre o código (`.bin777`) e
                // procura o padrão trocando "bin777" por "ptn777" no caminho.
                crate::archive::extract_rom(archive, &temp, Some(&["bin777"]))
                    .and_then(|code| code.keep_entry_filename(&temp))
                    .and_then(|code| {
                        match crate::archive::extract_rom(archive, &temp, Some(&["ptn777"])) {
                            Ok(pattern) => pattern.move_beside(code.path())?,
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                            Err(e) => return Err(e),
                        }
                        Ok(code)
                    })
            } else if let Some(exts) = disk_exts {
                crate::archive::extract_rom(archive, &temp, Some(exts))
                    .and_then(|media| media.keep_entry_filename(&temp))
            } else if let Some(ext) = preferred_cart {
                // O formato específico identifica a plataforma. BIN pode ser auxiliar.
                match crate::archive::extract_rom(archive, &temp, Some(&[ext])) {
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                        let fallback_ext = (ext != "neo").then_some(&["bin"][..]);
                        crate::archive::extract_rom(archive, &temp, fallback_ext)
                    }
                    result => result,
                }
            } else {
                crate::archive::extract_rom(archive, &temp, None)
            };
            match extracted {
                Ok(e) => Some(e),
                Err(e)
                    if e.kind() == std::io::ErrorKind::NotFound
                        && !matches!(
                            core_id.0.as_str(),
                            "gametank_libretro"
                                | "sameduck_libretro"
                                | "amiarcadia_libretro"
                                | "applewin_libretro"
                                | "b2_libretro"
                                | "bbkemu_libretro"
                                | "gam4980_libretro"
                                | "coolbaremu_libretro"
                                | "bk_libretro"
                                | "pd777_libretro"
                        )
                        && disk_exts.is_none() =>
                {
                    log::info!(
                        "{rom_path}: nenhuma ROM de cartucho reconhecida dentro do arquivo — \
                         tratando como set de arcade (caminho original pro core)"
                    );
                    None
                }
                Err(e) => {
                    return Err(CoreLoadError::LoadFailed(format!(
                        "extrair {rom_path}: {e}"
                    )));
                }
            }
        } else {
            None
        };
        let original_path = rom_path;
        let rom_path: &str = extracted
            .as_ref()
            .and_then(|e| e.path().to_str())
            .unwrap_or(rom_path);
        if path
            .file_stem()
            .is_some_and(|stem| stem == "dolphin_libretro")
        {
            if let Err(error) =
                crate::triforce::prepare_dolphin(Path::new(rom_path), &self.save_dir)
            {
                log::warn!("Dolphin: não foi possível preparar o perfil Triforce: {error}");
            }
        }

        // `SET_CONTENT_INFO_OVERRIDE` (registrado no `retro_set_environment`):
        // troca o `need_fullpath` pela extensão do conteúdo (a de dentro do
        // `.zip`, se houver) e diz se o buffer tem que durar até o deinit.
        let content_ext = Path::new(rom_path)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        // O Mesen2 aceita o disco sem BIOS e roda com uma ROM vazia.
        // Checa a extensão após extrair arquivos compactados.
        if core_id.0 == "mesen2_libretro" && content_ext == "fds" {
            let has_firmware = ["disksys.rom", "FdsBios.bin"].iter().any(|name| {
                std::fs::File::open(self.system_dir.join(name))
                    .and_then(|file| file.metadata())
                    .is_ok_and(|metadata| metadata.is_file() && metadata.len() == 8192)
            });
            if !has_firmware {
                unsafe { (raw.deinit)() };
                return Err(CoreLoadError::LoadFailed(
                    "O Mesen2 precisa de disksys.rom de 8 KiB para abrir discos Famicom Disk System. Importe a BIOS em Configurações → BIOS.".into(),
                ));
            }
        }
        // O TamaLIBretro copia o conteúdo inteiro num buffer de 6144
        // palavras de 12 bits (12 KiB de arquivo) sem conferir o tamanho
        // (`retro_load_game` em `main.c`): um arquivo maior escreveria além
        // dele.
        if core_id.0 == "tamalibretro_libretro"
            && std::fs::metadata(rom_path).is_ok_and(|m| m.len() > TAMAGOTCHI_ROM_BYTES)
        {
            unsafe { (raw.deinit)() };
            return Err(CoreLoadError::LoadFailed(format!(
                "Este arquivo não é uma ROM do Tamagotchi P1: o TamaLIBretro aceita até {TAMAGOTCHI_ROM_BYTES} bytes."
            )));
        }
        let content_override = ffi_state::lock().as_ref().and_then(|st| {
            st.content_overrides
                .iter()
                .find(|(e, _, _)| *e == content_ext)
                .map(|(_, full, persistent)| (*full, *persistent))
        });
        let (need_fullpath, persistent_data) = match content_override {
            Some((full, persistent)) => (full, persistent && !full),
            // O Mesen2 monta um caminho virtual a partir de GET_GAME_INFO_EXT
            // para conteúdo compactado. Precisa dos bytes quando não declarou
            // override para estas extensões de SNES.
            None if core_id.0 == "mesen2_libretro"
                && extracted.is_some()
                && matches!(content_ext.as_str(), "bs" | "st") =>
            {
                (false, false)
            }
            None => (need_fullpath, false),
        };
        let mut persistent_rom: Option<Vec<u8>> = None;

        let (load_ok, load_error) = {
            // O GameTank recebe o cartucho em memória e nomeia o .xor pelo
            // caminho informado. Usa o arquivo da biblioteca entre sessões.
            let core_path = if core_id.0 == "gametank_libretro" && !need_fullpath {
                original_path
            } else {
                rom_path
            };
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&core_id.0);
            let core_path = native_content_path(stem, core_path);
            let c_path = CString::new(core_path.as_ref())
                .map_err(|_| CoreLoadError::LoadFailed("rom_path contém NUL".into()))?;
            // Como o `filestream_read_file` do libretro-common, que o
            // RetroArch usa: um ` ` depois do último byte, fora do `size`.
            // O Retro8 lê o cartucho `.p8` como string C.
            let rom_bytes = if need_fullpath {
                None
            } else {
                let mut bytes = std::fs::read(rom_path)
                    .map_err(|e| CoreLoadError::LoadFailed(format!("ler ROM {rom_path}: {e}")))?;
                bytes.push(0);
                Some(bytes)
            };
            let content = rom_bytes.as_deref().map(|bytes| &bytes[..bytes.len() - 1]);
            // O GAM4980 lê o cabeçalho antes de conferir o tamanho mínimo.
            if core_id.0 == "gam4980_libretro"
                && (content_ext != "gam" || content.is_none_or(|bytes| bytes.len() < 0x46))
            {
                unsafe { (raw.deinit)() };
                return Err(CoreLoadError::LoadFailed(
                    "O GAM4980 precisa de um arquivo .gam com cabeçalho completo.".into(),
                ));
            }
            // O VaporSpec lê o contador de instruções antes de conferir o tamanho.
            if core_id.0 == "vaporspec_libretro"
                && content.is_some_and(|bytes| bytes.len() < 4 || bytes.starts_with(&[0, 0]))
            {
                unsafe { (raw.deinit)() };
                return Err(CoreLoadError::LoadFailed(
                    "O arquivo VaporSpec não contém instruções válidas.".into(),
                ));
            }
            let game = sys::retro_game_info {
                path: c_path.as_ptr(),
                data: content.map_or(std::ptr::null(), |b| b.as_ptr().cast()),
                size: content.map_or(0, <[u8]>::len),
                meta: std::ptr::null(),
            };
            // `GET_GAME_INFO_EXT` só responde durante o `retro_load_game`.
            if let Some(st) = ffi_state::lock().as_mut() {
                // O HypseusHW devolve true para mostrar a própria tela de
                // erro. Entregamos a mensagem ao app e encerramos o load. O
                // Azahar e o Citra devolvem false e explicam o motivo (ROM
                // criptografada, formato) por SET_MESSAGE.
                st.load_message = matches!(
                    core_id.0.as_str(),
                    "hypseushw_libretro"
                        | "azahar_libretro"
                        | "citra_libretro"
                        | "citra2018_libretro"
                )
                .then(String::new);
                st.game_info_ext = Some(ffi_state::GameInfoExt::new(
                    Path::new(original_path),
                    Path::new(rom_path),
                    extracted.as_ref().map(|e| e.entry()),
                    content,
                    persistent_data,
                ));
            }
            let ok = unsafe { (raw.load_game)(&game) };
            let message = ffi_state::lock().as_mut().and_then(|st| {
                st.game_info_ext = None;
                st.load_message.take().filter(|msg| !msg.is_empty())
            });
            // rom_bytes/c_path vivem até aqui (o core copia o que precisa),
            // a não ser com `persistent_data`: aí o buffer fica no core.
            if persistent_data {
                persistent_rom = rom_bytes;
            }
            (ok, message)
        };

        if !load_ok || load_error.is_some() {
            unsafe {
                if load_ok {
                    (raw.unload_game)();
                }
                (raw.deinit)();
            }
            drop(raw);
            drop(guard);
            let load_error = load_error.map(|msg| match core_id.0.as_str() {
                "azahar_libretro" => azahar_load_message(&msg),
                "citra_libretro" | "citra2018_libretro" => citra_load_message(&msg),
                _ => msg,
            });
            let load_error = load_error.or_else(|| {
                (core_id.0 == "openmsx_libretro").then(|| match content_ext.as_str() {
                    "dsk" | "di1" | "di2" | "dmk" | "xsa" | "m3u" => format!(
                        "O openMSX não abriu o disquete. Selecione uma máquina com drive nas opções do core e coloque as ROMs de sistema do modelo em {}. Confira também os caminhos dos discos na lista M3U.",
                        self.system_dir.join("openmsx/share/systemroms").display()
                    ),
                    "zip" => "O openMSX não abriu o ZIP. Extraia a mídia ou compacte um único arquivo usando o método Deflate.".into(),
                    _ => format!("O openMSX não conseguiu abrir {rom_path}.")
                })
            });
            // O Panda3DS só devolve false (`emulator->loadROM`), sem
            // SET_MESSAGE (`src/libretro_core.cpp`, revisão 0e9550e).
            let load_error = load_error.or_else(|| {
                (core_id.0 == "panda3ds_libretro").then(|| {
                    "O Panda3DS não conseguiu abrir este arquivo: não é um jogo de 3DS ou é uma \
                     ROM criptografada (abra ROMs descriptografadas)."
                        .to_string()
                })
            });
            return Err(CoreLoadError::LoadFailed(load_error.unwrap_or_else(|| {
                format!("retro_load_game falhou para {rom_path}")
            })));
        }

        // Liga um controle em cada porta, como o RetroArch
        // (`command_event_init_controllers`, depois de carregar o conteúdo):
        // porta declarada em `SET_CONTROLLER_INFO` → `RETRO_DEVICE_JOYPAD`.
        // Cores como o flycast só leem a entrada das portas configuradas
        // assim — sem isto nem teclado nem controle chegavam ao jogo.
        // No EightyOne, a segunda porta é reservada ao teclado Sinclair.
        // Com dois joypads, segurar Select alterna o teclado virtual a cada quadro.
        let joypad_ports = if core_id.0 == "81_libretro" {
            1
        } else {
            MAX_PORTS
        };
        let ports = ffi_state::lock()
            .as_ref()
            .map_or(0, |s| s.controller_ports)
            .min(joypad_ports);
        for port in 0..ports {
            unsafe { (raw.set_controller_port_device)(port, sys::RETRO_DEVICE_JOYPAD) };
        }

        let av_info = read_av_info(&raw);

        let hw = ffi_state::lock().as_ref().and_then(|s| s.hw_render);
        let render_reqs = match hw {
            None => software_requirements(),
            Some(req) => map_backend(&req)?,
        };

        self.known
            .lock()
            .unwrap()
            .insert(core_id.0.clone(), render_reqs.clone());

        let teardown = |raw: &RawCore| unsafe {
            (raw.unload_game)();
            (raw.deinit)();
        };
        // Probe do `emu-session`: só quer saber se é Vulkan. Não monta contexto
        // GL nenhum (EGL no processo do compositor) — devolve na hora pra o
        // loop cair pro processo filho.
        if self.vulkan_only && render_reqs.render_backend != RenderBackend::Vulkan {
            teardown(&raw);
            return Err(CoreLoadError::HwRenderUnsupported(format!(
                "{}: não é Vulkan (é {:?}) — usar o processo filho",
                core_id.0, render_reqs.render_backend
            )));
        }

        let (gl, vk) = match render_reqs.render_backend {
            RenderBackend::Software => (None, None),
            RenderBackend::Direct3D11 => {
                let req = hw.expect("Direct3D11 sem HwRenderRequest");
                setup_d3d_context(&core_id.0, &req, "Direct3D 11")
                    .inspect_err(|_| teardown(&raw))?;
                (None, None)
            }
            RenderBackend::Direct3D12 => {
                let req = hw.expect("Direct3D12 sem HwRenderRequest");
                setup_d3d_context(&core_id.0, &req, "Direct3D 12")
                    .inspect_err(|_| teardown(&raw))?;
                (None, None)
            }
            RenderBackend::OpenGl => {
                let req = hw.expect("OpenGl backend sem HwRenderRequest");
                let gl =
                    setup_gl_context(&core_id.0, &req, &av_info).inspect_err(|_| teardown(&raw))?;
                (Some(gl), None)
            }
            RenderBackend::Vulkan => {
                let req = hw.expect("Vulkan backend sem HwRenderRequest");
                let bridge = setup_vk_context(
                    &core_id.0,
                    &req,
                    (av_info.geometry.base_width, av_info.geometry.base_height),
                    self.vk_shared_device,
                    self.vk_negotiator.clone(),
                    self.vulkan_in_child,
                )
                .inspect_err(|_| teardown(&raw))?;
                (None, Some(bridge))
            }
        };

        let readback = match (&vk, self.vulkan_in_child) {
            (Some(bridge), true) => Some(
                crate::vk_present::VkReadback::new(
                    &bridge.ctx,
                    av_info.geometry.max_width.max(av_info.geometry.base_width),
                    av_info
                        .geometry
                        .max_height
                        .max(av_info.geometry.base_height),
                )
                .map_err(|e| {
                    CoreLoadError::HwRenderUnsupported(format!(
                        "{}: cópia Vulkan no processo filho: {e}",
                        core_id.0
                    ))
                })?,
            ),
            _ => None,
        };
        let mut core = DesktopCore::new(
            raw,
            av_info,
            render_reqs,
            guard,
            gl,
            vk,
            extracted,
            persistent_rom,
        );
        if let Some(rb) = readback {
            core.set_vk_readback(rb);
        }
        // Ver `DesktopCore::refresh_fps_from_av_info`.
        core.set_fps_from_av_info(
            Path::new(&core_id.0)
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.starts_with("dolphin")),
        );
        Ok(core)
    }
}

/// Roda o `context_reset` do core, que lê a `retro_hw_render_interface_d3d11`
/// ou `_d3d12` com `GET_HW_RENDER_INTERFACE` (`libretro_d3d11.h`,
/// `libretro_d3d12.h`). O device já nasceu no `SET_HW_RENDER` aceito. Plano:
/// docs/ai-context/24-direct3d-por-core.md.
#[cfg(windows)]
fn setup_d3d_context(core_id: &str, req: &HwRenderRequest, api: &str) -> Result<(), CoreLoadError> {
    let ready = ffi_state::lock()
        .as_ref()
        .is_some_and(|st| st.d3d_interface_ptr.is_some());
    if !ready {
        return Err(CoreLoadError::HwRenderUnsupported(format!(
            "{core_id}: {api} sem device"
        )));
    }
    if let Some(reset) = req.context_reset {
        unsafe { reset() };
    }
    Ok(())
}

#[cfg(not(windows))]
fn setup_d3d_context(
    core_id: &str,
    _req: &HwRenderRequest,
    api: &str,
) -> Result<(), CoreLoadError> {
    Err(CoreLoadError::HwRenderUnsupported(format!(
        "{core_id}: {api} só existe no Windows"
    )))
}

/// Cria o contexto GL offscreen, registra o FBO no estado global e roda o
/// `context_reset` do core (que (re)cria os objetos GL dele).
fn setup_gl_context(
    core_id: &str,
    req: &HwRenderRequest,
    av: &SystemAvInfo,
) -> Result<crate::gl_context::GlContext, CoreLoadError> {
    let cfg = crate::gl_context::GlConfig {
        context_type: req.context_type,
        version_major: req.version_major,
        version_minor: req.version_minor,
        depth: req.depth,
        stencil: req.stencil,
        bottom_left_origin: req.bottom_left_origin,
    };
    let max_w = av.geometry.max_width.max(av.geometry.base_width).max(1);
    let max_h = av.geometry.max_height.max(av.geometry.base_height).max(1);
    let ctx = crate::gl_context::GlContext::create(&cfg, max_w, max_h).map_err(|e| {
        // Windows: contexto via WGL (`gl_context::wgl`). Falhar aqui quase
        // sempre é driver de vídeo sem OpenGL moderno.
        let hint = if cfg!(windows) {
            " — atualize o driver de vídeo, ou use um core de software para este sistema"
        } else {
            ""
        };
        CoreLoadError::HwRenderUnsupported(format!("{core_id}: contexto GL: {e}{hint}"))
    })?;
    ctx.make_current()
        .map_err(|e| CoreLoadError::HwRenderUnsupported(format!("{core_id}: makeCurrent: {e}")))?;
    if let Some(st) = ffi_state::lock().as_mut() {
        st.hw_fbo = Some(ctx.fbo());
    }
    // O core (re)constrói seus recursos GL agora, com o FBO já publicado.
    if let Some(reset) = req.context_reset {
        unsafe { reset() };
    }
    // Interop zero-cópia (dma_buf) é o PADRÃO desde 2026-09-25;
    // `REEMU_GL_INTEROP=0` força o readback via CPU. Foi opt-in por uma
    // "tela preta com parallel_n64" (2026-09-12) — a causa real era a
    // sessão perder o plano `dma_buf` de um slot quando o 1º quadro dele
    // era descartado antes de importar (ver `orphan_planes` em
    // emu-session). Validado com parallel_n64, mupen64plus_next e flycast
    // com jogo rodando (teste `gl_core_real_rom`), e com a fence nativa no
    // lugar do `glFinish`.
    let mut ctx = ctx;
    if crate::gl_interop_wanted() {
        ctx.try_enable_interop();
    }
    log::info!(
        "contexto GL pronto pra {core_id} (FBO {}, interop={})",
        ctx.fbo(),
        ctx.interop_active()
    );
    Ok(ctx)
}

/// Cria o contexto Vulkan compartilhado + a ponte de frame, publica a
/// `retro_hw_render_interface_vulkan` no estado global e roda o `context_reset`
/// do core (que aí chama `GET_HW_RENDER_INTERFACE` e monta os recursos dele).
///
/// Fase A: `VkConfig` default (sem extensões extra). A fase B injeta o conjunto
/// que o `wgpu-hal` exige e liga a imagem no compositor.
fn setup_vk_context(
    core_id: &str,
    req: &HwRenderRequest,
    base_size: (u32, u32),
    shared: Option<domain::core_loader::VulkanSharedDevice>,
    negotiator: Option<domain::core_loader::VulkanDeviceNegotiator>,
    in_child: bool,
) -> Result<Box<VkFrameBridge>, CoreLoadError> {
    // O core registrou um `create_device` na negociação? (Beetle EXIGE que o
    // frontend o chame — o `context_reset` dele aborta se `context == NULL`.)
    let core_owned = ffi_state::lock()
        .as_ref()
        .and_then(|s| s.vk_negotiation)
        .and_then(|p| {
            // SAFETY: o `SET_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE` só guarda `p`
            // depois de checar `interface_type == ..._VULKAN`; o ponteiro vive na
            // .so do core, carregada por toda a vida do `DesktopCore`.
            let iface = unsafe {
                &*(p as *const vk_sys::retro_hw_render_context_negotiation_interface_vulkan)
            };
            iface
                .create_device
                .map(|cd| domain::core_loader::VkNegotiation {
                    get_application_info: iface.get_application_info.map_or(0, |f| f as usize),
                    create_device: cd as usize,
                })
        });

    let bring_up = || -> Result<VkContext, CoreLoadError> {
        let mut cfg = VkConfig {
            interop: in_child,
            ..Default::default()
        };
        if req.version_major >= 0x0040_0000 {
            cfg.api_version = req.version_major;
        }
        VkContext::create(&cfg).map_err(|e| {
            CoreLoadError::HwRenderUnsupported(format!("{core_id}: contexto Vulkan: {e}"))
        })
    };
    let adopt = |s: domain::core_loader::VulkanSharedDevice| -> Result<VkContext, CoreLoadError> {
        VkContext::adopt(s).map_err(|e| {
            CoreLoadError::HwRenderUnsupported(format!("{core_id}: adotar device Vulkan: {e}"))
        })
    };

    // Processo filho (C3): o core que exige criar o device cria aqui mesmo,
    // na nossa instância; recusou → device nosso.
    let child_owned = || -> Option<VkContext> {
        let p = ffi_state::lock().as_ref().and_then(|s| s.vk_negotiation)?;
        // SAFETY: como acima — interface viva na DLL do core.
        let iface =
            unsafe { &*(p as *const vk_sys::retro_hw_render_context_negotiation_interface_vulkan) };
        let mut cfg = VkConfig {
            interop: true,
            // Sem superfície o Dolphin não cria a cadeia de troca e nunca
            // entrega quadro (`vk_surface`).
            // Do tamanho base da geometria: é o tamanho do quadro dele.
            present_surface: Path::new(core_id)
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.starts_with("dolphin"))
                .then_some(base_size),
            ..Default::default()
        };
        if req.version_major >= 0x0040_0000 {
            cfg.api_version = req.version_major;
        }
        match unsafe { VkContext::from_core_negotiation(iface, &cfg) } {
            Ok(ctx) => Some(ctx),
            Err(e) => {
                log::warn!("{core_id}: create_device do core no processo filho: {e}");
                None
            }
        }
    };
    // No filho também vale o core só com `create_device2` (v2).
    let child_negotiates = in_child
        && ffi_state::lock()
            .as_ref()
            .and_then(|s| s.vk_negotiation)
            .is_some_and(|p| {
                // SAFETY: como acima — interface viva na DLL do core.
                let iface = unsafe {
                    &*(p as *const vk_sys::retro_hw_render_context_negotiation_interface_vulkan)
                };
                iface.create_device.is_some()
                    || (iface.interface_version >= 2 && iface.create_device2.is_some())
            });
    let ctx = match (core_owned, negotiator, shared) {
        _ if child_negotiates => match child_owned() {
            Some(ctx) => ctx,
            None => bring_up()?,
        },
        // Beetle & cia: o core cria o device; o shell reconstrói o wgpu sobre
        // ele e devolve os handles. Se a fábrica falhar, cai pro frontend-owned.
        (Some(neg), Some(factory), _) => match factory(neg) {
            Ok(s) => adopt(s)?,
            Err(e) => {
                log::warn!("{core_id}: negociação Vulkan core-owned falhou ({e})");
                match shared {
                    Some(s) => adopt(s)?,
                    None => bring_up()?,
                }
            }
        },
        // vk_rendering / flycast: o frontend criou o device, o core adota.
        (_, _, Some(s)) => adopt(s)?,
        // Bring-up / teste headless.
        _ => bring_up()?,
    };
    log::info!(
        "contexto Vulkan pronto pra {core_id} ({}){}",
        ctx.device_name(),
        if ctx.interop_ready {
            " — pronto pro anel compartilhado com o app"
        } else {
            ""
        }
    );

    let bridge = VkFrameBridge::new(ctx).map_err(|e| {
        CoreLoadError::HwRenderUnsupported(format!("{core_id}: ponte de frame Vulkan: {e}"))
    })?;

    // Publica a interface ANTES do context_reset — o core a lê lá dentro.
    if let Some(st) = ffi_state::lock().as_mut() {
        st.vk_interface_ptr = Some(bridge.interface_ptr() as usize);
    }
    if let Some(reset) = req.context_reset {
        unsafe { reset() };
    }
    Ok(bridge)
}

/// Números mágicos de fase que o OpenLara reconhece, lidos como `u32` little
/// endian no offset 0 ou, se não bater, no 4 (`MAGIC_TR*` em `src/format.h`
/// do OpenLara, `Level::Level`). TR1 PC, PSX e Saturn, TR2 PC, TR3 PC e PSX e TR4 PC.
const OPENLARA_LEVEL_MAGICS: [u32; 9] = [
    0x0000_0020,
    0x5641_4270,
    0x4D4F_4F52,
    0x0000_002D,
    0xFF08_0038,
    0xFF18_0038,
    0xFF18_0034,
    0xFFFF_FFC8,
    0x0034_5254,
];

/// Cores que só abrem o conteúdo com o separador nativo no Windows. O PCEE2
/// (PCSX2 v2.9) passa todo caminho absoluto pelo `PathCchCanonicalizeEx` com
/// `PATHCCH_ENSURE_IS_EXTENDED_LENGTH_PATH` (`FileSystem::GetWin32Path` em
/// `common/FileSystem.cpp`), que devolve o caminho com `\\?\` sem trocar `/`
/// por `\` ("This function does not convert forward slashes", Microsoft
/// Learn); com esse prefixo o Windows manda o caminho direto ao sistema de
/// arquivos, e `E:/roms/jogo.chd` deixa de existir para ele.
const NATIVE_SEPARATOR_CORES: &[&str] = &["pcee2_libretro"];

/// O caminho do conteúdo como o core o recebe: com `\` no Windows para os
/// cores de [`NATIVE_SEPARATOR_CORES`] (pelo nome da DLL, sem extensão, porque o
/// id pode ser o caminho do arquivo); nos outros, e fora do Windows, igual.
fn native_content_path<'a>(core_id: &str, path: &'a str) -> std::borrow::Cow<'a, str> {
    if cfg!(windows) && NATIVE_SEPARATOR_CORES.contains(&core_id) && path.contains('/') {
        std::borrow::Cow::Owned(path.replace('/', "\\"))
    } else {
        std::borrow::Cow::Borrowed(path)
    }
}

/// O `retro_load_game` do OpenLara aceita qualquer caminho e só lê a fase no
/// `context_reset`; com um arquivo que não é fase o processo do core cai
/// (acesso inválido no build do buildbot de 2026-12-12). A recusa vem antes,
/// com uma mensagem que diz o que falta. Uma fase com o número certo e o resto
/// corrompido ainda derruba o core; isso só a leitura completa pegaria.
fn validate_openlara_level(path: &Path) -> Result<(), CoreLoadError> {
    use std::io::Read;

    if crate::archive::is_archive(path) {
        return Err(CoreLoadError::LoadFailed(
            "O OpenLara precisa da pasta do jogo extraída, com DATA, FMV e audio. Extraia o arquivo e abra a fase (.PHD, .PSX ou .TR2).".into(),
        ));
    }
    let mut header = [0; 8];
    let read = std::fs::File::open(path).and_then(|mut file| file.read_exact(&mut header));
    let magic = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
    if read.is_err()
        || !(OPENLARA_LEVEL_MAGICS.contains(&magic(0)) || OPENLARA_LEVEL_MAGICS.contains(&magic(4)))
    {
        return Err(CoreLoadError::LoadFailed(
            "O OpenLara não reconheceu este arquivo como fase do Tomb Raider. Abra uma fase .PHD, .PSX ou .TR2 da pasta do jogo.".into(),
        ));
    }
    Ok(())
}

/// O dhewm3 do Boom 3 lê o `default.cfg` da pasta do `.pk4` aberto (`base/`)
/// ou, sem ele, de `demo/` ao lado, solto ou dentro de um `.pk4` (ZIP); sem
/// nenhum, chama `FatalError("Couldn't load default.cfg")` e encerra o
/// processo do core (`neo/framework/FileSystem.cpp`, `idFileSystemLocal::Init`).
/// A conferência vem antes, com uma mensagem que diz o que falta.
fn validate_boom3_content(path: &Path) -> Result<(), CoreLoadError> {
    let has_default_cfg = |dir: &Path| {
        if dir.join("default.cfg").is_file() {
            return true;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return false;
        };
        entries.flatten().any(|entry| {
            let pk4 = entry.path();
            pk4.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pk4"))
                && std::fs::File::open(&pk4)
                    .ok()
                    .and_then(|file| zip::ZipArchive::new(std::io::BufReader::new(file)).ok())
                    .is_some_and(|zip| {
                        zip.file_names()
                            .flatten()
                            .any(|name| name.eq_ignore_ascii_case("default.cfg"))
                    })
        })
    };
    let Some(dir) = path.parent() else {
        return Err(CoreLoadError::LoadFailed(
            "O Boom 3 precisa de um .pk4 dentro da pasta base do Doom 3.".into(),
        ));
    };
    let demo = dir.parent().map(|root| root.join("demo"));
    if has_default_cfg(dir) || demo.as_deref().is_some_and(has_default_cfg) {
        return Ok(());
    }
    Err(CoreLoadError::LoadFailed(
        "O Boom 3 precisa dos arquivos do Doom 3 na pasta base (pak000.pk4 a pak008.pk4, versão 1.3.1). Nenhum .pk4 da pasta traz o default.cfg.".into(),
    ))
}

/// Cabeçalho do GRP do Build: `KenSilverman`, o número de arquivos (u32 LE)
/// e, para cada um, 12 bytes de nome e 4 de tamanho.
const GRP_MAGIC: &[u8; 12] = b"KenSilverman";

/// Nomes guardados num GRP, ou `None` se o arquivo não é um GRP.
fn grp_entry_names(path: &Path) -> Option<Vec<String>> {
    use std::io::Read;

    let mut file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let mut header = [0u8; 16];
    file.read_exact(&mut header).ok()?;
    if &header[..12] != GRP_MAGIC {
        return None;
    }
    let count = u32::from_le_bytes(header[12..16].try_into().ok()?);
    // O diretório vem inteiro antes dos dados; um número absurdo é arquivo
    // corrompido, não um GRP.
    if count > 65_536 {
        return None;
    }
    let mut names = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let mut entry = [0u8; 16];
        file.read_exact(&mut entry).ok()?;
        let name = entry[..12]
            .iter()
            .take_while(|&&b| b != 0)
            .map(|&b| b as char)
            .collect::<String>();
        names.push(name.trim().to_string());
    }
    Some(names)
}

/// Comportamento observado no core-host com o `eduke32_libretro` do buildbot
/// (2026-12-12); o código do port não está publicado num endereço que deu
/// para ler, então isto não foi conferido na fonte. Sem nenhum `GAME.CON` na
/// pasta (solto, num GRP ou num ZIP/PK3/PK4), o core encerra o processo
/// dentro do `retro_load_game`; sem o `PALETTE.DAT`, aceita o conteúdo mas o
/// jogo não inicia e a tela fica preta. Os dois vêm no `DUKE3D.GRP`.
fn validate_eduke32_content(path: &Path) -> Result<(), CoreLoadError> {
    const NEEDED: [&str; 2] = ["GAME.CON", "PALETTE.DAT"];
    let is_ext = |p: &Path, exts: &[&str]| {
        p.extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| exts.iter().any(|e| ext.eq_ignore_ascii_case(e)))
    };
    if is_ext(path, &["grp"]) && grp_entry_names(path).is_none() {
        return Err(CoreLoadError::LoadFailed(
            "Este arquivo .grp não é um GRP do Build Engine (o cabeçalho KenSilverman não confere)."
                .into(),
        ));
    }
    let Some(dir) = path.parent() else {
        return Err(CoreLoadError::LoadFailed(
            "O EDuke32 precisa do arquivo dentro da pasta do Duke Nukem 3D.".into(),
        ));
    };
    let mut found = [false; NEEDED.len()];
    let mut mark = |name: &str| {
        // Só o nome na raiz do ZIP conta: foi onde o core achou no teste.
        for (slot, needed) in found.iter_mut().zip(NEEDED) {
            *slot |= name.eq_ignore_ascii_case(needed);
        }
    };
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let file = entry.path();
            if let Some(name) = file.file_name().and_then(|n| n.to_str()) {
                mark(name);
            }
            if is_ext(&file, &["grp"]) {
                grp_entry_names(&file)
                    .into_iter()
                    .flatten()
                    .for_each(|n| mark(&n));
            } else if is_ext(&file, &["zip", "pk3", "pk4"]) {
                if let Some(zip) = std::fs::File::open(&file)
                    .ok()
                    .and_then(|f| zip::ZipArchive::new(std::io::BufReader::new(f)).ok())
                {
                    zip.file_names().flatten().for_each(|n| mark(&n));
                }
            }
        }
    }
    if found.iter().all(|&ok| ok) {
        return Ok(());
    }
    Err(CoreLoadError::LoadFailed(
        "O EDuke32 precisa dos dados do Duke Nukem 3D na pasta do jogo (o DUKE3D.GRP da versão completa ou shareware). Nenhum arquivo da pasta traz o GAME.CON e o PALETTE.DAT.".into(),
    ))
}

/// Um cartucho do Vircon32 começa com `V32-CART` (`CartridgeSignature` em
/// `VirconDefinitions/FileFormats.hpp` do vircon32-libretro). O core carrega o
/// cartucho só no `context_reset`, depois do `retro_load_game` já ter dado
/// certo, e com um arquivo inválido registra o erro e segue só com a BIOS;
/// a conferência dá a mensagem antes.
fn validate_vircon32_cartridge(path: &Path) -> Result<(), CoreLoadError> {
    use std::io::Read;

    let mut signature = [0u8; 8];
    let ok = std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut signature))
        .is_ok()
        && &signature == b"V32-CART";
    if ok {
        Ok(())
    } else {
        Err(CoreLoadError::LoadFailed(
            "Este arquivo .v32 não é um cartucho do Vircon32 (a assinatura V32-CART não confere)."
                .into(),
        ))
    }
}

/// O doukutsu-rs lê o jogo da pasta `data` ao lado do executável (o log do
/// core: "Resource directory: <pasta>/data") e extrai o resto do próprio
/// `Doukutsu.exe`. Sem essa pasta o `retro_load_game` dá certo e o core abre
/// numa tela de erro ("Failed to load game data"); a conferência dá a
/// mensagem antes.
fn validate_doukutsu_rs_content(path: &Path) -> Result<(), CoreLoadError> {
    if path.parent().is_some_and(|dir| dir.join("data").is_dir()) {
        Ok(())
    } else {
        Err(CoreLoadError::LoadFailed(
            "O doukutsu-rs precisa da pasta data do Cave Story ao lado do Doukutsu.exe.".into(),
        ))
    }
}

/// Um save do The Powder Toy tem mais de 15 bytes e começa com `OPS1` ou,
/// nos formatos antigos, `fuC` ou `PSv` (`GameSave::read` no
/// `src/client/GameSave.cpp` do port libretro). Fora disso o `GameSave` lança
/// `ParseException`, que o `retro_load_game` do port não captura: o processo
/// cai. A conferência só cobre o cabeçalho; um save com o cabeçalho certo e o
/// resto corrompido ainda derruba o core-host (não verificado além disso).
fn validate_powdertoy_save(path: &Path) -> Result<(), CoreLoadError> {
    use std::io::Read;

    let mut head = [0u8; 16];
    let ok = std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut head))
        .is_ok()
        && (head.starts_with(b"OPS1") || head.starts_with(b"fuC") || head.starts_with(b"PSv"));
    if ok {
        Ok(())
    } else {
        Err(CoreLoadError::LoadFailed(
            "Este arquivo .cps não é um save do The Powder Toy (o cabeçalho OPS1 não confere)."
                .into(),
        ))
    }
}

/// O `retro_load_game` do Omicron devolve `false` sem o
/// `<sistema>/omicron/omicron.jar` ou sem achar a JVM: ela vem do `JAVA_HOME`
/// ou, sem ele, da pasta do `/usr/bin/java` (`locateJavaDLL` em `ejava.c`).
/// O core só registra o motivo no log; a conferência dá a mensagem antes.
/// Não verificado em execução: o core só existe para Linux x64.
fn validate_omicron_setup(
    system_dir: &Path,
    java_home: Option<std::ffi::OsString>,
) -> Result<(), CoreLoadError> {
    if !system_dir.join("omicron").join("omicron.jar").is_file() {
        return Err(CoreLoadError::LoadFailed(
            "O Omicron precisa do omicron.jar em system/omicron (gerado com mvn clean package no código do Omicron)."
                .into(),
        ));
    }
    let java = java_home.is_some_and(|home| !home.is_empty())
        || (cfg!(unix) && Path::new("/usr/bin/java").exists());
    if !java {
        return Err(CoreLoadError::LoadFailed(
            "O Omicron precisa de um Java instalado (JAVA_HOME ou /usr/bin/java).".into(),
        ));
    }
    Ok(())
}

/// Mensagens do `retro_load_game` do Azahar (`citra_libretro.cpp`, conferência
/// do `LoadKernelMemoryMode` antes do contexto de vídeo) em português; outra
/// mensagem passa como veio.
fn azahar_load_message(msg: &str) -> String {
    match msg {
        "This ROM is encrypted and must be decrypted before use with Azahar." => {
            "Esta ROM de 3DS está criptografada. O Azahar só abre ROMs descriptografadas.".into()
        }
        "The ROM format is not supported."
        | "Failed to obtain loader for the specified ROM."
        | "Failed to load ROM metadata." => {
            "O Azahar não reconhece o formato deste arquivo como jogo de 3DS.".into()
        }
        "GBA Virtual Console titles are not supported." => {
            "O Azahar não roda títulos do Virtual Console de Game Boy Advance.".into()
        }
        other => other.to_string(),
    }
}

/// Mensagens do `retro_load_game` do Citra (`citra_libretro.cpp` do
/// libretro/citra, revisão a0483e9, `switch (load_result)`) em português;
/// o Citra 2018 (libretro/citra2018, revisão 95e2f06) usa os mesmos textos;
/// outra mensagem passa como veio. A de ROM criptografada continua com um
/// link da wiki do Citra, por isso a comparação pelo começo. Sem as chaves
/// AES, o Citra recusa uma ROM criptografada com a mesma mensagem de um
/// arquivo que não é jogo ("Failed to determine system mode!", depois de
/// registrar "Secure1 KeyX missing"), então essa tradução cobre os dois.
fn citra_load_message(msg: &str) -> String {
    if msg.starts_with("The game that you are trying to load must be decrypted") {
        return "Esta ROM de 3DS está criptografada. O Citra só abre ROMs descriptografadas."
            .into();
    }
    match msg {
        "Error while loading ROM: The ROM format is not supported."
        | "Failed to obtain loader for specified ROM!" => {
            "O Citra não reconhece o formato deste arquivo como jogo de 3DS.".into()
        }
        "Failed to determine system mode!" => {
            "O Citra não conseguiu abrir este arquivo: não é um jogo de 3DS ou é uma ROM \
             criptografada (o Citra só abre ROMs descriptografadas)."
                .into()
        }
        "Failed to load ROM!" => "O Citra não conseguiu carregar este jogo de 3DS.".into(),
        "Error loading the specified application as it is GBA Virtual Console" => {
            "O Citra não roda títulos do Virtual Console de Game Boy Advance.".into()
        }
        other => other.to_string(),
    }
}

/// Os 4 primeiros bytes de um WAD do Doom: `IWAD` (jogo base) ou `PWAD` (mod).
fn wad_kind(path: &Path) -> Option<[u8; 4]> {
    use std::io::Read;

    let mut magic = [0u8; 4];
    std::fs::File::open(path)
        .ok()?
        .read_exact(&mut magic)
        .ok()?;
    matches!(&magic, b"IWAD" | b"PWAD").then_some(magic)
}

/// Comportamento observado no core-host com o `uzdoom_libretro` do buildbot
/// (2026-12-12), não conferido na fonte (o port não está publicado num
/// endereço legível). Sem achar um IWAD, o motor pede
/// `RETRO_ENVIRONMENT_SHUTDOWN`, que o ReEmu não atende, e a tela fica
/// preta. Um PWAD (mod) usa o IWAD da mesma pasta. O `uzdoom.pk3` vem
/// embutido na DLL.
fn validate_uzdoom_content(path: &Path) -> Result<(), CoreLoadError> {
    let is_wad = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ["wad", "iwad", "pwad"]
                .iter()
                .any(|e| ext.eq_ignore_ascii_case(e))
        });
    if !is_wad {
        return Ok(());
    }
    match wad_kind(path) {
        None => Err(CoreLoadError::LoadFailed(
            "Este arquivo não é um WAD do Doom (o cabeçalho IWAD ou PWAD não confere).".into(),
        )),
        Some(magic) if &magic == b"IWAD" => Ok(()),
        Some(_) => {
            let has_iwad = path
                .parent()
                .and_then(|dir| std::fs::read_dir(dir).ok())
                .is_some_and(|entries| {
                    entries
                        .flatten()
                        .any(|entry| wad_kind(&entry.path()).is_some_and(|m| &m == b"IWAD"))
                });
            if has_iwad {
                Ok(())
            } else {
                Err(CoreLoadError::LoadFailed(
                    "Este WAD é um mod (PWAD) e precisa do jogo base na mesma pasta: um IWAD como doom.wad, doom2.wad ou freedoom2.wad.".into(),
                ))
            }
        }
    }
}

fn validate_dirksimple_content(path: &Path, system_dir: &Path) -> Result<(), CoreLoadError> {
    use std::io::Read;

    if !path.extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case("ogv") || ext.eq_ignore_ascii_case("dirksimple")
    }) {
        return Err(CoreLoadError::LoadFailed(
            "O DirkSimple precisa de um vídeo Ogg Theora avulso (.ogv ou .dirksimple). Extraia o vídeo antes de jogar.".into(),
        ));
    }
    let mut header = [0; 4];
    if !std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut header))
        .is_ok_and(|_| &header == b"OggS")
    {
        return Err(CoreLoadError::LoadFailed(
            "O DirkSimple precisa de um vídeo Ogg Theora com áudio Vorbis. Verifique o arquivo selecionado.".into(),
        ));
    }
    let game_id = domain::library::dirksimple_game_id(path).ok_or_else(|| {
        CoreLoadError::LoadFailed(
            "O nome do vídeo precisa identificar o jogo do DirkSimple.".into(),
        )
    })?;
    let data = system_dir.join("DirkSimple/data/games").join(&game_id);
    if !["game.lua", "game.luac"]
        .iter()
        .any(|name| data.join(name).is_file())
    {
        return Err(CoreLoadError::LoadFailed(format!(
            "O DirkSimple não encontrou os dados de '{game_id}' em system/DirkSimple/data/games. Para Dragon's Lair ou Cliff Hanger, use lair.ogv ou cliff.ogv. Para outros jogos, coloque os dados do jogo na pasta com o mesmo nome do vídeo."
        )));
    }
    Ok(())
}

#[async_trait]
impl CoreLoader for DesktopCoreLoader {
    async fn load(
        &self,
        core_id: &CoreId,
        rom_path: &str,
    ) -> Result<Box<dyn LoadedCore>, CoreLoadError> {
        Ok(Box::new(self.load_core(core_id, rom_path).await?))
    }

    async fn unload(&self, core: Box<dyn LoadedCore>) -> Result<(), CoreLoadError> {
        drop(core); // Drop de DesktopCore faz unload_game + deinit + libera guard
        Ok(())
    }

    fn known_render_requirements(&self, core_id: &CoreId) -> Option<CoreRenderRequirements> {
        self.known.lock().unwrap().get(&core_id.0).cloned()
    }
}

fn read_av_info(raw: &RawCore) -> SystemAvInfo {
    let mut av: sys::retro_system_av_info = unsafe { std::mem::zeroed() };
    unsafe { (raw.get_system_av_info)(&mut av) };
    SystemAvInfo {
        geometry: SystemGeometry {
            base_width: av.geometry.base_width,
            base_height: av.geometry.base_height,
            max_width: av.geometry.max_width,
            max_height: av.geometry.max_height,
            aspect_ratio: av.geometry.aspect_ratio,
        },
        timing: SystemTiming {
            fps: av.timing.fps,
            sample_rate: av.timing.sample_rate,
        },
    }
}

/// Mídias que o ReEmu extrai de ZIP e 7z para os computadores japoneses, o
/// Mac 68k, o PC/XT e o Channel F. Os formatos seguem o que cada binário
/// anuncia em `retro_get_system_info`, sem ZIP, sem listas de comando e,
/// no VirtualXT, sem os programas de DOS avulsos (`exe`, `com`). O
/// FreeChaF não anuncia ZIP, e `bin`/`chf` não estão entre as extensões
/// que a extração reconhece sozinha.
fn archive_disk_exts(core_id: &str) -> Option<&'static [&'static str]> {
    match core_id {
        "np2kai_libretro" | "nekop2_libretro" => Some(&[
            "d98", "98d", "fdi", "fdd", "2hd", "tfd", "d88", "88d", "hdm", "xdf", "dup", "hdi",
            "thd", "nhd", "hdd",
        ]),
        "quasi88_libretro" => Some(&["d88", "t88", "cmt"]),
        "x1_libretro" => Some(&["dx1", "2d", "2hd", "tfd", "d88", "88d", "hdm", "xdf", "dup"]),
        "minivmac_libretro" => Some(&["dsk", "img", "hvf"]),
        "virtualxt_libretro" => Some(&["img"]),
        "freechaf_libretro" => Some(&["chf", "bin", "rom"]),
        _ => None,
    }
}

#[cfg(test)]
mod openlara_tests {
    use super::validate_openlara_level;

    fn level(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("reemu-openlara-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn accepts_known_level_magics_at_offset_0_or_4() {
        let mut tr1 = 0x20u32.to_le_bytes().to_vec();
        tr1.extend([0; 4]);
        assert!(validate_openlara_level(&level("LEVEL1.PHD", &tr1)).is_ok());
        let mut psx = vec![0x12, 0x34, 0x56, 0x78];
        psx.extend(0x5641_4270u32.to_le_bytes());
        assert!(validate_openlara_level(&level("LEVEL1.PSX", &psx)).is_ok());
        let mut tr2 = 0x2Du32.to_le_bytes().to_vec();
        tr2.extend([0; 4]);
        assert!(validate_openlara_level(&level("WALL.TR2", &tr2)).is_ok());
    }

    #[test]
    fn rejects_unknown_short_and_archived_content() {
        assert!(validate_openlara_level(&level("LIXO.PHD", b"nao e uma fase")).is_err());
        assert!(validate_openlara_level(&level("CURTO.PHD", &[0x20, 0, 0])).is_err());
        assert!(validate_openlara_level(&level("JOGO.zip", b"PK\x03\x04")).is_err());
    }
}

#[cfg(test)]
mod azahar_tests {
    use super::azahar_load_message;

    #[test]
    fn translates_the_cores_load_messages() {
        let encrypted = "This ROM is encrypted and must be decrypted before use with Azahar.";
        assert!(azahar_load_message(encrypted).contains("criptografada"));
        assert!(azahar_load_message("The ROM format is not supported.").contains("formato"));
        assert!(
            azahar_load_message("Failed to obtain loader for the specified ROM.")
                .contains("formato")
        );
        assert!(azahar_load_message("Failed to load ROM metadata.").contains("formato"));
        assert_eq!(azahar_load_message("outra"), "outra");
    }
}

#[cfg(test)]
mod citra_tests {
    use super::citra_load_message;

    #[test]
    fn translates_the_cores_load_messages() {
        let encrypted = "The game that you are trying to load must be decrypted before being \
                         used with Citra. \n\n For more information on dumping and decrypting \
                         games, please refer to: https://citra-emu.org/wiki/Dumping-Game-Cartridges";
        assert!(citra_load_message(encrypted).contains("criptografada"));
        for format in [
            "Error while loading ROM: The ROM format is not supported.",
            "Failed to obtain loader for specified ROM!",
        ] {
            assert!(citra_load_message(format).contains("formato"), "{format}");
        }
        let mode = citra_load_message("Failed to determine system mode!");
        assert!(mode.contains("não é um jogo de 3DS") && mode.contains("criptografada"));
        assert!(citra_load_message("Failed to load ROM!").contains("carregar"));
        assert!(citra_load_message(
            "Error loading the specified application as it is GBA Virtual Console"
        )
        .contains("Virtual Console"));
        assert_eq!(citra_load_message("outra"), "outra");
    }
}

#[cfg(test)]
mod omicron_tests {
    use super::validate_omicron_setup;

    #[test]
    fn needs_the_player_jar_and_a_java_runtime() {
        let dir = std::env::temp_dir().join(format!("reemu-omicron-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("omicron")).unwrap();
        let java = || Some(std::ffi::OsString::from("/opt/jdk"));
        let err = validate_omicron_setup(&dir, java())
            .unwrap_err()
            .to_string();
        assert!(err.contains("omicron.jar"), "{err}");
        std::fs::write(dir.join("omicron").join("omicron.jar"), b"PK").unwrap();
        assert!(validate_omicron_setup(&dir, java()).is_ok());
        if !std::path::Path::new("/usr/bin/java").exists() {
            let err = validate_omicron_setup(&dir, None).unwrap_err().to_string();
            assert!(err.contains("Java"), "{err}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod powdertoy_tests {
    use super::validate_powdertoy_save;

    #[test]
    fn accepts_only_save_headers_the_port_reads() {
        let dir = std::env::temp_dir().join(format!("reemu-powdertoy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let check = |name: &str, bytes: &[u8]| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            validate_powdertoy_save(&path).is_ok()
        };
        assert!(check("ops.cps", b"OPS1\x5c\x04\x99\x60\x05\0\0\0BZh91AY"));
        assert!(check("antigo.cps", b"fuC\0\0\0\0\0\0\0\0\0\0\0\0\0"));
        assert!(!check("nova.cps", b"OPS2\x5c\x04\x99\x60\x05\0\0\0BZh91AY"));
        assert!(!check("curto.cps", b"OPS1"));
        assert!(!check("lixo.cps", b"nao e um save do TPT"));
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod doukutsu_rs_tests {
    use super::validate_doukutsu_rs_content;

    #[test]
    fn needs_the_data_folder_next_to_the_executable() {
        let dir = std::env::temp_dir().join(format!("reemu-doukutsu-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("Doukutsu.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        assert!(validate_doukutsu_rs_content(&exe).is_err());
        std::fs::create_dir_all(dir.join("data")).unwrap();
        assert!(validate_doukutsu_rs_content(&exe).is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod vircon32_tests {
    use super::validate_vircon32_cartridge;

    #[test]
    fn accepts_only_files_signed_as_cartridges() {
        let dir = std::env::temp_dir().join(format!("reemu-vircon32-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cart = dir.join("jogo.v32");
        std::fs::write(&cart, b"V32-CART\x01\0\0\0").unwrap();
        assert!(validate_vircon32_cartridge(&cart).is_ok());
        let bios = dir.join("bios.v32");
        std::fs::write(&bios, b"V32-BIOS\x01\0\0\0").unwrap();
        assert!(validate_vircon32_cartridge(&bios).is_err());
        let short = dir.join("curto.v32");
        std::fs::write(&short, b"V32").unwrap();
        assert!(validate_vircon32_cartridge(&short).is_err());
    }
}

#[cfg(test)]
mod uzdoom_tests {
    use super::validate_uzdoom_content;

    fn game_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("reemu-uzdoom-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn pcee2_gets_native_separators_on_windows() {
        let path = "E:/roms/ps2/Viewtiful Joe (USA).chd";
        let got = super::native_content_path("pcee2_libretro", path);
        if cfg!(windows) {
            assert_eq!(got, r"E:\roms\ps2\Viewtiful Joe (USA).chd");
        } else {
            assert_eq!(got, path);
        }
        // os outros cores recebem o caminho como veio
        assert_eq!(super::native_content_path("pcsx2_libretro", path), path);
    }

    fn wad(path: &std::path::Path, magic: &[u8; 4]) {
        let mut data = magic.to_vec();
        data.extend(0i32.to_le_bytes());
        data.extend(12i32.to_le_bytes());
        std::fs::write(path, data).unwrap();
    }

    #[test]
    fn accepts_an_iwad_and_a_pwad_beside_one() {
        let dir = game_dir("ok");
        wad(&dir.join("freedoom2.wad"), b"IWAD");
        wad(&dir.join("mod.wad"), b"PWAD");
        assert!(validate_uzdoom_content(&dir.join("freedoom2.wad")).is_ok());
        assert!(validate_uzdoom_content(&dir.join("mod.wad")).is_ok());
    }

    #[test]
    fn rejects_a_bad_wad_and_a_pwad_alone() {
        let dir = game_dir("ruim");
        std::fs::write(dir.join("junk.wad"), b"nao e um wad").unwrap();
        wad(&dir.join("mod.wad"), b"PWAD");
        assert!(validate_uzdoom_content(&dir.join("junk.wad")).is_err());
        assert!(validate_uzdoom_content(&dir.join("mod.wad")).is_err());
    }
}

#[cfg(test)]
mod eduke32_tests {
    use super::{validate_eduke32_content, GRP_MAGIC};
    use std::io::Write;

    fn game_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("reemu-eduke32-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn grp(path: &std::path::Path, names: &[&str]) {
        let mut data = GRP_MAGIC.to_vec();
        data.extend((names.len() as u32).to_le_bytes());
        for name in names {
            let mut entry = [0u8; 16];
            entry[..name.len()].copy_from_slice(name.as_bytes());
            entry[12..].copy_from_slice(&1u32.to_le_bytes());
            data.extend(entry);
        }
        data.extend(std::iter::repeat_n(b'x', names.len()));
        std::fs::write(path, data).unwrap();
    }

    #[test]
    fn accepts_the_base_grp_or_its_files_spread_over_the_folder() {
        let dir = game_dir("grp");
        grp(
            &dir.join("DUKE3D.GRP"),
            &["GAME.CON", "PALETTE.DAT", "TILES000.ART"],
        );
        assert!(validate_eduke32_content(&dir.join("DUKE3D.GRP")).is_ok());
        // Um mod em ZIP ao lado do GRP base usa os arquivos dele.
        let mut zip = zip::ZipWriter::new(std::fs::File::create(dir.join("mod.zip")).unwrap());
        zip.start_file("USER.CON", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"// mod").unwrap();
        zip.finish().unwrap();
        assert!(validate_eduke32_content(&dir.join("mod.zip")).is_ok());

        let dir = game_dir("solto");
        std::fs::write(dir.join("game.con"), b"// solto").unwrap();
        let mut zip = zip::ZipWriter::new(std::fs::File::create(dir.join("dados.pk3")).unwrap());
        zip.start_file("PALETTE.DAT", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"paleta").unwrap();
        zip.finish().unwrap();
        assert!(validate_eduke32_content(&dir.join("game.con")).is_ok());
    }

    #[test]
    fn rejects_a_bad_grp_and_a_folder_without_game_con_or_palette() {
        let dir = game_dir("ruim");
        std::fs::write(dir.join("JUNK.GRP"), b"nao e um grp do Build").unwrap();
        assert!(validate_eduke32_content(&dir.join("JUNK.GRP")).is_err());

        let dir = game_dir("vazio");
        grp(&dir.join("EMPTY.GRP"), &[]);
        assert!(validate_eduke32_content(&dir.join("EMPTY.GRP")).is_err());

        let dir = game_dir("sem-paleta");
        grp(&dir.join("CON.GRP"), &["GAME.CON"]);
        assert!(validate_eduke32_content(&dir.join("CON.GRP")).is_err());
    }
}

#[cfg(test)]
mod boom3_tests {
    use super::validate_boom3_content;
    use std::io::Write;

    fn game_dir(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("reemu-boom3-{}-{name}", std::process::id()));
        let base = root.join("base");
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    fn pk4(path: &std::path::Path, entry: &str) {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        zip.start_file(entry, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"// teste").unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn accepts_default_cfg_in_any_pk4_of_the_folder_or_in_demo() {
        let base = game_dir("pk4");
        pk4(&base.join("pak000.pk4"), "textures/a.tga");
        pk4(&base.join("pak002.pk4"), "default.cfg");
        assert!(validate_boom3_content(&base.join("pak000.pk4")).is_ok());

        let base = game_dir("demo");
        pk4(&base.join("pak000.pk4"), "textures/a.tga");
        let demo = base.parent().unwrap().join("demo");
        std::fs::create_dir_all(&demo).unwrap();
        pk4(&demo.join("demo00.pk4"), "default.cfg");
        assert!(validate_boom3_content(&base.join("pak000.pk4")).is_ok());
    }

    #[test]
    fn rejects_a_folder_without_default_cfg() {
        let base = game_dir("vazio");
        std::fs::write(base.join("pak000.pk4"), b"nao e um pk4").unwrap();
        pk4(&base.join("pak001.pk4"), "textures/a.tga");
        assert!(validate_boom3_content(&base.join("pak000.pk4")).is_err());
    }
}
