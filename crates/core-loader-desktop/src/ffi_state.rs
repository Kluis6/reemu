//! Estado global do frontend + callbacks `extern "C"` que o core chama.
//!
//! Os callbacks libretro (`retro_video_refresh_t`, `retro_environment_t`,
//! ...) NÃO recebem ponteiro de contexto do usuário — a única forma de
//! rotear os dados é estado global. Por isso o loader impõe **um core por
//! processo** (`acquire`/`CoreGuard`).
//!
//! Acesso serializado: os callbacks só disparam de dentro de `retro_run`
//! (ou `retro_load_game`), sempre na thread que dirige o core, e o
//! consumidor (`DesktopCore::next_frame`) nunca segura o lock enquanto
//! chama `retro_run`. O `Mutex` é basicamente livre de contenção.

use crate::coreopts::{self, CoreOption};
use crate::sys;
use crate::vk_sys;
use domain::core_loader::{ControllerTypeChoice, CoreLoadError};
use domain::frame_source::SoftwarePixelFormat;
use std::collections::HashMap;
use std::ffi::CString;
use std::os::raw::{c_char, c_int, c_uint, c_void};
use std::path::Path;
use std::sync::Mutex;

pub(crate) struct RawFrame {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// bytes por linha, já sem padding (repackado no callback).
    pub pitch: u32,
    pub format: SoftwarePixelFormat,
}

#[derive(Clone, Copy)]
pub(crate) struct HwRenderRequest {
    pub context_type: c_uint,
    pub version_major: u32,
    pub version_minor: u32,
    pub depth: bool,
    pub stencil: bool,
    /// O core desenha com origem bottom-left (default GL). Se `false`, ele já
    /// entrega top-left.
    pub bottom_left_origin: bool,
    /// Callbacks do core: chamados por nós após criar/antes de destruir o
    /// contexto GL.
    pub context_reset: sys::retro_hw_context_reset_t,
    pub context_destroy: sys::retro_hw_context_reset_t,
}

/// Descritor copiado de `RETRO_ENVIRONMENT_SET_MEMORY_MAPS` (`libretro.h`:
/// "The frontend must maintain its own copy of this object and its contents,
/// including strings and nested objects").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryDescriptor {
    pub flags: u64,
    /// Endereço do buffer no processo do host (`0` = nulo), válido enquanto o
    /// core estiver carregado.
    pub ptr: usize,
    pub offset: usize,
    pub start: usize,
    pub select: usize,
    pub disconnect: usize,
    pub len: usize,
    pub addrspace: Option<String>,
}

pub(crate) struct FrontendState {
    pub pixel_format: SoftwarePixelFormat,
    pub system_dir: CString,
    pub save_dir: CString,
    core_assets_dir: CString,
    pub hw_render: Option<HwRenderRequest>,
    /// Id do FBO GL que o core deve renderizar (`get_current_framebuffer`).
    /// `Some` só depois que o `loader` cria o contexto GL.
    pub hw_fbo: Option<u32>,
    /// `retro_hw_render_context_negotiation_interface_vulkan*` do core
    /// (`SET_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE`). `usize` cru pra ser
    /// `Send`; memória é `static` do core (viva pelo processo). Etapa 12.
    pub vk_negotiation: Option<usize>,
    /// `retro_hw_render_interface_vulkan*` que publicamos — o
    /// `loader::setup_vk_context` seta antes do `context_reset`, o core lê em
    /// `GET_HW_RENDER_INTERFACE`. `usize` cru; aponta pro `Box<VkFrameBridge>`
    /// do `DesktopCore` (vivo enquanto o core estiver carregado).
    pub vk_interface_ptr: Option<usize>,
    /// `retro_hw_render_interface_d3d11*` que publicamos (Fase 1 do
    /// Direct3D): `loader::setup_d3d11_context` seta antes do `context_reset`.
    pub d3d_interface_ptr: Option<usize>,
    /// `GET_PREFERRED_HW_RENDER` responde Vulkan: na rota in-process
    /// (`DesktopCoreLoader::vulkan_only`) ou com `REEMU_HW=vulkan`.
    pub prefer_vulkan: bool,
    /// Responde v2 à `GET_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_SUPPORT`
    /// do Vulkan: só com o core Vulkan no processo filho (C3), onde
    /// `VkContext::from_core_negotiation` sabe usar o `create_device2`.
    pub vk_negotiation_v2: bool,
    /// Frame headless (re-simulação do rollback): vídeo e áudio não copiam nada
    /// e `GET_AUDIO_VIDEO_ENABLE` responde 0 pro core pular esse trabalho.
    pub headless: bool,
    /// Dimensão (`w`, `h`) do último frame de HW render — o core só passa isso
    /// no `video_refresh` com `data == RETRO_HW_FRAME_BUFFER_VALID`.
    pub hw_frame: Option<(u32, u32)>,
    /// Rotação da tela pedida via `SET_ROTATION` (0/90/180/270°, anti-horário).
    pub rotation_degrees: u16,
    /// Quirks de serialização que o core informou (`SET_SERIALIZATION_QUIRKS`,
    /// bits em `domain::core_loader::serialization_quirk`); 0 = nenhum.
    pub serialization_quirks: u64,
    /// O que responder em `GET_SAVESTATE_CONTEXT`. Hoje sempre `NORMAL` (save
    /// state em disco); o rewind (doc 17) usa `RUNAHEAD_SAME_INSTANCE`.
    pub savestate_context: c_int,
    /// `(fps, sample_rate)` novos pedidos pelo core em runtime via
    /// `SET_SYSTEM_AV_INFO` — a thread do core drena e reconfigura o pacing e o
    /// resampler. `parallel_n64` faz isso logo após o load (32040 → ~26807 Hz).
    pub av_update: Option<(f64, f64)>,
    /// Geometria nova pedida em runtime (`SET_GEOMETRY`, ou a `geometry` de
    /// um `SET_SYSTEM_AV_INFO`): `(base_width, base_height, aspect_ratio)`.
    /// O `DesktopCore` aplica antes de montar o próximo quadro — é o que leva
    /// a proporção nova até a tela (libretro.h: `SET_GEOMETRY` é o caminho
    /// indicado pra mudar a proporção sem reiniciar o vídeo).
    pub geometry_update: Option<(u32, u32, f32)>,
    pub frame_time: Option<sys::retro_frame_time_callback>,
    /// `SET_AUDIO_CALLBACK`: o `DesktopCore` liga o estado e chama o
    /// callback uma vez depois de cada `retro_run`.
    pub audio_callback: Option<sys::retro_audio_callback>,
    /// `SET_KEYBOARD_CALLBACK` (`libretro.h`, comando 12): callback de teclado
    /// físico registrado pelo core (ex.: Frotz, MojoZork, computadores retrô).
    pub keyboard_callback: sys::retro_keyboard_event_t,
    /// Captura opt-in de mensagens emitidas em `retro_load_game`.
    pub load_message: Option<String>,
    /// Portas declaradas pelo core em `SET_CONTROLLER_INFO` (0 = não
    /// declarou). O loader liga um `RETRO_DEVICE_JOYPAD` em cada uma depois
    /// do `retro_load_game`, como o RetroArch.
    pub controller_ports: u32,
    /// Subtipos anunciados por porta (até 4 portas) em `SET_CONTROLLER_INFO`.
    pub controller_types: Vec<Vec<ControllerTypeChoice>>,
    /// Dispositivo selecionado atualmente em cada porta (`0..4`).
    pub port_devices: [u32; 4],
    /// Callbacks de controle multidisco (`SET_DISK_CONTROL_INTERFACE` / `_EXT_INTERFACE`).
    pub disk_control: Option<sys::retro_disk_control_ext_callback>,
    pub last_frame: Option<RawFrame>,
    /// Buffer de um frame já consumido, devolvido por
    /// `DesktopCore::recycle_frame_buffer` — o próximo `video_refresh_cb`
    /// reusa em vez de alocar um `Vec` novo por quadro.
    pub spare_frame: Vec<u8>,
    pub had_new_frame: bool,
    /// PCM interleaved estéreo i16 acumulado desde o último drain.
    pub audio: Vec<i16>,
    pub save_pending: bool,
    /// Schema de core options declarado pelo core (`SET_VARIABLES`/`SET_CORE_OPTIONS*`).
    pub core_options: Vec<CoreOption>,
    /// Valor atual de cada opção (`key -> value`). Semeado dos valores
    /// pendentes (DB) e depois de cada `install_core_options`.
    pub option_values: HashMap<String, String>,
    /// O core deve reler as opções no próximo `GET_VARIABLE_UPDATE`.
    pub options_dirty: bool,
    /// Opções que o PRÓPRIO core trocou (`SET_VARIABLE`), ainda não
    /// entregues ao frontend pra guardar (`take_core_set_options`).
    pub core_set_options: Vec<(String, String)>,
    /// `retro_game_info_ext` do load em andamento (`GET_GAME_INFO_EXT` só
    /// vale dentro do `retro_load_game`); `None` fora dele.
    pub game_info_ext: Option<GameInfoExt>,
    /// `SET_CONTENT_INFO_OVERRIDE`: extensão (minúscula) → (`need_fullpath`,
    /// `persistent_data`). Só a 1ª ocorrência de cada extensão vale.
    pub content_overrides: Vec<(String, bool, bool)>,
    /// Regiões declaradas pelo core em `RETRO_ENVIRONMENT_SET_MEMORY_MAPS`.
    pub memory_descriptors: Vec<MemoryDescriptor>,
    /// `CString` viva por chave, pro ponteiro que devolvemos em `GET_VARIABLE`
    /// continuar válido até o valor mudar.
    option_value_cache: HashMap<String, CString>,
    /// Estado de vibração por porta (`0..4`): `(strong, weak)` do `RETRO_ENVIRONMENT_GET_RUMBLE_INTERFACE`.
    pub rumble_ports: [(u16, u16); 4],
    /// Marca portas cuja vibração mudou desde o último `take_rumble_updates`.
    pub rumble_dirty: [bool; 4],
}

