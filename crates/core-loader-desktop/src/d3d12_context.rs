//! HW render Direct3D 12 no processo filho (Fase 3a de
//! docs/ai-context/24-direct3d-por-core.md): device no adaptador do app,
//! `retro_hw_render_interface_d3d12` v1 e leitura do quadro pela CPU.
//!
//! Fontes (Microsoft Learn; libretro-common `libretro_d3d12.h`; Dolphin
//! `Source/Core/DolphinLibretro/Video.h`, `DX12SwapChain::Present`; ParaLLEl
//! PS2 `GSDevice12.c`, `d12_dev_present_rect`):
//! - `libretro_d3d12.h` v1: o core leva a textura do quadro ao
//!   `required_state`, chama `set_texture(handle, recurso, formato)` e depois
//!   `video_refresh(RETRO_HW_FRAME_BUFFER_VALID)`. O Dolphin exige a versão
//!   1 exata (`interface_version != RETRO_HW_RENDER_INTERFACE_D3D12_VERSION`
//!   recusa).
//! - `required_state = D3D12_RESOURCE_STATE_COPY_SOURCE`: o Dolphin grava a
//!   transição para ele numa lista que só é executada depois do
//!   `video_refresh`; até lá a textura está em `PRESENT`, "Synonymous with
//!   COMMON". Uma textura sem acesso simultâneo em `COMMON` é promovida sem
//!   barreira para `COPY_SOURCE` e, como "Any resource implicitly promoted to
//!   a read-only state", volta para `COMMON` ao fim do `ExecuteCommandLists`
//!   ("Using Resource Barriers to Synchronize Resource States in Direct3D
//!   12"). Com o ParaLLEl PS2 (que executa a transição antes do
//!   `set_texture`) ela já está em `COPY_SOURCE`. Nos dois casos a cópia vai
//!   sem barreira, na fila do próprio core, depois do que ele já mandou.
//! - Buffer de leitura em heap `READBACK`: "Resources in this heap must be
//!   created with D3D12_RESOURCE_STATE_COPY_DEST, and cannot be changed away
//!   from this" (`D3D12_HEAP_TYPE`).
//! - `CopyTextureRegion` para um `PLACED_FOOTPRINT`: formatos "identical or
//!   from the same type group" — o footprint usa o formato da própria
//!   textura; o `GetCopyableFootprints` dá o `RowPitch` alinhado a
//!   `D3D12_TEXTURE_DATA_PITCH_ALIGNMENT`; "The source box must be within the
//!   size of the source resource".
//! - `ID3D12CommandAllocator::Reset` só depois que a GPU terminou as listas
//!   dele ("undefined behavior" antes): cada slot tem allocator, lista e valor
//!   de fence próprios, e espera a fence antes de reusar.
//! - `ID3D12Fence::SetEventOnCompletion` com handle nulo: "this API will not
//!   return until the specified fence value(s) have been reached".
//! - `Map` com o intervalo lido; `Unmap` com intervalo vazio ("the CPU
//!   didn't write any data by passing a range where End is less than or equal
//!   to Begin").
//!
//! Não verificado: a documentação não diz se a `ID3D12CommandQueue` aceita
//! chamadas de duas threads ao mesmo tempo. A cópia sai na thread do
//! `video_refresh`; a thread do `set_texture` e a do `video_refresh` vão para
//! o log uma vez, para conferir com cada core.

use crate::d3d11_context::{
    adapter_luid, channels, debug_wanted, load_compiler, ring_format, sync_readback,
    zero_copy_wanted, Channels, D3d11Stats, ReadFrame, SharedRingRequest, RING,
};
use crate::d3d_sys::{
    retro_hw_render_interface_d3d12, RETRO_HW_RENDER_INTERFACE_D3D12,
    RETRO_HW_RENDER_INTERFACE_D3D12_VERSION, RETRO_HW_RENDER_INTERFACE_D3D12_VERSION_2,
};
use std::mem::ManuallyDrop;
use std::os::raw::{c_int, c_void};
use std::sync::Mutex;
use std::time::Instant;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::{
    D3D12CreateDevice, D3D12GetDebugInterface, ID3D12CommandAllocator, ID3D12CommandList,
    ID3D12CommandQueue, ID3D12Debug, ID3D12Device, ID3D12DeviceRemovedExtendedData,
    ID3D12DeviceRemovedExtendedDataSettings, ID3D12Fence, ID3D12GraphicsCommandList,
    ID3D12InfoQueue, ID3D12Resource, D3D12_BOX, D3D12_COMMAND_LIST_TYPE_DIRECT,
    D3D12_COMMAND_QUEUE_DESC, D3D12_COMMAND_QUEUE_FLAG_NONE, D3D12_DRED_ENABLEMENT_FORCED_ON,
    D3D12_FENCE_FLAG_NONE, D3D12_FENCE_FLAG_SHARED, D3D12_HEAP_FLAG_NONE, D3D12_HEAP_FLAG_SHARED,
    D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_DEFAULT, D3D12_HEAP_TYPE_READBACK, D3D12_MESSAGE,
    D3D12_MESSAGE_SEVERITY_CORRUPTION, D3D12_MESSAGE_SEVERITY_ERROR,
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT, D3D12_RANGE, D3D12_RESOURCE_DESC,
    D3D12_RESOURCE_DIMENSION_BUFFER, D3D12_RESOURCE_DIMENSION_TEXTURE2D,
    D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS,
    D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST,
    D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_TEXTURE_COPY_LOCATION, D3D12_TEXTURE_COPY_LOCATION_0,
    D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
    D3D12_TEXTURE_LAYOUT_ROW_MAJOR, D3D12_TEXTURE_LAYOUT_UNKNOWN,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory4};

/// Buffer `READBACK` do tamanho do footprint do quadro.
struct Readback {
    buffer: ID3D12Resource,
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    total: u64,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
}

/// Cópia emitida no `video_refresh`, esperando a leitura depois do `retro_run`.
struct Pending {
    width: u32,
    height: u32,
    channels: Channels,
}

struct Slot {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    readback: Option<Readback>,
    /// Valor da fence da última cópia para este slot (0 = nenhuma).
    fence_value: u64,
    pending: Option<Pending>,
}

