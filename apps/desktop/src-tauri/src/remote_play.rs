//! Integração do `crates/remote-play` no shell desktop Tauri:
//!
//! - Implementa as portas hexagonais [`RemoteLibraryProvider`],
//!   [`RemoteSessionController`] e [`RemoteInputSink`] sobre o `AppState`;
//! - Conecta o hub de mídia ao `reemu-video-pump` / `poll_frame` e ao
//!   `audio_desktop::tap` com fast-path atômico (custo zero desligado);
//! - Adquire/atualiza o [`WorkloadGuard`] no [`BackgroundRuntime`] para manter a
//!   transmissão ativa mesmo com o ReEmu minimizado na bandeja;
//! - Expõe comandos Tauri para a tela Configurações › TV e Transmissão.

use crate::app_error::AppError;
use crate::background::{BackgroundRuntime, ResourceCaps, WorkloadGuard, WorkloadSpec};
use crate::commands::{self, AppState};
use domain::core_loader::SystemCoreRepository;
use domain::library::RomRepository;
use remote_play::{
    ActiveCastSession, DiscoveredChromecast, PinStatusDto, RemoteGameEntry, RemoteGamepadFrame,
    RemoteInputSink, RemoteLibraryProvider, RemotePlayConfig, RemotePlayService, RemotePlayStatus,
    RemoteSessionController,
};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

pub const REMOTE_PLAY_EVENT: &str = "remote-play-status";

static GLOBAL_SERVICE: OnceLock<Arc<RemotePlayService>> = OnceLock::new();

pub struct RemotePlayState {
    pub service: Arc<RemotePlayService>,
    _bg_guard: Arc<Mutex<Option<WorkloadGuard>>>,
}

/// Fast-path chamado no `reemu-video-pump` e no `poll_frame`.
#[inline]
pub fn should_sample_video_frame() -> bool {
    GLOBAL_SERVICE
        .get()
        .is_some_and(|svc| svc.should_sample_video())
}

pub fn push_video_frame(w: u32, h: u32, rgba: Vec<u8>) {
    if let Some(svc) = GLOBAL_SERVICE.get() {
        svc.push_rgba_frame_with_aspect(w, h, 0.0, rgba);
    }
}

pub fn push_video_frame_with_aspect(w: u32, h: u32, aspect: f32, rgba: Vec<u8>) {
    if let Some(svc) = GLOBAL_SERVICE.get() {
        svc.push_rgba_frame_with_aspect(w, h, aspect, rgba);
    }
}

struct DesktopLibraryAdapter {
    app: AppHandle,
}

impl RemoteLibraryProvider for DesktopLibraryAdapter {
    fn list_games(&self) -> Vec<RemoteGameEntry> {
        let state = self.app.state::<AppState>();
        let Some(pool) = state.db.clone() else {
            return Vec::new();
        };
        let handle = tokio::runtime::Handle::try_current();
        let media_dir = state.media_dir.clone();
        let fut = async move {
            let repo = db::RomsRepo::new(pool.clone());
            let meta_repo = db::MetadataRepo::new(pool);
            let roms = repo.list().await.unwrap_or_default();
            let play_times = repo.play_times().await.unwrap_or_default();
            let summaries = meta_repo.library_summaries().await.unwrap_or_default();
            roms.into_iter()
                .map(|r| {
                    let meta = summaries.get(&r.id);
                    let title = r
                        .user_title
                        .clone()
                        .or_else(|| meta.map(|m| m.title.clone()))
                        .unwrap_or_else(|| commands::rom_title(&r));
                    let game_uuid = meta.and_then(|m| m.game_uuid.clone());
                    let (has_hero, has_logo) = match game_uuid.as_deref() {
                        Some(uuid) => (
                            has_cached_media(&media_dir, uuid, "hero"),
                            has_cached_media(&media_dir, uuid, "logo"),
                        ),
                        None => (false, false),
                    };
                    let platform_name = system_display_name(&r.system_id);
                    let play_time_secs = play_times.get(&r.id).copied().unwrap_or(0);
                    RemoteGameEntry {
                        rom_id: r.id,
                        title,
                        platform_id: r.system_id,
                        platform_name,
                        favorite: r.is_favorite,
                        last_played_at: r.last_played_at,
                        added_at: r.added_at,
                        play_time_secs,
                        game_uuid,
                        has_hero,
                        has_logo,
                    }
                })
                .collect::<Vec<_>>()
        };

        match handle {
            Ok(h) => tokio::task::block_in_place(|| h.block_on(fut)),
            Err(_) => tauri::async_runtime::block_on(fut),
        }
    }

