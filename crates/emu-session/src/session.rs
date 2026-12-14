//! `EmuSession`: API pública idêntica à de sempre (`load`/`unload`/
//! `set_paused`/`save_state`/...), mas o core libretro roda num **processo
//! filho descartável** (`reemu-core-host`) em vez de dentro deste processo.
//!
//! Por quê: alguns cores (parallel_n64...) não são re-entrantes — guardam
//! estado global em C que sobrevive ao `dlclose`, então um 2º `retro_init`
//! no MESMO processo derruba o processo inteiro, sem erro visível. Matando o
//! filho e subindo um novo a cada `load`, a re-entrância do core deixa de
//! importar: memória sempre parte limpa. Ver a memória `n64-reload-crash` e
//! `docs/ai-context/02-core-loader-desktop.md`.
//!
//! O `AudioSink` (cpal) continua **neste** processo (não faz sentido recriar
//! o device de áudio a cada troca de core) — o filho manda os samples crus
//! por IPC. `.srm`/save-state ficam com os arquivos aqui também; só os bytes
//! vêm do filho.

mod netplay;

use self::netplay::{end_netplay_with_child, on_netplay_event, prepare_netplay, NetplayState};
pub use self::netplay::{NetplayPrepareArgs, NetplaySink};
use crate::local_core::LocalCore;
use ::netplay::Role;
use core_ipc::{Channel, FrameKind, HwPlaneMeta, PortInput, ToChild, ToParent};
use core_loader_desktop::{AnalogState, RetroPadState};
use domain::audio::AudioSink;
use domain::core_loader::{
    ControllerPortState, CoreId, CoreLoadError, DiskControlState, SystemAvInfo,
};
use domain::core_options::CoreOptionDefinition;
use domain::frame_source::{DmabufPlaneInfo, Frame, FrameOrigin, GpuTextureHandle};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Constrói o `AudioSink` **dentro** da thread supervisora (a `cpal::Stream`
/// é `!Send`). Retorna `None` se o áudio não pôde abrir (o app segue sem
/// som). `SessionConfig.audio_sink = None` = sem áudio (ex: testes).
pub type AudioSinkFactory = Box<dyn FnOnce() -> Option<Box<dyn AudioSink>> + Send>;

pub struct SessionConfig {
    pub cores_dir: PathBuf,
    pub system_dir: PathBuf,
    pub save_dir: PathBuf,
    pub audio_sink: Option<AudioSinkFactory>,
    /// Liga o poll de gamepad físico (`input_desktop::pad_source`) numa thread própria.
    pub enable_gamepad: bool,
}

impl SessionConfig {
    pub fn new(cores_dir: PathBuf, system_dir: PathBuf, save_dir: PathBuf) -> Self {
        Self {
            cores_dir,
            system_dir,
            save_dir,
            audio_sink: None,
            enable_gamepad: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    Idle,
    Running,
    Paused,
}

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error(transparent)]
    Load(#[from] CoreLoadError),
    #[error("a thread de emulação não está respondendo")]
    ThreadDown,
    /// Comando de netplay sem jogo aberto: não há processo filho.
    #[error("nenhum jogo aberto")]
    NoGame,
    /// O filho não mandou o `NetplayLocal` no prazo do `netplay_prepare`.
    #[error(
        "o filho não respondeu ao preparo em {secs} s",
        secs = NETPLAY_PREPARE_TIMEOUT.as_secs()
    )]
    NetplayPrepareTimeout,
    /// O netplay recusou o pedido; o texto diz por quê (o do filho, quando é
    /// dele).
    #[error("{0}")]
    Netplay(String),
}

enum Command {
    Load(
        CoreId,
        String,
        HashMap<String, String>,
        Sender<Result<SystemAvInfo, CoreLoadError>>,
    ),
    Unload(Sender<()>),
    SetPaused(bool, Sender<Result<(), u32>>),
    SaveState(Sender<Option<Vec<u8>>>),
    RestoreState(Vec<u8>, Sender<bool>),
    GetSaveRam(Sender<Option<Vec<u8>>>),
    SetSaveRam(Vec<u8>, Sender<bool>),
    KeyboardEvent {
        down: bool,
        keycode: u32,
        character: u32,
        key_modifiers: u16,
    },
    Pointer {
        x: i16,
        y: i16,
        pressed: bool,
    },
    /// Troca o `AudioSink` em runtime (mudou o device / sample rate nas configs).
    ReloadAudio(AudioSinkFactory, Sender<()>),
    GetCoreOptions(Sender<(Vec<CoreOptionDefinition>, HashMap<String, String>)>),
    SetCoreOption(String, String, Sender<bool>),
    SetCheats(Vec<domain::cheats::CheatCode>, Sender<()>),
    ConfigureRewind(bool, usize, u32, Sender<()>),
    SetRewinding(bool, Sender<()>),
    ClearRewind(Sender<()>),
    // Netplay
    /// `netplay_prepare`: manda o `NetplayPrepare` e espera o `NetplayLocal`.
    NetplayPrepare(
        NetplayPrepareArgs,
        Sender<Result<(String, Vec<String>), SessionError>>,
    ),
    /// Os outros comandos de netplay: o filho não responde, o laço só repassa.
    NetplaySend(Box<ToChild>, Sender<Result<(), SessionError>>),
    /// `kill_child_for_test`: mata o filho sem `Shutdown`.
    KillChildForTest(Sender<()>),
    SetRunAhead(u8, Sender<()>),
    GetDiskState(Sender<Option<DiskControlState>>),
    SwitchDisk(u32, Sender<Result<DiskControlState, String>>),
    GetControllerPorts(Sender<Vec<ControllerPortState>>),
    SetControllerPortDevice(u32, u32, Sender<bool>),
    Shutdown,
}

struct Shared {
    frame_seq: AtomicU64,
    latest_frame: Mutex<Option<Frame>>,
    /// Buffers de quadros software já apresentados, pra reuso no próximo
    /// `FrameReady` — sem isto cada quadro alocava (e liberava) um `Vec` do
    /// tamanho do frame (ver `EmuSession::recycle_frame`).
    spare_bufs: Mutex<Vec<Vec<u8>>>,
    /// Plano `dma_buf` de um slot de interop que veio num quadro descartado
    /// antes de alguém importar (o filho só manda o plano no 1º quadro de
    /// cada slot). Sem isto o slot nunca era importado e os quadros dele
    /// sumiam em silêncio — metade da imagem, ou tela preta. Entregue no
    /// próximo quadro do mesmo slot; esvaziado a cada `Load` (os slots são
    /// do processo filho).
    orphan_planes: Mutex<HashMap<u32, OrphanPlane>>,
    /// B5 (Windows): slots do anel de quadros que foram descartados sem o
    /// app amostrar — o app devolve (`take_dropped_interop_slots`).
    interop_dropped: Arc<Mutex<Vec<u32>>>,
    /// Sinaliza `latest_frame` preenchido — quem apresenta espera nisto em
    /// vez de dormir um tempo fixo (ver `wait_for_frame`).
    frame_ready: Condvar,
    audio: Mutex<Vec<i16>>,
    state: Mutex<SessionState>,
    /// Identificador do core carregado (o que foi passado pra `load`). `None`
    /// quando ocioso. Usado pra validar save states (não portáveis entre cores).
    loaded_core: Mutex<Option<String>>,
    /// `true` = input vai pro jogo; `false` (menu) = a thread de gamepad
    /// solta o RetroPad.
    game_focused: AtomicBool,
    /// Botão de menu do gamepad (`Mode`) foi pressionado — o shell consome.
    menu_requested: AtomicBool,
    /// Sinaliza a thread de gamepad pra encerrar.
    gamepad_stop: AtomicBool,
    /// Estaciona a leitura de controles em segundo plano (bandeja sem jogo/carga que use input).
    gamepad_suspended: AtomicBool,
    gamepad_wake: (Mutex<()>, Condvar),
    /// Eventos brutos capturados pela thread de gamepad em modo de binding —
    /// o shell drena e repassa pro frontend.
    captured_inputs: Mutex<Vec<domain::input::RawInputEvent>>,
    /// Gamepads conectados agora: `(guid_hex, nome)`. Atualizado pela thread
    /// de gamepad; o shell lê pra UI de mapeamento.
    gamepads: Mutex<Vec<(String, String)>>,
    /// Gamepads que conectaram desde o último drain — `(guid_hex, nome)`. O
    /// shell emite cada um pro frontend como `gamepad-connected`.
    gamepad_connected: Mutex<Vec<(String, String)>>,
    /// Guids que desconectaram desde o último drain (`gamepad-disconnected`).
    gamepad_disconnected: Mutex<Vec<String>>,
    /// Pulsos de navegação de menu vindos do gamepad — o shell drena e emite
    /// pro frontend como `menu-nav`.
    nav: Mutex<Vec<input_desktop::NavPulse>>,
    /// PID do processo `reemu-core-host` ativo agora (`None` = ocioso).
    /// Observabilidade/diagnóstico — e a garantia de "processo novo por
    /// load" (o bug de reentrância do N64) é testável a partir disto.
    child_pid: Mutex<Option<u32>>,
    /// Canal do `reemu-core-host` ativo, pra a thread de vídeo mandar o
    /// `DisplayPeriod` direto (sem passar pela thread da sessão, que roda no
    /// próprio ritmo). `Channel` é seguro entre threads (ver `core_ipc`).
    child_channel: Mutex<Option<Channel>>,
    /// Handles crus do `VkDevice` do compositor, publicados pelo shell depois
    /// que o `FrameProcessor` sobe (`EmuSession::attach_vulkan_device`).
    /// `Some` + `REEMU_HW=vulkan` = um core que negocia Vulkan roda
    /// **in-process** (etapa 12 B3b), não no `reemu-core-host`.
    vulkan_shared_device: Mutex<Option<domain::core_loader::VulkanSharedDevice>>,
    /// Modificadores DRM que o Vulkan do app importa — vão no `Load` pro
    /// GBM do interop GL do filho (ver `set_dmabuf_modifiers`).
    dmabuf_modifiers: Mutex<Vec<u64>>,
    /// Identidade/extensões do Vulkan do app pro interop GL → Vulkan no
    /// Windows (B1) — vai no `Load` (ver `set_vk_interop`).
    vk_interop: Mutex<Option<domain::gpu_interop::VkInteropId>>,
    /// Quem aloca o anel do interop GL → Vulkan no Windows (B2) quando o
    /// filho pede — o app (`set_interop_provider`).
    interop_provider: Mutex<Option<InteropProvider>>,
    /// Quem importa o anel D3D11 do filho (`set_d3d11_interop_provider`).
    d3d11_interop_provider: Mutex<Option<D3d11InteropProvider>>,
    /// Fábrica pra cores Vulkan "donos do device" (Beetle PSX HW) — publicada
    /// pelo shell junto do `vulkan_shared_device`. Ver `docs/ai-context/12`
    /// §Beetle (D2/D3).
    vulkan_negotiator: Mutex<Option<domain::core_loader::VulkanDeviceNegotiator>>,
    /// Core Vulkan in-process (etapa 12 B3b/D4). **Dirigido pela thread do
    /// compositor** (o `retro_run` do Beetle submete sozinho na `VkQueue`, que
    /// é a do wgpu — tem que ser a MESMA thread do submit do wgpu). O
    /// `core_loop` só carrega/descarrega e responde comandos; quem chama
    /// `step_vk_local` é o video pump.
    vk_local: Mutex<Option<LocalCore>>,
    /// `true` quando há um `vk_local` carregado (checagem barata sem travar).
    vk_local_active: AtomicBool,
    vk_local_paused: AtomicBool,
    /// Ticks consecutivos com `vk_local` ativo mas sem frame — só pro warn de
    /// diagnóstico em `step_vk_local`.
    vk_local_stall: AtomicU64,
    /// Áudio que o `step_vk_local` (thread do compositor) produziu — o
    /// `core_loop` (dono do `AudioSink` `!Send`) drena isto pro sink.
    vk_local_audio: Mutex<Vec<(Vec<i16>, u32)>>,
    /// Serializa quem submete na `VkQueue` compartilhada: o video pump
    /// (`step_vk_local` + `render_to_surface` do wgpu) e o `core_loop`
    /// (`serialize_state`/`restore_state` — o `retro_serialize` de alguns cores
    /// submete). A `VkQueue` NÃO é sincronizada externamente pelo Vulkan.
    vk_render_gate: Mutex<()>,
    /// Tarefas que têm que rodar na thread que dirige o core Vulkan
    /// in-process (carregar, salvar/restaurar estado, descarregar). Ver
    /// `on_vk_thread`. `(id, tarefa)`.
    vk_jobs: Mutex<std::collections::VecDeque<(u64, VkJob)>>,
    vk_job_seq: AtomicU64,
    /// Alguma thread já chamou `step_vk_local` (o video pump do app; num
    /// teste, a própria thread do teste).
    vk_driver_seen: AtomicBool,
    /// Opções que o core trocou sozinho (`SET_VARIABLE`), `(core, chave,
    /// valor)`, esperando o app guardar (`take_core_set_options`).
    core_set_options: Mutex<Vec<(String, String, String)>>,
    /// Core do `Load` em andamento: o filho manda o `CoreOptionSet` do load
    /// antes do `Loaded`, quando `loaded_core` ainda não foi preenchido.
    loading_core: Mutex<Option<String>>,
    /// Quirks de serialização do core carregado
    /// (`domain::core_loader::serialization_quirk`); 0 sem core.
    serialization_quirks: AtomicU64,
    /// `true` quando o core carregado registrou `RETRO_ENVIRONMENT_SET_KEYBOARD_CALLBACK`.
    keyboard_callback_active: AtomicBool,
    /// Caminho temporário extraído pelo core para arquivos `.zip`/`.7z`.
    extracted_content_path: Mutex<Option<PathBuf>>,
    /// Ouvinte de pedidos HTTP e eventos do RetroAchievements vindos do core.
    ra_sink: Mutex<Option<RaHostSink>>,
    /// Época monotônica da partida atual para descartar respostas HTTP atrasadas
    /// de uma partida já fechada.
    ra_gen: AtomicU64,
    /// Último tick `idle()` do `rcheevos` quando um core Vulkan in-process está pausado.
    ra_last_idle: Mutex<Option<Instant>>,
    /// `true` enquanto o atalho de rewind está segurado na partida atual.
    rewinding: AtomicBool,
    /// Quem recebe os eventos da partida de netplay (`set_netplay_sink`).
    netplay_sink: Mutex<Option<NetplaySink>>,
    /// Há partida de netplay conectada: liga no `Connected`/`Running`, desliga
    /// no `Ended`/`Error` e quando o filho acaba.
    netplay_active: AtomicBool,
    /// O papel do último preparo e o que volta ao filho no fim da partida.
    netplay: Mutex<NetplayState>,
    /// Input só de teste (`push_test_input`), por porta, mesclado ao snapshot
    /// desta sessão. Fica na sessão, e não num estático como os pads: um teste
    /// roda duas sessões no mesmo processo, uma por jogador.
    test_input: Mutex<[PortInput; 4]>,
}

type VkJob = Box<dyn FnOnce() + Send>;
type VkCall<R> = Box<dyn FnOnce() -> R + Send>;

/// Roda `f` na thread que dirige o core Vulkan in-process (a que chama
/// `step_vk_local`), com o portão da `VkQueue` segurado, e devolve o
/// resultado.
///
/// Todas as entradas do core têm que vir da MESMA thread. O libco no Windows
/// troca de contexto com fibers: o `retro_init` do mupen64plus_next guarda a
/// fiber da thread que o chamou (`co_active`) e o `retro_run`,
/// `retro_serialize`/`unserialize` e `retro_unload_game` fazem `co_switch`
/// (`SwitchToFiber`), que só vale numa thread já convertida em fiber
/// ("you must call ConvertThreadToFiber ... before calling SwitchToFiber",
/// learn.microsoft.com, SwitchToFiber). Com o load numa thread e o
/// `retro_run` em outra, o app caía com `STATUS_ACCESS_VIOLATION` dentro do
/// `SwitchToFiber` (2026-10-02, mupen com o ParaLLEl-RDP).
///
/// Sem thread dirigindo (modo canvas, testes que só carregam) ou se ela não
/// pegar a tarefa em 2 s (o pump terminou), roda aqui mesmo.
fn on_vk_thread<R: Send + 'static>(shared: &Shared, f: impl FnOnce() -> R + Send + 'static) -> R {
    let inline = |f: VkCall<R>| {
        let _gate = shared
            .vk_render_gate
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        f()
    };
    if !shared.vk_driver_seen.load(Ordering::Acquire) {
        return inline(Box::new(f));
    }
    let (tx, rx) = mpsc::sync_channel::<R>(1);
    let id = shared.vk_job_seq.fetch_add(1, Ordering::Relaxed);
    let slot: std::sync::Arc<Mutex<Option<VkCall<R>>>> =
        std::sync::Arc::new(Mutex::new(Some(Box::new(f))));
    {
        let slot = std::sync::Arc::clone(&slot);
        shared
            .vk_jobs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push_back((
                id,
                Box::new(move || {
                    let f = slot.lock().unwrap_or_else(|p| p.into_inner()).take();
                    if let Some(f) = f {
                        let _ = tx.send(f());
                    }
                }),
            ));
    }
    match rx.recv_timeout(Duration::from_secs(2)) {
        Ok(r) => r,
        Err(_) => {
            // Ninguém pegou: tira da fila e roda aqui. Se o pump pegou no
            // meio-tempo, a função já saiu do `slot` — espera o resultado.
            shared
                .vk_jobs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .retain(|(j, _)| *j != id);
            let f = slot.lock().unwrap_or_else(|p| p.into_inner()).take();
            match f {
                Some(f) => {
                    log::warn!("tarefa do core Vulkan sem a thread do compositor — rodando aqui");
                    inline(f)
                }
                None => rx.recv().expect("tarefa do core Vulkan perdida"),
            }
        }
    }
}

impl Shared {
    /// Máximo de buffers guardados: um em uso pelo apresentador e um
    /// esperando é o que o pipeline precisa.
    const MAX_SPARE: usize = 2;

    fn recycle(&self, frame: Frame) {
        match frame.origin {
            FrameOrigin::SoftwareRawBuffer { data, .. } => {
                let mut pool = self.spare_bufs.lock().unwrap_or_else(|p| p.into_inner());
                if pool.len() < Self::MAX_SPARE {
                    pool.push(data);
                }
            }
            FrameOrigin::HardwareTexture(handle) => {
                stash_orphan_plane(&self.orphan_planes, handle.as_ref());
            }
            _ => {}
        }
    }

    fn take_spare(&self) -> Option<Vec<u8>> {
        self.spare_bufs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .pop()
    }

    fn set_state(&self, s: SessionState) {
        *self.state.lock().unwrap_or_else(|p| p.into_inner()) = s;
    }
}

pub struct EmuSession {
    tx: Sender<Command>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    gamepad_thread: Option<JoinHandle<()>>,
}

