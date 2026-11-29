//! Coordenador agnostico de execucao em segundo plano (System Tray) e orcamento
//! proporcional de recursos de hardware/SO.
//!
//! Principios de arquitetura:
//! - Nenhum subsistema (Cloud Save, Catalogo, Meu Log, downloads ou futuros modulos
//!   como player de podcasts/musica) e acoplado diretamente ao codigo da bandeja;
//! - Cada tarefa ativa adquire um lease RAII ([`WorkloadGuard`]) declarando apenas
//!   as capacidades reais de que precisa ([`ResourceCaps`]);
//! - Enquanto o ReEmu esta na bandeja sem tarefas que exijam GPU, controle ou video,
//!   os lacos continuos (`emu-gamepad`, `reemu-input-bridge`, `reemu-video-pump` e
//!   `reemu-play-clock`) ficam estacionados em `Condvar` com **0 wakeups/s**;
//! - Provedores de segundo plano podem registrar acoes dinamicas de menu na bandeja
//!   (ex.: "Sincronizar agora", ou futuramente "Pausar episodio" / "Proximo capitulo")
//!   sem alterar `system.rs`.

use serde::Serialize;
use std::collections::BTreeMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use tauri::{AppHandle, Emitter};

pub const BACKGROUND_EVENT: &str = "background-state";

/// Capacidades de recursos declaradas por uma carga de trabalho em segundo plano.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ResourceCaps(u32);

impl ResourceCaps {
    /// Apenas espera assincrona ociosa (timers Tokio / IOCP / epoll).
    pub const NONE: Self = Self(0);
    /// E/S intermitente de rede e disco (ex.: Cloud Save, Catalogo, uploads).
    pub const NETWORK_IO: Self = Self(1 << 0);
    /// Stream continuo de audio em segundo plano (ex.: futuro player de podcasts/musica).
    pub const AUDIO_OUTPUT: Self = Self(1 << 1);
    /// Leitura de controles fisicos mesmo com a janela oculta na bandeja.
    pub const CONTROLLER_INPUT: Self = Self(1 << 2);
    /// Processamento/apresentacao de quadros na GPU.
    pub const VIDEO_SURFACE: Self = Self(1 << 3);

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[inline]
    pub const fn contains(self, flag: Self) -> bool {
        (self.0 & flag.0) == flag.0
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn names(self) -> Vec<String> {
        let mut out = Vec::new();
        if self.contains(Self::NETWORK_IO) {
            out.push("network_io".to_owned());
        }
        if self.contains(Self::AUDIO_OUTPUT) {
            out.push("audio_output".to_owned());
        }
        if self.contains(Self::CONTROLLER_INPUT) {
            out.push("controller_input".to_owned());
        }
        if self.contains(Self::VIDEO_SURFACE) {
            out.push("video_surface".to_owned());
        }
        out
    }
}

/// Portao de estacionamento para threads nativas: caminho rapido sem lock (`AtomicBool`)
/// quando aberto em primeiro plano e espera em `Condvar` (0% CPU) quando fechado na bandeja.
#[derive(Clone)]
pub struct ThreadGate {
    inner: Arc<ThreadGateInner>,
}

struct ThreadGateInner {
    open_fast: AtomicBool,
    state: Mutex<bool>,
    cvar: Condvar,
}

impl ThreadGate {
    pub fn new(open: bool) -> Self {
        Self {
            inner: Arc::new(ThreadGateInner {
                open_fast: AtomicBool::new(open),
                state: Mutex::new(open),
                cvar: Condvar::new(),
            }),
        }
    }

    #[inline]
    pub fn is_open(&self) -> bool {
        self.inner.open_fast.load(Ordering::Acquire)
    }

    pub fn set_open(&self, open: bool) {
        let mut guard = self.inner.state.lock().unwrap_or_else(|p| p.into_inner());
        let prev = *guard;
        *guard = open;
        self.inner.open_fast.store(open, Ordering::Release);
        drop(guard);
        if !prev && open {
            self.inner.cvar.notify_all();
        }
    }

