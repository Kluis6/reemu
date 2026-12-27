//! Opções de sistema (Configurações › Sistema): iniciar junto com o sistema,
//! abrir em tela cheia e execução em segundo plano no System Tray (minimizar,
//! fechar para a bandeja e iniciar direto na bandeja).
//!
//! - Iniciar com o sistema: plugin oficial `tauri-plugin-autostart`
//!   (v2.tauri.app/plugin/autostart). O estado mora no próprio sistema
//!   (registro no Windows), então não é guardado aqui: lê com
//!   `is_enabled()`, muda com `enable()`/`disable()`.
//! - Preferências de janela e bandeja: `app-settings.json` na pasta de dados.
//!   O Rust precisa delas antes de a interface carregar.
//! - Bandeja: `tauri::tray` com o recurso `tray-icon`, integrada ao
//!   [`crate::background::BackgroundRuntime`] para refletir cargas ativas
//!   (sincronizações, downloads ou futuros recursos como player de podcasts)
//!   de forma totalmente agnóstica ao subsistema em execução.

use crate::background::{BackgroundRuntime, BackgroundStatusDto};
use input_desktop::pad_source::{self, Driver};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use tauri_plugin_autostart::ManagerExt;

const FILE: &str = "app-settings.json";
const TRAY_ID: &str = "reemu-tray";
pub const SYNC_TRAY_ACTION_ID: &str = "sync.run_now";

/// O que fica no `app-settings.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SystemPrefs {
    pub start_fullscreen: bool,
    pub minimize_to_tray: bool,
    /// Botão X da janela / Alt+F4 mantém o ReEmu na bandeja em baixo consumo.
    pub close_to_tray: bool,
    /// Abre direto no System Tray ao iniciar o aplicativo (útil junto ao autostart).
    pub start_in_tray: bool,
    /// Chave do `input_desktop::pad_source::Driver`; vazio/desconhecido =
    /// automático.
    pub controller_driver: String,
    /// Acelera a navegação pelos menus ao segurar uma direção no controle.
    pub nav_acceleration: bool,
    /// Rewind em tempo real ligado? Desligado por padrão (doc 17, fase 3).
    pub rewind_enabled: bool,
    /// Limite de RAM do buffer de rewind em MiB (`0` = padrão 128 MiB).
    pub rewind_budget_mb: u32,
    /// Atalho padrão (`Backspace`) do rewind já semeado uma vez no banco?
    pub rewind_hotkey_seeded: bool,
    /// Atraso de input padrão da partida online (`0` = automático, `1..=4` frames).
    pub netplay_input_delay: u8,
    /// Força a partida online a usar somente o relay TURN (sem expor IP).
    pub netplay_relay_only: bool,
    /// Mostra o HUD de conexão (ping e rollback) durante a partida online.
    pub netplay_show_hud: bool,
    /// Quadros especulativos de Run-Ahead (`0` = desligado, `1` ou `2` quadros)
    /// para reduzir latência de entrada em cores de software.
    pub run_ahead_frames: u8,
}

impl Default for SystemPrefs {
    fn default() -> Self {
        Self {
            start_fullscreen: false,
            minimize_to_tray: false,
            close_to_tray: false,
            start_in_tray: false,
            controller_driver: String::new(),
            nav_acceleration: false,
            rewind_enabled: false,
            rewind_budget_mb: 0,
            rewind_hotkey_seeded: false,
            netplay_input_delay: 0,
            netplay_relay_only: false,
            netplay_show_hud: true,
            run_ahead_frames: 0,
        }
    }
}

impl SystemPrefs {
    pub fn controller_driver(&self) -> Driver {
        Driver::from_key(&self.controller_driver).unwrap_or_default()
    }

    pub fn effective_rewind_budget_mb(&self) -> u32 {
        if self.rewind_budget_mb == 0 {
            domain::rewind::DEFAULT_REWIND_BUDGET_MB
        } else {
            self.rewind_budget_mb.clamp(
                domain::rewind::MIN_REWIND_BUDGET_MB,
                domain::rewind::MAX_REWIND_BUDGET_MB,
            )
        }
    }
}

