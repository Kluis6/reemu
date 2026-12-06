//! Interop GL → Vulkan no Windows, lado do app (tarefa B2 do TASKS).
//!
//! O core OpenGL roda no processo filho e o GL não sabe EXPORTAR memória
//! (EXT_external_objects só importa), então quem aloca é o Vulkan daqui: um
//! anel de imagens exportáveis, cada uma com um handle NT do Windows que é
//! duplicado pro processo do core. O filho importa (B3), desenha nelas e
//! avisa por semáforo (B4); o app amostra sem cópia (B5).
//!
//! Ligado por padrão desde o B5 (2026-10-11); `REEMU_GL_INTEROP=0` força o
//! readback. Qualquer falha (GPU sem as extensões, UUIDs diferentes, import
//! recusado, nenhum slot livre) cai no readback sem travar.
//!
//! Regras da especificação Vulkan seguidas (docs.vulkan.org):
//! - a imagem declara o tipo de handle em `VkExternalMemoryImageCreateInfo`;
//! - "handleType must have been included in
//!   VkExportMemoryAllocateInfo::handleTypes when memory was created"
//!   (VUID-VkMemoryGetWin32HandleInfoKHR-handleType-00662);
//! - handle NT: `vkGetMemoryWin32HandleKHR` "no more than once" por memória e
//!   tipo (VUID-...-00663), e o handle é do app — "must release ownership of
//!   them using the CloseHandle system call";
//! - `VK_EXTERNAL_MEMORY_FEATURE_DEDICATED_ONLY_BIT` exige
//!   `VkMemoryDedicatedAllocateInfo`; aqui a alocação é SEMPRE dedicada
//!   (permitido em qualquer caso desde o Vulkan 1.1), e o filho é avisado
//!   (o GL pede `DEDICATED_MEMORY_OBJECT_EXT` nesse caso — B3).
//!
//! Sincronização (B4), no molde do exemplo oficial `open_gl_interop` do
//! Vulkan-Samples: dois semáforos binários exportáveis por imagem — `done`
//! (o GL sinaliza ao terminar o quadro, o app espera antes de amostrar) e
//! `free` (o app sinaliza ao terminar de ler, o GL espera antes de desenhar
//! de novo). Handles NT: "owned by the application ... must release
//! ownership of them using the CloseHandle system call"
//! (`vkGetSemaphoreWin32HandleKHR`), um export por semáforo
//! (VUID-VkSemaphoreGetWin32HandleInfoKHR-handleType-01127). A imagem passa
//! de um lado pro outro em `SHADER_READ_ONLY_OPTIMAL` (= `TextureUses::RESOURCE`
//! do wgpu, = `GL_LAYOUT_SHADER_READ_ONLY_EXT`).

use ash::vk;
use windows_sys::Win32::Foundation::{CloseHandle, DuplicateHandle, DUPLICATE_SAME_ACCESS, HANDLE};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcess, PROCESS_DUP_HANDLE};

const HANDLE_TYPE: vk::ExternalMemoryHandleTypeFlags =
    vk::ExternalMemoryHandleTypeFlags::OPAQUE_WIN32;
const SEM_HANDLE_TYPE: vk::ExternalSemaphoreHandleTypeFlags =
    vk::ExternalSemaphoreHandleTypeFlags::OPAQUE_WIN32;
/// Formato do quadro do core (o FBO do GL é RGBA8).
const FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;

/// O interop está ligado? (Padrão; `REEMU_GL_INTEROP=0` desliga — mesma
/// regra do processo do core, `core_loader_desktop::gl_interop_wanted`.)
pub fn requested() -> bool {
    emu_session::gl_interop_wanted()
}

/// Abre o device com `VK_KHR_external_memory_win32` e
/// `VK_KHR_external_semaphore_win32` (mesmo molde do `sync_fd` do Linux).
/// `None` = não pedido, não é Vulkan ou a GPU não tem as extensões — o
/// chamador cai no device de sempre.
pub(super) fn create_device(
    instance: &wgpu::Instance,
    wanted: wgpu::Features,
) -> Option<(wgpu::Adapter, wgpu::Device, wgpu::Queue, wgpu::Features)> {
    if !requested() {
        return None;
    }
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        ..Default::default()
    }))
    .ok()?;
    if adapter.get_info().backend != wgpu::Backend::Vulkan {
        return None;
    }
    let exts = [
        ash::khr::external_memory_win32::NAME,
        ash::khr::external_semaphore_win32::NAME,
    ];
    let features = wanted & adapter.features();
    let limits = video_surface::device_limits(&adapter);
    let open = {
        let hal = unsafe { adapter.as_hal::<wgpu::hal::api::Vulkan>() }?;
        let caps = hal.physical_device_capabilities();
        if !exts.iter().all(|e| caps.supports_extension(e)) {
            log::info!("interop GL→Vulkan: GPU sem as extensões Win32 — device de sempre");
            return None;
        }
        // Opcional: a cópia zero do Direct3D 11 sincroniza pelo keyed mutex
        // das texturas compartilhadas (`VK_KHR_win32_keyed_mutex`). Sem ela,
        // o core D3D11 segue lendo pela CPU.
        let keyed = caps
            .supports_extension(ash::khr::win32_keyed_mutex::NAME)
            .then_some(ash::khr::win32_keyed_mutex::NAME);
        // SAFETY: a callback só ACRESCENTA extensões que o device suporta
        // (conferido logo acima).
        unsafe {
            hal.open_with_callback(
                features,
                &limits,
                &wgpu::MemoryHints::default(),
                Some(Box::new(move |args| {
                    for e in exts.into_iter().chain(keyed) {
                        if !args.extensions.contains(&e) {
                            args.extensions.push(e);
                        }
                    }
                })),
            )
        }
        .inspect_err(|e| log::warn!("device com as extensões Win32: {e}"))
        .ok()?
    };
    // SAFETY: `open` veio deste `adapter`, com exatamente `features`.
    let (device, queue) = unsafe {
        adapter.create_device_from_hal(
            open,
            &wgpu::DeviceDescriptor {
                label: Some("video-surface device (interop win32)"),
                required_features: features,
                required_limits: limits,
                ..Default::default()
            },
        )
    }
    .inspect_err(|e| log::warn!("create_device_from_hal: {e}"))
    .ok()?;
    log::info!("interop GL→Vulkan: device com external_memory_win32 + external_semaphore_win32");
    Some((adapter, device, queue, features))
}

