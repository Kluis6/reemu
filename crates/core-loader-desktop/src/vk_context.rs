//! Contexto Vulkan compartilhado pra HW render por-core (etapa 12).
//!
//! O frontend cria **uma** `VkInstance` + `VkDevice` (aqui) e a entrega pros
//! dois lados: o wgpu do compositor (`Adapter::device_from_raw`, montado na
//! fase B, lado Tauri) e o core libretro (via
//! `retro_hw_render_interface_vulkan`). Com um device só e um processo só, a
//! `VkImage` que o core entrega no `set_image` vira `wgpu::Texture` direto
//! (`create_texture_from_hal`), sem cópia.
//!
//! **Não** chamamos o `create_device` da negociação do core: o `VkCreateDevice`
//! v1 do flycast ignora `required_device_extensions`/`required_features`, então
//! deixá-lo criar o device impediria habilitar as extensões que o wgpu exige.
//! O flycast aceita um device criado pelo frontend (`VulkanContext::init` só lê
//! `retro_hw_render_interface_vulkan::device`).
//!
//! Ver `docs/ai-context/12-vulkan-hw-render-fase2.md`.
//!
//! Fase A: só a criação do contexto. A negociação (`GET_HW_RENDER_INTERFACE`
//! etc.) e a ponte de frame entram nas fases seguintes — daí o `dead_code`.
#![allow(dead_code)]

use std::ffi::{c_char, CStr, CString};
use std::sync::{Condvar, Mutex, PoisonError};

use ash::vk;

/// Parâmetros de criação do contexto. A fase B preenche
/// `extra_device_extensions` com o conjunto que o `wgpu-hal` reporta em
/// `Adapter::required_device_extensions()`.
pub(crate) struct VkConfig {
    pub app_name: CString,
    /// `VK_API_VERSION_*` — o core pode pedir via `get_application_info`
    /// (flycast pede 1.1). 1.1 é o piso recomendado pela spec do libretro.
    pub api_version: u32,
    pub extra_device_extensions: Vec<CString>,
    /// Liga `VK_LAYER_KHRONOS_validation` + `VK_EXT_debug_utils` e roteia as
    /// mensagens pro `log`. Opt-in por `REEMU_VK_VALIDATION=1` — a spec de
    /// sincronização do HW render é fácil de errar em silêncio, então vale
    /// muito rodar com isso ligado durante o desenvolvimento.
    pub validation: bool,
    /// C3b (processo filho): escolhe a GPU do app (`deviceUUID` do
    /// `set_vk_interop`) e liga as extensões do anel compartilhado
    /// (`interop_device_extensions`) quando a GPU tem.
    pub interop: bool,
    /// Processo filho: passa ao `create_device` do core uma superfície de
    /// verdade (janela oculta deste tamanho, `vk_surface`) em vez de
    /// `VK_NULL_HANDLE`. Só pro core que não cria a cadeia de troca sem ela
    /// (Dolphin).
    pub present_surface: Option<(u32, u32)>,
}

/// Layer de validação da Khronos (pacote `vulkan-validationlayers` no Debian/
/// Ubuntu, `vulkan-validation-layers` no Arch, ou o SDK da LunarG).
const VALIDATION_LAYER: &CStr = c"VK_LAYER_KHRONOS_validation";

impl Default for VkConfig {
    fn default() -> Self {
        VkConfig {
            app_name: CString::new("ReEmu").unwrap(),
            api_version: vk::make_api_version(0, 1, 1, 0),
            extra_device_extensions: Vec::new(),
            validation: matches!(
                std::env::var("REEMU_VK_VALIDATION")
                    .map(|v| v.trim().to_ascii_lowercase())
                    .as_deref(),
                Ok("1") | Ok("true") | Ok("on") | Ok("yes")
            ),
            interop: false,
            present_surface: None,
        }
    }
}

/// Extensões de device do anel GL/Vulkan → app no Windows (C3b): memória e
/// semáforo exportáveis/importáveis como handle NT. Fora do Windows, nada.
fn interop_device_extensions() -> Vec<&'static CStr> {
    if cfg!(windows) {
        vec![
            ash::khr::external_memory_win32::NAME,
            ash::khr::external_semaphore_win32::NAME,
        ]
    } else {
        Vec::new()
    }
}

/// As de `interop_device_extensions` que o device `pd` suporta — todas ou
/// nenhuma (sem as duas, o anel não serve).
fn supported_interop_extensions(
    instance: &ash::Instance,
    pd: vk::PhysicalDevice,
) -> Vec<&'static CStr> {
    let want = interop_device_extensions();
    // SAFETY: instância e device físico válidos.
    let have = unsafe { instance.enumerate_device_extension_properties(pd) }.unwrap_or_default();
    let all = want.iter().all(|w| {
        have.iter()
            .any(|h| h.extension_name_as_c_str().is_ok_and(|n| n == *w))
    });
    if all {
        want
    } else {
        Vec::new()
    }
}

