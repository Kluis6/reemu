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
//!
//! Cópia zero (Fase 2): com o app aceitando, o quadro vai para um anel de 3
//! texturas compartilhadas com o Vulkan dele, sem passar pela CPU. Fontes:
//! - `D3D11_RESOURCE_MISC_FLAG`: `SHARED_NTHANDLE` + `SHARED_KEYEDMUTEX` é a
//!   combinação recomendada; `SHARED` e `SHARED_KEYEDMUTEX` se excluem; sem
//!   flags `D3D11_CPU_ACCESS`.
//! - `IDXGIResource1::CreateSharedHandle`: uma vez por recurso, `lpName`
//!   nulo quando o outro lado abre pelo handle, e quem cria fecha com
//!   `CloseHandle`.
//! - `IDXGIKeyedMutex::AcquireSync`: recém-criado, só a chave 0 entra;
//!   depois, a chave do último `ReleaseSync`. `WAIT_TIMEOUT` e
//!   `WAIT_ABANDONED` passam no `SUCCEEDED`, então o HRESULT é conferido
//!   por igualdade. Aqui: o filho entra com 0 e sai com 1; o app (Vulkan,
//!   `VkWin32KeyedMutexAcquireReleaseInfoKHR`) entra com 1 e sai com 0.

use crate::d3d_sys::{
    retro_hw_render_interface_d3d11, RETRO_HW_RENDER_INTERFACE_D3D11,
    RETRO_HW_RENDER_INTERFACE_D3D11_VERSION, RETRO_HW_RENDER_INTERFACE_D3D11_VERSION_2,
};
use std::os::raw::c_void;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, E_INVALIDARG, HANDLE, HMODULE, LUID, S_OK};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11InfoQueue,
    ID3D11ShaderResourceView, ID3D11Texture2D, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_DEBUG,
    D3D11_CREATE_DEVICE_FLAG, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_MESSAGE,
    D3D11_MESSAGE_SEVERITY_CORRUPTION, D3D11_MESSAGE_SEVERITY_ERROR,
    D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX, D3D11_RESOURCE_MISC_SHARED_NTHANDLE, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_TYPELESS, DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, DXGI_FORMAT_B8G8R8X8_TYPELESS, DXGI_FORMAT_B8G8R8X8_UNORM,
    DXGI_FORMAT_B8G8R8X8_UNORM_SRGB, DXGI_FORMAT_R8G8B8A8_TYPELESS, DXGI_FORMAT_R8G8B8A8_UNORM,
    DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIDevice, IDXGIFactory4, IDXGIKeyedMutex, IDXGIResource1,
    DXGI_SHARED_RESOURCE_READ, DXGI_SHARED_RESOURCE_WRITE,
};

/// Ordem dos canais do quadro do core, para virar RGBA8.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Channels {
    Rgba,
    Bgra,
    /// BGRX: o quarto byte não é alfa.
    Bgrx,
}

pub(crate) fn channels(format: DXGI_FORMAT) -> Option<Channels> {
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

#[derive(Default)]
struct Slot {
    staging: Option<Staging>,
    pending: Option<Pending>,
}

/// `REEMU_D3D_READBACK=sync`: lê o quadro que acabou de ser copiado,
/// esperando a GPU (a Fase 1). O padrão lê o anterior, com um quadro de
/// atraso e sem espera.
pub(crate) fn sync_readback() -> bool {
    std::env::var("REEMU_D3D_READBACK").is_ok_and(|v| v.eq_ignore_ascii_case("sync"))
}

/// `REEMU_D3D_FLUSH=0` desliga o `Flush` depois da cópia (para medir).
fn flush_wanted() -> bool {
    std::env::var("REEMU_D3D_FLUSH").map_or(true, |v| v != "0")
}

/// Cópia emitida no `video_refresh`, esperando o `Map` depois do `retro_run`.
struct Pending {
    width: u32,
    height: u32,
    channels: Channels,
}

/// Pedido do anel compartilhado ao app, que o core-host manda
/// (`take_ring_request`): os handles NT valem no processo do filho; o app
/// duplica do lado dele.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedRingRequest {
    pub width: u32,
    pub height: u32,
    /// `DXGI_FORMAT` das texturas.
    pub format: u32,
    pub handles: Vec<u64>,
    /// Direct3D 12: fences compartilhadas por slot (`d3d12_context`). Vazias
    /// no D3D11, que sincroniza pelo keyed mutex.
    pub ready_fences: Vec<u64>,
    pub free_fences: Vec<u64>,
}