struct D3d12Context {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    /// Último valor sinalizado na fila.
    fence_value: u64,
    info_queue: Option<ID3D12InfoQueue>,
    /// `d3dcompiler_47.dll`, carregada só da System32.
    compiler: HMODULE,
    /// Lida pelo core em `GET_HW_RENDER_INTERFACE`; endereço estável (Box).
    _interface: Box<retro_hw_render_interface_d3d12>,
    /// Textura do último `set_texture` e o formato que o core declarou.
    texture: Option<(ID3D12Resource, DXGI_FORMAT)>,
    /// v2: a fence e o valor do `set_texture_fenced` do quadro (`None` no
    /// `set_texture` ou com fence nula).
    texture_fence: Option<(ID3D12Fence, u64)>,
    /// O core negociou a interface v2 (`libretro_d3d12.h`).
    v2: bool,
    /// v2: índice de sincronia do próximo quadro (`get_sync_index`).
    sync_index: u32,
    /// v2, por índice: valor da nossa fence depois da cópia que leu a textura
    /// entregue nele (o que o `wait_sync_index` espera) e as referências da
    /// textura e da fence até o índice voltar ("The frontend holds
    /// references to the texture and the fence for as long as it uses them").
    sync_done: [u64; SYNC_INDICES],
    sync_held: [Option<(ID3D12Resource, Option<ID3D12Fence>)>; SYNC_INDICES],
    /// Par de slots alternados: a cópia do quadro N vai para um enquanto a
    /// CPU lê o do quadro N-1 (como no D3D11).
    slots: [Slot; 2],
    next: usize,
    adapter: String,
    warned: Vec<&'static str>,
    /// Thread do `set_texture` e do `video_refresh`, registradas uma vez.
    set_texture_thread: Option<std::thread::ThreadId>,
    capture_thread: Option<std::thread::ThreadId>,
    /// Anel compartilhado com o app (cópia zero), se pedido.
    ring: Option<SharedRing>,
    /// A criação do anel falhou: fica na leitura pela CPU até o fim.
    ring_failed: bool,
    /// Slot copiado no último `video_refresh` (`slot, largura, altura`).
    ring_frame: Option<(u32, u32, u32)>,
}

/// Índices de sincronia da v2: um por slot de cópia (o par alternado).
const SYNC_INDICES: usize = 2;

// SAFETY: os objetos COM do D3D12 (menos listas e allocators, que só a thread
// do `video_refresh` usa) são livres de thread. O `Mutex` serializa o acesso.
unsafe impl Send for D3d12Context {}

impl D3d12Context {
    fn warn_once(&mut self, key: &'static str, msg: impl FnOnce() -> String) {
        if !self.warned.contains(&key) {
            self.warned.push(key);
            log::warn!("D3D12: {}", msg());
        }
    }

    /// Espera a GPU chegar a `value` na fence da fila.
    fn wait(&self, value: u64) -> windows::core::Result<()> {
        // SAFETY: fence viva; handle nulo = bloqueia até o valor (Microsoft
        // Learn, `SetEventOnCompletion`).
        unsafe {
            if self.fence.GetCompletedValue() < value {
                self.fence.SetEventOnCompletion(value, HANDLE::default())?;
            }
        }
        Ok(())
    }

    /// Motivo da remoção do device, para o log (DRED com `REEMU_D3D_DEBUG`).
    fn removed_reason(&self) -> String {
        // SAFETY: consultas sem efeito colateral.
        unsafe {
            let reason = match self.device.GetDeviceRemovedReason() {
                Ok(()) => return "device ativo".into(),
                Err(e) => e.to_string(),
            };
            let fault = self
                .device
                .cast::<ID3D12DeviceRemovedExtendedData>()
                .ok()
                .and_then(|d| d.GetPageFaultAllocationOutput().ok())
                .map(|p| format!(", page fault em 0x{:x}", p.PageFaultVA))
                .unwrap_or_default();
            format!("device removido: {reason}{fault}")
        }
    }

    fn create_readback(
        &self,
        format: DXGI_FORMAT,
        w: u32,
        h: u32,
    ) -> windows::core::Result<Readback> {
        let tex_desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Alignment: 0,
            Width: w as u64,
            Height: h,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_NONE,
        };
        let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let mut total = 0u64;
        // SAFETY: descrição e saídas locais; um subrecurso.
        unsafe {
            self.device.GetCopyableFootprints(
                &tex_desc,
                0,
                1,
                0,
                Some(&mut footprint),
                None,
                None,
                Some(&mut total),
            );
        }
        let buf_desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Alignment: 0,
            Width: total,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_UNKNOWN,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_NONE,
        };
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_READBACK,
            ..Default::default()
        };
        let mut out: Option<ID3D12Resource> = None;
        // SAFETY: descrições locais; estado inicial exigido pelo heap READBACK.
        unsafe {
            self.device.CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &buf_desc,
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut out,
            )?;
        }
        Ok(Readback {
            buffer: out
                .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_POINTER))?,
            footprint,
            total,
            width: w,
            height: h,
            format,
        })
    }
}

/// Pedido do anel ao app, que o core-host manda (`take_ring_request`).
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

/// Espera máxima (ms) pela fence `free` de um slot que o app devolveu. Ele
/// só devolve depois de mandar a cópia dele para a GPU, então a fence
/// costuma já ter passado; sem ela no prazo, o quadro é descartado (nunca
/// uma espera na GPU sem fim, que travaria a fila do core).
const FREE_TIMEOUT_MS: u32 = 100;

/// `GENERIC_ALL`: "Currently the only value this parameter accepts"
/// (`ID3D12Device::CreateSharedHandle`).
const SHARED_ACCESS: u32 = windows::Win32::Foundation::GENERIC_ALL.0;

/// Slot do anel: textura e duas fences compartilhadas com o app.
///
/// Protocolo (as duas pontas contam os usos do slot, a partir de 0 no anel
/// novo): o filho copia o quadro e sinaliza `ready = usos`; o app espera
/// `ready ≥ usos`, copia e sinaliza `free = usos`; o filho só copia de novo
/// no slot com `free ≥ usos`. Valores sempre crescentes, como pede o
/// semáforo timeline em que o app importa a fence ("must have a value
/// greater than the current value", `VkSemaphoreSignalInfo`).
struct SharedSlot {
    texture: ID3D12Resource,
    ready: ID3D12Fence,
    free: ID3D12Fence,
    /// Handles NT da textura e das fences (do filho; o app duplica).
    handles: [HANDLE; 3],
    /// Cópias feitas neste slot.
    uses: u64,
    /// Mandado ao app e ainda não devolvido (`InteropSlotFree`).
    lent: bool,
}

