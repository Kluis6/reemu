//! "Jogar junto pela live" no ReEmu:
//! - Plano 4 (Host): publica suporte/portas quando a live entra no ar, recebe
//!   pedidos (`live_seat_request`), faz copia do save antes de `POST .../ready`
//!   (`live_seat_open`), abre `live_seat::SeatHost` sobre relay TURN, injeta
//!   `PadReader` em `emu_session::live_seat_pad()`/`live_seat_analog()` (com
//!   porta 0 local silenciada em takeover), relata `played_seconds` descontando
//!   pausas e fecha assentos em quedas ou `unload_game`.
//! - Plano 5 (Convidado): entra na sala por `/api/partner/v1/live/watch/:id/*`,
//!   faz o proxy HTTP WHEP para o `<video>` do WebView2 e envia o controle local
//!   pelo `live_seat::PendingGuest` / `SeatGuest`.

pub mod api;
pub mod backup;
pub mod dto;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use domain::input::RetroPadButton;
use domain::library::RomRepository as _;
use live_seat::{
    CloseReason, PadReader, PadState, PendingGuest, RumbleState, SeatEvent, SeatHost, SeatOptions,
};
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;

use crate::commands::AppState;
use crate::realtime::PartnerSseFrame;

use self::api::{
    whep_delete, whep_exchange, AlvanistaLiveSeats, LiveSeatsApi, NoAccountLiveSeats,
    SeatSettingsPatch,
};
use self::dto::{
    parse_host_seats_view, parse_request_entry, parse_seat_entry, GuestLivePreviewDto,
    GuestLiveSeatStateDto, HostLiveSeatsStateDto, HostSeatBackupDto, LiveSeatRequestNoticeDto,
    RestoreBackupReportDto, TurnCredentials,
};

pub const HOST_SEATS_EVENT: &str = "live-seats-host-changed";
pub const HOST_REQUEST_CHIME_EVENT: &str = "live-seat-request-arrived";
pub const GUEST_SEAT_EVENT: &str = "live-seats-guest-changed";

struct ActiveHostSeat {
    seat_id: String,
    port: u8,
    mode: String,
    turn: TurnCredentials,
    pending_offer: Option<String>,
    accepted_channel: bool,
    played_seconds: Arc<AtomicU32>,
    closed_by_us: Arc<AtomicBool>,
    reader: Option<PadReader>,
    tasks: Vec<JoinHandle<()>>,
}

impl ActiveHostSeat {
    fn abort_all(&mut self) {
        self.closed_by_us.store(true, Ordering::Release);
        self.reader = None;
        for t in self.tasks.drain(..) {
            t.abort();
        }
        emu_session::clear_live_seat_port(self.port as usize);
    }
}

struct GuestRuntime {
    live_id: String,
    host_username: String,
    game_title: String,
    mode: String,
    port: Option<u8>,
    seat_id: Option<String>,
    whep_url: Option<String>,
    whep_token: Option<String>,
    whep_session_url: Option<String>,
    pending_guest: Option<PendingGuest>,
    pending_answer: Option<String>,
    closed_by_us: Arc<AtomicBool>,
    tasks: Vec<JoinHandle<()>>,
}

impl GuestRuntime {
    fn abort_tasks(&mut self) {
        self.closed_by_us.store(true, Ordering::Release);
        self.pending_guest = None;
        for t in self.tasks.drain(..) {
            t.abort();
        }
        emu_session::set_live_seat_guest_active(false);
    }
}

pub struct LiveSeatsState {
    api: Arc<dyn LiveSeatsApi>,
    data_dir: PathBuf,
    live_on_air: AtomicBool,
    host_view: Mutex<HostLiveSeatsStateDto>,
    host_seats: tokio::sync::Mutex<HashMap<String, ActiveHostSeat>>,
    pump_running: AtomicBool,
    guest_view: Mutex<GuestLiveSeatStateDto>,
    guest_rt: tokio::sync::Mutex<Option<GuestRuntime>>,
}

impl LiveSeatsState {
    pub fn new(api: Arc<dyn LiveSeatsApi>, data_dir: PathBuf) -> Self {
        Self {
            api,
            data_dir,
            live_on_air: AtomicBool::new(false),
            host_view: Mutex::new(HostLiveSeatsStateDto::default()),
            host_seats: tokio::sync::Mutex::new(HashMap::new()),
            pump_running: AtomicBool::new(false),
            guest_view: Mutex::new(GuestLiveSeatStateDto::idle()),
            guest_rt: tokio::sync::Mutex::new(None),
        }
    }

    fn current_rom_backups(&self, app: &AppHandle) -> Vec<HostSeatBackupDto> {
        let Some(state) = app.try_state::<AppState>() else {
            return Vec::new();
        };
        let rom_id = state
            .current_rom
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        match rom_id {
            Some(rid) => backup::list_backups(&self.data_dir, &rid),
            None => Vec::new(),
        }
    }

    fn emit_host(&self, app: &AppHandle) {
        let mut snap = self
            .host_view
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        snap.backups = self.current_rom_backups(app);
        let _ = app.emit(HOST_SEATS_EVENT, &snap);
    }

    fn set_guest_view(&self, app: &AppHandle, next: GuestLiveSeatStateDto) {
        *self.guest_view.lock().unwrap_or_else(|p| p.into_inner()) = next.clone();
        let _ = app.emit(GUEST_SEAT_EVENT, &next);
    }

    pub async fn refresh_host_view(&self, app: &AppHandle) -> HostLiveSeatsStateDto {
        if !self.live_on_air.load(Ordering::Acquire) {
            let snap = HostLiveSeatsStateDto {
                backups: self.current_rom_backups(app),
                ..Default::default()
            };
            *self.host_view.lock().unwrap_or_else(|p| p.into_inner()) = snap.clone();
            return snap;
        }
        match self.api.host_seats().await {
            Ok(val) => {
                let backups = self.current_rom_backups(app);
                let mut parsed = parse_host_seats_view(&val, backups);
                // Preenche `seat_id` local se a rota nao o trouxe na entrada de `seats`.
                let active = self.host_seats.lock().await;
                for s in &mut parsed.seats {
                    if s.seat_id.is_none() {
                        if let Some(found) = active.values().find(|a| a.port == s.port) {
                            s.seat_id = Some(found.seat_id.clone());
                        }
                    }
                }
                drop(active);
                *self.host_view.lock().unwrap_or_else(|p| p.into_inner()) = parsed.clone();
                let _ = app.emit(HOST_SEATS_EVENT, &parsed);
                parsed
            }
            Err(code) if code == "not_found" || code == "not_live" => {
                let snap = HostLiveSeatsStateDto {
                    backups: self.current_rom_backups(app),
                    ..Default::default()
                };
                *self.host_view.lock().unwrap_or_else(|p| p.into_inner()) = snap.clone();
                snap
            }
            Err(_) => {
                let mut snap = self
                    .host_view
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                snap.backups = self.current_rom_backups(app);
                snap
            }
        }
    }

