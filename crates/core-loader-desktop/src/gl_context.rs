//! Contexto OpenGL offscreen pra cores libretro que pedem HW render
//! (`RETRO_ENVIRONMENT_SET_HW_RENDER`, context type GL/GLES).
//!
//! O core renderiza num FBO nosso; a camada global devolve o id desse FBO em
//! `get_current_framebuffer` e resolve símbolos GL em `get_proc_address`. O
//! frame renderizado sai por um de dois caminhos:
//!   - **interop zero-cópia** (slice 2): o color attachment é uma textura GL
//!     respaldada por memória Vulkan importada — o wgpu samplia direto.
//!   - **fallback `read_pixels`**: roundtrip de CPU pra um buffer RGBA8, que
//!     entra no pipeline como `SoftwareRawBuffer`.
//!
//! Afinidade de thread: tudo aqui roda na thread do core (`reemu-core-loop`) —
//! `create`, `make_current` e `read_pixels` sempre nela. Nunca compartilhado.

use glow::HasContext as _;
#[cfg(unix)]
use khronos_egl as egl;
#[cfg(unix)]
use std::os::fd::{FromRawFd as _, OwnedFd};
use std::os::raw::{c_char, c_void};
#[cfg(unix)]
use std::sync::OnceLock;

#[cfg(unix)]
use crate::dmabuf::{DmabufAllocator, DmabufPlane, SharedBuffer};
use crate::sys;

/// `EGL_PLATFORM_SURFACELESS_MESA` — display headless sem servidor (CI, Mesa).
#[cfg(unix)]
const PLATFORM_SURFACELESS_MESA: egl::Enum = 0x31DD;

// --- EGL_EXT_image_dma_buf_import(_modifiers) ---
// Interop zero-cópia GL↔Vulkan via dma_buf: conceito Linux/DRM-only (o
// `dmabuf.rs` que aloca os buffers GBM já é `#[cfg(unix)]` em lib.rs). Sem
// equivalente Windows — lá o caminho GL sempre cai no readback via
// `glReadPixels` (ver `try_enable_interop`/`bind_write_slot`/
// `finish_write_slot` abaixo).
#[cfg(unix)]
const EGL_LINUX_DMA_BUF_EXT: egl::Enum = 0x3270;
#[cfg(unix)]
const EGL_LINUX_DRM_FOURCC_EXT: egl::Attrib = 0x3271;
#[cfg(unix)]
const EGL_DMA_BUF_PLANE0_FD_EXT: egl::Attrib = 0x3272;
#[cfg(unix)]
const EGL_DMA_BUF_PLANE0_OFFSET_EXT: egl::Attrib = 0x3273;
#[cfg(unix)]
const EGL_DMA_BUF_PLANE0_PITCH_EXT: egl::Attrib = 0x3274;
#[cfg(unix)]
const EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT: egl::Attrib = 0x3443;
#[cfg(unix)]
const EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT: egl::Attrib = 0x3444;
#[cfg(unix)]
const EGL_WIDTH: egl::Attrib = 0x3057;
#[cfg(unix)]
const EGL_HEIGHT: egl::Attrib = 0x3056;
#[cfg(unix)]
const DRM_FORMAT_MOD_INVALID: u64 = (1 << 56) - 1;
/// Quantos alvos no ring (core escreve N, wgpu lê N-1 no mesmo frame).
#[cfg(unix)]
const RING: usize = 2;

#[cfg(unix)]
type EglInstance = egl::DynamicInstance<egl::EGL1_5>;
#[cfg(unix)]
static EGL: OnceLock<EglInstance> = OnceLock::new();

/// Instância EGL do processo (carrega `libEGL` em runtime na 1ª chamada).
#[cfg(unix)]
fn egl() -> Result<&'static EglInstance, String> {
    if let Some(e) = EGL.get() {
        return Ok(e);
    }
    let inst = unsafe { EglInstance::load_required() }
        .map_err(|e| format!("carregar libEGL (cores GL ficam indisponíveis): {e}"))?;
    let _ = EGL.set(inst);
    EGL.get().ok_or_else(|| "EGL OnceLock".into())
}

/// Config pedida pelo core (subconjunto de `retro_hw_render_callback`).
#[derive(Clone, Copy)]
pub struct GlConfig {
    /// `RETRO_HW_CONTEXT_*`.
    pub context_type: std::os::raw::c_uint,
    pub version_major: u32,
    pub version_minor: u32,
    pub depth: bool,
    pub stencil: bool,
    /// Core renderiza com origem bottom-left (GL nativo) → `read_pixels` flipa.
    /// `false` = core já entrega top-left, sem flip.
    pub bottom_left_origin: bool,
}

/// Como o produtor GL espera o render terminar antes de entregar o `dma_buf`
/// pro consumidor (wgpu/Vulkan). `REEMU_GL_SYNC`:
/// - `native` (default) — fence nativa `EGL_ANDROID_native_fence_sync`: cria o
///   sync no fim do frame, `glFlush` (o fd nasce no flush, pela spec) e manda o
///   fd de `sync_file` junto do frame. O CONSUMIDOR espera na GPU (semáforo
///   Vulkan importado com `VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_SYNC_FD_BIT`) —
///   a thread do core não para. Sem a extensão, cai no `finish`.
/// - `finish` — `glFinish`: stall de pipeline inteiro, sempre seguro.
/// - `fence` — `glFlush` + `glClientWaitSync` num fence do fim do frame: espera
///   só até o render do core, spec-correto (`GL_ARB_sync`).
/// - `flush` — só `glFlush`, confia no sync implícito do `dma_buf` (kernel
///   fencing na reservation object). Mais rápido; pode tearar em driver que
///   não faz implicit sync.
#[derive(Clone, Copy, PartialEq)]
enum SyncMode {
    Native,
    Finish,
    Fence,
    Flush,
}

fn sync_mode() -> SyncMode {
    match std::env::var("REEMU_GL_SYNC").ok().as_deref() {
        Some("finish") => SyncMode::Finish,
        Some("fence") => SyncMode::Fence,
        Some("flush") => SyncMode::Flush,
        _ => SyncMode::Native,
    }
}

// --- EGL_KHR_fence_sync + EGL_ANDROID_native_fence_sync (registro Khronos,
// EGL/extensions/ANDROID/EGL_ANDROID_native_fence_sync.txt) ---
#[cfg(unix)]
const EGL_SYNC_NATIVE_FENCE_ANDROID: u32 = 0x3144;
#[cfg(unix)]
const EGL_SYNC_NATIVE_FENCE_FD_ANDROID: i32 = 0x3145;
#[cfg(unix)]
const EGL_NO_NATIVE_FENCE_FD_ANDROID: i32 = -1;
#[cfg(unix)]
const EGL_NONE_I: i32 = 0x3038;

/// `eglCreateSyncKHR` / `eglDestroySyncKHR` / `eglDupNativeFenceFDANDROID`
/// (funções de extensão — via `eglGetProcAddress`).
#[cfg(unix)]
struct NativeFence {
    create: unsafe extern "system" fn(*mut c_void, u32, *const i32) -> *mut c_void,
    destroy: unsafe extern "system" fn(*mut c_void, *mut c_void) -> u32,
    dup_fd: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32,
}

#[cfg(unix)]
impl NativeFence {
    fn load(egl: &EglInstance, display: egl::Display) -> Result<Self, String> {
        let exts = egl
            .query_string(Some(display), egl::EXTENSIONS)
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        for ext in ["EGL_KHR_fence_sync", "EGL_ANDROID_native_fence_sync"] {
            if !exts.split(' ').any(|e| e == ext) {
                return Err(format!("sem {ext}"));
            }
        }
        let f = |name: &str| egl.get_proc_address(name).ok_or(format!("sem {name}"));
        // SAFETY: assinaturas da spec (EGLDisplay/EGLSyncKHR são ponteiros
        // opacos; EGLenum = u32; EGLint = i32; EGLBoolean = u32).
        type Create = unsafe extern "system" fn(*mut c_void, u32, *const i32) -> *mut c_void;
        type Destroy = unsafe extern "system" fn(*mut c_void, *mut c_void) -> u32;
        type DupFd = unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32;
        type Proc = extern "system" fn();
        unsafe {
            Ok(Self {
                create: std::mem::transmute::<Proc, Create>(f("eglCreateSyncKHR")?),
                destroy: std::mem::transmute::<Proc, Destroy>(f("eglDestroySyncKHR")?),
                dup_fd: std::mem::transmute::<Proc, DupFd>(f("eglDupNativeFenceFDANDROID")?),
            })
        }
    }

    /// Fence do fim dos comandos já emitidos, como fd de `sync_file`. Pela
    /// spec: o sync criado com `FD = EGL_NO_NATIVE_FENCE_FD_ANDROID` insere
    /// um fence no stream do contexto atual; o fd nativo nasce no próximo
    /// `Flush()`; `eglDupNativeFenceFDANDROID` devolve uma cópia (nossa) e
    /// `eglDestroySyncKHR` fecha a do EGL. `None` = falhou (use `glFinish`).
    ///
    /// # Safety
    /// O contexto GL do `display` tem que estar atual nesta thread.
    unsafe fn signal_fd(&self, gl: &glow::Context, display: egl::Display) -> Option<OwnedFd> {
        let dpy = display.as_ptr();
        let attrs = [
            EGL_SYNC_NATIVE_FENCE_FD_ANDROID,
            EGL_NO_NATIVE_FENCE_FD_ANDROID,
            EGL_NONE_I,
        ];
        let sync = (self.create)(dpy, EGL_SYNC_NATIVE_FENCE_ANDROID, attrs.as_ptr());
        if sync.is_null() {
            return None;
        }
        gl.flush();
        let fd = (self.dup_fd)(dpy, sync);
        (self.destroy)(dpy, sync);
        (fd >= 0).then(|| OwnedFd::from_raw_fd(fd))
    }
}

pub struct GlContext {
    /// Contexto da plataforma: EGL no Linux, WGL no Windows.
    plat: PlatCtx,
    gl: glow::Context,
    fbo: glow::Framebuffer,
    color: glow::Texture,
    depth_rbo: Option<glow::Renderbuffer>,
    max_w: u32,
    max_h: u32,
    /// `read_pixels` inverte as linhas (core bottom-left → canvas top-left).
    flip: bool,
    /// Inverter na GPU com `glBlitFramebuffer` (GL ≥ 3.0 / GLES ≥ 3.0) em
    /// vez de linha por linha na CPU (tarefa A2 do TASKS). `false` se o
    /// contexto não tem a função ou o FBO de destino falhou.
    blit_flip: bool,
    /// FBO de destino da inversão, no tamanho do último quadro lido.
    flip_target: Option<FlipTarget>,
    /// Readback assíncrono por PBO (tarefa A1 do TASKS): GL/GLES ≥ 3.0 e
    /// sem `REEMU_GL_PBO=0`. Cai pra `false` se um mapeamento falhar.
    pbo_ok: bool,
    pbo: Option<PboRing>,
    /// Ring de alvos `dma_buf` compartilhados com o wgpu. `None` = readback CPU.
    /// Linux/DRM-only — no Windows o caminho GL sempre usa o readback
    /// (`try_enable_interop`/`interop_active`/`bind_write_slot`/
    /// `finish_write_slot` têm um braço `#[cfg(windows)]` que nunca ativa isso).
    #[cfg(unix)]
    interop: Option<InteropRing>,
    // Só lido em `finish_write_slot` (caminho de interop, Unix).
    #[cfg_attr(windows, allow(dead_code))]
    sync: SyncMode,
    /// Funções da fence nativa, carregadas junto com o interop quando o
    /// modo é `Native` e o display tem as extensões.
    #[cfg(unix)]
    native_fence: Option<NativeFence>,
    /// Anel do interop GL → Vulkan (B3, Windows): texturas GL sobre a memória
    /// das imagens Vulkan do pai. O core desenha nelas; o quadro ainda sai
    /// pelo readback até o B5.
    #[cfg(windows)]
    win_interop: Option<WinInteropRing>,
}

/// Anel do interop GL → Vulkan recebido do pai (B2/B3, Windows): os handles
/// NT já valem neste processo. Quem tem a oferta é dono dos handles — o
/// `Drop` fecha: "Importing a Windows handle does not transfer ownership of
/// the handle to the GL implementation. For handle types defined as NT
/// handles, the application must release the handle using an appropriate
/// system call when it is no longer needed" (EXT_external_objects_win32).
pub struct InteropOffer {
    pub width: u32,
    pub height: u32,
    /// Alocação dedicada no Vulkan → `DEDICATED_MEMORY_OBJECT_EXT` no import.
    pub dedicated: bool,
    /// `VkImageCreateFlags`/`VkImageUsageFlags` das imagens do app (C3b: o
    /// filho Vulkan recria a imagem igual pra importar a memória).
    pub image_flags: u32,
    pub image_usage: u32,
    pub images: Vec<OfferedImage>,
}

/// Uma imagem do anel oferecido: handles NT da memória e dos dois semáforos
/// (B4) — ver `ToChild::InteropImages` no core-ipc.
#[derive(Debug, Clone, Copy)]
pub struct OfferedImage {
    pub memory: u64,
    /// Tamanho da alocação (o `size` do `glImportMemoryWin32HandleEXT`).
    pub alloc_size: u64,
    /// O GL sinaliza ao terminar de desenhar nesta imagem.
    pub done_sem: u64,
    /// O app sinaliza ao terminar de ler; o GL espera antes de redesenhar.
    pub free_sem: u64,
    /// `memoryTypeIndex` da alocação no app (import Vulkan, C3b).
    pub memory_type: u32,
}

impl Drop for InteropOffer {
    fn drop(&mut self) {
        #[cfg(windows)]
        for img in &self.images {
            for h in [img.memory, img.done_sem, img.free_sem] {
                // SAFETY: handle duplicado pelo pai pra este processo, ainda
                // aberto (só esta oferta o fecha).
                unsafe { windows_sys::Win32::Foundation::CloseHandle(h as _) };
            }
        }
    }
}