    fn read_cover(&self, rom_id: &str) -> Option<Vec<u8>> {
        if rom_id.is_empty()
            || rom_id.len() > 80
            || !rom_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return None;
        }
        let state = self.app.state::<AppState>();
        for ext in ["png", "jpg", "jpeg", "webp"] {
            let path = state.covers_dir.join(format!("{rom_id}.{ext}"));
            if path.is_file() {
                if let Ok(bytes) = std::fs::read(path) {
                    return Some(bytes);
                }
            }
        }
        None
    }

    fn read_media(&self, game_uuid: &str, kind: &str) -> Option<Vec<u8>> {
        if !matches!(kind, "hero" | "logo" | "title")
            || game_uuid.is_empty()
            || game_uuid.len() > 64
            || !game_uuid
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return None;
        }
        let state = self.app.state::<AppState>();
        let dir = state.media_dir.join(game_uuid);
        for ext in ["jpg", "jpeg", "png", "webp"] {
            let p = dir.join(format!("{kind}.{ext}"));
            if p.is_file() {
                if let Ok(bytes) = std::fs::read(p) {
                    return Some(bytes);
                }
            }
        }
        None
    }

    fn active_rom_id(&self) -> Option<String> {
        let state = self.app.state::<AppState>();
        let rom = state
            .current_rom
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        rom
    }
}

struct DesktopSessionAdapter {
    app: AppHandle,
}

impl RemoteSessionController for DesktopSessionAdapter {
    fn launch_game(&self, rom_id: &str, core_id: Option<&str>) -> Result<(), String> {
        let app = self.app.clone();
        let rom_id = rom_id.to_owned();
        let requested_core = core_id.map(ToOwned::to_owned);
        let (tx, rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);

        tauri::async_runtime::spawn(async move {
            let outcome: Result<(), String> = async {
                let state = app.state::<AppState>();
                let pool = state
                    .db
                    .clone()
                    .ok_or_else(|| "SQLite indisponível ao abrir o jogo".to_owned())?;
                let rom_repo = db::RomsRepo::new(pool.clone());
                let rom = rom_repo
                    .get(&rom_id)
                    .await
                    .map_err(|e| format!("lendo ROM: {e}"))?
                    .ok_or_else(|| format!("ROM '{rom_id}' não encontrada"))?;

                let chosen_core = match requested_core {
                    Some(c) if !c.trim().is_empty() => Some(c),
                    _ => resolve_core_for_system(&pool, &state.cores_dir, &rom.system_id).await,
                };
                let core = chosen_core.ok_or_else(|| {
                    format!(
                        "Nenhum core instalado para '{}'. Instale em Configurações › Cores no PC.",
                        system_display_name(&rom.system_id)
                    )
                })?;

                log::info!(
                    "remote-play: iniciando ROM '{}' ({}) no core '{}'",
                    rom.id,
                    rom.system_id,
                    core
                );
                commands::load_game(
                    app.clone(),
                    core,
                    rom.file_path,
                    Some(rom.id.clone()),
                    Some(true),
                )
                .await
                .map_err(|e| e.message)?;

                // Garante foco no jogo e emulação despausada mesmo se a janela
                // do PC estiver minimizada na bandeja.
                state
                    .focus
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .set(domain::focus::InputFocus::GameFocused);
                if let Some(bg) = app.try_state::<BackgroundRuntime>() {
                    bg.set_game_running(true);
                }
                Ok(())
            }
            .await;

            if let Err(ref e) = outcome {
                log::warn!("remote-play: falha ao iniciar ROM {rom_id}: {e}");
            }
            let _ = tx.send(outcome);
        });

        tokio::task::block_in_place(|| {
            rx.recv_timeout(Duration::from_secs(45))
                .map_err(|_| "Tempo esgotado iniciando o jogo no PC".to_owned())?
        })
    }