    async fn announce_host_support(&self, app: &AppHandle) {
        let (supported, ports) = inspect_loaded_game_support(app).await;
        let patch = SeatSettingsPatch {
            requests_open: None,
            supported: Some(supported),
            ports: Some(ports),
        };
        if self.api.set_settings(&patch).await.is_ok() {
            let _ = self.refresh_host_view(app).await;
        }
    }

    async fn drop_all_host_seats(&self, app: &AppHandle, report_game_closed: bool) {
        let mut map = self.host_seats.lock().await;
        let entries: Vec<(String, ActiveHostSeat)> = map.drain().collect();
        drop(map);

        emu_session::clear_live_seat_inputs();
        for (seat_id, mut seat) in entries {
            let played = seat.played_seconds.load(Ordering::Acquire);
            seat.abort_all();
            if report_game_closed {
                let _ = self.api.host_close(&seat_id, "game_closed", played).await;
            }
        }
        self.emit_host(app);
    }

    pub async fn on_frame(&self, app: &AppHandle, frame: &PartnerSseFrame) {
        match frame.event_type.as_str() {
            "live_seat_request" => {
                if let Some(req_val) = frame.data.get("request") {
                    if let Some(req) = parse_request_entry(req_val) {
                        let notice = LiveSeatRequestNoticeDto {
                            id: req.id.clone(),
                            username: req.username.clone(),
                            mode: req.mode.clone(),
                        };
                        {
                            let mut hv = self.host_view.lock().unwrap_or_else(|p| p.into_inner());
                            hv.requests.retain(|r| r.id != req.id);
                            hv.requests.push(req);
                        }
                        let _ = app.emit(HOST_REQUEST_CHIME_EVENT, &notice);
                        self.emit_host(app);
                    }
                }
            }
            "live_seats" => {
                if self.live_on_air.load(Ordering::Acquire) {
                    let seats: Vec<_> = frame
                        .data
                        .get("seats")
                        .and_then(serde_json::Value::as_array)
                        .map(|arr| arr.iter().filter_map(parse_seat_entry).collect())
                        .unwrap_or_default();
                    let active = self.host_seats.lock().await;
                    let mut hv = self.host_view.lock().unwrap_or_else(|p| p.into_inner());
                    hv.seats = seats
                        .into_iter()
                        .map(|mut s| {
                            if s.seat_id.is_none() {
                                if let Some(found) = active.values().find(|a| a.port == s.port) {
                                    s.seat_id = Some(found.seat_id.clone());
                                }
                            }
                            s
                        })
                        .collect();
                    if let Some(c) = frame
                        .data
                        .get("can_coop")
                        .and_then(serde_json::Value::as_bool)
                    {
                        hv.can_coop = c;
                    }
                    if let Some(t) = frame
                        .data
                        .get("can_takeover")
                        .and_then(serde_json::Value::as_bool)
                    {
                        hv.can_takeover = t;
                    }
                    if let Some(o) = frame
                        .data
                        .get("requests_open")
                        .and_then(serde_json::Value::as_bool)
                    {
                        hv.requests_open = o;
                    }
                    drop(hv);
                    drop(active);
                    self.emit_host(app);
                }
            }
            "live_seat_open" => {
                self.handle_host_seat_open(app, &frame.data).await;
            }
            "live_seat_signal" => {
                self.handle_seat_signal(app, &frame.data).await;
            }
            "live_seat_update" => {
                if self.live_on_air.load(Ordering::Acquire) {
                    let _ = self.refresh_host_view(app).await;
                }
                self.handle_guest_seat_update(app, &frame.data).await;
            }
            "live_seat_closed" => {
                self.handle_seat_closed(app, &frame.data).await;
            }
            _ => {}
        }
    }

    async fn handle_host_seat_open(&self, app: &AppHandle, data: &serde_json::Value) {
        let Some(seat_id) = data.get("seat_id").and_then(serde_json::Value::as_str) else {
            return;
        };
        let guest_username = data
            .get("username")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("gamer")
            .to_owned();

        // D349: copia obrigatoria do save ANTES de confirmar `POST .../ready`.
        if create_current_game_backup(app, &self.data_dir, seat_id, &guest_username)
            .await
            .is_err()
        {
            log::warn!(target: "live", "nao abriu assento: copia do save falhou");
            return;
        }

        let ready = match self.api.ready(seat_id).await {
            Ok(ready) => ready,
            Err(code) => {
                log::warn!(target: "live", "assento {seat_id}: POST /ready falhou ({code})");
                let _ = self.refresh_host_view(app).await;
                return;
            }
        };

        let mut map = self.host_seats.lock().await;
        let pending_offer = map.remove(&ready.seat_id).and_then(|mut old| {
            let off = old.pending_offer.take();
            old.abort_all();
            off
        });
        map.insert(
            ready.seat_id.clone(),
            ActiveHostSeat {
                seat_id: ready.seat_id.clone(),
                port: ready.port,
                mode: ready.mode.clone(),
                turn: ready.turn,
                pending_offer: None,
                accepted_channel: false,
                played_seconds: Arc::new(AtomicU32::new(0)),
                closed_by_us: Arc::new(AtomicBool::new(false)),
                reader: None,
                tasks: Vec::new(),
            },
        );
        drop(map);

        let _ = self.refresh_host_view(app).await;
        if let Some(offer_sdp) = pending_offer {
            self.accept_offer_for_host_seat(app, &ready.seat_id, &offer_sdp)
                .await;
        }
    }

