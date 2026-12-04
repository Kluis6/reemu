//! `DesktopCore`: instância de core carregada. É a `FrameSource` (cada
//! `next_frame` roda um `retro_run`) e guarda a metadata técnica pós-load.

use crate::archive::ExtractedRom;
use crate::ffi_state::{self, CoreGuard};
use crate::gl_context::GlContext;
use crate::raw::RawCore;
use crate::sys;
use crate::vk_frame::VkFrameBridge;
use domain::core_loader::{CoreRenderRequirements, LoadedCore, SystemAvInfo};
use domain::frame_source::{Frame, FrameMetadata, FrameOrigin, FrameSource, SoftwarePixelFormat};

pub struct DesktopCore {
    raw: RawCore,
    av_info: SystemAvInfo,
    render_reqs: CoreRenderRequirements,
    last_realtime_frame: Option<std::time::Instant>,
    /// `Some` = core de HW render (GL). O frame sai do FBO deste contexto.
    gl: Option<GlContext>,
    /// `Some` = core de HW render Vulkan (etapa 12). Dono do `VkContext` +
    /// fence ring; `interface.handle` do core aponta pra dentro deste `Box`.
    vk: Option<Box<VkFrameBridge>>,
    /// `Some` = core Vulkan no processo filho (C3): sem compositor no mesmo
    /// device, o quadro sai copiado pra CPU por aqui.
    vk_readback: Option<crate::vk_present::VkReadback>,
    /// ROM extraída de um `.zip` — apagada quando o core é dropado.
    _extracted: Option<ExtractedRom>,
    /// Buffer do jogo com `persistent_data` (`SET_CONTENT_INFO_OVERRIDE`):
    /// "valid until retro_deinit() returns" — o `Drop` chama o deinit antes
    /// de soltar os campos.
    _persistent_rom: Option<Vec<u8>>,
    /// Mantido vivo até o Drop: libera o slot global de "um core por processo".
    _guard: CoreGuard,
}

impl DesktopCore {
    /// Liga o apresentador do processo filho (C3) — ver `vk_readback`.
    pub(crate) fn set_vk_readback(&mut self, rb: crate::vk_present::VkReadback) {
        self.vk_readback = Some(rb);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        raw: RawCore,
        av_info: SystemAvInfo,
        render_reqs: CoreRenderRequirements,
        guard: CoreGuard,
        gl: Option<GlContext>,
        vk: Option<Box<VkFrameBridge>>,
        extracted: Option<ExtractedRom>,
        persistent_rom: Option<Vec<u8>>,
    ) -> Self {
        Self {
            raw,
            av_info,
            render_reqs,
            last_realtime_frame: None,
            gl,
            vk,
            vk_readback: None,
            _extracted: extracted,
            _persistent_rom: persistent_rom,
            _guard: guard,
        }
    }

    /// Frames que o core Vulkan entregou (`set_image` + `set_command_buffers`).
    /// `None` = não é core Vulkan. Diagnóstico — é o que o teste checa.
    pub fn vk_frames_delivered(&self) -> Option<u64> {
        Some(self.vk.as_ref()?.frames_delivered())
    }

    /// Handle de coordenação de slot do HW render Vulkan — o `emu-session` o
    /// clona pra liberar frames descartados. `None` = não é core Vulkan.
    pub fn vk_sync(&self) -> Option<std::sync::Arc<crate::vk_frame::VkFrameSync>> {
        Some(self.vk.as_ref()?.sync())
    }

    /// Devolve o buffer de um frame de software já consumido (copiado pro
    /// anel de IPC, subido pra GPU…): o próximo quadro reusa essa memória em
    /// vez de alocar outra. Opcional — sem isto só aloca como antes.
    pub fn recycle_frame_buffer(&mut self, buf: Vec<u8>) {
        if let Some(st) = ffi_state::lock().as_mut() {
            st.spare_frame = buf;
        }
    }

    /// PCM interleaved (estéreo, i16, na `sample_rate` do core) acumulado
    /// desde a última chamada. Consumido pelo `AudioSink` (etapa 06).
    pub fn drain_audio(&mut self) -> Vec<i16> {
        ffi_state::lock()
            .as_mut()
            // Próximo frame já nasce com a capacidade deste: os callbacks de
            // áudio do core empurram aos pedaços, e um `Vec` vazio (o que o
            // `mem::take` deixava) realocava ~9× por frame até ~1600 amostras.
            .map(|st| {
                let cap = st.audio.capacity();
                std::mem::replace(&mut st.audio, Vec::with_capacity(cap))
            })
            .unwrap_or_default()
    }