impl Drop for SharedSlot {
    fn drop(&mut self) {
        for h in self.handles {
            // SAFETY: handles nossos, de `CreateSharedHandle`, fechados uma vez.
            unsafe {
                let _ = CloseHandle(h);
            }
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
    /// Evento da espera da fence `free` (auto-reset).
    event: windows_sys::Win32::Foundation::HANDLE,
}

impl Drop for SharedRing {
    fn drop(&mut self) {
        // SAFETY: evento nosso, de `CreateEventW`.
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.event);
        }
    }
}

/// Anel de [`RING`] texturas committed em heap compartilhado
/// (`D3D12_HEAP_FLAG_SHARED`) com acesso simultâneo: a textura volta a
/// `COMMON` ao fim de cada `ExecuteCommandLists` e chega ao Vulkan sem estado
/// do D3D12 pendurado. `ALLOW_SIMULTANEOUS_ACCESS` não vale para buffer,
/// MSAA nem depth-stencil (`D3D12_RESOURCE_FLAGS`), nenhum o caso aqui.
fn create_ring(
    device: &ID3D12Device,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
) -> Result<SharedRing, String> {
    use windows_sys::Win32::System::Threading::CreateEventW;
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Alignment: 0,
        Width: width as u64,
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET
            | D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS,
    };
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_DEFAULT,
        ..Default::default()
    };
    // SAFETY: evento anônimo, auto-reset, não sinalizado.
    let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
    if event.is_null() {
        return Err(format!("CreateEventW: {}", std::io::Error::last_os_error()));
    }
    let mut ring = SharedRing {
        width,
        height,
        format,
        slots: Vec::with_capacity(RING),
        accepted: false,
        write: 0,
        event,
    };
    for i in 0..RING {
        // SAFETY: descrições locais; objetos novos, compartilhados uma vez.
        let slot = unsafe {
            let mut out: Option<ID3D12Resource> = None;
            device
                .CreateCommittedResource(
                    &heap,
                    D3D12_HEAP_FLAG_SHARED,
                    &desc,
                    D3D12_RESOURCE_STATE_COMMON,
                    None,
                    &mut out,
                )
                .map_err(|e| format!("textura compartilhada {i}: {e}"))?;
            let texture = out.ok_or("textura compartilhada nula")?;
            let ready: ID3D12Fence = device
                .CreateFence(0, D3D12_FENCE_FLAG_SHARED)
                .map_err(|e| format!("fence ready {i}: {e}"))?;
            let free: ID3D12Fence = device
                .CreateFence(0, D3D12_FENCE_FLAG_SHARED)
                .map_err(|e| format!("fence free {i}: {e}"))?;
            fn share<T: Interface>(device: &ID3D12Device, o: &T) -> windows::core::Result<HANDLE> {
                // SAFETY: objeto do device, compartilhável (heap/fence SHARED).
                unsafe {
                    device.CreateSharedHandle(
                        &o.cast::<windows::Win32::Graphics::Direct3D12::ID3D12DeviceChild>()?,
                        None,
                        SHARED_ACCESS,
                        PCWSTR::null(),
                    )
                }
            }
            let t = share(device, &texture).map_err(|e| format!("CreateSharedHandle {i}: {e}"))?;
            let r = share(device, &ready).map_err(|e| {
                let _ = CloseHandle(t);
                format!("CreateSharedHandle (fence) {i}: {e}")
            })?;
            let f = share(device, &free).map_err(|e| {
                let _ = CloseHandle(t);
                let _ = CloseHandle(r);
                format!("CreateSharedHandle (fence) {i}: {e}")
            })?;
            SharedSlot {
                texture,
                ready,
                free,
                handles: [t, r, f],
                uses: 0,
                lent: false,
            }
        };
        ring.slots.push(slot);
    }
    Ok(ring)
}