    async fn handle_seat_signal(&self, app: &AppHandle, data: &serde_json::Value) {
        let Some(seat_id) = data.get("seat_id").and_then(serde_json::Value::as_str) else {
            return;
        };
        let Some(kind) = data.get("kind").and_then(serde_json::Value::as_str) else {
            return;
        };
        let Some(sdp) = data.get("sdp").and_then(serde_json::Value::as_str) else {
            return;
        };

        if kind == "offer" {
            let has_seat = {
                let map = self.host_seats.lock().await;
                map.contains_key(seat_id)
            };
            if has_seat {
                self.accept_offer_for_host_seat(app, seat_id, sdp).await;
            }
        } else if kind == "answer" {
            self.accept_answer_for_guest_seat(app, seat_id, sdp).await;
        }
    }

    async fn accept_offer_for_host_seat(&self, app: &AppHandle, seat_id: &str, offer_sdp: &str) {
        let (turn, port, mode, played_seconds, closed_by_us) = {
            let mut map = self.host_seats.lock().await;
            let Some(seat) = map.get_mut(seat_id) else {
                return;
            };
            if seat.accepted_channel {
                return;
            }
            seat.accepted_channel = true;
            (
                seat.turn.clone(),
                seat.port,
                seat.mode.clone(),
                Arc::clone(&seat.played_seconds),
                Arc::clone(&seat.closed_by_us),
            )
        };

        let relay = turn.to_relay_config();
        let (mut seat_host, answer_sdp) = match SeatHost::accept(
            offer_sdp,
            &relay,
            SeatOptions::default(),
        )
        .await
        {
            Ok(pair) => pair,
            Err(err) => {
                log::warn!(target: "live", "assento {seat_id}: canal de controle recusou oferta ({err})");
                let mut map = self.host_seats.lock().await;
                if let Some(mut s) = map.remove(seat_id) {
                    s.abort_all();
                }
                drop(map);
                let _ = self.api.host_close(seat_id, "peer_closed", 0).await;
                let _ = self.refresh_host_view(app).await;
                return;
            }
        };

        if let Err(code) = self.api.signal(seat_id, "answer", &answer_sdp).await {
            log::warn!(target: "live", "assento {seat_id}: envio da resposta SDP falhou ({code})");
            seat_host.close();
            let mut map = self.host_seats.lock().await;
            if let Some(mut s) = map.remove(seat_id) {
                s.abort_all();
            }
            drop(map);
            let _ = self.api.host_close(seat_id, "peer_closed", 0).await;
            return;
        }

        let reader = seat_host.pad_reader();
        let rumble_sender = seat_host.rumble_sender();
        emu_session::set_live_seat_rumble_sink(
            port as usize,
            Some(Arc::new(move |strong, weak| {
                rumble_sender.send(RumbleState { strong, weak });
            })),
        );
        if mode == "takeover" || port == 0 {
            emu_session::set_local_port0_muted(true);
        }

        let sid_for_events = seat_id.to_owned();
        let sid_for_time = seat_id.to_owned();
        let app_for_events = app.clone();
        let app_for_time = app.clone();
        let api_for_events = Arc::clone(&self.api);
        let api_for_time = Arc::clone(&self.api);
        let played_for_events = Arc::clone(&played_seconds);
        let closed_for_events = Arc::clone(&closed_by_us);
        let closed_for_time = Arc::clone(&closed_by_us);

        // Task 1: observa `SeatHost::next_event` e conta `played_seconds` descontando pausas.
        let time_handle = tauri::async_runtime::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(1));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut ticks_since_report = 0u32;
            loop {
                ticker.tick().await;
                if closed_for_time.load(Ordering::Acquire) {
                    break;
                }
                let has_input = {
                    let Some(ls) = app_for_time.try_state::<Arc<LiveSeatsState>>() else {
                        break;
                    };
                    let map = ls.host_seats.lock().await;
                    map.get(&sid_for_time)
                        .and_then(|s| s.reader.as_ref())
                        .and_then(PadReader::latest)
                        .is_some()
                };
                let running = app_for_time
                    .try_state::<AppState>()
                    .is_some_and(|st| st.session.state() == emu_session::SessionState::Running);
                if running && (has_input || played_seconds.load(Ordering::Acquire) > 0) {
                    // O tempo conta a partir do primeiro controle recebido e para na pausa (6.10).
                    let next = played_seconds.fetch_add(1, Ordering::AcqRel) + 1;
                    ticks_since_report += 1;
                    if ticks_since_report >= 15 {
                        ticks_since_report = 0;
                        let _ = api_for_time.report_played(&sid_for_time, next).await;
                    }
                }
            }
        });

        let ev_handle = tauri::async_runtime::spawn(async move {
            let mut first_connected = false;
            while let Some(ev) = seat_host.next_event().await {
                match ev {
                    SeatEvent::Connected => {
                        first_connected = true;
                    }
                    SeatEvent::Closed(reason) => {
                        let _ = first_connected;
                        emu_session::clear_live_seat_port(port as usize);
                        let was_us = closed_for_events.swap(true, Ordering::AcqRel);
                        if let Some(ls) = app_for_events.try_state::<Arc<LiveSeatsState>>() {
                            let mut map = ls.host_seats.lock().await;
                            if let Some(mut removed) = map.remove(&sid_for_events) {
                                removed.abort_all();
                            }
                        }
                        if !was_us {
                            if let Some(wire_reason) = map_close_reason(reason) {
                                let played = played_for_events.load(Ordering::Acquire);
                                let _ = api_for_events
                                    .host_close(&sid_for_events, wire_reason, played)
                                    .await;
                            }
                        }
                        if let Some(ls) = app_for_events.try_state::<Arc<LiveSeatsState>>() {
                            let _ = ls.refresh_host_view(&app_for_events).await;
                        }
                        break;
                    }
                }
            }
        });

        {
            let mut map = self.host_seats.lock().await;
            if let Some(seat) = map.get_mut(seat_id) {
                seat.reader = Some(reader);
                seat.tasks.push(time_handle);
                seat.tasks.push(ev_handle);
            } else {
                time_handle.abort();
                ev_handle.abort();
                emu_session::clear_live_seat_port(port as usize);
                return;
            }
        }

        self.ensure_host_pad_pump(app.clone());
    }

    fn ensure_host_pad_pump(&self, app: AppHandle) {
        if self.pump_running.swap(true, Ordering::AcqRel) {
            return;
        }
        tauri::async_runtime::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_millis(16));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                ticker.tick().await;
                let Some(ls) = app.try_state::<Arc<LiveSeatsState>>() else {
                    break;
                };
                let readers: Vec<(u8, String, Option<PadReader>)> = {
                    let map = ls.host_seats.lock().await;
                    if map.is_empty() {
                        ls.pump_running.store(false, Ordering::Release);
                        break;
                    }
                    map.values()
                        .map(|s| (s.port, s.mode.clone(), s.reader.clone()))
                        .collect()
                };

                let mut seen_ports = [false; 4];
                let mut takeover_open = false;
                for (port, mode, maybe_reader) in readers {
                    let idx = (port as usize).min(3);
                    seen_ports[idx] = true;
                    if idx == 0 && mode == "takeover" {
                        takeover_open = true;
                    }
                    match maybe_reader.and_then(|r| r.latest()) {
                        Some(pad) => apply_pad_to_port(idx, pad),
                        None => {
                            emu_session::live_seat_pad().set_mask(idx, 0);
                            emu_session::live_seat_analog().set_stick(idx, 0, 0, 0);
                            emu_session::live_seat_analog().set_stick(idx, 1, 0, 0);
                            emu_session::live_seat_analog().set_triggers(idx, 0, 0);
                        }
                    }
                }
                emu_session::set_local_port0_muted(takeover_open);
                for (p, &active) in seen_ports.iter().enumerate() {
                    if !active {
                        emu_session::live_seat_pad().set_mask(p, 0);
                        emu_session::live_seat_analog().set_stick(p, 0, 0, 0);
                        emu_session::live_seat_analog().set_stick(p, 1, 0, 0);
                        emu_session::live_seat_analog().set_triggers(p, 0, 0);
                    }
                }
            }
        });
    }

    async fn handle_seat_closed(&self, app: &AppHandle, data: &serde_json::Value) {
        let Some(seat_id) = data.get("seat_id").and_then(serde_json::Value::as_str) else {
            return;
        };
        let reason = data
            .get("reason")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("closed")
            .to_owned();

        // Lado do host
        let removed_host = {
            let mut map = self.host_seats.lock().await;
            map.remove(seat_id)
        };
        if let Some(mut s) = removed_host {
            s.abort_all();
            let _ = self.refresh_host_view(app).await;
        }

        // Lado do convidado
        let mut grt = self.guest_rt.lock().await;
        if grt
            .as_ref()
            .and_then(|g| g.seat_id.as_deref())
            .is_some_and(|id| id == seat_id)
        {
            if let Some(mut g) = grt.take() {
                g.abort_tasks();
                if let (Some(url), Some(tok)) = (g.whep_session_url.take(), g.whep_token.take()) {
                    tauri::async_runtime::spawn(async move {
                        whep_delete(&url, &tok).await;
                    });
                }
                let api = Arc::clone(&self.api);
                let lid = g.live_id.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = api.watch_leave(&lid).await;
                });
                self.set_guest_view(
                    app,
                    GuestLiveSeatStateDto {
                        phase: "closed".into(),
                        live_id: Some(g.live_id),
                        host_username: Some(g.host_username),
                        game_title: Some(g.game_title),
                        mode: Some(g.mode),
                        port: g.port,
                        seat_id: Some(seat_id.to_owned()),
                        reason: Some(reason),
                        whep_ready: false,
                    },
                );
            }
        }
    }

    // --- Convidado (Plano 5) ---

    async fn handle_guest_seat_update(&self, app: &AppHandle, data: &serde_json::Value) {
        let Some(live_id) = data.get("live_id").and_then(serde_json::Value::as_str) else {
            return;
        };
        let Some(state) = data.get("state").and_then(serde_json::Value::as_str) else {
            return;
        };

        let matches_guest = {
            let g = self.guest_rt.lock().await;
            g.as_ref().is_some_and(|rt| rt.live_id == live_id)
        };
        if !matches_guest {
            return;
        }

        match state {
            "accepted" => {
                let port = data
                    .get("port")
                    .and_then(serde_json::Value::as_u64)
                    .map(|p| p.min(3) as u8);
                let seat_id = data
                    .get("seat_id")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned);
                let snap = {
                    let mut g = self.guest_rt.lock().await;
                    let Some(rt) = g.as_mut() else { return };
                    if let Some(p) = port {
                        rt.port = Some(p);
                    }
                    if let Some(ref sid) = seat_id {
                        rt.seat_id = Some(sid.clone());
                    }
                    GuestLiveSeatStateDto {
                        phase: "accepted".into(),
                        live_id: Some(rt.live_id.clone()),
                        host_username: Some(rt.host_username.clone()),
                        game_title: Some(rt.game_title.clone()),
                        mode: Some(rt.mode.clone()),
                        port: rt.port,
                        seat_id: rt.seat_id.clone(),
                        reason: None,
                        whep_ready: rt.whep_url.is_some(),
                    }
                };
                self.set_guest_view(app, snap);
            }
            "open" => {
                let Some(seat_id) = data.get("seat_id").and_then(serde_json::Value::as_str) else {
                    return;
                };
                let port = data
                    .get("port")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0)
                    .min(3) as u8;
                self.connect_guest_control_channel(app, seat_id, port).await;
            }
            "declined" | "expired" | "blocked" | "undone" => {
                let reason = data
                    .get("reason")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(state)
                    .to_owned();
                let mut g = self.guest_rt.lock().await;
                if let Some(mut rt) = g.take() {
                    rt.abort_tasks();
                    let lid = rt.live_id.clone();
                    let api = Arc::clone(&self.api);
                    tauri::async_runtime::spawn(async move {
                        let _ = api.watch_leave(&lid).await;
                    });
                    self.set_guest_view(
                        app,
                        GuestLiveSeatStateDto {
                            phase: "closed".into(),
                            live_id: Some(rt.live_id),
                            host_username: Some(rt.host_username),
                            game_title: Some(rt.game_title),
                            mode: Some(rt.mode),
                            port: rt.port,
                            seat_id: rt.seat_id,
                            reason: Some(reason),
                            whep_ready: false,
                        },
                    );
                }
            }
            _ => {}
        }
    }

    async fn connect_guest_control_channel(&self, app: &AppHandle, seat_id: &str, port: u8) {
        {
            let mut g = self.guest_rt.lock().await;
            let Some(rt) = g.as_mut() else { return };
            rt.seat_id = Some(seat_id.to_owned());
            rt.port = Some(port);
            let snap = GuestLiveSeatStateDto {
                phase: "connecting".into(),
                live_id: Some(rt.live_id.clone()),
                host_username: Some(rt.host_username.clone()),
                game_title: Some(rt.game_title.clone()),
                mode: Some(rt.mode.clone()),
                port: Some(port),
                seat_id: Some(seat_id.to_owned()),
                reason: None,
                whep_ready: rt.whep_url.is_some(),
            };
            self.set_guest_view(app, snap);
        }

        let turn = match self.api.guest_connect(seat_id).await {
            Ok(c) => c,
            Err(code) => {
                self.fail_guest(app, &code).await;
                return;
            }
        };

        let (pending, offer_sdp) =
            match PendingGuest::create(&turn.to_relay_config(), SeatOptions::default()).await {
                Ok(pair) => pair,
                Err(_) => {
                    self.fail_guest(app, "relay_unavailable").await;
                    return;
                }
            };

        let maybe_early_answer = {
            let mut g = self.guest_rt.lock().await;
            let Some(rt) = g.as_mut() else { return };
            rt.pending_guest = Some(pending);
            rt.pending_answer.take()
        };

        if self.api.signal(seat_id, "offer", &offer_sdp).await.is_err() {
            self.fail_guest(app, "signal_failed").await;
            return;
        }

        if let Some(ans) = maybe_early_answer {
            self.accept_answer_for_guest_seat(app, seat_id, &ans).await;
        }
    }

    async fn accept_answer_for_guest_seat(&self, app: &AppHandle, seat_id: &str, answer_sdp: &str) {
        let (pending, closed_flag) = {
            let mut g = self.guest_rt.lock().await;
            let Some(rt) = g.as_mut() else { return };
            if rt.seat_id.as_deref() != Some(seat_id) {
                return;
            }
            match rt.pending_guest.take() {
                Some(p) => (p, Arc::clone(&rt.closed_by_us)),
                None => {
                    rt.pending_answer = Some(answer_sdp.to_owned());
                    return;
                }
            }
        };

        let mut seat_guest = match pending.start(answer_sdp).await {
            Ok(sg) => sg,
            Err(_) => {
                self.fail_guest(app, "webrtc_failed").await;
                return;
            }
        };

        let sender = seat_guest.sender();
        emu_session::set_live_seat_guest_active(true);

        let closed_for_pad = Arc::clone(&closed_flag);
        let pad_task = tauri::async_runtime::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_millis(16));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                ticker.tick().await;
                if closed_for_pad.load(Ordering::Acquire) {
                    break;
                }
                let pad = sample_local_port0_pad();
                sender.send(pad);
            }
        });

        let app_for_ev = app.clone();
        let closed_for_ev = Arc::clone(&closed_flag);
        let ev_task = tauri::async_runtime::spawn(async move {
            while let Some(ev) = seat_guest.next_event().await {
                if let SeatEvent::Closed(reason) = ev {
                    emu_session::set_live_seat_guest_active(false);
                    if !closed_for_ev.swap(true, Ordering::AcqRel) {
                        if let Some(ls) = app_for_ev.try_state::<Arc<LiveSeatsState>>() {
                            ls.fail_guest(
                                &app_for_ev,
                                map_close_reason(reason).unwrap_or("closed"),
                            )
                            .await;
                        }
                    }
                    break;
                }
            }
        });

        let snap = {
            let mut g = self.guest_rt.lock().await;
            let Some(rt) = g.as_mut() else {
                pad_task.abort();
                ev_task.abort();
                emu_session::set_live_seat_guest_active(false);
                return;
            };
            rt.tasks.push(pad_task);
            rt.tasks.push(ev_task);
            GuestLiveSeatStateDto {
                phase: "playing".into(),
                live_id: Some(rt.live_id.clone()),
                host_username: Some(rt.host_username.clone()),
                game_title: Some(rt.game_title.clone()),
                mode: Some(rt.mode.clone()),
                port: rt.port,
                seat_id: rt.seat_id.clone(),
                reason: None,
                whep_ready: rt.whep_url.is_some(),
            }
        };
        self.set_guest_view(app, snap);
    }

    async fn fail_guest(&self, app: &AppHandle, reason: &str) {
        let mut g = self.guest_rt.lock().await;
        if let Some(mut rt) = g.take() {
            rt.abort_tasks();
            let api = Arc::clone(&self.api);
            let lid = rt.live_id.clone();
            let sid = rt.seat_id.clone();
            if let (Some(url), Some(tok)) = (rt.whep_session_url.take(), rt.whep_token.take()) {
                tauri::async_runtime::spawn(async move {
                    whep_delete(&url, &tok).await;
                });
            }
            tauri::async_runtime::spawn(async move {
                if let Some(s) = sid {
                    let _ = api.leave_seat(&s).await;
                }
                let _ = api.watch_leave(&lid).await;
            });
            self.set_guest_view(
                app,
                GuestLiveSeatStateDto {
                    phase: "error".into(),
                    live_id: Some(rt.live_id),
                    host_username: Some(rt.host_username),
                    game_title: Some(rt.game_title),
                    mode: Some(rt.mode),
                    port: rt.port,
                    seat_id: rt.seat_id,
                    reason: Some(reason.to_owned()),
                    whep_ready: false,
                },
            );
        }
    }

    pub async fn leave_guest_cleanly(&self, app: &AppHandle) {
        let mut g = self.guest_rt.lock().await;
        if let Some(mut rt) = g.take() {
            rt.abort_tasks();
            if let (Some(url), Some(tok)) = (rt.whep_session_url.take(), rt.whep_token.take()) {
                whep_delete(&url, &tok).await;
            }
            if let Some(sid) = rt.seat_id.as_deref() {
                let _ = self.api.leave_seat(sid).await;
            } else {
                let _ = self.api.guest_cancel(&rt.live_id).await;
            }
            let _ = self.api.watch_leave(&rt.live_id).await;
        }
        self.set_guest_view(app, GuestLiveSeatStateDto::idle());
    }
}