impl EmuSession {
    pub fn spawn(cfg: SessionConfig) -> Self {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Shared {
            frame_seq: AtomicU64::new(0),
            latest_frame: Mutex::new(None),
            spare_bufs: Mutex::new(Vec::new()),
            orphan_planes: Mutex::new(HashMap::new()),
            interop_dropped: Arc::new(Mutex::new(Vec::new())),
            frame_ready: Condvar::new(),
            audio: Mutex::new(Vec::new()),
            state: Mutex::new(SessionState::Idle),
            loaded_core: Mutex::new(None),
            game_focused: AtomicBool::new(true),
            menu_requested: AtomicBool::new(false),
            gamepad_stop: AtomicBool::new(false),
            gamepad_suspended: AtomicBool::new(false),
            gamepad_wake: (Mutex::new(()), Condvar::new()),
            captured_inputs: Mutex::new(Vec::new()),
            gamepads: Mutex::new(Vec::new()),
            gamepad_connected: Mutex::new(Vec::new()),
            gamepad_disconnected: Mutex::new(Vec::new()),
            nav: Mutex::new(Vec::new()),
            child_pid: Mutex::new(None),
            child_channel: Mutex::new(None),
            vulkan_shared_device: Mutex::new(None),
            dmabuf_modifiers: Mutex::new(Vec::new()),
            vk_interop: Mutex::new(None),
            interop_provider: Mutex::new(None),
            d3d11_interop_provider: Mutex::new(None),
            vulkan_negotiator: Mutex::new(None),
            vk_local: Mutex::new(None),
            vk_local_active: AtomicBool::new(false),
            vk_local_paused: AtomicBool::new(false),
            vk_local_stall: AtomicU64::new(0),
            vk_local_audio: Mutex::new(Vec::new()),
            vk_render_gate: Mutex::new(()),
            vk_jobs: Mutex::new(std::collections::VecDeque::new()),
            vk_job_seq: AtomicU64::new(0),
            vk_driver_seen: AtomicBool::new(false),
            core_set_options: Mutex::new(Vec::new()),
            loading_core: Mutex::new(None),
            serialization_quirks: AtomicU64::new(0),
            keyboard_callback_active: AtomicBool::new(false),
            extracted_content_path: Mutex::new(None),
            ra_sink: Mutex::new(None),
            ra_gen: AtomicU64::new(0),
            ra_last_idle: Mutex::new(None),
            rewinding: AtomicBool::new(false),
            netplay_sink: Mutex::new(None),
            netplay_active: AtomicBool::new(false),
            netplay: Mutex::new(NetplayState::default()),
            test_input: Mutex::new([PortInput::default(); 4]),
        });

        let gamepad_thread = cfg.enable_gamepad.then(|| {
            let shared = Arc::clone(&shared);
            std::thread::Builder::new()
                .name("emu-gamepad".into())
                .spawn(move || gamepad_loop(shared))
                .expect("spawn emu-gamepad")
        });

        let thread = {
            let shared = Arc::clone(&shared);
            std::thread::Builder::new()
                .name("emu-core-loop".into())
                .spawn(move || core_loop(cfg, rx, shared))
                .expect("spawn emu-core-loop")
        };
        Self {
            tx,
            shared,
            thread: Some(thread),
            gamepad_thread,
        }
    }

    fn send(&self, cmd: Command) -> Result<(), SessionError> {
        self.tx.send(cmd).map_err(|_| SessionError::ThreadDown)
    }

    fn call<T>(&self, make: impl FnOnce(Sender<T>) -> Command) -> Result<T, SessionError> {
        let (rtx, rrx) = mpsc::channel();
        self.send(make(rtx))?;
        rrx.recv().map_err(|_| SessionError::ThreadDown)
    }

    /// Publica os handles do `VkDevice` do compositor (do
    /// `FrameProcessor::vulkan_shared_device()`). Chamado pelo shell depois que
    /// o `FrameProcessor` sobe. A partir daí, com `REEMU_HW=vulkan`, um core
    /// que negocia Vulkan roda in-process (etapa 12 B3b) em vez de no
    /// `reemu-core-host` — a `VkImage` dele fica no mesmo device do compositor.
    pub fn attach_vulkan_device(&self, device: domain::core_loader::VulkanSharedDevice) {
        *self
            .shared
            .vulkan_shared_device
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(device);
    }

    /// Publica a fábrica pra cores Vulkan "donos do device" (Beetle PSX HW) —
    /// chamada pelo shell junto do `attach_vulkan_device`. Ver
    /// `docs/ai-context/12-vulkan-hw-render-fase2.md` §Beetle.
    /// Modificadores DRM que o Vulkan do app importa pra amostrar
    /// (`FrameProcessor::dmabuf_import_modifiers`). O filho aloca o `dma_buf`
    /// do interop GL só com eles.
    pub fn set_dmabuf_modifiers(&self, mods: Vec<u64>) {
        *self
            .shared
            .dmabuf_modifiers
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = mods;
    }

    /// O que o Vulkan do app oferece pro interop GL → Vulkan no Windows
    /// (`FrameProcessor::vk_interop_id`). O filho compara com o contexto GL
    /// dele e registra se o interop seria possível (B1).
    pub fn set_vk_interop(&self, id: Option<domain::gpu_interop::VkInteropId>) {
        *self
            .shared
            .vk_interop
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = id;
    }

    /// Registra quem aloca o anel do interop GL → Vulkan (B2, Windows): a
    /// função recebe `(largura, altura, pid do filho)` e devolve as imagens
    /// com os handles já duplicados pro filho. Chamada fora das travas da
    /// sessão, na thread que lê os eventos do filho.
    pub fn set_interop_provider(&self, provider: InteropProvider) {
        *self
            .shared
            .interop_provider
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(provider);
    }

    /// Registra quem importa o anel de texturas compartilhadas de um core
    /// Direct3D 11 (cópia zero, Windows). Chamada como o
    /// `set_interop_provider`; um erro deixa o filho na leitura pela CPU.
    pub fn set_d3d11_interop_provider(&self, provider: D3d11InteropProvider) {
        *self
            .shared
            .d3d11_interop_provider
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(provider);
    }

    pub fn attach_vulkan_negotiator(
        &self,
        negotiator: domain::core_loader::VulkanDeviceNegotiator,
    ) {
        *self
            .shared
            .vulkan_negotiator
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(negotiator);
    }

    /// Roda um frame do core Vulkan in-process, SE houver um e não estiver
    /// pausado. **Tem que ser chamado pela thread do compositor** (a mesma que
    /// submete o wgpu) — o `retro_run` de cores como o Beetle submete direto na
    /// `VkQueue` compartilhada, e Vulkan proíbe usar uma queue de duas threads.
    /// O shell chama isto no video pump, antes do submit do wgpu, e usa o
    /// `Frame` devolvido. `None` = não há core Vulkan local / está pausado /
    /// frame duplicado.
    /// Trava o "portão" da `VkQueue` compartilhada. O video pump segura isto
    /// enquanto roda `step_vk_local` + o submit do wgpu (`render_to_surface`);
    /// o `core_loop` pega antes de `serialize_state`/`restore_state` (o
    /// `retro_serialize` de alguns cores submete). Mantém os submits das duas
    /// threads serializados — Vulkan não sincroniza a queue sozinho.
    pub fn lock_vk_queue(&self) -> std::sync::MutexGuard<'_, ()> {
        self.shared
            .vk_render_gate
            .lock()
            .unwrap_or_else(|p| p.into_inner())
    }

    /// Quirks de serialização do core carregado
    /// (`domain::core_loader::serialization_quirk`); 0 sem core ou sem quirks.
    /// O app recusa gravar em disco o estado de core `SINGLE_SESSION`.
    pub fn serialization_quirks(&self) -> u64 {
        self.shared.serialization_quirks.load(Ordering::Acquire)
    }

    /// `true` quando o core carregado registrou `RETRO_ENVIRONMENT_SET_KEYBOARD_CALLBACK`.
    pub fn has_keyboard_callback(&self) -> bool {
        self.shared.keyboard_callback_active.load(Ordering::Acquire)
    }

    /// Encaminha um evento de teclado físico ao core ativo.
    pub fn send_keyboard_event(
        &self,
        down: bool,
        keycode: u32,
        character: u32,
        key_modifiers: u16,
    ) {
        let _ = self.tx.send(Command::KeyboardEvent {
            down,
            keycode,
            character,
            key_modifiers,
        });
    }

    /// Toque na tela (`RETRO_DEVICE_POINTER`) para o core ativo: `x` e `y` em
    /// `[-0x7fff, 0x7fff]` sobre a imagem do jogo (`libretro.h`).
    pub fn send_pointer(&self, x: i16, y: i16, pressed: bool) {
        let _ = self.tx.send(Command::Pointer { x, y, pressed });
    }

    /// Caminho temporário extraído pelo core quando a partida atual abriu um `.zip`/`.7z`.
    pub fn extracted_content_path(&self) -> Option<PathBuf> {
        self.shared
            .extracted_content_path
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Opções que o core trocou sozinho (`RETRO_ENVIRONMENT_SET_VARIABLE`)
    /// desde a última chamada, `(core, chave, valor)`. O app grava como
    /// opção do core, pra valerem nas próximas sessões.
    pub fn take_core_set_options(&self) -> Vec<(String, String, String)> {
        std::mem::take(
            &mut *self
                .shared
                .core_set_options
                .lock()
                .unwrap_or_else(|p| p.into_inner()),
        )
    }

    pub fn step_vk_local(&self) -> Option<Frame> {
        // Esta é a thread que dirige o core: carregar/salvar/descarregar
        // vêm pra cá (`on_vk_thread`). Quem chama já segura o portão da
        // `VkQueue` (`lock_vk_queue`), então as tarefas não o pegam de novo.
        self.shared.vk_driver_seen.store(true, Ordering::Release);
        loop {
            let job = self
                .shared
                .vk_jobs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .pop_front();
            match job {
                Some((_, job)) => job(),
                None => break,
            }
        }
        if !self.shared.vk_local_active.load(Ordering::Acquire) {
            return None;
        }
        if self.shared.vk_local_paused.load(Ordering::Acquire) {
            let should_idle = {
                let mut last = self
                    .shared
                    .ra_last_idle
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                let due = last.is_none_or(|t| t.elapsed() >= Duration::from_millis(100));
                if due {
                    *last = Some(Instant::now());
                }
                due
            };
            if should_idle {
                let drain = self
                    .shared
                    .vk_local
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_mut()
                    .and_then(|lc| lc.idle_ra());
                if let Some(drain) = drain {
                    let gen = self.shared.ra_gen.load(Ordering::Acquire);
                    dispatch_ra_drain(&self.shared, gen, drain);
                }
            }
            return None;
        }
        let mut guard = self
            .shared
            .vk_local
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let lc = guard.as_mut()?;
        lc.apply_input(&session_input(&self.shared));
        let tick = lc.run_frame();
        if let Some(drain) = tick.ra_drain {
            let gen = self.shared.ra_gen.load(Ordering::Acquire);
            dispatch_ra_drain(&self.shared, gen, drain);
        }
        collect_local_core_set_options(&self.shared);
        // Rota local: o core marca o analógico do core-loader (mesmo
        // processo); o poller do controle olha o do pai.
        if core_loader_desktop::analog().is_used() {
            PARENT_ANALOG.mark_used();
        }
        if !tick.audio.is_empty() {
            self.shared
                .vk_local_audio
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push((tick.audio, tick.sample_rate));
        }
        match tick.frame.as_ref() {
            Some(_) => {
                self.shared.vk_local_stall.store(0, Ordering::Relaxed);
                let n = self.shared.frame_seq.fetch_add(1, Ordering::Relaxed);
                if n == 0 {
                    log::info!("etapa 12: 1º frame Vulkan in-process produzido");
                }
            }
            None => {
                // Ativo mas sem frame por muito tempo = o core não está
                // entregando a VkImage (formato de scanout, barrier, etc).
                let n = self.shared.vk_local_stall.fetch_add(1, Ordering::Relaxed);
                if n == 120 {
                    log::warn!(
                        "etapa 12: core Vulkan ativo mas 120 ticks SEM frame — \
                         a VkImage não está chegando no compositor"
                    );
                }
            }
        }
        tick.frame
    }

    /// Carrega e começa a rodar. Bloqueia até o core abrir (ou falhar).
    /// `initial_option_values` são os valores de core options salvos no DB
    /// (o core pede via `GET_VARIABLE` já durante o load, dentro do filho).
    pub fn load(
        &self,
        core_id: &str,
        rom_path: &str,
        initial_option_values: HashMap<String, String>,
    ) -> Result<SystemAvInfo, SessionError> {
        self.call(|reply| {
            Command::Load(
                CoreId(core_id.to_string()),
                rom_path.to_string(),
                initial_option_values,
                reply,
            )
        })?
        .map_err(SessionError::from)
    }

    pub fn unload(&self) -> Result<(), SessionError> {
        self.call(Command::Unload)
    }

    /// Bloqueia até a thread aplicar (round-trip curto, <= 1 frame). Com uma
    /// partida de netplay conectada, o filho faz disto a pausa da partida, a
    /// mesma do `netplay_pause`, que vale nos dois lados, e confirma na hora.
    pub fn set_paused(&self, paused: bool) {
        let _ = self.try_set_paused(paused);
    }

    /// Solicita pausa/retomada respeitando `rc_client_can_pause` no modo Hardcore.
    /// Devolve `Err(frames_remaining)` quando o intervalo anti-pause-spam recusou.
    pub fn try_set_paused(&self, paused: bool) -> Result<(), u32> {
        self.call(|reply| Command::SetPaused(paused, reply))
            .unwrap_or(Ok(()))
    }

    /// Serializa o estado do core (chamado entre frames pela thread).
    pub fn save_state(&self) -> Result<Option<Vec<u8>>, SessionError> {
        self.call(Command::SaveState)
    }

    pub fn restore_state(&self, data: Vec<u8>) -> Result<bool, SessionError> {
        self.call(|reply| Command::RestoreState(data, reply))
    }

    /// Lê a save RAM (bateria) atual do core em execução, se houver.
    pub fn get_save_ram(&self) -> Result<Option<Vec<u8>>, SessionError> {
        self.call(Command::GetSaveRam)
    }

    /// Substitui a save RAM (bateria) do core em execução e atualiza o `.srm`.
    pub fn set_save_ram(&self, data: Vec<u8>) -> Result<bool, SessionError> {
        self.call(|reply| Command::SetSaveRam(data, reply))
    }

    /// Recria o `AudioSink` na thread supervisora (mudança de device/sample
    /// rate nas configs, sem precisar recarregar o jogo).
    pub fn reload_audio(&self, factory: AudioSinkFactory) -> Result<(), SessionError> {
        self.call(|reply| Command::ReloadAudio(factory, reply))
    }

    /// Schema + valores atuais de core options do core carregado agora
    /// (vazio se não há core, ou se ele não declara opções).
    pub fn core_options(&self) -> (Vec<CoreOptionDefinition>, HashMap<String, String>) {
        self.call(Command::GetCoreOptions).unwrap_or_default()
    }

    /// Troca uma opção do core em runtime. `false` se não há core ou a
    /// chave/valor não bate no schema.
    pub fn set_core_option(&self, key: &str, value: &str) -> bool {
        self.call(|reply| Command::SetCoreOption(key.to_string(), value.to_string(), reply))
            .unwrap_or(false)
    }

    /// Registra o receptor de pedidos HTTP e eventos do RetroAchievements.
    pub fn set_ra_sink(&self, sink: RaHostSink) {
        *self
            .shared
            .ra_sink
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(sink);
    }

    /// Inicia o runtime do RetroAchievements na partida aberta agora.
    pub fn init_achievements(&self, cfg: achievements::RaSessionConfig) {
        let session_gen = self.shared.ra_gen.load(Ordering::Acquire);
        if self.shared.vk_local_active.load(Ordering::Acquire) {
            let sh = Arc::clone(&self.shared);
            let drain = on_vk_thread(&self.shared, move || {
                sh.vk_local
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_mut()
                    .map(|lc| lc.init_achievements(cfg))
            });
            if let Some(drain) = drain {
                dispatch_ra_drain(&self.shared, session_gen, drain);
            }
            return;
        }
        if let Some(ch) = self
            .shared
            .child_channel
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            let _ = ch.send(&ToChild::InitAchievements(Box::new(cfg)), &[]);
        }
    }

    /// Entrega a resposta HTTP de um pedido do `rcheevos`, descartando se a
    /// partida já mudou (`session_gen` antigo).
    pub fn deliver_ra_http_response(
        &self,
        session_gen: u64,
        request_id: u64,
        status_code: i32,
        body: Vec<u8>,
    ) {
        if self.shared.ra_gen.load(Ordering::Acquire) != session_gen {
            return;
        }
        if self.shared.vk_local_active.load(Ordering::Acquire) {
            let sh = Arc::clone(&self.shared);
            let id = self.shared.vk_job_seq.fetch_add(1, Ordering::Relaxed);
            self.shared
                .vk_jobs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push_back((
                    id,
                    Box::new(move || {
                        if sh.ra_gen.load(Ordering::Acquire) != session_gen {
                            return;
                        }
                        let drain = sh
                            .vk_local
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_mut()
                            .and_then(|lc| lc.on_ra_http_response(request_id, status_code, &body));
                        if let Some(drain) = drain {
                            dispatch_ra_drain(&sh, session_gen, drain);
                        }
                    }),
                ));
            return;
        }
        if let Some(ch) = self
            .shared
            .child_channel
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            let _ = ch.send(
                &ToChild::RaHttpResponse {
                    request_id,
                    status_code,
                    body,
                },
                &[],
            );
        }
    }

    /// Troca a lista de cheats do jogo carregado (doc 17). Sem jogo, nada.
    pub fn set_cheats(&self, cheats: Vec<domain::cheats::CheatCode>) {
        let _ = self.call(|reply| Command::SetCheats(cheats, reply));
    }

    /// Configura o buffer circular de rewind em RAM da partida atual (doc 17, fase 3).
    pub fn configure_rewind(&self, enabled: bool, budget_bytes: usize, stride: u32) {
        let _ = self.call(|reply| Command::ConfigureRewind(enabled, budget_bytes, stride, reply));
    }

    /// Ativa ou encerra o retrocesso em tempo real, silenciando e limpando o áudio.
    pub fn set_rewinding(&self, active: bool) {
        let _ = self.call(|reply| Command::SetRewinding(active, reply));
    }

    /// Versão não-bloqueante para o loop de atalhos (preserva ordem FIFO no canal).
    pub fn set_rewinding_nonblocking(&self, active: bool) {
        let (rtx, _rrx) = mpsc::channel();
        let _ = self.send(Command::SetRewinding(active, rtx));
    }

    /// Descarta o histórico de rewind em RAM.
    pub fn clear_rewind(&self) {
        let _ = self.call(Command::ClearRewind);
    }

    /// Define quantos quadros especulativos de Run-Ahead (`0..=2`) rodar em cores de software.
    pub fn set_run_ahead_frames(&self, frames: u8) {
        let _ = self.call(|reply| Command::SetRunAhead(frames, reply));
    }

    /// Consulta o estado atual da bandeja e discos do core carregado.
    pub fn disk_state(&self) -> Option<DiskControlState> {
        self.call(Command::GetDiskState).ok().flatten()
    }

    /// Troca para o disco `index` (`0..num_images`) na thread do core.
    pub fn switch_disk(&self, index: u32) -> Result<DiskControlState, String> {
        self.call(|reply| Command::SwitchDisk(index, reply))
            .map_err(|e| e.to_string())?
    }

    /// Lista as portas e subtipos de controle anunciados pelo core carregado.
    pub fn controller_ports(&self) -> Vec<ControllerPortState> {
        self.call(Command::GetControllerPorts).unwrap_or_default()
    }

    /// Altera o dispositivo emulado na porta `port` (`0..4`).
    pub fn set_controller_port_device(&self, port: u32, device_id: u32) -> bool {
        self.call(|reply| Command::SetControllerPortDevice(port, device_id, reply))
            .unwrap_or(false)
    }

    pub fn is_rewinding(&self) -> bool {
        self.shared.rewinding.load(Ordering::Acquire)
    }

    // --- netplay -----------------------------------------------------------

    /// Só para testes. Troca o input de teste da `port` (0 a 3; fora disso,
    /// nada) pelo `input` dado, até a próxima chamada: soltar é mandar
    /// `PortInput::default()`. A sessão mescla esse input ao dos controles
    /// reais (botões por OR, stick de teste fora do centro vence, gatilhos
    /// pelo maior) em cada `Input` que manda ao filho. Na partida o filho usa
    /// a porta 0 como o input local, em qualquer papel.
    #[doc(hidden)]
    pub fn push_test_input(&self, port: usize, input: PortInput) {
        if let Some(slot) = self
            .shared
            .test_input
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get_mut(port)
        {
            *slot = input;
        }
    }

    /// Só para testes. Mata o processo do filho sem `Shutdown` (logo sem
    /// `Bye` na partida), como se ele tivesse caído, e volta depois que o
    /// processo acabou. A sessão segue como segue com um filho que caiu: o
    /// canal fechado não derruba o laço, uma partida em curso continua ativa
    /// deste lado (`netplay_active`), e o próximo `load` ou `unload` limpa a
    /// sessão e, se havia partida, entrega o `Ended { LocalLeft }` ao sink.
    /// Sem filho, nada.
    #[doc(hidden)]
    pub fn kill_child_for_test(&self) {
        let _ = self.call(Command::KillChildForTest);
    }

    pub fn state(&self) -> SessionState {
        *self.shared.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Roteia input pro jogo (`true`) ou segura tudo (`false`, menu). Chamado
    /// pelo `FocusController`.
    pub fn set_game_focused(&self, focused: bool) {
        self.shared.game_focused.store(focused, Ordering::Relaxed);
    }

    /// `true` uma vez se o botão de menu do gamepad foi pressionado desde a
    /// última chamada (o shell abre/fecha o menu).
    pub fn take_menu_request(&self) -> bool {
        self.shared.menu_requested.swap(false, Ordering::Relaxed)
    }

    /// Sinaliza pedido de menu vindo de um controle remoto (TV Bluetooth / Wi-Fi).
    pub fn request_remote_menu(&self) {
        self.shared.menu_requested.store(true, Ordering::Relaxed);
    }

    /// Enfileira um pulso de navegação de menu vindo de um controle remoto.
    pub fn push_remote_nav(&self, pulse: input_desktop::NavPulse) {
        self.shared
            .nav
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(pulse);
    }

    /// Drena os eventos brutos de gamepad capturados em modo de binding
    /// (`input_desktop::capture`). O shell emite cada um pro frontend.
    pub fn take_captured_inputs(&self) -> Vec<domain::input::RawInputEvent> {
        std::mem::take(
            &mut *self
                .shared
                .captured_inputs
                .lock()
                .unwrap_or_else(|p| p.into_inner()),
        )
    }

    /// Drena os pulsos de navegação de menu do gamepad (d-pad/stick/A/B). O
    /// shell emite cada um pro frontend como `menu-nav`.
    pub fn take_nav_pulses(&self) -> Vec<input_desktop::NavPulse> {
        std::mem::take(&mut *self.shared.nav.lock().unwrap_or_else(|p| p.into_inner()))
    }

    /// Gamepads conectados agora: `(guid_hex, nome)`.
    pub fn connected_gamepads(&self) -> Vec<(String, String)> {
        self.shared
            .gamepads
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Drena os gamepads que conectaram desde o último drain. O shell emite
    /// cada um pro frontend como `gamepad-connected` (toast + ícone).
    pub fn take_gamepad_connected(&self) -> Vec<(String, String)> {
        std::mem::take(
            &mut *self
                .shared
                .gamepad_connected
                .lock()
                .unwrap_or_else(|p| p.into_inner()),
        )
    }

    /// Drena os guids que desconectaram desde o último drain
    /// (`gamepad-disconnected`).
    pub fn take_gamepad_disconnected(&self) -> Vec<String> {
        std::mem::take(
            &mut *self
                .shared
                .gamepad_disconnected
                .lock()
                .unwrap_or_else(|p| p.into_inner()),
        )
    }

    /// PID do processo `reemu-core-host` ativo agora (`None` = ocioso).
    /// Cada `load` sobe um processo NOVO (nunca reusa) — é essa garantia que
    /// isola cores não re-entrantes como o parallel_n64; testável comparando
    /// o PID antes/depois de uma troca.
    pub fn debug_child_pid(&self) -> Option<u32> {
        *self
            .shared
            .child_pid
            .lock()
            .unwrap_or_else(|p| p.into_inner())
    }

    /// Período do monitor medido pela thread de vídeo, pro
    /// `reemu-core-host` casar o ritmo (tarefa A4 do TASKS). Mandar uma vez
    /// por segundo. Sem filho ativo, não faz nada.
    pub fn report_display_period(&self, display_period: Duration) {
        let ch = self
            .shared
            .child_channel
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if let Some(ch) = ch {
            let _ = ch.send(
                &ToChild::DisplayPeriod {
                    period_ns: display_period.as_nanos().min(u128::from(u64::MAX)) as u64,
                },
                &[],
            );
        }
    }

    /// Identificador do core carregado (pra validar save states).
    pub fn loaded_core(&self) -> Option<String> {
        self.shared
            .loaded_core
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Contador monotônico de frames produzidos — útil pra medir progresso.
    pub fn frame_seq(&self) -> u64 {
        self.shared.frame_seq.load(Ordering::Relaxed)
    }

    /// Pega (movendo) o frame mais recente ainda não consumido.
    pub fn take_latest_frame(&self) -> Option<Frame> {
        self.shared
            .latest_frame
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
    }

    /// Devolve um quadro já apresentado: o buffer de um quadro software volta
    /// pro pool e o próximo `FrameReady` copia o anel pra dentro dele, sem
    /// alocar. Opcional — quem não devolve só perde o reuso.
    pub fn recycle_frame(&self, frame: Frame) {
        self.shared.recycle(frame);
    }

    /// B5 (Windows): slots do anel cujos quadros foram descartados sem ser
    /// amostrados. O app espera o `done` e sinaliza o `free` de cada um e
    /// depois chama `release_interop_slot`.
    pub fn take_dropped_interop_slots(&self) -> Vec<u32> {
        std::mem::take(
            &mut *self
                .shared
                .interop_dropped
                .lock()
                .unwrap_or_else(|p| p.into_inner()),
        )
    }

    /// B5 (Windows): o `free` do slot já foi submetido no Vulkan — avisa o
    /// filho que ele pode desenhar nesse slot de novo.
    pub fn release_interop_slot(&self, slot: u32) {
        if let Some(ch) = self
            .shared
            .child_channel
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            let _ = ch.send(&ToChild::InteropSlotFree { slot }, &[]);
        }
    }

    /// Bloqueia até existir um frame não consumido ou `timeout` passar — NÃO
    /// o consome (quem apresenta chama `take_latest_frame` depois). Serve pra
    /// o loop de vídeo acordar no instante em que o frame chega, em vez de
    /// dormir um tempo fixo fora de fase com o core (15 ms fixos contra os
    /// 16,67 ms de um core a 60 fps perdiam/repetiam frames).
    pub fn wait_for_frame(&self, timeout: std::time::Duration) {
        let guard = self
            .shared
            .latest_frame
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let _ = self
            .shared
            .frame_ready
            .wait_timeout_while(guard, timeout, |f| f.is_none());
    }

    /// PCM interleaved estéreo acumulado desde o último drain.
    pub fn drain_audio(&self) -> Vec<i16> {
        std::mem::take(&mut *self.shared.audio.lock().unwrap_or_else(|p| p.into_inner()))
    }

    /// Suspende ou retoma o polling continuo de controles fisicos (`emu-gamepad`).
    pub fn set_gamepad_suspended(&self, suspended: bool) {
        let _guard = self
            .shared
            .gamepad_wake
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let prev = self
            .shared
            .gamepad_suspended
            .swap(suspended, Ordering::Release);
        if prev && !suspended {
            self.shared.gamepad_wake.1.notify_all();
        }
    }

    pub fn is_gamepad_suspended(&self) -> bool {
        self.shared.gamepad_suspended.load(Ordering::Acquire)
    }
}

impl Drop for EmuSession {
    fn drop(&mut self) {
        self.shared.gamepad_stop.store(true, Ordering::Release);
        {
            let _guard = self
                .shared
                .gamepad_wake
                .0
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            self.shared.gamepad_wake.1.notify_all();
        }
        let _ = self.tx.send(Command::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        if let Some(t) = self.gamepad_thread.take() {
            let _ = t.join();
        }
    }
}

// --- input: espelho deste processo (o global de verdade é do FILHO) --------

/// Estado do RetroPad deste processo — a thread de gamepad/o teclado do
/// shell escrevem aqui do jeito de sempre; a thread supervisora manda o
/// snapshot pro filho por IPC a cada tick.
static PARENT_PAD: RetroPadState = RetroPadState::new();
static PARENT_ANALOG: AnalogState = AnalogState::new();
/// Teclado num estado À PARTE do controle, combinado por OR no snapshot. No
/// mesmo estado, um soltava os botões do outro: o poller do controle solta o
/// que ele aplicou (ex.: o stick passando pelo limiar de d-pad) e isso
/// derrubava uma seta segurada no teclado — e vice-versa.
static KEYBOARD_PAD: RetroPadState = RetroPadState::new();
/// Analógicos movidos por tecla (setas etc.). No snapshot, um stick do
/// teclado fora do centro vence o do controle.
static KEYBOARD_ANALOG: AnalogState = AnalogState::new();
/// Controles remotos (Bluetooth na TV / Apple TV / Controle Wi-Fi via LAN),
/// combinados em modo híbrido com os controles locais no `snapshot_input()`.
static REMOTE_PAD: RetroPadState = RetroPadState::new();
static REMOTE_ANALOG: AnalogState = AnalogState::new();
/// Controles vindos dos assentos da live (`SeatHost`, portas `0..4`), isolados
/// dos controles locais e do controle Wi-Fi.
static LIVE_SEAT_PAD: RetroPadState = RetroPadState::new();
static LIVE_SEAT_ANALOG: AnalogState = AnalogState::new();
/// Em modo `takeover` (assento na porta 0), silencia os controles locais na
/// porta 0 para o jogo, mantendo os atalhos e o menu do host no shell.
static LOCAL_PORT0_MUTED: AtomicBool = AtomicBool::new(false);
/// Quando este ReEmu está sentado como convidado numa live alheia, mantém
/// `PARENT_PAD` e `KEYBOARD_PAD` ativos mesmo sem jogo local aberto.
static LIVE_SEAT_GUEST_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Estado do RetroPad alimentado pelo controle (thread de gamepad).
pub fn retropad() -> &'static RetroPadState {
    &PARENT_PAD
}

/// Estado do RetroPad alimentado pelo teclado (`input_key` do shell).
pub fn keyboard_pad() -> &'static RetroPadState {
    &KEYBOARD_PAD
}