/// Rótulos localizados do menu e tooltip do System Tray.
#[derive(Debug, Clone)]
pub struct TrayLabels {
    pub open: String,
    pub quit: String,
    pub idle_status: String,
    pub sync_now: String,
    pub syncing_saves: String,
    pub syncing_catalog: String,
}

impl Default for TrayLabels {
    fn default() -> Self {
        Self {
            open: "Abrir o ReEmu".into(),
            quit: "Sair".into(),
            idle_status: "Em segundo plano (baixo consumo)".into(),
            sync_now: "Sincronizar agora".into(),
            syncing_saves: "Sincronizando saves na nuvem…".into(),
            syncing_catalog: "Sincronizando catálogo…".into(),
        }
    }
}

pub struct SystemState {
    prefs: Mutex<SystemPrefs>,
    labels: Mutex<TrayLabels>,
    restore_fullscreen: AtomicBool,
    explicit_exit: AtomicBool,
    path: PathBuf,
}

impl SystemState {
    pub fn prefs(&self) -> SystemPrefs {
        self.prefs.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn labels(&self) -> TrayLabels {
        self.labels
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn rewind_prefs(&self) -> (bool, u32) {
        let p = self.prefs();
        (p.rewind_enabled, p.effective_rewind_budget_mb())
    }

    pub fn run_ahead_frames(&self) -> u8 {
        self.prefs().run_ahead_frames.min(2)
    }

    fn update(&self, f: impl FnOnce(&mut SystemPrefs)) -> Result<(), String> {
        let mut prefs = self.prefs.lock().unwrap_or_else(|p| p.into_inner());
        let mut next = prefs.clone();
        f(&mut next);
        let json = serde_json::to_string_pretty(&next).map_err(|e| e.to_string())?;
        std::fs::write(&self.path, json).map_err(|e| format!("{}: {e}", self.path.display()))?;
        *prefs = next;
        Ok(())
    }
}

/// Lê as preferências (arquivo ausente ou inválido = padrões) e registra o
/// estado. Chamar no `setup`.
pub fn init<R: Runtime>(app: &AppHandle<R>, data_dir: &Path) -> SystemPrefs {
    let path = data_dir.join(FILE);
    let prefs = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<SystemPrefs>(&s).ok())
        .unwrap_or_default();
    input_desktop::gamepad::set_nav_acceleration(prefs.nav_acceleration);
    app.manage(SystemState {
        prefs: Mutex::new(prefs.clone()),
        labels: Mutex::new(TrayLabels::default()),
        restore_fullscreen: AtomicBool::new(false),
        explicit_exit: AtomicBool::new(false),
        path,
    });
    prefs
}

/// Aplica o modo inicial da janela principal: bandeja silenciosa (`start_in_tray`)
/// ou tela cheia (`start_fullscreen`). Se a criação do ícone de bandeja falhar no
/// ambiente gráfico, mantém a janela visível para nunca deixar o app inacessível.
pub fn apply_startup_window_mode(app: &AppHandle, prefs: &SystemPrefs) {
    if prefs.start_in_tray {
        if let Some(sys) = app.try_state::<SystemState>() {
            sys.restore_fullscreen
                .store(prefs.start_fullscreen, Ordering::Relaxed);
        }
        if hide_main_window_to_tray(app, false).is_ok() {
            log::info!("iniciado em segundo plano no System Tray");
            return;
        }
    }
    if prefs.start_fullscreen {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.set_fullscreen(true);
        }
    }
}

/// Marca que o encerramento veio de uma ação explícita de sair (`quit_app` ou
/// item "Sair" da bandeja), não devendo ser interceptado por `close_to_tray`.
pub fn mark_explicit_exit<R: Runtime>(app: &AppHandle<R>) {
    if let Some(sys) = app.try_state::<SystemState>() {
        sys.explicit_exit.store(true, Ordering::SeqCst);
    }
}

pub fn is_explicit_exit<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.try_state::<SystemState>()
        .is_some_and(|s| s.explicit_exit.load(Ordering::SeqCst))
}

pub fn current_syncing_saves_label<R: Runtime>(app: &AppHandle<R>) -> String {
    app.try_state::<SystemState>()
        .map(|s| s.labels().syncing_saves)
        .unwrap_or_else(|| TrayLabels::default().syncing_saves)
}