fn apply_pad_to_port(port: usize, pad: PadState) {
    emu_session::live_seat_pad().set_mask(port, pad.buttons);
    emu_session::live_seat_analog().set_stick(port, 0, pad.left.0, pad.left.1);
    emu_session::live_seat_analog().set_stick(port, 1, pad.right.0, pad.right.1);
    emu_session::live_seat_analog().set_triggers(port, pad.triggers.0, pad.triggers.1);
}

fn sample_local_port0_pad() -> PadState {
    let buttons = emu_session::retropad().mask(0) | emu_session::keyboard_pad().mask(0);
    let pad_sticks = emu_session::analog().sticks(0);
    let kb_sticks = emu_session::keyboard_analog().sticks(0);
    let left = if kb_sticks[0] != (0, 0) {
        kb_sticks[0]
    } else {
        pad_sticks[0]
    };
    let right = if kb_sticks[1] != (0, 0) {
        kb_sticks[1]
    } else {
        pad_sticks[1]
    };
    let triggers = emu_session::analog().triggers(0);
    let _ = RetroPadButton::A;
    PadState {
        buttons,
        left,
        right,
        triggers,
    }
}

fn map_close_reason(reason: CloseReason) -> Option<&'static str> {
    match reason {
        CloseReason::ConnectTimeout => Some("connect_timeout"),
        CloseReason::Silent => Some("silent"),
        CloseReason::MaxDuration => Some("max_duration"),
        CloseReason::RelayLost => Some("relay_lost"),
        CloseReason::PeerClosed => Some("peer_closed"),
        CloseReason::Local => None,
    }
}