/// Uma imagem do anel: a textura do wgpu (dona da `VkImage` e da memória) e
/// o handle NT exportado (do app até ser duplicado e fechado).
pub struct ExportedImage {
    /// Dona da `VkImage` e da memória (soltar destrói as duas). Só é LIDA no
    /// B5, quando o app amostrar o quadro que o core desenhou aqui.
    #[allow(dead_code)]
    pub texture: wgpu::Texture,
    /// Handle NT como número (`HANDLE` é ponteiro cru e não é `Send`; o
    /// `FrameProcessor` passa entre threads).
    pub handle: usize,
    /// Tamanho da alocação — o GL precisa dele no import (`glImportMemoryWin32HandleEXT`).
    pub alloc_size: u64,
    /// O GL sinaliza ao terminar de desenhar; o app espera antes de amostrar.
    /// Destruído junto com a textura (callback de drop do wgpu, depois da
    /// GPU largar a imagem).
    #[allow(dead_code)] // lido no B5 (e no teste do B4)
    pub done_sem: vk::Semaphore,
    /// O app sinaliza ao terminar de ler; o GL espera antes de redesenhar.
    #[allow(dead_code)] // lido no B5 (e no teste do B4)
    pub free_sem: vk::Semaphore,
    /// Handles NT exportados de `done_sem`/`free_sem`.
    pub done_handle: usize,
    pub free_handle: usize,
    /// `VkImageCreateFlags`/`VkImageUsageFlags` da criação (o filho Vulkan
    /// recria a imagem igual pra importar a memória, C3b).
    pub flags: u32,
    pub usage: u32,
    /// Tipo de memória da alocação: no import de um handle opaco, "the values
    /// of allocationSize and memoryTypeIndex must match those specified when
    /// the payload being imported was created"
    /// (VUID-VkMemoryAllocateInfo-allocationSize-01743).
    pub memory_type: u32,
    /// A `VkImage` crua (dona: `texture`) — pro *acquire* do C3b.
    pub image: vk::Image,
}

impl Drop for ExportedImage {
    fn drop(&mut self) {
        for h in [self.handle, self.done_handle, self.free_handle] {
            if h != 0 {
                // SAFETY: handle NT nosso, ainda não fechado.
                unsafe { CloseHandle(h as HANDLE) };
            }
        }
    }
}

/// Semáforo binário exportável como handle NT opaco + o handle.
fn exportable_semaphore(
    raw: &ash::Device,
    win32: &ash::khr::external_semaphore_win32::Device,
) -> Result<(vk::Semaphore, usize), String> {
    let mut export = vk::ExportSemaphoreCreateInfo::default().handle_types(SEM_HANDLE_TYPE);
    let info = vk::SemaphoreCreateInfo::default().push_next(&mut export);
    let sem = unsafe { raw.create_semaphore(&info, None) }
        .map_err(|e| format!("vkCreateSemaphore (export): {e}"))?;
    let get = vk::SemaphoreGetWin32HandleInfoKHR::default()
        .semaphore(sem)
        .handle_type(SEM_HANDLE_TYPE);
    match unsafe { win32.get_semaphore_win32_handle(&get) } {
        Ok(h) => Ok((sem, h as usize)),
        Err(e) => {
            unsafe { raw.destroy_semaphore(sem, None) };
            Err(format!("vkGetSemaphoreWin32HandleKHR: {e}"))
        }
    }
}

/// Usos de imagem que as features do formato permitem (o mapa feature → uso
/// das "Format Feature" da spec Vulkan). `INPUT_ATTACHMENT` vale pra formato
/// de color attachment.
fn usage_from_features(f: vk::FormatFeatureFlags) -> vk::ImageUsageFlags {
    use vk::{FormatFeatureFlags as F, ImageUsageFlags as U};
    let mut u = U::empty();
    for (feat, usage) in [
        (F::SAMPLED_IMAGE, U::SAMPLED),
        (F::STORAGE_IMAGE, U::STORAGE),
        (
            F::COLOR_ATTACHMENT,
            U::COLOR_ATTACHMENT | U::INPUT_ATTACHMENT,
        ),
        (F::TRANSFER_SRC, U::TRANSFER_SRC),
        (F::TRANSFER_DST, U::TRANSFER_DST),
    ] {
        if f.contains(feat) {
            u |= usage;
        }
    }
    u
}

/// A GPU exporta `FORMAT` com esses flags/usos como handle NT opaco?
/// (`vkGetPhysicalDeviceImageFormatProperties2` +
/// `VkPhysicalDeviceExternalImageFormatInfo` → `VkExternalImageFormatProperties`.)
fn exportable(
    instance: &ash::Instance,
    phys: vk::PhysicalDevice,
    flags: vk::ImageCreateFlags,
    usage: vk::ImageUsageFlags,
) -> bool {
    let mut ext_info =
        vk::PhysicalDeviceExternalImageFormatInfo::default().handle_type(HANDLE_TYPE);
    let info = vk::PhysicalDeviceImageFormatInfo2::default()
        .format(FORMAT)
        .ty(vk::ImageType::TYPE_2D)
        .tiling(vk::ImageTiling::OPTIMAL)
        .usage(usage)
        .flags(flags)
        .push_next(&mut ext_info);
    let mut ext_props = vk::ExternalImageFormatProperties::default();
    let mut props = vk::ImageFormatProperties2::default().push_next(&mut ext_props);
    unsafe { instance.get_physical_device_image_format_properties2(phys, &info, &mut props) }
        .is_ok()
        && ext_props
            .external_memory_properties
            .external_memory_features
            .contains(vk::ExternalMemoryFeatureFlags::EXPORTABLE)
}

