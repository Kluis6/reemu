//! HW render Direct3D 11 no processo filho (Fase 1 de
//! docs/ai-context/24-direct3d-por-core.md): device no adaptador do app,
//! `retro_hw_render_interface_d3d11` v1 e leitura do quadro pela CPU.
//!
//! Fontes (Microsoft Learn e libretro-common `ae22debd`):
//! - `D3D11CreateDevice`: com `pAdapter` não nulo, `DriverType` tem de ser
//!   `D3D_DRIVER_TYPE_UNKNOWN`; um array com 11_1 falha com `E_INVALIDARG`
//!   onde o runtime 11.1 não existe.
//! - `IDXGIFactory4::EnumAdapterByLuid`: o adaptador do LUID que o app passa.
//! - `libretro_d3d11.h` v1: o quadro é o SRV que o core deixa no slot 0 do
//!   pixel shader ao chamar `video_refresh(RETRO_HW_FRAME_BUFFER_VALID)`. O
//!   PPSSPP desvincula logo depois, então a cópia sai dentro do callback.
//! - `PSGetShaderResources` incrementa a referência do que devolve (o
//!   `Option<ID3D11ShaderResourceView>` solta no drop).
//! - `CopySubresourceRegion`: mesmo grupo de formato, sem multisample com
//!   box, box dentro do recurso de origem (fora dele é indefinido).
//! - `D3D11_USAGE_STAGING`: só cópia GPU↔CPU, não liga no pipeline.
//! - `Map` sem `D3D11_MAP_FLAG_DO_NOT_WAIT` espera a GPU liberar o recurso
//!   (inferido da descrição do flag: sem ele, a GPU "bloqueia a CPU"); as
//!   linhas se percorrem por `RowPitch`, que pode ter padding.
//!
//! Tudo roda na thread do core: o contexto imediato não pode ser usado por
//! duas threads ao mesmo tempo (`libretro_d3d11.h`, v1).

use crate::d3d_sys::{
    retro_hw_render_interface_d3d11, RETRO_HW_RENDER_INTERFACE_D3D11,
    RETRO_HW_RENDER_INTERFACE_D3D11_VERSION,
};
use std::os::raw::c_void;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::Foundation::{E_INVALIDARG, HMODULE, LUID};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11InfoQueue,
    ID3D11ShaderResourceView, ID3D11Texture2D, D3D11_BOX, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_DEBUG, D3D11_CREATE_DEVICE_FLAG, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
    D3D11_MESSAGE, D3D11_MESSAGE_SEVERITY_CORRUPTION, D3D11_MESSAGE_SEVERITY_ERROR,
    D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_TYPELESS, DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, DXGI_FORMAT_B8G8R8X8_TYPELESS, DXGI_FORMAT_B8G8R8X8_UNORM,
    DXGI_FORMAT_B8G8R8X8_UNORM_SRGB, DXGI_FORMAT_R8G8B8A8_TYPELESS, DXGI_FORMAT_R8G8B8A8_UNORM,
    DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIDevice, IDXGIFactory4,
};

/// Ordem dos canais do quadro do core, para virar RGBA8.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Channels {
    Rgba,
    Bgra,
    /// BGRX: o quarto byte não é alfa.
    Bgrx,
}

fn channels(format: DXGI_FORMAT) -> Option<Channels> {
    match format {
        DXGI_FORMAT_R8G8B8A8_TYPELESS
        | DXGI_FORMAT_R8G8B8A8_UNORM
        | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => Some(Channels::Rgba),
        DXGI_FORMAT_B8G8R8A8_TYPELESS
        | DXGI_FORMAT_B8G8R8A8_UNORM
        | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => Some(Channels::Bgra),
        DXGI_FORMAT_B8G8R8X8_TYPELESS
        | DXGI_FORMAT_B8G8R8X8_UNORM
        | DXGI_FORMAT_B8G8R8X8_UNORM_SRGB => Some(Channels::Bgrx),
        _ => None,
    }
}

struct Staging {
    texture: ID3D11Texture2D,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
}

/// Cópia emitida no `video_refresh`, esperando o `Map` depois do `retro_run`.
struct Pending {
    width: u32,
    height: u32,
    channels: Channels,
}

struct D3d11Context {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    info_queue: Option<ID3D11InfoQueue>,
    /// `d3dcompiler_47.dll`, carregada só da System32.
    compiler: HMODULE,
    /// Lida pelo core em `GET_HW_RENDER_INTERFACE`; endereço estável (Box).
    /// Só precisa viver enquanto o device viver.
    _interface: Box<retro_hw_render_interface_d3d11>,
    staging: Option<Staging>,
    pending: Option<Pending>,
    adapter: String,
    warned: Vec<&'static str>,
}

