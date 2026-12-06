//! Tipos C de `libretro_d3d11.h` e `libretro_d3d12.h` (libretro-common
//! `ae22debd`), só no Windows. Os ponteiros COM (`ID3D11Device*`…) ficam
//! como `*mut c_void`: a struct é só o contrato de memória com o core; quem
//! fala COM é o `d3d11_context`, pelo crate `windows`.
//!
//! Plano e fontes: docs/ai-context/24-direct3d-por-core.md.

#![allow(non_camel_case_types, dead_code)]

use std::os::raw::{c_int, c_uint, c_void};

/// `enum retro_hw_render_interface_type` (libretro.h).
pub const RETRO_HW_RENDER_INTERFACE_D3D11: c_uint = 3;
pub const RETRO_HW_RENDER_INTERFACE_D3D12: c_uint = 4;

/// `enum retro_hw_render_context_negotiation_interface_type` (libretro.h).
pub const RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_D3D12: c_uint = 1;
pub const RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_D3D11: c_uint = 2;

/// `libretro_d3d11.h`: versão da interface de negociação do D3D11.
pub const RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_D3D11_VERSION: c_uint = 1;
/// `libretro_d3d12.h`: versão da interface de negociação do D3D12.
pub const RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_D3D12_VERSION: c_uint = 1;

pub const RETRO_HW_RENDER_INTERFACE_D3D11_VERSION: c_uint = 1;
pub const RETRO_HW_RENDER_INTERFACE_D3D11_VERSION_2: c_uint = 2;
pub const RETRO_HW_RENDER_INTERFACE_D3D12_VERSION: c_uint = 1;
pub const RETRO_HW_RENDER_INTERFACE_D3D12_VERSION_2: c_uint = 2;

/// `struct retro_hw_render_interface_d3d11`. Os campos de `lock_context` em
/// diante só existem na v2: um core na v1 não os lê.
#[repr(C)]
pub struct retro_hw_render_interface_d3d11 {
    pub interface_type: c_uint,
    pub interface_version: c_uint,
    pub handle: *mut c_void,
    /// `ID3D11Device*`
    pub device: *mut c_void,
    /// `ID3D11DeviceContext*` (o contexto imediato)
    pub context: *mut c_void,
    /// `D3D_FEATURE_LEVEL`
    pub feature_level: c_int,
    /// `pD3DCompile`
    pub d3d_compile: *const c_void,
    // --- v2 ---
    pub lock_context: Option<unsafe extern "C" fn(handle: *mut c_void) -> bool>,
    pub unlock_context: Option<unsafe extern "C" fn(handle: *mut c_void)>,
    /// `void (*)(void*, ID3D11Texture2D*)`
    pub set_texture: Option<unsafe extern "C" fn(handle: *mut c_void, texture: *mut c_void)>,
    pub get_sync_index: Option<unsafe extern "C" fn(handle: *mut c_void) -> c_uint>,
    pub get_sync_index_mask: Option<unsafe extern "C" fn(handle: *mut c_void) -> c_uint>,
    pub wait_sync_index: Option<unsafe extern "C" fn(handle: *mut c_void)>,
}

/// `struct retro_hw_render_interface_d3d12`. Os campos de `get_sync_index` em
/// diante só existem na v2.
#[repr(C)]
pub struct retro_hw_render_interface_d3d12 {
    pub interface_type: c_uint,
    pub interface_version: c_uint,
    pub handle: *mut c_void,
    /// `ID3D12Device*`
    pub device: *mut c_void,
    /// `ID3D12CommandQueue*`
    pub queue: *mut c_void,
    /// `pD3DCompile`
    pub d3d_compile: *const c_void,
    /// `D3D12_RESOURCE_STATES`
    pub required_state: c_int,
    /// `void (*)(void*, ID3D12Resource*, DXGI_FORMAT)`
    pub set_texture:
        Option<unsafe extern "C" fn(handle: *mut c_void, texture: *mut c_void, format: c_int)>,
    // --- v2 ---
    pub get_sync_index: Option<unsafe extern "C" fn(handle: *mut c_void) -> c_uint>,
    pub get_sync_index_mask: Option<unsafe extern "C" fn(handle: *mut c_void) -> c_uint>,
    pub wait_sync_index: Option<unsafe extern "C" fn(handle: *mut c_void)>,
    /// `void (*)(void*, ID3D12Resource*, DXGI_FORMAT, ID3D12Fence*, UINT64)`
    pub set_texture_fenced: Option<
        unsafe extern "C" fn(
            handle: *mut c_void,
            texture: *mut c_void,
            format: c_int,
            fence: *mut c_void,
            value: u64,
        ),
    >,
}

/// `struct retro_hw_render_context_negotiation_interface_d3d11` e `_d3d12`
/// (mesmo layout).
#[repr(C)]
pub struct retro_hw_render_context_negotiation_interface_d3d {
    pub interface_type: c_uint,
    pub interface_version: c_uint,
    pub max_render_interface_version: c_uint,
}

#[cfg(all(test, target_pointer_width = "64"))]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    /// Offsets pelas regras de alinhamento do C no x64: ponteiros em 8,
    /// enums e `unsigned` em 4.
    #[test]
    fn d3d11_interface_layout() {
        type T = retro_hw_render_interface_d3d11;
        assert_eq!(offset_of!(T, interface_version), 4);
        assert_eq!(offset_of!(T, handle), 8);
        assert_eq!(offset_of!(T, device), 16);
        assert_eq!(offset_of!(T, context), 24);
        assert_eq!(offset_of!(T, feature_level), 32);
        assert_eq!(offset_of!(T, d3d_compile), 40);
        assert_eq!(offset_of!(T, lock_context), 48);
        assert_eq!(offset_of!(T, unlock_context), 56);
        assert_eq!(offset_of!(T, set_texture), 64);
        assert_eq!(offset_of!(T, get_sync_index), 72);
        assert_eq!(offset_of!(T, get_sync_index_mask), 80);
        assert_eq!(offset_of!(T, wait_sync_index), 88);
        assert_eq!(size_of::<T>(), 96);
    }

    #[test]
    fn d3d12_interface_layout() {
        type T = retro_hw_render_interface_d3d12;
        assert_eq!(offset_of!(T, handle), 8);
        assert_eq!(offset_of!(T, device), 16);
        assert_eq!(offset_of!(T, queue), 24);
        assert_eq!(offset_of!(T, d3d_compile), 32);
        assert_eq!(offset_of!(T, required_state), 40);
        assert_eq!(offset_of!(T, set_texture), 48);
        assert_eq!(offset_of!(T, get_sync_index), 56);
        assert_eq!(offset_of!(T, get_sync_index_mask), 64);
        assert_eq!(offset_of!(T, wait_sync_index), 72);
        assert_eq!(offset_of!(T, set_texture_fenced), 80);
        assert_eq!(size_of::<T>(), 88);
    }

    #[test]
    fn negotiation_layout() {
        type T = retro_hw_render_context_negotiation_interface_d3d;
        assert_eq!(offset_of!(T, max_render_interface_version), 8);
        assert_eq!(size_of::<T>(), 12);
    }
}