    fn stop_game(&self) -> Result<(), String> {
        let app = self.app.clone();
        tauri::async_runtime::spawn(async move {
            let _ = commands::unload_game(app.clone()).await;
            if let Some(bg) = app.try_state::<BackgroundRuntime>() {
                bg.set_game_running(false);
            }
        });
        Ok(())
    }

    fn toggle_pause(&self) -> Result<(), String> {
        commands::toggle_and_emit(&self.app);
        Ok(())
    }

    fn quick_save(&self) -> Result<(), String> {
        commands::spawn_quick_state(self.app.clone(), true);
        Ok(())
    }

    fn quick_load(&self) -> Result<(), String> {
        commands::spawn_quick_state(self.app.clone(), false);
        Ok(())
    }
}

struct DesktopInputAdapter {
    app: AppHandle,
    last_masks: Mutex<[u16; 4]>,
}

impl DesktopInputAdapter {
    fn new(app: AppHandle) -> Self {
        Self {
            app,
            last_masks: Mutex::new([0; 4]),
        }
    }
}

impl RemoteInputSink for DesktopInputAdapter {
    fn apply_remote_gamepad(&self, frame: RemoteGamepadFrame) {
        let port = frame.port.min(3);
        emu_session::remote_pad().set_mask(port, frame.buttons_mask);
        emu_session::remote_analog().set_stick(port, 0, frame.left_stick.0, frame.left_stick.1);
        emu_session::remote_analog().set_stick(port, 1, frame.right_stick.0, frame.right_stick.1);
        emu_session::remote_analog().set_triggers(port, frame.triggers.0, frame.triggers.1);

        let state = self.app.state::<AppState>();
        if frame.menu_pressed {
            state.session.request_remote_menu();
        }

        // Em modo menu, converte bordas de subida de D-pad / A / B em pulsos
        // de navegação da interface do ReEmu.
        let prev = {
            let mut masks = self.last_masks.lock().unwrap_or_else(|p| p.into_inner());
            let old = masks[port];
            masks[port] = frame.buttons_mask;
            old
        };
        let rising = frame.buttons_mask & !prev;
        if rising != 0 {
            use input_desktop::NavPulse;
            if (rising & (1 << 4)) != 0 {
                state.session.push_remote_nav(NavPulse::Up);
            }
            if (rising & (1 << 5)) != 0 {
                state.session.push_remote_nav(NavPulse::Down);
            }
            if (rising & (1 << 6)) != 0 {
                state.session.push_remote_nav(NavPulse::Left);
            }
            if (rising & (1 << 7)) != 0 {
                state.session.push_remote_nav(NavPulse::Right);
            }
            if (rising & (1 << 8)) != 0 {
                state.session.push_remote_nav(NavPulse::Confirm);
            }
            if (rising & (1 << 0)) != 0 {
                state.session.push_remote_nav(NavPulse::Back);
            }
        }
    }

    fn clear_remote_port(&self, port: usize) {
        let p = port.min(3);
        emu_session::remote_pad().set_mask(p, 0);
        emu_session::remote_analog().set_stick(p, 0, 0, 0);
        emu_session::remote_analog().set_stick(p, 1, 0, 0);
        emu_session::remote_analog().set_triggers(p, 0, 0);
        self.last_masks.lock().unwrap_or_else(|e| e.into_inner())[p] = 0;
    }
}