/// Texturas e semáforos GL importados de um `InteropOffer`. A oferta fica
/// junto: os handles só fecham quando o anel some (depois dos objetos GL —
/// ver `GlContext::free_win_interop`).
#[cfg(windows)]
struct WinInteropRing {
    offer: InteropOffer,
    slots: Vec<WinSlot>,
    /// Próximo slot a receber o desenho do core.
    write: usize,
    /// Slot ligado no FBO agora (entre `bind_write_slot` e `hand_over_slot`).
    current: Option<usize>,
}

#[cfg(windows)]
struct WinSlot {
    memory: u32,
    tex: glow::Texture,
    /// Semáforos GL (`glGenSemaphoresEXT`); 0 = não criado.
    done: u32,
    free: u32,
    /// Entregue ao app (`done` sinalizado) e ainda não devolvido: não é
    /// escolhido pra desenhar até o app avisar (`interop_slot_freed`).
    lent: bool,
    /// Devolvido pelo app: o `free` já foi submetido no Vulkan e o GL espera
    /// por ele antes do próximo desenho. Esperar sem sinal enviado é
    /// indefinido ("Calling WaitSemaphoreEXT on a semaphore that has not had
    /// a signal flushed or submitted ... results in undefined behavior",
    /// EXT_external_objects) — por isso só depois do aviso.
    needs_wait: bool,
}

/// Um alvo compartilhado: BO do GBM + `EGLImage` + textura GL respaldada por ele.
#[cfg(unix)]
struct InteropSlot {
    buffer: SharedBuffer,
    image: egl::Image,
    tex: glow::Texture,
    /// O plano (fd) já foi entregue pro importador wgpu?
    handed: bool,
}

#[cfg(unix)]
struct InteropRing {
    _alloc: DmabufAllocator,
    slots: Vec<InteropSlot>,
    write: usize,
}

/// Destino da inversão na GPU: renderbuffer RGBA8 num FBO próprio. Tem que
/// ser outro FBO: "If the source and destination buffers are identical, and
/// the source and destination rectangles overlap, the result of the blit
/// operation is undefined" (EXT_framebuffer_blit, registry.khronos.org).
struct FlipTarget {
    fbo: glow::Framebuffer,
    rbo: glow::Renderbuffer,
    w: u32,
    h: u32,
}

/// Dois PBOs em revezamento: o quadro N é lido pra um enquanto o outro, com
/// o quadro N-1 já pronto, é mapeado e copiado.
struct PboRing {
    bufs: [glow::Buffer; 2],
    /// Bytes alocados em cada um.
    cap: [usize; 2],
    /// `(w, h, invertido na GPU)` do quadro pendente em cada um.
    pending: [Option<(u32, u32, bool)>; 2],
    /// O próximo a receber `glReadPixels`.
    cur: usize,
}

// SAFETY: criado e usado exclusivamente na thread do core. O `glow::Context` e
// os handles EGL nunca são tocados de outra thread (o `core_loop` guarda o
// `DesktopCore` numa var local da thread e o dropa na mesma thread).
unsafe impl Send for GlContext {}

impl GlContext {
    pub fn create(cfg: &GlConfig, max_w: u32, max_h: u32) -> Result<Self, String> {
        let (max_w, max_h) = (max_w.max(1), max_h.max(1));
        let (plat, mut gl) = create_platform(cfg)?;

        // B1: o interop GL → Vulkan daria nesta máquina? Só registra — o
        // quadro continua pelo readback até B2–B5.
        #[cfg(windows)]
        {
            let gl_caps = unsafe { wgl::interop_caps(&gl) };
            let vk = VK_INTEROP.lock().unwrap_or_else(|p| p.into_inner()).clone();
            match domain::gpu_interop::interop_compatible(&gl_caps, vk.as_ref()) {
                Ok(()) => {
                    log::info!(
                        "interop GL→Vulkan: possível nesta GPU (mesmo deviceUUID/driverUUID, \
                         extensões Win32 dos dois lados)"
                    );
                    // B2/B5: o filho pede o anel ao pai (padrão;
                    // `REEMU_GL_INTEROP=0` fica no readback).
                    if crate::gl_interop_wanted() {
                        *INTEROP_REQUEST.lock().unwrap_or_else(|p| p.into_inner()) =
                            Some((max_w, max_h, false));
                    }
                }
                Err(why) => log::info!("interop GL→Vulkan: não ({why}) — segue no readback"),
            }
        }

        if std::env::var_os("REEMU_GL_DEBUG").is_some() {
            unsafe { enable_gl_debug(&mut gl) };
        }

        let (fbo, color, depth_rbo) =
            unsafe { build_fbo(&gl, max_w, max_h, cfg.depth || cfg.stencil)? };
        // `glBlitFramebuffer`: "OpenGL 3.0" na tabela de versões da refpage
        // (registry.khronos.org/OpenGL-Refpages/gl4); no GLES, desde o 3.0.
        let blit_flip = gl.version().major >= 3;
        // PBO + `glMapBufferRange`: OpenGL 3.0 na tabela de versões da
        // refpage do `glMapBufferRange`; no GLES, também desde o 3.0.
        let pbo_ok = gl.version().major >= 3
            && std::env::var("REEMU_GL_PBO").map_or(true, |v| v.trim() != "0");
        if cfg.bottom_left_origin && !blit_flip {
            log::info!("HW render GL: contexto < 3.0, linhas invertidas na CPU");
        }

        let sync = sync_mode();
        if sync != SyncMode::Native {
            log::info!(
                "HW render GL: sync mode {:?}",
                match sync {
                    SyncMode::Fence => "fence (glClientWaitSync)",
                    SyncMode::Flush => "flush (implicit dma_buf sync)",
                    SyncMode::Finish => "finish (glFinish)",
                    SyncMode::Native => unreachable!(),
                }
            );
        }

        Ok(Self {
            plat,
            gl,
            fbo,
            color,
            depth_rbo,
            max_w,
            max_h,
            flip: cfg.bottom_left_origin,
            blit_flip,
            flip_target: None,
            pbo_ok,
            pbo: None,
            #[cfg(unix)]
            interop: None,
            sync,
            #[cfg(unix)]
            native_fence: None,
            #[cfg(windows)]
            win_interop: None,
        })
    }

    /// Id do FBO que o core deve renderizar (`get_current_framebuffer`).
    pub fn fbo(&self) -> u32 {
        self.fbo.0.get()
    }

    pub fn make_current(&self) -> Result<(), String> {
        self.plat.make_current()
    }

