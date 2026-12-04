//! Negociação Vulkan v2 do libretro no processo filho (C3): os wrappers que
//! o app entrega ao `create_instance` e ao `create_device2` do core.
//!
//! Contrato (`libretro_vulkan.h`, `retro_hw_render_context_negotiation_interface_vulkan`):
//! - "Rather than call vkCreateInstance directly, a core must call the
//!   CreateInstance wrapper"; o app pode somar extensões e camadas, e "is
//!   free to bump the instance creation apiVersion".
//! - "Rather than call vkCreateDevice directly, a core must call the
//!   CreateDevice wrapper ... This allows the frontend to add additional
//!   extensions that it requires". O app "must not disable features
//!   requested by application" nem somar robustez: só soma extensões e não
//!   toca no `pNext`.
//!
//! Na v1 o app só passa a lista de extensões e confia que o core a respeite
//! (o `vk_hook` cobre o core que a ignora). Na v2 é o app que cria a
//! instância e o device, então as extensões do anel entram sempre.

use ash::vk;
use std::ffi::{c_char, c_void, CStr, CString};

/// O que os wrappers precisam; vai ao core como `opaque` e vive (num `Box`)
/// até o fim da negociação.
pub(crate) struct V2Wrap {
    pub create_instance: vk::PFN_vkCreateInstance,
    /// Camadas e extensões da instância que o app exige (validação, surface).
    /// Ponteiros para strings estáticas.
    pub instance_layers: Vec<*const c_char>,
    pub instance_extensions: Vec<*const c_char>,
    /// Piso do `apiVersion` (1.1: memória e semáforos externos).
    pub min_api_version: u32,
    /// `vkCreateDevice` da instância; preenchido depois que ela existe.
    pub create_device: Option<vk::PFN_vkCreateDevice>,
    /// Extensões do anel a somar no device.
    pub device_extensions: Vec<&'static CStr>,
    /// Instância criada pelo wrapper (para conferir a que o core devolve).
    pub instance: vk::Instance,
    /// Extensões realmente ligadas no último device criado pelo wrapper.
    pub enabled: Option<Vec<CString>>,
}

/// Junta `extra` a `base` sem repetir ("ppEnabledExtensionNames must not
/// contain duplicates", `VkDeviceCreateInfo` e `VkInstanceCreateInfo`).
///
/// # Safety
/// Todos os ponteiros são strings C válidas.
unsafe fn merge(
    base: *const *const c_char,
    count: u32,
    extra: &[*const c_char],
) -> Vec<*const c_char> {
    let mut out: Vec<*const c_char> = if count > 0 && !base.is_null() {
        std::slice::from_raw_parts(base, count as usize).to_vec()
    } else {
        Vec::new()
    };
    for &e in extra {
        if !out.iter().any(|&n| CStr::from_ptr(n) == CStr::from_ptr(e)) {
            out.push(e);
        }
    }
    out
}

/// `retro_vulkan_create_instance_wrapper_t`.
pub(crate) unsafe extern "C" fn create_instance(
    opaque: *mut c_void,
    create_info: *const vk::InstanceCreateInfo<'static>,
) -> vk::Instance {
    if opaque.is_null() || create_info.is_null() {
        return vk::Instance::null();
    }
    let w = &mut *(opaque as *mut V2Wrap);
    let mut ci = *create_info;
    let layers = merge(
        ci.pp_enabled_layer_names,
        ci.enabled_layer_count,
        &w.instance_layers,
    );
    let exts = merge(
        ci.pp_enabled_extension_names,
        ci.enabled_extension_count,
        &w.instance_extensions,
    );
    let mut app = if ci.p_application_info.is_null() {
        vk::ApplicationInfo::default()
    } else {
        *ci.p_application_info
    };
    app.api_version = app.api_version.max(w.min_api_version);
    ci.p_application_info = &app;
    ci.enabled_layer_count = layers.len() as u32;
    ci.pp_enabled_layer_names = layers.as_ptr();
    ci.enabled_extension_count = exts.len() as u32;
    ci.pp_enabled_extension_names = exts.as_ptr();
    let mut instance = vk::Instance::null();
    let r = (w.create_instance)(&ci, std::ptr::null(), &mut instance);
    if r != vk::Result::SUCCESS {
        log::warn!("negociação Vulkan v2: vkCreateInstance do core falhou ({r})");
        return vk::Instance::null();
    }
    w.instance = instance;
    instance
}

/// `retro_vulkan_create_device_wrapper_t`.
pub(crate) unsafe extern "C" fn create_device(
    gpu: vk::PhysicalDevice,
    opaque: *mut c_void,
    create_info: *const vk::DeviceCreateInfo<'static>,
) -> vk::Device {
    if opaque.is_null() || create_info.is_null() {
        return vk::Device::null();
    }
    let w = &mut *(opaque as *mut V2Wrap);
    let Some(real) = w.create_device else {
        return vk::Device::null();
    };
    let mut ci = *create_info;
    let add: Vec<*const c_char> = w.device_extensions.iter().map(|e| e.as_ptr()).collect();
    let exts = merge(
        ci.pp_enabled_extension_names,
        ci.enabled_extension_count,
        &add,
    );
    ci.enabled_extension_count = exts.len() as u32;
    ci.pp_enabled_extension_names = exts.as_ptr();
    let mut device = vk::Device::null();
    let r = real(gpu, &ci, std::ptr::null(), &mut device);
    if r != vk::Result::SUCCESS {
        log::warn!("negociação Vulkan v2: vkCreateDevice do core falhou ({r})");
        return vk::Device::null();
    }
    w.enabled = Some(exts.iter().map(|&n| CStr::from_ptr(n).to_owned()).collect());
    device
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_adds_each_name_once() {
        let a = c"VK_KHR_a".as_ptr();
        let b = c"VK_KHR_b".as_ptr();
        let base = [a];
        // SAFETY: strings C estáticas.
        let out = unsafe { merge(base.as_ptr(), 1, &[b, c"VK_KHR_a".as_ptr()]) };
        let names: Vec<_> = out
            .iter()
            .map(|&p| unsafe { CStr::from_ptr(p) }.to_str().unwrap())
            .collect();
        assert_eq!(names, ["VK_KHR_a", "VK_KHR_b"]);
        // Lista vazia do core: só as do app.
        let out = unsafe { merge(std::ptr::null(), 0, &[b]) };
        assert_eq!(out.len(), 1);
    }
}