impl FrontendState {
    fn new(system_dir: &Path, save_dir: &Path, core_assets_dir: &Path) -> Self {
        let to_c = |p: &Path| {
            CString::new(p.to_string_lossy().into_owned().into_bytes())
                .unwrap_or_else(|_| CString::new("").unwrap())
        };
        FrontendState {
            pixel_format: SoftwarePixelFormat::Rgb1555, // default libretro
            system_dir: to_c(system_dir),
            save_dir: to_c(save_dir),
            core_assets_dir: to_c(core_assets_dir),
            hw_render: None,
            hw_fbo: None,
            vk_negotiation: None,
            vk_negotiation_v2: false,
            vk_interface_ptr: None,
            d3d_interface_ptr: None,
            headless: false,
            prefer_vulkan: matches!(
                std::env::var("REEMU_HW")
                    .map(|v| v.trim().to_ascii_lowercase())
                    .as_deref(),
                Ok("vulkan") | Ok("vk")
            ),
            hw_frame: None,
            rotation_degrees: 0,
            serialization_quirks: 0,
            savestate_context: sys::RETRO_SAVESTATE_CONTEXT_NORMAL,
            av_update: None,
            geometry_update: None,
            frame_time: None,
            audio_callback: None,
            keyboard_callback: None,
            load_message: None,
            controller_ports: 0,
            controller_types: Vec::new(),
            port_devices: [sys::RETRO_DEVICE_JOYPAD; 4],
            disk_control: None,
            last_frame: None,
            spare_frame: Vec::new(),
            had_new_frame: false,
            audio: Vec::new(),
            save_pending: false,
            core_options: Vec::new(),
            option_values: coreopts::take_pending_core_option_values(),
            options_dirty: false,
            core_set_options: Vec::new(),
            game_info_ext: None,
            content_overrides: Vec::new(),
            memory_descriptors: Vec::new(),
            option_value_cache: HashMap::new(),
            rumble_ports: [(0, 0); 4],
            rumble_dirty: [false; 4],
        }
    }

    /// Instala o schema declarado pelo core. Mantém valores já escolhidos que
    /// ainda são válidos; um pré-setado que não bate exato tenta casar
    /// case-insensitive (ex.: "disabled" vs "Disabled" entre versões de core);
    /// o resto cai no default.
    pub(crate) fn install_core_options(&mut self, mut opts: Vec<CoreOption>) {
        coreopts::apply_frontend_defaults(&mut opts);
        for o in &opts {
            let cur = self
                .option_values
                .entry(o.key.clone())
                .or_insert_with(|| o.default.clone());
            if !o.values.contains(cur) {
                if let Some(m) = o.values.iter().find(|v| v.eq_ignore_ascii_case(cur)) {
                    log::info!("core option '{}': '{}' → '{}' (case)", o.key, cur, m);
                    *cur = m.clone();
                } else {
                    log::warn!(
                        "core option '{}': valor '{}' inválido — opções: {:?}; caindo pro default '{}'",
                        o.key,
                        cur,
                        o.values,
                        o.default
                    );
                    *cur = o.default.clone();
                }
            }
        }
        self.core_options = opts;
        self.options_dirty = true;
        self.option_value_cache.clear();
    }

    pub(crate) fn set_option_value(&mut self, key: &str, value: &str) -> bool {
        let valid = self
            .core_options
            .iter()
            .find(|o| o.key == key)
            .is_some_and(|o| o.values.iter().any(|v| v == value));
        if !valid {
            return false;
        }
        self.option_values
            .insert(key.to_string(), value.to_string());
        self.option_value_cache.remove(key);
        self.options_dirty = true;
        true
    }

    /// Ponteiro estável pro valor atual de `key` (ou nulo se não existe).
    fn option_ptr(&mut self, key: &str) -> *const c_char {
        let Some(val) = self.option_values.get(key).cloned() else {
            return std::ptr::null();
        };
        self.option_value_cache
            .entry(key.to_string())
            .or_insert_with(|| CString::new(val).unwrap_or_default())
            .as_ptr()
    }
}

static STATE: Mutex<Option<FrontendState>> = Mutex::new(None);

/// Registro dos pedidos de renderização do core (preferência, `SET_HW_RENDER`,
/// negociação e interface), para a sondagem de Direct3D da Fase 0
/// (docs/ai-context/24). Fica fora de `STATE` para sobreviver a um load que
/// falha; o `reemu-core-host --run` lê com [`take_hw_trace`].
static HW_TRACE: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn hw_trace(event: String) {
    if let Ok(mut trace) = HW_TRACE.lock() {
        trace.push(event);
    }
}

/// Esvazia e devolve o registro dos pedidos de renderização.
pub fn take_hw_trace() -> Vec<String> {
    HW_TRACE
        .lock()
        .map(|mut t| std::mem::take(&mut *t))
        .unwrap_or_default()
}

/// Preferência forçada por `REEMU_HW=d3d11|d3d12`, só para a sondagem: o
/// ReEmu ainda não renderiza em Direct3D, então `SET_HW_RENDER` recusa o
/// pedido e o core decide se cai em outra API (`libretro.h`,
/// `GET_PREFERRED_HW_RENDER` e `SET_HW_RENDER`).
fn preferred_override() -> Option<c_uint> {
    match std::env::var("REEMU_HW")
        .ok()?
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "d3d11" => Some(sys::RETRO_HW_CONTEXT_D3D11),
        "d3d12" => Some(sys::RETRO_HW_CONTEXT_D3D12),
        _ => None,
    }
}

/// Direct3D 11 só quando a sessão o escolheu (`REEMU_HW=d3d11`, Fase 1 do
/// plano 24) e no Windows. `RETRO_HW_CONTEXT_D3D11` é também o alias
/// `RETRO_HW_CONTEXT_DIRECT3D`, que escolhe a versão por `version_major`:
/// só a 11 tem interface aqui.
fn d3d11_accepted(st: &FrontendState, cb: &sys::retro_hw_render_callback) -> bool {
    cfg!(windows)
        && cb.context_type == sys::RETRO_HW_CONTEXT_D3D11
        && cb.version_major == 11
        && (preferred_override() == Some(sys::RETRO_HW_CONTEXT_D3D11)
            || D3D11_BY_OPTION
                .iter()
                .any(|(k, v)| st.option_values.get(*k).is_some_and(|o| o == v)))
}

/// Cores cuja opção escolhe o renderizador e que já passaram nos critérios
/// do plano 24 com D3D11. Os outros entram um por vez na Fase 2.
const D3D11_BY_OPTION: &[(&str, &str)] = &[
    ("ppsspp_backend", "d3d11"),
    // SwanStation: v1, quadro `R8G8B8A8_UNORM` no slot 0 do pixel shader
    // (`LibretroD3D11HostDisplay::Render` em `src/core/gpu_hw_d3d11.cpp`).
    ("swanstation_GPU_Renderer", "D3D11"),
    // ParaLLEl PS2: interface v2 (`set_texture`), negociada em
    // `gs_d3d11_negotiate_hw_interface` (`GSDevice11.c`), num device 11_0
    // (`d3d11_context::cap_feature_level_11_0`).
    ("pcsx2_renderer", "D3D11"),
    // Flycast, Dolphin e ParaLLEl DC: a opção do app
    // (`core_catalog::APP_RENDERER_OPTION`), respondida também em
    // `GET_PREFERRED_HW_RENDER`. O ParaLLEl DC negocia a v2
    // (`set_dx11_hw_render` em `core/libretro/libretro.c`).
    (APP_RENDERER_OPTION, "d3d11"),
];

/// Direct3D 12 só quando a sessão o escolheu (`REEMU_HW=d3d12`, Fase 3 do
/// plano 24) e no Windows.
fn d3d12_accepted(st: &FrontendState, cb: &sys::retro_hw_render_callback) -> bool {
    cfg!(windows)
        && cb.context_type == sys::RETRO_HW_CONTEXT_D3D12
        && (preferred_override() == Some(sys::RETRO_HW_CONTEXT_D3D12)
            || D3D12_BY_OPTION
                .iter()
                .any(|(k, v)| st.option_values.get(*k).is_some_and(|o| o == v)))
}