    /// Lê `w×h` do FBO como RGBA8 apertado, já flipado pra origem top-left.
    /// Fallback quando o interop não está ativo.
    ///
    /// A inversão é na GPU quando dá (`bind_read_source`, tarefa A2); na
    /// CPU custava ~0,75 ms por quadro em 1920×1440 (medido em 2026-10-02).
    pub fn read_pixels(&mut self, w: u32, h: u32) -> Vec<u8> {
        let (w, h) = (w.min(self.max_w).max(1), h.min(self.max_h).max(1));
        let t0 = std::time::Instant::now();
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let gpu_flip = self.bind_read_source(w, h);
        unsafe {
            self.gl.read_pixels(
                0,
                0,
                w as i32,
                h as i32,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut buf)),
            );
            if gpu_flip {
                // Devolve o FBO do core nos dois alvos.
                self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
            }
        }
        let t1 = std::time::Instant::now();
        if self.flip && !gpu_flip {
            flip_rows_in_place(&mut buf, w, h);
        }
        readback_stats::record_read(t1 - t0, t1.elapsed(), u64::from(w) * u64::from(h) * 4);
        buf
    }

    /// Readback assíncrono (tarefa A1 do TASKS). O `glReadPixels` do quadro
    /// atual vai pra um PBO: "If a non-zero named buffer object is bound to
    /// the GL_PIXEL_PACK_BUFFER target ... data is treated as a byte offset
    /// into the buffer object's data store" (refpage `glReadPixels`), sem a
    /// CPU esperar a GPU. O que sai é o quadro ANTERIOR, do outro PBO: o
    /// `glMapBufferRange` só devolve o ponteiro "once all pending operations
    /// on the buffer object have completed" (refpage), o que já sincroniza
    /// sem `glFinish`. Custa 1 quadro de latência; o `glFinish` e a leitura
    /// síncrona custavam ~3,5–7 ms por quadro em 1920×1440 (medido em
    /// 2026-10-02).
    ///
    /// `Err(())` = PBO indisponível, use `finish` + `read_pixels`.
    /// `Ok(None)` = 1º quadro, ainda não há anterior pra entregar.
    /// `Ok(Some((rgba, w, h)))` = o quadro anterior, origem no topo.
    #[allow(clippy::result_unit_err)]
    pub fn read_pixels_async(&mut self, w: u32, h: u32) -> Result<Option<(Vec<u8>, u32, u32)>, ()> {
        if !self.pbo_ok {
            return Err(());
        }
        let (w, h) = (w.min(self.max_w).max(1), h.min(self.max_h).max(1));
        if self.pbo.is_none() {
            let made = unsafe {
                self.gl
                    .create_buffer()
                    .and_then(|a| self.gl.create_buffer().map(|b| [a, b]))
            };
            match made {
                Ok(bufs) => {
                    self.pbo = Some(PboRing {
                        bufs,
                        cap: [0, 0],
                        pending: [None, None],
                        cur: 0,
                    })
                }
                Err(e) => {
                    log::warn!("HW render GL: PBO indisponível ({e}) — readback síncrono");
                    self.pbo_ok = false;
                    return Err(());
                }
            }
        }
        let t0 = std::time::Instant::now();
        let gpu_flip = self.bind_read_source(w, h);
        let gl = &self.gl;
        let ring = self.pbo.as_mut().expect("PBO criado acima");
        let slot = ring.cur;
        let need = (w * h * 4) as usize;
        let mut out = None;
        let mut failed = false;
        unsafe {
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(ring.bufs[slot]));
            if ring.cap[slot] < need {
                gl.buffer_data_size(glow::PIXEL_PACK_BUFFER, need as i32, glow::STREAM_READ);
                ring.cap[slot] = need;
            }
            gl.read_pixels(
                0,
                0,
                w as i32,
                h as i32,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::BufferOffset(0),
            );
            ring.pending[slot] = Some((w, h, gpu_flip));
            if gpu_flip {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
            }
            // Manda a leitura pra GPU já; o mapeamento dela é no próximo quadro.
            gl.flush();

            let prev = 1 - slot;
            if let Some((pw, ph, flipped)) = ring.pending[prev].take() {
                let len = (pw * ph * 4) as usize;
                gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(ring.bufs[prev]));
                let ptr =
                    gl.map_buffer_range(glow::PIXEL_PACK_BUFFER, 0, len as i32, glow::MAP_READ_BIT);
                if ptr.is_null() {
                    failed = true;
                } else {
                    let mut data = std::slice::from_raw_parts(ptr, len).to_vec();
                    gl.unmap_buffer(glow::PIXEL_PACK_BUFFER);
                    if self.flip && !flipped {
                        flip_rows_in_place(&mut data, pw, ph);
                    }
                    out = Some((data, pw, ph));
                }
            }
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
            ring.cur = prev;
        }
        if failed {
            log::warn!("HW render GL: glMapBufferRange falhou — readback síncrono daqui em diante");
            self.pbo_ok = false;
            return Err(());
        }
        let bytes = out.as_ref().map_or(0, |(d, _, _)| d.len() as u64);
        readback_stats::record_read(t0.elapsed(), std::time::Duration::ZERO, bytes);
        Ok(out)
    }

    /// Liga o FBO de onde o quadro vai ser lido em `GL_READ_FRAMEBUFFER`.
    /// Com `flip` e blit disponível, inverte antes na GPU (tarefa A2): um
    /// `glBlitFramebuffer` com o destino de cabeça pra baixo, "If either the
    /// source or destination rectangle specifies a negative dimension, the
    /// image is reversed in the corresponding direction"
    /// (EXT_framebuffer_blit), pra um FBO à parte. Devolve se inverteu na
    /// GPU; nesse caso o chamador devolve o FBO do core (`FRAMEBUFFER`)
    /// depois de ler.
    ///
    /// O scissor é estado do contexto e vale para o blit: "The only fragment
    /// operations which affect the blit are the pixel ownership test and the
    /// scissor test" (EXT_framebuffer_blit e ARB_framebuffer_object). Core
    /// que termina o quadro com ele ligado (o Citra 2018 deixa 240x400)
    /// cortaria a cópia, então ele fica desligado só durante o blit e volta
    /// como o core deixou. O `gl2.c` do RetroArch também o desliga depois do
    /// quadro do core. O `glReadPixels` não passa pelo scissor.
    fn bind_read_source(&mut self, w: u32, h: u32) -> bool {
        let gpu_flip = self.flip && self.blit_flip && self.ensure_flip_target(w, h);
        unsafe {
            if gpu_flip {
                let target = self
                    .flip_target
                    .as_ref()
                    .expect("flip_target garantido acima");
                self.gl
                    .bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.fbo));
                self.gl
                    .bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(target.fbo));
                let scissor = self.gl.is_enabled(glow::SCISSOR_TEST);
                if scissor {
                    self.gl.disable(glow::SCISSOR_TEST);
                }
                let (wi, hi) = (w as i32, h as i32);
                self.gl.blit_framebuffer(
                    0,
                    0,
                    wi,
                    hi,
                    0,
                    hi,
                    wi,
                    0,
                    glow::COLOR_BUFFER_BIT,
                    glow::NEAREST,
                );
                if scissor {
                    self.gl.enable(glow::SCISSOR_TEST);
                }
                self.gl
                    .bind_framebuffer(glow::READ_FRAMEBUFFER, Some(target.fbo));
            } else {
                self.gl
                    .bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.fbo));
            }
            self.gl.read_buffer(glow::COLOR_ATTACHMENT0);
            self.gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
        }
        gpu_flip
    }

    /// Garante o FBO de destino da inversão em `w×h`. `false` (e desliga a
    /// inversão na GPU de vez) se não deu pra montar.
    fn ensure_flip_target(&mut self, w: u32, h: u32) -> bool {
        if self
            .flip_target
            .as_ref()
            .is_some_and(|t| (t.w, t.h) == (w, h))
        {
            return true;
        }
        unsafe {
            if let Some(old) = self.flip_target.take() {
                self.gl.delete_framebuffer(old.fbo);
                self.gl.delete_renderbuffer(old.rbo);
            }
            let made = (|| -> Result<FlipTarget, String> {
                let rbo = self.gl.create_renderbuffer()?;
                self.gl.bind_renderbuffer(glow::RENDERBUFFER, Some(rbo));
                self.gl
                    .renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, w as i32, h as i32);
                let fbo = self.gl.create_framebuffer()?;
                self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                self.gl.framebuffer_renderbuffer(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::RENDERBUFFER,
                    Some(rbo),
                );
                let status = self.gl.check_framebuffer_status(glow::FRAMEBUFFER);
                self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
                if status != glow::FRAMEBUFFER_COMPLETE {
                    self.gl.delete_framebuffer(fbo);
                    self.gl.delete_renderbuffer(rbo);
                    return Err(format!("FBO de inversão incompleto: 0x{status:x}"));
                }
                Ok(FlipTarget { fbo, rbo, w, h })
            })();
            match made {
                Ok(t) => {
                    self.flip_target = Some(t);
                    true
                }
                Err(e) => {
                    log::warn!("HW render GL: {e} — linhas invertidas na CPU");
                    self.blit_flip = false;
                    false
                }
            }
        }
    }

    pub fn finish(&self) {
        let t0 = std::time::Instant::now();
        crate::stage::set(crate::stage::Stage::GlSync);
        unsafe { self.gl.finish() };
        crate::stage::set(crate::stage::Stage::RunFrame);
        readback_stats::record_finish(t0.elapsed());
    }

    #[cfg(unix)]
    pub fn interop_active(&self) -> bool {
        self.interop.is_some()
    }

    /// No Windows não existe interop `dma_buf` (GBM/DRM são conceitos Linux) —
    /// o caminho GL sempre usa o readback via `read_pixels`.
    #[cfg(windows)]
    pub fn interop_active(&self) -> bool {
        false
    }

    /// Tenta montar o ring de alvos `dma_buf` (GBM + EGLImage). `false` → segue
    /// no readback de CPU (qualquer falha é best-effort, nunca fatal).
    #[cfg(unix)]
    pub fn try_enable_interop(&mut self) -> bool {
        match self.build_interop() {
            Ok(ring) => {
                if self.sync == SyncMode::Native {
                    match egl().and_then(|e| NativeFence::load(e, self.plat.display)) {
                        Ok(nf) => self.native_fence = Some(nf),
                        Err(e) => log::warn!(
                            "fence nativa EGL indisponível ({e}) — interop espera com glFinish"
                        ),
                    }
                }
                log::info!(
                    "interop dma_buf ativo ({RING} alvos {}x{}, sync {})",
                    self.max_w,
                    self.max_h,
                    if self.native_fence.is_some() {
                        "sync_file"
                    } else {
                        "glFinish"
                    }
                );
                self.interop = Some(ring);
                true
            }
            Err(e) => {
                log::warn!("interop dma_buf indisponível ({e}) — usando readback");
                false
            }
        }
    }

    /// Sem `dma_buf` no Windows: lá o interop é o anel GL → Vulkan (B2–B5),
    /// que o `bind_write_slot` importa quando o app manda.
    #[cfg(windows)]
    pub fn try_enable_interop(&mut self) -> bool {
        false
    }

    #[cfg(unix)]
    fn build_interop(&self) -> Result<InteropRing, String> {
        let egl = egl()?;
        let exts = egl
            .query_string(Some(self.plat.display), egl::EXTENSIONS)
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !exts.contains("EGL_EXT_image_dma_buf_import") {
            return Err("sem EGL_EXT_image_dma_buf_import".into());
        }
        let with_mod = exts.contains("EGL_EXT_image_dma_buf_import_modifiers");

        let target: unsafe extern "system" fn(u32, *const c_void) = unsafe {
            let p = egl
                .get_proc_address("glEGLImageTargetTexture2DOES")
                .ok_or("sem glEGLImageTargetTexture2DOES")?;
            std::mem::transmute(p)
        };

        let alloc = DmabufAllocator::open()?;
        let mut slots = Vec::with_capacity(RING);
        for _ in 0..RING {
            let buffer = alloc.alloc(self.max_w, self.max_h)?;
            let plane = buffer.plane()?;
            let image = self.make_egl_image(egl, &plane, with_mod)?;
            let tex = unsafe {
                let t = self
                    .gl
                    .create_texture()
                    .map_err(|e| format!("glGenTextures: {e}"))?;
                self.gl.bind_texture(glow::TEXTURE_2D, Some(t));
                target(glow::TEXTURE_2D, image.as_ptr());
                self.gl.tex_parameter_i32(
                    glow::TEXTURE_2D,
                    glow::TEXTURE_MIN_FILTER,
                    glow::LINEAR as i32,
                );
                self.gl.tex_parameter_i32(
                    glow::TEXTURE_2D,
                    glow::TEXTURE_MAG_FILTER,
                    glow::LINEAR as i32,
                );
                t
            };
            slots.push(InteropSlot {
                buffer,
                image,
                tex,
                handed: false,
            });
        }
        Ok(InteropRing {
            _alloc: alloc,
            slots,
            write: 0,
        })
    }

    #[cfg(unix)]
    fn make_egl_image(
        &self,
        egl: &EglInstance,
        plane: &DmabufPlane,
        with_mod: bool,
    ) -> Result<egl::Image, String> {
        use std::os::fd::IntoRawFd as _;
        let fd = plane
            .fd
            .try_clone()
            .map_err(|e| format!("dup fd: {e}"))?
            .into_raw_fd();
        let mut attrs: Vec<egl::Attrib> = vec![
            EGL_WIDTH,
            plane.width as egl::Attrib,
            EGL_HEIGHT,
            plane.height as egl::Attrib,
            EGL_LINUX_DRM_FOURCC_EXT,
            plane.fourcc as egl::Attrib,
            EGL_DMA_BUF_PLANE0_FD_EXT,
            fd as egl::Attrib,
            EGL_DMA_BUF_PLANE0_OFFSET_EXT,
            plane.offset as egl::Attrib,
            EGL_DMA_BUF_PLANE0_PITCH_EXT,
            plane.stride as egl::Attrib,
        ];
        if with_mod && plane.modifier != DRM_FORMAT_MOD_INVALID {
            attrs.extend_from_slice(&[
                EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT,
                (plane.modifier & 0xFFFF_FFFF) as egl::Attrib,
                EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT,
                (plane.modifier >> 32) as egl::Attrib,
            ]);
        }
        attrs.push(egl::ATTRIB_NONE);
        // SAFETY: ctx = NO_CONTEXT, buffer = NULL — o contrato do dma_buf import.
        let img = unsafe {
            egl.create_image(
                self.plat.display,
                egl::Context::from_ptr(egl::NO_CONTEXT),
                EGL_LINUX_DMA_BUF_EXT,
                egl::ClientBuffer::from_ptr(std::ptr::null_mut()),
                &attrs,
            )
        };
        img.map_err(|e| {
            // SAFETY: o EGL não assumiu o fd (create_image falhou).
            unsafe { libc_close(fd) };
            format!("eglCreateImage(dma_buf): {e}")
        })
    }

    /// Antes do `retro_run`: aponta o FBO pro slot de escrita atual.
    #[cfg(unix)]
    pub fn bind_write_slot(&self) {
        let Some(ring) = &self.interop else { return };
        let slot = &ring.slots[ring.write];
        unsafe {
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
            self.gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(slot.tex),
                0,
            );
        }
    }

    /// Windows (B3): importa o anel que o pai mandou, se chegou um, e aponta
    /// o FBO pra próxima textura dele. Sem anel, o FBO segue em `self.color`.
    /// O quadro continua saindo por `read_pixels`, que lê o FBO — qualquer
    /// que seja a textura ligada nele.
    #[cfg(windows)]
    pub fn bind_write_slot(&mut self) {
        let offer = OFFERED_RING
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        if let Some(offer) = offer {
            self.adopt_offer(offer);
        }
        let Some(ring) = self.win_interop.as_mut() else {
            return;
        };
        // Slots que o app devolveu desde o último quadro.
        for s in std::mem::take(&mut *FREED_SLOTS.lock().unwrap_or_else(|p| p.into_inner())) {
            if let Some(slot) = ring.slots.get_mut(s as usize) {
                if slot.lent {
                    slot.lent = false;
                    slot.needs_wait = true;
                }
            }
        }
        // O próximo slot livre na ordem do anel. Todos emprestados (o app
        // atrasou): este quadro vai pelo readback, em `self.color`.
        let n = ring.slots.len();
        let Some(idx) = (0..n)
            .map(|k| (ring.write + k) % n)
            .find(|&i| !ring.slots[i].lent)
        else {
            ring.current = None;
            unsafe { attach_color(&self.gl, self.fbo, self.color) };
            return;
        };
        ring.write = (idx + 1) % n;
        ring.current = Some(idx);
        let slot = &mut ring.slots[idx];
        let tex = slot.tex;
        if slot.needs_wait {
            // O app devolve a imagem em SHADER_READ_ONLY: o GL espera o
            // `free` dele antes de desenhar por cima. "Because an external
            // API may have changed texture layouts, the caller passes the
            // current layout" (EXT_semaphore, WaitSemaphoreEXT).
            slot.needs_wait = false;
            match wgl::SemaphoreFns::load() {
                Ok(f) => unsafe {
                    let layout = wgl::LAYOUT_SHADER_READ_ONLY_EXT;
                    (f.wait)(slot.free, 0, std::ptr::null(), 1, &tex.0.get(), &layout);
                },
                Err(e) => log::warn!("interop GL→Vulkan: {e}"),
            }
        }
        unsafe { attach_color(&self.gl, self.fbo, tex) };
    }

    /// Windows (B4): fim do quadro no slot atual — sinaliza o `done` dele com
    /// a textura em `GL_LAYOUT_SHADER_READ_ONLY_EXT` (=
    /// `VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL`, tabela 4.4 da
    /// EXT_external_objects) e devolve o índice. O `SignalSemaphoreEXT`
    /// "flushes the stream as if a Flush were inserted right after it" — no
    /// lugar do `glFinish`. Até o app devolver (`free`), o slot fica
    /// emprestado. `None` sem anel.
    #[cfg(windows)]
    pub fn hand_over_slot(&mut self) -> Option<u32> {
        let ring = self.win_interop.as_mut()?;
        let idx = ring.current.take()?;
        let f = match wgl::SemaphoreFns::load() {
            Ok(f) => f,
            Err(e) => {
                log::warn!("interop GL→Vulkan: {e}");
                return None;
            }
        };
        let slot = &mut ring.slots[idx];
        unsafe {
            let layout = wgl::LAYOUT_SHADER_READ_ONLY_EXT;
            (f.signal)(
                slot.done,
                0,
                std::ptr::null(),
                1,
                &slot.tex.0.get(),
                &layout,
            );
        }
        slot.lent = true;
        Some(idx as u32)
    }

    /// Windows (B5): este quadro está num slot do anel (vai sem cópia)?
    #[cfg(windows)]
    pub fn win_slot_active(&self) -> bool {
        self.win_interop
            .as_ref()
            .is_some_and(|r| r.current.is_some())
    }

    /// Windows (B5): o anel está importado (mesmo que este quadro tenha
    /// caído no readback por falta de slot livre).
    #[cfg(windows)]
    pub fn win_ring_active(&self) -> bool {
        self.win_interop.is_some()
    }

    /// Troca o anel atual (se houver) pelo da oferta. Falhou → volta pra
    /// `self.color` e segue no readback; a oferta cai e fecha os handles.
    #[cfg(windows)]
    fn adopt_offer(&mut self, offer: InteropOffer) {
        self.free_win_interop();
        if offer.width < self.max_w || offer.height < self.max_h {
            log::warn!(
                "interop GL→Vulkan: anel {}x{} menor que o FBO {}x{} — segue no readback",
                offer.width,
                offer.height,
                self.max_w,
                self.max_h
            );
            return;
        }
        let n = offer.images.len();
        match unsafe { self.import_offer(offer) } {
            Ok(ring) => {
                log::info!(
                    "interop GL→Vulkan: {n} textura(s) GL importada(s) da memória Vulkan — \
                     o quadro vai ao app sem cópia"
                );
                self.win_interop = Some(ring);
            }
            Err(e) => {
                log::warn!("interop GL→Vulkan: importar o anel no GL: {e} — segue no readback")
            }
        }
    }

    /// Importa cada handle num memory object e cria a textura sobre ele
    /// (EXT_memory_object + EXT_memory_object_win32, registry.khronos.org):
    /// `glCreateMemoryObjectsEXT` → `glMemoryObjectParameterivEXT(
    /// DEDICATED_MEMORY_OBJECT_EXT)` — antes do import, porque depois os
    /// parâmetros ficam imutáveis ("INVALID_OPERATION ... if <memoryObject>
    /// is immutable") — → `glImportMemoryWin32HandleEXT(OPAQUE_WIN32)` →
    /// `TEXTURE_TILING_EXT = OPTIMAL_TILING_EXT` (a imagem Vulkan é
    /// `VK_IMAGE_TILING_OPTIMAL`; a spec não diz o valor inicial, então vai
    /// explícito, antes da alocação) → `glTexStorageMem2DEXT(GL_RGBA8)`
    /// (= `VK_FORMAT_R8G8B8A8_UNORM`, offset 0: alocação dedicada).
    #[cfg(windows)]
    unsafe fn import_offer(&self, offer: InteropOffer) -> Result<WinInteropRing, String> {
        if offer.images.is_empty() {
            return Err("anel vazio".into());
        }
        let f = wgl::MemoryObjectFns::load()?;
        let sf = wgl::SemaphoreFns::load()?;
        let gl = &self.gl;
        let prev_tex = gl.get_parameter_texture(glow::TEXTURE_BINDING_2D);
        while gl.get_error() != glow::NO_ERROR {}
        let mut ring = WinInteropRing {
            slots: Vec::with_capacity(offer.images.len()),
            write: 0,
            current: None,
            offer,
        };
        let mut result = Ok(());
        for img in &ring.offer.images {
            let (handle, size) = (img.memory, img.alloc_size);
            let mut mem = 0u32;
            (f.create)(1, &mut mem);
            if mem == 0 {
                result = Err("glCreateMemoryObjectsEXT devolveu 0".to_string());
                break;
            }
            if ring.offer.dedicated {
                let yes = 1i32;
                (f.parameteriv)(mem, wgl::DEDICATED_MEMORY_OBJECT_EXT, &yes);
            }
            (f.import)(
                mem,
                size,
                wgl::HANDLE_TYPE_OPAQUE_WIN32_EXT,
                handle as usize as *mut c_void,
            );
            let tex = match gl.create_texture() {
                Ok(t) => t,
                Err(e) => {
                    (f.delete)(1, &mem);
                    result = Err(format!("glGenTextures: {e}"));
                    break;
                }
            };
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                wgl::TEXTURE_TILING_EXT,
                wgl::OPTIMAL_TILING_EXT as i32,
            );
            (f.tex_storage_2d)(
                glow::TEXTURE_2D,
                1,
                glow::RGBA8,
                ring.offer.width as i32,
                ring.offer.height as i32,
                mem,
                0,
            );
            for (pname, v) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, pname, v as i32);
            }
            // B4: os dois semáforos (EXT_semaphore + EXT_semaphore_win32):
            // `glGenSemaphoresEXT` → `glImportSemaphoreWin32HandleEXT(
            // HANDLE_TYPE_OPAQUE_WIN32_EXT)`.
            let mut sems = [0u32; 2];
            (sf.gen)(2, sems.as_mut_ptr());
            for (sem, h) in sems.iter().zip([img.done_sem, img.free_sem]) {
                if *sem != 0 {
                    (sf.import)(
                        *sem,
                        wgl::HANDLE_TYPE_OPAQUE_WIN32_EXT,
                        h as usize as *mut c_void,
                    );
                }
            }
            ring.slots.push(WinSlot {
                memory: mem,
                tex,
                done: sems[0],
                free: sems[1],
                lent: false,
                needs_wait: false,
            });
            if sems.contains(&0) {
                result = Err("glGenSemaphoresEXT devolveu 0".to_string());
                break;
            }
            let err = gl.get_error();
            if err != glow::NO_ERROR {
                result = Err(format!(
                    "erro GL 0x{err:x} no import da imagem {}",
                    ring.slots.len() - 1
                ));
                break;
            }
        }
        gl.bind_texture(glow::TEXTURE_2D, prev_tex);

        // O FBO fecha com a textura importada? (mesma checagem do `build_fbo`)
        if result.is_ok() {
            let core_fb = CoreFbBindings::save(gl);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(ring.slots[0].tex),
                0,
            );
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            core_fb.restore(gl);
            if status != glow::FRAMEBUFFER_COMPLETE {
                result = Err(format!(
                    "FBO com a textura importada incompleto: 0x{status:x}"
                ));
            }
        }
        if let Err(e) = result {
            Self::delete_win_ring(gl, &f, &sf, ring, self.fbo, self.color);
            return Err(e);
        }
        Ok(ring)
    }

    /// Solta o anel do interop: devolve `self.color` ao FBO, apaga texturas e
    /// memory objects e, por último, fecha os handles (o `Drop` da oferta).
    #[cfg(windows)]
    fn free_win_interop(&mut self) {
        let Some(ring) = self.win_interop.take() else {
            return;
        };
        match wgl::MemoryObjectFns::load().and_then(|f| Ok((f, wgl::SemaphoreFns::load()?))) {
            Ok((f, sf)) => unsafe {
                Self::delete_win_ring(&self.gl, &f, &sf, ring, self.fbo, self.color)
            },
            // Sem as funções não haveria anel; só por garantia.
            Err(e) => log::warn!("interop GL→Vulkan: soltar o anel: {e}"),
        }
    }

    #[cfg(windows)]
    unsafe fn delete_win_ring(
        gl: &glow::Context,
        f: &wgl::MemoryObjectFns,
        sf: &wgl::SemaphoreFns,
        ring: WinInteropRing,
        fbo: glow::Framebuffer,
        color: glow::Texture,
    ) {
        attach_color(gl, fbo, color);
        // Um `done` pode estar por sinalizar na GPU: o `glFinish` garante que
        // o GL acabou com tudo antes de apagar.
        gl.finish();
        for s in &ring.slots {
            gl.delete_texture(s.tex);
            (f.delete)(1, &s.memory);
            for sem in [s.done, s.free] {
                if sem != 0 {
                    (sf.delete)(1, &sem);
                }
            }
        }
        drop(ring);
    }

    /// O core renderiza com origem bottom-left → o consumidor (wgpu) inverte Y.
    pub fn flip_y(&self) -> bool {
        self.flip
    }

    /// Depois do `retro_run`: sincroniza o render do core com o consumidor e
    /// devolve o slot escrito + o plano (só na 1ª vez de cada slot) + a fence
    /// de fim de render (`sync_file`, só no modo `Native`). Modo de sync por
    /// `REEMU_GL_SYNC` (ver [`SyncMode`]).
    #[cfg(unix)]
    pub fn finish_write_slot(&mut self) -> Option<(u32, Option<DmabufPlane>, Option<OwnedFd>)> {
        let sync = self.sync;
        let ring = self.interop.as_mut()?;
        let mut sync_fd = None;
        unsafe {
            match sync {
                SyncMode::Native => match &self.native_fence {
                    Some(nf) => {
                        sync_fd = nf.signal_fd(&self.gl, self.plat.display);
                        if sync_fd.is_none() {
                            self.gl.finish();
                        }
                    }
                    None => self.gl.finish(),
                },
                SyncMode::Finish => self.gl.finish(),
                SyncMode::Flush => self.gl.flush(),
                SyncMode::Fence => {
                    self.gl.flush();
                    if let Ok(f) = self.gl.fence_sync(glow::SYNC_GPU_COMMANDS_COMPLETE, 0) {
                        // 50 ms de teto — se estourar, entrega mesmo assim (pior
                        // caso: 1 frame com tearing, melhor que travar o vídeo).
                        self.gl
                            .client_wait_sync(f, glow::SYNC_FLUSH_COMMANDS_BIT, 50_000_000);
                        self.gl.delete_sync(f);
                    } else {
                        self.gl.finish();
                    }
                }
            }
        }
        let idx = ring.write;
        let slot = &mut ring.slots[idx];
        let plane = if slot.handed {
            None
        } else {
            match slot.buffer.plane() {
                Ok(p) => {
                    slot.handed = true;
                    Some(p)
                }
                Err(e) => {
                    log::warn!("plano do slot {idx} indisponível: {e}");
                    None
                }
            }
        };
        ring.write = (ring.write + 1) % RING;
        Some((idx as u32, plane, sync_fd))
    }

    /// Sem `dma_buf` no Windows — sempre `None` (o chamador cai no readback
    /// via `interop_active() == false`, este método só é alcançado se algum
    /// dia esse invariante mudar). O tipo do plano é `()` porque não existe
    /// um equivalente Windows do plano `dma_buf` pra carregar aqui.
    #[cfg(windows)]
    pub fn finish_write_slot(&mut self) -> Option<(u32, Option<()>, Option<()>)> {
        None
    }
}