    /// Bloqueia a thread atual ate o portao abrir. Devolve `true` se a thread
    /// efetivamente estacionou e acabou de acordar.
    pub fn wait_until_open(&self) -> bool {
        if self.inner.open_fast.load(Ordering::Acquire) {
            return false;
        }
        let mut guard = self.inner.state.lock().unwrap_or_else(|p| p.into_inner());
        let mut parked = false;
        while !*guard {
            parked = true;
            guard = self
                .inner
                .cvar
                .wait(guard)
                .unwrap_or_else(|p| p.into_inner());
        }
        parked
    }
}

/// Descricao inicial ao registrar uma carga de trabalho em execucao.
#[derive(Debug, Clone)]
pub struct WorkloadSpec {
    pub kind: String,
    pub title: String,
    pub caps: ResourceCaps,
    pub progress: Option<u8>,
}

impl WorkloadSpec {
    pub fn new(kind: impl Into<String>, title: impl Into<String>, caps: ResourceCaps) -> Self {
        Self {
            kind: kind.into(),
            title: title.into(),
            caps,
            progress: None,
        }
    }

    #[allow(dead_code)]
    pub fn with_progress(mut self, pct: u8) -> Self {
        self.progress = Some(pct.min(100));
        self
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "BackgroundWorkload"))]
pub struct BackgroundWorkloadDto {
    #[cfg_attr(test, ts(type = "number"))]
    pub id: u64,
    pub kind: String,
    pub title: String,
    pub capabilities: Vec<String>,
    pub progress: Option<u8>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "BackgroundStatus"))]
pub struct BackgroundStatusDto {
    pub in_tray: bool,
    pub webview_suspended: bool,
    pub active_capabilities: Vec<String>,
    pub workloads: Vec<BackgroundWorkloadDto>,
}

/// Plano calculado de ativacao das threads nativas a partir do estado atual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourcePlan {
    pub effective_caps: ResourceCaps,
    pub gamepad_active: bool,
    pub input_bridge_active: bool,
    pub video_pump_active: bool,
    pub play_clock_active: bool,
    pub webview_suspended: bool,
}

pub fn compute_resource_plan(
    in_tray: bool,
    game_running: bool,
    effective_caps: ResourceCaps,
) -> ResourcePlan {
    let need_controller =
        !in_tray || game_running || effective_caps.contains(ResourceCaps::CONTROLLER_INPUT);
    let need_video =
        !in_tray || game_running || effective_caps.contains(ResourceCaps::VIDEO_SURFACE);
    let need_play_clock = !in_tray || game_running;
    let webview_suspended = in_tray && !effective_caps.contains(ResourceCaps::VIDEO_SURFACE);

    ResourcePlan {
        effective_caps,
        gamepad_active: need_controller,
        input_bridge_active: need_controller,
        video_pump_active: need_video,
        play_clock_active: need_play_clock,
        webview_suspended,
    }
}

#[derive(Clone)]
struct WorkloadEntry {
    id: u64,
    kind: String,
    title: String,
    caps: ResourceCaps,
    progress: Option<u8>,
}

pub type TrayActionCallback = Arc<dyn Fn(&AppHandle) + Send + Sync>;

#[derive(Clone)]
pub struct TrayActionSnapshot {
    pub id: String,
    pub label: String,
    pub order: i32,
    pub enabled: bool,
}

#[derive(Clone)]
struct TrayActionRecord {
    id: String,
    label: String,
    order: i32,
    enabled: bool,
    callback: TrayActionCallback,
}

type ChangeObserver = Arc<dyn Fn(&BackgroundStatusDto) + Send + Sync>;
type GamepadSuspender = Arc<dyn Fn(bool) + Send + Sync>;

struct RuntimeState {
    in_tray: bool,
    game_running: bool,
    workloads: BTreeMap<u64, WorkloadEntry>,
    actions: BTreeMap<String, TrayActionRecord>,
    last_plan: ResourcePlan,
    observer: Option<ChangeObserver>,
    gamepad_suspender: Option<GamepadSuspender>,
}

struct BackgroundInner {
    next_id: AtomicU64,
    state: Mutex<RuntimeState>,
    input_bridge_gate: ThreadGate,
    video_pump_gate: ThreadGate,
    play_clock_gate: ThreadGate,
}

#[derive(Clone)]
pub struct BackgroundRuntime {
    inner: Arc<BackgroundInner>,
}

impl Default for BackgroundRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl BackgroundRuntime {
    pub fn new() -> Self {
        let initial_plan = compute_resource_plan(false, false, ResourceCaps::NONE);
        Self {
            inner: Arc::new(BackgroundInner {
                next_id: AtomicU64::new(1),
                state: Mutex::new(RuntimeState {
                    in_tray: false,
                    game_running: false,
                    workloads: BTreeMap::new(),
                    actions: BTreeMap::new(),
                    last_plan: initial_plan,
                    observer: None,
                    gamepad_suspender: None,
                }),
                input_bridge_gate: ThreadGate::new(initial_plan.input_bridge_active),
                video_pump_gate: ThreadGate::new(initial_plan.video_pump_active),
                play_clock_gate: ThreadGate::new(initial_plan.play_clock_active),
            }),
        }
    }

