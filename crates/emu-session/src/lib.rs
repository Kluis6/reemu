//! `emu-session`: orquestra o core num **processo filho descartável**
//! (`reemu-core-host`, um novo a cada `load` — ver `session.rs`), com uma
//! API de comandos (`load`/`pause`/`save state`/...) e saída de frames+áudio
//! por buffers compartilhados. Mais a state machine de foco
//! (`domain::focus::FocusManager`) que pausa/resume o core na transição
//! `GameFocused <-> MenuFocused`.
//!
//! O shell Tauri (etapa 03) consome isto: a surface nativa lê
//! `take_latest_frame()`, o `AudioSink` (etapa 06) lê `drain_audio()`, e os
//! comandos vêm de `#[tauri::command]`.

mod focus;
mod local_core;
mod session;

/// Imagem do anel do interop GL → Vulkan (B2) — o app monta o `InteropReply`.
pub use core_ipc::{InteropImage, NetplayEvent, RelayCredentials};
/// Campos de `NetplayEvent` que o pai lê na máquina de estados da partida
/// (`apps/desktop/src-tauri/src/netplay/flow.rs`).
pub use core_ipc::{PathKind, TransferWhat};
pub use focus::FocusController;
pub use session::{
    srm_path, D3d11InteropProvider, D3d11Share, EmuSession, InteropProvider, InteropReply,
    NetplayPrepareArgs, NetplaySink, RaHostMessage, RaHostSink, SessionConfig, SessionError,
    SessionState,
};

pub use core_loader_desktop::{gl_interop_wanted, is_ppsspp, AnalogState, RetroPadState};
/// Estado do RetroPad/analógico **deste processo** (o pai) — a thread de
/// gamepad e o teclado do shell escrevem aqui; a `EmuSession` manda o
/// snapshot pro processo filho por IPC. Não confundir com
/// `core_loader_desktop::retropad()`/`analog()`, que são os globais do
/// FILHO (lidos pelo `input_state_cb` do core).
pub use session::{
    analog, clear_live_seat_inputs, clear_live_seat_port, is_live_seat_guest_active,
    is_local_port0_muted, keyboard_analog, keyboard_pad, live_seat_analog, live_seat_pad,
    remote_analog, remote_pad, retropad, set_live_seat_guest_active, set_live_seat_rumble_sink,
    set_local_port0_muted,
};

/// Descoberta de cores instalados (`<dados>/cores/*_libretro.<suf>`) — probe
/// leve (dlopen sem `retro_init`), roda neste processo sem conflitar com o
/// core carregado no filho.
pub use core_loader_desktop::{
    core_info, core_version, discover_cores, installed_core_ids, DiscoveredCore,
};