/// `close(2)` sem puxar a crate `libc` — só pro caminho de erro do EGLImage.
#[cfg(unix)]
unsafe fn libc_close(fd: i32) {
    extern "C" {
        fn close(fd: i32) -> i32;
    }
    close(fd);
}

/// Handle de um frame de HW render entregue via `dma_buf`. O `DesktopCore`
/// devolve isso em `FrameOrigin::HardwareTexture`; o `poll_frame` (lado wgpu)
/// importa o plano uma vez por slot e depois referencia por índice.
#[cfg(unix)]
pub struct GlInteropHandle {
    slot: u32,
    flip_y: bool,
    plane: std::sync::Mutex<Option<DmabufPlane>>,
    sync_fd: std::sync::Mutex<Option<OwnedFd>>,
}

#[cfg(unix)]
impl GlInteropHandle {
    pub fn new(
        slot: u32,
        flip_y: bool,
        plane: Option<DmabufPlane>,
        sync_fd: Option<OwnedFd>,
    ) -> Self {
        Self {
            slot,
            flip_y,
            plane: std::sync::Mutex::new(plane),
            sync_fd: std::sync::Mutex::new(sync_fd),
        }
    }
}

#[cfg(unix)]
impl domain::frame_source::GpuTextureHandle for GlInteropHandle {
    fn slot(&self) -> u32 {
        self.slot
    }

    fn flip_y(&self) -> bool {
        self.flip_y
    }

    fn take_sync_fd(&self) -> Option<i32> {
        use std::os::fd::IntoRawFd as _;
        self.sync_fd
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .map(|fd| fd.into_raw_fd())
    }

    fn take_plane(&self) -> Option<domain::frame_source::DmabufPlaneInfo> {
        use std::os::fd::IntoRawFd as _;
        let p = self
            .plane
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()?;
        Some(domain::frame_source::DmabufPlaneInfo {
            fd: p.fd.into_raw_fd(),
            width: p.width,
            height: p.height,
            stride: p.stride,
            offset: p.offset,
            modifier: p.modifier,
            fourcc: p.fourcc,
        })
    }
}

/// Windows não tem `dma_buf` — este handle nunca é de fato produzido (só
/// existe pra `DesktopCore::next_hw_frame` compilar em todas as plataformas;
/// `GlContext::interop_active()` é sempre `false` aqui, então o branch que
/// construiria isto nunca roda). `take_plane` devolve `None` sempre.
#[cfg(windows)]
pub struct GlInteropHandle {
    slot: u32,
    flip_y: bool,
}

#[cfg(windows)]
impl GlInteropHandle {
    pub fn new(slot: u32, flip_y: bool, _plane: Option<()>, _sync_fd: Option<()>) -> Self {
        Self { slot, flip_y }
    }
}

#[cfg(windows)]
impl domain::frame_source::GpuTextureHandle for GlInteropHandle {
    fn slot(&self) -> u32 {
        self.slot
    }

    fn flip_y(&self) -> bool {
        self.flip_y
    }

    fn take_plane(&self) -> Option<domain::frame_source::DmabufPlaneInfo> {
        None
    }
}

impl Drop for GlContext {
    fn drop(&mut self) {
        #[cfg(windows)]
        self.free_win_interop();
        #[cfg(unix)]
        if let Some(ring) = self.interop.take() {
            let egl = egl();
            for slot in ring.slots {
                unsafe { self.gl.delete_texture(slot.tex) };
                if let Ok(e) = egl {
                    let _ = e.destroy_image(self.plat.display, slot.image);
                }
                drop(slot.buffer);
            }
        }
        unsafe {
            if let Some(t) = self.flip_target.take() {
                self.gl.delete_framebuffer(t.fbo);
                self.gl.delete_renderbuffer(t.rbo);
            }
            if let Some(ring) = self.pbo.take() {
                for b in ring.bufs {
                    self.gl.delete_buffer(b);
                }
            }
            if let Some(rb) = self.depth_rbo.take() {
                self.gl.delete_renderbuffer(rb);
            }
            self.gl.delete_framebuffer(self.fbo);
            self.gl.delete_texture(self.color);
        }
        self.plat.destroy();
    }
}

#[cfg(unix)]
impl PlatCtx {
    fn make_current(&self) -> Result<(), String> {
        egl()?
            .make_current(self.display, self.surface, self.surface, Some(self.context))
            .map_err(|e| format!("eglMakeCurrent: {e}"))
    }

    fn destroy(&mut self) {
        if let Ok(egl) = egl() {
            let _ = egl.make_current(self.display, None, None, None);
            let _ = egl.destroy_context(self.display, self.context);
            if let Some(s) = self.surface.take() {
                let _ = egl.destroy_surface(self.display, s);
            }
            // NÃO chamar `eglTerminate`: `eglGetDisplay(EGL_DEFAULT_DISPLAY)`
            // devolve um handle COMPARTILHADO no processo — o WebKitGTK também
            // renderiza via EGL. Terminar aqui invalidava o display dele e o app
            // fechava sozinho quando a webview repintava depois do unload de um
            // core GL (N64). Só destruímos o que é nosso; o display fica vivo e
            // o próximo core reusa (`eglInitialize` é idempotente).
        }
    }
}

/// `get_proc_address` que a camada global entrega pro core.
///
/// # Safety
/// `sym` deve ser um ponteiro C válido pra string NUL-terminada (ou nulo).
#[cfg(unix)]
pub unsafe fn resolve_proc(sym: *const c_char) -> sys::retro_proc_address_t {
    if sym.is_null() {
        return None;
    }
    let name = std::ffi::CStr::from_ptr(sym).to_str().ok()?;
    let f = EGL.get()?.get_proc_address(name)?;
    // `extern "system"` == `extern "C"` no x86_64 Linux.
    Some(std::mem::transmute::<
        unsafe extern "system" fn(),
        unsafe extern "C" fn(),
    >(f))
}