/// Espera, na CPU e com prazo, a `fence` chegar a `value`.
fn wait_fence_cpu(
    fence: &ID3D12Fence,
    value: u64,
    event: windows_sys::Win32::Foundation::HANDLE,
    timeout_ms: u32,
) -> bool {
    use windows_sys::Win32::System::Threading::WaitForSingleObject;
    let deadline = Instant::now() + std::time::Duration::from_millis(timeout_ms as u64);
    // SAFETY: fence viva; o evento é nosso. O evento é auto-reset e pode ter
    // ficado sinalizado de uma espera anterior que venceu: por isso a volta
    // confere o valor de novo.
    unsafe {
        loop {
            if fence.GetCompletedValue() >= value {
                return true;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            if fence.SetEventOnCompletion(value, HANDLE(event)).is_err() {
                return false;
            }
            WaitForSingleObject(event, left.as_millis().max(1) as u32);
        }
    }
}

impl D3d12Context {
    /// Grava e manda, na fila do core, a cópia do subrecurso 0 de `src_tex`
    /// (caixa `w`×`h` no canto) para `dst`, no par de listas alternadas.
    /// Devolve o valor da fence da fila sinalizado depois dela.
    fn submit_copy(
        &mut self,
        dst: D3D12_TEXTURE_COPY_LOCATION,
        src_tex: &ID3D12Resource,
        w: u32,
        h: u32,
    ) -> windows::core::Result<u64> {
        let idx = self.next;
        let src = D3D12_TEXTURE_COPY_LOCATION {
            pResource: ManuallyDrop::new(Some(src_tex.clone())),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                SubresourceIndex: 0,
            },
        };
        let region = D3D12_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: w,
            bottom: h,
            back: 1,
        };
        let waited = self.wait(self.slots[idx].fence_value);
        let slot = &self.slots[idx];
        // SAFETY: allocator livre (a fence do slot passou), lista fechada
        // antes; caixa dentro da origem; destino em COPY_DEST (buffer de
        // leitura) ou promovido a ele a partir de COMMON (textura do anel);
        // origem em COPY_SOURCE ou promovida a ele (ver o topo do módulo).
        let submitted = waited.and_then(|()| unsafe {
            slot.allocator.Reset()?;
            slot.list.Reset(&slot.allocator, None)?;
            slot.list
                .CopyTextureRegion(&dst, 0, 0, 0, &src, Some(&region));
            slot.list.Close()?;
            let list: ID3D12CommandList = slot.list.cast()?;
            self.queue.ExecuteCommandLists(&[Some(list)]);
            Ok(())
        });
        // As referências que o `ManuallyDrop` guardou para a chamada.
        drop(ManuallyDrop::into_inner(dst.pResource));
        drop(ManuallyDrop::into_inner(src.pResource));
        submitted?;
        self.fence_value += 1;
        let value = self.fence_value;
        // SAFETY: fila e fence vivas.
        unsafe { self.queue.Signal(&self.fence, value)? };
        self.slots[idx].fence_value = value;
        self.next = idx ^ 1;
        Ok(value)
    }

    /// Cópia zero: copia o quadro para um slot livre do anel e devolve o
    /// slot. `None` = siga pela CPU (sem anel, app ainda não aceitou, formato
    /// fora da lista); `Some(u32::MAX)` = quadro descartado.
    fn copy_to_ring(
        &mut self,
        texture: &ID3D12Resource,
        desc: &D3D12_RESOURCE_DESC,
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
        let (rw, rh) = (desc.Width.min(u32::MAX as u64) as u32, desc.Height);
        let same_shape = self
            .ring
            .as_ref()
            .is_some_and(|r| r.width == rw && r.height == rh && r.format == format);
        if !same_shape {
            // Anel novo do tamanho da textura do core; o app responde com
            // `ring_accepted` e até lá o quadro segue pela CPU. O anterior só
            // cai depois que a GPU largou as texturas dele.
            if self.ring.is_some() {
                self.fence_value += 1;
                let v = self.fence_value;
                // SAFETY: fila e fence vivas.
                let _ = unsafe { self.queue.Signal(&self.fence, v) }.and_then(|()| self.wait(v));
            }
            self.ring = None;
            *RING_ACCEPTED.lock().unwrap_or_else(|p| p.into_inner()) = None;
            match create_ring(&self.device, rw, rh, format) {
                Ok(ring) => {
                    log::info!(
                        "D3D12: anel compartilhado {}x{} (formato {}) pedido ao app",
                        ring.width,
                        ring.height,
                        ring.format.0
                    );
                    let handle = |s: &SharedSlot, i: usize| s.handles[i].0 as u64;
                    *RING_REQUEST.lock().unwrap_or_else(|p| p.into_inner()) =
                        Some(SharedRingRequest {
                            width: ring.width,
                            height: ring.height,
                            format: ring.format.0 as u32,
                            handles: ring.slots.iter().map(|s| handle(s, 0)).collect(),
                            ready_fences: ring.slots.iter().map(|s| handle(s, 1)).collect(),
                            free_fences: ring.slots.iter().map(|s| handle(s, 2)).collect(),
                        });
                    self.ring = Some(ring);
                }
                Err(e) => {
                    self.ring_failed = true;
                    log::warn!("D3D12: anel compartilhado: {e} — segue pela CPU");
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
            log::info!("D3D12: app importou o anel — quadro sem cópia pela CPU");
        }
        let ring = self.ring.as_mut()?;
        // Slots que o app devolveu (o mesmo aviso do interop GL e do D3D11).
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
            // O app está atrás: descarta este quadro.
            stats().dropped += 1;
            return Some(u32::MAX);
        };
        let slot = &ring.slots[idx];
        // O app já leu a cópia anterior deste slot?
        if !wait_fence_cpu(&slot.free, slot.uses, ring.event, FREE_TIMEOUT_MS) {
            let (uses, done) = (slot.uses, unsafe { slot.free.GetCompletedValue() });
            self.warn_once("free", || {
                format!("slot {idx} sem a fence free ({done} < {uses}) — quadro descartado")
            });
            stats().dropped += 1;
            return Some(u32::MAX);
        }
        let (target, ready, value) = (slot.texture.clone(), slot.ready.clone(), slot.uses + 1);
        let dst = D3D12_TEXTURE_COPY_LOCATION {
            pResource: ManuallyDrop::new(Some(target)),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                SubresourceIndex: 0,
            },
        };
        let sent = self.submit_copy(dst, texture, w, h).and_then(|_| {
            // SAFETY: fila e fence vivas; sinal depois da cópia, na mesma fila.
            unsafe { self.queue.Signal(&ready, value) }
        });
        if let Err(e) = sent {
            let reason = self.removed_reason();
            self.warn_once("ring_copy", || {
                format!("cópia para o slot {idx}: {e} ({reason})")
            });
            stats().dropped += 1;
            return Some(u32::MAX);
        }
        let ring = self.ring.as_mut()?;
        let slot = &mut ring.slots[idx];
        slot.uses = value;
        slot.lent = true;
        ring.write = (idx + 1) % n;
        Some(idx as u32)
    }
}

impl Drop for D3d12Context {
    fn drop(&mut self) {
        // A fila é nossa: espera tudo o que foi mandado nela (do core e nosso)
        // antes de soltar os objetos.
        self.fence_value += 1;
        // SAFETY: fila e fence vivas.
        let drained = unsafe { self.queue.Signal(&self.fence, self.fence_value) }
            .and_then(|()| self.wait(self.fence_value));
        if let Err(e) = drained {
            log::warn!("D3D12: espera da fila no fim: {e}");
        }
        drain_debug_messages(self.info_queue.as_ref());
        if !self.compiler.is_invalid() {
            // SAFETY: handle nosso, de `LoadLibraryExW`.
            unsafe {
                let _ = windows_sys::Win32::Foundation::FreeLibrary(self.compiler.0 as _);
            }
        }
    }
}

static ACTIVE: Mutex<Option<D3d12Context>> = Mutex::new(None);

fn active() -> std::sync::MutexGuard<'static, Option<D3d12Context>> {
    ACTIVE.lock().unwrap_or_else(|p| p.into_inner())
}

static STATS: Mutex<D3d11Stats> = Mutex::new(D3d11Stats {
    frames: 0,
    map_wait: std::time::Duration::ZERO,
    copy: std::time::Duration::ZERO,
    worst: std::time::Duration::ZERO,
    debug_errors: 0,
    shared: 0,
    dropped: 0,
});

fn stats() -> std::sync::MutexGuard<'static, D3d11Stats> {
    STATS.lock().unwrap_or_else(|p| p.into_inner())
}

/// Lê e zera (mesmos campos do D3D11; `map_wait` é a espera da fence).
/// `None` se nenhum quadro D3D12 foi lido e não houve erro.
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