/// Aloca `n` imagens `w`×`h` exportáveis como handle NT opaco.
pub(super) fn allocate_ring(
    device: &wgpu::Device,
    adapter: &wgpu::Adapter,
    n: usize,
    w: u32,
    h: u32,
) -> Result<Vec<ExportedImage>, String> {
    let hal_adapter =
        unsafe { adapter.as_hal::<wgpu::hal::api::Vulkan>() }.ok_or("adapter não é Vulkan")?;
    let instance = hal_adapter.shared_instance().raw_instance().clone();
    let phys = hal_adapter.raw_physical_device();
    let hal_dev =
        unsafe { device.as_hal::<wgpu::hal::api::Vulkan>() }.ok_or("device não é Vulkan")?;
    let raw = hal_dev.raw_device().clone();
    // A imagem vai virar textura no GL do filho (B3). EXT_external_objects,
    // issue 13: "Require all supported usage flags be specified by the
    // application on the Vulkan side if the image is intended to alias with
    // an OpenGL texture" — então os usos saem das features do formato
    // (`vkGetPhysicalDeviceFormatProperties`, `optimalTilingFeatures`).
    // Issue 17: com GL ≥ 4.3 / texture_view no outro lado, "Vulkan
    // applications will be required to set the mutable format bit" →
    // `VK_IMAGE_CREATE_MUTABLE_FORMAT_BIT`.
    let flags = vk::ImageCreateFlags::MUTABLE_FORMAT;
    let fmt = unsafe { instance.get_physical_device_format_properties(phys, FORMAT) };
    let usage = usage_from_features(fmt.optimal_tiling_features);
    let base = vk::ImageUsageFlags::COLOR_ATTACHMENT
        | vk::ImageUsageFlags::SAMPLED
        | vk::ImageUsageFlags::TRANSFER_SRC
        | vk::ImageUsageFlags::TRANSFER_DST;
    // Sem export com todos os usos, tenta os mínimos (o GL pode recusar —
    // aí o filho cai no readback).
    let usage = if exportable(&instance, phys, flags, usage) {
        usage
    } else if exportable(&instance, phys, flags, base) {
        log::warn!(
            "interop GL→Vulkan: export com todos os usos ({usage:?}) recusado — só {base:?}"
        );
        base
    } else {
        return Err("a GPU não exporta essa imagem como handle Win32 opaco".into());
    };

    // O semáforo exporta como handle NT opaco?
    // (`vkGetPhysicalDeviceExternalSemaphoreProperties`.)
    let sem_props = unsafe {
        let info = vk::PhysicalDeviceExternalSemaphoreInfo::default().handle_type(SEM_HANDLE_TYPE);
        let mut props = vk::ExternalSemaphoreProperties::default();
        instance.get_physical_device_external_semaphore_properties(phys, &info, &mut props);
        props
    };
    if !sem_props
        .external_semaphore_features
        .contains(vk::ExternalSemaphoreFeatureFlags::EXPORTABLE)
    {
        return Err("a GPU não exporta semáforo como handle Win32 opaco".into());
    }
    let sem_win32 = ash::khr::external_semaphore_win32::Device::new(&instance, &raw);

    let mem_props = unsafe { instance.get_physical_device_memory_properties(phys) };
    let win32 = ash::khr::external_memory_win32::Device::new(&instance, &raw);
    let mut ring = Vec::with_capacity(n);
    for i in 0..n {
        let mut ext_img = vk::ExternalMemoryImageCreateInfo::default().handle_types(HANDLE_TYPE);
        let img_info = vk::ImageCreateInfo::default()
            .flags(flags)
            .image_type(vk::ImageType::TYPE_2D)
            .format(FORMAT)
            .extent(vk::Extent3D {
                width: w,
                height: h,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .push_next(&mut ext_img);
        let image = unsafe { raw.create_image(&img_info, None) }
            .map_err(|e| format!("vkCreateImage: {e}"))?;
        let req = unsafe { raw.get_image_memory_requirements(image) };
        let Some(type_index) = (0..mem_props.memory_type_count).find(|&t| {
            req.memory_type_bits & (1 << t) != 0
                && mem_props.memory_types[t as usize]
                    .property_flags
                    .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
        }) else {
            unsafe { raw.destroy_image(image, None) };
            return Err("nenhum tipo de memória DEVICE_LOCAL pra imagem".into());
        };
        let mut export = vk::ExportMemoryAllocateInfo::default().handle_types(HANDLE_TYPE);
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
        let alloc = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(type_index)
            .push_next(&mut export)
            .push_next(&mut dedicated);
        let memory = match unsafe { raw.allocate_memory(&alloc, None) } {
            Ok(m) => m,
            Err(e) => {
                unsafe { raw.destroy_image(image, None) };
                return Err(format!("vkAllocateMemory: {e}"));
            }
        };
        let cleanup = |raw: &ash::Device| unsafe {
            raw.destroy_image(image, None);
            raw.free_memory(memory, None);
        };
        if let Err(e) = unsafe { raw.bind_image_memory(image, memory, 0) } {
            cleanup(&raw);
            return Err(format!("vkBindImageMemory: {e}"));
        }
        let get = vk::MemoryGetWin32HandleInfoKHR::default()
            .memory(memory)
            .handle_type(HANDLE_TYPE);
        let handle = match unsafe { win32.get_memory_win32_handle(&get) } {
            Ok(h) => h as usize,
            Err(e) => {
                cleanup(&raw);
                return Err(format!("vkGetMemoryWin32HandleKHR: {e}"));
            }
        };
        let close = |h: usize| unsafe {
            CloseHandle(h as HANDLE);
        };
        let (done_sem, done_handle) = match exportable_semaphore(&raw, &sem_win32) {
            Ok(s) => s,
            Err(e) => {
                close(handle);
                cleanup(&raw);
                return Err(e);
            }
        };
        let (free_sem, free_handle) = match exportable_semaphore(&raw, &sem_win32) {
            Ok(s) => s,
            Err(e) => {
                close(handle);
                close(done_handle);
                unsafe { raw.destroy_semaphore(done_sem, None) };
                cleanup(&raw);
                return Err(e);
            }
        };

        // A textura do wgpu passa a ser a dona: destrói imagem e memória
        // quando for solta.
        let raw_drop = raw.clone();
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let hal_desc = wgpu::hal::TextureDescriptor {
            label: Some("interop win32"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUses::RESOURCE,
            memory_flags: wgpu::hal::MemoryFlags::empty(),
            view_formats: vec![],
            texture_binding_view_dimension: None,
        };
        // SAFETY: `image` acabou de ser criada neste device e ligada à memória.
        let hal_tex = unsafe {
            hal_dev.texture_from_raw(
                image,
                &hal_desc,
                Some(Box::new(move || {
                    raw_drop.destroy_image(image, None);
                    raw_drop.free_memory(memory, None);
                    raw_drop.destroy_semaphore(done_sem, None);
                    raw_drop.destroy_semaphore(free_sem, None);
                })),
                wgpu::hal::vulkan::TextureMemory::External,
            )
        };
        let desc = wgpu::TextureDescriptor {
            label: Some("interop win32"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        };
        // SAFETY: `hal_tex` recém-embrulhado deste device.
        let texture = unsafe {
            device.create_texture_from_hal::<wgpu::hal::api::Vulkan>(
                hal_tex,
                &desc,
                wgpu::TextureUses::RESOURCE,
                // conteúdo escrito por fora a cada quadro: sem limpeza preguiçosa,
                // como no wgpu 30 (`cleared`, changelog v31.0.0, #10076).
                true,
            )
        };
        log::debug!("interop win32: imagem {i} {w}x{h}, {} bytes", req.size);
        ring.push(ExportedImage {
            texture,
            handle,
            alloc_size: req.size,
            done_sem,
            free_sem,
            done_handle,
            free_handle,
            flags: flags.as_raw(),
            usage: usage.as_raw(),
            memory_type: type_index,
            image,
        });
    }
    Ok(ring)
}

/// Duplica `handle` pro processo `pid` (o `reemu-core-host`) e devolve o
/// valor do handle LÁ — é esse número que vai na mensagem. O nosso continua
/// aberto (fecha no `Drop` da `ExportedImage`).
pub fn duplicate_into(pid: u32, handle: usize) -> Result<u64, String> {
    // SAFETY: chamadas Win32 com handles válidos; o do processo é fechado.
    unsafe {
        let proc = OpenProcess(PROCESS_DUP_HANDLE, 0, pid);
        if proc.is_null() {
            return Err(format!(
                "OpenProcess({pid}): {}",
                std::io::Error::last_os_error()
            ));
        }
        let mut out: HANDLE = std::ptr::null_mut();
        let ok = DuplicateHandle(
            GetCurrentProcess(),
            handle as HANDLE,
            proc,
            &mut out,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        );
        let err = std::io::Error::last_os_error();
        CloseHandle(proc);
        if ok == 0 {
            return Err(format!("DuplicateHandle: {err}"));
        }
        Ok(out as u64)
    }
}

/// *Acquire* do anel quando quem escreve é um core Vulkan no processo filho
/// (C3b). Recursos compartilhados entre instâncias "must also explicitly
/// manage ownership transfers between local and external queues ...
/// regardless of the VkSharingMode" (spec Vulkan, Queue Family Ownership
/// Transfer): o filho faz o *release* pra `VK_QUEUE_FAMILY_EXTERNAL`
/// (`COLOR_ATTACHMENT_OPTIMAL` → `SHADER_READ_ONLY_OPTIMAL`) e sinaliza o
/// `done`; aqui, um lote que espera o `done` em `ALL_COMMANDS` ("the only
/// valid stage to wait on or wait for these operations") e roda a barreira
/// de *acquire* com os MESMOS `oldLayout`/`newLayout` ("must be equal to
/// values of oldLayout and newLayout in the acquire operation's memory
/// barrier"). A amostragem do wgpu vem depois na ordem de submissão, coberta
/// pelo 2º escopo da barreira. A volta (app → filho) não transfere: o filho
/// descarta o conteúdo ("If an application does not need the contents ... the
/// ownership transfer should be skipped").
pub(super) struct AcquireCmds {
    device: ash::Device,
    queue: vk::Queue,
    pool: vk::CommandPool,
    /// Um command buffer gravado uma vez por slot (`SIMULTANEOUS_USE`: o
    /// mesmo pode voltar à fila antes do anterior terminar).
    cmds: Vec<vk::CommandBuffer>,
}

impl AcquireCmds {
    pub(super) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        images: &[vk::Image],
    ) -> Result<Self, String> {
        // SAFETY: handles do device/fila do wgpu; os objetos daqui são nossos.
        unsafe {
            let hd = device
                .as_hal::<wgpu::hal::api::Vulkan>()
                .ok_or("device não é Vulkan")?;
            let raw = hd.raw_device().clone();
            let family = hd.queue_family_index();
            drop(hd);
            let q = queue
                .as_hal::<wgpu::hal::api::Vulkan>()
                .ok_or("fila não é Vulkan")?
                .as_raw();
            let pool = raw
                .create_command_pool(
                    &vk::CommandPoolCreateInfo::default().queue_family_index(family),
                    None,
                )
                .map_err(|e| format!("vkCreateCommandPool: {e}"))?;
            let mut me = Self {
                device: raw.clone(),
                queue: q,
                pool,
                cmds: Vec::new(),
            };
            let cmds = raw
                .allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default()
                        .command_pool(pool)
                        .level(vk::CommandBufferLevel::PRIMARY)
                        .command_buffer_count(images.len() as u32),
                )
                .map_err(|e| format!("vkAllocateCommandBuffers: {e}"))?;
            let sub = vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .level_count(1)
                .layer_count(1);
            for (&cmd, &image) in cmds.iter().zip(images) {
                raw.begin_command_buffer(
                    cmd,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::SIMULTANEOUS_USE),
                )
                .map_err(|e| format!("vkBeginCommandBuffer: {e}"))?;
                raw.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::ALL_COMMANDS,
                    vk::PipelineStageFlags::FRAGMENT_SHADER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[vk::ImageMemoryBarrier::default()
                        .src_access_mask(vk::AccessFlags::empty())
                        .dst_access_mask(vk::AccessFlags::SHADER_READ)
                        .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                        .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                        .src_queue_family_index(vk::QUEUE_FAMILY_EXTERNAL)
                        .dst_queue_family_index(family)
                        .image(image)
                        .subresource_range(sub)],
                );
                raw.end_command_buffer(cmd)
                    .map_err(|e| format!("vkEndCommandBuffer: {e}"))?;
            }
            me.cmds = cmds;
            Ok(me)
        }
    }

    /// Espera o `done` do slot e faz o *acquire* dele, num lote próprio na
    /// fila do wgpu (thread do compositor, como o `submit_vulkan_cmds`).
    pub(super) fn submit(&self, slot: usize, done: vk::Semaphore) -> bool {
        let Some(&cmd) = self.cmds.get(slot) else {
            return false;
        };
        let waits = [done];
        let stages = [vk::PipelineStageFlags::ALL_COMMANDS];
        let cmds = [cmd];
        let submit = vk::SubmitInfo::default()
            .wait_semaphores(&waits)
            .wait_dst_stage_mask(&stages)
            .command_buffers(&cmds);
        // SAFETY: fila do wgpu, sem submit concorrente nesta thread.
        match unsafe {
            self.device
                .queue_submit(self.queue, &[submit], vk::Fence::null())
        } {
            Ok(()) => true,
            Err(e) => {
                log::warn!("interop Vulkan→app: acquire do slot {slot}: {e}");
                false
            }
        }
    }
}