/// `get_proc_address` que a camada global entrega pro core (WGL).
///
/// # Safety
/// `sym` deve ser um ponteiro C válido pra string NUL-terminada (ou nulo).
#[cfg(windows)]
pub unsafe fn resolve_proc(sym: *const c_char) -> sys::retro_proc_address_t {
    if sym.is_null() {
        return None;
    }
    let p = wgl::proc_address(std::ffi::CStr::from_ptr(sym));
    if p.is_null() {
        return None;
    }
    // x86_64 Windows: `extern "system"` == `extern "C"`.
    Some(std::mem::transmute::<*const c_void, unsafe extern "C" fn()>(p))
}

/// Contexto da plataforma — Linux: EGL (surfaceless ou pbuffer 1×1).
#[cfg(unix)]
struct PlatCtx {
    display: egl::Display,
    context: egl::Context,
    /// `Some` = fallback pbuffer (sem `EGL_KHR_surfaceless_context`).
    surface: Option<egl::Surface>,
}

/// Cria o contexto EGL pedido pelo core, torna atual e carrega o GL.
#[cfg(unix)]
fn create_platform(cfg: &GlConfig) -> Result<(PlatCtx, glow::Context), String> {
    let egl = egl()?;

    let display = open_display(egl)?;
    let (major, minor) = egl
        .initialize(display)
        .map_err(|e| format!("eglInitialize: {e}"))?;
    log::info!("EGL {major}.{minor} pra HW render");

    let is_gles = matches!(
        cfg.context_type,
        sys::RETRO_HW_CONTEXT_OPENGLES2
            | sys::RETRO_HW_CONTEXT_OPENGLES3
            | sys::RETRO_HW_CONTEXT_OPENGLES_VERSION
    );
    let renderable = if is_gles {
        egl::OPENGL_ES3_BIT
    } else {
        egl::OPENGL_BIT
    };

    let config = {
        let attrs = [
            egl::SURFACE_TYPE,
            egl::PBUFFER_BIT,
            egl::RENDERABLE_TYPE,
            renderable,
            egl::RED_SIZE,
            8,
            egl::GREEN_SIZE,
            8,
            egl::BLUE_SIZE,
            8,
            egl::ALPHA_SIZE,
            8,
            egl::NONE,
        ];
        egl.choose_first_config(display, &attrs)
            .map_err(|e| format!("eglChooseConfig: {e}"))?
            .ok_or_else(|| "nenhuma EGLConfig compatível".to_string())?
    };

    egl.bind_api(if is_gles {
        egl::OPENGL_ES_API
    } else {
        egl::OPENGL_API
    })
    .map_err(|e| format!("eglBindAPI: {e}"))?;

    let context = {
        let mut attrs = vec![
            egl::CONTEXT_MAJOR_VERSION,
            cfg.version_major.max(if is_gles { 2 } else { 3 }) as egl::Int,
            egl::CONTEXT_MINOR_VERSION,
            cfg.version_minor as egl::Int,
        ];
        if !is_gles {
            // `OPENGL_CORE` → core profile; senão compat.
            let core = cfg.context_type == sys::RETRO_HW_CONTEXT_OPENGL_CORE;
            attrs.push(egl::CONTEXT_OPENGL_PROFILE_MASK);
            attrs.push(if core {
                egl::CONTEXT_OPENGL_CORE_PROFILE_BIT
            } else {
                egl::CONTEXT_OPENGL_COMPATIBILITY_PROFILE_BIT
            });
        }
        attrs.push(egl::NONE);
        egl.create_context(display, config, None, &attrs)
            .map_err(|e| format!("eglCreateContext: {e}"))?
    };

    // `EGL_KHR_surfaceless_context` evita a pbuffer; senão cria uma 1×1.
    let surfaceless = egl
        .query_string(Some(display), egl::EXTENSIONS)
        .map(|s| s.to_string_lossy().contains("EGL_KHR_surfaceless_context"))
        .unwrap_or(false);
    let surface = if surfaceless {
        None
    } else {
        let attrs = [egl::WIDTH, 1, egl::HEIGHT, 1, egl::NONE];
        Some(
            egl.create_pbuffer_surface(display, config, &attrs)
                .map_err(|e| format!("eglCreatePbufferSurface: {e}"))?,
        )
    };

    egl.make_current(display, surface, surface, Some(context))
        .map_err(|e| format!("eglMakeCurrent: {e}"))?;

    let gl = unsafe {
        glow::Context::from_loader_function_cstr(|s| {
            egl.get_proc_address(s.to_str().unwrap_or_default())
                .map_or(std::ptr::null(), |f| f as *const c_void)
        })
    };

    Ok((
        PlatCtx {
            display,
            context,
            surface,
        },
        gl,
    ))
}

/// Contexto da plataforma — Windows: WGL numa janela oculta 1×1. O Windows
/// não tem EGL (sem `libEGL.dll`); antes disto todo core com render OpenGL
/// por hardware falhava lá (Beetle PSX HW, flycast, mupen64plus).
#[cfg(windows)]
struct PlatCtx(wgl::Wgl);

#[cfg(windows)]
impl PlatCtx {
    fn make_current(&self) -> Result<(), String> {
        self.0.make_current()
    }

    fn destroy(&mut self) {
        self.0.destroy();
    }
}

#[cfg(windows)]
fn create_platform(cfg: &GlConfig) -> Result<(PlatCtx, glow::Context), String> {
    let is_gles = matches!(
        cfg.context_type,
        sys::RETRO_HW_CONTEXT_OPENGLES2
            | sys::RETRO_HW_CONTEXT_OPENGLES3
            | sys::RETRO_HW_CONTEXT_OPENGLES_VERSION
    );
    let profile = if is_gles {
        wgl::Profile::Es
    } else if cfg.context_type == sys::RETRO_HW_CONTEXT_OPENGL_CORE {
        wgl::Profile::Core
    } else {
        wgl::Profile::Compat
    };
    let major = cfg.version_major.max(if is_gles { 2 } else { 3 });
    let ctx = wgl::Wgl::create(major, cfg.version_minor, profile)?;
    log::info!(
        "WGL pedido {major}.{} ({profile:?}) pra HW render",
        cfg.version_minor
    );
    let gl = unsafe { glow::Context::from_loader_function_cstr(wgl::proc_address) };
    Ok((PlatCtx(ctx), gl))
}

#[cfg(windows)]
mod wgl {
    //! Contexto OpenGL do Windows via WGL, sem dependência nova: janela
    //! oculta (a WGL exige um HDC com pixel format), contexto temporário pra
    //! obter `wglCreateContextAttribsARB` e, com ele, o contexto na versão e
    //! perfil que o core pediu. Tudo na thread do core, como no EGL.

    /// Extensões e UUIDs do contexto WGL atual pro interop (B1). Tokens e
    /// funções de EXT_external_objects.txt (`NUM_DEVICE_UUIDS_EXT` 0x9596,
    /// `DEVICE_UUID_EXT` 0x9597, `DRIVER_UUID_EXT` 0x9598, `UUID_SIZE_EXT` 16;
    /// `glGetUnsignedBytevEXT`/`glGetUnsignedBytei_vEXT`); nomes Win32 de
    /// EXT_external_objects_win32.txt. Só consulta — não muda estado.
    pub(super) unsafe fn interop_caps(gl: &glow::Context) -> domain::gpu_interop::GlInteropCaps {
        use domain::gpu_interop::{GlInteropCaps, UUID_SIZE};
        use glow::HasContext;
        const NUM_DEVICE_UUIDS_EXT: u32 = 0x9596;
        const DEVICE_UUID_EXT: u32 = 0x9597;
        const DRIVER_UUID_EXT: u32 = 0x9598;
        let exts = gl.supported_extensions();
        let mut caps = GlInteropCaps {
            memory_object: exts.contains("GL_EXT_memory_object"),
            memory_object_win32: exts.contains("GL_EXT_memory_object_win32"),
            semaphore: exts.contains("GL_EXT_semaphore"),
            semaphore_win32: exts.contains("GL_EXT_semaphore_win32"),
            ..Default::default()
        };
        // Os UUIDs são do GL_EXT_memory_object/semaphore: sem eles, as
        // funções de consulta nem existem.
        if !(caps.memory_object || caps.semaphore) {
            return caps;
        }
        type GetBytes = unsafe extern "system" fn(u32, *mut u8);
        type GetBytesI = unsafe extern "system" fn(u32, u32, *mut u8);
        let get_v = proc_address(c"glGetUnsignedBytevEXT");
        let get_i = proc_address(c"glGetUnsignedBytei_vEXT");
        if !get_v.is_null() {
            let f: GetBytes = std::mem::transmute(get_v);
            let mut id = [0u8; UUID_SIZE];
            f(DRIVER_UUID_EXT, id.as_mut_ptr());
            caps.driver_uuid = Some(id);
        }
        if !get_i.is_null() {
            let f: GetBytesI = std::mem::transmute(get_i);
            let n = gl.get_parameter_i32(NUM_DEVICE_UUIDS_EXT).max(0) as u32;
            for i in 0..n {
                let mut id = [0u8; UUID_SIZE];
                f(DEVICE_UUID_EXT, i, id.as_mut_ptr());
                caps.device_uuids.push(id);
            }
        }
        caps
    }
    // EXT_external_objects.txt / EXT_external_objects_win32.txt.
    pub(super) const TEXTURE_TILING_EXT: u32 = 0x9580;
    pub(super) const DEDICATED_MEMORY_OBJECT_EXT: u32 = 0x9581;
    pub(super) const OPTIMAL_TILING_EXT: u32 = 0x9584;
    pub(super) const HANDLE_TYPE_OPAQUE_WIN32_EXT: u32 = 0x9587;
    /// = `VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL` (tabela 4.4; valor do
    /// `glext.h` do registro Khronos).
    pub(super) const LAYOUT_SHADER_READ_ONLY_EXT: u32 = 0x9591;

    type CreateMemoryObjects = unsafe extern "system" fn(i32, *mut u32);
    type DeleteMemoryObjects = unsafe extern "system" fn(i32, *const u32);
    type MemoryObjectParameteriv = unsafe extern "system" fn(u32, u32, *const i32);
    type ImportMemoryWin32Handle = unsafe extern "system" fn(u32, u64, u32, *mut c_void);
    type TexStorageMem2D = unsafe extern "system" fn(u32, i32, u32, i32, i32, u32, u64);

    /// Funções do GL_EXT_memory_object(+_win32) pro import do anel (B3).
    /// Assinaturas da seção "New Procedures and Functions" das specs.
    pub(super) struct MemoryObjectFns {
        /// `void CreateMemoryObjectsEXT(sizei n, uint *memoryObjects)`
        pub create: CreateMemoryObjects,
        /// `void DeleteMemoryObjectsEXT(sizei n, const uint *memoryObjects)`
        pub delete: DeleteMemoryObjects,
        /// `void MemoryObjectParameterivEXT(uint memoryObject, enum pname, const int *params)`
        pub parameteriv: MemoryObjectParameteriv,
        /// `void ImportMemoryWin32HandleEXT(uint memory, uint64 size, enum handleType, void *handle)`
        pub import: ImportMemoryWin32Handle,
        /// `void TexStorageMem2DEXT(enum target, sizei levels, enum internalFormat,
        /// sizei width, sizei height, uint memory, uint64 offset)`
        pub tex_storage_2d: TexStorageMem2D,
    }

    impl MemoryObjectFns {
        /// Precisa do contexto atual (`wglGetProcAddress`).
        pub fn load() -> Result<Self, String> {
            fn get(name: &CStr) -> Result<*const c_void, String> {
                let p = proc_address(name);
                if p.is_null() {
                    Err(format!("sem {}", name.to_string_lossy()))
                } else {
                    Ok(p)
                }
            }
            // SAFETY: ponteiros do driver pra funções com essas assinaturas.
            unsafe {
                Ok(Self {
                    create: std::mem::transmute::<*const c_void, CreateMemoryObjects>(get(
                        c"glCreateMemoryObjectsEXT",
                    )?),
                    delete: std::mem::transmute::<*const c_void, DeleteMemoryObjects>(get(
                        c"glDeleteMemoryObjectsEXT",
                    )?),
                    parameteriv: std::mem::transmute::<*const c_void, MemoryObjectParameteriv>(
                        get(c"glMemoryObjectParameterivEXT")?,
                    ),
                    import: std::mem::transmute::<*const c_void, ImportMemoryWin32Handle>(get(
                        c"glImportMemoryWin32HandleEXT",
                    )?),
                    tex_storage_2d: std::mem::transmute::<*const c_void, TexStorageMem2D>(get(
                        c"glTexStorageMem2DEXT",
                    )?),
                })
            }
        }
    }

    type GenSemaphores = unsafe extern "system" fn(i32, *mut u32);
    type DeleteSemaphores = unsafe extern "system" fn(i32, *const u32);
    type ImportSemaphoreWin32Handle = unsafe extern "system" fn(u32, u32, *mut c_void);
    type SemaphoreOp = unsafe extern "system" fn(u32, u32, *const u32, u32, *const u32, *const u32);

    /// Funções do GL_EXT_semaphore(+_win32) pro B4. Assinaturas dos
    /// `PFNGL*SEMAPHORE*EXTPROC` do `glext.h` do registro Khronos.
    pub(super) struct SemaphoreFns {
        /// `void GenSemaphoresEXT(sizei n, uint *semaphores)`
        pub gen: GenSemaphores,
        /// `void DeleteSemaphoresEXT(sizei n, const uint *semaphores)`
        pub delete: DeleteSemaphores,
        /// `void ImportSemaphoreWin32HandleEXT(uint semaphore, enum handleType, void *handle)`
        pub import: ImportSemaphoreWin32Handle,
        /// `void WaitSemaphoreEXT(uint semaphore, uint numBufferBarriers, const uint *buffers,
        /// uint numTextureBarriers, const uint *textures, const enum *srcLayouts)`
        pub wait: SemaphoreOp,
        /// `void SignalSemaphoreEXT(...)`, mesmos parâmetros com `dstLayouts`.
        pub signal: SemaphoreOp,
    }