fn drain_debug_messages(queue: Option<&ID3D12InfoQueue>) {
    let Some(q) = queue else { return };
    // SAFETY: `GetMessage` em duas chamadas (tamanho, depois buffer alinhado).
    unsafe {
        let n = q.GetNumStoredMessages();
        let mut errors = 0;
        for i in 0..n {
            let mut len = 0usize;
            if q.GetMessage(i, None, &mut len).is_err() || len == 0 {
                continue;
            }
            let mut buf = vec![0u64; len.div_ceil(8)];
            let msg = buf.as_mut_ptr() as *mut D3D12_MESSAGE;
            if q.GetMessage(i, Some(msg), &mut len).is_err() {
                continue;
            }
            let m = &*msg;
            let text = std::slice::from_raw_parts(m.pDescription, m.DescriptionByteLength);
            let text = String::from_utf8_lossy(text);
            let text = text.trim_end_matches('\0');
            if m.Severity == D3D12_MESSAGE_SEVERITY_ERROR
                || m.Severity == D3D12_MESSAGE_SEVERITY_CORRUPTION
            {
                errors += 1;
                log::error!("camada de depuração D3D12: {text}");
            } else {
                log::debug!("camada de depuração D3D12: {text}");
            }
        }
        q.ClearStoredMessages();
        stats().debug_errors += errors;
    }
}

/// Camada de depuração e DRED: precisam estar ligados antes do device.
fn enable_debug() -> Result<(), String> {
    // SAFETY: interfaces de depuração do runtime, sem argumentos além da saída.
    unsafe {
        let mut debug: Option<ID3D12Debug> = None;
        D3D12GetDebugInterface(&mut debug).map_err(|e| {
            format!(
                "camada de depuração D3D12: {e} (instale \"Ferramentas Gráficas\" nos recursos \
                 opcionais do Windows ou tire REEMU_D3D_DEBUG)"
            )
        })?;
        if let Some(d) = debug {
            d.EnableDebugLayer();
        }
        let mut dred: Option<ID3D12DeviceRemovedExtendedDataSettings> = None;
        if D3D12GetDebugInterface(&mut dred).is_ok() {
            if let Some(d) = dred {
                d.SetAutoBreadcrumbsEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
                d.SetPageFaultEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
            }
        }
    }
    Ok(())
}

fn adapter_description(device: &ID3D12Device) -> String {
    // SAFETY: consultas COM sem efeito colateral.
    unsafe {
        let luid = device.GetAdapterLuid();
        CreateDXGIFactory1::<IDXGIFactory4>()
            .and_then(|f| f.EnumAdapterByLuid::<IDXGIAdapter>(luid))
            .and_then(|a| a.GetDesc())
            .map(|d| {
                let end = d.Description.iter().position(|&c| c == 0).unwrap_or(128);
                String::from_utf16_lossy(&d.Description[..end])
            })
            .unwrap_or_else(|_| "?".into())
    }
}

fn new_slot(device: &ID3D12Device) -> windows::core::Result<Slot> {
    // SAFETY: criação de objetos com argumentos por valor; a lista nasce
    // aberta e é fechada já, para o `capture` sempre começar com `Reset`.
    unsafe {
        let allocator: ID3D12CommandAllocator =
            device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
        let list: ID3D12GraphicsCommandList =
            device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
        list.Close()?;
        Ok(Slot {
            allocator,
            list,
            readback: None,
            fence_value: 0,
            pending: None,
        })
    }
}

/// Cria device, fila e fence e publica a interface v1. Devolve o ponteiro da
/// `retro_hw_render_interface_d3d12`, válido até [`destroy`]. Idempotente.
pub(crate) fn create() -> Result<usize, String> {
    if let Some(ctx) = active().as_ref() {
        let ptr: *const retro_hw_render_interface_d3d12 = &*ctx._interface;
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
    if debug {
        enable_debug()?;
    }
    let mut device: Option<ID3D12Device> = None;
    // O parâmetro é um `IUnknown*`; nulo = o adaptador padrão do sistema.
    let adapter: Option<windows::core::IUnknown> = adapter.map(|a| a.into());
    // SAFETY: saída local.
    unsafe { D3D12CreateDevice(adapter.as_ref(), D3D_FEATURE_LEVEL_11_0, &mut device) }
        .map_err(|e| format!("D3D12CreateDevice: {e}"))?;
    let device = device.ok_or("D3D12CreateDevice sem device")?;
    let queue_desc = D3D12_COMMAND_QUEUE_DESC {
        Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
        Priority: 0,
        Flags: D3D12_COMMAND_QUEUE_FLAG_NONE,
        NodeMask: 0,
    };
    // SAFETY: descrição local.
    let queue: ID3D12CommandQueue = unsafe { device.CreateCommandQueue(&queue_desc) }
        .map_err(|e| format!("CreateCommandQueue: {e}"))?;
    // SAFETY: argumentos por valor.
    let fence: ID3D12Fence = unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }
        .map_err(|e| format!("CreateFence: {e}"))?;
    let slots = [
        new_slot(&device).map_err(|e| format!("lista de comandos: {e}"))?,
        new_slot(&device).map_err(|e| format!("lista de comandos: {e}"))?,
    ];
    let info_queue = if debug {
        device.cast::<ID3D12InfoQueue>().ok()
    } else {
        None
    };
    let (compiler, d3d_compile) = load_compiler()?;
    let adapter = adapter_description(&device);
    let mut interface = Box::new(retro_hw_render_interface_d3d12 {
        interface_type: RETRO_HW_RENDER_INTERFACE_D3D12,
        interface_version: RETRO_HW_RENDER_INTERFACE_D3D12_VERSION,
        handle: std::ptr::null_mut(),
        device: device.as_raw(),
        queue: queue.as_raw(),
        d3d_compile,
        required_state: D3D12_RESOURCE_STATE_COPY_SOURCE.0,
        set_texture: Some(set_texture),
        // v2 só se o core pedir (`negotiate`).
        get_sync_index: None,
        get_sync_index_mask: None,
        wait_sync_index: None,
        set_texture_fenced: None,
    });
    let ptr: *mut retro_hw_render_interface_d3d12 = &mut *interface;
    interface.handle = ptr.cast();
    log::info!("D3D12 pronto: {adapter}, nível mínimo 11_0, depuração {debug}");
    *active() = Some(D3d12Context {
        device,
        queue,
        fence,
        fence_value: 0,
        info_queue,
        compiler,
        _interface: interface,
        texture: None,
        texture_fence: None,
        v2: false,
        sync_index: 0,
        sync_done: [0; SYNC_INDICES],
        sync_held: Default::default(),
        slots,
        next: 0,
        adapter,
        warned: Vec::new(),
        set_texture_thread: None,
        capture_thread: None,
        ring: None,
        ring_failed: false,
        ring_frame: None,
    });
    *RING_ACCEPTED.lock().unwrap_or_else(|p| p.into_inner()) = None;
    RING_REQUEST
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take();
    *stats() = D3d11Stats::default();
    Ok(ptr as usize)
}