pub fn current_syncing_catalog_label<R: Runtime>(app: &AppHandle<R>) -> String {
    app.try_state::<SystemState>()
        .map(|s| s.labels().syncing_catalog)
        .unwrap_or_else(|| TrayLabels::default().syncing_catalog)
}

/// Estado completo pra tela de Configurações.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "SystemSettings"))]
pub struct SystemSettings {
    autostart: bool,
    start_fullscreen: bool,
    minimize_to_tray: bool,
    close_to_tray: bool,
    start_in_tray: bool,
}

#[tauri::command]
pub fn get_system_settings<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, SystemState>,
) -> SystemSettings {
    let prefs = state.prefs();
    SystemSettings {
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        start_fullscreen: prefs.start_fullscreen,
        minimize_to_tray: prefs.minimize_to_tray,
        close_to_tray: prefs.close_to_tray,
        start_in_tray: prefs.start_in_tray,
    }
}

#[tauri::command]
pub fn set_autostart<R: Runtime>(app: AppHandle<R>, enabled: bool) -> Result<(), String> {
    let launcher = app.autolaunch();
    if enabled {
        launcher.enable()
    } else {
        launcher.disable()
    }
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_start_fullscreen(state: State<'_, SystemState>, enabled: bool) -> Result<(), String> {
    state.update(|p| p.start_fullscreen = enabled)
}

#[tauri::command]
pub fn set_minimize_to_tray(state: State<'_, SystemState>, enabled: bool) -> Result<(), String> {
    state.update(|p| p.minimize_to_tray = enabled)
}

#[tauri::command]
pub fn set_close_to_tray(state: State<'_, SystemState>, enabled: bool) -> Result<(), String> {
    state.update(|p| p.close_to_tray = enabled)
}

#[tauri::command]
pub fn set_start_in_tray(state: State<'_, SystemState>, enabled: bool) -> Result<(), String> {
    state.update(|p| p.start_in_tray = enabled)
}

/// Envia o ReEmu explicitamente para o System Tray (ex.: pelo menu de energia com
/// controle). Se houver um jogo aberto, faz o unload limpo antes de recolher a
/// janela, garantindo flush da `.srm` e sincronização na nuvem em segundo plano.
#[tauri::command]
pub async fn enter_tray(app: AppHandle) -> Result<(), String> {
    unload_if_active(&app).await;
    hide_main_window_to_tray(&app, true)
}

/// Preferências do Rewind em tempo real guardadas em `app-settings.json`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "RewindSettings"))]
pub struct RewindSettings {
    pub enabled: bool,
    pub budget_mb: u32,
}

#[tauri::command]
pub fn get_rewind_settings(state: State<'_, SystemState>) -> RewindSettings {
    let (enabled, budget_mb) = state.rewind_prefs();
    RewindSettings { enabled, budget_mb }
}

#[tauri::command]
pub async fn set_rewind_settings(
    app: AppHandle,
    state: State<'_, SystemState>,
    enabled: bool,
    budget_mb: u32,
) -> Result<RewindSettings, String> {
    let clamped = budget_mb.clamp(
        domain::rewind::MIN_REWIND_BUDGET_MB,
        domain::rewind::MAX_REWIND_BUDGET_MB,
    );
    state.update(|p| {
        p.rewind_enabled = enabled;
        p.rewind_budget_mb = clamped;
    })?;
    crate::commands::reapply_rewind_if_running(&app).await;
    Ok(RewindSettings {
        enabled,
        budget_mb: clamped,
    })
}

pub(crate) fn netplay_settings_of(p: &SystemPrefs) -> crate::netplay::dto::NetplaySettings {
    crate::netplay::dto::NetplaySettings {
        input_delay: p.netplay_input_delay.min(4),
        relay_only: p.netplay_relay_only,
        show_hud: p.netplay_show_hud,
    }
}

#[tauri::command]
pub fn get_netplay_settings(state: State<'_, SystemState>) -> crate::netplay::dto::NetplaySettings {
    netplay_settings_of(&state.prefs())
}

#[tauri::command]
pub fn set_netplay_settings(
    app: AppHandle,
    state: State<'_, SystemState>,
    settings: crate::netplay::dto::NetplaySettings,
) -> Result<crate::netplay::dto::NetplaySettings, String> {
    if settings.input_delay > 4 {
        return Err("invalid_request".into());
    }
    state.update(|p| {
        p.netplay_input_delay = settings.input_delay;
        p.netplay_relay_only = settings.relay_only;
        p.netplay_show_hud = settings.show_hud;
    })?;
    let _ = app.emit("netplay-settings-changed", &settings);
    Ok(settings)
}

/// Preferências de redução de latência por Run-Ahead (`0..=2` quadros).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "RunAheadSettings"))]
pub struct RunAheadSettings {
    pub frames: u8,
}

#[tauri::command]
pub fn get_run_ahead_settings(state: State<'_, SystemState>) -> RunAheadSettings {
    RunAheadSettings {
        frames: state.run_ahead_frames(),
    }
}

#[tauri::command]
pub async fn set_run_ahead_settings(
    app: AppHandle,
    state: State<'_, SystemState>,
    frames: u8,
) -> Result<RunAheadSettings, String> {
    let clamped = frames.min(2);
    state.update(|p| {
        p.run_ahead_frames = clamped;
    })?;
    crate::commands::reapply_run_ahead_if_running(&app).await;
    Ok(RunAheadSettings { frames: clamped })
}

/// Semeia uma única vez o atalho padrão `Backspace` para `SystemAction::Rewind`
/// sem sobrescrever escolhas existentes do usuário.
pub async fn seed_rewind_hotkey_once(state: &SystemState, pool: &db::Db) {
    use domain::hotkeys::{HotkeyBinding, SystemAction, SystemHotkeyRepository};
    if state.prefs().rewind_hotkey_seeded {
        return;
    }
    let repo = db::SystemHotkeysRepo::new(pool.clone());
    let Ok(existing) = repo.list().await else {
        return;
    };
    if existing.is_empty() {
        let _ = repo
            .set(&HotkeyBinding {
                action: SystemAction::ToggleMenuOverlay,
                trigger: vec![domain::input::RawInputEvent::Keyboard {
                    scancode: input_desktop::keymap::key_scancode("F1"),
                }],
                device_guid: None,
            })
            .await;
    }
    let backspace = domain::input::RawInputEvent::Keyboard {
        scancode: input_desktop::keymap::key_scancode("Backspace"),
    };
    let already_has_rewind = existing.iter().any(|b| b.action == SystemAction::Rewind);
    let backspace_taken = existing
        .iter()
        .any(|b| b.trigger.len() == 1 && b.trigger[0] == backspace);
    if !already_has_rewind && !backspace_taken {
        let _ = repo
            .set(&HotkeyBinding {
                action: SystemAction::Rewind,
                trigger: vec![backspace],
                device_guid: None,
            })
            .await;
    }
    let _ = state.update(|p| p.rewind_hotkey_seeded = true);
}

/// Driver de controle atual e se dá pra escolher neste sistema.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, rename = "ControllerDriverSettings")
)]
pub struct ControllerDriverSettings {
    #[cfg_attr(test, ts(type = "'auto' | 'xinput' | 'directinput' | 'wgi'"))]
    driver: &'static str,
    supported: bool,
}