/// Analógicos alimentados pelo teclado.
pub fn keyboard_analog() -> &'static AnalogState {
    &KEYBOARD_ANALOG
}

/// Estado do RetroPad alimentado por controles remotos (TV / Wi-Fi).
pub fn remote_pad() -> &'static RetroPadState {
    &REMOTE_PAD
}

/// Analógicos e gatilhos alimentados por controles remotos (TV / Wi-Fi).
pub fn remote_analog() -> &'static AnalogState {
    &REMOTE_ANALOG
}

pub fn analog() -> &'static AnalogState {
    &PARENT_ANALOG
}

/// Estado do RetroPad alimentado pelos assentos de uma transmissão ao vivo.
pub fn live_seat_pad() -> &'static RetroPadState {
    &LIVE_SEAT_PAD
}

/// Analógicos e gatilhos alimentados pelos assentos de uma transmissão ao vivo.
pub fn live_seat_analog() -> &'static AnalogState {
    &LIVE_SEAT_ANALOG
}

/// Silencia ou restaura os controles locais do host na porta 0 (modo takeover).
pub fn set_local_port0_muted(muted: bool) {
    LOCAL_PORT0_MUTED.store(muted, Ordering::Release);
}

/// Informa se a porta 0 local do host está silenciada por um takeover.
pub fn is_local_port0_muted() -> bool {
    LOCAL_PORT0_MUTED.load(Ordering::Acquire)
}

type RumbleSinkFn = Arc<dyn Fn(u16, u16) + Send + Sync>;

static LIVE_SEAT_RUMBLE_SINKS: std::sync::LazyLock<Mutex<[Option<RumbleSinkFn>; 4]>> =
    std::sync::LazyLock::new(|| Mutex::new([None, None, None, None]));

/// Bit N = a porta N tem destino de vibração registrado (lido a cada quadro pelo
/// `snapshot_input`, sem passar pela trava dos destinos).
static LIVE_SEAT_RUMBLE_MASK: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Registra ou remove o destino de vibração (host → convidado) de uma porta de assento.
pub fn set_live_seat_rumble_sink(port: usize, sink: Option<RumbleSinkFn>) {
    if port >= 4 {
        return;
    }
    let mut guard = LIVE_SEAT_RUMBLE_SINKS
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let bit = 1u8 << port;
    if sink.is_some() {
        LIVE_SEAT_RUMBLE_MASK.fetch_or(bit, Ordering::AcqRel);
    } else {
        LIVE_SEAT_RUMBLE_MASK.fetch_and(!bit, Ordering::AcqRel);
    }
    guard[port] = sink;
}

fn dispatch_port_rumble(port: usize, strong: u16, weak: u16) {
    if port >= 4 {
        return;
    }
    let sink = {
        let guard = LIVE_SEAT_RUMBLE_SINKS
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        guard[port].clone()
    };
    if let Some(cb) = sink {
        cb(strong, weak);
    }
}

/// Zera uma porta de assento da live e desfaz o mute da porta 0 se `port == 0`.
pub fn clear_live_seat_port(port: usize) {
    if port == 0 {
        LOCAL_PORT0_MUTED.store(false, Ordering::Release);
    }
    LIVE_SEAT_PAD.set_mask(port, 0);
    LIVE_SEAT_ANALOG.set_stick(port, 0, 0, 0);
    LIVE_SEAT_ANALOG.set_stick(port, 1, 0, 0);
    LIVE_SEAT_ANALOG.set_triggers(port, 0, 0);
    set_live_seat_rumble_sink(port, None);
}

/// Zera todas as portas de assento da live e restaura a porta 0 local.
pub fn clear_live_seat_inputs() {
    LOCAL_PORT0_MUTED.store(false, Ordering::Release);
    LIVE_SEAT_PAD.clear();
    LIVE_SEAT_ANALOG.clear();
    for port in 0..4 {
        set_live_seat_rumble_sink(port, None);
    }
}

/// Marca se este ReEmu está enviando controles como convidado de uma live.
pub fn set_live_seat_guest_active(active: bool) {
    let prev = LIVE_SEAT_GUEST_ACTIVE.swap(active, Ordering::AcqRel);
    if prev && !active {
        PARENT_PAD.clear();
        PARENT_ANALOG.clear();
        KEYBOARD_PAD.clear();
        KEYBOARD_ANALOG.clear();
        input_desktop::keymap::release_sticks();
    }
}

/// Informa se este ReEmu está capturando controles como convidado de uma live.
pub fn is_live_seat_guest_active() -> bool {
    LIVE_SEAT_GUEST_ACTIVE.load(Ordering::Acquire)
}

/// Guarda uma opção que o core trocou sozinho, pro app gravar.
fn note_core_set_option(shared: &Shared, key: String, value: String) {
    let core = shared
        .loaded_core
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
        .or_else(|| {
            shared
                .loading_core
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
        });
    if let Some(core) = core {
        shared
            .core_set_options
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((core, key, value));
    }
}

/// Rota in-process: as trocas ficam no estado global do core-loader.
fn collect_local_core_set_options(shared: &Shared) {
    for (key, value) in core_loader_desktop::take_core_set_options() {
        note_core_set_option(shared, key, value);
    }
}

/// O snapshot dos pads do processo com o input de teste desta sessão por
/// cima (`merge_test_input`).
fn session_input(shared: &Shared) -> [PortInput; 4] {
    let mut ports = snapshot_input();
    let test = *shared.test_input.lock().unwrap_or_else(|p| p.into_inner());
    merge_test_input(&mut ports, &test);
    ports
}

/// Mescla o input de teste como o `snapshot_input` mescla os controles
/// remotos: botões por OR, um stick de teste fora do centro vence, gatilhos
/// pelo maior.
fn merge_test_input(ports: &mut [PortInput; 4], test: &[PortInput; 4]) {
    for (port, t) in ports.iter_mut().zip(test) {
        port.joypad_mask |= t.joypad_mask;
        for (stick, ts) in port.sticks.iter_mut().zip(t.sticks) {
            if ts != (0, 0) {
                *stick = ts;
            }
        }
        port.triggers = (
            port.triggers.0.max(t.triggers.0),
            port.triggers.1.max(t.triggers.1),
        );
    }
}

fn snapshot_input() -> [PortInput; 4] {
    let mute_port0 = is_local_port0_muted();
    std::array::from_fn(|port| {
        let local_muted = port == 0 && mute_port0;
        let local_mask = if local_muted {
            0
        } else {
            PARENT_PAD.mask(port) | KEYBOARD_PAD.mask(port) | REMOTE_PAD.mask(port)
        };
        let seat_mask = LIVE_SEAT_PAD.mask(port);
        let seat_sticks = LIVE_SEAT_ANALOG.sticks(port);
        let sticks = if local_muted {
            seat_sticks
        } else {
            let pad = PARENT_ANALOG.sticks(port);
            let kb = KEYBOARD_ANALOG.sticks(port);
            let rem = REMOTE_ANALOG.sticks(port);
            std::array::from_fn(|i| {
                if seat_sticks[i] != (0, 0) {
                    seat_sticks[i]
                } else if kb[i] != (0, 0) {
                    kb[i]
                } else if rem[i] != (0, 0) {
                    rem[i]
                } else {
                    pad[i]
                }
            })
        };
        let seat_trig = LIVE_SEAT_ANALOG.triggers(port);
        let triggers = if local_muted {
            seat_trig
        } else {
            let local = PARENT_ANALOG.triggers(port);
            let rem = REMOTE_ANALOG.triggers(port);
            (
                local.0.max(rem.0).max(seat_trig.0),
                local.1.max(rem.1).max(seat_trig.1),
            )
        };
        PortInput {
            joypad_mask: local_mask | seat_mask,
            sticks,
            triggers,
            rumble: LIVE_SEAT_RUMBLE_MASK.load(Ordering::Acquire) & (1 << port) != 0,
        }
    })
}

type LocalVkRoute = (
    Option<domain::core_loader::VulkanSharedDevice>,
    Option<domain::core_loader::VulkanDeviceNegotiator>,
);

/// Cores que fazem HW render Vulkan e por isso TÊM que rodar in-process (a
/// `VkImage` não cruza a fronteira de processo — no `reemu-core-host` o frame é
/// descartado e a tela fica preta). Casado pelo basename do id/caminho.
/// `parallel_n64` fica de fora de propósito: é o core não re-entrante que essa
/// arquitetura de processo-filho protege — pra ele o Vulkan exige
/// `REEMU_HW=vulkan` explícito.
///
/// O 2º campo é a condição de opção de core pra valer: o
/// `mupen64plus_next` só é Vulkan com o plugin de vídeo `parallel` (o padrão
/// é o GLideN64, OpenGL) — e ele sobe a thread de emulação DENTRO do
/// `retro_load_game`, que já desenha em GL antes do `vulkan_only` rejeitar:
/// tentar in-process com o GLideN64 derrubava o app inteiro (SIGSEGV,
/// 2026-09-25). Flycast e Beetle escolhem o renderizador pela negociação e
/// caem pro filho com segurança.
const VK_CAPABLE_CORES: &[(&str, Option<(&str, &str)>)] = &[
    ("mednafen_psx_hw", None),
    ("beetle_psx_hw", None),
    ("flycast", None),
    (
        "mupen64plus_next",
        Some(("mupen64plus-rdp-plugin", "parallel")),
    ),
    // PPSSPP só com o backend Vulkan escolhido: validado in-process no
    // Windows em 2026-10-02 (60 quadros/s, saves ok). Em `auto`/`opengl`
    // segue pro filho, que roda GL. Sem isto, com `vulkan` ele ia pro filho
    // (que ainda não faz Vulkan, C3) e caía com 0xc0000005 no load.
    ("ppsspp", Some(("ppsspp_backend", "vulkan"))),
    // SwanStation só com o renderizador Vulkan escolhido
    // (`LibretroVulkanHostDisplay` do `libretro/swanstation`); em `Auto`
    // segue OpenGL e em `D3D11` vai ao filho com Direct3D (2026-12-03).
    ("swanstation", Some(("swanstation_GPU_Renderer", "Vulkan"))),
    // ParaLLEl PS2 (`pcsx2_libretro`): `Vulkan` e `paraLLEl-GS` pedem
    // `RETRO_HW_CONTEXT_VULKAN`; em `Auto` ele segue o
    // `GET_PREFERRED_HW_RENDER` (OpenGL fora desta rota). Fonte:
    // `libretro_select_hw_render` em `libretro/main.c` do
    // `libretro/parallel-ps2` (2026-12-03). O `paraLLEl-GS` só negocia pela
    // v2 (`pgs_create_device` devolve false, "We only expect v2 interface",
    // `GSRendererPGS.cpp`), que o filho tem desde 2026-12-03.
    ("pcsx2", Some(("pcsx2_renderer", "Vulkan"))),
    ("pcsx2", Some(("pcsx2_renderer", "paraLLEl-GS"))),
    // ParaLLEl N64 só com o plugin `parallel` (ParaLLEl-RDP): o load chama
    // `retro_init_vulkan` (`libretro/libretro.c` do `libretro/parallel-n64`).
    // Com outro plugin ele sobe GL no load (`GL_IN_LOAD_CORES`).
    ("parallel_n64", Some(("parallel-n64-gfxplugin", "parallel"))),
    // Dolphin só com a escolha explícita (`reemu_renderer=vulkan`): ele
    // submete à fila pelas próprias threads (`lock_queue` trava de verdade,
    // `QueueGate`) e só cria a cadeia de troca com uma superfície no
    // `create_device` (`vk_surface`, janela oculta). Testado em 2026-12-04:
    // 1200 quadros pelo anel em 640×528 (`DolphinLibretro/Vulkan.cpp`).
    ("dolphin", Some((APP_RENDERER_OPTION, "vulkan"))),
    // ParaLLEl DC só com a escolha explícita (`reemu_renderer=vulkan`): por
    // padrão o app responde OpenGL e ele segue no filho em GL. Negocia a v2
    // quando o frontend a tem (`lr_vk_negotiation_interface` em
    // `core/libretro/lr_contexts.c` do `libretro/parallel-dc`, c8a2ec8).
    ("parallel_dc", Some((APP_RENDERER_OPTION, "vulkan"))),
];