/// `set_texture` da v1: guarda a textura do próximo `video_refresh`.
unsafe extern "C" fn set_texture(_handle: *mut c_void, texture: *mut c_void, format: c_int) {
    let mut guard = active();
    let Some(ctx) = guard.as_mut() else { return };
    // SAFETY: o core passa um `ID3D12Resource*` válido ou nulo; o `cloned`
    // faz o `AddRef`, e a referência cai com a próxima textura ou no fim.
    let resource = unsafe { ID3D12Resource::from_raw_borrowed(&texture) }.cloned();
    ctx.texture = resource.map(|r| (r, DXGI_FORMAT(format)));
    ctx.texture_fence = None;
    if ctx.set_texture_thread.is_none() {
        let id = std::thread::current().id();
        ctx.set_texture_thread = Some(id);
        log::info!("D3D12: set_texture na thread {id:?}, formato {format}");
    }
}

// --- Interface v2 (`libretro_d3d12.h` do libretro-common) -----------------
//
// O core guarda uma textura de apresentação por índice de sincronia e passa
// a do quadro com uma fence. A nossa cópia (para o anel ou para a leitura
// pela CPU) espera essa fence na GPU e sai na fila do core; o `wait_sync_index`
// segura o core até a cópia que leu a textura daquele índice terminar.

/// `set_texture_fenced` da v2: guarda a textura e a fence do quadro.
unsafe extern "C" fn v2_set_texture_fenced(
    _handle: *mut c_void,
    texture: *mut c_void,
    format: c_int,
    fence: *mut c_void,
    value: u64,
) {
    let mut guard = active();
    let Some(ctx) = guard.as_mut() else { return };
    // SAFETY: o core passa um `ID3D12Resource*` e um `ID3D12Fence*` válidos
    // ou nulos; o `cloned` faz o `AddRef` ("The frontend holds references to
    // the texture and the fence for as long as it uses them").
    let resource = unsafe { ID3D12Resource::from_raw_borrowed(&texture) }.cloned();
    let fence = unsafe { ID3D12Fence::from_raw_borrowed(&fence) }.cloned();
    ctx.texture = resource.map(|r| (r, DXGI_FORMAT(format)));
    // "one with nothing to wait for passes a NULL fence".
    ctx.texture_fence = fence.map(|f| (f, value));
    if ctx.set_texture_thread.is_none() {
        let id = std::thread::current().id();
        ctx.set_texture_thread = Some(id);
        log::info!("D3D12: set_texture_fenced na thread {id:?}, formato {format}");
    }
}

unsafe extern "C" fn v2_get_sync_index(_handle: *mut c_void) -> std::os::raw::c_uint {
    active().as_ref().map_or(0, |ctx| ctx.sync_index)
}

unsafe extern "C" fn v2_get_sync_index_mask(_handle: *mut c_void) -> std::os::raw::c_uint {
    (1 << SYNC_INDICES) - 1
}

/// "Blocks until the frontend has finished every use of the texture last
/// handed over for the current sync index": espera a nossa fence passar do
/// valor da cópia que leu aquela textura. Fora do lock: a espera é na CPU.
unsafe extern "C" fn v2_wait_sync_index(_handle: *mut c_void) {
    let (fence, value) = {
        let guard = active();
        let Some(ctx) = guard.as_ref() else { return };
        (ctx.fence.clone(), ctx.sync_done[ctx.sync_index as usize])
    };
    // SAFETY: fence viva (a referência do `clone`); handle nulo = bloqueia
    // até o valor (Microsoft Learn, `SetEventOnCompletion`).
    unsafe {
        if fence.GetCompletedValue() < value {
            if let Err(e) = fence.SetEventOnCompletion(value, HANDLE::default()) {
                log::warn!("D3D12: wait_sync_index: {e}");
            }
        }
    }
}

/// O core negociou a interface até `max_version`
/// (`SET_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE`). Com 2 ou mais, a
/// interface do contexto já criado passa para a v2 antes de o core lê-la no
/// `GET_HW_RENDER_INTERFACE` ("hands out min(max_render_interface_version,
/// what it implements)"). Devolve a versão entregue.
pub(crate) fn negotiate(max_version: u32) -> u32 {
    let mut guard = active();
    let Some(ctx) = guard.as_mut() else {
        return RETRO_HW_RENDER_INTERFACE_D3D12_VERSION;
    };
    if max_version < RETRO_HW_RENDER_INTERFACE_D3D12_VERSION_2 {
        return ctx._interface.interface_version;
    }
    let i = &mut ctx._interface;
    i.interface_version = RETRO_HW_RENDER_INTERFACE_D3D12_VERSION_2;
    i.get_sync_index = Some(v2_get_sync_index);
    i.get_sync_index_mask = Some(v2_get_sync_index_mask);
    i.wait_sync_index = Some(v2_wait_sync_index);
    i.set_texture_fenced = Some(v2_set_texture_fenced);
    ctx.v2 = true;
    log::info!(
        "D3D12: interface v2 negociada com o core ({SYNC_INDICES} índices de sincronia, quadro com fence)"
    );
    RETRO_HW_RENDER_INTERFACE_D3D12_VERSION_2
}

/// Solta a fila, o device e o compilador, depois de esperar a GPU. O core já
/// recebeu `context_destroy`.
pub(crate) fn destroy() {
    let ctx = active().take();
    drop(ctx);
}