    /// Timing novo (`fps`, `sample_rate`) se o core pediu `SET_SYSTEM_AV_INFO`
    /// desde a última chamada. A thread do core reconfigura o pacing e o
    /// resampler de áudio. Também atualiza o `av_info` interno.
    pub fn take_av_update(&mut self) -> Option<domain::core_loader::SystemTiming> {
        let (fps, sample_rate) = ffi_state::lock()
            .as_mut()
            .and_then(|st| st.av_update.take())?;
        self.av_info.timing.fps = fps;
        self.av_info.timing.sample_rate = sample_rate;
        Some(self.av_info.timing)
    }

    /// Marca que um save state deve ser capturado. O loop principal chama
    /// `poll_save_state` logo após o próximo `next_frame` (nunca no meio de
    /// um `retro_run`). Implementação completa do save state é a etapa 08 —
    /// aqui só o ponto de extensão.
    pub fn request_save_state(&self) {
        if let Some(st) = ffi_state::lock().as_mut() {
            st.save_pending = true;
        }
    }

    /// Se há um save pendente, serializa o estado do core e devolve os bytes
    /// (limpando a flag). Deve ser chamado entre frames.
    pub fn poll_save_state(&mut self) -> Option<Vec<u8>> {
        {
            let mut g = ffi_state::lock();
            let st = g.as_mut()?;
            if !st.save_pending {
                return None;
            }
            st.save_pending = false;
        }
        self.serialize_state()
    }