/// Texturas no anel compartilhado: o core desenha num quadro enquanto o app
/// mostra outro e um terceiro espera.
pub(crate) const RING: usize = 3;
/// Espera máxima do `AcquireSync` (o app solta a chave 0 ao terminar a cópia
/// dele, bem antes do slot voltar).
const ACQUIRE_TIMEOUT_MS: u32 = 100;

static RING_REQUEST: Mutex<Option<SharedRingRequest>> = Mutex::new(None);
/// Tamanho do anel que o app importou (`ring_accepted`).
static RING_ACCEPTED: Mutex<Option<(u32, u32)>> = Mutex::new(None);

/// O core-host lê e manda ao app.
pub fn take_ring_request() -> Option<SharedRingRequest> {
    RING_REQUEST
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take()
}

/// O app importou o anel `width`×`height`: os próximos quadros vão por ele.
pub fn ring_accepted(width: u32, height: u32) {
    *RING_ACCEPTED.lock().unwrap_or_else(|p| p.into_inner()) = Some((width, height));
}

/// `REEMU_D3D_ZERO_COPY=0` (ou `REEMU_GL_INTEROP=0`, que desliga todo
/// interop) força a leitura pela CPU.
/// Só dentro do app: sem o `VkInteropId` dele no `Load` (o `--run`, os
/// testes da sessão sem GPU), não há quem importe o anel.
pub(crate) fn zero_copy_wanted() -> bool {
    crate::gl_interop_wanted()
        && std::env::var("REEMU_D3D_ZERO_COPY").map_or(true, |v| v != "0")
        && crate::gl_context::VK_INTEROP
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some()
}

struct SharedSlot {
    texture: ID3D11Texture2D,
    mutex: IDXGIKeyedMutex,
    handle: HANDLE,
    /// Mandado ao app e ainda não devolvido (`InteropSlotFree`).
    lent: bool,
}