/// Dentro do `video_refresh(RETRO_HW_FRAME_BUFFER_VALID)`: manda a cópia da
/// textura do `set_texture` para o buffer de leitura, na fila do core.
pub(crate) fn capture(width: u32, height: u32) {
    let mut guard = active();
    let Some(ctx) = guard.as_mut() else { return };
    capture_frame(ctx, width, height);
    if ctx.v2 {
        // "It changes only inside video_refresh(RETRO_HW_FRAME_BUFFER_VALID)":
        // o índice deste quadro passa a esperar a nossa última cópia, e o
        // próximo quadro vai para o outro.
        let i = ctx.sync_index as usize;
        ctx.sync_done[i] = ctx.fence_value;
        ctx.sync_held[i] = ctx.texture.as_ref().map(|(t, _)| {
            (
                t.clone(),
                ctx.texture_fence.as_ref().map(|(f, _)| f.clone()),
            )
        });
        ctx.sync_index = ((i + 1) % SYNC_INDICES) as u32;
    }
}

fn capture_frame(ctx: &mut D3d12Context, width: u32, height: u32) {
    if ctx.capture_thread.is_none() {
        let id = std::thread::current().id();
        ctx.capture_thread = Some(id);
        log::info!("D3D12: video_refresh na thread {id:?}");
    }
    let Some((texture, declared)) = ctx.texture.clone() else {
        ctx.warn_once("tex", || {
            "o core chamou video_refresh sem set_texture".into()
        });
        return;
    };
    // SAFETY: consulta sem efeito colateral.
    let desc = unsafe { texture.GetDesc() };
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D || desc.SampleDesc.Count > 1 {
        let (dim, samples) = (desc.Dimension.0, desc.SampleDesc.Count);
        ctx.warn_once("shape", || {
            format!("quadro de dimensão {dim} com {samples} amostra(s) ainda sem suporte")
        });
        return;
    }
    // A ordem dos canais vem do formato declarado (o Dolphin declara
    // `R8G8B8A8_UNORM`); sem conversão para ele, do formato do recurso.
    let Some(channels) = channels(declared).or_else(|| channels(desc.Format)) else {
        let (d, f) = (declared.0, desc.Format.0);
        ctx.warn_once("format", || {
            format!("formato DXGI {d} (recurso {f}) ainda sem conversão")
        });
        return;
    };
    let (w, h) = (
        width.min(desc.Width.min(u32::MAX as u64) as u32),
        height.min(desc.Height),
    );
    if w == 0 || h == 0 {
        return;
    }
    // v2: "The texture is complete, and in required_state, once @fence has
    // reached @value; the frontend does not read it before then". A espera
    // fica na GPU, na fila das nossas cópias (`ID3D12CommandQueue::Wait`:
    // "Queues a GPU-side wait, and returns immediately").
    if let Some((fence, value)) = ctx.texture_fence.as_ref() {
        // SAFETY: fila e fence vivas (a fence é do core, no nosso device).
        if let Err(e) = unsafe { ctx.queue.Wait(fence, *value) } {
            let reason = ctx.removed_reason();
            ctx.warn_once("fenced_wait", || {
                format!("espera da fence do core: {e} ({reason})")
            });
            return;
        }
    }
    if let Some(slot) = ctx.copy_to_ring(&texture, &desc, w, h) {
        // `u32::MAX`: quadro descartado (slot ocupado).
        if slot != u32::MAX {
            ctx.ring_frame = Some((slot, w, h));
        }
        return;
    }
    let idx = ctx.next;
    if let Err(e) = ctx.wait(ctx.slots[idx].fence_value) {
        let reason = ctx.removed_reason();
        ctx.warn_once("wait", || format!("espera da fence: {e} ({reason})"));
        return;
    }
    ctx.slots[idx].pending = None;
    let reuse = ctx.slots[idx]
        .readback
        .as_ref()
        .is_some_and(|r| r.width == w && r.height == h && r.format == desc.Format);
    if !reuse {
        match ctx.create_readback(desc.Format, w, h) {
            Ok(r) => ctx.slots[idx].readback = Some(r),
            Err(e) => {
                ctx.slots[idx].readback = None;
                ctx.warn_once("readback", || format!("buffer de leitura {w}x{h}: {e}"));
                return;
            }
        }
    }
    let Some(readback) = ctx.slots[idx].readback.as_ref() else {
        return;
    };
    let dst = D3D12_TEXTURE_COPY_LOCATION {
        pResource: ManuallyDrop::new(Some(readback.buffer.clone())),
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            PlacedFootprint: readback.footprint,
        },
    };
    if let Err(e) = ctx.submit_copy(dst, &texture, w, h) {
        let reason = ctx.removed_reason();
        ctx.warn_once("copy", || format!("cópia do quadro: {e} ({reason})"));
        return;
    }
    ctx.slots[idx].pending = Some(Pending {
        width: w,
        height: h,
        channels,
    });
}