/// As extensões do interop estão ligadas no `device` já criado? Um comando de
/// cada uma pelo `vkGetDeviceProcAddr`: "enabled extension device-level
/// dispatchable command" dá ponteiro, e "any other case" dá `NULL` (tabela
/// "vkGetDeviceProcAddr behavior" da especificação Vulkan). Para o device que
/// o core cria sem passar pelo `vk_hook`.
///
/// # Safety
/// `device` válido, criado na `instance`.
unsafe fn interop_commands_present(instance: &ash::Instance, device: vk::Device) -> bool {
    let commands: &[&CStr] = if cfg!(windows) {
        // `VK_KHR_external_memory_win32` e `VK_KHR_external_semaphore_win32`.
        &[
            c"vkGetMemoryWin32HandleKHR",
            c"vkImportSemaphoreWin32HandleKHR",
        ]
    } else {
        &[]
    };
    let gdpa = instance.fp_v1_0().get_device_proc_addr;
    !commands.is_empty() && commands.iter().all(|c| gdpa(device, c.as_ptr()).is_some())
}

/// Messenger de debug (só quando `validation` está ligada). Precisa ser
/// destruído ANTES da `VkInstance`.
struct DebugMessenger {
    loader: ash::ext::debug_utils::Instance,
    handle: vk::DebugUtilsMessengerEXT,
}

/// Instância + dispositivo lógico + uma queue graphics/compute.
///
/// Dois modos:
/// - **dono** (`create`): criamos tudo e destruímos no `Drop`. É o caminho do
///   teste headless e do bring-up.
/// - **adotado** (`adopt`): os handles vêm do compositor (`VulkanSharedDevice`)
///   — o core Vulkan usa o MESMO device do wgpu, e o `Drop` NÃO destrói nada.
///   É o caminho de produção da fase B (zero-cópia).
pub(crate) struct VkContext {
    pub device: ash::Device,
    pub physical_device: vk::PhysicalDevice,
    pub queue: vk::Queue,
    pub queue_family_index: u32,
    /// A spec do `retro_hw_render_interface_vulkan` exige `lock_queue`/
    /// `unlock_queue` em volta de QUALQUER `vkQueueSubmit` — o core submete os
    /// command buffers dele direto nesta queue.
    pub queue_lock: QueueGate,
    get_instance_proc_addr: vk::PFN_vkGetInstanceProcAddr,
    debug: Option<DebugMessenger>,
    pub instance: ash::Instance,
    /// `Some` só no modo dono (mantém a libvulkan carregada).
    _entry: Option<ash::Entry>,
    /// `false` = handles do compositor; o `Drop` não destrói nada.
    owns: bool,
    /// `destroy_device` da negociação, quando o device veio do
    /// `create_device` do core (C3, processo filho). "destroy_device will
    /// always be called before the VkInstance ... is destroyed"
    /// (`libretro_vulkan.h`) — o `DesktopCore` chama (`take_core_destroy`)
    /// antes de descarregar a DLL do core.
    core_destroy_device: Option<unsafe extern "C" fn()>,
    /// C3b: o device tem as extensões do anel (`interop_device_extensions`)
    /// e está na GPU do app — o apresentador do filho pode importar o anel.
    pub interop_ready: bool,
    /// A superfície oculta passada ao core (`VkConfig::present_surface`);
    /// cai antes da instância.
    present_surface: Option<crate::vk_surface::HiddenSurface>,
}

// SAFETY: `ash::Device`/`Instance` são `Send + Sync` (só handles + tabelas de
// função imutáveis). A `VkQueue` só é submetida atrás do `queue_lock`.
unsafe impl Send for VkContext {}
unsafe impl Sync for VkContext {}

/// Trava da `VkQueue`. O acesso à fila no `vkQueueSubmit` "must be externally
/// synchronized" (spec Vulkan, Host Synchronization), e o core que submete
/// sozinho "must lock and unlock the frontend from racing on the VkQueue",
/// de qualquer thread (`libretro_vulkan.h`, `lock_queue`). O core trava e
/// destrava em duas chamadas separadas, então um guard de `Mutex` não serve:
/// isto é um semáforo binário que `acquire`/`release` atravessam.
pub struct QueueGate {
    busy: Mutex<bool>,
    cv: Condvar,
}

impl Default for QueueGate {
    fn default() -> Self {
        Self::new()
    }
}

impl QueueGate {
    pub fn new() -> Self {
        QueueGate {
            busy: Mutex::new(false),
            cv: Condvar::new(),
        }
    }