    impl SemaphoreFns {
        /// Precisa do contexto atual (`wglGetProcAddress`).
        pub fn load() -> Result<Self, String> {
            fn get(name: &CStr) -> Result<*const c_void, String> {
                let p = proc_address(name);
                if p.is_null() {
                    Err(format!("sem {}", name.to_string_lossy()))
                } else {
                    Ok(p)
                }
            }
            // SAFETY: ponteiros do driver pra funções com essas assinaturas.
            unsafe {
                Ok(Self {
                    gen: std::mem::transmute::<*const c_void, GenSemaphores>(get(
                        c"glGenSemaphoresEXT",
                    )?),
                    delete: std::mem::transmute::<*const c_void, DeleteSemaphores>(get(
                        c"glDeleteSemaphoresEXT",
                    )?),
                    import: std::mem::transmute::<*const c_void, ImportSemaphoreWin32Handle>(get(
                        c"glImportSemaphoreWin32HandleEXT",
                    )?),
                    wait: std::mem::transmute::<*const c_void, SemaphoreOp>(get(
                        c"glWaitSemaphoreEXT",
                    )?),
                    signal: std::mem::transmute::<*const c_void, SemaphoreOp>(get(
                        c"glSignalSemaphoreEXT",
                    )?),
                })
            }
        }
    }

    use std::ffi::{c_void, CStr};
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{GetDC, ReleaseDC, HDC};
    use windows_sys::Win32::Graphics::OpenGL::{
        wglCreateContext, wglDeleteContext, wglGetProcAddress, wglMakeCurrent, ChoosePixelFormat,
        SetPixelFormat, HGLRC, PFD_DOUBLEBUFFER, PFD_DRAW_TO_WINDOW, PFD_MAIN_PLANE,
        PFD_SUPPORT_OPENGL, PFD_TYPE_RGBA, PIXELFORMATDESCRIPTOR,
    };
    use windows_sys::Win32::System::LibraryLoader::{
        GetModuleHandleW, GetProcAddress, LoadLibraryA,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, CS_OWNDC, WNDCLASSW,
        WS_POPUP,
    };

    // WGL_ARB_create_context / _profile, WGL_EXT_create_context_es2_profile
    const WGL_CONTEXT_MAJOR_VERSION_ARB: i32 = 0x2091;
    const WGL_CONTEXT_MINOR_VERSION_ARB: i32 = 0x2092;
    const WGL_CONTEXT_PROFILE_MASK_ARB: i32 = 0x9126;
    const WGL_CONTEXT_CORE_PROFILE_BIT_ARB: i32 = 0x1;
    const WGL_CONTEXT_COMPATIBILITY_PROFILE_BIT_ARB: i32 = 0x2;
    const WGL_CONTEXT_ES2_PROFILE_BIT_EXT: i32 = 0x4;

    type CreateContextAttribs = unsafe extern "system" fn(HDC, HGLRC, *const i32) -> HGLRC;

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Profile {
        Core,
        Compat,
        Es,
    }

    pub struct Wgl {
        hwnd: HWND,
        hdc: HDC,
        hglrc: HGLRC,
    }

    /// "ReEmuGlHidden\0" em UTF-16.
    fn class_name() -> &'static [u16] {
        static NAME: OnceLock<Vec<u16>> = OnceLock::new();
        NAME.get_or_init(|| "ReEmuGlHidden\0".encode_utf16().collect())
    }

    unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        DefWindowProcW(h, m, w, l)
    }

    /// Registra a classe da janela oculta uma vez por processo.
    fn register_class() -> Result<(), String> {
        static DONE: OnceLock<Result<(), String>> = OnceLock::new();
        DONE.get_or_init(|| unsafe {
            let wc = WNDCLASSW {
                style: CS_OWNDC,
                lpfnWndProc: Some(wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: GetModuleHandleW(std::ptr::null()),
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name().as_ptr(),
            };
            if RegisterClassW(&wc) == 0 {
                Err("RegisterClassW da janela GL oculta falhou".into())
            } else {
                Ok(())
            }
        })
        .clone()
    }

    impl Wgl {
        pub fn create(major: u32, minor: u32, profile: Profile) -> Result<Self, String> {
            register_class()?;
            unsafe {
                let hwnd = CreateWindowExW(
                    0,
                    class_name().as_ptr(),
                    class_name().as_ptr(),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    GetModuleHandleW(std::ptr::null()),
                    std::ptr::null(),
                );
                if hwnd.is_null() {
                    return Err("CreateWindowExW da janela GL oculta falhou".into());
                }
                let hdc = GetDC(hwnd);
                let fail = |msg: String| {
                    ReleaseDC(hwnd, hdc);
                    DestroyWindow(hwnd);
                    Err(msg)
                };
                if hdc.is_null() {
                    return fail("GetDC da janela GL oculta falhou".into());
                }

                let mut pfd: PIXELFORMATDESCRIPTOR = std::mem::zeroed();
                pfd.nSize = std::mem::size_of::<PIXELFORMATDESCRIPTOR>() as u16;
                pfd.nVersion = 1;
                pfd.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
                pfd.iPixelType = PFD_TYPE_RGBA;
                pfd.cColorBits = 32;
                pfd.cAlphaBits = 8;
                pfd.cDepthBits = 24;
                pfd.cStencilBits = 8;
                pfd.iLayerType = PFD_MAIN_PLANE as u8;
                let pf = ChoosePixelFormat(hdc, &pfd);
                if pf == 0 || SetPixelFormat(hdc, pf, &pfd) == 0 {
                    return fail("pixel format OpenGL indisponível (driver de vídeo?)".into());
                }

                // Contexto legado temporário: só ele dá acesso ao
                // `wglCreateContextAttribsARB`.
                let tmp = wglCreateContext(hdc);
                if tmp.is_null() || wglMakeCurrent(hdc, tmp) == 0 {
                    if !tmp.is_null() {
                        wglDeleteContext(tmp);
                    }
                    return fail("wglCreateContext falhou (driver OpenGL instalado?)".into());
                }
                let create_attribs: Option<CreateContextAttribs> =
                    wglGetProcAddress(c"wglCreateContextAttribsARB".as_ptr().cast())
                        .map(|f| std::mem::transmute::<_, CreateContextAttribs>(f));

                let hglrc = match create_attribs {
                    Some(create) => {
                        let bit = match profile {
                            Profile::Core => WGL_CONTEXT_CORE_PROFILE_BIT_ARB,
                            Profile::Compat => WGL_CONTEXT_COMPATIBILITY_PROFILE_BIT_ARB,
                            Profile::Es => WGL_CONTEXT_ES2_PROFILE_BIT_EXT,
                        };
                        // Perfil Core: da versão mais alta até a pedida, como o
                        // RetroArch (ver `core_profile_versions`). Compat e ES
                        // continuam na versão exata que o core pediu.
                        let versions = if profile == Profile::Core {
                            super::core_profile_versions(major, minor)
                        } else {
                            vec![(major, minor)]
                        };
                        let mut ctx = std::ptr::null_mut();
                        for (ma, mi) in versions {
                            let attrs = [
                                WGL_CONTEXT_MAJOR_VERSION_ARB,
                                ma as i32,
                                WGL_CONTEXT_MINOR_VERSION_ARB,
                                mi as i32,
                                WGL_CONTEXT_PROFILE_MASK_ARB,
                                bit,
                                0,
                            ];
                            ctx = create(hdc, std::ptr::null_mut(), attrs.as_ptr());
                            if !ctx.is_null() {
                                if (ma, mi) != (major, minor) {
                                    log::info!(
                                        "WGL: core pediu {major}.{minor} ({profile:?}); criado {ma}.{mi}"
                                    );
                                }
                                break;
                            }
                        }
                        wglMakeCurrent(hdc, std::ptr::null_mut());
                        wglDeleteContext(tmp);
                        if ctx.is_null() {
                            return fail(format!(
                                "o driver não criou um contexto OpenGL {major}.{minor} ({profile:?})"
                            ));
                        }
                        ctx
                    }
                    // Driver antigo: só serve se o core aceita o contexto legado.
                    None if profile == Profile::Compat => tmp,
                    None => {
                        wglMakeCurrent(hdc, std::ptr::null_mut());
                        wglDeleteContext(tmp);
                        return fail(
                            "driver sem WGL_ARB_create_context — atualize o driver de vídeo".into(),
                        );
                    }
                };
                if wglMakeCurrent(hdc, hglrc) == 0 {
                    wglDeleteContext(hglrc);
                    return fail("wglMakeCurrent falhou".into());
                }
                Ok(Self { hwnd, hdc, hglrc })
            }
        }

        pub fn make_current(&self) -> Result<(), String> {
            if unsafe { wglMakeCurrent(self.hdc, self.hglrc) } == 0 {
                Err("wglMakeCurrent falhou".into())
            } else {
                Ok(())
            }
        }

        pub fn destroy(&mut self) {
            unsafe {
                wglMakeCurrent(std::ptr::null_mut(), std::ptr::null_mut());
                if !self.hglrc.is_null() {
                    wglDeleteContext(self.hglrc);
                    self.hglrc = std::ptr::null_mut();
                }
                if !self.hwnd.is_null() {
                    ReleaseDC(self.hwnd, self.hdc);
                    DestroyWindow(self.hwnd);
                    self.hwnd = std::ptr::null_mut();
                }
            }
        }
    }

    /// Endereço de uma função GL. `wglGetProcAddress` só resolve extensões e
    /// GL > 1.1 (e devolve 0/1/2/3/-1 quando não acha); o núcleo 1.1 sai do
    /// próprio `opengl32.dll`.
    pub fn proc_address(name: &CStr) -> *const c_void {
        unsafe {
            let p = wglGetProcAddress(name.as_ptr().cast()).map_or(0usize, |f| f as usize);
            if !matches!(p, 0 | 1 | 2 | 3 | usize::MAX) {
                return p as *const c_void;
            }
            static OPENGL32: OnceLock<usize> = OnceLock::new();
            let module =
                *OPENGL32.get_or_init(|| LoadLibraryA(c"opengl32.dll".as_ptr().cast()) as usize);
            if module == 0 {
                return std::ptr::null();
            }
            GetProcAddress(module as *mut c_void, name.as_ptr().cast())
                .map_or(std::ptr::null(), |f| f as *const c_void)
        }
    }
}

#[cfg(unix)]
fn open_display(egl: &EglInstance) -> Result<egl::Display, String> {
    // 1) surfaceless Mesa (headless puro — CI, servidores). 2) display default
    // (NVIDIA / desktop com servidor rodando).
    // SAFETY: `DEFAULT_DISPLAY` é o argumento canônico; sem native handle cru.
    unsafe {
        if let Ok(d) = egl.get_platform_display(
            PLATFORM_SURFACELESS_MESA,
            egl::DEFAULT_DISPLAY,
            &[egl::ATTRIB_NONE],
        ) {
            return Ok(d);
        }
        egl.get_display(egl::DEFAULT_DISPLAY)
            .ok_or_else(|| "eglGetDisplay(EGL_DEFAULT_DISPLAY) devolveu NO_DISPLAY".into())
    }
}

/// `GL_KHR_debug`: manda as mensagens do driver pro `log` (síncrono, então o
/// backtrace bate com a chamada culpada). Ligado por `REEMU_GL_DEBUG` — o
/// diagnóstico de "tela preta" num core GL no hardware do usuário. Spec:
/// registry.khronos.org/OpenGL, extensão `KHR_debug`.
/// Anel de imagens a pedir ao pai (B2): `(largura, altura)` máximas do core.
/// O core-host lê com `take_interop_request` e manda o `InteropRequest`.
pub(crate) static INTEROP_REQUEST: std::sync::Mutex<Option<(u32, u32, bool)>> =
    std::sync::Mutex::new(None);

/// Slots que o app devolveu (`ToChild::InteropSlotFree`, B5) e o
/// `bind_write_slot` ainda não viu — ver `interop_slot_freed`.
pub(crate) static FREED_SLOTS: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

/// Anel que o pai mandou e o `GlContext` ainda não importou (B3) — ver
/// `offer_interop_images`. Trocar a oferta fecha os handles da anterior.
pub(crate) static OFFERED_RING: std::sync::Mutex<Option<InteropOffer>> =
    std::sync::Mutex::new(None);

/// Identidade do Vulkan do pai pro interop (B1) — ver `set_vk_interop`.
pub(crate) static VK_INTEROP: std::sync::Mutex<Option<domain::gpu_interop::VkInteropId>> =
    std::sync::Mutex::new(None);

unsafe fn enable_gl_debug(gl: &mut glow::Context) {
    let exts = gl.supported_extensions().clone();
    if !exts.contains("GL_KHR_debug") {
        log::warn!("REEMU_GL_DEBUG: contexto sem GL_KHR_debug — sem debug output");
        return;
    }
    gl.enable(glow::DEBUG_OUTPUT);
    gl.enable(glow::DEBUG_OUTPUT_SYNCHRONOUS);
    gl.debug_message_callback(|source, gltype, id, severity, msg| {
        let sev = match severity {
            glow::DEBUG_SEVERITY_HIGH => "HIGH",
            glow::DEBUG_SEVERITY_MEDIUM => "MED",
            glow::DEBUG_SEVERITY_LOW => "LOW",
            _ => "NOTE",
        };
        if severity == glow::DEBUG_SEVERITY_HIGH {
            log::error!("GL[{sev}] src=0x{source:x} type=0x{gltype:x} id={id}: {msg}");
        } else {
            log::debug!("GL[{sev}] src=0x{source:x} type=0x{gltype:x} id={id}: {msg}");
        }
    });
    log::info!("REEMU_GL_DEBUG: GL_KHR_debug ativo (síncrono)");
}