async fn resolve_core_for_system(
    pool: &db::Db,
    cores_dir: &Path,
    system_id: &str,
) -> Option<String> {
    let sys_repo = db::SystemCoreRepo::new(pool.clone());
    let installed = emu_session::installed_core_ids(cores_dir);
    if let Ok(entries) = sys_repo.all().await {
        if let Some((_, pref)) = entries.into_iter().find(|(sys, _)| sys == system_id) {
            if installed.iter().any(|id| id == &pref) {
                return Some(pref);
            }
        }
    }
    // Usa o mapeamento canônico `core_catalog::system_ids(&core_id)`: nunca
    // abre um core de outro console por ordem alfabética (ex.: dolphin para NES).
    for core_id in &installed {
        if core_catalog::system_ids(core_id)
            .iter()
            .any(|s| s.eq_ignore_ascii_case(system_id))
        {
            return Some(core_id.clone());
        }
    }
    None
}

fn has_cached_media(media_dir: &Path, game_uuid: &str, kind: &str) -> bool {
    let dir = media_dir.join(game_uuid);
    ["jpg", "jpeg", "png", "webp"]
        .iter()
        .any(|ext| dir.join(format!("{kind}.{ext}")).is_file())
}

fn system_display_name(system_id: &str) -> String {
    match system_id {
        "nes" => "NES / Famicom",
        "snes" => "Super Nintendo",
        "n64" => "Nintendo 64",
        "gb" => "Game Boy",
        "gbc" => "Game Boy Color",
        "gba" => "Game Boy Advance",
        "nds" => "Nintendo DS",
        "gc" => "GameCube",
        "wii" => "Wii",
        "ps1" | "psx" => "PlayStation",
        "ps2" => "PlayStation 2",
        "psp" => "PSP",
        "megadrive" | "genesis" | "md" => "Mega Drive / Genesis",
        "mastersystem" | "sms" => "Master System",
        "gamegear" | "gg" => "Game Gear",
        "saturn" => "Sega Saturn",
        "dreamcast" | "dc" => "Dreamcast",
        "arcade" => "Arcade",
        "pce" | "pcengine" => "PC Engine",
        "atari2600" => "Atari 2600",
        other => return other.to_uppercase(),
    }
    .to_owned()
}

/// Inicializa o serviço `RemotePlayService`, integra com `audio_desktop::tap`
/// e `BackgroundRuntime`, e inicia automaticamente se estiver habilitado na config.
pub fn init(app: &AppHandle, base_dir: &Path) {
    let lib = Arc::new(DesktopLibraryAdapter { app: app.clone() });
    let ctrl = Arc::new(DesktopSessionAdapter { app: app.clone() });
    let input = Arc::new(DesktopInputAdapter::new(app.clone()));
    let service = Arc::new(RemotePlayService::new(
        base_dir.to_path_buf(),
        Some(lib),
        Some(ctrl),
        Some(input),
    ));
    service.set_ffmpeg_bin(crate::gamelog::discover_ffmpeg_bin(base_dir));

    let _ = GLOBAL_SERVICE.set(Arc::clone(&service));

    // Hook de áudio em tempo real (fast-path atômico no tap).
    let media_for_audio = Arc::clone(service.media());
    audio_desktop::tap::set_stream_audio_hook(Some(Arc::new(move |samples, rate| {
        media_for_audio.push_pcm_audio(samples, rate);
    })));

    // Integração com o coordenador agnóstico de bandeja (`BackgroundRuntime`).
    let bg_guard: Arc<Mutex<Option<WorkloadGuard>>> = Arc::new(Mutex::new(None));
    let bg_guard_hook = Arc::clone(&bg_guard);
    let app_hook = app.clone();
    let svc_hook = Arc::clone(&service);
    service.set_state_change_hook(Arc::new(move |running, active_stream| {
        let bg = app_hook.state::<BackgroundRuntime>();
        let mut slot = bg_guard_hook.lock().unwrap_or_else(|p| p.into_inner());
        if !running {
            *slot = None;
        } else {
            let caps = if active_stream {
                ResourceCaps::NETWORK_IO
                    .union(ResourceCaps::VIDEO_SURFACE)
                    .union(ResourceCaps::AUDIO_OUTPUT)
                    .union(ResourceCaps::CONTROLLER_INPUT)
            } else {
                ResourceCaps::NETWORK_IO
            };
            let title = if active_stream {
                "TV e Transmissão (sessão ativa)"
            } else {
                "TV e Transmissão (aguardando na rede)"
            };
            *slot = Some(bg.acquire(WorkloadSpec::new("remote_play", title, caps)));
        }
        drop(slot);
        let _ = app_hook.emit(REMOTE_PLAY_EVENT, svc_hook.status());
    }));

    if service.config().enabled {
        let rt = tauri::async_runtime::handle();
        if let Err(e) = service.start(rt.inner()) {
            log::warn!("remote-play: falha ao iniciar automaticamente: {e}");
        }
    }

    app.manage(RemotePlayState {
        service,
        _bg_guard: bg_guard,
    });
}