/// Cores cuja opção escolhe o D3D12 e que já passaram nos critérios do plano
/// 24 (Fase 4).
const D3D12_BY_OPTION: &[(&str, &str)] = &[
    // Dolphin e ParaLLEl DC: a opção do app
    // (`core_catalog::APP_RENDERER_OPTION`), respondida em
    // `GET_PREFERRED_HW_RENDER`. O Dolphin só tem a interface v1
    // (`DolphinLibretro/Video.cpp`); o ParaLLEl DC negocia a v2, com fence
    // (`set_dx12_hw_render` em `core/libretro/libretro.c`).
    (APP_RENDERER_OPTION, "d3d12"),
    // ParaLLEl PS2: na v1 passa a textura ao `required_state`, executa a
    // lista e chama `set_texture` (`d12_dev_present_rect` em `GSDevice12.c`
    // do `libretro/parallel-ps2`); sem resposta à negociação do D3D12 ele
    // fica na v1 (`gs_d3d12_negotiate_hw_interface`).
    ("pcsx2_renderer", "D3D12"),
];

/// `core_catalog::APP_RENDERER_OPTION`: a API escolhida no app para os cores
/// que perguntam (`GET_PREFERRED_HW_RENDER`).
const APP_RENDERER_OPTION: &str = "reemu_renderer";

fn is_direct3d(context_type: c_uint) -> bool {
    matches!(
        context_type,
        sys::RETRO_HW_CONTEXT_D3D11
            | sys::RETRO_HW_CONTEXT_D3D10
            | sys::RETRO_HW_CONTEXT_D3D12
            | sys::RETRO_HW_CONTEXT_D3D9
    )
}
static MEMORY_MAP_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn lock() -> std::sync::MutexGuard<'static, Option<FrontendState>> {
    STATE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Geração monotônica de `RETRO_ENVIRONMENT_SET_MEMORY_MAPS` na partida atual.
pub fn memory_map_generation() -> u64 {
    MEMORY_MAP_GEN.load(std::sync::atomic::Ordering::Acquire)
}

/// Quirks de serialização do core carregado (0 sem core ou sem quirks) — o
/// processo do core manda ao app (`ToParent::SerializationQuirks`).
pub fn serialization_quirks() -> u64 {
    lock().as_ref().map_or(0, |st| st.serialization_quirks)
}

/// Cópia dos descritores de memória declarados pelo core carregado em
/// `RETRO_ENVIRONMENT_SET_MEMORY_MAPS` (vazio se o core não declarou).
pub fn memory_descriptors() -> Vec<MemoryDescriptor> {
    lock()
        .as_ref()
        .map_or_else(Vec::new, |st| st.memory_descriptors.clone())
}

/// Guarda que representa "há um core carregado". Enquanto viver, um novo
/// `acquire` falha. Ao dropar, zera o estado global.
pub(crate) struct CoreGuard {
    _private: (),
}

impl Drop for CoreGuard {
    fn drop(&mut self) {
        *lock() = None;
        MEMORY_MAP_GEN.store(0, std::sync::atomic::Ordering::Release);
        // Zera o input global — senão um botão/eixo segurado no fim de um jogo
        // vaza pro próximo core carregado.
        crate::input::retropad().clear();
        crate::input::analog().clear();
        crate::input::pointer().clear();
    }
}

pub(crate) fn acquire(
    system_dir: &Path,
    save_dir: &Path,
    core_assets_dir: &Path,
) -> Result<CoreGuard, CoreLoadError> {
    let mut g = lock();
    if g.is_some() {
        return Err(CoreLoadError::LoadFailed(
            "já há um core carregado neste processo (libretro é um-por-processo)".into(),
        ));
    }
    *g = Some(FrontendState::new(system_dir, save_dir, core_assets_dir));
    MEMORY_MAP_GEN.store(0, std::sync::atomic::Ordering::Release);
    crate::input::retropad().clear();
    crate::input::analog().clear();
    crate::input::pointer().clear();
    Ok(CoreGuard { _private: () })
}

// ---------------------------------------------------------------------------
// Callbacks extern "C"
// ---------------------------------------------------------------------------

/// Portas (bit N = porta N) em que a vibração chega a algum lugar: hoje, um
/// convidado de assento ao vivo naquela porta. O app manda a cada quadro, junto
/// do controle (`PortInput::rumble`).
static RUMBLE_PORTS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Marca as portas com destino de vibração (bit N = porta N). O
/// `set_rumble_state` responde `true` só nelas, como pede o `libretro.h`
/// ("If the controller doesn't support rumble, will return false").
pub fn set_rumble_ports(mask: u8) {
    RUMBLE_PORTS.store(mask, std::sync::atomic::Ordering::Release);
}

unsafe extern "C" fn set_rumble_state_cb(port: c_uint, effect: c_uint, strength: u16) -> bool {
    let idx = port as usize;
    if idx >= 4 {
        return false;
    }
    let mut guard = lock();
    let Some(st) = guard.as_mut() else {
        return false;
    };
    let entry = &mut st.rumble_ports[idx];
    let prev = *entry;
    match effect {
        sys::RETRO_RUMBLE_STRONG => entry.0 = strength,
        sys::RETRO_RUMBLE_WEAK => entry.1 = strength,
        _ => return false,
    }
    if *entry != prev {
        st.rumble_dirty[idx] = true;
    }
    // O estado fica guardado mesmo sem destino, mas o core só ouve `true`
    // onde a vibração é atendida.
    RUMBLE_PORTS.load(std::sync::atomic::Ordering::Acquire) & (1 << idx) != 0
}

/// Recolhe as portas cuja vibração mudou desde a última chamada:
/// `(porta, forte, fraco)`.
pub(crate) fn take_rumble() -> Vec<(u8, u16, u16)> {
    let mut guard = lock();
    let Some(st) = guard.as_mut() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for port in 0..4 {
        if std::mem::take(&mut st.rumble_dirty[port]) {
            let (strong, weak) = st.rumble_ports[port];
            out.push((port as u8, strong, weak));
        }
    }
    out
}

/// Marca para reenvio as portas com motor ligado. A pausa manda zero ao
/// convidado sem mexer no estado do core; ao retomar, o core pode repetir o
/// mesmo valor, que não conta como mudança, e o convidado ficaria parado.
pub(crate) fn resend_rumble() {
    let mut guard = lock();
    let Some(st) = guard.as_mut() else {
        return;
    };
    for port in 0..4 {
        if st.rumble_ports[port] != (0, 0) {
            st.rumble_dirty[port] = true;
        }
    }
}