impl Drop for AcquireCmds {
    fn drop(&mut self) {
        // SAFETY: espera a fila (os lotes daqui terminam) antes de soltar.
        unsafe {
            let _ = self.device.queue_wait_idle(self.queue);
            self.device.destroy_command_pool(self.pool, None);
        }
    }
}

/// Cópia zero do Direct3D 11 (Windows): as texturas compartilhadas que o
/// core D3D11 do processo filho criou, importadas aqui como `VkImage`, e
/// um lote por slot que copia cada uma para a textura do anel do wgpu.
///
/// Spec Vulkan (docs.vulkan.org) e Microsoft Learn:
/// - `VK_EXTERNAL_MEMORY_HANDLE_TYPE_D3D11_TEXTURE_BIT` é o handle NT de
///   `IDXGIResource1::CreateSharedHandle`; o import exige
///   `VkMemoryDedicatedAllocateInfo` (DEDICATED_ONLY), o `allocationSize`
///   é ignorado e o `memoryTypeIndex` sai de
///   `vkGetMemoryWin32HandlePropertiesKHR` (`memoryTypeBits`, "one bit set
///   for every memory type which the specified Windows handle can be
///   imported as"). O import não fica com o handle: o duplicado daqui é
///   fechado com `CloseHandle`.
/// - `VkWin32KeyedMutexAcquireReleaseInfoKHR` no `VkSubmitInfo`: o lote
///   entra no keyed mutex com a chave 1 (a que o filho soltou) e sai com a
///   0 (a que o filho pede no próximo `AcquireSync`).
/// - Recurso de fora: *acquire* de `VK_QUEUE_FAMILY_EXTERNAL` antes de ler e
///   *release* de volta depois. NÃO VERIFICADO: a spec não diz em que layout
///   o conteúdo escrito pelo D3D11 chega; usamos `GENERAL` nos dois lados
///   (sem transição, para não arriscar descartar o conteúdo).
/// - `vkCmdBlitImage` converte formato (BGRA do core → RGBA do anel); com o
///   mesmo tamanho e `NEAREST`, é cópia texel a texel.
/// - O que a spec não diz: o que acontece quando o `pAcquireTimeouts`
///   vence. O filho solta a chave antes de mandar o quadro, então a espera
///   aqui não deveria acontecer.
///
/// Direct3D 12 (Fase 3b do plano 24), mesmo lote, outra sincronização:
/// - Texturas: `VK_EXTERNAL_MEMORY_HANDLE_TYPE_D3D12_RESOURCE_BIT`, handle NT
///   de `ID3D12Device::CreateSharedHandle` de um recurso committed; o
///   import também é DEDICATED_ONLY ("implementations are required to
///   report" o bit para esse tipo, `VkExternalMemoryFeatureFlagBits`).
/// - Duas fences D3D12 por slot importadas como semáforos **timeline**
///   (`VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_D3D12_FENCE_BIT`): "applications
///   should prefer importing such handle types into semaphores created with
///   a VkSemaphoreType of VK_SEMAPHORE_TYPE_TIMELINE, and use the
///   VkTimelineSemaphoreSubmitInfo structure" (`VkD3D12FenceSubmitInfoKHR`).
///   O lote espera `ready ≥ n` e sinaliza `free = n`, sendo `n` o número de
///   usos do slot, que o filho conta igual (`d3d12_context::SharedSlot`).
/// - Antes do lote, a CPU confere `ready` com prazo (`vkWaitSemaphores`):
///   uma espera na GPU por um sinal que não vem (filho morto, device
///   removido) travaria a fila do app inteiro. Vencido o prazo, o slot volta
///   sem cópia e `free = n` é sinalizado pela CPU (`vkSignalSemaphore`;
///   "value must have a value greater than the current value", que é `n-1`).
pub(super) struct D3d11Import {
    device: ash::Device,
    queue: vk::Queue,
    pool: vk::CommandPool,
    cmds: Vec<vk::CommandBuffer>,
    /// Imagem e memória importadas de cada slot (donos: esta struct).
    images: Vec<(vk::Image, vk::DeviceMemory)>,
    /// Direct3D 12: semáforos timeline `ready` e `free` de cada slot e os
    /// usos de cada um. Vazio no D3D11 (keyed mutex).
    fences: Vec<SlotFences>,
}