    /// Serializa incondicionalmente (`retro_serialize`). `None` se o core
    /// não suporta.
    pub fn serialize_state(&mut self) -> Option<Vec<u8>> {
        let size = unsafe { (self.raw.serialize_size)() };
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size];
        let ok = unsafe { (self.raw.serialize)(buf.as_mut_ptr().cast(), size) };
        ok.then_some(buf)
    }

    /// Tamanho reportado por `retro_serialize_size` sob contexto de rewind
    /// (`RETRO_SAVESTATE_CONTEXT_RUNAHEAD_SAME_INSTANCE`). `0` quando o core
    /// não suporta ou ainda está iniciando (`MUST_INITIALIZE`).
    pub fn rewind_serialize_size(&mut self) -> usize {
        with_savestate_context(
            sys::RETRO_SAVESTATE_CONTEXT_RUNAHEAD_SAME_INSTANCE,
            || unsafe { (self.raw.serialize_size)() },
        )
    }

    /// Serializa o estado no buffer `out` (já dimensionado com o tamanho
    /// retornado por [`Self::rewind_serialize_size`]) usando o contexto rápido
    /// `RETRO_SAVESTATE_CONTEXT_RUNAHEAD_SAME_INSTANCE`. O contexto volta para
    /// `NORMAL` ao sair.
    pub fn serialize_rewind_into(&mut self, out: &mut [u8]) -> bool {
        if out.is_empty() {
            return false;
        }
        with_savestate_context(
            sys::RETRO_SAVESTATE_CONTEXT_RUNAHEAD_SAME_INSTANCE,
            || unsafe { (self.raw.serialize)(out.as_mut_ptr().cast(), out.len()) },
        )
    }

    /// Restaura um estado do buffer de rewind sob `RUNAHEAD_SAME_INSTANCE`.
    pub fn restore_rewind_state(&mut self, data: &[u8]) -> bool {
        if data.is_empty() {
            return false;
        }
        with_savestate_context(
            sys::RETRO_SAVESTATE_CONTEXT_RUNAHEAD_SAME_INSTANCE,
            || unsafe {
                let _ = (self.raw.serialize_size)();
                (self.raw.unserialize)(data.as_ptr().cast(), data.len())
            },
        )
    }

    /// Troca a lista de cheats: `retro_cheat_reset` ("Reset all the active
    /// cheats to their default disabled state") e um `retro_cheat_set` por
    /// cheat ligado, com a posição na lista como `index`. O core decide se
    /// entende o código; um código que ele não aceita é ignorado por ele.
    pub fn set_cheats(&mut self, cheats: &[domain::cheats::CheatCode]) {
        unsafe { (self.raw.cheat_reset)() };
        for (index, cheat) in cheats.iter().enumerate() {
            if !cheat.enabled {
                continue;
            }
            let Ok(code) = std::ffi::CString::new(cheat.code.trim()) else {
                continue; // `\0` no meio: não dá pra passar ao C
            };
            unsafe { (self.raw.cheat_set)(index as std::os::raw::c_uint, true, code.as_ptr()) };
        }
    }

    /// Restaura um estado previamente serializado (`retro_unserialize`).
    pub fn restore_state(&mut self, data: &[u8]) -> bool {
        // Pergunta o tamanho antes, como o RetroArch: o FB Alpha 2012 só
        // calcula o `state_size` no `retro_serialize_size` e o
        // `retro_unserialize` recusa (`size != state_size`) se ele ainda for
        // 0 — restaurar numa sessão nova, sem ter salvo nela, falhava.
        let _ = unsafe { (self.raw.serialize_size)() };
        unsafe { (self.raw.unserialize)(data.as_ptr().cast(), data.len()) }
    }

    /// Cópia da RAM principal do sistema (`RETRO_MEMORY_SYSTEM_RAM`). `None`
    /// se o core não expõe. Base dos cheats de memória e das conquistas
    /// (docs 16 e 17).
    pub fn system_ram(&self) -> Option<Vec<u8>> {
        let size = unsafe { (self.raw.get_memory_size)(sys::RETRO_MEMORY_SYSTEM_RAM) };
        if size == 0 {
            return None;
        }
        let ptr = unsafe { (self.raw.get_memory_data)(sys::RETRO_MEMORY_SYSTEM_RAM) };
        if ptr.is_null() {
            return None;
        }
        Some(unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), size) }.to_vec())
    }

    /// Ponteiro e tamanho crus de uma região `RETRO_MEMORY_*` no processo do
    /// core (`(null, 0)` quando ausente). Usado pelo `rc_libretro_memory_init`.
    pub fn core_memory_region(&self, id: u32) -> (*mut u8, usize) {
        let size = unsafe { (self.raw.get_memory_size)(id) };
        if size == 0 {
            return (std::ptr::null_mut(), 0);
        }
        let ptr = unsafe { (self.raw.get_memory_data)(id) };
        if ptr.is_null() {
            return (std::ptr::null_mut(), 0);
        }
        (ptr.cast::<u8>(), size)
    }

    /// Descritores registrados pelo core em `RETRO_ENVIRONMENT_SET_MEMORY_MAPS`.
    pub fn memory_descriptors(&self) -> Vec<ffi_state::MemoryDescriptor> {
        ffi_state::memory_descriptors()
    }

    /// Geração atual do mapa `SET_MEMORY_MAPS` deste core.
    pub fn memory_map_generation(&self) -> u64 {
        ffi_state::memory_map_generation()
    }

    /// Caminho da ROM/imagem extraída de um `.zip`/`.7z`, quando houve extração.
    pub fn extracted_rom_path(&self) -> Option<&std::path::Path> {
        self._extracted.as_ref().map(|e| e.path())
    }

    /// Reinicia o sistema emulado (`retro_reset`), exigido ao ativar Hardcore
    /// com um jogo aberto (`RC_CLIENT_EVENT_RESET`).
    pub fn reset_core(&mut self) {
        self.reset_frame_time();
        unsafe { (self.raw.reset)() };
    }

    /// Cópia da save RAM (SRAM de cartucho / battery save) do core. `None` se
    /// o jogo não tem — muitos jogos salvam só via save state.
    pub fn save_ram(&self) -> Option<Vec<u8>> {
        let size = unsafe { (self.raw.get_memory_size)(sys::RETRO_MEMORY_SAVE_RAM) };
        if size == 0 {
            return None;
        }
        let ptr = unsafe { (self.raw.get_memory_data)(sys::RETRO_MEMORY_SAVE_RAM) };
        if ptr.is_null() {
            return None;
        }
        Some(unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), size) }.to_vec())
    }

    /// Escreve `data` na região de save RAM do core. Deve rodar logo após o
    /// load, antes do primeiro `retro_run`. `false` se o tamanho não bate ou
    /// o jogo não tem SRAM.
    pub fn restore_save_ram(&mut self, data: &[u8]) -> bool {
        let size = unsafe { (self.raw.get_memory_size)(sys::RETRO_MEMORY_SAVE_RAM) };
        if size == 0 || size != data.len() {
            return false;
        }
        let ptr = unsafe { (self.raw.get_memory_data)(sys::RETRO_MEMORY_SAVE_RAM) };
        if ptr.is_null() {
            return false;
        }
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.cast::<u8>(), size) };
        true
    }

    /// Aplica a geometria que o core pediu em runtime (ver
    /// `ffi_state::geometry_update`). Chamado depois de cada `retro_run`, que
    /// é onde a libretro permite `SET_GEOMETRY`/`SET_SYSTEM_AV_INFO`.
    fn apply_geometry_update(&mut self) {
        let Some((w, h, ar)) = ffi_state::lock()
            .as_mut()
            .and_then(|st| st.geometry_update.take())
        else {
            return;
        };
        let g = &mut self.av_info.geometry;
        if (g.base_width, g.base_height) != (w, h) || g.aspect_ratio != ar {
            log::info!(
                "geometria em runtime: {}x{} AR {:.3} → {w}x{h} AR {ar:.3}",
                g.base_width,
                g.base_height,
                g.aspect_ratio
            );
        }
        g.base_width = w;
        g.base_height = h;
        g.aspect_ratio = ar;
    }

    fn aspect_ratio(&self, w: u32, h: u32) -> f32 {
        let declared = self.av_info.geometry.aspect_ratio;
        if declared > 0.0 {
            declared
        } else if h > 0 {
            w as f32 / h as f32
        } else {
            1.0
        }
    }
}