/// Ligações de FBO de leitura e de desenho do core, guardadas antes de o
/// frontend mexer no contexto dele entre dois `retro_run` e devolvidas no
/// fim. `glBindFramebuffer(GL_FRAMEBUFFER)` "binds framebuffer to both the
/// read and draw framebuffer targets" (refpage gl4 `glBindFramebuffer`), e o
/// Dolphin guarda em cache o FBO que deixou ligado: sem devolver, o desenho
/// seguinte dele caía no FBO do frontend e as telas 2D do Skies of Arcadia
/// saíam pretas no interop (2026-12-06). O `libretro.h` não diz se o
/// frontend precisa preservar o estado GL do core entre chamadas (só que o
/// FBO de `get_current_framebuffer` "could change every frame") — decisão
/// nossa, não verificada na documentação. `GL_READ/DRAW_FRAMEBUFFER_BINDING`:
/// GL 3.0 ou `ARB_framebuffer_object` (refpage gl4 `glGet`).
#[cfg(windows)]
struct CoreFbBindings {
    read: Option<glow::Framebuffer>,
    draw: Option<glow::Framebuffer>,
}

#[cfg(windows)]
impl CoreFbBindings {
    unsafe fn save(gl: &glow::Context) -> Self {
        Self {
            read: gl.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING),
            draw: gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING),
        }
    }

    unsafe fn restore(self, gl: &glow::Context) {
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, self.read);
        gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, self.draw);
    }
}

/// Liga `tex` como cor do FBO do frontend sem mudar o FBO que o core deixou
/// ligado (ver [`CoreFbBindings`]).
#[cfg(windows)]
unsafe fn attach_color(gl: &glow::Context, fbo: glow::Framebuffer, tex: glow::Texture) {
    let core_fb = CoreFbBindings::save(gl);
    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
    gl.framebuffer_texture_2d(
        glow::FRAMEBUFFER,
        glow::COLOR_ATTACHMENT0,
        glow::TEXTURE_2D,
        Some(tex),
        0,
    );
    core_fb.restore(gl);
}

unsafe fn build_fbo(
    gl: &glow::Context,
    w: u32,
    h: u32,
    depth_stencil: bool,
) -> Result<(glow::Framebuffer, glow::Texture, Option<glow::Renderbuffer>), String> {
    let color = gl
        .create_texture()
        .map_err(|e| format!("glGenTextures: {e}"))?;
    gl.bind_texture(glow::TEXTURE_2D, Some(color));
    gl.tex_image_2d(
        glow::TEXTURE_2D,
        0,
        glow::RGBA8 as i32,
        w as i32,
        h as i32,
        0,
        glow::RGBA,
        glow::UNSIGNED_BYTE,
        glow::PixelUnpackData::Slice(None),
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_MIN_FILTER,
        glow::LINEAR as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_MAG_FILTER,
        glow::LINEAR as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_WRAP_S,
        glow::CLAMP_TO_EDGE as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_WRAP_T,
        glow::CLAMP_TO_EDGE as i32,
    );

    let fbo = gl
        .create_framebuffer()
        .map_err(|e| format!("glGenFramebuffers: {e}"))?;
    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
    gl.framebuffer_texture_2d(
        glow::FRAMEBUFFER,
        glow::COLOR_ATTACHMENT0,
        glow::TEXTURE_2D,
        Some(color),
        0,
    );

    let depth_rbo = if depth_stencil {
        let rb = gl
            .create_renderbuffer()
            .map_err(|e| format!("glGenRenderbuffers: {e}"))?;
        gl.bind_renderbuffer(glow::RENDERBUFFER, Some(rb));
        gl.renderbuffer_storage(
            glow::RENDERBUFFER,
            glow::DEPTH24_STENCIL8,
            w as i32,
            h as i32,
        );
        gl.framebuffer_renderbuffer(
            glow::FRAMEBUFFER,
            glow::DEPTH_STENCIL_ATTACHMENT,
            glow::RENDERBUFFER,
            Some(rb),
        );
        Some(rb)
    } else {
        None
    };

    let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
    if status != glow::FRAMEBUFFER_COMPLETE {
        return Err(format!("FBO incompleto: 0x{status:x}"));
    }
    Ok((fbo, color, depth_rbo))
}

/// Custo do readback de CPU (`finish` + `read_pixels`), pra fase A0 do
/// TASKS ("GPU dos cores no Windows"): o diagnóstico `REEMU_PERF` do
/// core-host lê e zera isto uma vez por segundo. Fora do `REEMU_PERF` só
/// acumula (três `Instant::now` por quadro).
pub mod readback_stats {
    use std::sync::Mutex;
    use std::time::Duration;

    /// Totais desde a última leitura.
    #[derive(Debug, Default, Clone, Copy)]
    pub struct ReadbackStats {
        pub frames: u64,
        /// `glFinish`: espera a GPU terminar o quadro.
        pub finish: Duration,
        /// `glReadPixels` síncrono (GPU → CPU) + alocação do buffer.
        pub read: Duration,
        /// Inversão das linhas na CPU.
        pub flip: Duration,
        /// Pior quadro (finish + read + flip).
        pub worst: Duration,
        pub bytes: u64,
    }

    static STATS: Mutex<(ReadbackStats, Duration)> = Mutex::new((
        ReadbackStats {
            frames: 0,
            finish: Duration::ZERO,
            read: Duration::ZERO,
            flip: Duration::ZERO,
            worst: Duration::ZERO,
            bytes: 0,
        },
        Duration::ZERO,
    ));

    /// `glFinish` do quadro; somado ao quadro em andamento até o `read`.
    pub(crate) fn record_finish(d: Duration) {
        let mut g = STATS.lock().unwrap_or_else(|p| p.into_inner());
        g.0.finish += d;
        g.1 = d;
    }

    pub(crate) fn record_read(read: Duration, flip: Duration, bytes: u64) {
        let mut g = STATS.lock().unwrap_or_else(|p| p.into_inner());
        let total = g.1 + read + flip;
        g.1 = Duration::ZERO;
        let s = &mut g.0;
        s.frames += 1;
        s.read += read;
        s.flip += flip;
        s.bytes += bytes;
        s.worst = s.worst.max(total);
    }

    /// Lê e zera. `None` se nenhum quadro passou pelo readback.
    pub fn take() -> Option<ReadbackStats> {
        let mut g = STATS.lock().unwrap_or_else(|p| p.into_inner());
        let s = std::mem::take(&mut g.0);
        (s.frames > 0).then_some(s)
    }
}

/// Versões de OpenGL Core a tentar, da mais alta até a pedida pelo core.
///
/// A WGL_ARB_create_context (registro Khronos) permite devolver, pra um
/// pedido de 3.2 ou mais, "the requested profile of any later version, so
/// long as no features have been removed", mas o driver não é obrigado a
/// subir (o da NVIDIA dá exatamente 3.3 quando se pede 3.3). Cores como o
/// `citra_libretro` pedem 3.3 e usam funções do 4.x, contando com o que o
/// RetroArch faz em `gfx/drivers_context/wgl_ctx.c` (revisão 63537b0):
/// tentar 4.6, 4.5, ... até a versão pedida e ficar com a primeira que o
/// driver criar. Abaixo de 3.2 não existe perfil Core, então só a pedida.
#[cfg_attr(not(windows), allow(dead_code))]
fn core_profile_versions(major: u32, minor: u32) -> Vec<(u32, u32)> {
    const LADDER: [(u32, u32); 9] = [
        (4, 6),
        (4, 5),
        (4, 4),
        (4, 3),
        (4, 2),
        (4, 1),
        (4, 0),
        (3, 3),
        (3, 2),
    ];
    let wanted = (major, minor);
    if wanted < (3, 2) {
        return vec![wanted];
    }
    let mut out: Vec<(u32, u32)> = LADDER.iter().copied().filter(|&v| v >= wanted).collect();
    if !out.contains(&wanted) {
        // versão que a escada não conhece (ex.: 3.4 ou 4.7): tenta ela por último
        out.push(wanted);
    }
    out
}

/// Inverte as linhas de um buffer RGBA8 `w×h` no lugar (GL bottom-left → top-left).
/// Só quando a inversão na GPU não está disponível (ver `read_pixels`).
fn flip_rows_in_place(buf: &mut [u8], w: u32, h: u32) {
    let row = (w * 4) as usize;
    if row == 0 || buf.len() < row * h as usize {
        return;
    }
    let mut tmp = vec![0u8; row];
    for y in 0..(h as usize) / 2 {
        let top = y * row;
        let bot = (h as usize - 1 - y) * row;
        tmp.copy_from_slice(&buf[top..top + row]);
        buf.copy_within(bot..bot + row, top);
        buf[bot..bot + row].copy_from_slice(&tmp);
    }
}

/// Renderiza uma cor sólida num `dma_buf` real (GBM + EGLImage + GL, o mesmo
/// caminho de `try_enable_interop`/`bind_write_slot`/`finish_write_slot` que
/// um core de HW render usa) e devolve o plano já no formato público de
/// `domain` — pra provar, num teste de `reemu-desktop` (o outro lado do
/// interop, o import pelo wgpu em `gpu.rs`), que um `dma_buf` produzido de
/// verdade por este crate importa e amostra certo do lado de lá. Só disponível
/// com a feature `test-fixtures` (mesmo padrão do `testcore_path`).
///
/// O `GlContext` pode ser dropado logo depois — o fd do `dma_buf` exportado
/// (`gbm_bo_get_fd`) é uma referência do kernel independente do `gbm_bo` de
/// origem, então o conteúdo continua válido.
#[cfg(all(unix, feature = "test-fixtures"))]
pub fn render_solid_rgba_to_dmabuf(
    rgba: [u8; 4],
    w: u32,
    h: u32,
) -> Result<(domain::frame_source::DmabufPlaneInfo, Option<i32>), String> {
    render_solid_impl(rgba, w, h, (w, h))
}

/// Como [`render_solid_rgba_to_dmabuf`], mas o buffer (`w`×`h`, o "máximo"
/// do core) fica preto e só o retângulo `rw`×`rh` a partir da origem do GL
/// (viewport (0,0), como um core que desenha menor que o máximo) recebe a
/// cor — pra testar o recorte do lado consumidor.
#[cfg(all(unix, feature = "test-fixtures"))]
pub fn render_rect_rgba_to_dmabuf(
    rgba: [u8; 4],
    w: u32,
    h: u32,
    rw: u32,
    rh: u32,
) -> Result<(domain::frame_source::DmabufPlaneInfo, Option<i32>), String> {
    render_solid_impl(rgba, w, h, (rw, rh))
}

#[cfg(all(unix, feature = "test-fixtures"))]
fn render_solid_impl(
    rgba: [u8; 4],
    w: u32,
    h: u32,
    (rw, rh): (u32, u32),
) -> Result<(domain::frame_source::DmabufPlaneInfo, Option<i32>), String> {
    use std::os::fd::IntoRawFd as _;
    let cfg = GlConfig {
        context_type: sys::RETRO_HW_CONTEXT_OPENGL,
        version_major: 3,
        version_minor: 3,
        depth: false,
        stencil: false,
        bottom_left_origin: false,
    };
    let mut ctx = GlContext::create(&cfg, w, h)?;
    if !ctx.try_enable_interop() {
        return Err("interop dma_buf indisponível nesta máquina".into());
    }
    ctx.bind_write_slot();
    unsafe {
        ctx.gl.disable(glow::SCISSOR_TEST);
        ctx.gl.clear_color(0.0, 0.0, 0.0, 1.0);
        ctx.gl.clear(glow::COLOR_BUFFER_BIT);
        ctx.gl.enable(glow::SCISSOR_TEST);
        ctx.gl.scissor(0, 0, rw as i32, rh as i32);
        ctx.gl.clear_color(
            rgba[0] as f32 / 255.0,
            rgba[1] as f32 / 255.0,
            rgba[2] as f32 / 255.0,
            rgba[3] as f32 / 255.0,
        );
        ctx.gl.clear(glow::COLOR_BUFFER_BIT);
        ctx.gl.disable(glow::SCISSOR_TEST);
    }
    let (_, plane, sync_fd) = ctx
        .finish_write_slot()
        .ok_or("finish_write_slot devolveu None (interop não ativo?)")?;
    let plane = plane.ok_or("1ª entrega do slot deveria mandar o fd (handed=false)")?;
    let sync_fd = sync_fd.map(|f| f.into_raw_fd());
    let info = domain::frame_source::DmabufPlaneInfo {
        fd: plane.fd.into_raw_fd(),
        width: plane.width,
        height: plane.height,
        stride: plane.stride,
        offset: plane.offset,
        modifier: plane.modifier,
        fourcc: plane.fourcc,
    };
    Ok((info, sync_fd))
}