/// Fences D3D12 de um slot, importadas como semáforos timeline.
struct SlotFences {
    ready: vk::Semaphore,
    free: vk::Semaphore,
    uses: std::sync::atomic::AtomicU64,
}

/// Prazo (ns) da conferência de `ready` na CPU antes de copiar um slot D3D12.
const READY_TIMEOUT_NS: u64 = 100_000_000;

/// Tempo máximo (ms) que o lote espera o filho soltar o keyed mutex.
const KEYED_MUTEX_TIMEOUT_MS: u32 = 1000;
/// DXGI_FORMAT_R8G8B8A8_UNORM / DXGI_FORMAT_B8G8R8A8_UNORM.
const DXGI_R8G8B8A8_UNORM: u32 = 28;
const DXGI_B8G8R8A8_UNORM: u32 = 87;

fn vk_format_of_dxgi(format: u32) -> Option<vk::Format> {
    match format {
        DXGI_R8G8B8A8_UNORM => Some(vk::Format::R8G8B8A8_UNORM),
        DXGI_B8G8R8A8_UNORM => Some(vk::Format::B8G8R8A8_UNORM),
        _ => None,
    }
}

/// Duplica `handle` do processo `pid` (o filho) para este. O nosso é do
/// chamador, que fecha.
fn duplicate_from(pid: u32, handle: u64) -> Result<HANDLE, String> {
    // SAFETY: chamadas Win32 com handles válidos; o do processo é fechado.
    unsafe {
        let proc = OpenProcess(PROCESS_DUP_HANDLE, 0, pid);
        if proc.is_null() {
            return Err(format!(
                "OpenProcess({pid}): {}",
                std::io::Error::last_os_error()
            ));
        }
        let mut out: HANDLE = std::ptr::null_mut();
        let ok = DuplicateHandle(
            proc,
            handle as HANDLE,
            GetCurrentProcess(),
            &mut out,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        );
        let err = std::io::Error::last_os_error();
        CloseHandle(proc);
        if ok == 0 {
            return Err(format!("DuplicateHandle do filho: {err}"));
        }
        Ok(out)
    }
}