/// Depois do `retro_run`: lê a cópia emitida no `video_refresh` como RGBA8
/// compacto (`w * 4` bytes por linha). Um quadro de atraso, como no D3D11
/// (`REEMU_D3D_READBACK=sync` lê o que acabou de ser copiado).
pub(crate) fn read_frame() -> Option<ReadFrame> {
    let mut guard = active();
    let ctx = guard.as_mut()?;
    if let Some((slot, w, h)) = ctx.ring_frame.take() {
        let mut s = stats();
        s.frames += 1;
        s.shared += 1;
        return Some(ReadFrame::Slot(slot, w, h));
    }
    let idx = if sync_readback() {
        ctx.next ^ 1
    } else {
        ctx.next
    };
    let pending = ctx.slots[idx].pending.take()?;
    let started = Instant::now();
    if let Err(e) = ctx.wait(ctx.slots[idx].fence_value) {
        let reason = ctx.removed_reason();
        ctx.warn_once("wait", || format!("espera da fence: {e} ({reason})"));
        return None;
    }
    let waited = Instant::now();
    let readback = ctx.slots[idx].readback.as_ref()?;
    let read_range = D3D12_RANGE {
        Begin: 0,
        End: readback.total as usize,
    };
    let mut data: *mut c_void = std::ptr::null_mut();
    // SAFETY: buffer de heap READBACK; a GPU já terminou a cópia (fence).
    if let Err(e) = unsafe { readback.buffer.Map(0, Some(&read_range), Some(&mut data)) } {
        ctx.warn_once("map", || format!("Map do buffer de leitura: {e}"));
        return None;
    }
    let base = data as *const u8;
    let offset = readback.footprint.Offset as usize;
    let pitch = readback.footprint.Footprint.RowPitch as usize;
    let (w, h) = (pending.width as usize, pending.height as usize);
    let row = w * 4;
    let mut out = Vec::with_capacity(row * h);
    for y in 0..h {
        // SAFETY: o footprint garante `h` linhas de `RowPitch` bytes, cada
        // uma com ao menos `w * 4` bytes do quadro.
        let src = unsafe { std::slice::from_raw_parts(base.add(offset + y * pitch), row) };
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
    let written = D3D12_RANGE { Begin: 0, End: 0 };
    // SAFETY: par do `Map` acima; nada escrito pela CPU.
    unsafe { readback.buffer.Unmap(0, Some(&written)) };
    let done = Instant::now();
    let mut s = stats();
    s.frames += 1;
    s.map_wait += waited - started;
    s.copy += done - waited;
    s.worst = s.worst.max(done - started);
    Some(ReadFrame::Rgba(out, pending.width, pending.height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_HEAP_TYPE_DEFAULT, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_COMMON,
        D3D12_RESOURCE_STATE_GENERIC_READ,
    };
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

    /// Device real, cópia e leitura de uma textura conhecida, sem core: a
    /// textura começa em COMMON (como a do Dolphin no `video_refresh`), então
    /// a cópia depende da promoção implícita para COPY_SOURCE. Precisa de GPU
    /// com D3D12; com `REEMU_D3D_DEBUG=1`, da camada de depuração instalada.
    #[test]
    #[ignore = "precisa de GPU D3D12"]
    fn device_copy_and_read_back() {
        create().expect("device D3D12");
        let (w, h) = (8u32, 4u32);
        let pixels: Vec<u8> = (0..w * h)
            .flat_map(|i| [i as u8, 0x40, 0x80, 0xff])
            .collect();
        let texture = {
            let guard = active();
            let ctx = guard.as_ref().unwrap();
            upload_texture(ctx, &pixels, w, h)
        };
        // SAFETY: recurso vivo; o `set_texture` faz o próprio `AddRef`.
        unsafe {
            set_texture(
                std::ptr::null_mut(),
                texture.as_raw(),
                DXGI_FORMAT_B8G8R8A8_UNORM.0,
            )
        };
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

    /// Textura B8G8R8A8 em COMMON com `pixels`, via buffer UPLOAD e cópia na
    /// fila do contexto (espera a fence antes de devolver).
    fn upload_texture(ctx: &D3d12Context, pixels: &[u8], w: u32, h: u32) -> ID3D12Resource {
        unsafe {
            let tex_desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Alignment: 0,
                Width: w as u64,
                Height: h,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
                Flags: D3D12_RESOURCE_FLAG_NONE,
            };
            let mut tex: Option<ID3D12Resource> = None;
            ctx.device
                .CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES {
                        Type: D3D12_HEAP_TYPE_DEFAULT,
                        ..Default::default()
                    },
                    D3D12_HEAP_FLAG_NONE,
                    &tex_desc,
                    D3D12_RESOURCE_STATE_COMMON,
                    None,
                    &mut tex,
                )
                .unwrap();
            let tex = tex.unwrap();
            let mut fp = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
            let mut total = 0u64;
            ctx.device.GetCopyableFootprints(
                &tex_desc,
                0,
                1,
                0,
                Some(&mut fp),
                None,
                None,
                Some(&mut total),
            );
            let buf_desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Alignment: 0,
                Width: total,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_UNKNOWN,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                Flags: D3D12_RESOURCE_FLAG_NONE,
            };
            let mut upload: Option<ID3D12Resource> = None;
            ctx.device
                .CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES {
                        Type: D3D12_HEAP_TYPE_UPLOAD,
                        ..Default::default()
                    },
                    D3D12_HEAP_FLAG_NONE,
                    &buf_desc,
                    D3D12_RESOURCE_STATE_GENERIC_READ,
                    None,
                    &mut upload,
                )
                .unwrap();
            let upload = upload.unwrap();
            let mut data: *mut c_void = std::ptr::null_mut();
            upload.Map(0, None, Some(&mut data)).unwrap();
            for y in 0..h as usize {
                std::ptr::copy_nonoverlapping(
                    pixels.as_ptr().add(y * w as usize * 4),
                    (data as *mut u8).add(fp.Offset as usize + y * fp.Footprint.RowPitch as usize),
                    w as usize * 4,
                );
            }
            upload.Unmap(0, None);
            let allocator: ID3D12CommandAllocator = ctx
                .device
                .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
                .unwrap();
            let list: ID3D12GraphicsCommandList = ctx
                .device
                .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
                .unwrap();
            let dst = D3D12_TEXTURE_COPY_LOCATION {
                pResource: ManuallyDrop::new(Some(tex.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    SubresourceIndex: 0,
                },
            };
            let src = D3D12_TEXTURE_COPY_LOCATION {
                pResource: ManuallyDrop::new(Some(upload.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: fp,
                },
            };
            // COMMON → COPY_DEST por promoção. Só a promoção para um estado
            // de leitura decai no fim da execução; esta fica em COPY_DEST, e
            // a lista termina com a barreira de volta para COMMON.
            list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
            drop(ManuallyDrop::into_inner(dst.pResource));
            drop(ManuallyDrop::into_inner(src.pResource));
            let barrier = windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_BARRIER {
                Type: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                Flags: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_BARRIER_0 {
                    Transition: ManuallyDrop::new(
                        windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_TRANSITION_BARRIER {
                            pResource: ManuallyDrop::new(Some(tex.clone())),
                            Subresource: 0,
                            StateBefore: D3D12_RESOURCE_STATE_COPY_DEST,
                            StateAfter: D3D12_RESOURCE_STATE_COMMON,
                        },
                    ),
                },
            };
            list.ResourceBarrier(std::slice::from_ref(&barrier));
            let t = ManuallyDrop::into_inner(barrier.Anonymous.Transition);
            drop(ManuallyDrop::into_inner(t.pResource));
            list.Close().unwrap();
            ctx.queue
                .ExecuteCommandLists(&[Some(list.cast::<ID3D12CommandList>().unwrap())]);
            let fence: ID3D12Fence = ctx.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            ctx.queue.Signal(&fence, 1).unwrap();
            fence.SetEventOnCompletion(1, HANDLE::default()).unwrap();
            tex
        }
    }
}