/// Importa um anel do interop GL → Vulkan (B3, Windows) num `GlContext`
/// novo e desenha `rgba` em cada textura dele, uma por quadro, pelo mesmo
/// caminho do core (`bind_write_slot` + o FBO). Devolve o 1º pixel lido de
/// volta em cada quadro. `Err` se o import falhou. Pro teste do app, que
/// tem o lado Vulkan (`gpu/tests.rs`). Feature `test-fixtures`.
#[cfg(all(windows, feature = "test-fixtures"))]
pub fn render_solid_into_interop_offer(
    offer: InteropOffer,
    rgba: [u8; 4],
) -> Result<Vec<[u8; 4]>, String> {
    let cfg = GlConfig {
        context_type: sys::RETRO_HW_CONTEXT_OPENGL_CORE,
        version_major: 3,
        version_minor: 3,
        depth: true,
        stencil: false,
        bottom_left_origin: false,
    };
    let n = offer.images.len();
    let mut ctx = GlContext::create(&cfg, offer.width, offer.height)?;
    *OFFERED_RING.lock().unwrap_or_else(|p| p.into_inner()) = Some(offer);
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        ctx.bind_write_slot();
        if ctx.win_interop.is_none() {
            return Err("o anel não foi importado (ver o log)".into());
        }
        unsafe {
            ctx.gl.viewport(0, 0, 4, 4);
            ctx.gl.clear_color(
                rgba[0] as f32 / 255.0,
                rgba[1] as f32 / 255.0,
                rgba[2] as f32 / 255.0,
                rgba[3] as f32 / 255.0,
            );
            ctx.gl.clear(glow::COLOR_BUFFER_BIT);
        }
        ctx.finish();
        let px = ctx.read_pixels(4, 4);
        out.push([px[0], px[1], px[2], px[3]]);
    }
    Ok(out)
}

/// O lado GL do interop (B4) pro teste do app: um `GlContext` com o anel
/// importado, que desenha uma cor por quadro e entrega o slot ao app
/// (`hand_over_slot`, semáforo `done`). O quadro seguinte no mesmo slot
/// espera o `free` do app. Feature `test-fixtures`.
#[cfg(all(windows, feature = "test-fixtures"))]
pub struct InteropGlProbe {
    ctx: GlContext,
}

#[cfg(all(windows, feature = "test-fixtures"))]
impl InteropGlProbe {
    pub fn new(offer: InteropOffer) -> Result<Self, String> {
        let cfg = GlConfig {
            context_type: sys::RETRO_HW_CONTEXT_OPENGL_CORE,
            version_major: 3,
            version_minor: 3,
            depth: true,
            stencil: false,
            bottom_left_origin: false,
        };
        let ctx = GlContext::create(&cfg, offer.width, offer.height)?;
        *OFFERED_RING.lock().unwrap_or_else(|p| p.into_inner()) = Some(offer);
        Ok(Self { ctx })
    }

    /// Desenha `rgba` no próximo slot e o entrega ao app. Devolve o índice.
    pub fn draw(&mut self, rgba: [u8; 4]) -> Result<u32, String> {
        self.ctx.bind_write_slot();
        if self.ctx.win_interop.is_none() {
            return Err("o anel não foi importado (ver o log)".into());
        }
        unsafe {
            self.ctx.gl.clear_color(
                rgba[0] as f32 / 255.0,
                rgba[1] as f32 / 255.0,
                rgba[2] as f32 / 255.0,
                rgba[3] as f32 / 255.0,
            );
            self.ctx.gl.clear(glow::COLOR_BUFFER_BIT);
        }
        self.ctx
            .hand_over_slot()
            .ok_or_else(|| "hand_over_slot sem slot".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_profile_tries_newest_first_down_to_the_request() {
        assert_eq!(
            core_profile_versions(3, 3),
            vec![
                (4, 6),
                (4, 5),
                (4, 4),
                (4, 3),
                (4, 2),
                (4, 1),
                (4, 0),
                (3, 3)
            ]
        );
        assert_eq!(core_profile_versions(4, 5), vec![(4, 6), (4, 5)]);
        assert_eq!(core_profile_versions(3, 2).last(), Some(&(3, 2)));
        // abaixo de 3.2 não há perfil Core: só a versão pedida
        assert_eq!(core_profile_versions(3, 1), vec![(3, 1)]);
        // versão fora da escada entra por último
        assert_eq!(core_profile_versions(4, 7), vec![(4, 7)]);
    }

    #[test]
    #[ignore = "precisa de EGL em runtime (libEGL + Mesa surfaceless ou $DISPLAY)"]
    fn fbo_clear_and_readback() {
        let cfg = GlConfig {
            context_type: sys::RETRO_HW_CONTEXT_OPENGL,
            version_major: 3,
            version_minor: 3,
            depth: true,
            stencil: false,
            bottom_left_origin: true,
        };
        let mut ctx = GlContext::create(&cfg, 64, 64).expect("criar contexto GL");
        unsafe {
            ctx.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(ctx.fbo));
            ctx.gl.viewport(0, 0, 8, 8);
            ctx.gl.clear_color(0.0, 1.0, 0.0, 1.0);
            ctx.gl
                .clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            // Metade de BAIXO (y 0..4 no GL, origem embaixo) em vermelho.
            ctx.gl.enable(glow::SCISSOR_TEST);
            ctx.gl.scissor(0, 0, 8, 4);
            ctx.gl.clear_color(1.0, 0.0, 0.0, 1.0);
            ctx.gl.clear(glow::COLOR_BUFFER_BIT);
            ctx.gl.disable(glow::SCISSOR_TEST);
            ctx.gl.finish();
        }
        let px = ctx.read_pixels(8, 8);
        // `bottom_left_origin`: a leitura sai com a origem no topo, então a
        // 1ª linha é a de cima (verde) e a última, a de baixo (vermelha).
        // Vale tanto pra inversão na GPU (blit) quanto pra da CPU.
        let row = 8 * 4;
        assert_eq!(&px[0..4], &[0, 255, 0, 255], "linha de cima verde");
        assert_eq!(
            &px[7 * row..7 * row + 4],
            &[255, 0, 0, 255],
            "linha de baixo vermelha"
        );
    }

    /// Core que termina o quadro com o scissor ligado (o Citra 2018 deixa
    /// 240x400) não pode cortar a leitura: o blit da inversão passa pelo
    /// scissor (EXT_framebuffer_blit). Depois da leitura, o scissor volta
    /// como o core deixou.
    #[test]
    #[ignore = "precisa de contexto GL real (WGL no Windows, EGL no Linux)"]
    fn readback_ignores_the_scissor_the_core_left_on() {
        let cfg = GlConfig {
            context_type: sys::RETRO_HW_CONTEXT_OPENGL_CORE,
            version_major: 3,
            version_minor: 3,
            depth: false,
            stencil: false,
            bottom_left_origin: true,
        };
        let mut ctx = GlContext::create(&cfg, 64, 64).expect("criar contexto GL");
        unsafe {
            ctx.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(ctx.fbo));
            ctx.gl.viewport(0, 0, 8, 8);
            ctx.gl.clear_color(0.0, 1.0, 0.0, 1.0);
            ctx.gl.clear(glow::COLOR_BUFFER_BIT);
            // o "core" sai do quadro com um scissor de 2x2 ligado
            ctx.gl.enable(glow::SCISSOR_TEST);
            ctx.gl.scissor(0, 0, 2, 2);
            ctx.gl.finish();
        }
        let px = ctx.read_pixels(8, 8);
        let row = 8 * 4;
        assert_eq!(&px[0..4], &[0, 255, 0, 255], "canto de cima à esquerda");
        assert_eq!(
            &px[7 * row + 7 * 4..7 * row + 8 * 4],
            &[0, 255, 0, 255],
            "canto de baixo à direita"
        );
        unsafe {
            assert!(ctx.gl.is_enabled(glow::SCISSOR_TEST), "scissor devolvido");
            let mut b = [0i32; 4];
            ctx.gl.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut b);
            assert_eq!(b, [0, 0, 2, 2], "caixa do scissor devolvida");
        }
    }

    /// B1 numa GPU real: com `GL_EXT_memory_object`/`GL_EXT_semaphore`, os
    /// UUIDs (EXT_external_objects.txt) vêm preenchidos. Imprime o que leu
    /// pra comparar com o `vk_interop_id` do app (gpu/tests.rs).
    #[cfg(windows)]
    #[test]
    #[ignore = "precisa de GPU com WGL real"]
    fn wgl_interop_caps_read_this_gpu() {
        let cfg = GlConfig {
            context_type: sys::RETRO_HW_CONTEXT_OPENGL_CORE,
            version_major: 3,
            version_minor: 3,
            depth: false,
            stencil: false,
            bottom_left_origin: true,
        };
        let ctx = GlContext::create(&cfg, 16, 16).expect("criar contexto GL");
        let caps = unsafe { wgl::interop_caps(&ctx.gl) };
        eprintln!("GL interop: {caps:?}");
        if caps.memory_object || caps.semaphore {
            assert!(caps.driver_uuid.is_some_and(|u| u != [0; 16]));
            assert!(!caps.device_uuids.is_empty());
            assert!(caps.device_uuids.iter().all(|u| *u != [0; 16]));
        }
    }

    #[test]
    #[ignore = "precisa de EGL em runtime (libEGL + Mesa surfaceless ou $DISPLAY)"]
    fn pbo_readback_delivers_the_previous_frame() {
        let cfg = GlConfig {
            context_type: sys::RETRO_HW_CONTEXT_OPENGL,
            version_major: 3,
            version_minor: 3,
            depth: false,
            stencil: false,
            bottom_left_origin: true,
        };
        let mut ctx = GlContext::create(&cfg, 64, 64).expect("criar contexto GL");
        let paint = |ctx: &GlContext, r: f32, g: f32| unsafe {
            ctx.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(ctx.fbo));
            ctx.gl.viewport(0, 0, 8, 8);
            ctx.gl.clear_color(r, g, 0.0, 1.0);
            ctx.gl.clear(glow::COLOR_BUFFER_BIT);
            // Linha de baixo (y 0 no GL) em azul, pra conferir a orientação.
            ctx.gl.enable(glow::SCISSOR_TEST);
            ctx.gl.scissor(0, 0, 8, 1);
            ctx.gl.clear_color(0.0, 0.0, 1.0, 1.0);
            ctx.gl.clear(glow::COLOR_BUFFER_BIT);
            ctx.gl.disable(glow::SCISSOR_TEST);
        };
        // Quadro 1 (verde): ainda não há anterior.
        paint(&ctx, 0.0, 1.0);
        assert!(matches!(ctx.read_pixels_async(8, 8), Ok(None)));
        // Quadro 2 (vermelho): sai o quadro 1.
        paint(&ctx, 1.0, 0.0);
        let (px, w, h) = ctx
            .read_pixels_async(8, 8)
            .expect("PBO disponível em GL 3.3")
            .expect("quadro anterior");
        assert_eq!((w, h), (8, 8));
        let row = 8 * 4;
        assert_eq!(&px[0..4], &[0, 255, 0, 255], "1ª linha: quadro 1 (verde)");
        assert_eq!(
            &px[7 * row..7 * row + 4],
            &[0, 0, 255, 255],
            "última linha: a de baixo (azul)"
        );
    }

    #[test]
    #[ignore = "precisa de EGL+GBM em hardware real (render node DRM) — interop dma_buf"]
    fn interop_ring_renders_into_dmabuf_backed_texture() {
        let cfg = GlConfig {
            context_type: sys::RETRO_HW_CONTEXT_OPENGL,
            version_major: 3,
            version_minor: 3,
            depth: false,
            stencil: false,
            bottom_left_origin: true,
        };
        let mut ctx = GlContext::create(&cfg, 64, 64).expect("criar contexto GL");
        assert!(
            ctx.try_enable_interop(),
            "interop deveria estar disponível nesta máquina (GBM + EGL_EXT_image_dma_buf_import)"
        );

        // 1º frame no slot 0: clear vermelho, lê de volta a MESMA textura que o
        // dma_buf respalda (bind_write_slot já a deixou como COLOR_ATTACHMENT0)
        // — prova que o driver realmente escreveu no buffer compartilhado, não
        // só numa textura GL comum.
        ctx.bind_write_slot();
        unsafe {
            ctx.gl.clear_color(1.0, 0.0, 0.0, 1.0);
            ctx.gl.clear(glow::COLOR_BUFFER_BIT);
        }
        let (slot0, plane0, _) = ctx.finish_write_slot().expect("slot 0 sempre entrega Some");
        assert_eq!(slot0, 0);
        assert!(
            plane0.is_some(),
            "1ª entrega do slot manda o fd (handed=false)"
        );
        assert_eq!(
            &ctx.read_pixels(8, 8)[0..4],
            &[255, 0, 0, 255],
            "clear vermelho no alvo dma_buf do slot 0"
        );

        // 2º frame: ring de 2 avança pro slot 1.
        ctx.bind_write_slot();
        unsafe {
            ctx.gl.clear_color(0.0, 1.0, 0.0, 1.0);
            ctx.gl.clear(glow::COLOR_BUFFER_BIT);
        }
        let (slot1, plane1, _) = ctx.finish_write_slot().expect("slot 1 entrega Some");
        assert_eq!(slot1, 1);
        assert!(plane1.is_some());

        // 3º frame: RING=2 volta pro slot 0 — reaproveita o MESMO dma_buf já
        // entregue antes, então não manda o fd de novo (`handed=true`).
        ctx.bind_write_slot();
        unsafe {
            ctx.gl.clear_color(0.0, 0.0, 1.0, 1.0);
            ctx.gl.clear(glow::COLOR_BUFFER_BIT);
        }
        let (slot0_again, plane0_again, _) = ctx.finish_write_slot().expect("slot 0 de novo");
        assert_eq!(slot0_again, 0);
        assert!(
            plane0_again.is_none(),
            "2ª vez do MESMO slot não reenvia o fd — já foi entregue (`handed`)"
        );
        assert_eq!(
            &ctx.read_pixels(8, 8)[0..4],
            &[0, 0, 255, 255],
            "clear azul no slot 0 reaproveitado"
        );
    }

    #[test]
    fn flip_rows_swaps_top_bottom() {
        // 1×2, linha 0 = 0xAA, linha 1 = 0xBB
        let mut b = vec![0xAA, 0xAA, 0xAA, 0xAA, 0xBB, 0xBB, 0xBB, 0xBB];
        flip_rows_in_place(&mut b, 1, 2);
        assert_eq!(b, vec![0xBB, 0xBB, 0xBB, 0xBB, 0xAA, 0xAA, 0xAA, 0xAA]);
    }
}