// SAFETY: o contexto só é usado na thread do core (criação no load,
// cópia no `video_refresh`, `Map` no `next_frame`, destruição no drop do
// `DesktopCore`). O `Mutex` existe porque o callback do core não recebe
// `&mut` de ninguém; ele nunca é disputado por outra thread.
unsafe impl Send for D3d11Context {}

impl D3d11Context {
    fn warn_once(&mut self, key: &'static str, msg: impl FnOnce() -> String) {
        if !self.warned.contains(&key) {
            self.warned.push(key);
            log::warn!("D3D11: {}", msg());
        }
    }
}

impl Drop for D3d11Context {
    fn drop(&mut self) {
        drain_debug_messages(self.info_queue.as_ref());
        // Os objetos COM soltam no drop dos campos; a DLL do compilador
        // depois de todos (o core já recebeu `context_destroy`).
        if !self.compiler.is_invalid() {
            // SAFETY: handle nosso, de `LoadLibraryExW`.
            unsafe {
                let _ = windows_sys::Win32::Foundation::FreeLibrary(self.compiler.0 as _);
            }
        }
    }
}

static ACTIVE: Mutex<Option<D3d11Context>> = Mutex::new(None);

fn active() -> std::sync::MutexGuard<'static, Option<D3d11Context>> {
    ACTIVE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Tempos do `Map` (espera da GPU + leitura), desde a última leitura.
#[derive(Debug, Default, Clone, Copy)]
pub struct D3d11Stats {
    pub frames: u64,
    pub map_wait: Duration,
    pub copy: Duration,
    pub worst: Duration,
    /// Mensagens de erro ou corrupção da camada de depuração (só com
    /// `REEMU_D3D_DEBUG=1`).
    pub debug_errors: u64,
}

static STATS: Mutex<D3d11Stats> = Mutex::new(D3d11Stats {
    frames: 0,
    map_wait: Duration::ZERO,
    copy: Duration::ZERO,
    worst: Duration::ZERO,
    debug_errors: 0,
});

fn stats() -> std::sync::MutexGuard<'static, D3d11Stats> {
    STATS.lock().unwrap_or_else(|p| p.into_inner())
}

/// Lê e zera. `None` se nenhum quadro D3D11 foi lido e não houve erro.
pub fn take_stats() -> Option<D3d11Stats> {
    if let Some(ctx) = active().as_ref() {
        drain_debug_messages(ctx.info_queue.as_ref());
    }
    let s = std::mem::take(&mut *stats());
    (s.frames > 0 || s.debug_errors > 0).then_some(s)
}

/// Nome do adaptador do device ativo (diagnóstico).
pub fn adapter_name() -> Option<String> {
    active().as_ref().map(|c| c.adapter.clone())
}

/// Registra no log as mensagens guardadas pela camada de depuração e conta
/// erros e corrupções nas estatísticas.
fn drain_debug_messages(queue: Option<&ID3D11InfoQueue>) {
    let Some(q) = queue else { return };
    // SAFETY: `GetMessage` em duas chamadas, como manda a referência:
    // primeiro o tamanho, depois um buffer alinhado desse tamanho.
    unsafe {
        let n = q.GetNumStoredMessages();
        let mut errors = 0;
        for i in 0..n {
            let mut len = 0usize;
            if q.GetMessage(i, None, &mut len).is_err() || len == 0 {
                continue;
            }
            let mut buf = vec![0u64; len.div_ceil(8)];
            let msg = buf.as_mut_ptr() as *mut D3D11_MESSAGE;
            if q.GetMessage(i, Some(msg), &mut len).is_err() {
                continue;
            }
            let m = &*msg;
            let text = std::slice::from_raw_parts(m.pDescription, m.DescriptionByteLength);
            let text = String::from_utf8_lossy(text);
            let text = text.trim_end_matches('\0');
            if m.Severity == D3D11_MESSAGE_SEVERITY_ERROR
                || m.Severity == D3D11_MESSAGE_SEVERITY_CORRUPTION
            {
                errors += 1;
                log::error!("camada de depuração D3D11: {text}");
            } else {
                log::debug!("camada de depuração D3D11: {text}");
            }
        }
        q.ClearStoredMessages();
        stats().debug_errors += errors;
    }
}