/// Cores que vão para a rota Vulkan quando a opção do renderizador não foi
/// mudada ou está num dos valores da lista: o padrão do core é Vulkan, e o
/// app só manda as opções que o usuário mudou (`CoreOptionsRepo::values_for`),
/// então a condição de [`VK_CAPABLE_CORES`] não veria o padrão.
/// - PCEE2: `pcsx2_renderer` tem `vulkan` como padrão
///   (`pcee2-libretro/libretro_core_options.h`, `36de3ed`) e pede
///   `RETRO_HW_CONTEXT_VULKAN` 1.1 com a negociação v2 quando o frontend a
///   tem (`retro_load_game` em `pcee2-libretro/Libretro.cpp`). O
///   `parallel-gs` também é Vulkan e só roda com a v2 (cria instância e
///   device pelo `create_instance`/`create_device2`); passou pelo anel do app
///   em 2026-12-13. `opengl` e `software` ficam fora.
/// - Cemu: `cemu_gpu_api` declara `Vulkan` como padrão
///   (`cemu-libretro/src/libretro/libretro_core_options.h`, `290dd22`), e o
///   core pede `RETRO_HW_CONTEXT_VULKAN` 1.1 com a negociação v2
///   (`retro_load_game` em `src/libretro/CemuLibretro.cpp`). `OpenGL` fica
///   fora: pede OpenGL core 4.5 com contexto compartilhado.
/// - RPCS3: `rpcs3_renderer` declara `vulkan` como padrão
///   (`rpcs3-libretro/libretro_core_options.h`, `3705f6d`), e o core pede
///   `RETRO_HW_CONTEXT_VULKAN` 1.2 com a negociação v1: o renderizador usa a
///   cadeia de troca libretro montada no `create_device` dele
///   (`libretro_core.cpp`). Fora dessa rota o `create_device` não é chamado e
///   ele tenta uma superfície de janela própria (`VK_ERROR_SURFACE_LOST` no
///   boot, 2026-12-13). `opengl` e `null` ficam fora.
/// - Vita3K: `vita3k_backend_renderer` declara `auto`, que segue o
///   `GET_PREFERRED_HW_RENDER` (`libretro_init_hw_render` em
///   `vita3k/libretro/libretro_vita3k.cpp`, `9e0f0fd`): na rota Vulkan o
///   ReEmu responde Vulkan, na OpenGL responde OpenGL. Em Vulkan pede
///   `RETRO_HW_CONTEXT_VULKAN` 1.1 com a negociação v1 e cria o device no
///   `create_device` dela, com as extensões que o memory mapping usa
///   (`VK_KHR_buffer_device_address`); um device do frontend não as tem.
///   `OpenGL` fica fora: pede OpenGL core 4.4.
/// - xemu: `xemu_renderer` declara `vulkan` como padrão
///   (`ui/libretro_core_options.h` de `xemu-libretro`, `5bf7ad7`); é a opção
///   que decide, não o `GET_PREFERRED_HW_RENDER`. Em Vulkan pede 1.3 pelo
///   `get_application_info` e cria o device no `create_device` da
///   negociação v1, com as extensões e features do renderizador dele
///   (`xemu_vk_create_device` em `ui/libretro.c`). `opengl` fica fora: pede
///   OpenGL core 4.0 com `SET_HW_SHARED_CONTEXT`.
/// - Xenia Edge: `xenia_graphics_api` declara `vulkan` como padrão
///   (`libretro/libretro_core_options.h` de `xenia-libretro`, `7835b9e`); a
///   opção decide, não o `GET_PREFERRED_HW_RENDER`. Em Vulkan pede
///   `RETRO_HW_CONTEXT_VULKAN` com a negociação v1, cria o device no
///   `create_device` dela (`xenia_vk_create_device`) e só começa o jogo no
///   `context_reset` (`retro_load_game` em `libretro/libretro.cpp`). `d3d12`
///   fica fora: pede `RETRO_HW_CONTEXT_D3D12`, que o loader recusa fora do
///   `D3D12_BY_OPTION`, e o core encerra o load (roteiro do plano 24).
const VK_BY_DEFAULT_CORES: &[(&str, &str, &[&str])] = &[
    ("pcee2", "pcsx2_renderer", &["vulkan", "parallel-gs"]),
    ("cemu", "cemu_gpu_api", &["Vulkan"]),
    ("rpcs3", "rpcs3_renderer", &["vulkan"]),
    ("vita3k", "vita3k_backend_renderer", &["auto", "Vulkan"]),
    ("xemu", "xemu_renderer", &["vulkan"]),
    ("xenia_edge", "xenia_graphics_api", &["vulkan"]),
];

/// Cores que, sem a opção que escolhe o renderizador Vulkan, sobem OpenGL
/// DENTRO do `retro_load_game` e seguem desenhando mesmo com o
/// `SET_HW_RENDER` recusado — in-process isso derruba o app inteiro, então
/// nunca vão pra rota local sem a opção, nem com `REEMU_HW=vulkan`.
/// - `mupen64plus_next`: GLideN64 é o padrão (SIGSEGV em 2026-09-25).
/// - `parallel_n64`: com `gfxplugin=auto` o `retro_load_game` chama
///   `retro_init_gl()` ("it is assumed it always exists, otherwise fail") —
///   só `parallel` pede `RETRO_HW_CONTEXT_VULKAN` (libretro/parallel-n64,
///   `libretro/libretro.c`: `core_settings_autoselect_gfx_plugin`,
///   `retro_init_vulkan`). App caiu assim em 2026-09-26.
const GL_IN_LOAD_CORES: &[(&str, &str, &str)] = &[
    ("mupen64plus_next", "mupen64plus-rdp-plugin", "parallel"),
    ("parallel_n64", "parallel-n64-gfxplugin", "parallel"),
];

/// O core sobe GL no load com as opções atuais (ver `GL_IN_LOAD_CORES`).
fn gl_in_load(base: &str, options: &HashMap<String, String>) -> bool {
    GL_IN_LOAD_CORES
        .iter()
        .any(|(name, k, v)| base.contains(name) && options.get(*k).is_none_or(|o| o != v))
}

/// Opção do app que escolhe a API dos cores que perguntam ao frontend
/// (`core_catalog::APP_RENDERER_OPTION`; o `emu-session` não depende do
/// catálogo).
const APP_RENDERER_OPTION: &str = "reemu_renderer";

/// O core está na lista E a condição de opção (se houver) bate. A opção
/// do app (`core_catalog::APP_RENDERER_OPTION`) em OpenGL ou Direct3D (11
/// ou 12) tira da rota Vulkan um core que vai para ela por padrão (Flycast).
fn vk_capable(base: &str, options: &HashMap<String, String>) -> bool {
    if options
        .get(APP_RENDERER_OPTION)
        .is_some_and(|v| v == "opengl" || v == "d3d11" || v == "d3d12")
    {
        return false;
    }
    VK_CAPABLE_CORES.iter().any(|(name, cond)| {
        base.contains(name) && cond.is_none_or(|(k, v)| options.get(k).is_some_and(|o| o == v))
    }) || VK_BY_DEFAULT_CORES.iter().any(|(name, k, values)| {
        base.contains(name) && options.get(*k).is_none_or(|o| values.contains(&o.as_str()))
    })
}

/// C3: o core da lista Vulkan (`VK_CAPABLE_CORES`) roda no processo filho,
/// com device próprio, em vez de in-process — o isolamento de processo volta
/// (um crash do core não derruba a interface) e a DLL não é carregada no app
/// (sem o vazamento de TLS medido no `vk_core_tls_leak`). O quadro vem pelo
/// anel compartilhado com o app (C3b) ou, sem ele, copiado pra CPU (C3a).
/// **Padrão no Windows** desde o C3c (2026-10-11); `REEMU_VK_CHILD=0` volta
/// pra rota in-process. No Linux segue opt-in (`REEMU_VK_CHILD=1`): lá o
/// in-process já é zero-cópia e o anel compartilhado é só do Windows.
fn vk_in_child(core_id: &str, options: &HashMap<String, String>) -> bool {
    let env = std::env::var("REEMU_VK_CHILD").map(|v| v.trim().to_ascii_lowercase());
    let wanted = match env.as_deref() {
        Ok("1") | Ok("true") | Ok("on") | Ok("yes") => true,
        Ok("0") | Ok("false") | Ok("off") | Ok("no") => false,
        _ => cfg!(windows),
    };
    let base = core_id.rsplit(['/', '\\']).next().unwrap_or(core_id);
    wanted && vk_capable(base, options)
}

/// Se um core deve rodar in-process (etapa 12): precisa de um caminho de device
/// publicado pelo shell (`attach_vulkan_device` / `attach_vulkan_negotiator`)
/// E ou (a) `REEMU_HW=vulkan` (força qualquer core), ou (b) o core está na
/// lista dos que fazem Vulkan HW render (`VK_CAPABLE_CORES`) — senão um core
/// tipo o `mednafen_psx_hw` configurado pra Vulkan iria pro processo filho e a
/// tela ficaria preta. Se o core acabar não sendo Vulkan, `LocalCore::load`
/// devolve `HwRenderUnsupported` e o loop cai pro filho (+ cache).
///
/// A escolha automática (b) vale no Linux e, desde 2026-10-02, no Windows:
/// lá o flycast derrubava o app (`STATUS_ACCESS_VIOLATION`, 2026-09-25) e o
/// mupen64plus_next também (libco em threads diferentes, `on_vk_thread`).
/// Depois das correções, flycast, Beetle PSX HW e mupen64plus_next com
/// ParaLLEl-RDP passaram no Windows com as camadas de validação e no app
/// (C1). Sem o isolamento do processo filho, um core que quebra leva a
/// interface junto — por isso só os cores da lista, não qualquer um.
fn route_local_device(
    shared: &Shared,
    core_id: &str,
    options: &HashMap<String, String>,
) -> Option<LocalVkRoute> {
    let forced = matches!(
        std::env::var("REEMU_HW")
            .map(|v| v.trim().to_ascii_lowercase())
            .as_deref(),
        Ok("vulkan") | Ok("vk")
    );
    let base = core_id.rsplit(['/', '\\']).next().unwrap_or(core_id);
    let capable = vk_capable(base, options);
    // Nem forçando: core que sobe GL no load in-process derruba o app.
    let unsafe_gl = gl_in_load(base, options);
    let auto = (cfg!(target_os = "linux") || cfg!(windows)) && capable;
    if unsafe_gl || (!forced && !auto) {
        return None;
    }
    let device = *shared
        .vulkan_shared_device
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let negotiator = shared
        .vulkan_negotiator
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    (device.is_some() || negotiator.is_some()).then_some((device, negotiator))
}

fn gamepad_loop(shared: Arc<Shared>) {
    let mut poller = match input_desktop::GamepadPoller::new() {
        Ok(p) => p,
        Err(e) => {
            log::warn!("gamepad indisponível: {e} — só teclado");
            return;
        }
    };
    while !shared.gamepad_stop.load(Ordering::Acquire) {
        if shared.gamepad_suspended.load(Ordering::Acquire) {
            PARENT_PAD.clear();
            KEYBOARD_PAD.clear();
            KEYBOARD_ANALOG.clear();
            input_desktop::keymap::release_sticks();
            let mut guard = shared
                .gamepad_wake
                .0
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            while shared.gamepad_suspended.load(Ordering::Acquire)
                && !shared.gamepad_stop.load(Ordering::Acquire)
            {
                guard = shared
                    .gamepad_wake
                    .1
                    .wait(guard)
                    .unwrap_or_else(|p| p.into_inner());
            }
            if shared.gamepad_stop.load(Ordering::Acquire) {
                break;
            }
        }
        let outcome = poller.poll(&PARENT_PAD, &PARENT_ANALOG);
        if outcome.menu_pressed {
            shared.menu_requested.store(true, Ordering::Relaxed);
        }
        if !outcome.captured.is_empty() {
            shared
                .captured_inputs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .extend(outcome.captured);
        }
        if !outcome.nav.is_empty() && !is_live_seat_guest_active() {
            shared
                .nav
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .extend(outcome.nav);
        }
        {
            let mut g = shared.gamepads.lock().unwrap_or_else(|p| p.into_inner());
            if *g != outcome.gamepads {
                *g = outcome.gamepads;
            }
        }
        if !outcome.connected.is_empty() {
            shared
                .gamepad_connected
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .extend(outcome.connected);
        }
        if !outcome.disconnected.is_empty() {
            shared
                .gamepad_disconnected
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .extend(outcome.disconnected);
        }
        if !shared.game_focused.load(Ordering::Relaxed) && !is_live_seat_guest_active() {
            // no menu, nada de input de jogo
            PARENT_PAD.clear();
            KEYBOARD_PAD.clear();
            KEYBOARD_ANALOG.clear();
            input_desktop::keymap::release_sticks();
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

// --- processo filho ----------------------------------------------------

/// Acha o binário irmão `reemu-core-host` a partir do executável atual.
/// `cargo test` roda de `target/debug/deps/`, o bin do workspace fica 1
/// nível acima; `cargo tauri dev`/produção já ficam no mesmo nível.
/// Nome do binário do processo filho, com a extensão certa por plataforma
/// (`.exe` no Windows — sem isto, `core_host_path` nunca achava nada lá).
fn core_host_bin_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "reemu-core-host.exe"
    } else {
        "reemu-core-host"
    }
}

fn core_host_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let name = core_host_bin_name();

    // Dev / instalação Windows: o `resource_dir` do Tauri é a MESMA pasta
    // do executável lá (ver docs.rs/tauri `PathResolver::resource_dir`) —
    // sobe até 2 níveis a partir dele.
    let mut dir = exe.parent()?.to_path_buf();
    for _ in 0..2 {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        dir = dir.parent()?.to_path_buf();
    }

    // Linux empacotado (.deb/AppImage): o `resource_dir` do Tauri fica em
    // `/usr/lib/<productName>` (ou `${APPDIR}/usr/lib/<productName>` dentro
    // do AppImage) — NÃO ao lado do executável (`/usr/bin/reemu-desktop`) e
    // NÃO no nome do binário: é o `productName` do tauri.conf.json ("ReEmu"),
    // confirmado empacotando um .deb/.AppImage real e inspecionando o
    // conteúdo (`dpkg-deb -c` / `--appimage-extract`). Replica a mesma
    // convenção sem precisar de `AppHandle` aqui (este crate não depende de
    // Tauri, mantém a regra de dependência hexagonal).
    if cfg!(target_os = "linux") {
        const PRODUCT_NAME: &str = "ReEmu";
        if let Ok(appdir) = std::env::var("APPDIR") {
            let candidate = PathBuf::from(appdir)
                .join("usr/lib")
                .join(PRODUCT_NAME)
                .join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        let candidate = PathBuf::from("/usr/lib").join(PRODUCT_NAME).join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    None
}

/// Uma mensagem `ToParent` + os fds (`SCM_RIGHTS`) que vieram junto dela —
/// memfd do anel no `Loaded`; dma_buf e/ou fence `sync_file` num
/// `FrameReady` de interop. Repassado inteiro pra quem consome, pra nunca perder um fd só
/// porque o consumidor não olhou pra ele na hora certa.
struct InboundEvent {
    msg: ToParent,
    fds: Vec<core_ipc::InlineHandle>,
}

struct ChildProc {
    child: std::process::Child,
    channel: Channel,
    reader: Option<JoinHandle<()>>,
}

impl ChildProc {
    /// `env`: variáveis extras pro filho — o `GLIBC_TUNABLES` de pilha
    /// executável, quando o core pede (`core_loader_desktop::exec_stack_env`),
    /// e a pasta pessoal própria do core que grava nela
    /// (`core_loader_desktop::core_home_env`).
    fn spawn(
        env: Vec<(&'static str, std::ffi::OsString)>,
    ) -> Result<(Self, Receiver<InboundEvent>), String> {
        let exe = core_host_path().ok_or_else(|| {
            "binário reemu-core-host não encontrado ao lado do executável".to_string()
        })?;
        let (parent_ch, child_ch) = Channel::pair().map_err(|e| format!("socketpair: {e}"))?;
        child_ch
            .clear_cloexec()
            .map_err(|e| format!("clear CLOEXEC: {e}"))?;
        #[cfg(debug_assertions)]
        child_ch.assert_inheritable();
        let fd_num = child_ch.as_raw_fd();
        let mut cmd = std::process::Command::new(exe);
        cmd.arg("--fd").arg(fd_num.to_string());
        cmd.envs(env);
        // O `reemu-core-host` é programa de console; aberto pelo app instalado
        // (subsistema "windows", sem console), o Windows criava uma janela de
        // terminal pra ele a cada jogo. `CREATE_NO_WINDOW` (0x08000000, "Process
        // Creation Flags" na documentação do Win32) roda sem janela; stdout/
        // stderr herdados continuam indo pro terminal do `tauri dev`.
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let child = cmd
            .spawn()
            .map_err(|e| format!("spawn reemu-core-host: {e}"))?;
        // O processo filho já herdou o fd no fork; nossa cópia do lado dele
        // não serve mais pra nada.
        drop(child_ch);

        let (etx, erx) = mpsc::channel::<InboundEvent>();
        let reader_channel = parent_ch.clone();
        let reader = std::thread::Builder::new()
            .name("emu-core-host-reader".into())
            .spawn(move || {
                let mut errs = 0u32;
                loop {
                    match reader_channel.recv::<ToParent>() {
                        Ok(Some((msg, fds))) => {
                            errs = 0;
                            if etx.send(InboundEvent { msg, fds }).is_err() {
                                break;
                            }
                        }
                        Ok(None) => break, // filho fechou o canal
                        Err(e) => {
                            // Uma mensagem ruim (ex.: save state grande demais
                            // pro canal) não deve matar a sessão — registra e
                            // segue. Só desiste se vier erro atrás de erro.
                            log::warn!("canal IPC com o core-host: {e}");
                            errs += 1;
                            if errs >= 16 {
                                log::error!(
                                    "core-host: 16 erros seguidos no canal — encerrando leitura"
                                );
                                break;
                            }
                        }
                    }
                }
            })
            .expect("spawn emu-core-host-reader");

        Ok((
            Self {
                child,
                channel: parent_ch,
                reader: Some(reader),
            },
            erx,
        ))
    }

    /// Mata incondicionalmente — é a garantia estrutural contra cores não
    /// re-entrantes (parallel_n64...): o próximo `Load` sempre sobe um
    /// processo NOVO, nunca reusa este.
    /// Encerra o filho. Primeiro pede pra ele sair sozinho: no `Shutdown` o
    /// laço do `reemu-core-host` termina e o `DesktopCore` chama
    /// `retro_unload_game` e `retro_deinit`, a ordem que o `libretro.h`
    /// pede antes de descarregar o core. Cores como o flycast gravam os
    /// próprios arquivos aí (VMU e a flash do Dreamcast). Antes o processo
    /// morria no mesmo instante do `Shutdown` e esses arquivos nunca eram
    /// gravados por inteiro (2026-10-02). Se o filho não sair em
    /// `SHUTDOWN_GRACE` (core travado no teardown), mata.
    fn kill(mut self) {
        const SHUTDOWN_GRACE: Duration = Duration::from_secs(3);
        let _ = self.channel.send(&ToChild::Shutdown, &[]);
        let deadline = Instant::now() + SHUTDOWN_GRACE;
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                _ => {
                    log::warn!(
                        "reemu-core-host não saiu em {SHUTDOWN_GRACE:?} depois do Shutdown — matando"
                    );
                    let _ = self.child.kill();
                    break;
                }
            }
        }
        let _ = self.child.wait();
        if let Some(r) = self.reader.take() {
            let _ = r.join();
        }
    }
}

/// Bloqueia até achar um evento que bate no `extract`, processando (via
/// `handle_event`) qualquer coisa "fire and forget" (frame/áudio/log) que
/// vier no meio — nunca dropa um `FrameReady` só porque o supervisor está
/// esperando a resposta de outra coisa. `None` = timeout ou o filho morreu.
fn wait_for_reply<T>(
    erx: &Receiver<InboundEvent>,
    timeout: Duration,
    shared: &Shared,
    sink: &mut Option<Box<dyn AudioSink>>,
    ring: &mut Option<core_ipc::FrameRing>,
    mut extract: impl FnMut(InboundEvent) -> Result<T, InboundEvent>,
) -> Option<T> {
    let deadline = Instant::now() + timeout;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return None;
        }
        let ev = erx.recv_timeout(remaining).ok()?;
        match extract(ev) {
            Ok(value) => return Some(value),
            Err(ev) => handle_event(ev, shared, sink, ring),
        }
    }
}