#[tauri::command]
pub fn get_controller_driver(state: State<'_, SystemState>) -> ControllerDriverSettings {
    ControllerDriverSettings {
        driver: state.prefs().controller_driver().key(),
        supported: pad_source::DRIVER_CHOICE_SUPPORTED,
    }
}

/// Síncrono de propósito: "Commands without the async keyword are executed on
/// the main thread" (v2.tauri.app/develop/calling-rust) e o SDL só reinicia nela.
#[tauri::command]
pub fn set_controller_driver(state: State<'_, SystemState>, driver: String) -> Result<(), String> {
    let d = Driver::from_key(&driver).ok_or_else(|| format!("driver desconhecido: {driver}"))?;
    pad_source::set_driver_on_main_thread(d)?;
    state.update(|p| p.controller_driver = d.key().to_string())
}

#[tauri::command]
pub fn get_nav_acceleration(state: State<'_, SystemState>) -> bool {
    state.prefs().nav_acceleration
}

#[tauri::command]
pub fn set_nav_acceleration(state: State<'_, SystemState>, enabled: bool) -> Result<(), String> {
    state.update(|p| p.nav_acceleration = enabled)?;
    input_desktop::gamepad::set_nav_acceleration(enabled);
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn set_tray_labels(
    app: AppHandle,
    state: State<'_, SystemState>,
    open: String,
    quit: String,
    idle_status: Option<String>,
    sync_now: Option<String>,
    syncing_saves: Option<String>,
    syncing_catalog: Option<String>,
) {
    let defaults = TrayLabels::default();
    let sync_label = sync_now.unwrap_or(defaults.sync_now);
    *state.labels.lock().unwrap_or_else(|p| p.into_inner()) = TrayLabels {
        open,
        quit,
        idle_status: idle_status.unwrap_or(defaults.idle_status),
        sync_now: sync_label.clone(),
        syncing_saves: syncing_saves.unwrap_or(defaults.syncing_saves),
        syncing_catalog: syncing_catalog.unwrap_or(defaults.syncing_catalog),
    };
    if let Some(bg) = app.try_state::<BackgroundRuntime>() {
        bg.set_tray_action_label(SYNC_TRAY_ACTION_ID, sync_label);
        refresh_tray_if_visible(&app, &bg.status());
    }
}

async fn unload_if_active(app: &AppHandle) {
    let has_active_session = app
        .try_state::<crate::commands::AppState>()
        .is_some_and(|st| !matches!(st.session.state(), emu_session::SessionState::Idle));
    if has_active_session {
        if let Err(e) = crate::commands::unload_game(app.clone()).await {
            log::warn!("bandeja: falha ao descarregar jogo ativo: {}", e.message);
        }
    }
}

/// Evento `Resized` da janela principal: com "minimizar para a bandeja"
/// ligado, uma janela minimizada vai pra bandeja (some da barra de tarefas) e
/// estaciona os recursos de interface/GPU/controle.
pub fn on_main_resized(app: &AppHandle) {
    let Some(state) = app.try_state::<SystemState>() else {
        return;
    };
    if !state.prefs().minimize_to_tray {
        return;
    }
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    if !win.is_minimized().unwrap_or(false) {
        return;
    }
    // Se havia partida rodando ao minimizar pelo botao `_`, pausa a sessao para
    // zerar consumo de CPU/audio mantendo o ponto da partida ao restaurar.
    if let Some(app_state) = app.try_state::<crate::commands::AppState>() {
        if matches!(
            app_state.session.state(),
            emu_session::SessionState::Running
        ) {
            app_state.session.set_paused(true);
            if let Some(bg) = app.try_state::<BackgroundRuntime>() {
                bg.set_game_running(false);
            }
        }
    }
    if let Err(e) = hide_main_window_to_tray(app, false) {
        log::warn!("bandeja: não deu pra criar o ícone ({e}) - janela fica minimizada");
    }
}

/// Evento `CloseRequested` da janela principal (`X` / `Alt+F4`): quando
/// `close_to_tray` está ativo e não foi um `Sair` explícito, recolhe o app
/// para o System Tray descarregando qualquer jogo aberto com segurança.
pub fn on_main_close_requested(app: &AppHandle, api: &tauri::CloseRequestApi) {
    if is_explicit_exit(app) {
        return;
    }
    let Some(sys) = app.try_state::<SystemState>() else {
        return;
    };
    if !sys.prefs().close_to_tray {
        return;
    }
    if let Err(e) = show_or_update_tray(app, &sys) {
        log::warn!(
            "bandeja: ícone indisponível no fechamento ({e}) - seguindo encerramento normal"
        );
        return;
    }
    api.prevent_close();
    let app_bg = app.clone();
    tauri::async_runtime::spawn(async move {
        unload_if_active(&app_bg).await;
        let _ = hide_main_window_to_tray(&app_bg, true);
    });
}

fn hide_main_window_to_tray(app: &AppHandle, capture_fullscreen: bool) -> Result<(), String> {
    let sys = app
        .try_state::<SystemState>()
        .ok_or_else(|| "estado de sistema indisponível".to_string())?;
    show_or_update_tray(app, &sys).map_err(|e| e.to_string())?;

    if let Some(win) = app.get_webview_window("main") {
        if capture_fullscreen {
            let was_fs = win.is_fullscreen().unwrap_or(false);
            sys.restore_fullscreen.store(was_fs, Ordering::Relaxed);
            if was_fs {
                let _ = win.set_fullscreen(false);
            }
        }
        let _ = win.hide();
    }

    crate::presence::on_main_window_hidden(app);
    if let Some(bg) = app.try_state::<BackgroundRuntime>() {
        bg.set_in_tray(true);
    }
    crate::live::notify_background(app, true);
    Ok(())
}

/// Formata a linha de status do menu e o texto do tooltip da bandeja de maneira
/// agnóstica aos módulos que estiverem segurando leases no `BackgroundRuntime`.
pub fn format_tray_status_and_tooltip(
    labels: &TrayLabels,
    status: &BackgroundStatusDto,
) -> (String, String) {
    if status.workloads.is_empty() {
        let line = labels.idle_status.clone();
        let tooltip = format!("ReEmu · {line}");
        return (line, tooltip);
    }

    let first = &status.workloads[0];
    let first_text = match first.progress {
        Some(pct) => format!("{} ({pct}%)", first.title),
        None => first.title.clone(),
    };
    let line = if status.workloads.len() == 1 {
        first_text
    } else {
        format!("{} (+{})", first_text, status.workloads.len() - 1)
    };
    let tooltip = format!("ReEmu · {line}");
    (line, tooltip)
}

fn build_tray_menu(
    app: &AppHandle,
    labels: &TrayLabels,
    status: &BackgroundStatusDto,
) -> tauri::Result<(Menu<tauri::Wry>, String)> {
    let (status_line, tooltip) = format_tray_status_and_tooltip(labels, status);
    let status_item = MenuItem::with_id(app, "tray-status", &status_line, false, None::<&str>)?;

    let dynamic_actions = app
        .try_state::<BackgroundRuntime>()
        .map(|bg| bg.list_tray_actions())
        .unwrap_or_default();

    let mut action_items: Vec<MenuItem<tauri::Wry>> = Vec::with_capacity(dynamic_actions.len());
    for action in &dynamic_actions {
        action_items.push(MenuItem::with_id(
            app,
            &action.id,
            &action.label,
            action.enabled,
            None::<&str>,
        )?);
    }

    let sep_top = PredefinedMenuItem::separator(app)?;
    let sep_bottom = PredefinedMenuItem::separator(app)?;
    let open = MenuItem::with_id(app, "tray-open", &labels.open, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "tray-quit", &labels.quit, true, None::<&str>)?;

    let mut refs: Vec<&dyn IsMenuItem<tauri::Wry>> = Vec::new();
    refs.push(&status_item);
    if !action_items.is_empty() {
        refs.push(&sep_top);
        for item in &action_items {
            refs.push(item);
        }
    }
    refs.push(&sep_bottom);
    refs.push(&open);
    refs.push(&quit);

    let menu = Menu::with_items(app, &refs)?;
    Ok((menu, tooltip))
}

fn show_or_update_tray(app: &AppHandle, state: &SystemState) -> tauri::Result<()> {
    let labels = state.labels();
    let status = app
        .try_state::<BackgroundRuntime>()
        .map(|bg| bg.status())
        .unwrap_or(BackgroundStatusDto {
            in_tray: true,
            webview_suspended: true,
            active_capabilities: Vec::new(),
            workloads: Vec::new(),
        });
    let (menu, tooltip) = build_tray_menu(app, &labels, &status)?;

    if let Some(existing) = app.tray_by_id(TRAY_ID) {
        let _ = existing.set_menu(Some(menu));
        let _ = existing.set_tooltip(Some(&tooltip));
        return Ok(());
    }

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip(&tooltip)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "tray-open" => restore(app),
            "tray-quit" => {
                mark_explicit_exit(app);
                app.exit(0);
            }
            action_id => {
                if let Some(bg) = app.try_state::<BackgroundRuntime>() {
                    let _ = bg.invoke_tray_action(action_id, app);
                }
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                restore(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// Atualiza o menu e tooltip da bandeja em tempo real quando cargas de trabalho
/// começam, avançam ou terminam enquanto o ícone está visível.
pub fn refresh_tray_if_visible(app: &AppHandle, status: &BackgroundStatusDto) {
    if app.tray_by_id(TRAY_ID).is_none() {
        return;
    }
    let Some(sys) = app.try_state::<SystemState>() else {
        return;
    };
    let labels = sys.labels();
    if let Ok((menu, tooltip)) = build_tray_menu(app, &labels, status) {
        if let Some(tray) = app.tray_by_id(TRAY_ID) {
            let _ = tray.set_menu(Some(menu));
            let _ = tray.set_tooltip(Some(&tooltip));
        }
    }
}

/// Traz a janela de volta da bandeja, reativa os subsistemas estacionados e remove o ícone.
pub fn restore(app: &AppHandle) {
    let restore_fs = app
        .try_state::<SystemState>()
        .is_some_and(|s| s.restore_fullscreen.swap(false, Ordering::Relaxed));

    if let Some(bg) = app.try_state::<BackgroundRuntime>() {
        let has_running_game = app
            .try_state::<crate::commands::AppState>()
            .is_some_and(|st| matches!(st.session.state(), emu_session::SessionState::Running));
        bg.set_game_running(has_running_game);
        bg.set_in_tray(false);
    }
    crate::live::notify_background(app, false);

    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        if restore_fs {
            let _ = win.set_fullscreen(true);
        }
        let _ = win.set_focus();
    }
    let _ = app.remove_tray_by_id(TRAY_ID);
    crate::presence::on_main_window_restored(app);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::background::BackgroundWorkloadDto;

    #[test]
    fn system_prefs_defaults_keep_existing_json_compatible() {
        let parsed: SystemPrefs = serde_json::from_str(r#"{"minimizeToTray":true}"#).unwrap();
        assert!(parsed.minimize_to_tray);
        assert!(!parsed.nav_acceleration);
        assert!(!parsed.close_to_tray);
        assert!(!parsed.start_in_tray);
        assert!(parsed.netplay_show_hud);
        assert_eq!(parsed.netplay_input_delay, 0);
        assert!(!parsed.netplay_relay_only);
    }

    #[test]
    fn netplay_settings_round_trip_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let st = SystemState {
            prefs: Mutex::new(SystemPrefs::default()),
            labels: Mutex::new(TrayLabels::default()),
            restore_fullscreen: AtomicBool::new(false),
            explicit_exit: AtomicBool::new(false),
            path: path.clone(),
        };
        let d = netplay_settings_of(&st.prefs());
        assert_eq!((d.input_delay, d.relay_only, d.show_hud), (0, false, true));

        st.update(|p| {
            p.netplay_input_delay = 3;
            p.netplay_relay_only = true;
            p.netplay_show_hud = false;
        })
        .unwrap();
        let d = netplay_settings_of(&st.prefs());
        assert_eq!((d.input_delay, d.relay_only, d.show_hud), (3, true, false));

        let reloaded: SystemPrefs =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let d2 = netplay_settings_of(&reloaded);
        assert_eq!(
            (d2.input_delay, d2.relay_only, d2.show_hud),
            (3, true, false)
        );
    }

    #[test]
    fn format_tray_status_reflects_idle_and_active_workloads() {
        let labels = TrayLabels::default();
        let idle = BackgroundStatusDto {
            in_tray: true,
            webview_suspended: true,
            active_capabilities: vec![],
            workloads: vec![],
        };
        let (line, tip) = format_tray_status_and_tooltip(&labels, &idle);
        assert_eq!(line, labels.idle_status);
        assert!(tip.starts_with("ReEmu · "));

        let active = BackgroundStatusDto {
            in_tray: true,
            webview_suspended: true,
            active_capabilities: vec!["audio_output".into(), "network_io".into()],
            workloads: vec![
                BackgroundWorkloadDto {
                    id: 1,
                    kind: "podcast_player".into(),
                    title: "Podcast Retro #12".into(),
                    capabilities: vec!["audio_output".into()],
                    progress: Some(45),
                },
                BackgroundWorkloadDto {
                    id: 2,
                    kind: "cloud_sync".into(),
                    title: "Sincronizando saves".into(),
                    capabilities: vec!["network_io".into()],
                    progress: None,
                },
            ],
        };
        let (active_line, active_tip) = format_tray_status_and_tooltip(&labels, &active);
        assert_eq!(active_line, "Podcast Retro #12 (45%) (+1)");
        assert_eq!(active_tip, "ReEmu · Podcast Retro #12 (45%) (+1)");
    }
}