    pub fn input_bridge_gate(&self) -> ThreadGate {
        self.inner.input_bridge_gate.clone()
    }

    pub fn video_pump_gate(&self) -> ThreadGate {
        self.inner.video_pump_gate.clone()
    }

    pub fn play_clock_gate(&self) -> ThreadGate {
        self.inner.play_clock_gate.clone()
    }

    pub fn set_gamepad_suspender(&self, suspender: GamepadSuspender) {
        let should_suspend = {
            let mut s = self.inner.state.lock().unwrap_or_else(|p| p.into_inner());
            let suspend = !s.last_plan.gamepad_active;
            s.gamepad_suspender = Some(suspender.clone());
            suspend
        };
        suspender(should_suspend);
    }

    pub fn set_observer(&self, observer: ChangeObserver) {
        let mut s = self.inner.state.lock().unwrap_or_else(|p| p.into_inner());
        s.observer = Some(observer);
    }

    pub fn is_in_tray(&self) -> bool {
        let s = self.inner.state.lock().unwrap_or_else(|p| p.into_inner());
        s.in_tray
    }

    pub fn plan(&self) -> ResourcePlan {
        let s = self.inner.state.lock().unwrap_or_else(|p| p.into_inner());
        s.last_plan
    }

    pub fn status(&self) -> BackgroundStatusDto {
        let s = self.inner.state.lock().unwrap_or_else(|p| p.into_inner());
        build_status_dto(&s)
    }

    pub fn set_in_tray(&self, in_tray: bool) {
        self.mutate(|s| {
            if s.in_tray == in_tray {
                return false;
            }
            s.in_tray = in_tray;
            true
        });
    }

    pub fn set_game_running(&self, game_running: bool) {
        self.mutate(|s| {
            if s.game_running == game_running {
                return false;
            }
            s.game_running = game_running;
            true
        });
    }

    /// Adquire um lease RAII para uma carga de trabalho em execucao. Ao ser dropado,
    /// libera automaticamente os recursos equivalentes.
    pub fn acquire(&self, spec: WorkloadSpec) -> WorkloadGuard {
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let entry = WorkloadEntry {
            id,
            kind: spec.kind,
            title: spec.title,
            caps: spec.caps,
            progress: spec.progress.map(|p| p.min(100)),
        };
        self.mutate(|s| {
            s.workloads.insert(id, entry);
            true
        });
        WorkloadGuard {
            runtime: self.clone(),
            id,
        }
    }

    /// Executa `fut` mantendo o lease RAII ativo apenas durante a sua execucao.
    pub async fn with_workload<F>(&self, spec: WorkloadSpec, fut: F) -> F::Output
    where
        F: Future,
    {
        let _guard = self.acquire(spec);
        fut.await
    }

    /// Registra ou atualiza uma acao contextual exibida no menu do System Tray.
    pub fn register_tray_action(
        &self,
        id: impl Into<String>,
        label: impl Into<String>,
        order: i32,
        enabled: bool,
        callback: TrayActionCallback,
    ) {
        let id = id.into();
        let label = label.into();
        self.mutate(|s| {
            let changed = match s.actions.get(&id) {
                None => true,
                Some(prev) => prev.label != label || prev.order != order || prev.enabled != enabled,
            };
            s.actions.insert(
                id.clone(),
                TrayActionRecord {
                    id,
                    label,
                    order,
                    enabled,
                    callback,
                },
            );
            changed
        });
    }

    pub fn set_tray_action_label(&self, id: &str, label: impl Into<String>) {
        let label = label.into();
        self.mutate(|s| {
            let Some(entry) = s.actions.get_mut(id) else {
                return false;
            };
            if entry.label == label {
                return false;
            }
            entry.label = label;
            true
        });
    }

    #[allow(dead_code)]
    pub fn remove_tray_action(&self, id: &str) {
        self.mutate(|s| s.actions.remove(id).is_some());
    }