/// Processa um evento "fire and forget" do filho: frame novo publica em
/// `shared.latest_frame`, áudio vai pro sink (ou pro buffer sem sink), o
/// resto é log. Respostas de round-trip (`Loaded`, `*Result`, ...) nunca
/// chegam aqui — `wait_for_reply` as intercepta antes.
fn handle_event(
    ev: InboundEvent,
    shared: &Shared,
    sink: &mut Option<Box<dyn AudioSink>>,
    ring: &mut Option<core_ipc::FrameRing>,
) {
    match ev.msg {
        ToParent::FrameReady { slot, meta, kind } => {
            let spare = match kind {
                FrameKind::Software { .. } => shared.take_spare(),
                FrameKind::Hardware { .. } => None,
            };
            if let Some(frame) = reconstruct_frame(
                ring.as_ref(),
                slot,
                meta,
                kind,
                ev.fds,
                spare,
                &shared.orphan_planes,
                Some(&shared.interop_dropped),
            ) {
                shared.frame_seq.fetch_add(1, Ordering::Relaxed);
                let replaced = shared
                    .latest_frame
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .replace(frame);
                shared.frame_ready.notify_all();
                // Quadro que chegou antes do anterior ser apresentado: o
                // buffer do anterior volta pro pool (fora do lock).
                if let Some(old) = replaced {
                    shared.recycle(old);
                }
            }
        }
        ToParent::AudioBatch {
            samples,
            sample_rate,
        } => {
            if shared.rewinding.load(Ordering::Acquire) {
                return;
            }
            match sink.as_mut() {
                Some(s) => s.push_samples(&samples, sample_rate),
                None => shared
                    .audio
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .extend_from_slice(&samples),
            }
        }
        ToParent::Rumble { port, strong, weak } => {
            dispatch_port_rumble(port as usize, strong, weak);
        }
        ToParent::AvInfoChanged { fps, sample_rate } => {
            log::info!(
                "timing atualizado em runtime: fps={fps:.3} sample_rate={sample_rate:.0} Hz"
            );
        }
        ToParent::SaveRamRestored(Some(true)) => log::info!("save RAM restaurada"),
        ToParent::SaveRamRestored(Some(false)) => {
            log::warn!("save RAM ignorada (tamanho não bate)")
        }
        ToParent::SaveRamRestored(None) => {}
        ToParent::Warn(msg) => log::warn!("core-host: {msg}"),
        ToParent::InteropRequest {
            max_w,
            max_h,
            vulkan,
        } => answer_interop_request(shared, max_w, max_h, vulkan),
        ToParent::D3d11InteropRequest {
            width,
            height,
            format,
            handles,
            ready_fences,
            free_fences,
        } => answer_d3d11_interop_request(
            shared,
            D3d11Share {
                width,
                height,
                format,
                handles,
                ready_fences,
                free_fences,
            },
        ),
        ToParent::AnalogUsed => PARENT_ANALOG.mark_used(),
        ToParent::KeyboardCallbackActive(active) => {
            shared
                .keyboard_callback_active
                .store(active, Ordering::Release);
        }
        ToParent::CoreOptionSet { key, value } => {
            if shared.netplay_active.load(Ordering::Acquire) {
                // Na partida o core roda com as opções do host (o convidado as
                // recebe no handshake e volta às suas no fim): nada disto é
                // escolha do jogador, e o app não guarda. Vale também no host,
                // de propósito: o portão não olha o papel, e assim a partida
                // não muda as opções guardadas de nenhum dos dois lados.
                log::info!("core trocou a opção '{key}' para '{value}' na partida; não guardada");
            } else {
                log::info!("core trocou a opção '{key}' para '{value}'");
                note_core_set_option(shared, key, value);
            }
        }
        ToParent::SerializationQuirks(quirks) => {
            if quirks != 0 {
                log::info!("core: quirks de serialização 0x{quirks:x}");
            }
            shared.serialization_quirks.store(quirks, Ordering::Release);
        }
        ToParent::ExtractedContentPath(path) => {
            *shared
                .extracted_content_path
                .lock()
                .unwrap_or_else(|p| p.into_inner()) = path;
        }
        ToParent::RaHttpRequest(req) => {
            emit_ra_message(
                shared,
                RaHostMessage::HttpRequest {
                    session_gen: shared.ra_gen.load(Ordering::Acquire),
                    req,
                },
            );
        }
        ToParent::RaGameLoaded(snapshot) => {
            emit_ra_message(
                shared,
                RaHostMessage::GameLoaded {
                    session_gen: shared.ra_gen.load(Ordering::Acquire),
                    snapshot: *snapshot,
                },
            );
        }
        ToParent::RaEvent(event) => {
            emit_ra_message(
                shared,
                RaHostMessage::Event {
                    session_gen: shared.ra_gen.load(Ordering::Acquire),
                    event: *event,
                },
            );
        }
        ToParent::RaSessionInactive => {
            emit_ra_message(
                shared,
                RaHostMessage::SessionInactive {
                    session_gen: shared.ra_gen.load(Ordering::Acquire),
                },
            );
        }
        ToParent::NetplayLocal { .. } => {
            log::warn!("netplay: NetplayLocal sem um netplay_prepare esperando; descartado");
        }
        ToParent::NetplayEvent(event) => on_netplay_event(shared, sink, event),
        other => log::debug!("evento do core-host fora de um round-trip: {other:?}"),
    }
}

/// Mensagens vindas do runtime de conquistas do core para o processo principal.
pub enum RaHostMessage {
    HttpRequest {
        session_gen: u64,
        req: achievements::OutboundHttpRequest,
    },
    GameLoaded {
        session_gen: u64,
        snapshot: achievements::RaLoadedSnapshot,
    },
    Event {
        session_gen: u64,
        event: achievements::AchievementEvent,
    },
    SessionInactive {
        session_gen: u64,
    },
}

pub type RaHostSink = Arc<dyn Fn(RaHostMessage) + Send + Sync>;

fn emit_ra_message(shared: &Shared, msg: RaHostMessage) {
    let sink = shared
        .ra_sink
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    if let Some(sink) = sink {
        sink(msg);
    }
}

fn dispatch_ra_drain(shared: &Shared, session_gen: u64, drain: achievements::RuntimeDrain) {
    for warn in drain.warnings {
        log::warn!("core (ra): {warn}");
    }
    if let Some(snapshot) = drain.loaded {
        emit_ra_message(
            shared,
            RaHostMessage::GameLoaded {
                session_gen,
                snapshot,
            },
        );
    }
    if drain.session_inactive {
        emit_ra_message(shared, RaHostMessage::SessionInactive { session_gen });
    }
    for event in drain.events {
        emit_ra_message(shared, RaHostMessage::Event { session_gen, event });
    }
    for req in drain.http_requests {
        emit_ra_message(shared, RaHostMessage::HttpRequest { session_gen, req });
    }
}

// --- netplay ---------------------------------------------------------------

/// Prazo do filho para responder o `NetplayPrepare` com o `NetplayLocal`.
const NETPLAY_PREPARE_TIMEOUT: Duration = Duration::from_secs(30);

/// A pausa (`true`) ou a retomada vista do pai, depois que o filho a aplicou:
/// o rewind em curso para, o `AudioSink` pausa ou volta e o estado da sessão
/// vira `Paused` ou `Running`. É o fim do `SetPaused`, depois do ack do filho;
/// na partida, também o do `PeerPaused` e o do `netplay_pause` local, que o
/// filho aplica sem resposta.
fn apply_pause(shared: &Shared, audio: &mut Option<Box<dyn AudioSink>>, paused: bool) {
    if paused {
        shared.rewinding.store(false, Ordering::Release);
    }
    if let Some(s) = audio.as_mut() {
        if paused {
            s.pause();
        } else {
            s.resume();
        }
    }
    shared.set_state(if paused {
        SessionState::Paused
    } else {
        SessionState::Running
    });
}

/// D214: partida conectada com este lado como convidado. Enquanto dura, o
/// core joga com a SRAM do host, e o flush periódico não grava o `.srm`.
fn guest_in_match(shared: &Shared) -> bool {
    shared.netplay_active.load(Ordering::Acquire)
        && shared
            .netplay
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .role
            == Some(Role::Guest)
}

/// B2: o filho pediu o anel do interop GL → Vulkan. O provedor do app aloca e
/// duplica os handles; a resposta vai pelo canal do filho. Sem provedor ou
/// com erro, nada é mandado e o filho segue no readback.
fn answer_interop_request(shared: &Shared, max_w: u32, max_h: u32, vulkan: bool) {
    // Anel novo: devoluções pendentes do anterior não valem mais.
    shared
        .interop_dropped
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
    let provider = shared
        .interop_provider
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let pid = *shared.child_pid.lock().unwrap_or_else(|p| p.into_inner());
    let (Some(provider), Some(pid)) = (provider, pid) else {
        log::info!("interop GL→Vulkan: pedido do filho sem provedor no app — segue no readback");
        return;
    };
    match provider(max_w, max_h, pid, vulkan) {
        Ok(reply) => {
            let n = reply.images.len();
            let sent = shared
                .child_channel
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .map(|ch| {
                    ch.send(
                        &ToChild::InteropImages {
                            width: reply.width,
                            height: reply.height,
                            dedicated: reply.dedicated,
                            images: reply.images,
                            image_flags: reply.image_flags,
                            image_usage: reply.image_usage,
                        },
                        &[],
                    )
                });
            match sent {
                Some(Ok(())) => log::info!(
                    "interop GL→Vulkan: anel de {n} imagem(ns) {}x{} mandado ao filho",
                    reply.width,
                    reply.height
                ),
                Some(Err(e)) => log::warn!("interop GL→Vulkan: mandar o anel: {e}"),
                None => log::warn!("interop GL→Vulkan: sem canal com o filho"),
            }
        }
        Err(e) => log::warn!("interop GL→Vulkan: alocar o anel: {e} — segue no readback"),
    }
}

/// Cópia zero do D3D11: o filho pediu que o app importe as texturas
/// compartilhadas dele. Com o import feito, avisa o filho
/// (`D3d11InteropReady`); sem provedor ou com erro, não manda nada e o filho
/// segue lendo pela CPU.
fn answer_d3d11_interop_request(shared: &Shared, share: D3d11Share) {
    // Anel novo: devoluções pendentes do anterior não valem mais.
    shared
        .interop_dropped
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
    let provider = shared
        .d3d11_interop_provider
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let pid = *shared.child_pid.lock().unwrap_or_else(|p| p.into_inner());
    let (Some(provider), Some(pid)) = (provider, pid) else {
        log::info!("D3D11: anel do filho sem provedor no app — segue pela CPU");
        return;
    };
    let (width, height) = (share.width, share.height);
    if let Err(e) = provider(share, pid) {
        log::warn!("D3D11: importar o anel do filho: {e} — segue pela CPU");
        return;
    }
    let sent = shared
        .child_channel
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .map(|ch| ch.send(&ToChild::D3d11InteropReady { width, height }, &[]));
    match sent {
        Some(Ok(())) => log::info!("D3D11: anel {width}x{height} importado — cópia zero"),
        Some(Err(e)) => log::warn!("D3D11: avisar o filho do anel: {e}"),
        None => log::warn!("D3D11: sem canal com o filho"),
    }
}

/// Texturas compartilhadas que um core D3D11 ou D3D12 oferece ao app: os
/// handles NT valem no processo do filho (`pid` no provedor).
#[derive(Debug, Clone)]
pub struct D3d11Share {
    pub width: u32,
    pub height: u32,
    /// `DXGI_FORMAT`.
    pub format: u32,
    pub handles: Vec<u64>,
    /// Direct3D 12: fences por slot (`ToParent::D3d11InteropRequest`).
    /// Vazias = Direct3D 11 (keyed mutex).
    pub ready_fences: Vec<u64>,
    pub free_fences: Vec<u64>,
}

/// Importa o anel D3D11 do filho `pid` — ver
/// `EmuSession::set_d3d11_interop_provider`.
pub type D3d11InteropProvider = Arc<dyn Fn(D3d11Share, u32) -> Result<(), String> + Send + Sync>;

/// Anel do interop GL → Vulkan pronto pra mandar ao filho (B2).
pub struct InteropReply {
    pub width: u32,
    pub height: u32,
    pub dedicated: bool,
    pub images: Vec<core_ipc::InteropImage>,
    /// `VkImageCreateFlags`/`VkImageUsageFlags` das imagens (C3b).
    pub image_flags: u32,
    pub image_usage: u32,
}

/// Aloca o anel do interop pra `(largura, altura, pid do filho)` — ver
/// `EmuSession::set_interop_provider`.
/// O 4º argumento: o produtor é um core Vulkan no filho (C3b).
pub type InteropProvider =
    Arc<dyn Fn(u32, u32, u32, bool) -> Result<InteropReply, String> + Send + Sync>;

/// Reconstrói o `Frame` de domínio a partir de um `FrameReady`: caminho
/// software lê do anel de shared memory, caminho HW/interop empacota o fd
/// recebido (se houver) num `GpuTextureHandle` — `gpu.rs` não sabe a
/// diferença entre isto e o `GlInteropHandle` de quando tudo era 1 processo.
#[allow(clippy::too_many_arguments)]
fn reconstruct_frame(
    ring: Option<&core_ipc::FrameRing>,
    slot: u32,
    meta: domain::frame_source::FrameMetadata,
    kind: FrameKind,
    fds: Vec<core_ipc::InlineHandle>,
    spare: Option<Vec<u8>>,
    orphans: &Mutex<HashMap<u32, OrphanPlane>>,
    interop_dropped: Option<&Arc<Mutex<Vec<u32>>>>,
) -> Option<Frame> {
    match kind {
        FrameKind::Software { pitch, format } => {
            let ring = ring?;
            let len = pitch as usize * meta.native_height as usize;
            let mut data = spare.unwrap_or_default();
            ring.read_slot_into(slot as usize, len, &mut data);
            Some(Frame {
                origin: FrameOrigin::SoftwareRawBuffer {
                    data,
                    pitch,
                    format,
                },
                metadata: meta,
            })
        }
        FrameKind::Hardware {
            flip_y,
            plane,
            sync,
        } => {
            // fds fora de banda: plano (se `plane`), depois a fence (se `sync`).
            let mut fds = fds.into_iter();
            let plane = match plane {
                Some(p) => {
                    // plano novo do slot: um órfão antigo (de outro buffer)
                    // não serve mais — sai do mapa e fecha
                    orphans
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .remove(&slot);
                    Some(dmabuf_plane_info(p, fds.next()))
                }
                None => orphans
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .remove(&slot)
                    .and_then(|mut o| o.0.take()),
            };
            let sync_fd = if sync {
                fds.next().map(inline_into_raw_fd)
            } else {
                None
            };
            Some(Frame {
                origin: FrameOrigin::HardwareTexture(Box::new(IpcGpuTextureHandle {
                    slot,
                    flip_y,
                    plane: Mutex::new(plane),
                    sync_fd: Mutex::new(sync_fd),
                    // Só o anel do Windows devolve slots (no Linux o
                    // `dma_buf` não tem dono do outro lado esperando).
                    returns: if cfg!(windows) {
                        interop_dropped.cloned()
                    } else {
                        None
                    },
                    claimed: std::sync::atomic::AtomicBool::new(false),
                })),
                metadata: meta,
            })
        }
    }
}

/// fd recebido por `SCM_RIGHTS` → fd cru, com a posse passando pra quem
/// chamar `take_plane`/`take_sync_fd`.
#[cfg(unix)]
fn inline_into_raw_fd(f: core_ipc::InlineHandle) -> i32 {
    use rustix::fd::IntoRawFd;
    f.into_raw_fd()
}

#[cfg(windows)]
fn inline_into_raw_fd(_f: core_ipc::InlineHandle) -> i32 {
    -1
}

#[cfg(unix)]
fn dmabuf_plane_info(meta: HwPlaneMeta, fd: Option<core_ipc::InlineHandle>) -> DmabufPlaneInfo {
    // SAFETY/posse: o fd recebido por `SCM_RIGHTS` é nosso a partir daqui;
    // `DmabufPlaneInfo` documenta que a posse passa pra quem chama
    // `take_plane` (fecha ao dropar) — é exatamente o `gpu.rs::import_dmabuf`
    // de sempre, que já sabe fazer isso.
    let fd = fd.map(inline_into_raw_fd).unwrap_or(-1);
    DmabufPlaneInfo {
        fd,
        width: meta.width,
        height: meta.height,
        stride: meta.stride,
        offset: meta.offset,
        modifier: meta.modifier,
        fourcc: meta.fourcc,
    }
}

// dma_buf não existe no Windows: lá o `FrameReady{kind: Hardware}` é o
// índice do anel do interop GL → Vulkan (B5), sem plano — este caminho só
// existe porque o tipo da mensagem IPC é compartilhado.
#[cfg(windows)]
fn dmabuf_plane_info(meta: HwPlaneMeta, _fd: Option<core_ipc::InlineHandle>) -> DmabufPlaneInfo {
    DmabufPlaneInfo {
        fd: -1,
        width: meta.width,
        height: meta.height,
        stride: meta.stride,
        offset: meta.offset,
        modifier: meta.modifier,
        fourcc: meta.fourcc,
    }
}

/// Espelha `core_loader_desktop::gl_context::GlInteropHandle` — mesma forma,
/// só que alimentado pela mensagem IPC em vez de um `GlContext` local.
/// Quadro de interop descartado com o plano ainda dentro: guarda pro próximo
/// quadro do slot (ver `Shared::orphan_planes`).
fn stash_orphan_plane(orphans: &Mutex<HashMap<u32, OrphanPlane>>, handle: &dyn GpuTextureHandle) {
    if let Some(plane) = handle.take_plane() {
        orphans
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(handle.slot(), OrphanPlane(Some(plane)));
    }
}