struct SavestateContextReset(std::os::raw::c_int);

impl Drop for SavestateContextReset {
    fn drop(&mut self) {
        if let Some(st) = ffi_state::lock().as_mut() {
            st.savestate_context = self.0;
        }
    }
}

fn with_savestate_context<R>(ctx: std::os::raw::c_int, f: impl FnOnce() -> R) -> R {
    let prev = {
        let mut g = ffi_state::lock();
        match g.as_mut() {
            Some(st) => {
                let p = st.savestate_context;
                st.savestate_context = ctx;
                p
            }
            None => sys::RETRO_SAVESTATE_CONTEXT_NORMAL,
        }
    };
    let _reset = SavestateContextReset(prev);
    f()
}

impl FrameSource for DesktopCore {
    fn next_frame(&mut self) -> Option<Frame> {
        self.reset_frame_time();
        self.run_frame(false)
    }
}

impl DesktopCore {
    /// Roda um quadro agendado pelo loop de emulação em tempo real.
    pub fn next_realtime_frame(&mut self) -> Option<Frame> {
        self.run_frame(true)
    }

    /// A pausa não faz parte do tempo que transcorreu dentro do core.
    pub fn reset_frame_time(&mut self) {
        self.last_realtime_frame = None;
    }

    /// Core com HW render (GL, Vulkan ou Direct3D 11). Os anéis desses três
    /// esperam que todo frame iniciado seja consumido por `next_hw_frame`,
    /// `next_vk_frame` ou `next_d3d11_frame`, então o frame headless não vale.
    fn renders_in_hardware(&self) -> bool {
        self.gl.is_some() || self.vk.is_some() || self.is_d3d11()
    }

    /// Liga ou desliga o modo headless: sem vídeo nem áudio, e o core é avisado
    /// pelo ambiente `GET_AUDIO_VIDEO_ENABLE`. Fica ligado até ser desligado.
    /// Não faz nada se não há estado de core carregado.
    ///
    /// Só vale para core de software: devolve `false` e não muda nada quando o
    /// core renderiza por GL, Vulkan ou Direct3D 11 (`renders_in_hardware`).
    pub fn set_headless(&mut self, on: bool) -> bool {
        if self.renders_in_hardware() {
            return false;
        }
        if let Some(st) = ffi_state::lock().as_mut() {
            st.headless = on;
        }
        true
    }

    /// Roda um frame sem produzir vídeo nem áudio, com o `reference` no relógio
    /// do core (como o rewind), e devolve o flag headless ao valor anterior.
    ///
    /// Só para core de software: em core GL, Vulkan ou Direct3D 11 devolve
    /// `false` sem rodar frame (`renders_in_hardware`). Devolve `true` quando rodou.
    pub fn run_headless_frame(&mut self) -> bool {
        if self.renders_in_hardware() {
            static WARNED: std::sync::Once = std::sync::Once::new();
            WARNED.call_once(|| {
                log::warn!(
                    "frame headless ainda não é suportado para cores com HW render (GL, Vulkan ou D3D11)"
                );
            });
            return false;
        }
        let prev = ffi_state::lock().as_ref().is_some_and(|st| st.headless);
        self.set_headless(true);
        self.reset_frame_time();
        let _ = self.run_frame(false);
        self.set_headless(prev);
        true
    }