impl Drop for SharedSlot {
    fn drop(&mut self) {
        // SAFETY: handle nosso, de `CreateSharedHandle`, fechado uma vez.
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

struct SharedRing {
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
    slots: Vec<SharedSlot>,
    accepted: bool,
    write: usize,
}

/// Formatos que o app importa no Vulkan com a mesma memória (o `_SRGB` e
/// os sem alfa ficam na leitura pela CPU).
/// Formato do anel para a textura do core, ou `None` se não há um que o
/// app importe. O anel é sempre `R8G8B8A8_UNORM` ou `B8G8R8A8_UNORM`; a
/// textura do core pode ser de outro formato do mesmo grupo (`_TYPELESS`,
/// `_UNORM_SRGB`), que o `CopySubresourceRegion` aceita: "formats must be
/// identical or at least from the same type group" (Microsoft Learn). O
/// Dolphin entrega `R8G8B8A8_TYPELESS`. Os bytes vão sem conversão.
pub(crate) fn ring_format(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    match format {
        DXGI_FORMAT_R8G8B8A8_UNORM
        | DXGI_FORMAT_R8G8B8A8_TYPELESS
        | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => Some(DXGI_FORMAT_R8G8B8A8_UNORM),
        DXGI_FORMAT_B8G8R8A8_UNORM
        | DXGI_FORMAT_B8G8R8A8_TYPELESS
        | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => Some(DXGI_FORMAT_B8G8R8A8_UNORM),
        _ => None,
    }
}

fn create_ring(
    device: &ID3D11Device,
    desc: &D3D11_TEXTURE2D_DESC,
    format: DXGI_FORMAT,
) -> Result<SharedRing, String> {
    let shared_desc = D3D11_TEXTURE2D_DESC {
        Width: desc.Width,
        Height: desc.Height,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: (D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0 | D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX.0)
            as u32,
    };
    let mut slots = Vec::with_capacity(RING);
    for i in 0..RING {
        let mut out = None;
        // SAFETY: descrição e saída locais.
        unsafe { device.CreateTexture2D(&shared_desc, None, Some(&mut out)) }
            .map_err(|e| format!("textura compartilhada {i}: {e}"))?;
        let texture = out.ok_or("textura compartilhada nula")?;
        let mutex = texture
            .cast::<IDXGIKeyedMutex>()
            .map_err(|e| format!("IDXGIKeyedMutex: {e}"))?;
        // SAFETY: recurso criado com `SHARED_NTHANDLE`, primeira chamada.
        let handle = unsafe {
            texture.cast::<IDXGIResource1>().and_then(|r| {
                r.CreateSharedHandle(
                    None,
                    DXGI_SHARED_RESOURCE_READ.0 | DXGI_SHARED_RESOURCE_WRITE.0,
                    PCWSTR::null(),
                )
            })
        }
        .map_err(|e| format!("CreateSharedHandle: {e}"))?;
        slots.push(SharedSlot {
            texture,
            mutex,
            handle,
            lent: false,
        });
    }
    Ok(SharedRing {
        width: desc.Width,
        height: desc.Height,
        format,
        slots,
        accepted: false,
        write: 0,
    })
}

/// Quadro pronto para o core-host mandar.
pub(crate) enum ReadFrame {
    /// Lido pela CPU, RGBA8 compacto.
    Rgba(Vec<u8>, u32, u32),
    /// Copiado para o slot do anel compartilhado; o app copia na GPU.
    Slot(u32, u32, u32),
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
    /// Par de stagings alternadas: a cópia do quadro N vai para uma enquanto a
    /// CPU lê a do quadro N-1, que a GPU já terminou (como o PBO do GL).
    slots: [Slot; 2],
    /// Slot que recebe a próxima cópia; o outro guarda o quadro anterior.
    next: usize,
    adapter: String,
    warned: Vec<&'static str>,
    /// Anel compartilhado com o app (cópia zero), se pedido.
    ring: Option<SharedRing>,
    /// A criação do anel falhou: fica na leitura pela CPU até o fim.
    ring_failed: bool,
    /// Slot copiado no último `video_refresh` (`slot, largura, altura`).
    ring_frame: Option<(u32, u32, u32)>,
    /// v2: a textura do quadro, entregue pelo core em `set_texture`.
    v2_texture: Option<ID3D11Texture2D>,
    /// v2: o app usou o contexto imediato (cópia ou `Map`) desde o último
    /// `unlock_context`; o próximo `lock_context` devolve `true`.
    touched: bool,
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

    /// Cópia zero: copia o quadro para um slot livre do anel compartilhado e
    /// devolve o slot. `None` = siga pela CPU (sem anel, app ainda não
    /// aceitou, formato fora da lista) ou descarte (nenhum slot livre).
    fn copy_to_ring(
        &mut self,
        texture: &ID3D11Texture2D,
        desc: &D3D11_TEXTURE2D_DESC,
        w: u32,
        h: u32,
    ) -> Option<u32> {
        if self.ring_failed || !zero_copy_wanted() {
            return None;
        }
        let Some(format) = ring_format(desc.Format) else {
            let format = desc.Format.0;
            self.warn_once("ring_format", || {
                format!("formato DXGI {format} fora do anel compartilhado — segue pela CPU")
            });
            return None;
        };
        let same_shape = self.ring.as_ref().is_some_and(|r| {
            r.width == desc.Width && r.height == desc.Height && r.format == format
        });
        if !same_shape {
            // Anel novo do tamanho da textura do core; o app responde com
            // `ring_accepted` e até lá o quadro segue pela CPU.
            self.ring = None;
            *RING_ACCEPTED.lock().unwrap_or_else(|p| p.into_inner()) = None;
            match create_ring(&self.device, desc, format) {
                Ok(ring) => {
                    log::info!(
                        "D3D11: anel compartilhado {}x{} (formato {}) pedido ao app",
                        ring.width,
                        ring.height,
                        ring.format.0
                    );
                    *RING_REQUEST.lock().unwrap_or_else(|p| p.into_inner()) =
                        Some(SharedRingRequest {
                            width: ring.width,
                            height: ring.height,
                            format: ring.format.0 as u32,
                            handles: ring.slots.iter().map(|s| s.handle.0 as u64).collect(),
                            ready_fences: Vec::new(),
                            free_fences: Vec::new(),
                        });
                    self.ring = Some(ring);
                }
                Err(e) => {
                    self.ring_failed = true;
                    log::warn!("D3D11: anel compartilhado: {e} — segue pela CPU");
                }
            }
            return None;
        }
        let ring = self.ring.as_mut()?;
        if !ring.accepted {
            let accepted = *RING_ACCEPTED.lock().unwrap_or_else(|p| p.into_inner());
            if accepted != Some((ring.width, ring.height)) {
                return None;
            }
            ring.accepted = true;
            // O quadro pendente da CPU não sai mais: o próximo já é do anel.
            for s in &mut self.slots {
                s.pending = None;
            }
            log::info!("D3D11: app importou o anel — quadro sem cópia pela CPU");
        }
        // Slots que o app devolveu (o mesmo aviso do interop GL).
        for s in std::mem::take(
            &mut *crate::gl_context::FREED_SLOTS
                .lock()
                .unwrap_or_else(|p| p.into_inner()),
        ) {
            if let Some(slot) = ring.slots.get_mut(s as usize) {
                slot.lent = false;
            }
        }
        let n = ring.slots.len();
        let Some(idx) = (0..n)
            .map(|k| (ring.write + k) % n)
            .find(|&i| !ring.slots[i].lent)
        else {
            // O app está atrás: descarta este quadro (ele mostraria um mais
            // novo de qualquer jeito).
            stats().dropped += 1;
            return Some(u32::MAX);
        };
        let slot = &mut ring.slots[idx];
        // SAFETY: interface viva; HRESULT conferido por igualdade, porque
        // `WAIT_TIMEOUT`/`WAIT_ABANDONED` contam como sucesso.
        let hr = unsafe {
            (Interface::vtable(&slot.mutex).AcquireSync)(
                Interface::as_raw(&slot.mutex),
                KEY_CHILD,
                ACQUIRE_TIMEOUT_MS,
            )
        };
        if hr != S_OK {
            // O app não soltou: deixa o slot de fora e descarta o quadro.
            slot.lent = true;
            let code = hr.0;
            self.warn_once("acquire", || {
                format!("AcquireSync do slot {idx}: 0x{code:08x} — quadro descartado")
            });
            stats().dropped += 1;
            return Some(u32::MAX);
        }
        let region = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: w,
            bottom: h,
            back: 1,
        };
        // SAFETY: mesmo formato e tamanho da origem, box dentro dela.
        unsafe {
            self.context.CopySubresourceRegion(
                &slot.texture,
                0,
                0,
                0,
                0,
                texture,
                0,
                Some(&region),
            );
        }
        // SAFETY: o slot é nosso desde o `AcquireSync` acima.
        if let Err(e) = unsafe { slot.mutex.ReleaseSync(KEY_APP) } {
            slot.lent = true;
            self.warn_once("release", || format!("ReleaseSync do slot {idx}: {e}"));
            stats().dropped += 1;
            return Some(u32::MAX);
        }
        slot.lent = true;
        ring.write = (idx + 1) % n;
        if flush_wanted() {
            // SAFETY: contexto imediato, na thread do core.
            unsafe { self.context.Flush() };
        }
        Some(idx as u32)
    }
}

/// Chave com que o filho entra no keyed mutex (a inicial) e com que o app
/// sai; e a de saída do filho, com que o app entra.
const KEY_CHILD: u64 = 0;
const KEY_APP: u64 = 1;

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
    /// Quadros que foram pelo anel compartilhado (sem `Map`).
    pub shared: u64,
    /// Quadros descartados por falta de slot livre no anel.
    pub dropped: u64,
}