    pub fn list_tray_actions(&self) -> Vec<TrayActionSnapshot> {
        let s = self.inner.state.lock().unwrap_or_else(|p| p.into_inner());
        let mut items: Vec<TrayActionSnapshot> = s
            .actions
            .values()
            .map(|a| TrayActionSnapshot {
                id: a.id.clone(),
                label: a.label.clone(),
                order: a.order,
                enabled: a.enabled,
            })
            .collect();
        items.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id)));
        items
    }

    pub fn invoke_tray_action(&self, id: &str, app: &AppHandle) -> bool {
        let cb = {
            let s = self.inner.state.lock().unwrap_or_else(|p| p.into_inner());
            s.actions
                .get(id)
                .filter(|a| a.enabled)
                .map(|a| a.callback.clone())
        };
        if let Some(callback) = cb {
            callback(app);
            true
        } else {
            false
        }
    }

    fn update_workload(&self, id: u64, f: impl FnOnce(&mut WorkloadEntry) -> bool) {
        self.mutate(|s| s.workloads.get_mut(&id).is_some_and(f));
    }

    fn release(&self, id: u64) {
        self.mutate(|s| s.workloads.remove(&id).is_some());
    }

    fn mutate(&self, f: impl FnOnce(&mut RuntimeState) -> bool) {
        let (changed, plan, dto, observer, suspender) = {
            let mut s = self.inner.state.lock().unwrap_or_else(|p| p.into_inner());
            let mutated = f(&mut s);
            let effective = s
                .workloads
                .values()
                .fold(ResourceCaps::NONE, |acc, w| acc.union(w.caps));
            let next_plan = compute_resource_plan(s.in_tray, s.game_running, effective);
            let plan_changed = next_plan != s.last_plan;
            s.last_plan = next_plan;
            let status_dto = build_status_dto(&s);
            (
                mutated || plan_changed,
                next_plan,
                status_dto,
                s.observer.clone(),
                s.gamepad_suspender.clone(),
            )
        };

        if !changed {
            return;
        }

        self.inner
            .input_bridge_gate
            .set_open(plan.input_bridge_active);
        self.inner.video_pump_gate.set_open(plan.video_pump_active);
        self.inner.play_clock_gate.set_open(plan.play_clock_active);
        if let Some(susp) = suspender {
            susp(!plan.gamepad_active);
        }
        if let Some(obs) = observer {
            obs(&dto);
        }
    }
}

fn build_status_dto(s: &RuntimeState) -> BackgroundStatusDto {
    let workloads = s
        .workloads
        .values()
        .map(|w| BackgroundWorkloadDto {
            id: w.id,
            kind: w.kind.clone(),
            title: w.title.clone(),
            capabilities: w.caps.names(),
            progress: w.progress,
        })
        .collect();
    BackgroundStatusDto {
        in_tray: s.in_tray,
        webview_suspended: s.last_plan.webview_suspended,
        active_capabilities: s.last_plan.effective_caps.names(),
        workloads,
    }
}

/// Lease RAII de uma carga de trabalho ativa. Ao sair de escopo, remove o registro
/// e recalcula imediatamente o orcamento de recursos do processo.
pub struct WorkloadGuard {
    runtime: BackgroundRuntime,
    id: u64,
}

impl WorkloadGuard {
    #[allow(dead_code)]
    pub fn set_title(&self, title: impl Into<String>) {
        let next = title.into();
        self.runtime.update_workload(self.id, |w| {
            if w.title == next {
                return false;
            }
            w.title = next;
            true
        });
    }

    #[allow(dead_code)]
    pub fn set_progress(&self, progress: Option<u8>) {
        let clamped = progress.map(|p| p.min(100));
        self.runtime.update_workload(self.id, |w| {
            if w.progress == clamped {
                return false;
            }
            w.progress = clamped;
            true
        });
    }
}

impl Drop for WorkloadGuard {
    fn drop(&mut self) {
        self.runtime.release(self.id);
    }
}

/// Emite o estado atualizado de segundo plano para a WebView (`"background-state"`)
/// e atualiza o icone/menu da bandeja quando visivel.
pub fn install_app_bridge(app: &AppHandle, runtime: &BackgroundRuntime) {
    let app_for_pad = app.clone();
    runtime.set_gamepad_suspender(Arc::new(move |suspend| {
        if let Some(state) = tauri::Manager::try_state::<crate::commands::AppState>(&app_for_pad) {
            state.session.set_gamepad_suspended(suspend);
        }
    }));

    let app_for_obs = app.clone();
    runtime.set_observer(Arc::new(move |dto| {
        let _ = app_for_obs.emit(BACKGROUND_EVENT, dto);
        crate::system::refresh_tray_if_visible(&app_for_obs, dto);
    }));
}