async fn resolve_srm_disk_path(app: &AppHandle, rom_id: &str) -> Option<PathBuf> {
    let state = app.try_state::<AppState>()?;
    let pool = state.db.clone()?;
    let rom = db::RomsRepo::new(pool).get(rom_id).await.ok().flatten()?;
    Some(emu_session::srm_path(&state.save_dir, &rom.file_path))
}

async fn inspect_loaded_game_support(app: &AppHandle) -> (bool, u8) {
    let Some(state) = app.try_state::<AppState>() else {
        return (false, 0);
    };
    let rom_id = state
        .current_rom
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let Some(rid) = rom_id else {
        return (false, 0);
    };
    let ports = state.session.controller_ports().len().clamp(1, 4) as u8;
    let srm_path = resolve_srm_disk_path(app, &rid).await;
    let session = Arc::clone(&state.session);
    let (has_sram, can_state) = tauri::async_runtime::spawn_blocking(move || {
        let sram_ok = session
            .get_save_ram()
            .ok()
            .flatten()
            .is_some_and(|b| !b.is_empty());
        let state_ok = session.save_state().ok().flatten().is_some();
        (sram_ok, state_ok)
    })
    .await
    .unwrap_or((false, false));

    let supported = backup::supports_seat_backup(has_sram, srm_path.as_deref(), can_state);
    (supported, ports)
}