impl D3d11Import {
    /// Importa os `handles` (do processo `pid`) e grava, para cada slot `i`,
    /// a cópia para `targets[i]` (imagens do anel do wgpu, `w`×`h` RGBA8).
    /// `fences`: Direct3D 12, as fences `ready` e `free` de cada slot (vazias
    /// no D3D11).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        device: &wgpu::Device,
        adapter: &wgpu::Adapter,
        queue: &wgpu::Queue,
        pid: u32,
        handles: &[u64],
        fences: (&[u64], &[u64]),
        format: u32,
        w: u32,
        h: u32,
        targets: &[vk::Image],
    ) -> Result<Self, String> {
        let vk_format =
            vk_format_of_dxgi(format).ok_or_else(|| format!("formato DXGI {format} sem par"))?;
        if handles.len() != targets.len() {
            return Err("anel do filho e do app com tamanhos diferentes".into());
        }
        let d3d12 = !fences.0.is_empty();
        if d3d12 && (fences.0.len() != handles.len() || fences.1.len() != handles.len()) {
            return Err("anel D3D12 sem uma fence ready e uma free por slot".into());
        }
        let api = if d3d12 { "D3D12" } else { "D3D11" };
        let hal_adapter =
            unsafe { adapter.as_hal::<wgpu::hal::api::Vulkan>() }.ok_or("adapter não é Vulkan")?;
        let instance = hal_adapter.shared_instance().raw_instance().clone();
        let phys = hal_adapter.raw_physical_device();
        drop(hal_adapter);
        // SAFETY: handles do device/fila do wgpu; os objetos daqui são nossos.
        let (raw, family, q) = unsafe {
            let hd = device
                .as_hal::<wgpu::hal::api::Vulkan>()
                .ok_or("device não é Vulkan")?;
            if !d3d12
                && !hd
                    .enabled_device_extensions()
                    .contains(&ash::khr::win32_keyed_mutex::NAME)
            {
                return Err("device sem VK_KHR_win32_keyed_mutex".into());
            }
            let raw = hd.raw_device().clone();
            let family = hd.queue_family_index();
            drop(hd);
            let q = queue
                .as_hal::<wgpu::hal::api::Vulkan>()
                .ok_or("fila não é Vulkan")?
                .as_raw();
            (raw, family, q)
        };
        let handle_type = if d3d12 {
            vk::ExternalMemoryHandleTypeFlags::D3D12_RESOURCE
        } else {
            vk::ExternalMemoryHandleTypeFlags::D3D11_TEXTURE
        };
        let usage = vk::ImageUsageFlags::TRANSFER_SRC;
        if d3d12 {
            // SAFETY: consultas da instância sobre o device físico do wgpu.
            unsafe { check_d3d12_fence_import(&instance, phys)? };
        }
        // A GPU importa esse formato como textura D3D11/D3D12?
        // (`vkGetPhysicalDeviceImageFormatProperties2` + `VkExternalImageFormatProperties`.)
        let importable = unsafe {
            let mut ext_info =
                vk::PhysicalDeviceExternalImageFormatInfo::default().handle_type(handle_type);
            let info = vk::PhysicalDeviceImageFormatInfo2::default()
                .format(vk_format)
                .ty(vk::ImageType::TYPE_2D)
                .tiling(vk::ImageTiling::OPTIMAL)
                .usage(usage)
                .push_next(&mut ext_info);
            let mut ext_props = vk::ExternalImageFormatProperties::default();
            let mut props = vk::ImageFormatProperties2::default().push_next(&mut ext_props);
            instance
                .get_physical_device_image_format_properties2(phys, &info, &mut props)
                .is_ok()
                && ext_props
                    .external_memory_properties
                    .external_memory_features
                    .contains(vk::ExternalMemoryFeatureFlags::IMPORTABLE)
        };
        if !importable {
            return Err(format!(
                "a GPU não importa {vk_format:?} como textura {api}"
            ));
        }
        let win32 = ash::khr::external_memory_win32::Device::new(&instance, &raw);
        let mut me = Self {
            device: raw.clone(),
            queue: q,
            pool: vk::CommandPool::null(),
            cmds: Vec::new(),
            images: Vec::new(),
            fences: Vec::new(),
        };
        for (i, &h_child) in handles.iter().enumerate() {
            let handle = duplicate_from(pid, h_child)?;
            let imported =
                Self::import_one(&raw, &win32, handle, handle_type, vk_format, w, h, usage);
            // SAFETY: duplicado daqui; o import não fica com ele.
            unsafe { CloseHandle(handle) };
            let pair = imported.map_err(|e| format!("textura {i}: {e}"))?;
            me.images.push(pair);
        }
        if d3d12 {
            let sem_win32 = ash::khr::external_semaphore_win32::Device::new(&instance, &raw);
            for (i, (&r, &f)) in fences.0.iter().zip(fences.1).enumerate() {
                // Cada semáforo entra em `me.fences` assim que nasce, para o
                // `Drop` soltar os já criados se o seguinte falhar.
                let ready = import_d3d12_fence(&raw, &sem_win32, pid, r)
                    .map_err(|e| format!("fence ready {i}: {e}"))?;
                me.fences.push(SlotFences {
                    ready,
                    free: vk::Semaphore::null(),
                    uses: std::sync::atomic::AtomicU64::new(0),
                });
                let free = import_d3d12_fence(&raw, &sem_win32, pid, f)
                    .map_err(|e| format!("fence free {i}: {e}"))?;
                if let Some(last) = me.fences.last_mut() {
                    last.free = free;
                }
            }
        }
        // SAFETY: device do wgpu; pool e buffers nossos, destruídos no Drop.
        unsafe {
            me.pool = raw
                .create_command_pool(
                    &vk::CommandPoolCreateInfo::default().queue_family_index(family),
                    None,
                )
                .map_err(|e| format!("vkCreateCommandPool: {e}"))?;
            me.cmds = raw
                .allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default()
                        .command_pool(me.pool)
                        .level(vk::CommandBufferLevel::PRIMARY)
                        .command_buffer_count(targets.len() as u32),
                )
                .map_err(|e| format!("vkAllocateCommandBuffers: {e}"))?;
            let sub = vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .level_count(1)
                .layer_count(1);
            let layers = vk::ImageSubresourceLayers::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .layer_count(1);
            let corner = [
                vk::Offset3D::default(),
                vk::Offset3D {
                    x: w as i32,
                    y: h as i32,
                    z: 1,
                },
            ];
            for ((&cmd, &(src, _)), &dst) in me.cmds.iter().zip(&me.images).zip(targets) {
                raw.begin_command_buffer(
                    cmd,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::SIMULTANEOUS_USE),
                )
                .map_err(|e| format!("vkBeginCommandBuffer: {e}"))?;
                // Acquire da textura do D3D11/D3D12; o destino sai da amostragem
                // do quadro anterior (o conteúdo velho é todo sobrescrito).
                raw.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::ALL_COMMANDS,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[
                        vk::ImageMemoryBarrier::default()
                            .src_access_mask(vk::AccessFlags::empty())
                            .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
                            .old_layout(vk::ImageLayout::GENERAL)
                            .new_layout(vk::ImageLayout::GENERAL)
                            .src_queue_family_index(vk::QUEUE_FAMILY_EXTERNAL)
                            .dst_queue_family_index(family)
                            .image(src)
                            .subresource_range(sub),
                        vk::ImageMemoryBarrier::default()
                            .src_access_mask(vk::AccessFlags::empty())
                            .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                            .old_layout(vk::ImageLayout::UNDEFINED)
                            .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                            .image(dst)
                            .subresource_range(sub),
                    ],
                );
                raw.cmd_blit_image(
                    cmd,
                    src,
                    vk::ImageLayout::GENERAL,
                    dst,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[vk::ImageBlit::default()
                        .src_subresource(layers)
                        .src_offsets(corner)
                        .dst_subresource(layers)
                        .dst_offsets(corner)],
                    vk::Filter::NEAREST,
                );
                // Release de volta ao D3D11/D3D12; o destino fica como o wgpu espera
                // (`SHADER_READ_ONLY_OPTIMAL` = `TextureUses::RESOURCE`).
                raw.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::ALL_COMMANDS,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[
                        vk::ImageMemoryBarrier::default()
                            .src_access_mask(vk::AccessFlags::empty())
                            .dst_access_mask(vk::AccessFlags::empty())
                            .old_layout(vk::ImageLayout::GENERAL)
                            .new_layout(vk::ImageLayout::GENERAL)
                            .src_queue_family_index(family)
                            .dst_queue_family_index(vk::QUEUE_FAMILY_EXTERNAL)
                            .image(src)
                            .subresource_range(sub),
                        vk::ImageMemoryBarrier::default()
                            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                            .dst_access_mask(vk::AccessFlags::SHADER_READ)
                            .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                            .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                            .image(dst)
                            .subresource_range(sub),
                    ],
                );
                raw.end_command_buffer(cmd)
                    .map_err(|e| format!("vkEndCommandBuffer: {e}"))?;
            }
        }
        Ok(me)
    }

    #[allow(clippy::too_many_arguments)]
    fn import_one(
        raw: &ash::Device,
        win32: &ash::khr::external_memory_win32::Device,
        handle: HANDLE,
        handle_type: vk::ExternalMemoryHandleTypeFlags,
        format: vk::Format,
        w: u32,
        h: u32,
        usage: vk::ImageUsageFlags,
    ) -> Result<(vk::Image, vk::DeviceMemory), String> {
        // SAFETY: device válido; tudo o que é criado aqui é destruído no erro
        // ou passa a ser do chamador.
        unsafe {
            let mut ext_img =
                vk::ExternalMemoryImageCreateInfo::default().handle_types(handle_type);
            let img_info = vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_2D)
                .format(format)
                .extent(vk::Extent3D {
                    width: w,
                    height: h,
                    depth: 1,
                })
                .mip_levels(1)
                .array_layers(1)
                .samples(vk::SampleCountFlags::TYPE_1)
                .tiling(vk::ImageTiling::OPTIMAL)
                .usage(usage)
                .sharing_mode(vk::SharingMode::EXCLUSIVE)
                .initial_layout(vk::ImageLayout::UNDEFINED)
                .push_next(&mut ext_img);
            let image = raw
                .create_image(&img_info, None)
                .map_err(|e| format!("vkCreateImage: {e}"))?;
            let req = raw.get_image_memory_requirements(image);
            let mut props = vk::MemoryWin32HandlePropertiesKHR::default();
            if let Err(e) = win32.get_memory_win32_handle_properties(
                handle_type,
                handle as vk::HANDLE,
                &mut props,
            ) {
                raw.destroy_image(image, None);
                return Err(format!("vkGetMemoryWin32HandlePropertiesKHR: {e}"));
            }
            let bits = req.memory_type_bits & props.memory_type_bits;
            if bits == 0 {
                raw.destroy_image(image, None);
                return Err("nenhum tipo de memória serve para o handle".into());
            }
            let type_index = bits.trailing_zeros();
            let mut import = vk::ImportMemoryWin32HandleInfoKHR::default()
                .handle_type(handle_type)
                .handle(handle as vk::HANDLE);
            let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
            let alloc = vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(type_index)
                .push_next(&mut import)
                .push_next(&mut dedicated);
            let memory = match raw.allocate_memory(&alloc, None) {
                Ok(m) => m,
                Err(e) => {
                    raw.destroy_image(image, None);
                    return Err(format!("vkAllocateMemory (import Direct3D): {e}"));
                }
            };
            if let Err(e) = raw.bind_image_memory(image, memory, 0) {
                raw.destroy_image(image, None);
                raw.free_memory(memory, None);
                return Err(format!("vkBindImageMemory: {e}"));
            }
            Ok((image, memory))
        }
    }

    /// Copia o slot para a textura do anel, num lote próprio na fila do
    /// wgpu (como o `AcquireCmds::submit`), dentro do keyed mutex (D3D11)
    /// ou entre as fences do slot (D3D12).
    pub(super) fn submit(&self, slot: usize) -> bool {
        let (Some(&cmd), Some(&(_, memory))) = (self.cmds.get(slot), self.images.get(slot)) else {
            return false;
        };
        if let Some(f) = self.fences.get(slot) {
            return self.submit_d3d12(slot, cmd, f);
        }
        let syncs = [memory];
        let acquire_keys = [1u64];
        let release_keys = [0u64];
        let timeouts = [KEYED_MUTEX_TIMEOUT_MS];
        let mut keyed = vk::Win32KeyedMutexAcquireReleaseInfoKHR::default()
            .acquire_syncs(&syncs)
            .acquire_keys(&acquire_keys)
            .acquire_timeouts(&timeouts)
            .release_syncs(&syncs)
            .release_keys(&release_keys);
        let cmds = [cmd];
        let submit = vk::SubmitInfo::default()
            .command_buffers(&cmds)
            .push_next(&mut keyed);
        // SAFETY: fila do wgpu, sem submit concorrente nesta thread.
        match unsafe {
            self.device
                .queue_submit(self.queue, &[submit], vk::Fence::null())
        } {
            Ok(()) => true,
            Err(e) => {
                log::warn!("D3D11 → app: cópia do slot {slot}: {e}");
                false
            }
        }
    }
}