/// LUID de `REEMU_D3D_LUID` (hexadecimal de 64 bits: `HighPart` nos 32 de
/// cima). O app o tira de `VkPhysicalDeviceIDProperties::deviceLUID`.
fn luid_from_env() -> Option<LUID> {
    let v = std::env::var("REEMU_D3D_LUID").ok()?;
    let n = u64::from_str_radix(v.trim().trim_start_matches("0x"), 16).ok()?;
    Some(LUID {
        LowPart: n as u32,
        HighPart: (n >> 32) as i32,
    })
}

fn debug_wanted() -> bool {
    matches!(
        std::env::var("REEMU_D3D_DEBUG").as_deref(),
        Ok("1") | Ok("true")
    )
}

fn load_compiler() -> Result<(HMODULE, *const c_void), String> {
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };
    let name: Vec<u16> = "d3dcompiler_47.dll\0".encode_utf16().collect();
    // SAFETY: nome terminado em zero; busca só na System32, para não
    // carregar uma DLL com esse nome da pasta do jogo ou do core.
    unsafe {
        let module = LoadLibraryExW(
            name.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if module.is_null() {
            return Err("d3dcompiler_47.dll não encontrada na System32".into());
        }
        let Some(proc) = GetProcAddress(module, c"D3DCompile".as_ptr().cast()) else {
            windows_sys::Win32::Foundation::FreeLibrary(module);
            return Err("D3DCompile ausente em d3dcompiler_47.dll".into());
        };
        Ok((HMODULE(module), proc as *const c_void))
    }
}

fn create_device(
    adapter: Option<&IDXGIAdapter>,
    flags: D3D11_CREATE_DEVICE_FLAG,
) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext, D3D_FEATURE_LEVEL)> {
    let driver = if adapter.is_some() {
        D3D_DRIVER_TYPE_UNKNOWN
    } else {
        D3D_DRIVER_TYPE_HARDWARE
    };
    type Created = (ID3D11Device, ID3D11DeviceContext, D3D_FEATURE_LEVEL);
    let attempt = |levels: &[D3D_FEATURE_LEVEL]| -> windows::core::Result<Created> {
        let (mut device, mut context, mut level) = (None, None, D3D_FEATURE_LEVEL::default());
        // SAFETY: ponteiros de saída locais.
        unsafe {
            D3D11CreateDevice(
                adapter,
                driver,
                HMODULE::default(),
                flags,
                Some(levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut level),
                Some(&mut context),
            )?;
        }
        Ok((device.unwrap(), context.unwrap(), level))
    };
    match attempt(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]) {
        Err(e) if e.code() == E_INVALIDARG => attempt(&[D3D_FEATURE_LEVEL_11_0]),
        other => other,
    }
}

fn adapter_description(device: &ID3D11Device) -> String {
    // SAFETY: consultas COM sem efeito colateral.
    unsafe {
        device
            .cast::<IDXGIDevice>()
            .and_then(|d| d.GetAdapter())
            .and_then(|a| a.GetDesc())
            .map(|d| {
                let end = d.Description.iter().position(|&c| c == 0).unwrap_or(128);
                String::from_utf16_lossy(&d.Description[..end])
            })
            .unwrap_or_else(|_| "?".into())
    }
}

/// Cria o device e publica a interface v1. Devolve o ponteiro da
/// `retro_hw_render_interface_d3d11`, válido até [`destroy`].
pub(crate) fn create() -> Result<usize, String> {
    let adapter = match luid_from_env() {
        Some(luid) => {
            // SAFETY: chamadas DXGI com argumentos por valor.
            let a = unsafe {
                CreateDXGIFactory1::<IDXGIFactory4>()
                    .and_then(|f| f.EnumAdapterByLuid::<IDXGIAdapter>(luid))
            }
            .map_err(|e| {
                format!(
                    "adaptador do LUID {:08x}{:08x}: {e}",
                    luid.HighPart, luid.LowPart
                )
            })?;
            Some(a)
        }
        None => None,
    };
    let debug = debug_wanted();
    let flags = if debug {
        D3D11_CREATE_DEVICE_DEBUG
    } else {
        D3D11_CREATE_DEVICE_FLAG(0)
    };
    let (device, context, level) = create_device(adapter.as_ref(), flags).map_err(|e| {
        if debug {
            format!(
                "D3D11CreateDevice com a camada de depuração: {e} (instale \"Ferramentas \
                 Gráficas\" nos recursos opcionais do Windows ou tire REEMU_D3D_DEBUG)"
            )
        } else {
            format!("D3D11CreateDevice: {e}")
        }
    })?;
    let info_queue = if debug {
        device.cast::<ID3D11InfoQueue>().ok()
    } else {
        None
    };
    let (compiler, d3d_compile) = load_compiler()?;
    let adapter = adapter_description(&device);
    let mut interface = Box::new(retro_hw_render_interface_d3d11 {
        interface_type: RETRO_HW_RENDER_INTERFACE_D3D11,
        interface_version: RETRO_HW_RENDER_INTERFACE_D3D11_VERSION,
        handle: std::ptr::null_mut(),
        device: device.as_raw(),
        context: context.as_raw(),
        feature_level: level.0,
        d3d_compile,
        // v2 fica para quando a negociação for respondida (Fase 2+).
        lock_context: None,
        unlock_context: None,
        set_texture: None,
        get_sync_index: None,
        get_sync_index_mask: None,
        wait_sync_index: None,
    });
    let ptr: *mut retro_hw_render_interface_d3d11 = &mut *interface;
    interface.handle = ptr.cast();
    log::info!(
        "D3D11 pronto: {adapter}, nível 0x{:x}, depuração {debug}",
        level.0
    );
    *active() = Some(D3d11Context {
        device,
        context,
        info_queue,
        compiler,
        _interface: interface,
        staging: None,
        pending: None,
        adapter,
        warned: Vec::new(),
    });
    *stats() = D3d11Stats::default();
    Ok(ptr as usize)
}