pub(crate) unsafe extern "C" fn environment_cb(cmd: c_uint, data: *mut c_void) -> bool {
    let mut guard = lock();
    let Some(st) = guard.as_mut() else {
        return false;
    };

    match cmd {
        sys::RETRO_ENVIRONMENT_GET_CAN_DUPE => {
            if !data.is_null() {
                *(data as *mut bool) = true;
            }
            true
        }
        // Suportado: o `input_state_cb` responde `RETRO_DEVICE_ID_JOYPAD_MASK`
        // com todos os botões de uma vez (uma chamada por porta em vez de 16).
        // A doc diz que o ponteiro é ignorado; alguns cores passam um `bool*`
        // mesmo assim, então marcamos `true` nele quando vem.
        // `struct retro_log_callback { retro_log_printf_t log; }`. Tem que
        // existir: cores como o VBA-M chamam `log_cb` sem checar se é nulo
        // depois de outras perguntas (ex.: GET_INPUT_BITMASKS) — sem isto
        // o `retro_init` dele caía com ponteiro nulo.
        sys::RETRO_ENVIRONMENT_GET_LOG_INTERFACE => {
            if data.is_null() {
                return false;
            }
            *(data as *mut *const c_void) = reemu_log_printf as *const c_void;
            true
        }
        // VFS v3 sobre `std::fs` (ver `vfs.rs`).
        sys::RETRO_ENVIRONMENT_GET_VFS_INTERFACE => crate::vfs::get_interface(data),
        sys::RETRO_ENVIRONMENT_GET_AUDIO_VIDEO_ENABLE => {
            if !data.is_null() {
                // Bit 0 = vídeo, bit 1 = áudio.
                *(data as *mut c_int) = if st.headless { 0 } else { 3 };
            }
            true
        }
        sys::RETRO_ENVIRONMENT_GET_RUMBLE_INTERFACE => {
            if data.is_null() {
                return false;
            }
            (*(data as *mut sys::retro_rumble_interface)).set_rumble_state =
                Some(set_rumble_state_cb);
            true
        }
        sys::RETRO_ENVIRONMENT_GET_INPUT_BITMASKS => {
            if !data.is_null() {
                *(data as *mut bool) = true;
            }
            true
        }
        sys::RETRO_ENVIRONMENT_SET_PIXEL_FORMAT => {
            if data.is_null() {
                return false;
            }
            match *(data as *const c_uint) {
                sys::RETRO_PIXEL_FORMAT_0RGB1555 => st.pixel_format = SoftwarePixelFormat::Rgb1555,
                sys::RETRO_PIXEL_FORMAT_XRGB8888 => st.pixel_format = SoftwarePixelFormat::Xrgb8888,
                sys::RETRO_PIXEL_FORMAT_RGB565 => st.pixel_format = SoftwarePixelFormat::Rgb565,
                _ => return false,
            }
            true
        }
        sys::RETRO_ENVIRONMENT_GET_SYSTEM_DIRECTORY => {
            if data.is_null() {
                return false;
            }
            *(data as *mut *const c_char) = st.system_dir.as_ptr();
            true
        }
        sys::RETRO_ENVIRONMENT_SET_FRAME_TIME_CALLBACK => {
            if data.is_null() {
                return false;
            }
            let registration = *(data as *const sys::retro_frame_time_callback);
            st.frame_time = registration.callback.map(|_| registration);
            true
        }
        sys::RETRO_ENVIRONMENT_SET_AUDIO_CALLBACK => {
            // libretro.h: `data` NULL só pergunta se a chamada existe; os
            // dois campos NULL desregistram.
            if !data.is_null() {
                let registration = *(data as *const sys::retro_audio_callback);
                st.audio_callback = registration.callback.map(|_| registration);
            }
            true
        }
        sys::RETRO_ENVIRONMENT_SET_KEYBOARD_CALLBACK => {
            // libretro.h (comando 12): `const struct retro_keyboard_callback *`.
            if data.is_null() {
                st.keyboard_callback = None;
            } else {
                let registration = *(data as *const sys::retro_keyboard_callback);
                st.keyboard_callback = registration.callback;
            }
            true
        }
        sys::RETRO_ENVIRONMENT_GET_SAVE_DIRECTORY => {
            if data.is_null() {
                return false;
            }
            *(data as *mut *const c_char) = st.save_dir.as_ptr();
            true
        }
        sys::RETRO_ENVIRONMENT_GET_CORE_ASSETS_DIRECTORY => {
            if data.is_null() {
                return false;
            }
            *(data as *mut *const c_char) = st.core_assets_dir.as_ptr();
            true
        }
        sys::RETRO_ENVIRONMENT_SET_HW_RENDER => {
            if data.is_null() {
                return false;
            }
            let cb = &mut *(data as *mut sys::retro_hw_render_callback);
            let refused =
                is_direct3d(cb.context_type) && !d3d11_accepted(st, cb) && !d3d12_accepted(st, cb);
            hw_trace(format!(
                "set_hw_render\t{}\t{}.{}\t{}",
                cb.context_type,
                cb.version_major,
                cb.version_minor,
                if refused { "recusado" } else { "aceito" }
            ));
            // `libretro.h`: devolve `false` se o frontend não pode oferecer a
            // API pedida — o core pode então tentar outra. Antes aceitávamos
            // e o load falhava depois em `map_backend`.
            if refused {
                return false;
            }
            // D3D11: o device nasce aqui, para que uma falha (adaptador,
            // `d3dcompiler_47.dll`) vire a recusa que o `libretro.h` prevê e o
            // core possa tentar outra API. Aceitar e falhar depois deixava o
            // PPSSPP sem `context_reset` e ele caía no `retro_unload_game`.
            #[cfg(windows)]
            if cb.context_type == sys::RETRO_HW_CONTEXT_D3D11 {
                match crate::d3d11_context::create() {
                    Ok(ptr) => st.d3d_interface_ptr = Some(ptr),
                    Err(e) => {
                        log::warn!("Direct3D 11 indisponível, recusado ao core: {e}");
                        hw_trace(format!("d3d11_device\tfalhou\t{e}"));
                        return false;
                    }
                }
            }
            #[cfg(windows)]
            if cb.context_type == sys::RETRO_HW_CONTEXT_D3D12 {
                match crate::d3d12_context::create() {
                    Ok(ptr) => st.d3d_interface_ptr = Some(ptr),
                    Err(e) => {
                        log::warn!("Direct3D 12 indisponível, recusado ao core: {e}");
                        hw_trace(format!("d3d12_device\tfalhou\t{e}"));
                        return false;
                    }
                }
            }
            st.hw_render = Some(HwRenderRequest {
                context_type: cb.context_type,
                version_major: cb.version_major,
                version_minor: cb.version_minor,
                depth: cb.depth,
                stencil: cb.stencil,
                bottom_left_origin: cb.bottom_left_origin,
                context_reset: cb.context_reset,
                context_destroy: cb.context_destroy,
            });
            let is_gl = matches!(
                cb.context_type,
                sys::RETRO_HW_CONTEXT_OPENGL
                    | sys::RETRO_HW_CONTEXT_OPENGL_CORE
                    | sys::RETRO_HW_CONTEXT_OPENGLES2
                    | sys::RETRO_HW_CONTEXT_OPENGLES3
                    | sys::RETRO_HW_CONTEXT_OPENGLES_VERSION
            );
            if is_gl {
                // O core lê estes ponteiros pra pegar o FBO e resolver símbolos.
                cb.get_current_framebuffer = Some(get_current_framebuffer_cb);
                cb.get_proc_address = Some(get_proc_address_cb);
            }
            // Vulkan: aceita a declaração; `loader::setup_vk_context` cria o
            // contexto depois (etapa 12).
            true
        }
        sys::RETRO_ENVIRONMENT_GET_PREFERRED_HW_RENDER => {
            if !data.is_null() {
                let app_choice = st
                    .option_values
                    .get(APP_RENDERER_OPTION)
                    .map(String::as_str);
                let preferred = if let Some(d3d) = preferred_override() {
                    d3d
                } else if cfg!(windows) && app_choice == Some("d3d11") {
                    sys::RETRO_HW_CONTEXT_D3D11
                } else if cfg!(windows) && app_choice == Some("d3d12") {
                    sys::RETRO_HW_CONTEXT_D3D12
                } else if st.prefer_vulkan {
                    sys::RETRO_HW_CONTEXT_VULKAN
                } else {
                    sys::RETRO_HW_CONTEXT_OPENGL_CORE
                };
                *(data as *mut c_uint) = preferred;
                hw_trace(format!("get_preferred_hw_render\t{preferred}"));
            }
            true
        }
        vk_sys::RETRO_ENVIRONMENT_SET_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE => {
            if data.is_null() {
                return false;
            }
            // Só o cabeçalho comum interessa aqui — valida o tipo antes de guardar.
            let hdr = &*(data as *const vk_sys::retro_hw_render_context_negotiation_interface);
            hw_trace(format!(
                "set_negotiation_interface\t{}\t{}",
                hdr.interface_type, hdr.interface_version
            ));
            // Direct3D 11 (`libretro_d3d11.h`): o core diz até que versão
            // da interface sabe usar; com 2, a interface do contexto já
            // aceito passa para a v2 antes do `GET_HW_RENDER_INTERFACE`.
            #[cfg(windows)]
            if hdr.interface_type
                == crate::d3d_sys::RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_D3D11
            {
                if st.d3d_interface_ptr.is_none() {
                    return false;
                }
                let neg = &*(data
                    as *const crate::d3d_sys::retro_hw_render_context_negotiation_interface_d3d);
                crate::d3d11_context::negotiate(neg.max_render_interface_version);
                return true;
            }
            // Direct3D 12 (`libretro_d3d12.h`), igual: com 2, a interface v2
            // (`set_texture_fenced` e índices de sincronia).
            #[cfg(windows)]
            if hdr.interface_type
                == crate::d3d_sys::RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_D3D12
            {
                if st.d3d_interface_ptr.is_none() {
                    return false;
                }
                let neg = &*(data
                    as *const crate::d3d_sys::retro_hw_render_context_negotiation_interface_d3d);
                crate::d3d12_context::negotiate(neg.max_render_interface_version);
                return true;
            }
            if hdr.interface_type != vk_sys::RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_VULKAN {
                return false;
            }
            st.vk_negotiation = Some(data as usize);
            log::info!(
                "negociação Vulkan registrada (interface_version {})",
                hdr.interface_version
            );
            true
        }
        sys::RETRO_ENVIRONMENT_GET_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_SUPPORT => {
            // "Frontend looks at retro_hw_render_interface_type and returns
            // the maximum supported context negotiation interface version"
            // (`libretro.h`). Vulkan no processo filho: v2
            // (`libretro_vulkan.h`, `create_instance` e `create_device2`).
            // O resto segue sem resposta, como antes: `false` = "only Vulkan
            // v1 context negotiation is supported", e o D3D11 e o D3D12 ficam
            // na v1 deles. A regra pede `true` com versão 0 para tipo não
            // suportado; não fazemos isso para não mudar a negociação do
            // Direct3D (decisão não verificada nos cores).
            if data.is_null() {
                return false;
            }
            let hdr = &mut *(data as *mut vk_sys::retro_hw_render_context_negotiation_interface);
            hw_trace(format!("negotiation_support\t{}", hdr.interface_type));
            if hdr.interface_type == vk_sys::RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_VULKAN
                && st.vk_negotiation_v2
            {
                hdr.interface_version =
                    vk_sys::RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_VULKAN_VERSION;
                return true;
            }
            // Direct3D 11 e 12: negociação v1 (`RETRO_HW_RENDER_CONTEXT_
            // NEGOTIATION_INTERFACE_D3D11_VERSION` e `_D3D12_VERSION`), que é
            // por onde o core pede a v2 da interface ("probe.interface_version
            // >= 1" em `libretro_d3d11.h` e `libretro_d3d12.h`).
            #[cfg(windows)]
            if hdr.interface_type
                == crate::d3d_sys::RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_D3D11
            {
                hdr.interface_version =
                    crate::d3d_sys::RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_D3D11_VERSION;
                return true;
            }
            #[cfg(windows)]
            if hdr.interface_type
                == crate::d3d_sys::RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_D3D12
            {
                hdr.interface_version =
                    crate::d3d_sys::RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_D3D12_VERSION;
                return true;
            }
            false
        }
        vk_sys::RETRO_ENVIRONMENT_GET_HW_RENDER_INTERFACE => {
            hw_trace("get_hw_render_interface".into());
            let Some(ptr) = st.vk_interface_ptr.or(st.d3d_interface_ptr) else {
                return false; // contexto ainda não montado
            };
            if data.is_null() {
                return false;
            }
            *(data as *mut *const c_void) = ptr as *const c_void;
            true
        }
        sys::RETRO_ENVIRONMENT_GET_VARIABLE => {
            if data.is_null() {
                return false;
            }
            let var = &mut *(data as *mut sys::retro_variable);
            let Some(key) = coreopts::cstr(var.key) else {
                return false;
            };
            let ptr = st.option_ptr(&key);
            var.value = ptr;
            !ptr.is_null()
        }
        // "After changing a core option value with this callback, it will be
        // reflected in the frontend and GET_VARIABLE_UPDATE will return true";
        // `data` nulo = só pergunta se a chamada existe (`libretro.h`). O
        // PPSSPP usa isto pra fixar o MAC sorteado na 1ª vez
        // (`ppsspp_change_mac_address01..12`); sem guardar, cada sessão
        // sorteava outro.
        sys::RETRO_ENVIRONMENT_SET_VARIABLE => {
            if data.is_null() {
                return true;
            }
            let var = &*(data as *const sys::retro_variable);
            let (Some(key), Some(value)) = (coreopts::cstr(var.key), coreopts::cstr(var.value))
            else {
                return false;
            };
            if key.is_empty() || value.is_empty() || !st.set_option_value(&key, &value) {
                return false;
            }
            log::info!("core trocou a opção '{key}' para '{value}'");
            st.core_set_options.push((key, value));
            true
        }
        // `const struct retro_game_info_ext **`: "may only be called inside
        // retro_load_game()" (`libretro.h`). O RustyNES não carrega sem.
        // Array terminado em `{ NULL, false, false }`; `data` nulo só testa se
        // existe. "If an extension is listed multiple times ... only the first
        // instance will be registered" (`libretro.h`). Par do
        // `GET_GAME_INFO_EXT`: o FCEUmm pede o `.nes` na memória por aqui e
        // lê o buffer de lá.
        sys::RETRO_ENVIRONMENT_SET_CONTENT_INFO_OVERRIDE => {
            let mut p = data as *const sys::retro_system_content_info_override;
            while !p.is_null() {
                let o = &*p;
                let Some(exts) = coreopts::cstr(o.extensions) else {
                    break;
                };
                for e in exts.split('|').filter(|e| !e.is_empty()) {
                    let e = e.to_ascii_lowercase();
                    if !st.content_overrides.iter().any(|(x, _, _)| *x == e) {
                        st.content_overrides
                            .push((e, o.need_fullpath, o.persistent_data));
                    }
                }
                p = p.add(1);
            }
            true
        }
        sys::RETRO_ENVIRONMENT_GET_GAME_INFO_EXT => {
            let Some(ext) = st.game_info_ext.as_ref() else {
                return false;
            };
            if !data.is_null() {
                *(data as *mut *const sys::retro_game_info_ext) = &*ext.info;
            }
            true
        }
        sys::RETRO_ENVIRONMENT_GET_VARIABLE_UPDATE => {
            if !data.is_null() {
                *(data as *mut bool) = st.options_dirty;
            }
            st.options_dirty = false;
            true
        }
        sys::RETRO_ENVIRONMENT_GET_CORE_OPTIONS_VERSION => {
            if !data.is_null() {
                *(data as *mut c_uint) = 2;
            }
            true
        }
        sys::RETRO_ENVIRONMENT_SET_VARIABLES => {
            st.install_core_options(coreopts::parse_variables(
                data as *const sys::retro_variable,
            ));
            true
        }
        sys::RETRO_ENVIRONMENT_SET_CORE_OPTIONS => {
            st.install_core_options(coreopts::parse_v1(
                data as *const sys::retro_core_option_definition,
            ));
            true
        }
        sys::RETRO_ENVIRONMENT_SET_CORE_OPTIONS_INTL => {
            if !data.is_null() {
                let intl = &*(data as *const sys::retro_core_options_intl);
                st.install_core_options(coreopts::parse_v1(intl.us));
            }
            true
        }
        sys::RETRO_ENVIRONMENT_SET_CORE_OPTIONS_V2 => {
            if !data.is_null() {
                let v2 = &*(data as *const sys::retro_core_options_v2);
                st.install_core_options(coreopts::parse_v2(v2.definitions));
            }
            true
        }
        sys::RETRO_ENVIRONMENT_SET_CORE_OPTIONS_V2_INTL => {
            if !data.is_null() {
                let intl = &*(data as *const sys::retro_core_options_v2_intl);
                if !intl.us.is_null() {
                    st.install_core_options(coreopts::parse_v2((*intl.us).definitions));
                }
            }
            true
        }
        sys::RETRO_ENVIRONMENT_SET_ROTATION => {
            // `data` = *const c_uint, 0..=3 (× 90° anti-horário).
            if !data.is_null() {
                let turns = (*(data as *const c_uint)) % 4;
                st.rotation_degrees = (turns as u16) * 90;
                log::info!("SET_ROTATION: {}° (anti-horário)", st.rotation_degrees);
            }
            true
        }
        sys::RETRO_ENVIRONMENT_SET_SYSTEM_AV_INFO => {
            // Timing novo (fps/sample_rate) → a thread do core drena via
            // `DesktopCore::take_av_update` e reconfigura pacing + resampler.
            // Geometry nova entra pelo `SET_GEOMETRY` / next frame.
            if !data.is_null() {
                let av = &*(data as *const sys::retro_system_av_info);
                if av.timing.fps > 0.0 && av.timing.sample_rate > 0.0 {
                    log::info!(
                        "SET_SYSTEM_AV_INFO em runtime: fps={:.3} sample_rate={:.0} {}x{}",
                        av.timing.fps,
                        av.timing.sample_rate,
                        av.geometry.base_width,
                        av.geometry.base_height,
                    );
                    st.av_update = Some((av.timing.fps, av.timing.sample_rate));
                }
                st.geometry_update = Some((
                    av.geometry.base_width,
                    av.geometry.base_height,
                    av.geometry.aspect_ratio,
                ));
            }
            true
        }
        sys::RETRO_ENVIRONMENT_SET_GEOMETRY => {
            if !data.is_null() {
                let g = &*(data as *const sys::retro_game_geometry);
                log::debug!(
                    "SET_GEOMETRY: {}x{} AR={:.3}",
                    g.base_width,
                    g.base_height,
                    g.aspect_ratio
                );
                // `max_width`/`max_height` são ignorados neste comando
                // (libretro.h) — só base e proporção.
                st.geometry_update = Some((g.base_width, g.base_height, g.aspect_ratio));
            }
            true
        }
        // Array terminado num `retro_controller_info` zerado; cada item é
        // uma porta do console emulado (libretro.h). Teto de 16 pra não
        // correr memória se o core esquecer o terminador.
        sys::RETRO_ENVIRONMENT_SET_CONTROLLER_INFO => {
            if !data.is_null() {
                let arr = data as *const sys::retro_controller_info;
                let mut n = 0u32;
                let mut per_port = Vec::new();
                while n < 16 && !(*arr.add(n as usize)).types.is_null() {
                    if n < 4 {
                        let info = &*arr.add(n as usize);
                        let count = (info.num_types as usize).min(32);
                        let slice = std::slice::from_raw_parts(info.types, count);
                        let mut choices = Vec::with_capacity(count);
                        for item in slice {
                            if item.desc.is_null() {
                                continue;
                            }
                            let label = std::ffi::CStr::from_ptr(item.desc)
                                .to_string_lossy()
                                .trim()
                                .to_string();
                            if label.is_empty()
                                || choices
                                    .iter()
                                    .any(|c: &ControllerTypeChoice| c.id == item.id)
                            {
                                continue;
                            }
                            choices.push(ControllerTypeChoice { id: item.id, label });
                        }
                        per_port.push(choices);
                    }
                    n += 1;
                }
                st.controller_ports = n;
                st.controller_types = per_port;
            }
            true
        }
        sys::RETRO_ENVIRONMENT_GET_DISK_CONTROL_INTERFACE_VERSION => {
            if !data.is_null() {
                *(data as *mut c_uint) = 1;
            }
            true
        }
        sys::RETRO_ENVIRONMENT_SET_DISK_CONTROL_INTERFACE => {
            if data.is_null() {
                st.disk_control = None;
            } else {
                let basic = *(data as *const sys::retro_disk_control_callback);
                st.disk_control = Some(sys::retro_disk_control_ext_callback {
                    set_eject_state: basic.set_eject_state,
                    get_eject_state: basic.get_eject_state,
                    get_image_index: basic.get_image_index,
                    set_image_index: basic.set_image_index,
                    get_num_images: basic.get_num_images,
                    replace_image_index: basic.replace_image_index,
                    add_image_index: basic.add_image_index,
                    set_initial_image: None,
                    get_image_path: None,
                    get_image_label: None,
                });
            }
            true
        }
        sys::RETRO_ENVIRONMENT_SET_DISK_CONTROL_EXT_INTERFACE => {
            if data.is_null() {
                st.disk_control = None;
            } else {
                st.disk_control = Some(*(data as *const sys::retro_disk_control_ext_callback));
            }
            true
        }
        // `libretro.h`: `const struct retro_memory_map *` (comando 36 | EXPERIMENTAL).
        // Mantemos cópia própria dos descritores e strings `addrspace` para o
        // mapeamento de memória do `rcheevos` (`rc_libretro_memory_init`).
        sys::RETRO_ENVIRONMENT_SET_MEMORY_MAPS => {
            if data.is_null() {
                return false;
            }
            let mmap = &*(data as *const sys::retro_memory_map);
            let count = (mmap.num_descriptors as usize).min(256);
            st.memory_descriptors.clear();
            if count > 0 && !mmap.descriptors.is_null() {
                let slice = std::slice::from_raw_parts(mmap.descriptors, count);
                st.memory_descriptors.reserve(count);
                for d in slice {
                    let addrspace = if d.addrspace.is_null() {
                        None
                    } else {
                        let s = std::ffi::CStr::from_ptr(d.addrspace)
                            .to_string_lossy()
                            .into_owned();
                        (!s.is_empty()).then_some(s)
                    };
                    st.memory_descriptors.push(MemoryDescriptor {
                        flags: d.flags,
                        ptr: d.ptr as usize,
                        offset: d.offset,
                        start: d.start,
                        select: d.select,
                        disconnect: d.disconnect,
                        len: d.len,
                        addrspace,
                    });
                }
            }
            MEMORY_MAP_GEN.fetch_add(1, std::sync::atomic::Ordering::Release);
            true
        }
        // libretro.h: "The frontend will set the flags of the quirks it
        // supports and clear the flags of those it doesn't". O ReEmu lida com
        // todos: o tamanho é perguntado a cada save (variável aceito, e
        // confirma com FRONT_VARIABLE_SIZE), falha no início vira erro, e o
        // estado SINGLE_SESSION não vai pra disco (comando do app). O `_2` é
        // o "Legacy compatibility shim" do mesmo comando.
        sys::RETRO_ENVIRONMENT_SET_SERIALIZATION_QUIRKS
        | sys::RETRO_ENVIRONMENT_SET_SERIALIZATION_QUIRKS_2 => {
            if data.is_null() {
                return false;
            }
            use domain::core_loader::serialization_quirk as q;
            let quirks = *(data as *const u64);
            st.serialization_quirks = quirks;
            let mut answer = quirks
                & (q::INCOMPLETE
                    | q::MUST_INITIALIZE
                    | q::CORE_VARIABLE_SIZE
                    | q::SINGLE_SESSION
                    | q::ENDIAN_DEPENDENT
                    | q::PLATFORM_DEPENDENT);
            if quirks & q::CORE_VARIABLE_SIZE != 0 {
                answer |= q::FRONT_VARIABLE_SIZE;
            }
            // O hatariB passa uma constante para anunciar ENDIAN_DEPENDENT.
            // Quando a resposta é idêntica, devolver true basta.
            if answer != quirks {
                *(data as *mut u64) = answer;
            }
            log::info!("core: quirks de serialização 0x{quirks:x}");
            true
        }
        // "May be NULL, in which case the environment call will return true
        // to indicate its availability" (libretro.h).
        sys::RETRO_ENVIRONMENT_GET_SAVESTATE_CONTEXT => {
            if !data.is_null() {
                *(data as *mut c_int) = st.savestate_context;
            }
            true
        }
        sys::RETRO_ENVIRONMENT_SET_MESSAGE => {
            if let Some(out) = st.load_message.as_mut().filter(|msg| msg.is_empty()) {
                if let Some(message) = (data as *const sys::retro_message).as_ref() {
                    if !message.msg.is_null() {
                        *out = std::ffi::CStr::from_ptr(message.msg)
                            .to_string_lossy()
                            .into_owned();
                    }
                }
            }
            true
        }
        // Reconhecidos, sem efeito ainda.
        sys::RETRO_ENVIRONMENT_SET_SUPPORT_NO_GAME
        | sys::RETRO_ENVIRONMENT_SET_SUPPORT_ACHIEVEMENTS
        | sys::RETRO_ENVIRONMENT_SET_PERFORMANCE_LEVEL
        | sys::RETRO_ENVIRONMENT_SET_INPUT_DESCRIPTORS
        | sys::RETRO_ENVIRONMENT_SET_SUBSYSTEM_INFO
        | sys::RETRO_ENVIRONMENT_SET_CORE_OPTIONS_DISPLAY => true,
        other => {
            // Uma linha por comando desconhecido (por processo): quando um core
            // desiste do load, mostra o que ele pediu e recebeu `false`.
            static SEEN: std::sync::Mutex<Vec<c_uint>> = std::sync::Mutex::new(Vec::new());
            let mut seen = SEEN.lock().unwrap_or_else(|p| p.into_inner());
            if !seen.contains(&other) {
                seen.push(other);
                log::info!(
                    "environment {} (0x{other:x}) não tratado — respondido false",
                    other & !0x10000
                );
            }
            false
        }
    }
}