    fn run_frame(&mut self, realtime: bool) -> Option<Frame> {
        if let Some(gl) = self.gl.as_mut() {
            // Interop: aponta o FBO pro slot de escrita do ring antes do run.
            gl.bind_write_slot();
        }
        if let Some(vk) = &self.vk {
            // Avança o slot em voo antes do `get_sync_index` do core.
            vk.begin_frame();
        }

        let frame_time = ffi_state::lock().as_ref().and_then(|st| st.frame_time);
        if let Some(sys::retro_frame_time_callback {
            callback: Some(callback),
            reference,
        }) = frame_time
        {
            let usec = if realtime {
                let now = std::time::Instant::now();
                self.last_realtime_frame
                    .replace(now)
                    .map_or(reference, |last| {
                        i64::try_from(now.duration_since(last).as_micros()).unwrap_or(i64::MAX)
                    })
            } else {
                reference
            };
            // O core pode voltar a chamar o frontend daqui. O lock já foi liberado.
            unsafe { callback(usec) };
        } else {
            self.reset_frame_time();
        }
        unsafe { (self.raw.run)() };
        self.apply_geometry_update();

        if ffi_state::lock().as_ref().is_some_and(|st| st.headless) {
            return None;
        }
        if self.gl.is_some() {
            return self.next_hw_frame();
        }
        if self.vk.is_some() {
            return self.next_vk_frame();
        }
        if self.is_d3d11() {
            return self.next_d3d11_frame();
        }

        let mut guard = ffi_state::lock();
        let st = guard.as_mut()?;
        if !st.had_new_frame {
            return None; // frame duplicado: compositor mantém o anterior
        }
        st.had_new_frame = false;
        let raw = st.last_frame.take()?;
        let rotation_degrees = st.rotation_degrees;
        drop(guard);

        let ar = self.aspect_ratio(raw.width, raw.height);
        Some(Frame {
            origin: FrameOrigin::SoftwareRawBuffer {
                data: raw.data,
                pitch: raw.pitch,
                format: raw.format,
            },
            metadata: FrameMetadata {
                native_width: raw.width,
                native_height: raw.height,
                aspect_ratio: ar,
                rotation_degrees,
            },
        })
    }
}

impl DesktopCore {
    fn is_d3d11(&self) -> bool {
        self.render_reqs.render_backend == domain::core_loader::RenderBackend::Direct3D11
    }

    /// Quadro D3D11 (Fase 1 do plano 24): a cópia para a staging saiu no
    /// `video_refresh`; aqui o `Map` lê RGBA8 pela CPU.
    #[cfg(windows)]
    fn next_d3d11_frame(&mut self) -> Option<Frame> {
        let rotation_degrees = {
            let mut guard = ffi_state::lock();
            let st = guard.as_mut()?;
            if !st.had_new_frame {
                return None;
            }
            st.had_new_frame = false;
            st.hw_frame.take()?;
            st.rotation_degrees
        };
        let (origin, w, h) = match crate::d3d11_context::read_frame()? {
            crate::d3d11_context::ReadFrame::Rgba(data, w, h) => (
                FrameOrigin::SoftwareRawBuffer {
                    data,
                    pitch: w * 4,
                    format: SoftwarePixelFormat::Rgba8888,
                },
                w,
                h,
            ),
            // Cópia zero: só o índice do slot do anel, como o interop GL (B5).
            crate::d3d11_context::ReadFrame::Slot(slot, w, h) => (
                FrameOrigin::HardwareTexture(Box::new(crate::gl_context::GlInteropHandle::new(
                    slot, false, None, None,
                ))),
                w,
                h,
            ),
        };
        Some(Frame {
            origin,
            metadata: FrameMetadata {
                native_width: w,
                native_height: h,
                aspect_ratio: self.aspect_ratio(w, h),
                rotation_degrees,
            },
        })
    }

    #[cfg(not(windows))]
    fn next_d3d11_frame(&mut self) -> Option<Frame> {
        None
    }