/// Solta o device, os objetos COM e o compilador. O core já recebeu
/// `context_destroy`.
pub(crate) fn destroy() {
    let ctx = active().take();
    drop(ctx);
}

/// Dentro do `video_refresh(RETRO_HW_FRAME_BUFFER_VALID)`: copia o quadro do
/// slot 0 para a textura de staging. O `Map` fica para [`read_frame`].
pub(crate) fn capture(width: u32, height: u32) {
    let mut guard = active();
    let Some(ctx) = guard.as_mut() else { return };
    ctx.pending = None;

    let mut views: [Option<ID3D11ShaderResourceView>; 1] = [None];
    // SAFETY: contexto imediato, na thread do core.
    unsafe { ctx.context.PSGetShaderResources(0, Some(&mut views)) };
    let Some(view) = views[0].take() else {
        ctx.warn_once("srv", || {
            "o core não deixou textura no slot 0 do pixel shader (v1)".into()
        });
        return;
    };
    // SAFETY: consultas COM sobre o SRV que acabamos de receber.
    let texture = match unsafe { view.GetResource() }.and_then(|r| r.cast::<ID3D11Texture2D>()) {
        Ok(t) => t,
        Err(e) => {
            ctx.warn_once("tex", || format!("o slot 0 não é uma Texture2D: {e}"));
            return;
        }
    };
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: ponteiro de saída local.
    unsafe { texture.GetDesc(&mut desc) };
    if desc.SampleDesc.Count > 1 {
        ctx.warn_once("msaa", || {
            format!(
                "quadro com multisample ({}x) ainda sem suporte",
                desc.SampleDesc.Count
            )
        });
        return;
    }
    let Some(channels) = channels(desc.Format) else {
        let format = desc.Format.0;
        ctx.warn_once("format", || {
            format!("formato DXGI {format} ainda sem conversão")
        });
        return;
    };
    // Box dentro do recurso de origem (fora dele é indefinido).
    let (w, h) = (width.min(desc.Width), height.min(desc.Height));
    if w == 0 || h == 0 {
        return;
    }

    let reuse = ctx
        .staging
        .as_ref()
        .is_some_and(|s| s.width == w && s.height == h && s.format == desc.Format);
    if !reuse {
        let staging_desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: desc.Format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut out = None;
        // SAFETY: descrição e saída locais.
        if let Err(e) = unsafe {
            ctx.device
                .CreateTexture2D(&staging_desc, None, Some(&mut out))
        } {
            ctx.warn_once("staging", || format!("textura de staging {w}x{h}: {e}"));
            return;
        }
        ctx.staging = out.map(|texture| Staging {
            texture,
            width: w,
            height: h,
            format: desc.Format,
        });
    }
    let Some(staging) = ctx.staging.as_ref() else {
        return;
    };
    let region = D3D11_BOX {
        left: 0,
        top: 0,
        front: 0,
        right: w,
        bottom: h,
        back: 1,
    };
    // SAFETY: mesmo formato, sem multisample, box dentro da origem.
    // Subrecurso 0: o mip 0 da primeira fatia, que é o que os cores
    // conhecidos ligam no slot 0.
    unsafe {
        ctx.context
            .CopySubresourceRegion(&staging.texture, 0, 0, 0, 0, &texture, 0, Some(&region));
    }
    ctx.pending = Some(Pending {
        width: w,
        height: h,
        channels,
    });
}