/// Plano guardado em `Shared::orphan_planes` — fecha o fd se for
/// descartado sem ser entregue.
struct OrphanPlane(Option<DmabufPlaneInfo>);

impl Drop for OrphanPlane {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(p) = self.0.take() {
            if p.fd >= 0 {
                use rustix::fd::FromRawFd;
                // SAFETY: fd nosso (veio de `take_plane`), nunca entregue.
                drop(unsafe { rustix::fd::OwnedFd::from_raw_fd(p.fd) });
            }
        }
    }
}

struct IpcGpuTextureHandle {
    slot: u32,
    flip_y: bool,
    plane: Mutex<Option<DmabufPlaneInfo>>,
    sync_fd: Mutex<Option<i32>>,
    /// B5 (Windows): pra onde vai o slot se ninguém o reivindicar.
    returns: Option<Arc<Mutex<Vec<u32>>>>,
    claimed: std::sync::atomic::AtomicBool,
}

impl Drop for IpcGpuTextureHandle {
    /// Quadro descartado sem ninguém pegar a fence / o plano: fecha os fds
    /// (o plano normalmente já foi resgatado por `Shared::recycle`). No
    /// Windows, um slot não reivindicado volta pra lista de devolução.
    fn drop(&mut self) {
        if let Some(returns) = &self.returns {
            if !self.claimed.load(Ordering::Relaxed) {
                returns
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(self.slot);
            }
        }
        #[cfg(unix)]
        {
            use rustix::fd::FromRawFd;
            let sync = self.sync_fd.get_mut().ok().and_then(|f| f.take());
            let plane = self
                .plane
                .get_mut()
                .ok()
                .and_then(|p| p.take())
                .map(|p| p.fd);
            for fd in sync.into_iter().chain(plane).filter(|&fd| fd >= 0) {
                // SAFETY: fds nossos, nunca entregues (`take_*` não chamado).
                drop(unsafe { rustix::fd::OwnedFd::from_raw_fd(fd) });
            }
        }
    }
}

impl GpuTextureHandle for IpcGpuTextureHandle {
    fn slot(&self) -> u32 {
        self.slot
    }

    fn take_plane(&self) -> Option<DmabufPlaneInfo> {
        self.plane.lock().unwrap_or_else(|p| p.into_inner()).take()
    }

    fn take_sync_fd(&self) -> Option<i32> {
        self.sync_fd
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
    }

    fn flip_y(&self) -> bool {
        self.flip_y
    }

    fn claim(&self) -> bool {
        !self.claimed.swap(true, Ordering::Relaxed)
    }
}

/// Pede a save RAM atual ao filho (round-trip curto) — usado no flush
/// periódico e antes de matar um processo (troca de ROM / unload / shutdown).
fn request_save_ram(
    proc: &ChildProc,
    erx: &Receiver<InboundEvent>,
    shared: &Shared,
    sink: &mut Option<Box<dyn AudioSink>>,
    ring: &mut Option<core_ipc::FrameRing>,
) -> Option<Vec<u8>> {
    proc.channel.send(&ToChild::GetSaveRam, &[]).ok()?;
    wait_for_reply(
        erx,
        Duration::from_secs(2),
        shared,
        sink,
        ring,
        |ev| match ev.msg {
            ToParent::SaveRamResult(bytes) => Ok(bytes),
            _ => Err(ev),
        },
    )
    .flatten()
}