impl D3d11Import {
    /// Direct3D 12: espera `ready ≥ n` (na CPU, com prazo, e no lote), copia
    /// e sinaliza `free = n`.
    fn submit_d3d12(&self, slot: usize, cmd: vk::CommandBuffer, f: &SlotFences) -> bool {
        use std::sync::atomic::Ordering;
        let n = f.uses.load(Ordering::Relaxed) + 1;
        f.uses.store(n, Ordering::Relaxed);
        let sems = [f.ready];
        let values = [n];
        // SAFETY: semáforos timeline deste device, vivos enquanto a struct.
        let ready = unsafe {
            self.device.wait_semaphores(
                &vk::SemaphoreWaitInfo::default()
                    .semaphores(&sems)
                    .values(&values),
                READY_TIMEOUT_NS,
            )
        };
        if let Err(e) = ready {
            log::warn!("D3D12 → app: slot {slot} sem a fence ready {n} ({e}) — quadro sem cópia");
            // SAFETY: `free` está em `n - 1` (só este lado sinaliza, em ordem).
            if let Err(e) = unsafe {
                self.device.signal_semaphore(
                    &vk::SemaphoreSignalInfo::default()
                        .semaphore(f.free)
                        .value(n),
                )
            } {
                log::warn!("D3D12 → app: sinal free do slot {slot}: {e}");
            }
            return true;
        }
        let waits = [f.ready];
        let stages = [vk::PipelineStageFlags::TRANSFER];
        let signals = [f.free];
        let mut timeline = vk::TimelineSemaphoreSubmitInfo::default()
            .wait_semaphore_values(&values)
            .signal_semaphore_values(&values);
        let cmds = [cmd];
        let submit = vk::SubmitInfo::default()
            .wait_semaphores(&waits)
            .wait_dst_stage_mask(&stages)
            .command_buffers(&cmds)
            .signal_semaphores(&signals)
            .push_next(&mut timeline);
        // SAFETY: fila do wgpu, sem submit concorrente nesta thread.
        match unsafe {
            self.device
                .queue_submit(self.queue, &[submit], vk::Fence::null())
        } {
            Ok(()) => true,
            Err(e) => {
                log::warn!("D3D12 → app: cópia do slot {slot}: {e}");
                false
            }
        }
    }
}