    /// Espera a fila ficar livre e a toma (`lock_queue` do core).
    pub fn acquire(&self) {
        let mut busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        while *busy {
            busy = self.cv.wait(busy).unwrap_or_else(PoisonError::into_inner);
        }
        *busy = true;
    }

    /// Devolve a fila (`unlock_queue` do core).
    pub fn release(&self) {
        *self.busy.lock().unwrap_or_else(PoisonError::into_inner) = false;
        self.cv.notify_one();
    }

    /// Toma a fila até o guard cair (os envios do próprio ReEmu).
    pub fn lock(&self) -> QueueGuard<'_> {
        self.acquire();
        QueueGuard(self)
    }
}

pub struct QueueGuard<'a>(&'a QueueGate);

impl Drop for QueueGuard<'_> {
    fn drop(&mut self) {
        self.0.release();
    }
}

impl VkContext {
    pub fn create(cfg: &VkConfig) -> Result<Self, String> {
        // SAFETY: carrega libvulkan.so.1 do sistema; falha limpa se ausente.
        let entry =
            unsafe { ash::Entry::load() }.map_err(|e| format!("libvulkan indisponível: {e}"))?;

        let app_info = vk::ApplicationInfo::default()
            .application_name(&cfg.app_name)
            .application_version(0)
            .engine_name(&cfg.app_name)
            .engine_version(0)
            // Piso 1.1 (o core pode pedir 1.0 — o Beetle pede 1.0.32): memória/
            // semáforo externos e `VkPhysicalDeviceIDProperties` são do núcleo
            // 1.1; numa instância 1.0 a validação acusa as extensões Win32 sem
            // `VK_KHR_external_memory` e o import do anel.
            .api_version(cfg.api_version.max(vk::API_VERSION_1_1));
        // Validação é opt-in e best-effort: se o layer/extensão não estiverem
        // instalados, avisa e segue sem.
        let (layers, instance_exts) = validation_bits(&entry, cfg.validation);
        let instance_ci = vk::InstanceCreateInfo::default()
            .application_info(&app_info)
            .enabled_layer_names(&layers)
            .enabled_extension_names(&instance_exts);
        // SAFETY: `instance_ci` referencia `app_info`/`layers`/`instance_exts`,
        // vivos até o fim do escopo; a instância é destruída no `Drop`.
        let instance = unsafe { entry.create_instance(&instance_ci, None) }
            .map_err(|e| format!("vkCreateInstance: {e}"))?;

        let debug = if instance_exts.is_empty() {
            None
        } else {
            setup_debug_messenger(&entry, &instance)
        };

        let cleanup = |instance: &ash::Instance, debug: &Option<DebugMessenger>| unsafe {
            if let Some(d) = debug {
                d.loader.destroy_debug_utils_messenger(d.handle, None);
            }
            instance.destroy_instance(None);
        };
        let cleanup_instance = |instance: &ash::Instance| cleanup(instance, &debug);

        let physical_device = match Self::pick_physical_device(&instance, cfg.interop) {
            Ok(pd) => pd,
            Err(e) => {
                cleanup_instance(&instance);
                return Err(e);
            }
        };
        let interop_exts = if cfg.interop {
            supported_interop_extensions(&instance, physical_device)
        } else {
            Vec::new()
        };

        let queue_family_index = match Self::pick_queue_family(&instance, physical_device) {
            Ok(qfi) => qfi,
            Err(e) => {
                cleanup_instance(&instance);
                return Err(e);
            }
        };

        let mut ext_ptrs: Vec<*const c_char> = cfg
            .extra_device_extensions
            .iter()
            .map(|c| c.as_ptr())
            .collect();
        ext_ptrs.extend(interop_exts.iter().map(|e| e.as_ptr()));
        let priorities = [1.0f32];
        let queue_ci = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family_index)
            .queue_priorities(&priorities)];
        let device_ci = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queue_ci)
            .enabled_extension_names(&ext_ptrs);
        // SAFETY: `device_ci` referencia `queue_ci`/`ext_ptrs`, vivos até aqui.
        let device = match unsafe { instance.create_device(physical_device, &device_ci, None) } {
            Ok(d) => d,
            Err(e) => {
                cleanup_instance(&instance);
                return Err(format!("vkCreateDevice: {e}"));
            }
        };

        // SAFETY: family/index válidos (uma queue só, criada acima).
        let queue = unsafe { device.get_device_queue(queue_family_index, 0) };

        log::info!(
            "contexto Vulkan pronto (queue family {queue_family_index}, {} ext extra)",
            cfg.extra_device_extensions.len()
        );

        Ok(VkContext {
            get_instance_proc_addr: entry.static_fn().get_instance_proc_addr,
            device,
            physical_device,
            queue,
            queue_family_index,
            queue_lock: QueueGate::new(),
            debug,
            instance,
            _entry: Some(entry),
            owns: true,
            core_destroy_device: None,
            interop_ready: !interop_exts.is_empty(),
            present_surface: None,
        })
    }

    /// Processo filho (C3): o core cria o device (Beetle PSX HW: o
    /// `context_reset` dele aborta sem device). "Device provided to frontend
    /// is owned by the frontend" (`libretro_vulkan.h`): somos donos do device
    /// e da instância. `Err` = o core recusou; o chamador cai no `create`.
    ///
    /// - **v2** (`interface_version >= 2` com `create_device2`): "create_device2
    ///   takes precedence over create_device". Se o core tem `create_instance`,
    ///   ele cria a instância pelo nosso wrapper; senão a criamos nós. O device
    ///   sai do wrapper `vk_v2::create_device`, que soma as extensões do anel.
    ///   Se o core recusar a GPU do app, tentamos de novo com `gpu` nula ("a
    ///   frontend should fall back create_device2 with gpu == VK_NULL_HANDLE").
    /// - **v1**: criamos a instância (versão do `get_application_info`, piso
    ///   `cfg.api_version`) e chamamos o `create_device` com as extensões de
    ///   `cfg.extra_device_extensions` e do anel (o `vk_hook` cobre o core
    ///   que ignora a lista).
    ///
    /// # Safety
    /// `neg` aponta pra interface viva na DLL do core.
    pub unsafe fn from_core_negotiation(
        neg: &crate::vk_sys::retro_hw_render_context_negotiation_interface_vulkan,
        cfg: &VkConfig,
    ) -> Result<Self, String> {
        // "If interface_version is < 2, fields below must be ignored."
        let create_device2 = if neg.interface_version >= 2 {
            neg.create_device2
        } else {
            None
        };
        let core_create_instance = if neg.interface_version >= 2 {
            neg.create_instance
        } else {
            None
        };
        if create_device2.is_none() && neg.create_device.is_none() {
            return Err("o core não tem create_device".into());
        }
        let version = if create_device2.is_some() { 2 } else { 1 };
        let entry = ash::Entry::load().map_err(|e| format!("libvulkan indisponível: {e}"))?;
        let core_app = neg
            .get_application_info
            .map(|f| f())
            .filter(|p| !p.is_null());
        let core_version = core_app.map_or(0, |p| (*p).api_version);
        // Piso 1.1, como no `create`.
        let api_version = core_version.max(cfg.api_version).max(vk::API_VERSION_1_1);
        let app_info = vk::ApplicationInfo::default()
            .application_name(&cfg.app_name)
            .engine_name(&cfg.app_name)
            .api_version(api_version);
        let (layers, mut instance_exts) = validation_bits(&entry, cfg.validation);
        let validation_on = !instance_exts.is_empty();
        // `VK_KHR_surface` na instância quando existir: cores que ligam
        // `VK_KHR_swapchain` no device deles (o flycast liga) precisam dela —
        // "All required device extensions for each extension ... must also
        // be present" (VUID de `vkCreateDevice`; o swapchain depende do
        // surface).
        let available = entry
            .enumerate_instance_extension_properties(None)
            .unwrap_or_default();
        let has_surface = available
            .iter()
            .any(|e| e.extension_name_as_c_str() == Ok(ash::khr::surface::NAME));
        if has_surface {
            instance_exts.push(ash::khr::surface::NAME.as_ptr());
        }
        // Superfície pro core (`vk_surface`): "the instance from frontend will
        // have been created with support for VK_KHR_surface"
        // (`libretro_vulkan.h`), mais a da plataforma.
        let surface_exts = if cfg.present_surface.is_some() {
            let exts = crate::vk_surface::instance_extensions(&available);
            if exts.is_none() {
                log::warn!("superfície pro core pedida, mas o loader não tem VK_KHR_surface/win32");
            }
            exts
        } else {
            None
        };
        for e in surface_exts.iter().flatten() {
            if !instance_exts.contains(&e.as_ptr()) {
                instance_exts.push(e.as_ptr());
            }
        }
        let gipa = entry.static_fn().get_instance_proc_addr;
        // `opaque` dos wrappers da v2; vive até o fim desta função.
        let mut wrap = Box::new(crate::vk_v2::V2Wrap {
            create_instance: entry.fp_v1_0().create_instance,
            instance_layers: layers.clone(),
            instance_extensions: instance_exts.clone(),
            min_api_version: api_version,
            create_device: None,
            device_extensions: Vec::new(),
            instance: vk::Instance::null(),
            enabled: None,
        });
        let opaque = std::ptr::addr_of_mut!(*wrap).cast::<std::ffi::c_void>();
        // `false` se o core criou a instância por fora (sem as nossas extensões).
        let mut instance_has_our_exts = true;
        let instance = if let Some(create_instance) = core_create_instance {
            // "If app is non-NULL, apiVersion controls the minimum core
            // version": o do core; o wrapper sobe o piso para 1.1.
            let app = core_app.unwrap_or(&app_info as *const _ as *const _);
            let handle = create_instance(gipa, app, Some(crate::vk_v2::create_instance), opaque);
            if handle == vk::Instance::null() {
                return Err("o create_instance do core devolveu VK_NULL_HANDLE".into());
            }
            if handle != wrap.instance {
                // "it may call vkCreateInstance directly": sem as nossas
                // camadas e extensões, mas ainda é nossa.
                log::warn!("negociação Vulkan v2: o core criou a instância por fora do wrapper");
                instance_has_our_exts = false;
            }
            ash::Instance::load(entry.static_fn(), handle)
        } else {
            entry
                .create_instance(
                    &vk::InstanceCreateInfo::default()
                        .application_info(&app_info)
                        .enabled_layer_names(&layers)
                        .enabled_extension_names(&instance_exts),
                    None,
                )
                .map_err(|e| format!("vkCreateInstance: {e}"))?
        };
        let debug = if cfg.validation && validation_on {
            setup_debug_messenger(&entry, &instance)
        } else {
            None
        };
        // v2: "Auxiliary instance resources created during create_instance
        // can also be freed here" (`destroy_device`), então ele roda antes da
        // instância sumir quando a negociação falha.
        let cleanup = |instance: &ash::Instance,
                       debug: &Option<DebugMessenger>,
                       present: Option<crate::vk_surface::HiddenSurface>| {
            if version == 2 {
                if let Some(destroy) = neg.destroy_device {
                    destroy();
                }
            }
            if let Some(s) = present {
                s.destroy();
            }
            if let Some(d) = debug {
                d.loader.destroy_debug_utils_messenger(d.handle, None);
            }
            instance.destroy_instance(None);
        };
        let gpu = match Self::pick_physical_device(&instance, cfg.interop) {
            Ok(g) => g,
            Err(e) => {
                cleanup(&instance, &debug, None);
                return Err(e);
            }
        };
        let interop_exts = if cfg.interop {
            supported_interop_extensions(&instance, gpu)
        } else {
            Vec::new()
        };
        // Só na instância que tem as extensões (não na que o core criou por
        // fora do wrapper da v2).
        let present = match cfg.present_surface {
            Some(size) if surface_exts.is_some() && instance_has_our_exts => {
                match crate::vk_surface::HiddenSurface::create(&entry, &instance, size) {
                    Ok(s) => Some(s),
                    Err(e) => {
                        log::warn!("superfície pro core: {e}; segue sem (VK_NULL_HANDLE)");
                        None
                    }
                }
            }
            _ => None,
        };
        let surface = present
            .as_ref()
            .map_or(vk::SurfaceKHR::null(), |s| s.surface());
        if present.is_some() {
            log::info!(
                "create_device do core recebe uma superfície (janela oculta {:?})",
                cfg.present_surface
            );
        }
        let mut rctx: crate::vk_sys::retro_vulkan_context = std::mem::zeroed();
        let (ok, enabled) = if let Some(create_device2) = create_device2 {
            wrap.create_device = Some(instance.fp_v1_0().create_device);
            wrap.device_extensions = interop_exts.clone();
            let mut ok = create_device2(
                &mut rctx,
                instance.handle(),
                gpu,
                surface,
                gipa,
                Some(crate::vk_v2::create_device),
                opaque,
            );
            if !ok {
                log::warn!(
                    "negociação Vulkan v2: o core recusou a GPU do app; ele escolhe (sem o anel)"
                );
                rctx = std::mem::zeroed();
                ok = create_device2(
                    &mut rctx,
                    instance.handle(),
                    vk::PhysicalDevice::null(),
                    surface,
                    gipa,
                    Some(crate::vk_v2::create_device),
                    opaque,
                );
            }
            (ok, wrap.enabled.take())
        } else {
            let create_device = neg.create_device.ok_or("o core não tem create_device")?;
            let mut ext_ptrs: Vec<*const c_char> = cfg
                .extra_device_extensions
                .iter()
                .map(|c| c.as_ptr())
                .collect();
            ext_ptrs.extend(interop_exts.iter().map(|e| e.as_ptr()));
            let features = vk::PhysicalDeviceFeatures::default();
            // O core recebe o NOSSO `vkGetInstanceProcAddr` quando há
            // extensões do interop a garantir (o flycast ignora a lista; ver
            // `vk_hook`).
            let core_gipa: vk::PFN_vkGetInstanceProcAddr = if interop_exts.is_empty() {
                gipa
            } else {
                crate::vk_hook::arm(gipa, &interop_exts);
                crate::vk_hook::get_instance_proc_addr
            };
            let ok = create_device(
                &mut rctx,
                instance.handle(),
                gpu,
                surface,
                core_gipa,
                ext_ptrs.as_ptr(),
                ext_ptrs.len() as _,
                std::ptr::null(),
                0,
                &features,
            );
            let enabled = if interop_exts.is_empty() {
                None
            } else {
                crate::vk_hook::disarm()
            };
            (ok, enabled)
        };
        if !ok || rctx.device == vk::Device::null() {
            cleanup(&instance, &debug, present);
            return Err(format!(
                "o create_device do core devolveu false (negociação v{version})"
            ));
        }
        // Pronto pro anel só se as extensões ficaram ligadas e o core ficou
        // na GPU que pedimos. Quem as vê é o wrapper (v2) ou o hook (v1); um
        // core que cria o device por fora deles (o ParaLLEl PS2 de 2026-10 usa
        // o `vulkan-1.dll` dele) pode tê-las ligado mesmo assim, e aí a
        // conferência é no device pronto.
        let same_gpu = rctx.gpu == vk::PhysicalDevice::null() || rctx.gpu == gpu;
        let interop_ready = !interop_exts.is_empty()
            && same_gpu
            && match &enabled {
                Some(list) => interop_exts
                    .iter()
                    .all(|w| list.iter().any(|e| e.as_c_str() == *w)),
                None => interop_commands_present(&instance, rctx.device),
            };
        if !interop_exts.is_empty() && !interop_ready {
            log::warn!(
                "anel indisponível: extensões do interop {} no device do core; GPU {}",
                if enabled.is_some() {
                    "não ligadas"
                } else {
                    "ausentes"
                },
                if same_gpu { "a pedida" } else { "outra" }
            );
        }
        let physical_device = if rctx.gpu == vk::PhysicalDevice::null() {
            gpu
        } else {
            rctx.gpu
        };
        let device = ash::Device::load(instance.fp_v1_0(), rctx.device);
        log::info!(
            "core criou o VkDevice no processo filho (negociação v{version}, queue family {})",
            rctx.queue_family_index
        );
        drop(wrap);
        Ok(VkContext {
            get_instance_proc_addr: gipa,
            device,
            physical_device,
            queue: rctx.queue,
            queue_family_index: rctx.queue_family_index,
            queue_lock: QueueGate::new(),
            debug,
            instance,
            _entry: Some(entry),
            owns: true,
            core_destroy_device: neg.destroy_device,
            interop_ready,
            present_surface: present,
        })
    }

    /// O `destroy_device` do core, se o device veio do `create_device` dele
    /// (consome: chamar uma vez, com a DLL ainda carregada).
    pub fn take_core_destroy(&mut self) -> Option<unsafe extern "C" fn()> {
        self.core_destroy_device.take()
    }

    /// Adota o device que o compositor já criou (`VulkanSharedDevice`) em vez de
    /// criar um novo — é o que torna o frame zero-cópia: a `VkImage` que o core
    /// entrega no `set_image` vive no MESMO device do wgpu, então vira
    /// `wgpu::Texture` com `create_texture_from_hal`.
    ///
    /// Não destrói nada no `Drop` — o compositor é o dono.
    pub fn adopt(shared: domain::core_loader::VulkanSharedDevice) -> Result<Self, String> {
        if shared.get_instance_proc_addr == 0
            || shared.instance == 0
            || shared.device == 0
            || shared.queue == 0
        {
            return Err("VulkanSharedDevice com handle nulo".into());
        }
        // SAFETY: o compositor garante que estes handles são válidos e vivos
        // enquanto o core estiver carregado (ele cria antes e destrói depois).
        // `usize -> PFN_*` é a mesma transmutação que o loader Vulkan faz.
        let (get_instance_proc_addr, instance, device, physical_device, queue) = unsafe {
            let gipa = std::mem::transmute::<usize, vk::PFN_vkGetInstanceProcAddr>(
                shared.get_instance_proc_addr,
            );
            let static_fn = ash::StaticFn {
                get_instance_proc_addr: gipa,
            };
            let instance_handle = std::mem::transmute::<usize, vk::Instance>(shared.instance);
            let instance = ash::Instance::load(&static_fn, instance_handle);
            let device_handle = std::mem::transmute::<usize, vk::Device>(shared.device);
            let device = ash::Device::load(instance.fp_v1_0(), device_handle);
            let physical_device =
                std::mem::transmute::<usize, vk::PhysicalDevice>(shared.physical_device);
            let queue = std::mem::transmute::<usize, vk::Queue>(shared.queue);
            (gipa, instance, device, physical_device, queue)
        };

        let ctx = VkContext {
            get_instance_proc_addr,
            device,
            physical_device,
            queue,
            queue_family_index: shared.queue_family_index,
            queue_lock: QueueGate::new(),
            debug: None, // o messenger é do compositor
            instance,
            _entry: None,
            owns: false,
            core_destroy_device: None,
            interop_ready: false,
            present_surface: None,
        };
        log::info!(
            "contexto Vulkan ADOTADO do compositor ({}, queue family {})",
            ctx.device_name(),
            ctx.queue_family_index
        );
        Ok(ctx)
    }

    /// `true` se o layer de validação está ativo nesta instância (só no modo
    /// dono — quando adotado, quem liga é o compositor).
    pub fn validation_active(&self) -> bool {
        self.debug.is_some()
    }

    /// `PFN_vkGetInstanceProcAddr` do loader — o campo homônimo de
    /// `retro_hw_render_interface_vulkan`.
    pub fn get_instance_proc_addr(&self) -> vk::PFN_vkGetInstanceProcAddr {
        self.get_instance_proc_addr
    }

    /// `PFN_vkGetDeviceProcAddr` — idem.
    pub fn get_device_proc_addr(&self) -> vk::PFN_vkGetDeviceProcAddr {
        self.instance.fp_v1_0().get_device_proc_addr
    }

    fn pick_physical_device(
        instance: &ash::Instance,
        match_app: bool,
    ) -> Result<vk::PhysicalDevice, String> {
        // SAFETY: instância válida.
        let devices = unsafe { instance.enumerate_physical_devices() }
            .map_err(|e| format!("vkEnumeratePhysicalDevices: {e}"))?;
        if devices.is_empty() {
            return Err("nenhum VkPhysicalDevice".into());
        }
        // C3b: a GPU do app, pelo `deviceUUID` (`VkPhysicalDeviceIDProperties`,
        // Vulkan 1.1): o anel compartilhado exige o mesmo device físico — é o
        // que `VK_QUEUE_FAMILY_EXTERNAL` pressupõe ("the same underlying ...
        // physical device, and the same driver version ... as indicated by
        // VkPhysicalDeviceIDProperties::deviceUUID and ... driverUUID").
        let app = crate::gl_context::VK_INTEROP
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if let (true, Some(app)) = (match_app, app) {
            for &pd in &devices {
                let mut id = vk::PhysicalDeviceIDProperties::default();
                let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
                // SAFETY: instância ≥ 1.1 (piso do `VkConfig`).
                unsafe { instance.get_physical_device_properties2(pd, &mut props) };
                if id.device_uuid == app.device_uuid && id.driver_uuid == app.driver_uuid {
                    return Ok(pd);
                }
            }
            log::warn!("Vulkan no processo filho: GPU do app não encontrada pelo UUID");
        }
        // Prefere discreta (fase B: casar com o GPU que o wgpu escolheu, por
        // UUID / `REEMU_GPU`).
        let mut chosen = devices[0];
        for &pd in &devices {
            let props = unsafe { instance.get_physical_device_properties(pd) };
            if props.device_type == vk::PhysicalDeviceType::DISCRETE_GPU {
                chosen = pd;
                break;
            }
        }
        Ok(chosen)
    }

    fn pick_queue_family(instance: &ash::Instance, pd: vk::PhysicalDevice) -> Result<u32, String> {
        // SAFETY: pd válido.
        let families = unsafe { instance.get_physical_device_queue_family_properties(pd) };
        // A spec do libretro Vulkan exige uma queue com GRAPHICS **e** COMPUTE.
        let want = vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE;
        families
            .iter()
            .position(|f| f.queue_flags.contains(want))
            .map(|i| i as u32)
            .ok_or_else(|| "nenhuma queue family com GRAPHICS+COMPUTE".into())
    }

    /// Nome do device (log/diagnóstico).
    pub fn device_name(&self) -> String {
        let props = unsafe {
            self.instance
                .get_physical_device_properties(self.physical_device)
        };
        let raw = props.device_name.as_ptr();
        unsafe { CStr::from_ptr(raw) }
            .to_string_lossy()
            .into_owned()
    }
}