pub(crate) unsafe extern "C" fn video_refresh_cb(
    data: *const c_void,
    width: c_uint,
    height: c_uint,
    pitch: usize,
) {
    let mut guard = lock();
    let Some(st) = guard.as_mut() else {
        return;
    };

    if st.headless {
        st.had_new_frame = false;
        return;
    }

    if std::ptr::eq(data, sys::RETRO_HW_FRAME_BUFFER_VALID) {
        // HW render: o frame está no FBO GL, não neste ponteiro. Só registra as
        // dimensões — o `DesktopCore::next_frame` lê o FBO (readback ou interop).
        st.hw_frame = Some((width, height));
        st.had_new_frame = true;
        // D3D11 v1: o quadro é o SRV do slot 0 só durante esta chamada
        // (`libretro_d3d11.h`); a cópia para a staging sai daqui. D3D12: a
        // textura do último `set_texture` (`libretro_d3d12.h`).
        #[cfg(windows)]
        if st.d3d_interface_ptr.is_some() {
            if st
                .hw_render
                .is_some_and(|r| r.context_type == sys::RETRO_HW_CONTEXT_D3D12)
            {
                crate::d3d12_context::capture(width, height);
            } else {
                crate::d3d11_context::capture(width, height);
            }
        }
        return;
    }

    if data.is_null() {
        // frame duplicado (GET_CAN_DUPE) — mantém o último, sem conteúdo novo.
        st.had_new_frame = false;
        return;
    }

    let fmt = st.pixel_format;
    let row_bytes = width as usize * fmt.bytes_per_pixel() as usize;
    let src = data as *const u8;
    let mut buf = std::mem::take(&mut st.spare_frame);
    buf.clear();
    buf.reserve(row_bytes * height as usize);
    for y in 0..height as usize {
        let row = std::slice::from_raw_parts(src.add(y * pitch), row_bytes);
        buf.extend_from_slice(row);
    }

    st.last_frame = Some(RawFrame {
        data: buf,
        width,
        height,
        pitch: row_bytes as u32,
        format: fmt,
    });
    st.had_new_frame = true;
}