/// Depois do `retro_run`: lê a cópia emitida no `video_refresh` como RGBA8
/// compacto (`w * 4` bytes por linha).
pub(crate) fn read_frame() -> Option<(Vec<u8>, u32, u32)> {
    let mut guard = active();
    let ctx = guard.as_mut()?;
    let pending = ctx.pending.take()?;
    let staging = ctx.staging.as_ref()?;
    let started = Instant::now();
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    // SAFETY: staging com `CPU_ACCESS_READ`, contexto imediato.
    if let Err(e) = unsafe {
        ctx.context
            .Map(&staging.texture, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
    } {
        ctx.warn_once("map", || format!("Map da staging: {e}"));
        return None;
    }
    let mapped_at = Instant::now();
    let (w, h) = (pending.width as usize, pending.height as usize);
    let row = w * 4;
    let mut out = Vec::with_capacity(row * h);
    for y in 0..h {
        // SAFETY: `RowPitch` vem do `Map`; cada linha tem ao menos `w * 4`
        // bytes válidos.
        let src = unsafe {
            std::slice::from_raw_parts(
                (mapped.pData as *const u8).add(y * mapped.RowPitch as usize),
                row,
            )
        };
        match pending.channels {
            Channels::Rgba => out.extend_from_slice(src),
            Channels::Bgra | Channels::Bgrx => {
                let opaque = pending.channels == Channels::Bgrx;
                for p in src.chunks_exact(4) {
                    out.extend_from_slice(&[p[2], p[1], p[0], if opaque { 255 } else { p[3] }]);
                }
            }
        }
    }
    // SAFETY: par do `Map` acima.
    unsafe { ctx.context.Unmap(&staging.texture, 0) };
    let done = Instant::now();
    let mut s = stats();
    s.frames += 1;
    s.map_wait += mapped_at - started;
    s.copy += done - mapped_at;
    s.worst = s.worst.max(done - started);
    Some((out, pending.width, pending.height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_order_of_known_formats() {
        assert_eq!(channels(DXGI_FORMAT_R8G8B8A8_UNORM), Some(Channels::Rgba));
        assert_eq!(channels(DXGI_FORMAT_B8G8R8A8_UNORM), Some(Channels::Bgra));
        assert_eq!(channels(DXGI_FORMAT_B8G8R8X8_UNORM), Some(Channels::Bgrx));
        assert_eq!(channels(DXGI_FORMAT(2)), None); // R32G32B32A32_FLOAT
    }

    /// Device real, cópia e leitura de uma textura conhecida, sem core.
    /// Precisa de GPU com D3D11; com `REEMU_D3D_DEBUG=1`, da camada de
    /// depuração instalada.
    #[test]
    #[ignore = "precisa de GPU D3D11"]
    fn device_copy_and_read_back() {
        create().expect("device D3D11");
        let (w, h) = (8u32, 4u32);
        let pixels: Vec<u8> = (0..w * h)
            .flat_map(|i| [i as u8, 0x40, 0x80, 0xff])
            .collect();
        let guard = active();
        let ctx = guard.as_ref().unwrap();
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: windows::Win32::Graphics::Direct3D11::D3D11_USAGE_DEFAULT,
            BindFlags: windows::Win32::Graphics::Direct3D11::D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let init = windows::Win32::Graphics::Direct3D11::D3D11_SUBRESOURCE_DATA {
            pSysMem: pixels.as_ptr().cast(),
            SysMemPitch: w * 4,
            SysMemSlicePitch: 0,
        };
        let (mut tex, mut srv) = (None, None);
        unsafe {
            ctx.device
                .CreateTexture2D(&desc, Some(&init), Some(&mut tex))
                .unwrap();
            ctx.device
                .CreateShaderResourceView(tex.as_ref().unwrap(), None, Some(&mut srv))
                .unwrap();
            ctx.context.PSSetShaderResources(0, Some(&[srv.clone()]));
        }
        drop(guard);
        capture(w, h);
        let (rgba, rw, rh) = read_frame().expect("quadro lido");
        assert_eq!((rw, rh), (w, h));
        // BGRA → RGBA: o canal 0 do quadro vira o 2 da saída.
        assert_eq!(&rgba[..8], &[0x80, 0x40, 0, 0xff, 0x80, 0x40, 1, 0xff]);
        let s = take_stats().unwrap();
        assert_eq!(s.debug_errors, 0);
        destroy();
    }
}
