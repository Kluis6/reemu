//! `remote-play`: transmissão em rede local (LAN) do ReEmu para
//! **Google Chromecast / Google TV**, **Apple TV (Moonlight / GameStream)** e
//! **gamepads híbridos Bluetooth / Wi-Fi**.
//!
//! Arquitetura hexagonal: este crate não depende de Tauri nem de `db`; o shell
//! desktop implementa [`RemoteLibraryProvider`], [`RemoteSessionController`] e
//! [`RemoteInputSink`].

pub mod cast;
pub mod cast_proto;
pub mod config;
pub mod h264;
pub mod lan_server;
pub mod mdns;
pub mod media;
pub mod moonlight;
pub mod web_assets;
pub mod webrtc_stream;

pub use cast::ActiveCastSession;
pub use config::{
    ActivePin, ClientKind, EncoderPreference, InputMode, PairedClient, RemotePlayConfig,
    VideoResolution, DEFAULT_LAN_PORT, DEFAULT_MOONLIGHT_HTTPS_PORT, DEFAULT_MOONLIGHT_HTTP_PORT,
    DEFAULT_MOONLIGHT_RTSP_PORT, GOOGLE_DEFAULT_MEDIA_RECEIVER_ID,
};
pub use mdns::DiscoveredChromecast;
pub use media::MediaHub;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteGameEntry {
    pub rom_id: String,
    pub title: String,
    pub platform_id: String,
    pub platform_name: String,
    pub favorite: bool,
    pub last_played_at: Option<i64>,
    pub added_at: i64,
    pub play_time_secs: u64,
    pub game_uuid: Option<String>,
    pub has_hero: bool,
    pub has_logo: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteGamepadFrame {
    pub port: usize,
    pub buttons_mask: u16,
    pub left_stick: (i16, i16),
    pub right_stick: (i16, i16),
    pub triggers: (u16, u16),
    pub menu_pressed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveRemoteSession {
    pub id: String,
    pub label: String,
    pub kind: ClientKind,
    pub connected_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectedRemoteGamepad {
    pub id: String,
    pub name: String,
    pub peer_ip: String,
    pub port: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinStatusDto {
    pub code: String,
    pub remaining_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePlayStatus {
    pub running: bool,
    pub lan_ip: String,
    pub tv_url: String,
    pub gamepad_url: String,
    pub receiver_url: String,
    pub config: RemotePlayConfig,
    pub active_pin: Option<PinStatusDto>,
    pub discovered_chromecasts: Vec<DiscoveredChromecast>,
    pub active_cast: Option<ActiveCastSession>,
    pub active_sessions: Vec<ActiveRemoteSession>,
    pub remote_gamepads: Vec<ConnectedRemoteGamepad>,
    pub active_viewers: usize,
}

/// Porta hexagonal: acesso somente-leitura à biblioteca, capas e mídias do ReEmu.
pub trait RemoteLibraryProvider: Send + Sync {
    fn list_games(&self) -> Vec<RemoteGameEntry>;
    fn read_cover(&self, rom_id: &str) -> Option<Vec<u8>>;
    fn read_media(&self, _game_uuid: &str, _kind: &str) -> Option<Vec<u8>> {
        None
    }
    fn active_rom_id(&self) -> Option<String>;
}

/// Porta hexagonal: controle de sessão de jogo no ReEmu.
pub trait RemoteSessionController: Send + Sync {
    fn launch_game(&self, rom_id: &str, core_id: Option<&str>) -> Result<(), String>;
    fn stop_game(&self) -> Result<(), String>;
    fn toggle_pause(&self) -> Result<(), String>;
    fn quick_save(&self) -> Result<(), String>;
    fn quick_load(&self) -> Result<(), String>;
}

/// Porta hexagonal: injeção de entrada de gamepads remotos (TV BT / Wi-Fi).
pub trait RemoteInputSink: Send + Sync {
    fn apply_remote_gamepad(&self, frame: RemoteGamepadFrame);
    fn clear_remote_port(&self, port: usize);
}

/// Callback opcional para notificar o shell (ex.: atualizar `BackgroundRuntime`
/// quando sessões ou viewers entram/saem).
pub type StateChangeHook = Arc<dyn Fn(bool, bool) + Send + Sync>;

type CoverAsset = (&'static str, Arc<Vec<u8>>);

#[derive(Debug, Clone)]
struct LiveRemoteGamepad {
    id: String,
    conn_id: String,
    sub_slot: usize,
    device_key: String,
    name: String,
    peer_ip: String,
    port: usize,
    manual_override: bool,
    last_frame: RemoteGamepadFrame,
}

impl LiveRemoteGamepad {
    fn to_dto(&self) -> ConnectedRemoteGamepad {
        ConnectedRemoteGamepad {
            id: self.id.clone(),
            name: self.name.clone(),
            peer_ip: self.peer_ip.clone(),
            port: self.port,
        }
    }
}

fn stick_magnitude(stick: (i16, i16)) -> i32 {
    i32::from(stick.0).abs() + i32::from(stick.1).abs()
}

fn merge_gamepad_frames_for_port<'a, I>(port: usize, frames: I) -> Option<RemoteGamepadFrame>
where
    I: IntoIterator<Item = &'a RemoteGamepadFrame>,
{
    let mut count = 0usize;
    let mut merged = RemoteGamepadFrame {
        port,
        ..RemoteGamepadFrame::default()
    };
    for f in frames {
        count += 1;
        merged.buttons_mask |= f.buttons_mask;
        merged.menu_pressed |= f.menu_pressed;
        if stick_magnitude(f.left_stick) > stick_magnitude(merged.left_stick) {
            merged.left_stick = f.left_stick;
        }
        if stick_magnitude(f.right_stick) > stick_magnitude(merged.right_stick) {
            merged.right_stick = f.right_stick;
        }
        merged.triggers.0 = merged.triggers.0.max(f.triggers.0);
        merged.triggers.1 = merged.triggers.1.max(f.triggers.1);
    }
    (count > 0).then_some(merged)
}

fn pick_lowest_free_port(occupied: &[usize], reserve_pc_player1: bool) -> usize {
    let start = usize::from(reserve_pc_player1);
    for offset in 0..4 {
        let candidate = (start + offset) % 4;
        if !occupied.contains(&candidate) {
            return candidate;
        }
    }
    start.min(3)
}

pub struct SharedCore {
    pub data_dir: PathBuf,
    pub config: Mutex<RemotePlayConfig>,
    pub media: Arc<MediaHub>,
    pub h264: Arc<h264::H264StreamHub>,
    pub library: Option<Arc<dyn RemoteLibraryProvider>>,
    pub session_ctrl: Option<Arc<dyn RemoteSessionController>>,
    pub input_sink: Option<Arc<dyn RemoteInputSink>>,
    active_pin: Mutex<Option<ActivePin>>,
    ephemeral_cast_token: Mutex<Option<String>>,
    discovered_chromecasts: Mutex<Vec<DiscoveredChromecast>>,
    active_cast: Mutex<Option<ActiveCastSession>>,
    active_sessions: Mutex<Vec<ActiveRemoteSession>>,
    remote_gamepads: Mutex<Vec<LiveRemoteGamepad>>,
    cover_thumb_cache: Mutex<std::collections::HashMap<String, CoverAsset>>,
    state_hook: Mutex<Option<StateChangeHook>>,
    running: AtomicBool,
}

impl SharedCore {
    pub fn current_pin_code(&self) -> Option<String> {
        let mut guard = self.active_pin.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(pin) = guard.as_ref() {
            if pin.remaining_secs() > 0 {
                return Some(pin.code.clone());
            }
        }
        // Gera automaticamente um PIN sob demanda se necessário? Não: por
        // segurança exige geração explícita na UI, retornando None se expirou.
        *guard = None;
        None
    }

    pub fn accept_lan_pin(&self, candidate: &str) -> bool {
        const MAX_FAILED_ATTEMPTS: u8 = 5;
        let mut guard = self.active_pin.lock().unwrap_or_else(|p| p.into_inner());
        let Some(pin) = guard.as_mut() else {
            return false;
        };
        let valid = pin.is_valid(candidate);
        if !valid {
            pin.failed_attempts += 1;
        }
        if valid || pin.remaining_secs() == 0 || pin.failed_attempts >= MAX_FAILED_ATTEMPTS {
            *guard = None;
        }
        valid
    }

    pub fn verify_token(&self, token: Option<&str>) -> bool {
        let Some(tok) = token.map(str::trim).filter(|t| !t.is_empty()) else {
            return false;
        };
        if self
            .ephemeral_cast_token
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_deref()
            == Some(tok)
        {
            return true;
        }
        let hash = config::hash_secret(tok);
        let cfg = self.config.lock().unwrap_or_else(|p| p.into_inner());
        cfg.paired_clients.iter().any(|c| c.secret_hash == hash)
    }

    pub fn register_paired_client(&self, client: PairedClient) {
        let mut cfg = self.config.lock().unwrap_or_else(|p| p.into_inner());
        cfg.paired_clients.retain(|c| c.id != client.id);
        cfg.paired_clients.push(client);
        let _ = cfg.save(&self.data_dir);
    }

    pub fn revoke_client_by_id(&self, id: &str) {
        let mut cfg = self.config.lock().unwrap_or_else(|p| p.into_inner());
        cfg.paired_clients.retain(|c| c.id != id);
        let _ = cfg.save(&self.data_dir);
    }

    /// Devolve miniatura JPEG leve da capa (cacheada em RAM) para carregamento
    /// instantâneo na TV webOS / Google TV.
    pub fn get_cover_asset(
        &self,
        rom_id: &str,
        max_width: Option<u32>,
    ) -> Option<(&'static str, Arc<Vec<u8>>)> {
        let target_w = max_width.unwrap_or(0).clamp(0, 720);
        let cache_key = format!("{rom_id}:{target_w}");
        if let Some(hit) = self
            .cover_thumb_cache
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&cache_key)
            .cloned()
        {
            return Some(hit);
        }

        let raw = self.library.as_ref()?.read_cover(rom_id)?;
        let result: (&'static str, Arc<Vec<u8>>) = if target_w > 0 && raw.starts_with(b"\x89PNG") {
            match media::transcode_png_to_jpeg_thumb(&raw, target_w, 80) {
                Some(jpg) => ("image/jpeg", Arc::new(jpg)),
                None => ("image/png", Arc::new(raw)),
            }
        } else {
            let ct = if raw.starts_with(b"\x89PNG") {
                "image/png"
            } else if raw.starts_with(b"RIFF") {
                "image/webp"
            } else {
                "image/jpeg"
            };
            (ct, Arc::new(raw))
        };

        let mut cache = self
            .cover_thumb_cache
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if cache.len() > 400 {
            cache.clear();
        }
        cache.insert(cache_key, result.clone());
        Some(result)
    }

    pub fn register_active_session(
        self: &Arc<Self>,
        label: String,
        kind: ClientKind,
    ) -> SessionGuard {
        let id = uuid::Uuid::new_v4().to_string();
        let entry = ActiveRemoteSession {
            id: id.clone(),
            label,
            kind,
            connected_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        };
        self.active_sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(entry);
        self.notify_hook();
        SessionGuard {
            core: Arc::clone(self),
            id,
        }
    }

    pub fn touch_active_session(&self, label: &str) {
        let mut guard = self
            .active_sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if !guard.iter().any(|s| s.label == label) {
            guard.push(ActiveRemoteSession {
                id: uuid::Uuid::new_v4().to_string(),
                label: label.to_owned(),
                kind: ClientKind::AppleTvMoonlight,
                connected_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            });
        }
        drop(guard);
        self.notify_hook();
    }

    pub fn register_remote_input_connection(
        self: &Arc<Self>,
        conn_id: String,
        name: String,
        peer_ip: String,
    ) -> GamepadGuard {
        let (reserve_p1, saved_override) = {
            let cfg = self.config.lock().unwrap_or_else(|p| p.into_inner());
            let key = format!("{peer_ip}:{name}:0");
            (
                cfg.reserve_pc_player1,
                cfg.gamepad_port_overrides
                    .get(&key)
                    .copied()
                    .filter(|p| *p < 4),
            )
        };
        {
            let mut pads = self
                .remote_gamepads
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            let occupied: Vec<usize> = pads.iter().map(|g| g.port).collect();
            let port =
                saved_override.unwrap_or_else(|| pick_lowest_free_port(&occupied, reserve_p1));
            pads.push(LiveRemoteGamepad {
                id: format!("{conn_id}:0"),
                conn_id: conn_id.clone(),
                sub_slot: 0,
                device_key: format!("{peer_ip}:{name}:0"),
                name,
                peer_ip,
                port,
                manual_override: saved_override.is_some(),
                last_frame: RemoteGamepadFrame {
                    port,
                    ..RemoteGamepadFrame::default()
                },
            });
        }
        self.notify_hook();
        GamepadGuard {
            core: Arc::clone(self),
            conn_id,
        }
    }

    pub fn submit_remote_gamepad_frame(
        &self,
        conn_id: &str,
        base_name: &str,
        peer_ip: &str,
        sub_slot: usize,
        explicit_port: Option<usize>,
        mut frame: RemoteGamepadFrame,
    ) {
        let slot = sub_slot.min(3);
        let (input_mode, reserve_p1, saved_override) = {
            let cfg = self.config.lock().unwrap_or_else(|p| p.into_inner());
            let key = format!("{peer_ip}:{base_name}:{slot}");
            (
                cfg.input_mode,
                cfg.reserve_pc_player1,
                cfg.gamepad_port_overrides
                    .get(&key)
                    .copied()
                    .filter(|p| *p < 4),
            )
        };
        if input_mode == InputMode::PcOnly {
            return;
        }

        let mut old_port_to_sync: Option<usize> = None;
        let mut topology_changed = false;
        let (target_port, merged_target, merged_old) = {
            let mut pads = self
                .remote_gamepads
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            let pad_id = format!("{conn_id}:{slot}");
            let idx = if let Some(existing) = pads.iter().position(|g| g.id == pad_id) {
                existing
            } else {
                let occupied: Vec<usize> = pads.iter().map(|g| g.port).collect();
                let assigned = explicit_port
                    .map(|p| p.min(3))
                    .or(saved_override)
                    .unwrap_or_else(|| pick_lowest_free_port(&occupied, reserve_p1));
                let display_name = if slot == 0 {
                    base_name.to_owned()
                } else {
                    format!("{base_name} #{}", slot + 1)
                };
                pads.push(LiveRemoteGamepad {
                    id: pad_id,
                    conn_id: conn_id.to_owned(),
                    sub_slot: slot,
                    device_key: format!("{peer_ip}:{base_name}:{slot}"),
                    name: display_name,
                    peer_ip: peer_ip.to_owned(),
                    port: assigned,
                    manual_override: explicit_port.is_some() || saved_override.is_some(),
                    last_frame: RemoteGamepadFrame::default(),
                });
                topology_changed = true;
                pads.len() - 1
            };

            if let Some(req_port) = explicit_port.map(|p| p.min(3)) {
                if pads[idx].port != req_port {
                    old_port_to_sync = Some(pads[idx].port);
                    pads[idx].port = req_port;
                    pads[idx].manual_override = true;
                    topology_changed = true;
                }
            }

            let target = pads[idx].port;
            frame.port = target;
            pads[idx].last_frame = frame;

            let merged_t = merge_gamepad_frames_for_port(
                target,
                pads.iter()
                    .filter(|g| g.port == target)
                    .map(|g| &g.last_frame),
            );
            let merged_o = old_port_to_sync.map(|old_p| {
                (
                    old_p,
                    merge_gamepad_frames_for_port(
                        old_p,
                        pads.iter()
                            .filter(|g| g.port == old_p)
                            .map(|g| &g.last_frame),
                    ),
                )
            });
            (target, merged_t, merged_o)
        };

        if let Some(sink) = self.input_sink.as_ref() {
            if let Some((old_p, maybe_frame)) = merged_old {
                match maybe_frame {
                    Some(f) => sink.apply_remote_gamepad(f),
                    None => sink.clear_remote_port(old_p),
                }
            }
            match merged_target {
                Some(f) => sink.apply_remote_gamepad(f),
                None => sink.clear_remote_port(target_port),
            }
        }
        if topology_changed {
            self.notify_hook();
        }
    }

    pub fn set_remote_gamepad_port(&self, gamepad_id: &str, new_port: usize) -> Result<(), String> {
        if new_port >= 4 {
            return Err("Porta inválida: escolha entre Jogador 1 e Jogador 4".to_owned());
        }
        let (device_key, old_port, merged_old, merged_new, pc_only) = {
            let mut pads = self
                .remote_gamepads
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            let Some(idx) = pads.iter().position(|g| g.id == gamepad_id) else {
                return Err("Controle remoto não está mais conectado".to_owned());
            };
            let old = pads[idx].port;
            pads[idx].port = new_port;
            pads[idx].manual_override = true;
            pads[idx].last_frame.port = new_port;
            let key = pads[idx].device_key.clone();

            let merged_o = merge_gamepad_frames_for_port(
                old,
                pads.iter().filter(|g| g.port == old).map(|g| &g.last_frame),
            );
            let merged_n = merge_gamepad_frames_for_port(
                new_port,
                pads.iter()
                    .filter(|g| g.port == new_port)
                    .map(|g| &g.last_frame),
            );
            let pc_only = self
                .config
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .input_mode
                == InputMode::PcOnly;
            (key, old, merged_o, merged_n, pc_only)
        };

        {
            let mut cfg = self.config.lock().unwrap_or_else(|p| p.into_inner());
            cfg.gamepad_port_overrides.insert(device_key, new_port);
            let _ = cfg.save(&self.data_dir);
        }

        if !pc_only {
            if let Some(sink) = self.input_sink.as_ref() {
                if old_port != new_port {
                    match merged_old {
                        Some(f) => sink.apply_remote_gamepad(f),
                        None => sink.clear_remote_port(old_port),
                    }
                }
                match merged_new {
                    Some(f) => sink.apply_remote_gamepad(f),
                    None => sink.clear_remote_port(new_port),
                }
            }
        }
        self.notify_hook();
        Ok(())
    }

    fn rebalance_ports_for_config(&self, input_mode: InputMode, reserve_pc_player1: bool) {
        let snapshots: [Option<RemoteGamepadFrame>; 4] = {
            let mut pads = self
                .remote_gamepads
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if reserve_pc_player1 {
                for idx in 0..pads.len() {
                    if pads[idx].port == 0 && !pads[idx].manual_override {
                        let occupied: Vec<usize> = pads
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| *i != idx)
                            .map(|(_, g)| g.port)
                            .collect();
                        let next_p = pick_lowest_free_port(&occupied, true);
                        pads[idx].port = next_p;
                        pads[idx].last_frame.port = next_p;
                    }
                }
            }
            std::array::from_fn(|port| {
                merge_gamepad_frames_for_port(
                    port,
                    pads.iter()
                        .filter(|g| g.port == port)
                        .map(|g| &g.last_frame),
                )
            })
        };

        if let Some(sink) = self.input_sink.as_ref() {
            for (port, maybe_frame) in snapshots.into_iter().enumerate() {
                if input_mode == InputMode::PcOnly {
                    sink.clear_remote_port(port);
                } else {
                    match maybe_frame {
                        Some(mut f) => {
                            f.menu_pressed = false;
                            sink.apply_remote_gamepad(f);
                        }
                        None => sink.clear_remote_port(port),
                    }
                }
            }
        }
    }

    fn notify_hook(&self) {
        let running = self.running.load(Ordering::Acquire);
        let active_stream = self.media.viewer_count() > 0
            || !self
                .active_sessions
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .is_empty()
            || !self
                .remote_gamepads
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .is_empty();
        if let Some(hook) = self
            .state_hook
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .cloned()
        {
            hook(running, active_stream);
        }
    }
}

pub struct SessionGuard {
    core: Arc<SharedCore>,
    id: String,
}

impl Drop for SessionGuard {
    fn drop(&mut self) {
        self.core
            .active_sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retain(|s| s.id != self.id);
        self.core.notify_hook();
    }
}

pub struct GamepadGuard {
    core: Arc<SharedCore>,
    conn_id: String,
}

impl Drop for GamepadGuard {
    fn drop(&mut self) {
        let affected: Vec<(usize, Option<RemoteGamepadFrame>)> = {
            let mut pads = self
                .core
                .remote_gamepads
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            let mut ports = Vec::new();
            pads.retain(|g| {
                if g.conn_id == self.conn_id {
                    if !ports.contains(&g.port) {
                        ports.push(g.port);
                    }
                    false
                } else {
                    true
                }
            });
            ports
                .into_iter()
                .map(|port| {
                    let merged = merge_gamepad_frames_for_port(
                        port,
                        pads.iter()
                            .filter(|g| g.port == port)
                            .map(|g| &g.last_frame),
                    );
                    (port, merged)
                })
                .collect()
        };

        if let Some(sink) = self.core.input_sink.as_ref() {
            for (port, maybe_frame) in affected {
                match maybe_frame {
                    Some(mut f) => {
                        f.menu_pressed = false;
                        sink.apply_remote_gamepad(f);
                    }
                    None => sink.clear_remote_port(port),
                }
            }
        }
        self.core.notify_hook();
    }
}

struct RunningHandles {
    stop_tx: watch::Sender<bool>,
    mdns_stop: Arc<AtomicBool>,
}

/// Fachada principal gerenciada pelo shell Tauri do ReEmu.
pub struct RemotePlayService {
    core: Arc<SharedCore>,
    handles: Mutex<Option<RunningHandles>>,
}

impl RemotePlayService {
    pub fn new(
        data_dir: PathBuf,
        library: Option<Arc<dyn RemoteLibraryProvider>>,
        session_ctrl: Option<Arc<dyn RemoteSessionController>>,
        input_sink: Option<Arc<dyn RemoteInputSink>>,
    ) -> Self {
        let cfg = RemotePlayConfig::load(&data_dir);
        let media = Arc::new(MediaHub::new(
            cfg.resolution,
            cfg.target_fps,
            cfg.jpeg_quality,
        ));
        let h264 = Arc::new(h264::H264StreamHub::new(
            cfg.resolution,
            cfg.target_fps,
            cfg.bitrate_kbps,
            cfg.encoder,
        ));
        let core = Arc::new(SharedCore {
            data_dir,
            config: Mutex::new(cfg),
            media,
            h264,
            library,
            session_ctrl,
            input_sink,
            active_pin: Mutex::new(None),
            ephemeral_cast_token: Mutex::new(None),
            discovered_chromecasts: Mutex::new(Vec::new()),
            active_cast: Mutex::new(None),
            active_sessions: Mutex::new(Vec::new()),
            remote_gamepads: Mutex::new(Vec::new()),
            cover_thumb_cache: Mutex::new(std::collections::HashMap::new()),
            state_hook: Mutex::new(None),
            running: AtomicBool::new(false),
        });
        Self {
            core,
            handles: Mutex::new(None),
        }
    }

    pub fn set_state_change_hook(&self, hook: StateChangeHook) {
        *self
            .core
            .state_hook
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(hook);
    }

    pub fn media(&self) -> &Arc<MediaHub> {
        &self.core.media
    }

    pub fn set_ffmpeg_bin(&self, path: Option<PathBuf>) {
        self.core.h264.set_ffmpeg_bin(path);
    }

    #[inline]
    pub fn should_sample_video(&self) -> bool {
        self.core.media.should_sample_video()
    }

    pub fn push_rgba_frame_with_aspect(&self, w: u32, h: u32, aspect: f32, rgba: Vec<u8>) {
        let want_h264 = self.core.h264.has_viewers();
        let want_jpeg = self.core.media.jpeg_viewer_count() > 0;
        if want_h264 && want_jpeg {
            self.core.h264.push_rgba_frame(w, h, aspect, rgba.clone());
            self.core
                .media
                .push_rgba_frame_with_aspect(w, h, aspect, rgba);
        } else if want_h264 {
            self.core.h264.push_rgba_frame(w, h, aspect, rgba);
        } else if want_jpeg {
            self.core
                .media
                .push_rgba_frame_with_aspect(w, h, aspect, rgba);
        }
    }

    pub fn config(&self) -> RemotePlayConfig {
        self.core
            .config
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn is_running(&self) -> bool {
        self.core.running.load(Ordering::Acquire)
    }

    /// Inicia os servidores LAN, Moonlight (Apple TV) e anunciante mDNS usando o
    /// runtime Tokio fornecido.
    pub fn start(&self, rt: &tokio::runtime::Handle) -> Result<(), String> {
        let mut handles_guard = self.handles.lock().unwrap_or_else(|p| p.into_inner());
        if handles_guard.is_some() {
            return Ok(());
        }

        let cfg = self.config();
        self.core
            .media
            .update_quality(cfg.resolution, cfg.target_fps, cfg.jpeg_quality);
        self.core.media.set_enabled(true);

        let (stop_tx, stop_rx) = watch::channel(false);
        let mdns_stop = Arc::new(AtomicBool::new(false));

        // 1. Servidor LAN HTTP + WebSocket (Google TV, Cast Receiver, Controle Wi-Fi)
        let lan_core = Arc::clone(&self.core);
        let lan_stop = stop_rx.clone();
        rt.spawn(async move {
            lan_server::run_lan_server(lan_core, lan_stop).await;
        });

        // 2. Servidor Moonlight / GameStream (Apple TV)
        if cfg.moonlight_enabled {
            let cert = Arc::new(moonlight::HostIdentityCert::load_or_generate(
                &self.core.data_dir,
                &cfg.host_name,
            )?);
            let ml_core = Arc::clone(&self.core);
            let ml_stop = stop_rx.clone();
            rt.spawn(async move {
                moonlight::run_moonlight_servers(ml_core, cert, ml_stop).await;
            });
        }

        // 3. Anunciante mDNS (_nvstream._tcp.local + _reemu._tcp.local)
        let ip = config::detect_lan_ipv4();
        let mut anns = vec![mdns::ServiceAnnouncement {
            service_type: mdns::SERVICE_REEMU.to_owned(),
            instance_name: cfg.host_name.clone(),
            host_label: "reemu-host".to_owned(),
            ip,
            port: cfg.lan_port,
            txt: vec![
                ("uuid".into(), cfg.host_uuid.clone()),
                ("ver".into(), env!("CARGO_PKG_VERSION").into()),
            ],
        }];
        if cfg.moonlight_enabled {
            anns.push(mdns::ServiceAnnouncement {
                service_type: mdns::SERVICE_NVSTREAM.to_owned(),
                instance_name: cfg.host_name.clone(),
                host_label: "reemu-host".to_owned(),
                ip,
                port: cfg.moonlight_http_port,
                txt: vec![("uuid".into(), cfg.host_uuid.clone())],
            });
        }
        let mdns_stop_clone = Arc::clone(&mdns_stop);
        let _ = std::thread::Builder::new()
            .name("reemu-mdns".into())
            .spawn(move || {
                mdns::run_mdns_advertiser(anns, mdns_stop_clone);
            });

        self.core.running.store(true, Ordering::Release);
        *handles_guard = Some(RunningHandles { stop_tx, mdns_stop });
        drop(handles_guard);
        self.core.notify_hook();
        Ok(())
    }

    pub fn stop(&self) {
        let mut handles_guard = self.handles.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(h) = handles_guard.take() {
            let _ = h.stop_tx.send(true);
            h.mdns_stop.store(true, Ordering::Release);
        }
        self.core.media.set_enabled(false);
        self.core.running.store(false, Ordering::Release);
        *self
            .core
            .active_cast
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = None;
        drop(handles_guard);
        self.core.notify_hook();
    }

    pub fn update_config(
        &self,
        new_cfg: RemotePlayConfig,
        rt: &tokio::runtime::Handle,
    ) -> Result<RemotePlayStatus, String> {
        let prev_enabled = self.is_running();
        let restart_needed = {
            let prev = self.core.config.lock().unwrap_or_else(|p| p.into_inner());
            prev.lan_port != new_cfg.lan_port
                || prev.moonlight_enabled != new_cfg.moonlight_enabled
                || prev.moonlight_http_port != new_cfg.moonlight_http_port
                || prev.moonlight_https_port != new_cfg.moonlight_https_port
                || prev.host_name != new_cfg.host_name
        };

        new_cfg.save(&self.core.data_dir)?;
        self.core.media.update_quality(
            new_cfg.resolution,
            new_cfg.target_fps,
            new_cfg.jpeg_quality,
        );
        self.core.h264.update_settings(
            new_cfg.resolution,
            new_cfg.target_fps,
            new_cfg.bitrate_kbps,
            new_cfg.encoder,
        );
        let should_run = new_cfg.enabled;
        let new_input_mode = new_cfg.input_mode;
        let new_reserve_p1 = new_cfg.reserve_pc_player1;
        *self.core.config.lock().unwrap_or_else(|p| p.into_inner()) = new_cfg;
        self.core
            .rebalance_ports_for_config(new_input_mode, new_reserve_p1);

        if !should_run && prev_enabled {
            self.stop();
        } else if should_run && (!prev_enabled || restart_needed) {
            if prev_enabled {
                self.stop();
            }
            self.start(rt)?;
        }

        Ok(self.status())
    }

    pub fn generate_pin(&self) -> PinStatusDto {
        let pin = ActivePin::generate();
        let dto = PinStatusDto {
            code: pin.code.clone(),
            remaining_secs: pin.remaining_secs(),
        };
        *self
            .core
            .active_pin
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(pin);
        dto
    }

    pub fn revoke_client(&self, client_id: &str) -> RemotePlayStatus {
        self.core.revoke_client_by_id(client_id);
        self.status()
    }

    pub fn set_gamepad_port(
        &self,
        gamepad_id: &str,
        port: usize,
    ) -> Result<RemotePlayStatus, String> {
        self.core.set_remote_gamepad_port(gamepad_id, port)?;
        Ok(self.status())
    }

    pub fn scan_chromecasts(&self, timeout: Duration) -> Vec<DiscoveredChromecast> {
        let found = mdns::discover_chromecasts(timeout);
        *self
            .core
            .discovered_chromecasts
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = found.clone();
        found
    }

    pub async fn cast_to_device(
        &self,
        device_id: &str,
        rt: &tokio::runtime::Handle,
    ) -> Result<ActiveCastSession, String> {
        if !self.is_running() {
            let mut cfg = self.config();
            cfg.enabled = true;
            self.update_config(cfg, rt)?;
        }
        let device = self
            .core
            .discovered_chromecasts
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .find(|d| d.id == device_id)
            .cloned()
            .ok_or_else(|| format!("Chromecast '{device_id}' não encontrado na última busca"))?;

        let cfg = self.config();
        let lan_ip = config::detect_lan_ipv4();
        let lan_base = format!("http://{lan_ip}:{}", cfg.lan_port);
        let token = config::generate_token();
        *self
            .core
            .ephemeral_cast_token
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(token.clone());

        let session = cast::launch_cast_session(
            &device.id,
            &device.name,
            &device.host,
            device.port,
            cfg.effective_cast_app_id(),
            &lan_base,
            &token,
        )
        .await
        .map_err(|e| e.to_string())?;

        *self
            .core
            .active_cast
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(session.clone());
        self.core.notify_hook();
        Ok(session)
    }

    pub async fn stop_cast(&self) -> Result<(), String> {
        let prev = self
            .core
            .active_cast
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        *self
            .core
            .ephemeral_cast_token
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = None;
        self.core.notify_hook();
        if let Some(sess) = prev {
            cast::stop_cast_session(&sess)
                .await
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn status(&self) -> RemotePlayStatus {
        let cfg = self.config();
        let lan_ip = config::detect_lan_ipv4().to_string();
        let base = format!("http://{lan_ip}:{}", cfg.lan_port);
        let active_pin = {
            let guard = self
                .core
                .active_pin
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            guard.as_ref().and_then(|p| {
                let rem = p.remaining_secs();
                (rem > 0).then(|| PinStatusDto {
                    code: p.code.clone(),
                    remaining_secs: rem,
                })
            })
        };
        RemotePlayStatus {
            running: self.is_running(),
            lan_ip,
            tv_url: format!("{base}/tv"),
            gamepad_url: format!("{base}/gamepad"),
            receiver_url: format!("{base}/receiver"),
            config: cfg,
            active_pin,
            discovered_chromecasts: self
                .core
                .discovered_chromecasts
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
            active_cast: self
                .core
                .active_cast
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
            active_sessions: self
                .core
                .active_sessions
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
            remote_gamepads: {
                let mut list: Vec<ConnectedRemoteGamepad> = self
                    .core
                    .remote_gamepads
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .iter()
                    .map(|g| {
                        let _ = g.sub_slot;
                        g.to_dto()
                    })
                    .collect();
                list.sort_by_key(|g| g.port);
                list
            },
            active_viewers: self.core.media.viewer_count(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct DummyLib;
    impl RemoteLibraryProvider for DummyLib {
        fn list_games(&self) -> Vec<RemoteGameEntry> {
            vec![RemoteGameEntry {
                rom_id: "rom-1".into(),
                title: "Chrono Trigger".into(),
                platform_id: "snes".into(),
                platform_name: "Super Nintendo".into(),
                favorite: true,
                last_played_at: Some(1_700_000_000),
                added_at: 1_700_000_000,
                play_time_secs: 3600,
                game_uuid: None,
                has_hero: false,
                has_logo: false,
            }]
        }
        fn read_cover(&self, _rom_id: &str) -> Option<Vec<u8>> {
            None
        }
        fn active_rom_id(&self) -> Option<String> {
            None
        }
    }

    #[tokio::test]
    async fn service_starts_generates_pin_and_stops_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let svc = RemotePlayService::new(
            dir.path().to_path_buf(),
            Some(Arc::new(DummyLib)),
            None,
            None,
        );
        let mut cfg = svc.config();
        cfg.enabled = true;
        cfg.lan_port = 0;
        cfg.moonlight_enabled = false;
        let st = svc
            .update_config(cfg, &tokio::runtime::Handle::current())
            .unwrap();
        assert!(st.running);

        let pin = svc.generate_pin();
        assert_eq!(pin.code.len(), 4);
        assert!(svc.core.accept_lan_pin(&pin.code));
        assert!(!svc.core.accept_lan_pin(&pin.code));

        let pin = svc.generate_pin();
        for _ in 0..5 {
            assert!(!svc.core.accept_lan_pin("wrong"));
        }
        assert!(!svc.core.accept_lan_pin(&pin.code));
        assert!(svc.core.current_pin_code().is_none());
        assert!(svc.core.accept_lan_pin(&svc.generate_pin().code));

        svc.stop();
        assert!(!svc.is_running());
    }

    #[derive(Default)]
    struct RecordingInputSink {
        ports: Mutex<[RemoteGamepadFrame; 4]>,
    }

    impl RemoteInputSink for RecordingInputSink {
        fn apply_remote_gamepad(&self, frame: RemoteGamepadFrame) {
            let p = frame.port.min(3);
            self.ports.lock().unwrap()[p] = frame;
        }

        fn clear_remote_port(&self, port: usize) {
            let p = port.min(3);
            self.ports.lock().unwrap()[p] = RemoteGamepadFrame {
                port: p,
                ..RemoteGamepadFrame::default()
            };
        }
    }

    #[tokio::test]
    async fn multiplayer_auto_assigns_ports_merges_frames_and_respects_reserve_pc_player1() {
        let dir = tempfile::tempdir().unwrap();
        let sink = Arc::new(RecordingInputSink::default());
        let svc = RemotePlayService::new(
            dir.path().to_path_buf(),
            Some(Arc::new(DummyLib)),
            None,
            Some(Arc::clone(&sink) as Arc<dyn RemoteInputSink>),
        );

        // Dois celulares no Controle Wi-Fi recebem automaticamente Jogador 1 (0) e Jogador 2 (1)
        let g1 = svc.core.register_remote_input_connection(
            "conn-1".into(),
            "ControleWiFi".into(),
            "192.168.0.21".into(),
        );
        let g2 = svc.core.register_remote_input_connection(
            "conn-2".into(),
            "ControleWiFi".into(),
            "192.168.0.22".into(),
        );
        let pads = svc.status().remote_gamepads;
        assert_eq!(pads.len(), 2);
        assert_eq!(pads[0].port, 0);
        assert_eq!(pads[1].port, 1);

        svc.core.submit_remote_gamepad_frame(
            "conn-1",
            "ControleWiFi",
            "192.168.0.21",
            0,
            None,
            RemoteGamepadFrame {
                port: 0,
                buttons_mask: 0b0001,
                left_stick: (12_000, -4_000),
                ..RemoteGamepadFrame::default()
            },
        );
        svc.core.submit_remote_gamepad_frame(
            "conn-2",
            "ControleWiFi",
            "192.168.0.22",
            0,
            None,
            RemoteGamepadFrame {
                port: 0,
                buttons_mask: 0b0010,
                left_stick: (0, 0),
                ..RemoteGamepadFrame::default()
            },
        );
        assert_eq!(sink.ports.lock().unwrap()[0].buttons_mask, 0b0001);
        assert_eq!(sink.ports.lock().unwrap()[1].buttons_mask, 0b0010);

        // Mover manualmente o segundo controle para a mesma porta (0) mescla botões e analógicos sem zerar
        let st = svc.set_gamepad_port("conn-2:0", 0).unwrap();
        assert!(st.remote_gamepads.iter().all(|p| p.port == 0));
        assert_eq!(sink.ports.lock().unwrap()[1].buttons_mask, 0);
        assert_eq!(sink.ports.lock().unwrap()[0].buttons_mask, 0b0011);
        assert_eq!(sink.ports.lock().unwrap()[0].left_stick, (12_000, -4_000));

        // Ativar `reserve_pc_player1` move automaticamente controles sem override manual da porta 0 para porta 1+
        let mut cfg = svc.config();
        cfg.reserve_pc_player1 = true;
        svc.update_config(cfg, &tokio::runtime::Handle::current())
            .unwrap();
        let after_reserve = svc.status().remote_gamepads;
        let conn1_pad = after_reserve.iter().find(|p| p.id == "conn-1:0").unwrap();
        let conn2_pad = after_reserve.iter().find(|p| p.id == "conn-2:0").unwrap();
        assert_eq!(conn1_pad.port, 1);
        assert_eq!(conn2_pad.port, 0); // override manual preservado

        // Desconectar os controles limpa as portas no sink
        drop(g1);
        assert_eq!(sink.ports.lock().unwrap()[1].buttons_mask, 0);
        drop(g2);
        assert_eq!(sink.ports.lock().unwrap()[0].buttons_mask, 0);
    }
}