pub(crate) unsafe extern "C" fn audio_sample_cb(left: i16, right: i16) {
    if let Some(st) = lock().as_mut() {
        if st.headless {
            return;
        }
        st.audio.push(left);
        st.audio.push(right);
    }
}

pub(crate) unsafe extern "C" fn audio_sample_batch_cb(data: *const i16, frames: usize) -> usize {
    if !data.is_null() {
        if let Some(st) = lock().as_mut() {
            if st.headless {
                return frames;
            }
            st.audio
                .extend_from_slice(std::slice::from_raw_parts(data, frames * 2));
        }
    }
    frames
}

/// `retro_hw_get_current_framebuffer_t` — o core chama a cada frame pra saber
/// onde renderizar. `0` = default framebuffer (antes do contexto GL existir).
pub(crate) unsafe extern "C" fn get_current_framebuffer_cb() -> usize {
    lock()
        .as_ref()
        .and_then(|st| st.hw_fbo)
        .map_or(0, |fbo| fbo as usize)
}

/// `retro_hw_get_proc_address_t` — resolve símbolos GL pro core via EGL.
pub(crate) unsafe extern "C" fn get_proc_address_cb(
    sym: *const c_char,
) -> sys::retro_proc_address_t {
    crate::gl_context::resolve_proc(sym)
}

