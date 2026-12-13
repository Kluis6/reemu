//! `DesktopCore`: instância de core carregada. É a `FrameSource` (cada
//! `next_frame` roda um `retro_run`) e guarda a metadata técnica pós-load.

use crate::archive::ExtractedRom;
use crate::ffi_state::{self, CoreGuard};
use crate::gl_context::GlContext;
use crate::raw::RawCore;
use crate::sys;
use crate::vk_frame::VkFrameBridge;
use domain::core_loader::{
    ControllerPortState, CoreRenderRequirements, DiskControlState, LoadedCore, SystemAvInfo,
};
use domain::frame_source::{Frame, FrameMetadata, FrameOrigin, FrameSource, SoftwarePixelFormat};

pub struct DesktopCore {
    raw: RawCore,
    av_info: SystemAvInfo,
    render_reqs: CoreRenderRequirements,
    last_realtime_frame: Option<std::time::Instant>,
    /// O core registrou `SET_AUDIO_CALLBACK` e já recebeu `set_state(true)`.
    audio_callback_enabled: bool,
    /// Depois de um `SET_GEOMETRY`, relê o fps em `retro_get_system_av_info`
    /// (ver `refresh_fps_from_av_info`). Só no Dolphin.
    fps_from_av_info: bool,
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
            audio_callback_enabled: false,
            fps_from_av_info: false,
            gl,
            vk,
            vk_readback: None,
            _extracted: extracted,
            _persistent_rom: persistent_rom,
            _guard: guard,
        }
    }

    /// Liga a releitura do fps depois de `SET_GEOMETRY` (Dolphin).
    pub(crate) fn set_fps_from_av_info(&mut self, on: bool) {
        self.fps_from_av_info = on;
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

    /// Estado atual da bandeja e dos discos registrados pelo core (`None` quando
    /// o core não registrou `SET_DISK_CONTROL_*` ou reportou 0 imagens).
    pub fn disk_state(&self) -> Option<DiskControlState> {
        let cb = ffi_state::lock().as_ref().and_then(|st| st.disk_control)?;
        read_disk_state_from_callbacks(&cb)
    }

    /// Troca para o disco `index` (`0..num_images`) na thread do core seguindo a
    /// sequência oficial do `libretro.h`: abre a bandeja (se fechada), seleciona
    /// `index` e fecha a bandeja.
    pub fn switch_disk(&mut self, index: u32) -> Result<DiskControlState, String> {
        let cb = ffi_state::lock()
            .as_ref()
            .and_then(|st| st.disk_control)
            .ok_or_else(|| "este core não expõe controle de troca de disco".to_string())?;
        switch_disk_with_callbacks(&cb, index)
    }

    /// Portas de controle anunciadas pelo core em `SET_CONTROLLER_INFO` (até 4).
    pub fn controller_ports(&self) -> Vec<ControllerPortState> {
        let guard = ffi_state::lock();
        let Some(st) = guard.as_ref() else {
            return Vec::new();
        };
        st.controller_types
            .iter()
            .enumerate()
            .map(|(idx, choices)| ControllerPortState {
                port: idx as u32,
                current_id: st.port_devices[idx],
                choices: choices.clone(),
            })
            .collect()
    }

    /// Altera o dispositivo emulado na porta `port` (`0..4`) via
    /// `retro_set_controller_port_device`.
    pub fn set_controller_port_device(&mut self, port: u32, device_id: u32) -> bool {
        if port >= 4 {
            return false;
        }
        let allowed = {
            let mut guard = ffi_state::lock();
            let Some(st) = guard.as_mut() else {
                return false;
            };
            let ok = match st.controller_types.get(port as usize) {
                Some(choices) if !choices.is_empty() => {
                    choices.iter().any(|c| c.id == device_id)
                        || device_id == sys::RETRO_DEVICE_NONE
                        || device_id == sys::RETRO_DEVICE_JOYPAD
                }
                _ => device_id == sys::RETRO_DEVICE_NONE || device_id == sys::RETRO_DEVICE_JOYPAD,
            };
            if ok {
                st.port_devices[port as usize] = device_id;
            }
            ok
        };
        if !allowed {
            return false;
        }
        unsafe { (self.raw.set_controller_port_device)(port, device_id) };
        true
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

    /// O Dolphin muda o fps sem `SET_SYSTEM_AV_INFO` e nem sempre manda
    /// `SET_GEOMETRY` junto (em jogos PAL de GameCube, declara 50 Hz no load,
    /// sobe para 59,94 Hz durante o boot e volta a 50 Hz sem mudar a
    /// geometria). No primeiro quadro NTSC ele manda `SET_SYSTEM_AV_INFO` com
    /// 119,88 Hz e depois assenta em 59,94 Hz (`Source/Core/DolphinLibretro/Main.cpp`,
    /// `retro_run`, libretro/dolphin `master`). Como `retro_get_system_av_info`
    /// apenas lê a taxa alvo atual em memória e o `libretro.h` permite
    /// chamá-lo a qualquer hora depois do `retro_load_game`, conferimos ao fim
    /// de cada quadro quando `fps_from_av_info` está ativo. Só o fps é relido:
    /// a taxa de áudio fica a última pedida.
    fn refresh_fps_from_av_info(&mut self) {
        let mut av: sys::retro_system_av_info = unsafe { std::mem::zeroed() };
        unsafe { (self.raw.get_system_av_info)(&mut av) };
        let fps = av.timing.fps;
        if !(fps.is_finite() && fps > 0.0) {
            return;
        }
        let mut g = ffi_state::lock();
        let Some(st) = g.as_mut() else { return };
        let (current, sample_rate) = st
            .av_update
            .unwrap_or((self.av_info.timing.fps, self.av_info.timing.sample_rate));
        if ((fps - current) / current.max(f64::EPSILON)).abs() > 1e-4 {
            log::info!("fps em runtime pelo retro_get_system_av_info: {current:.3} → {fps:.3}");
            st.av_update = Some((fps, sample_rate));
        }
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

    /// `SET_AUDIO_CALLBACK` (libretro.h): o callback "notifica que o
    /// frontend aceita áudio" e o core escreve pelos callbacks normais de
    /// dentro dele; pode ser chamado de qualquer thread. O RetroArch o chama
    /// em laço na thread de áudio; aqui é uma vez por quadro, depois do
    /// `retro_run`, na thread do core. O estado começa desligado: liga com
    /// `set_state(true)` antes da primeira chamada. O PD777 escreve 1/60 s
    /// de amostras por chamada (`CatAudio::present`).
    fn run_audio_callback(&mut self) {
        let registration = ffi_state::lock().as_ref().and_then(|st| st.audio_callback);
        let Some(sys::retro_audio_callback {
            callback: Some(callback),
            set_state,
        }) = registration
        else {
            return;
        };
        // O core volta a chamar o frontend daqui. O lock já foi liberado.
        if !self.audio_callback_enabled {
            self.audio_callback_enabled = true;
            if let Some(set_state) = set_state {
                unsafe { set_state(true) };
            }
        }
        unsafe { callback() };
    }

    /// A pausa não faz parte do tempo que transcorreu dentro do core.
    pub fn reset_frame_time(&mut self) {
        self.last_realtime_frame = None;
    }

    /// Drena atualizações de vibração (`RETRO_ENVIRONMENT_GET_RUMBLE_INTERFACE`)
    /// registradas desde a última chamada: lista de `(port, strong, weak)`.
    pub fn take_rumble_updates(&mut self) -> Vec<(u8, u16, u16)> {
        let mut guard = ffi_state::lock();
        let Some(st) = guard.as_mut() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for port in 0..4 {
            if st.rumble_dirty[port] {
                st.rumble_dirty[port] = false;
                let (strong, weak) = st.rumble_ports[port];
                out.push((port as u8, strong, weak));
            }
        }
        out
    }

    /// Core com HW render (GL, Vulkan ou Direct3D 11/12). Os anéis desses
    /// esperam que todo frame iniciado seja consumido por `next_hw_frame`,
    /// `next_vk_frame` ou `next_d3d_frame`, então o frame headless não vale.
    pub fn renders_in_hardware(&self) -> bool {
        self.gl.is_some() || self.vk.is_some() || self.is_d3d()
    }

    /// Liga ou desliga o modo headless: sem vídeo nem áudio, e o core é avisado
    /// pelo ambiente `GET_AUDIO_VIDEO_ENABLE`. Fica ligado até ser desligado.
    ///
    /// Devolve `true` quando mudou o flag. Devolve `false` e não muda nada
    /// quando o core renderiza por GL, Vulkan ou Direct3D 11/12
    /// (`renders_in_hardware`), que ainda não tem frame headless, e quando não
    /// há estado de core carregado.
    pub fn set_headless(&mut self, on: bool) -> bool {
        if self.renders_in_hardware() {
            return false;
        }
        match ffi_state::lock().as_mut() {
            Some(st) => {
                st.headless = on;
                true
            }
            None => false,
        }
    }

    /// Roda um frame sem produzir vídeo nem áudio, com o `reference` no relógio
    /// do core (como o rewind), e devolve o flag headless ao valor anterior.
    ///
    /// Só para core de software: em core GL, Vulkan ou Direct3D 11/12 devolve
    /// `false` sem rodar frame (`renders_in_hardware`), e também sem estado de
    /// core carregado. Devolve `true` quando rodou.
    pub fn run_headless_frame(&mut self) -> bool {
        if self.renders_in_hardware() {
            static WARNED: std::sync::Once = std::sync::Once::new();
            WARNED.call_once(|| {
                log::warn!(
                    "frame headless ainda não é suportado para cores com HW render (GL, Vulkan ou Direct3D)"
                );
            });
            return false;
        }
        let prev = ffi_state::lock().as_ref().is_some_and(|st| st.headless);
        if !self.set_headless(true) {
            return false;
        }
        // O relógio do core recomeça aqui de propósito: o primeiro frame ao vivo
        // depois da re-simulação recebe `reference` no callback de frame time,
        // não o tempo medido, que levaria junto a duração do rollback. É o que
        // o rewind já faz; os cinco cores verificados não dependem disso.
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
        self.run_audio_callback();
        self.apply_geometry_update();
        if self.fps_from_av_info {
            self.refresh_fps_from_av_info();
        }

        if ffi_state::lock().as_ref().is_some_and(|st| st.headless) {
            return None;
        }
        if self.gl.is_some() {
            return self.next_hw_frame();
        }
        if self.vk.is_some() {
            return self.next_vk_frame();
        }
        if self.is_d3d() {
            return self.next_d3d_frame();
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
    fn is_d3d(&self) -> bool {
        matches!(
            self.render_reqs.render_backend,
            domain::core_loader::RenderBackend::Direct3D11
                | domain::core_loader::RenderBackend::Direct3D12
        )
    }

    /// Quadro Direct3D (plano 24): a cópia saiu no `video_refresh`; aqui a
    /// leitura pela CPU (D3D11: `Map` da staging; D3D12: buffer de leitura)
    /// ou o slot do anel compartilhado (D3D11).
    #[cfg(windows)]
    fn next_d3d_frame(&mut self) -> Option<Frame> {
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
        let frame =
            if self.render_reqs.render_backend == domain::core_loader::RenderBackend::Direct3D12 {
                crate::d3d12_context::read_frame()?
            } else {
                crate::d3d11_context::read_frame()?
            };
        let (origin, w, h) = match frame {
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
    fn next_d3d_frame(&mut self) -> Option<Frame> {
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
            if self.vk.is_some() || self.is_d3d() || self.gl.is_some() {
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

            // Direct3D: o device e o compilador caem depois do `deinit`, com
            // o core já tendo soltado os objetos dele no `context_destroy`
            // (D3D12: depois de esperar a fila, que é nossa).
            #[cfg(windows)]
            if self.is_d3d() {
                if let Some(st) = ffi_state::lock().as_mut() {
                    st.d3d_interface_ptr = None;
                }
                crate::d3d11_context::destroy();
                crate::d3d12_context::destroy();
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

fn call_disk_str(
    f: Option<unsafe extern "C" fn(std::os::raw::c_uint, *mut std::os::raw::c_char, usize) -> bool>,
    index: u32,
) -> Option<String> {
    let f = f?;
    let mut buf = [0u8; 512];
    let ok = unsafe { f(index, buf.as_mut_ptr().cast(), buf.len()) };
    if !ok {
        return None;
    }
    let nul = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    let text = String::from_utf8_lossy(&buf[..nul]).trim().to_string();
    (!text.is_empty()).then_some(text)
}

pub(crate) fn read_disk_state_from_callbacks(
    cb: &sys::retro_disk_control_ext_callback,
) -> Option<DiskControlState> {
    let get_num = cb.get_num_images?;
    let num_images = unsafe { get_num() }.min(64);
    if num_images == 0 {
        return None;
    }
    let ejected = cb.get_eject_state.is_some_and(|f| unsafe { f() });
    let raw_index = cb.get_image_index.map_or(num_images, |f| unsafe { f() });
    let current_index = (raw_index < num_images).then_some(raw_index);
    let mut labels = Vec::with_capacity(num_images as usize);
    for idx in 0..num_images {
        let label = call_disk_str(cb.get_image_label, idx)
            .or_else(|| {
                call_disk_str(cb.get_image_path, idx).and_then(|p| {
                    std::path::Path::new(&p)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                })
            })
            .unwrap_or_default();
        labels.push(label);
    }
    Some(DiskControlState {
        ejected,
        num_images,
        current_index,
        labels,
    })
}

pub(crate) fn switch_disk_with_callbacks(
    cb: &sys::retro_disk_control_ext_callback,
    index: u32,
) -> Result<DiskControlState, String> {
    let (Some(get_num), Some(get_eject), Some(set_eject), Some(set_index)) = (
        cb.get_num_images,
        cb.get_eject_state,
        cb.set_eject_state,
        cb.set_image_index,
    ) else {
        return Err("callbacks incompletos de controle de disco no core".into());
    };
    let num = unsafe { get_num() };
    if num == 0 {
        return Err("nenhuma imagem de disco carregada na sessão".into());
    }
    if index >= num {
        return Err(format!(
            "disco {} fora do intervalo (total: {num})",
            index + 1
        ));
    }
    let was_ejected = unsafe { get_eject() };
    if !was_ejected && !unsafe { set_eject(true) } {
        return Err("o core recusou abrir a bandeja virtual do disco".into());
    }
    if !unsafe { set_index(index) } {
        if !was_ejected {
            let _ = unsafe { set_eject(false) };
        }
        return Err(format!("o core recusou selecionar o disco {}", index + 1));
    }
    if !unsafe { set_eject(false) } {
        return Err("o core recusou fechar a bandeja virtual do disco".into());
    }
    read_disk_state_from_callbacks(cb)
        .ok_or_else(|| "estado de discos indisponível após a troca".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::raw::{c_char, c_uint};
    use std::sync::Mutex;

    struct MockTray {
        ejected: bool,
        index: u32,
        num: u32,
        fail_set_index: Option<u32>,
    }

    static TRAY: Mutex<MockTray> = Mutex::new(MockTray {
        ejected: false,
        index: 0,
        num: 3,
        fail_set_index: None,
    });

    unsafe extern "C" fn mock_set_eject(ejected: bool) -> bool {
        TRAY.lock().unwrap().ejected = ejected;
        true
    }

    unsafe extern "C" fn mock_get_eject() -> bool {
        TRAY.lock().unwrap().ejected
    }

    unsafe extern "C" fn mock_get_index() -> c_uint {
        TRAY.lock().unwrap().index
    }

    unsafe extern "C" fn mock_set_index(index: c_uint) -> bool {
        let mut t = TRAY.lock().unwrap();
        // libretro.h exige bandeja aberta para trocar o índice.
        if !t.ejected || t.fail_set_index == Some(index) {
            return false;
        }
        t.index = index;
        true
    }

    unsafe extern "C" fn mock_get_num() -> c_uint {
        TRAY.lock().unwrap().num
    }

    unsafe extern "C" fn mock_get_label(index: c_uint, out: *mut c_char, len: usize) -> bool {
        if index != 0 || len < 16 {
            return false;
        }
        let s = b"Final Fantasy VII (Disc 1)\0";
        if len < s.len() {
            return false;
        }
        std::ptr::copy_nonoverlapping(s.as_ptr().cast(), out, s.len());
        true
    }

    unsafe extern "C" fn mock_get_path(index: c_uint, out: *mut c_char, len: usize) -> bool {
        if index != 1 {
            return false;
        }
        let s = b"/roms/psx/FF7 - Disc 2.chd\0";
        if len < s.len() {
            return false;
        }
        std::ptr::copy_nonoverlapping(s.as_ptr().cast(), out, s.len());
        true
    }

    fn mock_callbacks() -> sys::retro_disk_control_ext_callback {
        sys::retro_disk_control_ext_callback {
            set_eject_state: Some(mock_set_eject),
            get_eject_state: Some(mock_get_eject),
            get_image_index: Some(mock_get_index),
            set_image_index: Some(mock_set_index),
            get_num_images: Some(mock_get_num),
            replace_image_index: None,
            add_image_index: None,
            set_initial_image: None,
            get_image_path: Some(mock_get_path),
            get_image_label: Some(mock_get_label),
        }
    }

    #[test]
    fn disk_control_reads_labels_and_switches_via_eject_sequence() {
        {
            let mut t = TRAY.lock().unwrap();
            t.ejected = false;
            t.index = 0;
            t.num = 3;
            t.fail_set_index = Some(2);
        }
        let cb = mock_callbacks();
        let initial = read_disk_state_from_callbacks(&cb).expect("estado inicial");
        assert_eq!(initial.num_images, 3);
        assert_eq!(initial.current_index, Some(0));
        assert!(!initial.ejected);
        assert_eq!(
            initial.labels,
            vec![
                "Final Fantasy VII (Disc 1)".to_string(),
                "FF7 - Disc 2".to_string(),
                String::new(),
            ]
        );

        let after = switch_disk_with_callbacks(&cb, 1).expect("troca para disco 2");
        assert_eq!(after.current_index, Some(1));
        assert!(!after.ejected);

        // Falha no índice fecha a bandeja de volta e propaga erro.
        let err = switch_disk_with_callbacks(&cb, 2).expect_err("disco 3 deve falhar");
        assert!(err.contains("disco 3"));
        assert!(!TRAY.lock().unwrap().ejected);
        assert!(switch_disk_with_callbacks(&cb, 9).is_err());
    }
}