/// `<save_dir>/<stem da rom>.srm` — convenção do RetroArch pra battery save.
pub fn srm_path(dir: &std::path::Path, rom_path: &str) -> PathBuf {
    let stem = std::path::Path::new(rom_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("game");
    dir.join(format!("{stem}.srm"))
}

/// Escrita atômica de um `.srm`: `.tmp` no mesmo diretório + `rename` por cima
/// (atômico no mesmo FS; um kill no meio deixa a `.srm` antiga intacta).
fn write_srm(path: &std::path::Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("srm.tmp");
    match std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path)) {
        Ok(()) => log::debug!("save RAM ({} bytes) → {path:?}", bytes.len()),
        Err(e) => {
            log::warn!("save RAM {path:?}: {e}");
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// De quanto em quanto tempo a save RAM é gravada em disco enquanto o jogo roda.
const SRM_FLUSH_INTERVAL: Duration = Duration::from_secs(10);

/// Descarrega o core Vulkan in-process (se houver). Marca ocioso e solta o
/// frame ANTES de dropar o core — o video pump para de amostrar a `VkImage`
/// que o `Drop` do `VkFrameBridge` vai esperar (`device_wait_idle`) e destruir.
/// Salva a `.srm` e drena o áudio pendente.
fn teardown_vk_local(
    shared: &Shared,
    sink: &mut Option<Box<dyn AudioSink>>,
    current_srm: Option<&std::path::Path>,
) {
    if !shared.vk_local_active.swap(false, Ordering::AcqRel) {
        return;
    }
    shared.vk_local_paused.store(false, Ordering::Release);
    shared.set_state(SessionState::Idle);
    *shared
        .latest_frame
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = None;
    let lc = shared
        .vk_local
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take();
    // `retro_unload_game`/`retro_deinit` na thread do core (`on_vk_thread`).
    let bytes = on_vk_thread(shared, move || {
        let bytes = lc.as_ref().and_then(|lc| lc.save_ram());
        drop(lc);
        bytes
    });
    if let (Some(bytes), Some(path)) = (bytes, current_srm) {
        write_srm(path, &bytes);
    }
    let leftover = std::mem::take(
        &mut *shared
            .vk_local_audio
            .lock()
            .unwrap_or_else(|p| p.into_inner()),
    );
    for (samples, rate) in leftover {
        if let Some(s) = sink.as_mut() {
            s.push_samples(&samples, rate);
        }
    }
}

fn core_loop(mut cfg: SessionConfig, rx: Receiver<Command>, shared: Arc<Shared>) {
    // A stream do cpal é `!Send` — construída aqui, nesta thread.
    let mut sink: Option<Box<dyn AudioSink>> = cfg.audio_sink.take().and_then(|make| make());
    let cores_dir = cfg.cores_dir.clone();
    let system_dir = cfg.system_dir.clone();
    let save_dir = cfg.save_dir.clone();

    let mut proc: Option<ChildProc> = None;
    let mut events: Option<Receiver<InboundEvent>> = None;
    let mut ring: Option<core_ipc::FrameRing> = None;
    // Caminho in-process (etapa 12 B3b/D4): o `LocalCore` vive em
    // `shared.vk_local` e é DIRIGIDO pela thread do compositor
    // (`step_vk_local`). Este loop só carrega/descarrega e responde comandos.
    // Cores que já provamos localmente e NÃO negociaram Vulkan — não tenta de
    // novo (um 2º `retro_init` no processo pai derruba cores não re-entrantes
    // como o parallel_n64, e esses vão pro processo filho de qualquer jeito).
    let mut known_non_vulkan: std::collections::HashSet<String> = HashSet::new();
    let mut current_srm: Option<PathBuf> = None;
    let mut last_srm_flush = Instant::now();

    // O flush periódico da `.srm` sai desta thread (a escrita+rename+fsync
    // podia atrasar o supervisor a cada 10s → hitch no input/frame). Só a
    // ida-e-volta pelo filho fica aqui (barata); a escrita vai pra trás.
    let (srm_tx, srm_rx) = mpsc::channel::<(PathBuf, Vec<u8>)>();
    let srm_writer = std::thread::Builder::new()
        .name("reemu-srm-writer".into())
        .spawn(move || {
            for (path, bytes) in srm_rx {
                write_srm(&path, &bytes);
            }
        })
        .ok();

    loop {
        let vk_local_active = shared.vk_local_active.load(Ordering::Acquire);
        let idle_blocks = proc.is_none() && !vk_local_active;
        let cmd = if idle_blocks {
            rx.recv().ok()
        } else {
            rx.try_recv().ok()
        };

        let Some(cmd) = cmd else {
            if vk_local_active {
                // O core Vulkan é dirigido pelo video pump (`step_vk_local`);
                // aqui só drenamos o áudio que ele produziu pro sink (que é
                // `!Send` e vive nesta thread) e fazemos o flush da `.srm`.
                let batches = std::mem::take(
                    &mut *shared
                        .vk_local_audio
                        .lock()
                        .unwrap_or_else(|p| p.into_inner()),
                );
                for (samples, rate) in batches {
                    match sink.as_mut() {
                        Some(s) => s.push_samples(&samples, rate),
                        None => shared
                            .audio
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .extend_from_slice(&samples),
                    }
                }
                if let Some(path) = current_srm.as_ref() {
                    if last_srm_flush.elapsed() >= SRM_FLUSH_INTERVAL {
                        let bytes = shared
                            .vk_local
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_ref()
                            .and_then(|lc| lc.save_ram());
                        if let Some(bytes) = bytes {
                            let _ = srm_tx.send((path.clone(), bytes));
                        }
                        last_srm_flush = Instant::now();
                    }
                }
                std::thread::sleep(Duration::from_millis(8));
                continue;
            }
            if let Some(erx) = events.as_ref() {
                while let Ok(ev) = erx.try_recv() {
                    handle_event(ev, &shared, &mut sink, &mut ring);
                }
            }
            if let Some(p) = proc.as_ref() {
                let _ = p.channel.send(
                    &ToChild::Input {
                        ports: session_input(&shared),
                    },
                    &[],
                );
            }
            if let (Some(p), Some(erx), Some(path)) =
                (proc.as_ref(), events.as_ref(), current_srm.as_ref())
            {
                if last_srm_flush.elapsed() >= SRM_FLUSH_INTERVAL {
                    // D214: o convidado joga com a SRAM do host; o `.srm` dele
                    // fica como estava até o `Ended`.
                    if !guest_in_match(&shared) {
                        if let Some(bytes) = request_save_ram(p, erx, &shared, &mut sink, &mut ring)
                        {
                            let _ = srm_tx.send((path.clone(), bytes));
                        }
                    }
                    last_srm_flush = Instant::now();
                }
            }
            std::thread::sleep(Duration::from_millis(8));
            continue;
        };

        match cmd {
            Command::Load(id, rom, initial_option_values, reply) => {
                shared.rewinding.store(false, Ordering::Release);
                shared.ra_gen.fetch_add(1, Ordering::AcqRel);
                *shared
                    .loading_core
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = Some(id.0.clone());
                // os quirks do core anterior não valem pro novo
                shared.serialization_quirks.store(0, Ordering::Release);
                shared
                    .keyboard_callback_active
                    .store(false, Ordering::Release);
                *shared
                    .extracted_content_path
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = None;

                // Salva a save RAM do jogo anterior e mata o processo
                // incondicionalmente: o novo `Load` SEMPRE sobe um processo
                // novo, mesmo que o anterior fosse o mesmo core (é essa
                // garantia que resolve os cores não re-entrantes).
                if let (Some(p), Some(erx)) = (proc.as_ref(), events.as_ref()) {
                    if let (Some(bytes), Some(path)) = (
                        request_save_ram(p, erx, &shared, &mut sink, &mut ring),
                        current_srm.as_ref(),
                    ) {
                        write_srm(path, &bytes);
                    }
                }
                teardown_vk_local(&shared, &mut sink, current_srm.as_deref());
                shared.set_state(SessionState::Idle);
                *shared
                    .latest_frame
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = None;
                if let Some(p) = proc.take() {
                    p.kill();
                }
                end_netplay_with_child(&shared, &mut sink, events.take());
                ring = None;
                current_srm = None;
                *shared.child_pid.lock().unwrap_or_else(|p| p.into_inner()) = None;
                *shared
                    .extracted_content_path
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = None;
                *shared
                    .child_channel
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = None;

                let legacy_srm = srm_path(&save_dir, &rom);
                let is_arduous = id.0 == "arduous_libretro";
                // Arduous grava só a EEPROM de 1 KiB. O Ardens pode ter um
                // .srm anterior com EEPROM e flash FX para o mesmo jogo.
                let target_srm = if is_arduous {
                    srm_path(&save_dir.join("arduous_libretro"), &rom)
                } else {
                    legacy_srm.clone()
                };
                let initial_save_ram = match std::fs::read(&target_srm) {
                    Ok(bytes) => Some(bytes),
                    Err(err) if is_arduous && err.kind() == std::io::ErrorKind::NotFound => {
                        std::fs::metadata(&legacy_srm)
                            .ok()
                            .filter(|meta| meta.is_file() && meta.len() == 1024)
                            .and_then(|_| std::fs::read(&legacy_srm).ok())
                            .filter(|bytes| bytes.len() == 1024)
                    }
                    Err(_) => None,
                };
                // Jogo novo: volta a dobrar o stick como d-pad até o core
                // mostrar que lê analógico (`AnalogUsed` / rota local).
                PARENT_ANALOG.clear();
                core_loader_desktop::analog().clear();

                // Outro PPSSPP aberto (RetroArch, standalone, um teste) faz
                // este virar a instância 2, com outro MAC e outro OpenPSID: o
                // jogo vê o save como corrompido. Não abre; o filho anterior
                // já saiu acima, e a espera cobre um PPSSPP que está fechando.
                if core_loader_desktop::other_ppsspp_running(&id.0, Duration::from_secs(2)) {
                    log::warn!("core {}: outro PPSSPP está aberto — jogo não abre", id.0);
                    let _ = reply.send(Err(CoreLoadError::EmulatorAlreadyOpen("PPSSPP".into())));
                    continue;
                }

                // Etapa 12 B3b: com `REEMU_HW=vulkan` + device do compositor
                // publicado, tenta rodar o core AQUI (in-process). Se ele não
                // negociar Vulkan, `LocalCore::load` devolve
                // `HwRenderUnsupported` e caímos pro processo filho (que isola
                // cores não re-entrantes).
                // C3: core Vulkan no processo filho em vez de in-process.
                let vk_child = vk_in_child(&id.0, &initial_option_values);
                let route = if vk_child {
                    log::info!("C3: core {} → Vulkan no processo filho", id.0);
                    None
                } else {
                    route_local_device(&shared, &id.0, &initial_option_values)
                };
                log::info!(
                    "etapa 12: core {} → rota {} (device={}, negotiator={}, known_non_vk={})",
                    id.0,
                    if route.is_some() && !known_non_vulkan.contains(&id.0) {
                        "LOCAL (in-process)"
                    } else {
                        "processo filho"
                    },
                    route.as_ref().map(|(d, _)| d.is_some()).unwrap_or(false),
                    route.as_ref().map(|(_, n)| n.is_some()).unwrap_or(false),
                    known_non_vulkan.contains(&id.0),
                );
                match route {
                    Some((device, negotiator)) if !known_non_vulkan.contains(&id.0) => {
                        // Beetle PSX HW: com dither ligado, o scanout Vulkan sai
                        // num formato packed 16-bit (A1R5G5B5) que o wgpu não
                        // amostra. "disabled" força RGBA8. Só default — o
                        // override do usuário (cascata de core options) já vem
                        // por cima em `initial_option_values`.
                        let mut vk_opts = initial_option_values.clone();
                        if id.0.contains("psx_hw") {
                            vk_opts
                                .entry("beetle_psx_hw_dither_mode".to_string())
                                .or_insert_with(|| "disabled".to_string());
                        }
                        log::info!("etapa 12: chamando LocalCore::load pra {}", id.0);
                        // `retro_init` + `retro_load_game` na thread que vai
                        // dirigir o core (`on_vk_thread`).
                        let (core_id, rom_path) = (id.0.clone(), rom.clone());
                        let (cdir, sdir, vdir) =
                            (cores_dir.clone(), system_dir.clone(), save_dir.clone());
                        let sram = initial_save_ram.clone();
                        match on_vk_thread(&shared, move || {
                            LocalCore::load(
                                &core_id, &rom_path, cdir, sdir, vdir, vk_opts, sram, device,
                                negotiator,
                            )
                        }) {
                            Ok((lc, av)) => {
                                log::info!(
                                    "etapa 12: core Vulkan in-process ATIVO ({}) — {}x{}",
                                    id.0,
                                    av.geometry.base_width,
                                    av.geometry.base_height
                                );
                                *shared.loaded_core.lock().unwrap_or_else(|p| p.into_inner()) =
                                    Some(id.0.clone());
                                *shared
                                    .extracted_content_path
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner()) = lc.extracted_rom_path();
                                *shared.vk_local.lock().unwrap_or_else(|p| p.into_inner()) =
                                    Some(lc);
                                collect_local_core_set_options(&shared);
                                shared.serialization_quirks.store(
                                    core_loader_desktop::serialization_quirks(),
                                    Ordering::Release,
                                );
                                shared.keyboard_callback_active.store(
                                    core_loader_desktop::has_keyboard_callback(),
                                    Ordering::Release,
                                );
                                shared.vk_local_paused.store(false, Ordering::Release);
                                shared.vk_local_active.store(true, Ordering::Release);
                                shared.set_state(SessionState::Running);
                                current_srm = Some(target_srm);
                                last_srm_flush = Instant::now();
                                if let Some(s) = sink.as_mut() {
                                    // Jogo novo: nada do anterior na fila.
                                    s.clear();
                                    s.resume();
                                }
                                let _ = reply.send(Ok(av));
                                continue;
                            }
                            Err(CoreLoadError::HwRenderUnsupported(reason)) => {
                                known_non_vulkan.insert(id.0.clone());
                                log::info!("core {}: {reason} — usando o processo filho", id.0);
                            }
                            Err(e) => {
                                log::error!("etapa 12: LocalCore::load({}) FALHOU: {e}", id.0);
                                let _ = reply.send(Err(e));
                                continue;
                            }
                        }
                    }
                    _ => {}
                }

                // Core que pede pilha executável (melonDS no buildbot): a
                // glibc ≥ 2.41 recusa o dlopen, a não ser que o processo
                // parta com `glibc.rtld.execstack=2` — só o filho deste core.
                let mut child_env: Vec<(&'static str, std::ffi::OsString)> = Vec::new();
                if let Some((k, v)) = core_loader_desktop::core_file(&cores_dir, &id.0)
                    .and_then(|p| core_loader_desktop::exec_stack_env(&p))
                {
                    log::info!(
                        "core {}: pede pilha executável — filho com glibc.rtld.execstack=2",
                        id.0
                    );
                    child_env.push((k, v.into()));
                }
                // Core que grava config e saves na pasta do usuário (Play!): o
                // filho parte com uma pasta pessoal dentro dos saves do ReEmu.
                if let Some((k, v)) = core_loader_desktop::core_home_env(&save_dir, &id.0) {
                    if let Err(e) = std::fs::create_dir_all(&v) {
                        log::warn!("core {}: pasta pessoal própria: {e}", id.0);
                    }
                    log::info!(
                        "core {}: pasta pessoal própria em {}",
                        id.0,
                        v.to_string_lossy()
                    );
                    child_env.push((k, v));
                }
                match ChildProc::spawn(child_env) {
                    Ok((mut p, erx)) => {
                        let pid = p.child.id();
                        let sent = p.channel.send(
                            &ToChild::Load {
                                core_id: id.0.clone(),
                                rom_path: rom.clone(),
                                cores_dir: cores_dir.clone(),
                                system_dir: system_dir.clone(),
                                save_dir: save_dir.clone(),
                                initial_option_values,
                                initial_save_ram,
                                dmabuf_modifiers: shared
                                    .dmabuf_modifiers
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .clone(),
                                vulkan_in_child: vk_child,
                                vk_interop: shared
                                    .vk_interop
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .clone()
                                    .map(Box::new),
                            },
                            &[],
                        );
                        if sent.is_err() {
                            p.kill();
                            let _ = reply.send(Err(CoreLoadError::LoadFailed(
                                "falha ao mandar Load pro core-host".into(),
                            )));
                            continue;
                        }
                        // O HypseusHW pode indexar o vídeo na primeira carga.
                        // Seu limite é 300 s, antes de devolver o erro de boot.
                        let load_timeout = if id.0 == "hypseushw_libretro" {
                            315
                        } else {
                            30
                        };
                        let loaded = wait_for_reply(
                            &erx,
                            Duration::from_secs(load_timeout),
                            &shared,
                            &mut sink,
                            &mut ring,
                            |ev| match ev.msg {
                                ToParent::Loaded(result) => Ok((result, ev.fds)),
                                _ => Err(ev),
                            },
                        );
                        match loaded {
                            Some((Ok(av), fds)) => {
                                let max_w =
                                    av.geometry.max_width.max(av.geometry.base_width).max(1);
                                let max_h =
                                    av.geometry.max_height.max(av.geometry.base_height).max(1);
                                let slot_size = (max_w * max_h * 4) as usize;
                                // Unix: o memfd do anel veio via `SCM_RIGHTS`
                                // junto do `Loaded` (`fds`). Windows: o anel é
                                // nomeado (derivado do nome do pipe, ver
                                // `core_ipc::shm_ring_win`) — o filho já criou
                                // com esse nome, o pai só abre; `fds` vem
                                // sempre vazio ali (sem `SCM_RIGHTS`).
                                #[cfg(unix)]
                                let ring_ok = fds.into_iter().next().and_then(|fd| {
                                    core_ipc::FrameRing::from_fd(fd, slot_size).ok()
                                });
                                #[cfg(windows)]
                                let ring_ok = {
                                    let _ = fds;
                                    core_ipc::FrameRing::open(&p.channel, slot_size).ok()
                                };
                                if ring_ok.is_none() {
                                    log::warn!(
                                        "core {}: sem anel de frame (fd não veio) — sem vídeo",
                                        id.0
                                    );
                                }
                                ring = ring_ok;
                                shared
                                    .orphan_planes
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .clear();
                                *shared.loaded_core.lock().unwrap_or_else(|p| p.into_inner()) =
                                    Some(id.0.clone());
                                *shared.child_pid.lock().unwrap_or_else(|p| p.into_inner()) =
                                    Some(pid);
                                *shared
                                    .child_channel
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner()) = Some(p.channel.clone());
                                shared.set_state(SessionState::Running);
                                current_srm = Some(target_srm);
                                last_srm_flush = Instant::now();
                                if let Some(s) = sink.as_mut() {
                                    // Jogo novo: nada do anterior na fila.
                                    s.clear();
                                    s.resume();
                                }
                                proc = Some(p);
                                events = Some(erx);
                                let _ = reply.send(Ok(av));
                            }
                            Some((Err(msg), _)) => {
                                p.kill();
                                let _ = reply.send(Err(CoreLoadError::LoadFailed(msg)));
                            }
                            None => {
                                // `None` = timeout OU canal fechado. Se o
                                // processo já morreu (ex.: o core caiu no
                                // `retro_init`), diz isso — "timeout" levava
                                // o usuário a procurar problema de rede.
                                // (o canal fecha um instante antes do
                                // processo virar "esperável" — tenta 5×20 ms)
                                let mut exited = None;
                                for _ in 0..5 {
                                    exited = p.child.try_wait().ok().flatten();
                                    if exited.is_some() {
                                        break;
                                    }
                                    std::thread::sleep(Duration::from_millis(20));
                                }
                                p.kill();
                                let msg = match exited {
                                    Some(status) => format!(
                                        "core-host: o core encerrou inesperadamente ao carregar o jogo ({status})"
                                    ),
                                    None => "core-host não respondeu (timeout)".to_string(),
                                };
                                let _ = reply.send(Err(CoreLoadError::LoadFailed(msg)));
                            }
                        }
                    }
                    Err(e) => {
                        let _ = reply.send(Err(CoreLoadError::LoadFailed(e)));
                    }
                }
            }
            Command::Unload(reply) => {
                clear_live_seat_inputs();
                shared
                    .keyboard_callback_active
                    .store(false, Ordering::Release);
                shared.rewinding.store(false, Ordering::Release);
                shared.ra_gen.fetch_add(1, Ordering::AcqRel);
                teardown_vk_local(&shared, &mut sink, current_srm.as_deref());
                *shared
                    .latest_frame
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = None;
                shared.set_state(SessionState::Idle);
                if let (Some(p), Some(erx)) = (proc.as_ref(), events.as_ref()) {
                    if let (Some(bytes), Some(path)) = (
                        request_save_ram(p, erx, &shared, &mut sink, &mut ring),
                        current_srm.as_ref(),
                    ) {
                        write_srm(path, &bytes);
                    }
                }
                if let Some(p) = proc.take() {
                    p.kill();
                }
                end_netplay_with_child(&shared, &mut sink, events.take());
                ring = None;
                current_srm = None;
                *shared.loaded_core.lock().unwrap_or_else(|p| p.into_inner()) = None;
                *shared.child_pid.lock().unwrap_or_else(|p| p.into_inner()) = None;
                *shared
                    .extracted_content_path
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = None;
                *shared
                    .child_channel
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = None;
                if let Some(s) = sink.as_mut() {
                    s.pause();
                    // Sem isto a sobra na fila de saída toca no `resume` do
                    // próximo jogo (o som do anterior, 2026-12-04).
                    s.clear();
                }
                let _ = reply.send(());
            }
            Command::SetPaused(want_paused, reply) => {
                let vk_active = shared.vk_local_active.load(Ordering::Acquire);
                let have_core = proc.is_some() || vk_active;
                let mut pause_outcome: Result<(), u32> = Ok(());
                // Ida e volta: espera o filho confirmar. Sem isso o
                // `set_paused(true)` retornava com um `FrameReady` do frame em
                // andamento ainda a caminho, e ele chegava DEPOIS (o frame
                // avançava com a sessão "pausada").
                if let (Some(p), Some(erx)) = (proc.as_ref(), events.as_ref()) {
                    let _ = p.channel.send(&ToChild::SetPaused(want_paused), &[]);
                    let acked = wait_for_reply(
                        erx,
                        Duration::from_secs(2),
                        &shared,
                        &mut sink,
                        &mut ring,
                        |ev| match ev.msg {
                            ToParent::PausedAck {
                                applied,
                                frames_remaining,
                            } => Ok((applied, frames_remaining)),
                            _ => Err(ev),
                        },
                    );
                    match acked {
                        Some((false, frames_remaining)) => {
                            pause_outcome = Err(frames_remaining.max(1));
                        }
                        Some((true, _)) => {}
                        None => {
                            log::warn!("core-host não confirmou o SetPaused({want_paused}) em 2s");
                        }
                    }
                }
                if vk_active && pause_outcome.is_ok() {
                    let currently_paused = shared.vk_local_paused.load(Ordering::Acquire);
                    if let Some(lc) = shared
                        .vk_local
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_mut()
                    {
                        pause_outcome = lc.try_set_paused(want_paused, currently_paused);
                    }
                    if pause_outcome.is_ok() {
                        shared.vk_local_paused.store(want_paused, Ordering::Release);
                    }
                }
                if pause_outcome.is_ok() {
                    if have_core {
                        apply_pause(&shared, &mut sink, want_paused);
                    } else if want_paused {
                        shared.rewinding.store(false, Ordering::Release);
                    }
                }
                let _ = reply.send(pause_outcome);
            }
            Command::SaveState(reply) => {
                let bytes = if shared.vk_local_active.load(Ordering::Acquire) {
                    // Na thread do core, com o portão da VkQueue (o
                    // `retro_serialize` pode submeter e, com libco, troca de
                    // fiber — ver `on_vk_thread`).
                    let sh = Arc::clone(&shared);
                    on_vk_thread(&shared, move || {
                        sh.vk_local
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_mut()
                            .and_then(|lc| lc.serialize_state())
                    })
                } else {
                    match (proc.as_ref(), events.as_ref()) {
                        (Some(p), Some(erx)) => {
                            let _ = p.channel.send(&ToChild::SaveState, &[]);
                            wait_for_reply(
                                erx,
                                Duration::from_secs(5),
                                &shared,
                                &mut sink,
                                &mut ring,
                                |ev| match ev.msg {
                                    ToParent::SaveStateResult(b) => Ok(b),
                                    _ => Err(ev),
                                },
                            )
                            .flatten()
                        }
                        _ => None,
                    }
                };
                let _ = reply.send(bytes);
            }
            Command::RestoreState(data, reply) => {
                let ok = if shared.vk_local_active.load(Ordering::Acquire) {
                    let sh = Arc::clone(&shared);
                    on_vk_thread(&shared, move || {
                        sh.vk_local
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_mut()
                            .is_some_and(|lc| lc.restore_state(&data))
                    })
                } else {
                    match (proc.as_ref(), events.as_ref()) {
                        (Some(p), Some(erx)) => {
                            let _ = p.channel.send(&ToChild::RestoreState(data), &[]);
                            wait_for_reply(
                                erx,
                                Duration::from_secs(5),
                                &shared,
                                &mut sink,
                                &mut ring,
                                |ev| match ev.msg {
                                    ToParent::RestoreStateResult(ok) => Ok(ok),
                                    _ => Err(ev),
                                },
                            )
                            .unwrap_or(false)
                        }
                        _ => false,
                    }
                };
                let _ = reply.send(ok);
            }
            Command::GetSaveRam(reply) => {
                let bytes = if shared.vk_local_active.load(Ordering::Acquire) {
                    let sh = Arc::clone(&shared);
                    on_vk_thread(&shared, move || {
                        sh.vk_local
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_ref()
                            .and_then(|lc| lc.save_ram())
                    })
                } else {
                    match (proc.as_ref(), events.as_ref()) {
                        (Some(p), Some(erx)) => {
                            request_save_ram(p, erx, &shared, &mut sink, &mut ring)
                        }
                        _ => None,
                    }
                };
                let _ = reply.send(bytes);
            }
            Command::SetSaveRam(data, reply) => {
                let ok = if shared.vk_local_active.load(Ordering::Acquire) {
                    let clone = data.clone();
                    let sh = Arc::clone(&shared);
                    on_vk_thread(&shared, move || {
                        sh.vk_local
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_mut()
                            .is_some_and(|lc| lc.restore_save_ram(&clone))
                    })
                } else if let Some(p) = proc.as_ref() {
                    p.channel
                        .send(&ToChild::SetSaveRam(data.clone()), &[])
                        .is_ok()
                } else {
                    false
                };
                if ok {
                    if let Some(path) = current_srm.as_ref() {
                        write_srm(path, &data);
                        last_srm_flush = Instant::now();
                    }
                }
                let _ = reply.send(ok);
            }
            Command::KeyboardEvent {
                down,
                keycode,
                character,
                key_modifiers,
            } => {
                if let Some(p) = proc.as_ref() {
                    let _ = p.channel.send(
                        &ToChild::KeyboardEvent {
                            down,
                            keycode,
                            character,
                            key_modifiers,
                        },
                        &[],
                    );
                } else if shared.vk_local_active.load(Ordering::Acquire) {
                    core_loader_desktop::dispatch_keyboard_event(
                        down,
                        keycode,
                        character,
                        key_modifiers,
                    );
                }
            }
            Command::Pointer { x, y, pressed } => {
                if let Some(p) = proc.as_ref() {
                    let _ = p.channel.send(&ToChild::Pointer { x, y, pressed }, &[]);
                } else if shared.vk_local_active.load(Ordering::Acquire) {
                    // Core Vulkan in-process: o `input_state` lê este
                    // processo.
                    core_loader_desktop::pointer().set(x, y, pressed);
                }
            }
            Command::ReloadAudio(make, reply) => {
                // fecha o stream cpal antigo antes de abrir o novo (mesmo device).
                drop(sink.take());
                sink = make();
                if let Some(s) = sink.as_mut() {
                    if matches!(shared.state(), SessionState::Paused) {
                        s.pause();
                    }
                }
                let _ = reply.send(());
            }
            Command::GetCoreOptions(reply) => {
                let result = if shared.vk_local_active.load(Ordering::Acquire) {
                    shared
                        .vk_local
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                        .map(|lc| lc.core_options())
                } else {
                    match (proc.as_ref(), events.as_ref()) {
                        (Some(p), Some(erx)) => {
                            let _ = p.channel.send(&ToChild::GetCoreOptions, &[]);
                            wait_for_reply(
                                erx,
                                Duration::from_secs(2),
                                &shared,
                                &mut sink,
                                &mut ring,
                                |ev| match ev.msg {
                                    ToParent::CoreOptionsSnapshot { schema, values } => {
                                        Ok((schema, values))
                                    }
                                    _ => Err(ev),
                                },
                            )
                        }
                        _ => None,
                    }
                };
                let _ = reply.send(result.unwrap_or_default());
            }
            Command::SetCheats(cheats, reply) => {
                if shared.vk_local_active.load(Ordering::Acquire) {
                    // na thread do core, como o save state (`on_vk_thread`)
                    let sh = Arc::clone(&shared);
                    on_vk_thread(&shared, move || {
                        if let Some(lc) = sh
                            .vk_local
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_mut()
                        {
                            lc.set_cheats(&cheats);
                        }
                    });
                } else if let Some(p) = proc.as_ref() {
                    shared
                        .netplay
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .cheats = Some(cheats.clone());
                    let _ = p.channel.send(&ToChild::SetCheats(cheats), &[]);
                }
                let _ = reply.send(());
            }
            Command::ConfigureRewind(enabled, budget_bytes, stride, reply) => {
                if !enabled || stride == 0 {
                    shared.rewinding.store(false, Ordering::Release);
                }
                if shared.vk_local_active.load(Ordering::Acquire) {
                    if let Some(lc) = shared
                        .vk_local
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_mut()
                    {
                        lc.configure_rewind(enabled, budget_bytes, stride);
                    }
                } else if let Some(p) = proc.as_ref() {
                    shared
                        .netplay
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .rewind = Some((enabled, budget_bytes, stride));
                    let _ = p.channel.send(
                        &ToChild::ConfigureRewind {
                            enabled,
                            budget_bytes,
                            stride,
                        },
                        &[],
                    );
                }
                let _ = reply.send(());
            }
            Command::SetRewinding(true, reply) if shared.netplay_active.load(Ordering::Acquire) => {
                // Na partida o filho tranca o rewind; ligar o `rewinding` aqui
                // calaria o áudio de uma partida que segue andando.
                log::info!("rewind ignorado: indisponível durante a partida online");
                let _ = reply.send(());
            }
            Command::SetRewinding(active, reply) => {
                let prev = shared.rewinding.swap(active, Ordering::AcqRel);
                if prev != active {
                    if let Some(s) = sink.as_mut() {
                        s.clear();
                    }
                    shared
                        .audio
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .clear();
                    shared
                        .vk_local_audio
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .clear();
                }
                if shared.vk_local_active.load(Ordering::Acquire) {
                    if let Some(lc) = shared
                        .vk_local
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_mut()
                    {
                        lc.set_rewinding(active);
                    }
                } else if let Some(p) = proc.as_ref() {
                    let _ = p.channel.send(&ToChild::SetRewinding(active), &[]);
                }
                let _ = reply.send(());
            }
            Command::ClearRewind(reply) => {
                shared.rewinding.store(false, Ordering::Release);
                if shared.vk_local_active.load(Ordering::Acquire) {
                    if let Some(lc) = shared
                        .vk_local
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_mut()
                    {
                        lc.clear_rewind();
                    }
                } else if let Some(p) = proc.as_ref() {
                    let _ = p.channel.send(&ToChild::ClearRewind, &[]);
                }
                let _ = reply.send(());
            }
            Command::SetRunAhead(frames, reply) => {
                if shared.vk_local_active.load(Ordering::Acquire) {
                    if let Some(lc) = shared
                        .vk_local
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_mut()
                    {
                        lc.set_run_ahead_frames(frames);
                    }
                } else if let Some(p) = proc.as_ref() {
                    let _ = p.channel.send(&ToChild::SetRunAhead(frames), &[]);
                }
                let _ = reply.send(());
            }
            Command::GetDiskState(reply) => {
                let state = if shared.vk_local_active.load(Ordering::Acquire) {
                    let sh = Arc::clone(&shared);
                    on_vk_thread(&shared, move || {
                        sh.vk_local
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_ref()
                            .and_then(|lc| lc.disk_state())
                    })
                } else {
                    match (proc.as_ref(), events.as_ref()) {
                        (Some(p), Some(erx)) => {
                            let _ = p.channel.send(&ToChild::GetDiskState, &[]);
                            wait_for_reply(
                                erx,
                                Duration::from_secs(2),
                                &shared,
                                &mut sink,
                                &mut ring,
                                |ev| match ev.msg {
                                    ToParent::DiskStateResult(s) => Ok(s),
                                    _ => Err(ev),
                                },
                            )
                            .flatten()
                        }
                        _ => None,
                    }
                };
                let _ = reply.send(state);
            }
            Command::SwitchDisk(index, reply) => {
                let res = if shared.vk_local_active.load(Ordering::Acquire) {
                    let sh = Arc::clone(&shared);
                    on_vk_thread(&shared, move || {
                        sh.vk_local
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_mut()
                            .ok_or_else(|| "nenhum core carregado".to_string())
                            .and_then(|lc| lc.switch_disk(index))
                    })
                } else {
                    match (proc.as_ref(), events.as_ref()) {
                        (Some(p), Some(erx)) => {
                            let _ = p.channel.send(&ToChild::SwitchDisk { index }, &[]);
                            wait_for_reply(
                                erx,
                                Duration::from_secs(5),
                                &shared,
                                &mut sink,
                                &mut ring,
                                |ev| match ev.msg {
                                    ToParent::SwitchDiskResult(r) => Ok(r),
                                    _ => Err(ev),
                                },
                            )
                            .unwrap_or_else(|| Err("o core não respondeu à troca de disco".into()))
                        }
                        _ => Err("nenhum jogo aberto".into()),
                    }
                };
                let _ = reply.send(res);
            }
            Command::GetControllerPorts(reply) => {
                let ports = if shared.vk_local_active.load(Ordering::Acquire) {
                    shared
                        .vk_local
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                        .map(|lc| lc.controller_ports())
                        .unwrap_or_default()
                } else {
                    match (proc.as_ref(), events.as_ref()) {
                        (Some(p), Some(erx)) => {
                            let _ = p.channel.send(&ToChild::GetControllerPorts, &[]);
                            wait_for_reply(
                                erx,
                                Duration::from_secs(2),
                                &shared,
                                &mut sink,
                                &mut ring,
                                |ev| match ev.msg {
                                    ToParent::ControllerPortsResult(v) => Ok(v),
                                    _ => Err(ev),
                                },
                            )
                            .unwrap_or_default()
                        }
                        _ => Vec::new(),
                    }
                };
                let _ = reply.send(ports);
            }
            Command::SetControllerPortDevice(port, device_id, reply) => {
                let ok = if shared.vk_local_active.load(Ordering::Acquire) {
                    let sh = Arc::clone(&shared);
                    on_vk_thread(&shared, move || {
                        sh.vk_local
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_mut()
                            .is_some_and(|lc| lc.set_controller_port_device(port, device_id))
                    })
                } else {
                    match (proc.as_ref(), events.as_ref()) {
                        (Some(p), Some(erx)) => {
                            let _ = p
                                .channel
                                .send(&ToChild::SetControllerPortDevice { port, device_id }, &[]);
                            wait_for_reply(
                                erx,
                                Duration::from_secs(2),
                                &shared,
                                &mut sink,
                                &mut ring,
                                |ev| match ev.msg {
                                    ToParent::SetControllerPortDeviceResult(ok) => Ok(ok),
                                    _ => Err(ev),
                                },
                            )
                            .unwrap_or(false)
                        }
                        _ => false,
                    }
                };
                let _ = reply.send(ok);
            }
            Command::SetCoreOption(key, value, reply) => {
                let ok = if shared.vk_local_active.load(Ordering::Acquire) {
                    shared
                        .vk_local
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                        .is_some_and(|lc| lc.set_core_option(&key, &value))
                } else {
                    match (proc.as_ref(), events.as_ref()) {
                        (Some(p), Some(erx)) => {
                            let _ = p.channel.send(&ToChild::SetCoreOption { key, value }, &[]);
                            wait_for_reply(
                                erx,
                                Duration::from_secs(2),
                                &shared,
                                &mut sink,
                                &mut ring,
                                |ev| match ev.msg {
                                    ToParent::SetCoreOptionResult(ok) => Ok(ok),
                                    _ => Err(ev),
                                },
                            )
                            .unwrap_or(false)
                        }
                        _ => false,
                    }
                };
                let _ = reply.send(ok);
            }
            Command::NetplayPrepare(args, reply) => {
                let local = prepare_netplay(
                    args,
                    proc.as_ref().zip(events.as_ref()),
                    &shared,
                    &mut sink,
                    &mut ring,
                );
                let _ = reply.send(local);
            }
            Command::NetplaySend(msg, reply) => {
                let sent = match proc.as_ref() {
                    Some(p) => p.channel.send(&*msg, &[]).map_err(|e| {
                        SessionError::Netplay(format!(
                            "netplay: o comando não chegou ao processo do jogo: {e}"
                        ))
                    }),
                    None => Err(SessionError::NoGame),
                };
                // A pausa local da partida: o filho a aplica sem resposta, e o
                // pai a segue como a do `SetPaused`. Antes do `Connected` o
                // filho só avisa, e o pai fica como está.
                if let (Ok(()), ToChild::NetplayPause(on)) = (&sent, &*msg) {
                    if shared.netplay_active.load(Ordering::Acquire) {
                        apply_pause(&shared, &mut sink, *on);
                    }
                }
                let _ = reply.send(sent);
            }
            Command::KillChildForTest(reply) => {
                // O `proc` fica: o filho morto é tratado como o que caiu
                // sozinho, e o próximo `Load`/`Unload` faz a limpeza.
                if let Some(p) = proc.as_mut() {
                    let _ = p.child.kill();
                    let _ = p.child.wait();
                }
                let _ = reply.send(());
            }
            Command::Shutdown => {
                *shared
                    .child_channel
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = None;
                teardown_vk_local(&shared, &mut sink, current_srm.as_deref());
                if let (Some(p), Some(erx)) = (proc.as_ref(), events.as_ref()) {
                    if let (Some(bytes), Some(path)) = (
                        request_save_ram(p, erx, &shared, &mut sink, &mut ring),
                        current_srm.as_ref(),
                    ) {
                        write_srm(path, &bytes);
                    }
                }
                if let Some(p) = proc.take() {
                    p.kill();
                }
                break;
            }
        }
    }

    drop(srm_tx);
    if let Some(t) = srm_writer {
        let _ = t.join();
    }
}

impl Shared {
    fn state(&self) -> SessionState {
        *self.state.lock().unwrap_or_else(|p| p.into_inner())
    }
}

#[cfg(all(test, unix))]
mod orphan_plane_tests {
    use super::*;

    fn meta() -> HwPlaneMeta {
        HwPlaneMeta {
            width: 64,
            height: 64,
            stride: 256,
            offset: 0,
            modifier: 0,
            fourcc: 0,
        }
    }

    fn hw(
        plane: Option<HwPlaneMeta>,
        fds: Vec<core_ipc::InlineHandle>,
        orphans: &Mutex<HashMap<u32, OrphanPlane>>,
    ) -> Frame {
        let frame_meta = domain::frame_source::FrameMetadata {
            native_width: 64,
            native_height: 64,
            aspect_ratio: 1.0,
            rotation_degrees: 0,
        };
        let kind = FrameKind::Hardware {
            flip_y: false,
            plane,
            sync: false,
        };
        reconstruct_frame(None, 1, frame_meta, kind, fds, None, orphans, None).unwrap()
    }

    /// Regressão da "metade dos quadros some" com interop: o plano só vem no
    /// 1º quadro do slot; se esse quadro é descartado antes de importar, o
    /// próximo quadro do MESMO slot tem que trazê-lo.
    #[test]
    fn plane_of_a_dropped_frame_goes_to_the_next_frame_of_the_slot() {
        let orphans = Mutex::new(HashMap::new());
        let fd: core_ipc::InlineHandle = std::fs::File::open("/dev/null").unwrap().into();

        let first = hw(Some(meta()), vec![fd], &orphans);
        let FrameOrigin::HardwareTexture(h) = first.origin else {
            unreachable!()
        };
        stash_orphan_plane(&orphans, h.as_ref()); // descartado sem importar

        let second = hw(None, vec![], &orphans);
        let FrameOrigin::HardwareTexture(h2) = second.origin else {
            unreachable!()
        };
        let plane = h2.take_plane().expect("plano resgatado no quadro seguinte");
        assert!(plane.fd >= 0);
        assert_eq!(plane.width, 64);
        // e não fica duplicado pra um terceiro quadro
        assert!(orphans.lock().unwrap().is_empty());
        // SAFETY: fd nosso (acabou de sair de `take_plane`).
        drop(unsafe { <rustix::fd::OwnedFd as rustix::fd::FromRawFd>::from_raw_fd(plane.fd) });
    }
}

#[cfg(test)]
mod vk_route_tests {
    use super::*;

    #[test]
    fn mupen_only_counts_as_vulkan_with_the_parallel_plugin() {
        let mut opts = HashMap::new();
        assert!(!vk_capable("mupen64plus_next_libretro", &opts));
        opts.insert("mupen64plus-rdp-plugin".to_string(), "gliden64".to_string());
        assert!(!vk_capable("mupen64plus_next_libretro", &opts));
        opts.insert("mupen64plus-rdp-plugin".to_string(), "parallel".to_string());
        assert!(vk_capable("mupen64plus_next_libretro", &opts));
        assert!(vk_capable("flycast_libretro", &HashMap::new()));
        assert!(!vk_capable("parallel_n64_libretro", &HashMap::new()));
        assert!(!vk_capable("ppsspp_libretro", &HashMap::new()));
        let ppsspp_vk = HashMap::from([("ppsspp_backend".to_string(), "vulkan".to_string())]);
        assert!(vk_capable("ppsspp_libretro", &ppsspp_vk));
    }

    #[test]
    fn app_renderer_option_routes_flycast_and_dolphin() {
        let with = |v: &str| HashMap::from([(APP_RENDERER_OPTION.to_string(), v.to_string())]);
        // Flycast: Vulkan no padrão; OpenGL e D3D11 saem da rota Vulkan.
        assert!(vk_capable("flycast_libretro", &with("default")));
        assert!(vk_capable("flycast_libretro", &with("vulkan")));
        assert!(!vk_capable("flycast_libretro", &with("opengl")));
        assert!(!vk_capable("flycast_libretro", &with("d3d11")));
        // Dolphin: Vulkan só quando escolhido; o padrão segue o core.
        assert!(!vk_capable("dolphin_libretro", &HashMap::new()));
        assert!(!vk_capable("dolphin_libretro", &with("default")));
        assert!(vk_capable("dolphin_libretro", &with("vulkan")));
        assert!(!vk_capable("dolphin_libretro", &with("opengl")));
        assert!(!vk_capable("dolphin_libretro", &with("d3d12")));
        // ParaLLEl DC: como o Dolphin.
        assert!(!vk_capable("parallel_dc_libretro", &HashMap::new()));
        assert!(!vk_capable("parallel_dc_libretro", &with("default")));
        assert!(vk_capable("parallel_dc_libretro", &with("vulkan")));
        assert!(!vk_capable("parallel_dc_libretro", &with("d3d11")));
        assert!(!vk_capable("parallel_dc_libretro", &with("d3d12")));
    }

    #[test]
    fn pcee2_is_vulkan_unless_another_renderer_is_chosen() {
        let with = |v: &str| HashMap::from([("pcsx2_renderer".to_string(), v.to_string())]);
        // Sem a opção (o app só manda as que o usuário mudou): o padrão do
        // core, Vulkan.
        assert!(vk_capable("pcee2_libretro", &HashMap::new()));
        assert!(vk_capable("pcee2_libretro", &with("vulkan")));
        assert!(!vk_capable("pcee2_libretro", &with("opengl")));
        assert!(!vk_capable("pcee2_libretro", &with("software")));
        assert!(vk_capable("pcee2_libretro", &with("parallel-gs")));
        // O LRPS2 segue pela própria regra, com os valores dele.
        assert!(!vk_capable("pcsx2_libretro", &HashMap::new()));
        assert!(!vk_capable("pcsx2_libretro", &with("vulkan")));
        assert!(vk_capable("pcsx2_libretro", &with("Vulkan")));
    }

    #[test]
    fn cemu_is_vulkan_unless_opengl_is_chosen() {
        let with = |v: &str| HashMap::from([("cemu_gpu_api".to_string(), v.to_string())]);
        assert!(vk_capable("cemu_libretro", &HashMap::new()));
        assert!(vk_capable("cemu_libretro", &with("Vulkan")));
        assert!(!vk_capable("cemu_libretro", &with("OpenGL")));
    }

    #[test]
    fn rpcs3_is_vulkan_unless_another_renderer_is_chosen() {
        let with = |v: &str| HashMap::from([("rpcs3_renderer".to_string(), v.to_string())]);
        assert!(vk_capable("rpcs3_libretro", &HashMap::new()));
        assert!(vk_capable("rpcs3_libretro", &with("vulkan")));
        assert!(!vk_capable("rpcs3_libretro", &with("opengl")));
        assert!(!vk_capable("rpcs3_libretro", &with("null")));
    }

    #[test]
    fn vita3k_is_vulkan_unless_opengl_is_chosen() {
        let with =
            |v: &str| HashMap::from([("vita3k_backend_renderer".to_string(), v.to_string())]);
        assert!(vk_capable("vita3k_libretro", &HashMap::new()));
        assert!(vk_capable("vita3k_libretro", &with("auto")));
        assert!(vk_capable("vita3k_libretro", &with("Vulkan")));
        assert!(!vk_capable("vita3k_libretro", &with("OpenGL")));
    }

    #[test]
    fn xemu_is_vulkan_unless_opengl_is_chosen() {
        let with = |v: &str| HashMap::from([("xemu_renderer".to_string(), v.to_string())]);
        assert!(vk_capable("xemu_libretro", &HashMap::new()));
        assert!(vk_capable("xemu_libretro", &with("vulkan")));
        assert!(!vk_capable("xemu_libretro", &with("opengl")));
    }

    #[test]
    fn xenia_edge_is_vulkan_unless_d3d12_is_chosen() {
        let with = |v: &str| HashMap::from([("xenia_graphics_api".to_string(), v.to_string())]);
        assert!(vk_capable("xenia_edge_libretro", &HashMap::new()));
        assert!(vk_capable("xenia_edge_libretro", &with("vulkan")));
        assert!(!vk_capable("xenia_edge_libretro", &with("d3d12")));
    }

    #[test]
    fn gl_in_load_cores_need_the_vulkan_option() {
        let mut opts = HashMap::new();
        assert!(gl_in_load("parallel_n64_libretro", &opts));
        assert!(gl_in_load("mupen64plus_next_libretro", &opts));
        assert!(!gl_in_load("flycast_libretro", &opts));
        opts.insert("parallel-n64-gfxplugin".to_string(), "auto".to_string());
        assert!(gl_in_load("parallel_n64_libretro", &opts));
        opts.insert("parallel-n64-gfxplugin".to_string(), "parallel".to_string());
        assert!(!gl_in_load("parallel_n64_libretro", &opts));
    }
}

#[cfg(test)]
mod input_merge_tests {
    use super::*;
    use domain::input::RetroPadButton;

    static GLOBAL_PAD_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn keyboard_and_gamepad_do_not_release_each_other() {
        let _guard = GLOBAL_PAD_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        clear_live_seat_inputs();
        // porta 3: não disputa os globais com outros testes
        KEYBOARD_PAD.set(3, RetroPadButton::Left, true);
        PARENT_PAD.set(3, RetroPadButton::Left, true); // stick passou do limiar
        PARENT_PAD.set(3, RetroPadButton::Left, false); // e voltou
        let bit = 1u16 << core_loader_desktop::libretro_joypad_id(RetroPadButton::Left);
        assert_ne!(
            snapshot_input()[3].joypad_mask & bit,
            0,
            "seta do teclado segue apertada"
        );
        PARENT_PAD.set(3, RetroPadButton::R2, true);
        KEYBOARD_PAD.set(3, RetroPadButton::R2, false); // soltar R no teclado
        let r2 = 1u16 << core_loader_desktop::libretro_joypad_id(RetroPadButton::R2);
        assert_ne!(
            snapshot_input()[3].joypad_mask & r2,
            0,
            "R2 do controle segue apertado"
        );
        KEYBOARD_PAD.clear();
        PARENT_PAD.clear();
    }

    #[test]
    fn rumble_reaches_the_core_only_on_ports_with_a_seat_sink() {
        let _guard = GLOBAL_PAD_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        clear_live_seat_inputs();
        assert!(snapshot_input().iter().all(|p| !p.rumble));
        set_live_seat_rumble_sink(2, Some(Arc::new(|_, _| {})));
        let snap = snapshot_input();
        assert_eq!(snap.map(|p| p.rumble), [false, false, true, false]);
        clear_live_seat_port(2);
        assert!(!snapshot_input()[2].rumble, "a porta solta não vibra mais");
        set_live_seat_rumble_sink(1, Some(Arc::new(|_, _| {})));
        clear_live_seat_inputs();
        assert!(snapshot_input().iter().all(|p| !p.rumble));
    }

    #[test]
    fn live_seat_coop_merges_ports_1_to_3_while_keeping_host_on_port_0() {
        let _guard = GLOBAL_PAD_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        PARENT_PAD.clear();
        PARENT_ANALOG.clear();
        KEYBOARD_PAD.clear();
        KEYBOARD_ANALOG.clear();
        clear_live_seat_inputs();

        let bit_a = 1u16 << core_loader_desktop::libretro_joypad_id(RetroPadButton::A);
        let bit_b = 1u16 << core_loader_desktop::libretro_joypad_id(RetroPadButton::B);
        let bit_x = 1u16 << core_loader_desktop::libretro_joypad_id(RetroPadButton::X);
        let bit_y = 1u16 << core_loader_desktop::libretro_joypad_id(RetroPadButton::Y);

        PARENT_PAD.set(0, RetroPadButton::A, true);
        PARENT_ANALOG.set_stick(0, 0, 1200, -800);
        live_seat_pad().set_mask(1, bit_b);
        live_seat_analog().set_stick(1, 0, -4000, 5000);
        live_seat_analog().set_triggers(1, 1000, 2000);
        live_seat_pad().set_mask(2, bit_x);
        live_seat_pad().set_mask(3, bit_y);

        let snap = snapshot_input();
        assert_eq!(snap[0].joypad_mask, bit_a);
        assert_eq!(snap[0].sticks[0], (1200, -800));
        assert_eq!(snap[1].joypad_mask, bit_b);
        assert_eq!(snap[1].sticks[0], (-4000, 5000));
        assert_eq!(snap[1].triggers, (1000, 2000));
        assert_eq!(snap[2].joypad_mask, bit_x);
        assert_eq!(snap[3].joypad_mask, bit_y);

        PARENT_PAD.clear();
        PARENT_ANALOG.clear();
        clear_live_seat_inputs();
    }

    #[test]
    fn live_seat_takeover_mutes_local_port_0_and_unmute_restores_immediately() {
        let _guard = GLOBAL_PAD_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        PARENT_PAD.clear();
        PARENT_ANALOG.clear();
        KEYBOARD_PAD.clear();
        KEYBOARD_ANALOG.clear();
        REMOTE_PAD.clear();
        REMOTE_ANALOG.clear();
        clear_live_seat_inputs();

        let bit_a = 1u16 << core_loader_desktop::libretro_joypad_id(RetroPadButton::A);
        let bit_start = 1u16 << core_loader_desktop::libretro_joypad_id(RetroPadButton::Start);
        let bit_right = 1u16 << core_loader_desktop::libretro_joypad_id(RetroPadButton::Right);

        // Host aperta A no controle, Start no teclado e move os sticks/gatilhos na porta 0.
        PARENT_PAD.set(0, RetroPadButton::A, true);
        KEYBOARD_PAD.set(0, RetroPadButton::Start, true);
        PARENT_ANALOG.set_stick(0, 0, 9000, -9000);
        KEYBOARD_ANALOG.set_stick(0, 1, 3000, 3000);
        PARENT_ANALOG.set_triggers(0, 4000, 5000);

        // Convidado em takeover alimenta `live_seat_pad`/`live_seat_analog` na porta 0.
        live_seat_pad().set_mask(0, bit_right);
        live_seat_analog().set_stick(0, 0, -1234, 5678);
        live_seat_analog().set_triggers(0, 777, 888);
        set_local_port0_muted(true);
        assert!(is_local_port0_muted());

        let muted_snap = snapshot_input();
        assert_eq!(
            muted_snap[0].joypad_mask, bit_right,
            "controle e teclado locais da porta 0 ficam mudos durante takeover"
        );
        assert_eq!(muted_snap[0].sticks, [(-1234, 5678), (0, 0)]);
        assert_eq!(muted_snap[0].triggers, (777, 888));

        // Retomar o controle restaura a porta 0 do host imediatamente.
        clear_live_seat_port(0);
        assert!(!is_local_port0_muted());
        let restored_snap = snapshot_input();
        assert_eq!(restored_snap[0].joypad_mask, bit_a | bit_start);
        assert_eq!(restored_snap[0].sticks, [(9000, -9000), (3000, 3000)]);
        assert_eq!(restored_snap[0].triggers, (4000, 5000));

        PARENT_PAD.clear();
        PARENT_ANALOG.clear();
        KEYBOARD_PAD.clear();
        KEYBOARD_ANALOG.clear();
        clear_live_seat_inputs();
    }

    #[test]
    fn test_input_merges_like_a_remote_pad() {
        let real = PortInput {
            joypad_mask: 0b0001,
            sticks: [(100, 0), (0, 0)],
            triggers: (10, 500),
            rumble: false,
        };
        let mut ports = [real; 4];
        let mut test = [PortInput::default(); 4];
        test[1] = PortInput {
            joypad_mask: 0b0100,
            sticks: [(0, 0), (-200, 300)],
            triggers: (300, 20),
            rumble: false,
        };
        merge_test_input(&mut ports, &test);
        assert_eq!(ports[1].joypad_mask, 0b0101, "botões por OR");
        assert_eq!(
            ports[1].sticks,
            [(100, 0), (-200, 300)],
            "stick de teste no centro não apaga o real; fora do centro vence"
        );
        assert_eq!(ports[1].triggers, (300, 500), "gatilhos pelo maior");
        for p in [0, 2, 3] {
            assert_eq!(ports[p].joypad_mask, real.joypad_mask, "porta {p}");
            assert_eq!(ports[p].sticks, real.sticks, "porta {p}");
            assert_eq!(ports[p].triggers, real.triggers, "porta {p}");
        }
    }

    #[test]
    fn pushed_test_input_reaches_only_its_session_snapshot() {
        // porta 2: os outros testes deste módulo usam a 3
        let cfg = || SessionConfig::new(PathBuf::new(), PathBuf::new(), PathBuf::new());
        let a = EmuSession::spawn(cfg());
        let b = EmuSession::spawn(cfg());
        let bit = 1u16 << 15;
        a.push_test_input(
            2,
            PortInput {
                joypad_mask: bit,
                ..PortInput::default()
            },
        );
        a.push_test_input(9, PortInput::default()); // porta inexistente: nada
        assert_ne!(session_input(&a.shared)[2].joypad_mask & bit, 0);
        assert_eq!(session_input(&b.shared)[2].joypad_mask & bit, 0);
        a.push_test_input(2, PortInput::default());
        assert_eq!(session_input(&a.shared)[2].joypad_mask & bit, 0);
    }

    #[test]
    fn suspending_gamepad_toggles_flag_and_drops_without_deadlock() {
        let mut cfg = SessionConfig::new(PathBuf::new(), PathBuf::new(), PathBuf::new());
        cfg.enable_gamepad = false;
        let session = EmuSession::spawn(cfg);
        assert!(!session.is_gamepad_suspended());
        session.set_gamepad_suspended(true);
        assert!(session.is_gamepad_suspended());
        session.set_gamepad_suspended(false);
        assert!(!session.is_gamepad_suspended());
        session.set_gamepad_suspended(true);
        drop(session);
    }
}