pub(crate) unsafe extern "C" fn input_poll_cb() {}

pub(crate) unsafe extern "C" fn input_state_cb(
    port: c_uint,
    device: c_uint,
    index: c_uint,
    id: c_uint,
) -> i16 {
    let port = port as usize;
    match device {
        sys::RETRO_DEVICE_JOYPAD if id == sys::RETRO_DEVICE_ID_JOYPAD_MASK => {
            // Bit N = botão de id N — é exatamente como o estado já é guardado.
            crate::input::retropad().mask(port) as i16
        }
        sys::RETRO_DEVICE_JOYPAD => i16::from(crate::input::retropad().query_id(port, id)),
        sys::RETRO_DEVICE_ANALOG => {
            let analog = crate::input::analog();
            analog.mark_used();
            match index {
                sys::RETRO_DEVICE_INDEX_ANALOG_LEFT => analog.axis(port, 0, id),
                sys::RETRO_DEVICE_INDEX_ANALOG_RIGHT => analog.axis(port, 1, id),
                sys::RETRO_DEVICE_INDEX_ANALOG_BUTTON => {
                    // Pressão do botão (id = RETRO_DEVICE_ID_JOYPAD_*), em
                    // [0, 0x7fff] (libretro.h). L2/R2 do controle trazem a
                    // pressão real; sem ela (teclado, outros botões) o
                    // digital vale 0 ou 0x7fff.
                    let (l2, r2) = analog.triggers(port);
                    let pressure = match id {
                        sys::RETRO_DEVICE_ID_JOYPAD_L2 => l2,
                        sys::RETRO_DEVICE_ID_JOYPAD_R2 => r2,
                        _ => 0,
                    };
                    if pressure > 0 {
                        pressure as i16
                    } else {
                        i16::from(crate::input::retropad().query_id(port, id)) * 0x7fff
                    }
                }
                _ => 0,
            }
        }
        // Toque na tela (`libretro.h`, RETRO_DEVICE_POINTER): o mouse sobre a
        // imagem do jogo, na porta 0 e com um só toque (índice 0). Um índice
        // além dos toques ativos responde PRESSED 0, como pede a API.
        sys::RETRO_DEVICE_POINTER => pointer_query(crate::input::pointer().get(), port, index, id),
        // Mouse / teclado / lightgun: etapa 05+.
        _ => 0,
    }
}

extern "C" {
    /// Em src/log_shim.c — o `retro_log_printf_t` entregue aos cores.
    fn reemu_log_printf(level: c_uint, fmt: *const c_char, ...);
}

/// Chamado por `reemu_log_printf` com a mensagem já formatada. Níveis do
/// `enum retro_log_level` (libretro.h): 0 debug, 1 info, 2 warn, 3 error.
#[no_mangle]
extern "C" fn reemu_core_log(level: c_uint, msg: *const c_char) {
    if msg.is_null() {
        return;
    }
    // SAFETY: o shim passa um buffer seu, terminado em NUL (vsnprintf).
    let text = unsafe { std::ffi::CStr::from_ptr(msg) }.to_string_lossy();
    let text = text.trim_end();
    if text.is_empty() {
        return;
    }
    match level {
        0 => log::debug!(target: "core", "{text}"),
        1 => log::info!(target: "core", "{text}"),
        2 => log::warn!(target: "core", "{text}"),
        _ => log::error!(target: "core", "{text}"),
    }
}

/// Dono das strings e da `retro_game_info_ext` entregue no
/// `GET_GAME_INFO_EXT` (os ponteiros apontam pros `CString` daqui).
pub(crate) struct GameInfoExt {
    _strings: Vec<CString>,
    info: Box<sys::retro_game_info_ext>,
}

// SAFETY: só ponteiros pros próprios `CString`/buffer do load, usados na
// thread que chama o `retro_load_game`, sob o lock do estado global.
unsafe impl Send for GameInfoExt {}

impl GameInfoExt {
    /// `original`: o caminho que o usuário abriu (o `.zip`, se for o caso).
    /// `content`: o arquivo que o core recebe (o extraído, se houver).
    /// `entry`: nome dentro do arquivo comprimido. `data`: buffer passado no
    /// `retro_game_info` (vale até o `retro_load_game` voltar).
    pub(crate) fn new(
        original: &std::path::Path,
        content: &std::path::Path,
        entry: Option<&str>,
        data: Option<&[u8]>,
        persistent_data: bool,
    ) -> Self {
        let c = |s: &str| CString::new(s).unwrap_or_default();
        let lossy = |p: &std::path::Path| p.to_string_lossy().into_owned();
        let in_archive = entry.is_some();
        let stem = |p: &std::path::Path| {
            p.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        // Extensão do conteúdo (de dentro do arquivo, se houver), minúscula.
        let ext = std::path::Path::new(entry.unwrap_or(&lossy(content)))
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let strings = vec![
            c(&lossy(content)),
            c(&if in_archive {
                lossy(original)
            } else {
                String::new()
            }),
            c(entry.unwrap_or("")),
            c(&original.parent().map(lossy).unwrap_or_default()),
            // RetroArch: com arquivo comprimido, o nome é o do `.zip`.
            c(&stem(original)),
            c(&ext),
        ];
        let ptr = |i: usize, keep: bool| {
            if keep {
                strings[i].as_ptr()
            } else {
                std::ptr::null()
            }
        };
        let info = Box::new(sys::retro_game_info_ext {
            full_path: ptr(0, true),
            archive_path: ptr(1, in_archive),
            archive_file: ptr(2, in_archive),
            dir: ptr(3, true),
            name: ptr(4, true),
            ext: ptr(5, true),
            meta: std::ptr::null(),
            data: data.map_or(std::ptr::null(), |d| d.as_ptr().cast()),
            size: data.map_or(0, |d| d.len()),
            file_in_archive: in_archive,
            persistent_data: persistent_data && data.is_some(),
        });
        GameInfoExt {
            _strings: strings,
            info,
        }
    }
}

/// Indica se o core ativo registrou `RETRO_ENVIRONMENT_SET_KEYBOARD_CALLBACK`.
pub fn has_keyboard_callback() -> bool {
    lock()
        .as_ref()
        .and_then(|st| st.keyboard_callback)
        .is_some()
}

/// Entrega um evento de teclado físico ao callback registrado pelo core.
/// Solta o lock do `FrontendState` antes de chamar o ponteiro C.
pub fn dispatch_keyboard_event(down: bool, keycode: u32, character: u32, key_modifiers: u16) {
    let cb = lock().as_ref().and_then(|st| st.keyboard_callback);
    if let Some(cb) = cb {
        unsafe { cb(down, keycode, character, key_modifiers) };
    }
}

/// Resposta do `RETRO_DEVICE_POINTER` para o estado `(x, y, pressionado)`:
/// só a porta 0 e o índice 0 (um toque). `COUNT` (o número de toques) não
/// está no bloco do pointer do `libretro.h`, só no do touchpad; responde 0
/// ou 1 do mesmo jeito (não verificado para o pointer).
fn pointer_query(state: (i16, i16, bool), port: usize, index: c_uint, id: c_uint) -> i16 {
    let (x, y, pressed) = state;
    if port != 0 || index != 0 {
        return 0;
    }
    match id {
        sys::RETRO_DEVICE_ID_POINTER_X => x,
        sys::RETRO_DEVICE_ID_POINTER_Y => y,
        sys::RETRO_DEVICE_ID_POINTER_PRESSED | sys::RETRO_DEVICE_ID_POINTER_COUNT => {
            i16::from(pressed)
        }
        _ => 0,
    }
}

#[cfg(test)]
mod input_state_tests {
    use super::*;
    use domain::input::RetroPadButton;