impl Drop for VkContext {
    fn drop(&mut self) {
        // SAFETY: nada mais usa o device a partir daqui (o core já foi
        // desativado pelo chamador); espera a GPU ficar ociosa.
        unsafe {
            let _ = self.device.device_wait_idle();
        }
        if !self.owns {
            return; // handles do compositor — ele destrói
        }
        // SAFETY: somos donos; o messenger tem que cair antes da instância.
        unsafe {
            self.device.destroy_device(None);
            // "destroy_device will always be called before the VkInstance"
            // (`libretro_vulkan.h`): o core já soltou o que era dele.
            if let Some(s) = self.present_surface.take() {
                s.destroy();
            }
            if let Some(d) = &self.debug {
                d.loader.destroy_debug_utils_messenger(d.handle, None);
            }
            self.instance.destroy_instance(None);
        }
    }
}

/// `(layers, instance_extensions)` a habilitar. Vazio se `want` for `false` ou
/// se o layer/extensão não estiverem instalados (avisa, mas não falha — validar
/// é opcional).
fn validation_bits(entry: &ash::Entry, want: bool) -> (Vec<*const c_char>, Vec<*const c_char>) {
    if !want {
        return (Vec::new(), Vec::new());
    }
    // SAFETY: entry carregado.
    let has_layer = unsafe { entry.enumerate_instance_layer_properties() }
        .unwrap_or_default()
        .iter()
        .any(|p| {
            // SAFETY: `layer_name` é um array NUL-terminado do loader.
            let name = unsafe { CStr::from_ptr(p.layer_name.as_ptr()) };
            name == VALIDATION_LAYER
        });
    // SAFETY: idem.
    let has_ext = unsafe { entry.enumerate_instance_extension_properties(None) }
        .unwrap_or_default()
        .iter()
        .any(|p| {
            let name = unsafe { CStr::from_ptr(p.extension_name.as_ptr()) };
            name == ash::ext::debug_utils::NAME
        });

    if !has_layer || !has_ext {
        log::warn!(
            "REEMU_VK_VALIDATION pedido mas indisponível (layer={has_layer}, \
             debug_utils={has_ext}) — instale `vulkan-validationlayers`"
        );
        return (Vec::new(), Vec::new());
    }
    log::info!("validação Vulkan LIGADA ({VALIDATION_LAYER:?})");
    (
        vec![VALIDATION_LAYER.as_ptr()],
        vec![ash::ext::debug_utils::NAME.as_ptr()],
    )
}