#[tauri::command]
pub fn remote_play_status(state: State<'_, RemotePlayState>) -> RemotePlayStatus {
    state.service.status()
}

#[tauri::command]
pub fn remote_play_update_config(
    app: AppHandle,
    state: State<'_, RemotePlayState>,
    config: RemotePlayConfig,
) -> Result<RemotePlayStatus, AppError> {
    let rt = tauri::async_runtime::handle();
    let status = state
        .service
        .update_config(config, rt.inner())
        .map_err(AppError::from)?;
    let _ = app.emit(REMOTE_PLAY_EVENT, &status);
    Ok(status)
}

#[tauri::command]
pub fn remote_play_generate_pin(app: AppHandle, state: State<'_, RemotePlayState>) -> PinStatusDto {
    let pin = state.service.generate_pin();
    let _ = app.emit(REMOTE_PLAY_EVENT, state.service.status());
    pin
}

#[tauri::command]
pub fn remote_play_revoke_client(
    app: AppHandle,
    state: State<'_, RemotePlayState>,
    client_id: String,
) -> RemotePlayStatus {
    let status = state.service.revoke_client(&client_id);
    let _ = app.emit(REMOTE_PLAY_EVENT, &status);
    status
}

#[tauri::command]
pub fn remote_play_set_gamepad_port(
    app: AppHandle,
    state: State<'_, RemotePlayState>,
    gamepad_id: String,
    port: usize,
) -> Result<RemotePlayStatus, AppError> {
    let status = state
        .service
        .set_gamepad_port(&gamepad_id, port)
        .map_err(AppError::from)?;
    let _ = app.emit(REMOTE_PLAY_EVENT, &status);
    Ok(status)
}

#[tauri::command]
pub async fn remote_play_scan_chromecasts(
    app: AppHandle,
    state: State<'_, RemotePlayState>,
) -> Result<Vec<DiscoveredChromecast>, AppError> {
    let svc = Arc::clone(&state.service);
    let found = tauri::async_runtime::spawn_blocking(move || {
        svc.scan_chromecasts(Duration::from_millis(2200))
    })
    .await
    .map_err(|e| AppError::from(e.to_string()))?;
    let _ = app.emit(REMOTE_PLAY_EVENT, state.service.status());
    Ok(found)
}

#[tauri::command]
pub async fn remote_play_cast_to(
    app: AppHandle,
    state: State<'_, RemotePlayState>,
    device_id: String,
) -> Result<ActiveCastSession, AppError> {
    let rt = tauri::async_runtime::handle();
    let session = state
        .service
        .cast_to_device(&device_id, rt.inner())
        .await
        .map_err(AppError::from)?;
    let _ = app.emit(REMOTE_PLAY_EVENT, state.service.status());
    Ok(session)
}

#[tauri::command]
pub async fn remote_play_stop_cast(
    app: AppHandle,
    state: State<'_, RemotePlayState>,
) -> Result<(), AppError> {
    state.service.stop_cast().await.map_err(AppError::from)?;
    let _ = app.emit(REMOTE_PLAY_EVENT, state.service.status());
    Ok(())
}