    /// Frame de HW render: interop zero-cópia (`dma_buf` → `HardwareTexture`)
    /// quando ativo, senão readback CPU (`SoftwareRawBuffer` RGBA8).
    fn next_hw_frame(&mut self) -> Option<Frame> {
        let (w, h, rotation_degrees) = {
            let mut guard = ffi_state::lock();
            let st = guard.as_mut()?;
            if !st.had_new_frame {
                return None;
            }
            st.had_new_frame = false;
            let (w, h) = st.hw_frame.take()?;
            (w, h, st.rotation_degrees)
        };
        let ar = self.aspect_ratio(w, h);
        let meta = FrameMetadata {
            native_width: w,
            native_height: h,
            aspect_ratio: ar,
            rotation_degrees,
        };

        let gl = self.gl.as_mut()?;
        // Windows (B5): o core desenhou num slot do anel compartilhado com o
        // Vulkan do app — sinaliza `done` e manda só o índice, sem cópia.
        #[cfg(windows)]
        if gl.win_slot_active() {
            let flip_y = gl.flip_y();
            let slot = gl.hand_over_slot()?;
            return Some(Frame {
                origin: FrameOrigin::HardwareTexture(Box::new(
                    crate::gl_context::GlInteropHandle::new(slot, flip_y, None, None),
                )),
                metadata: meta,
            });
        }
        // Anel ativo mas sem slot livre: este quadro foi em `self.color` e
        // sai pelo readback síncrono (o PBO guardaria um quadro de outro
        // alvo).
        #[cfg(windows)]
        if gl.win_ring_active() {
            gl.finish();
            let data = gl.read_pixels(w, h);
            return Some(Frame {
                origin: FrameOrigin::SoftwareRawBuffer {
                    data,
                    pitch: w * 4,
                    format: domain::frame_source::SoftwarePixelFormat::Rgba8888,
                },
                metadata: meta,
            });
        }
        if gl.interop_active() {
            let flip_y = gl.flip_y();
            let (slot, plane, sync_fd) = gl.finish_write_slot()?;
            return Some(Frame {
                origin: FrameOrigin::HardwareTexture(Box::new(
                    crate::gl_context::GlInteropHandle::new(slot, flip_y, plane, sync_fd),
                )),
                metadata: meta,
            });
        }

        // Readback assíncrono por PBO (tarefa A1): o que sai é o quadro
        // anterior, sem `glFinish`. Sem PBO, o caminho síncrono de antes.
        let (data, w, h) = match gl.read_pixels_async(w, h) {
            Ok(Some(frame)) => frame,
            // 1º quadro: ainda não há anterior pra entregar.
            Ok(None) => return None,
            Err(()) => {
                gl.finish();
                (gl.read_pixels(w, h), w, h)
            }
        };
        let meta = FrameMetadata {
            native_width: w,
            native_height: h,
            aspect_ratio: self.aspect_ratio(w, h),
            rotation_degrees,
        };
        Some(Frame {
            origin: FrameOrigin::SoftwareRawBuffer {
                data,
                pitch: w * 4,
                format: SoftwarePixelFormat::Rgba8888,
            },
            metadata: meta,
        })
    }

    /// Frame de HW render Vulkan (etapa 12). Submete os command buffers que o
    /// core entregou (`set_command_buffers`), espera a GPU (sync conservador),
    /// e devolve a `VkImage` embrulhada num `VulkanImageHandle` — o compositor
    /// faz `texture_from_raw` no MESMO device, sem cópia.
    fn next_vk_frame(&mut self) -> Option<Frame> {
        let (w, h, rotation_degrees) = {
            let mut guard = ffi_state::lock();
            let st = guard.as_mut()?;
            if !st.had_new_frame {
                return None;
            }
            st.had_new_frame = false;
            let (w, h) = st.hw_frame.take()?;
            (w, h, st.rotation_degrees)
        };
        let vk = self.vk.as_ref()?;
        let pending = vk.take_pending()?;
        let sync = vk.sync();
        let ar = self.aspect_ratio(w, h);
        // Processo filho (C3): nós somos o compositor — submete o trabalho do
        // core, copia pra CPU e libera o slot.
        if let Some(rb) = self.vk_readback.as_mut() {
            // SAFETY: `pending` veio deste bridge, na thread do core.
            let out = unsafe { rb.present(&vk.ctx, &pending, w, h) };
            sync.release(pending.sync_index, pending.generation);
            let origin = match out? {
                crate::vk_present::Presented::Rgba(data) => FrameOrigin::SoftwareRawBuffer {
                    data,
                    pitch: w * 4,
                    format: SoftwarePixelFormat::Rgba8888,
                },
                // C3b: só o índice do slot do anel, como o GL (B5).
                #[cfg(windows)]
                crate::vk_present::Presented::Slot(slot) => FrameOrigin::HardwareTexture(Box::new(
                    crate::gl_context::GlInteropHandle::new(slot, false, None, None),
                )),
                #[cfg(not(windows))]
                crate::vk_present::Presented::Slot(_) => return None,
            };
            return Some(Frame {
                origin,
                metadata: FrameMetadata {
                    native_width: w,
                    native_height: h,
                    aspect_ratio: ar,
                    rotation_degrees,
                },
            });
        }
        Some(Frame {
            origin: FrameOrigin::HardwareVulkanImage(Box::new(crate::vk_frame::VkImageFrame::new(
                pending, w, h, sync,
            ))),
            metadata: FrameMetadata {
                native_width: w,
                native_height: h,
                aspect_ratio: ar,
                rotation_degrees,
            },
        })
    }
}