async fn create_current_game_backup(
    app: &AppHandle,
    data_dir: &Path,
    seat_id: &str,
    guest_username: &str,
) -> Result<HostSeatBackupDto, String> {
    let state = app
        .try_state::<AppState>()
        .ok_or_else(|| "no_session".to_owned())?;
    let rom_id = state
        .current_rom
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
        .ok_or_else(|| "no_game".to_owned())?;
    let srm_path = resolve_srm_disk_path(app, &rom_id).await;
    let session = Arc::clone(&state.session);
    let (sram_bytes, state_bytes) = tauri::async_runtime::spawn_blocking(move || {
        let sram = session.get_save_ram().ok().flatten();
        let st = session.save_state().ok().flatten();
        (sram, st)
    })
    .await
    .map_err(|e| e.to_string())?;

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);

    backup::write_backup(
        data_dir,
        &rom_id,
        seat_id,
        guest_username,
        now_ms,
        sram_bytes.as_deref(),
        srm_path.as_deref(),
        state_bytes.as_deref(),
    )
    .map_err(|e| e.to_string())
}

pub fn init(app: &AppHandle, data_dir: PathBuf) {
    let api: Arc<dyn LiveSeatsApi> = match app.try_state::<crate::alvanista::Alvanista>() {
        Some(alva) => Arc::new(AlvanistaLiveSeats::new(alva.client())),
        None => Arc::new(NoAccountLiveSeats),
    };
    app.manage(Arc::new(LiveSeatsState::new(api, data_dir)));
}

pub async fn dispatch_sse_frame(app: &AppHandle, frame: &PartnerSseFrame) {
    if let Some(ls) = app.try_state::<Arc<LiveSeatsState>>() {
        ls.on_frame(app, frame).await;
    } else {
        log::warn!(target: "live", "assentos: estado gerenciado ausente ao despachar {}", frame.event_type);
    }
}

/// Chamado por `live::commands` quando a fase da transmissao entra ou sai de `Live`.
pub fn notify_live_phase(app: &AppHandle, is_live: bool) {
    let Some(ls) = app.try_state::<Arc<LiveSeatsState>>() else {
        return;
    };
    let prev = ls.live_on_air.swap(is_live, Ordering::AcqRel);
    if is_live && !prev {
        let ls_clone = Arc::clone(&ls);
        let app_clone = app.clone();
        tauri::async_runtime::spawn(async move {
            ls_clone.announce_host_support(&app_clone).await;
        });
    } else if !is_live && prev {
        let ls_clone = Arc::clone(&ls);
        let app_clone = app.clone();
        tauri::async_runtime::spawn(async move {
            ls_clone.drop_all_host_seats(&app_clone, false).await;
            let _ = ls_clone.refresh_host_view(&app_clone).await;
        });
    }
}

pub async fn on_game_unloaded(app: &AppHandle) {
    if let Some(ls) = app.try_state::<Arc<LiveSeatsState>>() {
        ls.drop_all_host_seats(app, true).await;
    } else {
        emu_session::clear_live_seat_inputs();
    }
}

// --- Comandos Tauri: Host (Plano 4) -----------------------------------------

#[tauri::command]
pub fn live_seats_show_request_notice(app: AppHandle, title: String, body: String) {
    if title.trim().is_empty() || body.trim().is_empty() {
        return;
    }
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        log::warn!(target: "live", "notificação de pedido de assento falhou: {e}");
    }
}

#[tauri::command]
pub async fn live_seats_host_state(
    app: AppHandle,
    ls: State<'_, Arc<LiveSeatsState>>,
    refresh: Option<bool>,
) -> Result<HostLiveSeatsStateDto, String> {
    if refresh == Some(true) {
        return Ok(ls.refresh_host_view(&app).await);
    }
    let mut snap = ls
        .host_view
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    snap.backups = ls.current_rom_backups(&app);
    Ok(snap)
}

#[tauri::command]
pub async fn live_seats_accept(
    app: AppHandle,
    ls: State<'_, Arc<LiveSeatsState>>,
    request_id: String,
    port: Option<u8>,
) -> Result<HostLiveSeatsStateDto, String> {
    let _ = ls.api.accept(&request_id, port).await?;
    Ok(ls.refresh_host_view(&app).await)
}