static STATS: Mutex<D3d11Stats> = Mutex::new(D3d11Stats {
    frames: 0,
    map_wait: Duration::ZERO,
    copy: Duration::ZERO,
    worst: Duration::ZERO,
    debug_errors: 0,
    shared: 0,
    dropped: 0,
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
    (s.frames > 0 || s.debug_errors > 0 || s.dropped > 0).then_some(s)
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

/// O adaptador do Vulkan do app: `deviceLUID` que chega no `Load`
/// (`VkInteropId`). A especificação diz que os 8 bytes "can be cast to an
/// LUID object", então é a mesma memória lida como `LUID`.
/// `REEMU_D3D_LUID` (hexadecimal de 64 bits, `HighPart` nos 32 de cima)
/// tem precedência, para testes fora do app.
pub(crate) fn adapter_luid() -> Option<LUID> {
    if let Some(luid) = luid_from_env() {
        return Some(luid);
    }
    let bytes = crate::gl_context::VK_INTEROP
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()?
        .device_luid?;
    Some(luid_from_bytes(bytes))
}

fn luid_from_bytes(b: [u8; 8]) -> LUID {
    LUID {
        LowPart: u32::from_ne_bytes([b[0], b[1], b[2], b[3]]),
        HighPart: i32::from_ne_bytes([b[4], b[5], b[6], b[7]]),
    }
}

fn luid_from_env() -> Option<LUID> {
    let v = std::env::var("REEMU_D3D_LUID").ok()?;
    let n = u64::from_str_radix(v.trim().trim_start_matches("0x"), 16).ok()?;
    Some(LUID {
        LowPart: n as u32,
        HighPart: (n >> 32) as i32,
    })
}

pub(crate) fn debug_wanted() -> bool {
    matches!(
        std::env::var("REEMU_D3D_DEBUG").as_deref(),
        Ok("1") | Ok("true")
    )
}

pub(crate) fn load_compiler() -> Result<(HMODULE, *const c_void), String> {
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

/// Limita o device ao nível 11_0 (ver [`cap_feature_level_11_0`]).
static CAP_11_0: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Cores que não sabem usar um device de nível 11_1. O ParaLLEl PS2 compila
/// os shaders do D3D11 com o alvo `vs_5_1`/`ps_5_1` num device 11_1
/// (`gs_d3d_compile_shader` em `pcsx2/GS/Renderers/DX11/D3D.c`), e o shader
/// model 5.1 é só do Direct3D 12: o `CreateVertexShader` recusa ("Shader
/// must be vs_4_0, vs_4_1, or vs_5_0", camada de depuração) e o core fica
/// sem device. Em 11_0 ele usa `vs_5_0`. O core ainda pega a
/// `ID3D11Device1`, que é da runtime 11.1 e não depende do nível.
pub(crate) fn cap_feature_level_11_0(cap: bool) {
    CAP_11_0.store(cap, std::sync::atomic::Ordering::Relaxed);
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
    if CAP_11_0.load(std::sync::atomic::Ordering::Relaxed) {
        return attempt(&[D3D_FEATURE_LEVEL_11_0]);
    }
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
/// Idempotente: um core que repete o `SET_HW_RENDER` recebe o mesmo device.
pub(crate) fn create() -> Result<usize, String> {
    if let Some(ctx) = active().as_ref() {
        let ptr: *const retro_hw_render_interface_d3d11 = &*ctx._interface;
        return Ok(ptr as usize);
    }
    let adapter = match adapter_luid() {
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
        slots: Default::default(),
        next: 0,
        adapter,
        warned: Vec::new(),
        ring: None,
        ring_failed: false,
        ring_frame: None,
        v2_texture: None,
        touched: false,
    });
    *RING_ACCEPTED.lock().unwrap_or_else(|p| p.into_inner()) = None;
    RING_REQUEST
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take();
    *stats() = D3d11Stats::default();
    Ok(ptr as usize)
}

// --- Interface v2 (`libretro_d3d11.h` do libretro-common) -----------------
//
// No filho, o core e o app usam o contexto imediato na mesma thread: o app
// só o usa dentro do `video_refresh` (cópia do quadro) e depois do
// `retro_run` (`Map` da staging). Por isso o `lock_context` não precisa
// esperar ninguém; ele só conta se o app mexeu no contexto ("Returns true if
// the frontend has used the context since this thread last released it").
// A cópia do quadro é emitida no contexto dentro do `video_refresh`, antes de
// qualquer comando seguinte do core, então a textura já pode voltar para o
// core: um índice de sincronia só, e `wait_sync_index` não espera ("There is
// no fence, as there is in D3D12: the device has one context, and what the
// frontend has issued on it is ahead of whatever the core issues next").

unsafe extern "C" fn v2_lock_context(_handle: *mut c_void) -> bool {
    active()
        .as_mut()
        .is_some_and(|ctx| std::mem::take(&mut ctx.touched))
}

unsafe extern "C" fn v2_unlock_context(_handle: *mut c_void) {}

unsafe extern "C" fn v2_set_texture(_handle: *mut c_void, texture: *mut c_void) {
    if let Some(ctx) = active().as_mut() {
        // SAFETY: o core passa um `ID3D11Texture2D*` válido ou nulo; o
        // `clone` faz o `AddRef`, e a referência cai quando outra textura
        // (ou `NULL`) chega ou o contexto é destruído.
        ctx.v2_texture = unsafe { ID3D11Texture2D::from_raw_borrowed(&texture) }.cloned();
    }
}

unsafe extern "C" fn v2_get_sync_index(_handle: *mut c_void) -> std::os::raw::c_uint {
    0
}

unsafe extern "C" fn v2_get_sync_index_mask(_handle: *mut c_void) -> std::os::raw::c_uint {
    1
}

unsafe extern "C" fn v2_wait_sync_index(_handle: *mut c_void) {}

/// O core negociou a interface até `max_version`
/// (`SET_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE`). Com 2 ou mais, a
/// interface do contexto já criado passa para a v2 antes de o core lê-la no
/// `GET_HW_RENDER_INTERFACE`. Devolve a versão entregue.
pub(crate) fn negotiate(max_version: u32) -> u32 {
    let mut guard = active();
    let Some(ctx) = guard.as_mut() else {
        return RETRO_HW_RENDER_INTERFACE_D3D11_VERSION;
    };
    if max_version < RETRO_HW_RENDER_INTERFACE_D3D11_VERSION_2 {
        return ctx._interface.interface_version;
    }
    let i = &mut ctx._interface;
    i.interface_version = RETRO_HW_RENDER_INTERFACE_D3D11_VERSION_2;
    i.lock_context = Some(v2_lock_context);
    i.unlock_context = Some(v2_unlock_context);
    i.set_texture = Some(v2_set_texture);
    i.get_sync_index = Some(v2_get_sync_index);
    i.get_sync_index_mask = Some(v2_get_sync_index_mask);
    i.wait_sync_index = Some(v2_wait_sync_index);
    log::info!("D3D11: interface v2 negociada com o core (quadro por set_texture)");
    RETRO_HW_RENDER_INTERFACE_D3D11_VERSION_2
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
    let idx = ctx.next;
    ctx.slots[idx].pending = None;
    ctx.touched = true;

    let texture = if ctx._interface.interface_version >= RETRO_HW_RENDER_INTERFACE_D3D11_VERSION_2 {
        // v2: o quadro é a textura do último `set_texture`.
        let Some(t) = ctx.v2_texture.clone() else {
            ctx.warn_once("v2tex", || {
                "o core (v2) chamou video_refresh sem set_texture".into()
            });
            return;
        };
        t
    } else {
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
        match unsafe { view.GetResource() }.and_then(|r| r.cast::<ID3D11Texture2D>()) {
            Ok(t) => t,
            Err(e) => {
                ctx.warn_once("tex", || format!("o slot 0 não é uma Texture2D: {e}"));
                return;
            }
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
    if let Some(slot) = ctx.copy_to_ring(&texture, &desc, w, h) {
        // `u32::MAX`: quadro descartado (nenhum slot livre).
        if slot != u32::MAX {
            ctx.ring_frame = Some((slot, w, h));
        }
        return;
    }

    let reuse = ctx.slots[idx]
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
        ctx.slots[idx].staging = out.map(|texture| Staging {
            texture,
            width: w,
            height: h,
            format: desc.Format,
        });
    }
    let Some(staging) = ctx.slots[idx].staging.as_ref() else {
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
    // Sem `Present` no device do core (v1), a cópia ficaria na fila até o
    // `Map` do quadro seguinte, que então esperaria por ela. Um `Flush` por
    // quadro faz o papel do `Present`: "Sends queued-up commands in the
    // command buffer to the GPU" (Microsoft Learn, `Flush`).
    if flush_wanted() {
        // SAFETY: contexto imediato, na thread do core.
        unsafe { ctx.context.Flush() };
    }
    ctx.slots[idx].pending = Some(Pending {
        width: w,
        height: h,
        channels,
    });
    ctx.next = idx ^ 1;
}

/// Depois do `retro_run`: lê a cópia emitida no `video_refresh` como RGBA8
/// compacto (`w * 4` bytes por linha).
pub(crate) fn read_frame() -> Option<ReadFrame> {
    let mut guard = active();
    let ctx = guard.as_mut()?;
    if let Some((slot, w, h)) = ctx.ring_frame.take() {
        let mut s = stats();
        s.frames += 1;
        s.shared += 1;
        return Some(ReadFrame::Slot(slot, w, h));
    }
    // O `Map` abaixo usa o contexto imediato (v2: `lock_context` avisa).
    ctx.touched = true;
    // `next` já aponta para o slot do quadro anterior: é o que se lê. No
    // modo síncrono, o que acabou de ser copiado.
    let idx = if sync_readback() {
        ctx.next ^ 1
    } else {
        ctx.next
    };
    let pending = ctx.slots[idx].pending.take()?;
    let staging = ctx.slots[idx].staging.as_ref()?;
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
            Channels::Rgba if mapped.RowPitch as usize == row => {
                // Sem padding: o quadro inteiro de uma vez.
                // SAFETY: `h` linhas contíguas de `row` bytes.
                out.extend_from_slice(unsafe {
                    std::slice::from_raw_parts(mapped.pData as *const u8, row * h)
                });
                break;
            }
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
    Some(ReadFrame::Rgba(out, pending.width, pending.height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luid_bytes_are_the_struct_memory() {
        let luid = luid_from_bytes([0x78, 0x56, 0x34, 0x12, 0x01, 0, 0, 0]);
        assert_eq!((luid.LowPart, luid.HighPart), (0x1234_5678, 1));
    }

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
        // Um quadro de atraso: a primeira leitura não tem quadro anterior.
        capture(w, h);
        assert!(read_frame().is_none());
        capture(w, h);
        let Some(ReadFrame::Rgba(rgba, rw, rh)) = read_frame() else {
            panic!("quadro lido pela CPU");
        };
        assert_eq!((rw, rh), (w, h));
        // BGRA → RGBA: o canal 0 do quadro vira o 2 da saída.
        assert_eq!(&rgba[..8], &[0x80, 0x40, 0, 0xff, 0x80, 0x40, 1, 0xff]);
        let s = take_stats().unwrap();
        assert_eq!(s.debug_errors, 0);
        destroy();
    }
}