    #[test]
    fn analog_button_uses_trigger_pressure_and_falls_back_to_digital() {
        // porta 3: não disputa os globais com outros testes
        let q = |id| unsafe {
            input_state_cb(
                3,
                sys::RETRO_DEVICE_ANALOG,
                sys::RETRO_DEVICE_INDEX_ANALOG_BUTTON,
                id,
            )
        };
        crate::input::analog().set_triggers(3, 0, 12_000);
        assert_eq!(q(sys::RETRO_DEVICE_ID_JOYPAD_R2), 12_000);
        assert_eq!(q(sys::RETRO_DEVICE_ID_JOYPAD_L2), 0);
        // sem pressão (teclado): o digital vale 0x7fff
        crate::input::analog().set_triggers(3, 0, 0);
        crate::input::retropad().set(3, RetroPadButton::R2, true);
        assert_eq!(q(sys::RETRO_DEVICE_ID_JOYPAD_R2), 0x7fff);
        crate::input::retropad().set(3, RetroPadButton::R2, false);
        assert_eq!(q(sys::RETRO_DEVICE_ID_JOYPAD_R2), 0);
    }
    #[test]
    fn pointer_answers_one_touch_on_port_zero() {
        let state = (-1200, 3400, true);
        let q = |port, index, id| pointer_query(state, port, index, id);
        assert_eq!(q(0, 0, sys::RETRO_DEVICE_ID_POINTER_X), -1200);
        assert_eq!(q(0, 0, sys::RETRO_DEVICE_ID_POINTER_Y), 3400);
        assert_eq!(q(0, 0, sys::RETRO_DEVICE_ID_POINTER_PRESSED), 1);
        assert_eq!(q(0, 0, sys::RETRO_DEVICE_ID_POINTER_COUNT), 1);
        // um 2º toque não existe; outras portas não têm pointer
        assert_eq!(q(0, 1, sys::RETRO_DEVICE_ID_POINTER_PRESSED), 0);
        assert_eq!(q(1, 0, sys::RETRO_DEVICE_ID_POINTER_X), 0);
        let up = pointer_query((5, 6, false), 0, 0, sys::RETRO_DEVICE_ID_POINTER_PRESSED);
        assert_eq!(up, 0);
    }
}

#[cfg(test)]
mod serialization_tests {
    use super::*;
    use domain::core_loader::serialization_quirk as q;

    /// O estado do core é um por processo (`acquire` recusa o segundo), e os
    /// testes rodam em paralelo: quem usa `acquire` aqui passa por esta trava.
    static CORE_STATE: Mutex<()> = Mutex::new(());

    fn exclusive() -> std::sync::MutexGuard<'static, ()> {
        CORE_STATE.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn rumble_interface() -> sys::retro_rumble_interface {
        let mut iface = sys::retro_rumble_interface {
            set_rumble_state: None,
        };
        assert!(unsafe {
            environment_cb(
                sys::RETRO_ENVIRONMENT_GET_RUMBLE_INTERFACE,
                (&mut iface as *mut sys::retro_rumble_interface).cast(),
            )
        });
        iface
    }

    #[test]
    fn rumble_is_honored_only_on_ports_with_a_destination() {
        let _serial = exclusive();
        let dir = std::env::temp_dir();
        let _guard = acquire(&dir, &dir, &dir).expect("estado do core");
        let set = rumble_interface()
            .set_rumble_state
            .expect("set_rumble_state");
        set_rumble_ports(0b0010);
        assert!(!unsafe { set(0, sys::RETRO_RUMBLE_STRONG, 0x8000) });
        assert!(unsafe { set(1, sys::RETRO_RUMBLE_WEAK, 0x4000) });
        assert!(!unsafe { set(4, sys::RETRO_RUMBLE_STRONG, 1) });
        // Sem destino, o estado fica guardado e sai do mesmo jeito.
        assert_eq!(take_rumble(), vec![(0, 0x8000, 0), (1, 0, 0x4000)]);
        set_rumble_ports(0);
        assert!(!unsafe { set(1, sys::RETRO_RUMBLE_WEAK, 0x4000) });
    }

    #[test]
    fn resuming_resends_the_motors_that_are_on() {
        let _serial = exclusive();
        let dir = std::env::temp_dir();
        let _guard = acquire(&dir, &dir, &dir).expect("estado do core");
        let set = rumble_interface()
            .set_rumble_state
            .expect("set_rumble_state");
        unsafe {
            set(2, sys::RETRO_RUMBLE_STRONG, 0xffff);
            set(3, sys::RETRO_RUMBLE_WEAK, 0x1000);
            set(3, sys::RETRO_RUMBLE_WEAK, 0);
        }
        assert_eq!(take_rumble(), vec![(2, 0xffff, 0), (3, 0, 0)]);
        // O core repete o mesmo valor depois da pausa: não é mudança.
        unsafe { set(2, sys::RETRO_RUMBLE_STRONG, 0xffff) };
        assert!(take_rumble().is_empty());
        // Ao retomar, só o motor ligado volta a sair.
        resend_rumble();
        assert_eq!(take_rumble(), vec![(2, 0xffff, 0)]);
        assert!(take_rumble().is_empty());
    }

    #[test]
    fn quirks_are_kept_and_answered_as_libretro_asks() {
        let _serial = exclusive();
        let dir = std::env::temp_dir();
        let _guard = acquire(&dir, &dir, &dir).expect("estado do core");
        // o core manda os quirks dele; o frontend devolve os que suporta
        let mut quirks: u64 = q::SINGLE_SESSION | q::CORE_VARIABLE_SIZE | q::INCOMPLETE;
        let ok = unsafe {
            environment_cb(
                sys::RETRO_ENVIRONMENT_SET_SERIALIZATION_QUIRKS,
                (&mut quirks as *mut u64).cast(),
            )
        };
        assert!(ok);
        assert_eq!(
            quirks,
            q::SINGLE_SESSION | q::CORE_VARIABLE_SIZE | q::INCOMPLETE | q::FRONT_VARIABLE_SIZE,
            "confirma o tamanho variável com FRONT_VARIABLE_SIZE"
        );
        assert_eq!(
            serialization_quirks(),
            q::SINGLE_SESSION | q::CORE_VARIABLE_SIZE | q::INCOMPLETE,
            "guarda o que o core informou"
        );
        // o `_2` é o mesmo comando
        let mut only_single: u64 = q::SINGLE_SESSION;
        assert!(unsafe {
            environment_cb(
                sys::RETRO_ENVIRONMENT_SET_SERIALIZATION_QUIRKS_2,
                (&mut only_single as *mut u64).cast(),
            )
        });
        assert_eq!(serialization_quirks(), q::SINGLE_SESSION);
        static ENDIAN_QUIRK: u64 = q::ENDIAN_DEPENDENT;
        assert!(unsafe {
            environment_cb(
                sys::RETRO_ENVIRONMENT_SET_SERIALIZATION_QUIRKS,
                std::ptr::from_ref(&ENDIAN_QUIRK).cast_mut().cast(),
            )
        });
        assert_eq!(serialization_quirks(), ENDIAN_QUIRK);
        // contexto: NULL só pergunta se existe; com ponteiro, NORMAL
        assert!(unsafe {
            environment_cb(
                sys::RETRO_ENVIRONMENT_GET_SAVESTATE_CONTEXT,
                std::ptr::null_mut(),
            )
        });
        let mut ctx: c_int = -1;
        assert!(unsafe {
            environment_cb(
                sys::RETRO_ENVIRONMENT_GET_SAVESTATE_CONTEXT,
                (&mut ctx as *mut c_int).cast(),
            )
        });
        assert_eq!(ctx, sys::RETRO_SAVESTATE_CONTEXT_NORMAL);
    }

    #[test]
    fn keyboard_callback_registers_and_dispatches_events() {
        use std::sync::atomic::{AtomicU32, Ordering};
        static LAST_CHAR: AtomicU32 = AtomicU32::new(0);
        static LAST_KEYCODE: AtomicU32 = AtomicU32::new(0);

        unsafe extern "C" fn on_key(down: bool, keycode: c_uint, character: u32, _modifiers: u16) {
            if down {
                LAST_KEYCODE.store(keycode, Ordering::SeqCst);
                LAST_CHAR.store(character, Ordering::SeqCst);
            }
        }

        let _serial = exclusive();
        let dir = std::env::temp_dir();
        let _guard = acquire(&dir, &dir, &dir).expect("estado do core");
        assert!(!has_keyboard_callback());

        let reg = sys::retro_keyboard_callback {
            callback: Some(on_key),
        };
        let ok = unsafe {
            environment_cb(
                sys::RETRO_ENVIRONMENT_SET_KEYBOARD_CALLBACK,
                (&reg as *const sys::retro_keyboard_callback)
                    .cast_mut()
                    .cast(),
            )
        };
        assert!(ok);
        assert!(has_keyboard_callback());

        dispatch_keyboard_event(true, 97, 'a' as u32, 0);
        assert_eq!(LAST_KEYCODE.load(Ordering::SeqCst), 97);
        assert_eq!(LAST_CHAR.load(Ordering::SeqCst), 'a' as u32);
    }
}