#[tauri::command]
pub fn background_status(state: tauri::State<'_, BackgroundRuntime>) -> BackgroundStatusDto {
    state.status()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn dormant_in_tray_parks_all_continuous_threads_when_no_workload_runs() {
        let rt = BackgroundRuntime::new();
        assert!(rt.input_bridge_gate().is_open());
        assert!(rt.video_pump_gate().is_open());
        assert!(rt.play_clock_gate().is_open());

        rt.set_in_tray(true);
        let plan = rt.plan();
        assert_eq!(plan.effective_caps, ResourceCaps::NONE);
        assert!(!plan.gamepad_active);
        assert!(!plan.input_bridge_active);
        assert!(!plan.video_pump_active);
        assert!(!plan.play_clock_active);
        assert!(plan.webview_suspended);
        assert!(!rt.input_bridge_gate().is_open());
        assert!(!rt.video_pump_gate().is_open());
        assert!(!rt.play_clock_gate().is_open());
    }

    #[test]
    fn proportional_scaling_keeps_gpu_and_gamepad_parked_during_sync_or_podcast_audio() {
        let rt = BackgroundRuntime::new();
        let pad_suspended = Arc::new(AtomicBool::new(false));
        let pad_flag = pad_suspended.clone();
        rt.set_gamepad_suspender(Arc::new(move |susp| {
            pad_flag.store(susp, Ordering::SeqCst);
        }));

        rt.set_in_tray(true);
        assert!(pad_suspended.load(Ordering::SeqCst));

        // 1. Passada de Cloud Save (apenas NETWORK_IO): GPU, video e controles continuam 100% parados.
        let sync_lease = rt.acquire(WorkloadSpec::new(
            "cloud_sync",
            "Sincronizando saves na nuvem",
            ResourceCaps::NETWORK_IO,
        ));
        assert_eq!(rt.plan().effective_caps, ResourceCaps::NETWORK_IO);
        assert!(!rt.video_pump_gate().is_open());
        assert!(!rt.input_bridge_gate().is_open());
        assert!(pad_suspended.load(Ordering::SeqCst));

        // 2. Futuro player de podcasts (AUDIO_OUTPUT): soma capacidades sem acordar GPU nem controle.
        let podcast_lease = rt.acquire(
            WorkloadSpec::new(
                "podcast_player",
                "Podcast Ep. 42",
                ResourceCaps::AUDIO_OUTPUT,
            )
            .with_progress(35),
        );
        let snap = rt.status();
        assert_eq!(snap.workloads.len(), 2);
        assert_eq!(
            snap.active_capabilities,
            vec!["network_io".to_owned(), "audio_output".to_owned()]
        );
        assert!(!rt.video_pump_gate().is_open());
        assert!(pad_suspended.load(Ordering::SeqCst));

        // 3. Fim do sync: resta apenas o podcast ativo; ao encerrar o podcast, volta ao repouso total.
        drop(sync_lease);
        assert_eq!(
            rt.status().active_capabilities,
            vec!["audio_output".to_owned()]
        );
        drop(podcast_lease);
        assert!(rt.status().workloads.is_empty());
        assert!(rt.status().active_capabilities.is_empty());

        // 4. Restaurar da bandeja reabre todos os portoes imediatamente.
        rt.set_in_tray(false);
        assert!(rt.video_pump_gate().is_open());
        assert!(rt.input_bridge_gate().is_open());
        assert!(!pad_suspended.load(Ordering::SeqCst));
    }

    #[test]
    fn thread_gate_parks_and_wakes_worker_cleanly() {
        let gate = ThreadGate::new(false);
        let woke = Arc::new(AtomicUsize::new(0));
        let gate_bg = gate.clone();
        let woke_bg = woke.clone();

        let handle = std::thread::spawn(move || {
            let did_park = gate_bg.wait_until_open();
            assert!(did_park);
            woke_bg.fetch_add(1, Ordering::SeqCst);
        });

        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(woke.load(Ordering::SeqCst), 0);

        gate.set_open(true);
        handle.join().expect("worker join");
        assert_eq!(woke.load(Ordering::SeqCst), 1);
        assert!(!gate.wait_until_open());
    }

    #[test]
    fn tray_actions_sort_by_order_and_can_be_updated_dynamically() {
        let rt = BackgroundRuntime::new();
        rt.register_tray_action(
            "podcast.toggle",
            "Pausar podcast",
            20,
            true,
            Arc::new(|_| {}),
        );
        rt.register_tray_action(
            "sync.run_now",
            "Sincronizar agora",
            10,
            true,
            Arc::new(|_| {}),
        );
        rt.set_tray_action_label("sync.run_now", "Sincronizar saves agora");

        let actions = rt.list_tray_actions();
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0].id, "sync.run_now");
        assert_eq!(actions[0].label, "Sincronizar saves agora");
        assert_eq!(actions[1].id, "podcast.toggle");
    }
}