#[tauri::command]
pub async fn live_seats_decline(
    app: AppHandle,
    ls: State<'_, Arc<LiveSeatsState>>,
    request_id: String,
) -> Result<HostLiveSeatsStateDto, String> {
    ls.api.decline(&request_id).await?;
    Ok(ls.refresh_host_view(&app).await)
}

#[tauri::command]
pub async fn live_seats_block(
    app: AppHandle,
    ls: State<'_, Arc<LiveSeatsState>>,
    request_id: String,
) -> Result<HostLiveSeatsStateDto, String> {
    ls.api.block(&request_id).await?;
    Ok(ls.refresh_host_view(&app).await)
}

#[tauri::command]
pub async fn live_seats_remove(
    app: AppHandle,
    ls: State<'_, Arc<LiveSeatsState>>,
    seat_id: String,
) -> Result<HostLiveSeatsStateDto, String> {
    {
        let mut map = ls.host_seats.lock().await;
        if let Some(mut s) = map.remove(&seat_id) {
            s.abort_all();
        }
    }
    ls.api.leave_seat(&seat_id).await?;
    Ok(ls.refresh_host_view(&app).await)
}

#[tauri::command]
pub async fn live_seats_restore_control(
    app: AppHandle,
    ls: State<'_, Arc<LiveSeatsState>>,
    seat_id: String,
) -> Result<HostLiveSeatsStateDto, String> {
    emu_session::clear_live_seat_port(0);
    {
        let mut map = ls.host_seats.lock().await;
        if let Some(mut s) = map.remove(&seat_id) {
            s.abort_all();
        }
    }
    ls.api.restore_control(&seat_id).await?;
    Ok(ls.refresh_host_view(&app).await)
}

#[tauri::command]
pub async fn live_seats_set_requests_open(
    app: AppHandle,
    ls: State<'_, Arc<LiveSeatsState>>,
    requests_open: bool,
) -> Result<HostLiveSeatsStateDto, String> {
    let patch = SeatSettingsPatch {
        requests_open: Some(requests_open),
        supported: None,
        ports: None,
    };
    let _ = ls.api.set_settings(&patch).await?;
    Ok(ls.refresh_host_view(&app).await)
}

#[tauri::command]
pub async fn live_seats_restore_backup(
    state: State<'_, AppState>,
    ra: State<'_, crate::ra::RaState>,
    ls: State<'_, Arc<LiveSeatsState>>,
    backup_id: String,
) -> Result<RestoreBackupReportDto, String> {
    let rom_id = state
        .current_rom
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
        .ok_or_else(|| "no_game".to_owned())?;
    let payloads = backup::read_backup_payloads(&ls.data_dir, &rom_id, &backup_id)
        .map_err(|e| e.to_string())?;
    let hardcore = ra.is_hardcore_active();
    let session = Arc::clone(&state.session);

    let (restored_sram, restored_state, hardcore_blocked_state) =
        tauri::async_runtime::spawn_blocking(move || -> Result<(bool, bool, bool), String> {
            let mut did_sram = false;
            if let Some(sram_bytes) = payloads.sram {
                if let Some(disk) = payloads.srm_disk_path {
                    let _ = std::fs::write(&disk, &sram_bytes);
                }
                let _ = session.set_save_ram(sram_bytes);
                did_sram = true;
            }
            if let Some(state_bytes) = payloads.state {
                if hardcore {
                    return Ok((did_sram, false, true));
                }
                let ok = session
                    .restore_state(state_bytes)
                    .map_err(|e| e.to_string())?;
                return Ok((did_sram, ok, false));
            }
            Ok((did_sram, false, false))
        })
        .await
        .map_err(|e| e.to_string())??;

    Ok(RestoreBackupReportDto {
        restored_sram,
        restored_state,
        hardcore_blocked_state,
    })
}

// --- Comandos Tauri: Convidado (Plano 5) ------------------------------------