/// O device físico importa uma fence D3D12 num semáforo timeline? Pede
/// Vulkan 1.2 (`vkWaitSemaphores`/`vkSignalSemaphore` no device do wgpu, que
/// liga `timelineSemaphore` quando a GPU tem) e o bit IMPORTABLE em
/// `vkGetPhysicalDeviceExternalSemaphoreProperties` com
/// `VkSemaphoreTypeCreateInfo` TIMELINE no `pNext`
/// (`VkPhysicalDeviceExternalSemaphoreInfo`).
///
/// # Safety
/// `phys` da `instance`.
unsafe fn check_d3d12_fence_import(
    instance: &ash::Instance,
    phys: vk::PhysicalDevice,
) -> Result<(), String> {
    let props = instance.get_physical_device_properties(phys);
    if props.api_version < vk::API_VERSION_1_2 {
        return Err("GPU sem Vulkan 1.2 (semáforo timeline)".into());
    }
    let mut v12 = vk::PhysicalDeviceVulkan12Features::default();
    let mut feats = vk::PhysicalDeviceFeatures2::default().push_next(&mut v12);
    instance.get_physical_device_features2(phys, &mut feats);
    if v12.timeline_semaphore != vk::TRUE {
        return Err("GPU sem semáforo timeline".into());
    }
    let mut ty = vk::SemaphoreTypeCreateInfo::default().semaphore_type(vk::SemaphoreType::TIMELINE);
    let info = vk::PhysicalDeviceExternalSemaphoreInfo::default()
        .handle_type(vk::ExternalSemaphoreHandleTypeFlags::D3D12_FENCE)
        .push_next(&mut ty);
    let mut out = vk::ExternalSemaphoreProperties::default();
    instance.get_physical_device_external_semaphore_properties(phys, &info, &mut out);
    if !out
        .external_semaphore_features
        .contains(vk::ExternalSemaphoreFeatureFlags::IMPORTABLE)
    {
        return Err("a GPU não importa fence D3D12 em semáforo timeline".into());
    }
    Ok(())
}

/// Semáforo timeline com o payload da fence D3D12 `handle` (do processo
/// `pid`), import permanente. O handle duplicado aqui é fechado: o import
/// "does not transfer ownership" de um handle NT ("the application must
/// release ownership using the CloseHandle system call",
/// `vkImportSemaphoreWin32HandleKHR`).
fn import_d3d12_fence(
    raw: &ash::Device,
    win32: &ash::khr::external_semaphore_win32::Device,
    pid: u32,
    handle: u64,
) -> Result<vk::Semaphore, String> {
    let dup = duplicate_from(pid, handle)?;
    // SAFETY: device do wgpu; o semáforo é do chamador (ou destruído no erro).
    let out = unsafe {
        let mut ty = vk::SemaphoreTypeCreateInfo::default()
            .semaphore_type(vk::SemaphoreType::TIMELINE)
            .initial_value(0);
        match raw.create_semaphore(&vk::SemaphoreCreateInfo::default().push_next(&mut ty), None) {
            Err(e) => Err(format!("vkCreateSemaphore: {e}")),
            Ok(sem) => {
                let info = vk::ImportSemaphoreWin32HandleInfoKHR::default()
                    .semaphore(sem)
                    .handle_type(vk::ExternalSemaphoreHandleTypeFlags::D3D12_FENCE)
                    .handle(dup as vk::HANDLE);
                match win32.import_semaphore_win32_handle(&info) {
                    Ok(()) => Ok(sem),
                    Err(e) => {
                        raw.destroy_semaphore(sem, None);
                        Err(format!("vkImportSemaphoreWin32HandleKHR: {e}"))
                    }
                }
            }
        }
    };
    // SAFETY: duplicado daqui; o import não fica com ele.
    unsafe { CloseHandle(dup) };
    out
}

impl Drop for D3d11Import {
    fn drop(&mut self) {
        // SAFETY: espera a fila (os lotes daqui terminam) antes de soltar.
        unsafe {
            let _ = self.device.queue_wait_idle(self.queue);
            for f in &self.fences {
                for s in [f.ready, f.free] {
                    if s != vk::Semaphore::null() {
                        self.device.destroy_semaphore(s, None);
                    }
                }
            }
            if self.pool != vk::CommandPool::null() {
                self.device.destroy_command_pool(self.pool, None);
            }
            for &(image, memory) in &self.images {
                self.device.destroy_image(image, None);
                self.device.free_memory(memory, None);
            }
        }
    }
}