impl LoadedCore for DesktopCore {
    fn system_av_info(&self) -> SystemAvInfo {
        self.av_info
    }

    fn render_requirements(&self) -> CoreRenderRequirements {
        self.render_reqs.clone()
    }
}

impl Drop for DesktopCore {
    fn drop(&mut self) {
        // Sequência de teardown libretro; depois a lib descarrega e o
        // `_guard` zera o estado global.
        unsafe {
            // HW render Vulkan: avisa o core antes de descarregar o jogo, na
            // ordem do RetroArch (`core_unload_game` em `runloop.c` chama
            // `video_driver_free_hw_context` → `context_destroy` antes do
            // `retro_unload_game`). "A callback to be called before the context
            // is destroyed in a controlled way by the frontend" (`libretro.h`).
            // É aqui que o ParaLLEl-RDP do mupen64plus_next encerra o device e
            // as threads dele (`parallel_deinit`); sem isso, no Windows, elas
            // seguiam rodando depois do `FreeLibrary` e o app caía.
            //
            // OpenGL na mesma ordem, com o contexto corrente: o core solta os
            // recursos GL dele aqui. Antes o GL chamava o `context_destroy`
            // depois do `retro_unload_game`, e o SwanStation, que no
            // `context_destroy` troca para o renderizador por software,
            // quebrava com o jogo já descarregado (segfault em 6 de 6 no
            // `--run`; no app, "não saiu em 3s — matando"). Fonte:
            // `core_unload_game` (runloop.c) e `video_driver_free_hw_context`
            // (gfx/video_driver.c) do RetroArch.
            if self.vk.is_some() || self.is_d3d11() || self.gl.is_some() {
                crate::stage::set(crate::stage::Stage::ContextDestroy);
                if let Some(gl) = &self.gl {
                    let _ = gl.make_current();
                }
                let destroy = ffi_state::lock()
                    .as_ref()
                    .and_then(|st| st.hw_render)
                    .and_then(|r| r.context_destroy);
                if let Some(f) = destroy {
                    f();
                }
            }

            crate::stage::set(crate::stage::Stage::UnloadGame);
            (self.raw.unload_game)();

            // O `GlContext` dropa e destrói o contexto (WGL/EGL) depois do
            // `retro_unload_game`, que ainda pode usar o GL.
            crate::stage::set(crate::stage::Stage::GlRelease);
            self.gl = None;

            crate::stage::set(crate::stage::Stage::Deinit);
            (self.raw.deinit)();

            // Direct3D 11: o device e o compilador caem depois do `deinit`,
            // com o core já tendo soltado os objetos dele no `context_destroy`.
            #[cfg(windows)]
            if self.is_d3d11() {
                if let Some(st) = ffi_state::lock().as_mut() {
                    st.d3d_interface_ptr = None;
                }
                crate::d3d11_context::destroy();
            }

            // Core Vulkan no processo filho (C3): o apresentador cai antes do
            // device; o `destroy_device` do core roda com a DLL ainda
            // carregada (o `raw`, 1º campo, a descarrega) e antes de o
            // `VkContext` destruir device e instância.
            self.vk_readback = None;
            if let Some(vk) = self.vk.as_mut() {
                if let Some(f) = vk.ctx.take_core_destroy() {
                    let _ = vk.ctx.device.device_wait_idle();
                    f();
                }
            }
            self.vk = None;
        }
    }
}