#[tauri::command]
pub fn live_seat_guest_state(ls: State<'_, Arc<LiveSeatsState>>) -> GuestLiveSeatStateDto {
    ls.guest_view
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

#[tauri::command]
pub async fn live_seat_guest_preview(
    ls: State<'_, Arc<LiveSeatsState>>,
    live_id: String,
) -> Result<GuestLivePreviewDto, String> {
    let watch = ls.api.watch_state(&live_id).await?;
    let seats = ls.api.guest_seats(&live_id).await.unwrap_or_default();

    let state_str = watch
        .get("state")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("ended")
        .to_owned();
    let post_id = watch
        .get("post_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let host_alva_id = watch
        .get("host_alva_id")
        .or_else(|| watch.get("actor_id"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let host_username = watch
        .get("host_username")
        .or_else(|| watch.get("username"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("host")
        .to_owned();
    let game_title = watch
        .get("game_title")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let viewers = watch
        .get("viewers")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0) as u32;

    Ok(GuestLivePreviewDto {
        live_id,
        post_id,
        state: state_str,
        host_alva_id,
        host_username,
        game_title,
        viewers,
        supported: seats
            .get("supported")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        requests_open: seats
            .get("requests_open")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        can_coop: seats
            .get("can_coop")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        can_takeover: seats
            .get("can_takeover")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
    })
}

#[tauri::command]
pub async fn live_seat_guest_start(
    app: AppHandle,
    ls: State<'_, Arc<LiveSeatsState>>,
    live_id: String,
    mode: String,
    host_username: String,
    game_title: String,
) -> Result<GuestLiveSeatStateDto, String> {
    if mode != "coop" && mode != "takeover" {
        return Err("invalid_request".into());
    }
    ls.leave_guest_cleanly(&app).await;

    ls.set_guest_view(
        &app,
        GuestLiveSeatStateDto {
            phase: "joining".into(),
            live_id: Some(live_id.clone()),
            host_username: Some(host_username.clone()),
            game_title: Some(game_title.clone()),
            mode: Some(mode.clone()),
            port: None,
            seat_id: None,
            reason: None,
            whep_ready: false,
        },
    );

    let join = ls.api.watch_join(&live_id).await?;
    let closed_flag = Arc::new(AtomicBool::new(false));

    // Loop de heartbeat da sala enquanto o convidado permanecer conectado.
    let api_beat = Arc::clone(&ls.api);
    let lid_beat = live_id.clone();
    let beat_secs = join.heartbeat_seconds;
    let closed_beat = Arc::clone(&closed_flag);
    let app_beat = app.clone();
    let beat_task = tauri::async_runtime::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(beat_secs));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        ticker.tick().await;
        loop {
            ticker.tick().await;
            if closed_beat.load(Ordering::Acquire) {
                break;
            }
            if let Err(code) = api_beat.watch_heartbeat(&lid_beat).await {
                if code == "forbidden" || code == "not_found" || code == "not_in_room" {
                    if let Some(state) = app_beat.try_state::<Arc<LiveSeatsState>>() {
                        state.fail_guest(&app_beat, &code).await;
                    }
                    break;
                }
            }
        }
    });

    {
        let mut g = ls.guest_rt.lock().await;
        *g = Some(GuestRuntime {
            live_id: live_id.clone(),
            host_username: host_username.clone(),
            game_title: game_title.clone(),
            mode: mode.clone(),
            port: None,
            seat_id: None,
            whep_url: Some(join.whep_url),
            whep_token: Some(join.token),
            whep_session_url: None,
            pending_guest: None,
            pending_answer: None,
            closed_by_us: closed_flag,
            tasks: vec![beat_task],
        });
    }

    if let Err(code) = ls.api.guest_request(&live_id, &mode).await {
        ls.fail_guest(&app, &code).await;
        return Err(code);
    }

    let snap = GuestLiveSeatStateDto {
        phase: "pending".into(),
        live_id: Some(live_id),
        host_username: Some(host_username),
        game_title: Some(game_title),
        mode: Some(mode),
        port: None,
        seat_id: None,
        reason: None,
        whep_ready: true,
    };
    ls.set_guest_view(&app, snap.clone());
    Ok(snap)
}

#[tauri::command]
pub async fn live_seat_guest_whep_start(
    ls: State<'_, Arc<LiveSeatsState>>,
    offer_sdp: String,
) -> Result<String, String> {
    let (whep_url, token) = {
        let g = ls.guest_rt.lock().await;
        let rt = g.as_ref().ok_or_else(|| "not_watching".to_owned())?;
        (
            rt.whep_url
                .clone()
                .ok_or_else(|| "whep_unavailable".to_owned())?,
            rt.whep_token
                .clone()
                .ok_or_else(|| "whep_unavailable".to_owned())?,
        )
    };
    let (answer_sdp, session_url) = whep_exchange(&whep_url, &token, &offer_sdp).await?;
    {
        let mut g = ls.guest_rt.lock().await;
        if let Some(rt) = g.as_mut() {
            rt.whep_session_url = session_url;
        }
    }
    Ok(answer_sdp)
}

#[tauri::command]
pub async fn live_seat_guest_whep_stop(ls: State<'_, Arc<LiveSeatsState>>) -> Result<(), String> {
    let pair = {
        let mut g = ls.guest_rt.lock().await;
        g.as_mut()
            .and_then(|rt| Some((rt.whep_session_url.take()?, rt.whep_token.clone()?)))
    };
    if let Some((url, tok)) = pair {
        whep_delete(&url, &tok).await;
    }
    Ok(())
}

#[tauri::command]
pub async fn live_seat_guest_leave(
    app: AppHandle,
    ls: State<'_, Arc<LiveSeatsState>>,
) -> Result<(), String> {
    ls.leave_guest_cleanly(&app).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_host_seats_view_and_turn_credentials_without_leaking() {
        let view_json = json!({
            "live_id": "0b9d6c1e-52a4-4d0e-8f3a-7c1e9a2b3d4f",
            "supported": true,
            "requests_open": true,
            "ports": 4,
            "can_coop": true,
            "can_takeover": true,
            "seats": [
                { "seat_id": "seat_1", "port": 1, "mode": "coop", "alva_id": "alva_lu", "username": "lu", "avatar_url": "" }
            ],
            "requests": [
                { "id": "req_1", "alva_id": "alva_r", "username": "rafa", "mode": "takeover", "client": "reemu", "state": "pending", "port": 0 }
            ]
        });
        let dto = parse_host_seats_view(&view_json, Vec::new());
        assert!(dto.available);
        assert!(dto.supported);
        assert_eq!(dto.ports, 4);
        assert_eq!(dto.seats.len(), 1);
        assert_eq!(dto.seats[0].username, "lu");
        assert_eq!(dto.requests.len(), 1);
        assert_eq!(dto.requests[0].client, "reemu");

        let ready_json = json!({
            "seat_id": "seat_1",
            "port": 1,
            "mode": "coop",
            "guest_alva_id": "alva_lu",
            "client": "browser",
            "turn": {
                "urls": ["turn:turn.cloudflare.com:3478?transport=udp"],
                "username": "u_secret",
                "credential": "p_secret",
                "ttl": 15000
            }
        });
        let ans = dto::ReadyAnswer::from_json(&ready_json).expect("ready answer");
        let relay = ans.turn.to_relay_config();
        let dbg = format!("{relay:?}");
        assert!(!dbg.contains("u_secret"));
        assert!(!dbg.contains("p_secret"));
    }

    #[test]
    fn close_reason_mapping_covers_host_reportable_reasons() {
        assert_eq!(
            map_close_reason(CloseReason::ConnectTimeout),
            Some("connect_timeout")
        );
        assert_eq!(map_close_reason(CloseReason::Silent), Some("silent"));
        assert_eq!(
            map_close_reason(CloseReason::MaxDuration),
            Some("max_duration")
        );
        assert_eq!(map_close_reason(CloseReason::RelayLost), Some("relay_lost"));
        assert_eq!(
            map_close_reason(CloseReason::PeerClosed),
            Some("peer_closed")
        );
        assert_eq!(map_close_reason(CloseReason::Local), None);
    }

    #[test]
    fn realtime_dispatches_live_seat_frames_via_managed_arc_helper() {
        let rt_src = include_str!("../realtime.rs");
        assert!(
            rt_src.contains("crate::live_seats::dispatch_sse_frame(&app, &frame)"),
            "realtime.rs must dispatch live_seat* SSE frames via live_seats::dispatch_sse_frame"
        );
        assert!(
            !rt_src.contains("try_state::<crate::live_seats::LiveSeatsState>()"),
            "LiveSeatsState is managed as Arc<LiveSeatsState>, never bare LiveSeatsState"
        );
    }
}