fn setup_debug_messenger(entry: &ash::Entry, instance: &ash::Instance) -> Option<DebugMessenger> {
    use vk::DebugUtilsMessageSeverityFlagsEXT as Sev;
    use vk::DebugUtilsMessageTypeFlagsEXT as Ty;

    let loader = ash::ext::debug_utils::Instance::new(entry, instance);
    let ci = vk::DebugUtilsMessengerCreateInfoEXT::default()
        .message_severity(Sev::ERROR | Sev::WARNING | Sev::INFO)
        // VALIDATION cobre uso incorreto da API; a sincronização (o que mais
        // importa aqui) sai em VALIDATION quando o synchronization2 validation
        // está ligado no layer.
        .message_type(Ty::VALIDATION | Ty::PERFORMANCE | Ty::GENERAL)
        .pfn_user_callback(Some(debug_callback));
    // SAFETY: `ci` vive até o fim da chamada; o handle é destruído no Drop.
    match unsafe { loader.create_debug_utils_messenger(&ci, None) } {
        Ok(handle) => Some(DebugMessenger { loader, handle }),
        Err(e) => {
            log::warn!("vkCreateDebugUtilsMessengerEXT: {e}");
            None
        }
    }
}

unsafe extern "system" fn debug_callback(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    _types: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    _user: *mut std::ffi::c_void,
) -> vk::Bool32 {
    use vk::DebugUtilsMessageSeverityFlagsEXT as Sev;
    if data.is_null() {
        return vk::FALSE;
    }
    // SAFETY: o layer garante `data` válido pela duração do callback.
    let msg = unsafe {
        let d = &*data;
        if d.p_message.is_null() {
            return vk::FALSE;
        }
        CStr::from_ptr(d.p_message).to_string_lossy().into_owned()
    };
    if severity.contains(Sev::ERROR) {
        log::error!("[vulkan] {msg}");
    } else if severity.contains(Sev::WARNING) {
        log::warn!("[vulkan] {msg}");
    } else {
        log::debug!("[vulkan] {msg}");
    }
    vk::FALSE // nunca aborta a chamada que gerou a mensagem
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "precisa de uma ICD Vulkan (libvulkan + GPU/lavapipe)"]
    fn creates_instance_and_device() {
        let ctx = VkContext::create(&VkConfig::default()).expect("criar contexto Vulkan");
        assert_ne!(ctx.queue, vk::Queue::null());
        assert!(!ctx.device_name().is_empty());
        eprintln!("device: {}", ctx.device_name());
    }
}
