//! Testes do estado da voz com uma API falsa e um motor falso: sem rede e sem
//! audio.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use tokio::sync::Notify;
use voice_chat::{Cue, Devices, EngineEvent};

use super::api::{BoxFuture, VoiceApi};
use super::dto::{VoiceCallDto, VoiceJoinDto, VoiceStatusDto};
use super::{pump, VoiceLink, VoiceState};
use crate::realtime::PartnerSseFrame;

/// O estado larga o trabalho lento do quadro em segundo plano; os testes que
/// olham o resultado esperam por ele.
trait Settled {
    async fn on_frame_settled(&self, frame: &PartnerSseFrame);
}

impl Settled for VoiceState {
    async fn on_frame_settled(&self, frame: &PartnerSseFrame) {
        self.on_frame(frame).await;
        self.settle().await;
    }
}

// --- API falsa ---------------------------------------------------------------

type Active = Result<(Option<VoiceCallDto>, Option<VoiceJoinDto>), String>;

struct FakeApi {
    log: Mutex<Vec<String>>,
    start: Mutex<Result<(VoiceCallDto, VoiceJoinDto), String>>,
    accept: Mutex<Result<VoiceJoinDto, String>>,
    active: Mutex<Active>,
    active_gate: Mutex<Option<Arc<Notify>>>,
    hangup: Mutex<Result<(), String>>,
    hangup_gate: Mutex<Option<Arc<Notify>>>,
    hangup_started: Arc<Notify>,
}

impl FakeApi {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            log: Mutex::new(Vec::new()),
            start: Mutex::new(Ok((call("c1", "outgoing"), join()))),
            accept: Mutex::new(Ok(join())),
            active: Mutex::new(Ok((None, None))),
            active_gate: Mutex::new(None),
            hangup: Mutex::new(Ok(())),
            hangup_gate: Mutex::new(None),
            hangup_started: Arc::new(Notify::new()),
        })
    }

    fn calls(&self, name: &str) -> usize {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.as_str() == name || l.starts_with(&format!("{name}:")))
            .count()
    }

    fn record(&self, entry: String) {
        self.log.lock().unwrap().push(entry);
    }
}

impl VoiceApi for FakeApi {
    fn start<'a>(
        &'a self,
        callee: &'a str,
    ) -> BoxFuture<'a, Result<(VoiceCallDto, VoiceJoinDto), String>> {
        self.record(format!("start:{callee}"));
        let r = self.start.lock().unwrap().clone();
        Box::pin(async move { r })
    }
    fn accept<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<VoiceJoinDto, String>> {
        self.record(format!("accept:{id}"));
        let r = self.accept.lock().unwrap().clone();
        Box::pin(async move { r })
    }
    fn decline<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        self.record(format!("decline:{id}"));
        Box::pin(async { Ok(()) })
    }
    fn hangup<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        self.record(format!("hangup:{id}"));
        let r = self.hangup.lock().unwrap().clone();
        let gate = self.hangup_gate.lock().unwrap().clone();
        let started = Arc::clone(&self.hangup_started);
        Box::pin(async move {
            started.notify_one();
            if let Some(g) = gate {
                g.notified().await;
            }
            r
        })
    }
    fn active(&self) -> BoxFuture<'_, Active> {
        self.record("active".into());
        let r = self.active.lock().unwrap().clone();
        let gate = self.active_gate.lock().unwrap().clone();
        Box::pin(async move {
            if let Some(g) = gate {
                g.notified().await;
            }
            r
        })
    }
    fn can_call<'a>(&'a self, _other: &'a str) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async { Ok(true) })
    }
    fn prefs(&self) -> BoxFuture<'_, Result<bool, String>> {
        Box::pin(async { Ok(false) })
    }
    fn set_prefs(&self, on: bool) -> BoxFuture<'_, Result<bool, String>> {
        Box::pin(async move { Ok(on) })
    }
    fn report<'a>(
        &'a self,
        call_id: &'a str,
        _reason: &'a str,
        _description: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        self.record(format!("report:{call_id}"));
        Box::pin(async { Ok(()) })
    }
}

// --- Motor falso -------------------------------------------------------------

struct FakeLink {
    joins: AtomicUsize,
    leaves: AtomicUsize,
    stop_rings: AtomicUsize,
    cues: Mutex<Vec<Cue>>,
    mics: Mutex<Vec<bool>>,
    join_result: Mutex<Result<(), String>>,
    /// Quando existe, `join` espera por ele e avisa que comecou.
    join_gate: Mutex<Option<Arc<Notify>>>,
    join_started: Arc<Notify>,
    /// Quando existe, `leave` espera por ele e avisa que comecou.
    leave_gate: Mutex<Option<Arc<Notify>>>,
    leave_started: Arc<Notify>,
    events: UnboundedSender<EngineEvent>,
}

impl FakeLink {
    fn new(events: UnboundedSender<EngineEvent>) -> Arc<Self> {
        Arc::new(Self {
            joins: AtomicUsize::new(0),
            leaves: AtomicUsize::new(0),
            stop_rings: AtomicUsize::new(0),
            cues: Mutex::new(Vec::new()),
            mics: Mutex::new(Vec::new()),
            join_result: Mutex::new(Ok(())),
            join_gate: Mutex::new(None),
            join_started: Arc::new(Notify::new()),
            leave_gate: Mutex::new(None),
            leave_started: Arc::new(Notify::new()),
            events,
        })
    }

    fn cue_count(&self, cue: Cue) -> usize {
        self.cues
            .lock()
            .unwrap()
            .iter()
            .filter(|c| **c == cue)
            .count()
    }
}

impl VoiceLink for FakeLink {
    fn join(&self, _url: String, _token: String) -> BoxFuture<'_, Result<(), String>> {
        self.joins.fetch_add(1, Ordering::SeqCst);
        let gate = self.join_gate.lock().unwrap().clone();
        let started = Arc::clone(&self.join_started);
        let r = self.join_result.lock().unwrap().clone();
        let events = self.events.clone();
        Box::pin(async move {
            started.notify_one();
            if let Some(g) = gate {
                g.notified().await;
            }
            if r.is_ok() {
                let _ = events.send(EngineEvent::Connected);
            }
            r
        })
    }
    fn set_mic(&self, on: bool) {
        self.mics.lock().unwrap().push(on);
    }
    fn cue(&self, cue: Cue) {
        self.cues.lock().unwrap().push(cue);
    }
    fn stop_ring(&self) {
        self.stop_rings.fetch_add(1, Ordering::SeqCst);
    }
    fn leave(&self) -> BoxFuture<'_, ()> {
        self.leaves.fetch_add(1, Ordering::SeqCst);
        let gate = self.leave_gate.lock().unwrap().clone();
        let started = Arc::clone(&self.leave_started);
        Box::pin(async move {
            started.notify_one();
            if let Some(g) = gate {
                g.notified().await;
            }
        })
    }
}

// --- Montagem ----------------------------------------------------------------

struct Rig {
    state: Arc<VoiceState>,
    api: Arc<FakeApi>,
    link: Arc<FakeLink>,
    statuses: Arc<Mutex<Vec<VoiceStatusDto>>>,
    events: tokio::sync::mpsc::UnboundedReceiver<EngineEvent>,
}

fn rig() -> Rig {
    rig_in(None)
}

fn rig_in(data_dir: Option<std::path::PathBuf>) -> Rig {
    let api = FakeApi::new();
    let (tx, rx) = unbounded_channel();
    let link = FakeLink::new(tx);
    let statuses: Arc<Mutex<Vec<VoiceStatusDto>>> = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&statuses);
    let state = VoiceState::new(
        api.clone(),
        link.clone(),
        Arc::new(Mutex::new(Devices::default())),
        data_dir,
        Arc::new(move |s: &VoiceStatusDto| seen.lock().unwrap().push(s.clone())),
    );
    Rig {
        state,
        api,
        link,
        statuses,
        events: rx,
    }
}

impl Rig {
    /// Entrega ao estado o que o motor falso mandou, como a ponte faz.
    async fn drain_events(&mut self) {
        while let Ok(ev) = self.events.try_recv() {
            self.state.on_engine_event(ev).await;
        }
    }
}

fn person(id: &str) -> Value {
    json!({ "alva_id": id, "username": format!("user-{id}"), "avatar_url": "" })
}

fn call(id: &str, state: &str) -> VoiceCallDto {
    VoiceCallDto::from_json(&json!({
        "id": id,
        "caller": person("alva_a"),
        "callee": person("alva_b"),
        "state": state,
        "origin": "manual",
        "created_at": "2026-12-12T10:00:00Z",
    }))
    .unwrap()
}

fn join() -> VoiceJoinDto {
    VoiceJoinDto {
        url: "wss://lk.test".into(),
        token: "token-de-teste".into(),
        room: "call:c1".into(),
        can_publish: true,
    }
}

fn frame(kind: &str, data: Value) -> PartnerSseFrame {
    PartnerSseFrame {
        event_type: kind.into(),
        data,
    }
}

fn ringing(id: &str) -> PartnerSseFrame {
    frame(
        "voice_call_ringing",
        json!({
            "call_id": id,
            "caller": person("alva_a"),
            "created_at": "2026-12-12T10:00:00Z",
            "expires_at": "2026-12-12T10:00:30Z",
            "origin": "manual"
        }),
    )
}

fn answered(id: &str, origin: &str) -> PartnerSseFrame {
    frame(
        "voice_call_answered",
        json!({ "call_id": id, "origin": origin }),
    )
}

fn cancelled(id: &str, reason: &str) -> PartnerSseFrame {
    frame(
        "voice_call_cancelled",
        json!({ "call_id": id, "reason": reason }),
    )
}

fn ended(id: &str, reason: &str) -> PartnerSseFrame {
    frame(
        "voice_call_ended",
        json!({ "call_id": id, "reason": reason, "duration_s": 12 }),
    )
}

/// Chamada ativa pronta no servidor falso.
fn server_has_active(r: &Rig, id: &str) {
    *r.api.active.lock().unwrap() = Ok((Some(call(id, "active")), Some(join())));
}

/// Leva o estado a `active` pelo caminho de quem atende.
async fn be_in_a_call(r: &mut Rig) {
    r.state.on_frame_settled(&ringing("c1")).await;
    r.state.accept().await.unwrap();
    r.drain_events().await;
    assert_eq!(r.state.status().phase, "active");
}

// --- Testes ------------------------------------------------------------------

#[tokio::test]
async fn ringing_frame_makes_the_status_incoming_and_plays_the_ring() {
    let r = rig();
    r.state.on_frame_settled(&ringing("c1")).await;
    let s = r.state.status();
    assert_eq!(s.phase, "incoming");
    let c = s.call.unwrap();
    assert_eq!(c.id, "c1");
    assert_eq!(c.caller.alva_id, "alva_a");
    assert_eq!(r.link.cue_count(Cue::Ringing), 1);
    assert_eq!(
        r.link.joins.load(Ordering::SeqCst),
        0,
        "toque nao abre sala"
    );
}

#[tokio::test]
async fn answered_elsewhere_stops_the_ring_here() {
    let r = rig();
    r.state.on_frame_settled(&ringing("c1")).await;
    r.state
        .on_frame_settled(&cancelled("c1", "answered_elsewhere"))
        .await;
    assert_eq!(r.state.status().phase, "idle");
    assert!(r.link.stop_rings.load(Ordering::SeqCst) >= 1);
    // Outro toque, outra ligacao: continua funcionando.
    r.state.on_frame_settled(&ringing("c2")).await;
    assert_eq!(r.state.status().phase, "incoming");
}

#[tokio::test]
async fn answered_elsewhere_for_the_call_this_app_answered_is_ignored() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    // O servidor manda o fim do toque tambem ao aparelho que atendeu.
    r.state.on_frame_settled(&answered("c1", "manual")).await;
    r.state
        .on_frame_settled(&cancelled("c1", "answered_elsewhere"))
        .await;
    assert_eq!(r.state.status().phase, "active");
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 0);
    assert_eq!(r.link.joins.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn the_interface_hears_each_change_once() {
    let r = rig();
    r.state.on_frame_settled(&ringing("c1")).await;
    r.state.on_frame_settled(&ringing("c1")).await;
    r.state.on_frame_settled(&cancelled("c1", "timeout")).await;
    let phases: Vec<String> = r
        .statuses
        .lock()
        .unwrap()
        .iter()
        .map(|s| s.phase.clone())
        .collect();
    assert_eq!(phases, vec!["incoming", "idle"]);
}

#[tokio::test]
async fn accepting_joins_once_and_plays_voice_joined() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    assert_eq!(r.api.calls("accept"), 1);
    assert_eq!(r.link.joins.load(Ordering::SeqCst), 1);
    assert_eq!(r.link.cue_count(Cue::VoiceJoined), 1);
    assert!(r.state.status().mic_on);
    assert!(r.link.stop_rings.load(Ordering::SeqCst) >= 1);
}

#[tokio::test]
async fn a_repeated_answered_frame_does_not_open_a_second_connection() {
    let mut r = rig();
    // Quem liga: o toque sai, o outro lado atende, o app busca a entrada.
    r.state.start("alva_b").await.unwrap();
    assert_eq!(r.state.status().phase, "outgoing");
    server_has_active(&r, "c1");
    r.state.on_frame_settled(&answered("c1", "manual")).await;
    r.state.on_frame_settled(&answered("c1", "manual")).await;
    r.drain_events().await;
    assert_eq!(r.link.joins.load(Ordering::SeqCst), 1);
    assert_eq!(r.api.calls("active"), 1);
    assert_eq!(r.state.status().phase, "active");
}

#[tokio::test]
async fn a_repeated_answered_frame_during_the_connect_is_ignored() {
    let r = rig();
    r.state.start("alva_b").await.unwrap();
    server_has_active(&r, "c1");
    let gate = Arc::new(Notify::new());
    *r.link.join_gate.lock().unwrap() = Some(Arc::clone(&gate));
    r.state.on_frame(&answered("c1", "manual")).await;
    r.link.join_started.notified().await;
    r.state.on_frame(&answered("c1", "manual")).await;
    gate.notify_one();
    r.state.settle().await;
    assert_eq!(r.link.joins.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn auto_netplay_answered_fetches_active_joins_and_plays_voice_joined() {
    let mut r = rig();
    server_has_active(&r, "auto1");
    r.state
        .on_frame_settled(&answered("auto1", "netplay_auto"))
        .await;
    r.drain_events().await;
    assert_eq!(r.api.calls("active"), 1);
    assert_eq!(r.link.joins.load(Ordering::SeqCst), 1);
    assert_eq!(r.link.cue_count(Cue::VoiceJoined), 1);
    let s = r.state.status();
    assert_eq!(s.phase, "active");
    assert_eq!(s.call.unwrap().id, "auto1");
}

#[tokio::test]
async fn a_manual_answer_this_app_knows_nothing_about_is_ignored() {
    let r = rig();
    r.state.on_frame_settled(&answered("other", "manual")).await;
    assert_eq!(r.api.calls("active"), 0);
    assert_eq!(r.state.status().phase, "idle");
}

#[tokio::test]
async fn ended_frame_leaves_and_keeps_the_reason() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    r.state.on_frame_settled(&ended("c1", "muted")).await;
    let s = r.state.status();
    assert_eq!(s.phase, "ended");
    assert_eq!(s.ended_reason.as_deref(), Some("muted"));
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 1);
    assert_eq!(r.api.calls("hangup"), 0, "o servidor ja encerrou");
    assert!(!s.mic_on);
}

#[tokio::test]
async fn the_other_party_reason_is_kept_as_the_frame_says() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    // Quem nao e o assunto de uma moderacao recebe `hangup`: o app so repassa.
    r.state.on_frame_settled(&ended("c1", "hangup")).await;
    assert_eq!(r.state.status().ended_reason.as_deref(), Some("hangup"));
}

#[tokio::test]
async fn a_second_call_while_in_one_is_refused_locally() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    let before = r.api.calls("start");
    assert_eq!(r.state.start("alva_c").await.unwrap_err(), "busy");
    assert_eq!(r.api.calls("start"), before, "a API nao foi chamada");
    // Ligacao automatica de outra sala tambem nao abre uma segunda conexao.
    server_has_active(&r, "auto9");
    r.state
        .on_frame_settled(&answered("auto9", "netplay_auto"))
        .await;
    assert_eq!(r.link.joins.load(Ordering::SeqCst), 1);
    assert_eq!(r.api.calls("active"), 0);
    // Um toque em cima de uma ligacao nao mexe no estado.
    r.state.on_frame_settled(&ringing("c7")).await;
    assert_eq!(r.state.status().phase, "active");
    assert_eq!(r.state.status().call.unwrap().id, "c1");
}

#[tokio::test]
async fn disabled_api_hides_voice() {
    let r = rig();
    *r.api.active.lock().unwrap() = Err("voice_disabled".into());
    let s = r.state.probe().await;
    assert_eq!(s.phase, "disabled");
    assert_eq!(r.state.start("alva_b").await.unwrap_err(), "voice_disabled");
    assert_eq!(r.api.calls("start"), 0);
}

#[tokio::test]
async fn start_without_the_voice_scope_reports_needs_scope() {
    let r = rig();
    *r.api.start.lock().unwrap() = Err("needs_consent".into());
    assert_eq!(r.state.start("alva_b").await.unwrap_err(), "needs_consent");
    let s = r.state.status();
    assert!(s.needs_scope);
    assert_eq!(s.phase, "idle");
    // Com o escopo concedido a proxima tentativa limpa o aviso.
    *r.api.start.lock().unwrap() = Ok((call("c1", "ringing"), join()));
    r.state.start("alva_b").await.unwrap();
    assert!(!r.state.status().needs_scope);
}

#[tokio::test]
async fn accepting_without_the_voice_scope_keeps_the_ring_and_asks_for_it() {
    let r = rig();
    *r.api.accept.lock().unwrap() = Err("needs_consent".into());
    r.state.on_frame_settled(&ringing("c1")).await;
    assert_eq!(r.state.accept().await.unwrap_err(), "needs_consent");
    let s = r.state.status();
    assert!(s.needs_scope);
    assert_eq!(s.phase, "incoming");
    assert_eq!(r.link.joins.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn accepting_a_call_that_ended_meanwhile_reports_it_without_a_connection() {
    let r = rig();
    *r.api.accept.lock().unwrap() = Err("not_ringing".into());
    r.state.on_frame_settled(&ringing("c1")).await;
    assert_eq!(r.state.accept().await.unwrap_err(), "not_ringing");
    let s = r.state.status();
    assert_eq!(s.phase, "ended");
    assert_eq!(s.error.as_deref(), Some("not_ringing"));
    assert_eq!(r.link.joins.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn declining_stops_the_ring_and_tells_the_server() {
    let r = rig();
    r.state.on_frame_settled(&ringing("c1")).await;
    r.state.decline().await.unwrap();
    assert_eq!(r.state.status().phase, "idle");
    assert_eq!(r.api.calls("decline"), 1);
    assert!(r.link.stop_rings.load(Ordering::SeqCst) >= 1);
}

#[tokio::test]
async fn duplicate_identity_leaves_without_hangup_and_shows_moved_elsewhere() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    r.state
        .on_engine_event(EngineEvent::Disconnected {
            reason: "DUPLICATE_IDENTITY".into(),
        })
        .await;
    let s = r.state.status();
    assert_eq!(s.phase, "ended");
    assert_eq!(s.ended_reason.as_deref(), Some("moved_elsewhere"));
    assert_eq!(s.error, None);
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 1);
    assert_eq!(
        r.api.calls("hangup"),
        0,
        "a ligacao segue no outro aparelho"
    );
    assert!(!s.mic_on);
}

#[tokio::test]
async fn an_engine_disconnect_calls_leave() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    r.state
        .on_engine_event(EngineEvent::Disconnected {
            reason: "SERVER_SHUTDOWN".into(),
        })
        .await;
    let s = r.state.status();
    assert_eq!(s.phase, "ended");
    assert_eq!(s.error.as_deref(), Some("connection_lost"));
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 1, "o microfone fecha");
    assert_eq!(r.api.calls("hangup"), 1);
}

#[tokio::test]
async fn a_room_closed_by_the_server_waits_for_the_ended_frame_to_say_why() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    r.state
        .on_engine_event(EngineEvent::Disconnected {
            reason: "ROOM_DELETED".into(),
        })
        .await;
    let s = r.state.status();
    assert_eq!(s.phase, "ended");
    assert_eq!(s.ended_reason.as_deref(), Some("room_closed"));
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 1);
    assert_eq!(r.api.calls("hangup"), 0);
    r.state.on_frame_settled(&ended("c1", "empty")).await;
    assert_eq!(r.state.status().ended_reason.as_deref(), Some("empty"));
    assert_eq!(
        r.link.leaves.load(Ordering::SeqCst),
        1,
        "nao sai duas vezes"
    );
}

#[tokio::test]
async fn our_own_leave_does_not_trigger_a_second_leave() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    r.state.hangup().await.unwrap();
    // `leave` do motor anuncia CLIENT_INITIATED.
    r.state
        .on_engine_event(EngineEvent::Disconnected {
            reason: "CLIENT_INITIATED".into(),
        })
        .await;
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 1);
    assert_eq!(r.api.calls("hangup"), 1);
    assert_eq!(r.state.status().ended_reason.as_deref(), Some("hangup"));
}

#[tokio::test]
async fn a_repeated_connected_plays_voice_joined_once() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    r.state.on_engine_event(EngineEvent::Reconnecting).await;
    // O mudo sobrevive a reconexao: `Connected` repetido nao liga o microfone.
    r.state.set_mic(false).unwrap();
    r.state.on_engine_event(EngineEvent::Connected).await;
    r.state.on_engine_event(EngineEvent::Connected).await;
    assert_eq!(r.link.cue_count(Cue::VoiceJoined), 1);
    assert_eq!(r.state.status().phase, "active");
    assert!(!r.state.status().mic_on);
}

#[tokio::test]
async fn a_hangup_during_connecting_lets_the_connect_finish_then_leaves() {
    let mut r = rig();
    r.state.on_frame_settled(&ringing("c1")).await;
    let gate = Arc::new(Notify::new());
    *r.link.join_gate.lock().unwrap() = Some(Arc::clone(&gate));
    let accept = {
        let s = Arc::clone(&r.state);
        tokio::spawn(async move { s.accept().await })
    };
    r.link.join_started.notified().await;
    // O fim chega com a conexao ainda no meio.
    r.state.on_frame_settled(&ended("c1", "hangup")).await;
    assert_eq!(
        r.link.leaves.load(Ordering::SeqCst),
        0,
        "nao larga a conexao no meio"
    );
    gate.notify_one();
    accept.await.unwrap().unwrap();
    r.drain_events().await;
    assert_eq!(r.link.joins.load(Ordering::SeqCst), 1);
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 1);
    let s = r.state.status();
    assert_eq!(s.phase, "ended");
    assert_eq!(s.ended_reason.as_deref(), Some("hangup"));
    assert_eq!(r.link.cue_count(Cue::VoiceJoined), 0);
}

#[tokio::test]
async fn our_hangup_during_connecting_lets_the_connect_finish_then_leaves() {
    let r = rig();
    r.state.on_frame_settled(&ringing("c1")).await;
    let gate = Arc::new(Notify::new());
    *r.link.join_gate.lock().unwrap() = Some(Arc::clone(&gate));
    let accept = {
        let s = Arc::clone(&r.state);
        tokio::spawn(async move { s.accept().await })
    };
    r.link.join_started.notified().await;
    r.state.hangup().await.unwrap();
    assert_eq!(r.api.calls("hangup"), 1);
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 0);
    gate.notify_one();
    accept.await.unwrap().unwrap();
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 1);
    assert_eq!(r.state.status().phase, "ended");
}

#[tokio::test]
async fn a_failed_connect_ends_the_call_and_hangs_up() {
    let r = rig();
    *r.link.join_result.lock().unwrap() = Err("connect_failed".into());
    r.state.on_frame_settled(&ringing("c1")).await;
    let _ = r.state.accept().await;
    let s = r.state.status();
    assert_eq!(s.phase, "ended");
    assert_eq!(s.error.as_deref(), Some("connect_failed"));
    assert_eq!(r.api.calls("hangup"), 1);
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 0);
    // E a pessoa pode ligar de novo.
    assert!(r.state.start("alva_b").await.is_ok());
}

#[tokio::test]
async fn the_mic_toggles_with_a_cue_only_inside_a_call() {
    let mut r = rig();
    assert_eq!(r.state.set_mic(false).unwrap_err(), "not_in_call");
    be_in_a_call(&mut r).await;
    assert!(!r.state.set_mic(false).unwrap().mic_on);
    assert!(r.state.set_mic(true).unwrap().mic_on);
    assert_eq!(*r.link.mics.lock().unwrap(), vec![false, true]);
    assert_eq!(r.link.cue_count(Cue::MicOff), 1);
    assert_eq!(r.link.cue_count(Cue::MicOn), 1);
}

#[tokio::test]
async fn hotkey_toggles_the_mic_and_plays_the_matching_cue() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    assert!(r.state.status().mic_on);
    r.state.toggle_mic_from_hotkey();
    assert!(!r.state.status().mic_on);
    assert_eq!(r.link.cue_count(Cue::MicOff), 1);
    assert_eq!(r.link.cue_count(Cue::MicOn), 0);
    r.state.toggle_mic_from_hotkey();
    assert!(r.state.status().mic_on);
    assert_eq!(r.link.cue_count(Cue::MicOn), 1);
    assert_eq!(*r.link.mics.lock().unwrap(), vec![false, true]);
}

#[tokio::test]
async fn hotkey_without_a_call_does_nothing() {
    let r = rig();
    let before = r.state.status();
    r.state.toggle_mic_from_hotkey();
    assert_eq!(r.state.status(), before);
    assert!(r.link.cues.lock().unwrap().is_empty());
    assert!(r.link.mics.lock().unwrap().is_empty());

    // ligacao tocando (ainda nao ativa): tambem nada
    let mut r = rig();
    r.state.on_frame_settled(&ringing("c1")).await;
    assert_eq!(r.state.status().phase, "incoming");
    let cues_before = r.link.cues.lock().unwrap().len();
    r.state.toggle_mic_from_hotkey();
    assert_eq!(r.link.cues.lock().unwrap().len(), cues_before);
    assert!(r.link.mics.lock().unwrap().is_empty());
    r.drain_events().await;
}

#[tokio::test]
async fn speakers_show_up_only_while_active() {
    let mut r = rig();
    r.state
        .on_engine_event(EngineEvent::Speakers(vec!["alva_a".into()]))
        .await;
    assert!(r.state.status().speaking.is_empty());
    be_in_a_call(&mut r).await;
    r.state
        .on_engine_event(EngineEvent::Speakers(vec!["alva_a".into()]))
        .await;
    assert_eq!(r.state.status().speaking, vec!["alva_a".to_owned()]);
}

#[tokio::test]
async fn engine_events_flow_from_the_link_into_the_state() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    // A ponte real: o que o motor manda pelo canal chega ao estado.
    let (tx, rx) = unbounded_channel();
    let task = tokio::spawn(pump(Arc::clone(&r.state), rx));
    tx.send(EngineEvent::Disconnected {
        reason: "DUPLICATE_IDENTITY".into(),
    })
    .unwrap();
    drop(tx);
    task.await.unwrap();
    assert_eq!(
        r.state.status().ended_reason.as_deref(),
        Some("moved_elsewhere")
    );
}

#[tokio::test]
async fn the_ring_repeats_and_gives_up() {
    let r = rig();
    r.state
        .set_ring_timing(Duration::from_millis(10), Duration::from_millis(55));
    r.state.on_frame_settled(&ringing("c1")).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let rings = r.link.cue_count(Cue::Ringing);
    assert!(rings >= 3, "o toque repete em laco, tocou {rings}");
    assert!(rings <= 8, "o toque para, tocou {rings}");
    assert_eq!(r.state.status().phase, "idle");
    let after = r.link.cue_count(Cue::Ringing);
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(r.link.cue_count(Cue::Ringing), after);
}

#[tokio::test]
async fn an_answered_ring_stops_looping() {
    let mut r = rig();
    r.state
        .set_ring_timing(Duration::from_millis(10), Duration::from_secs(5));
    r.state.on_frame_settled(&ringing("c1")).await;
    r.state.accept().await.unwrap();
    r.drain_events().await;
    let after = r.link.cue_count(Cue::Ringing);
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(r.link.cue_count(Cue::Ringing), after);
}

#[tokio::test]
async fn probe_picks_up_a_call_that_is_ringing() {
    let r = rig();
    let mut ringing_call = call("c1", "ringing");
    ringing_call.callee = None;
    *r.api.active.lock().unwrap() = Ok((Some(ringing_call), None));
    let s = r.state.probe().await;
    assert_eq!(s.phase, "incoming");
    assert_eq!(r.link.cue_count(Cue::Ringing), 1);
}

#[tokio::test]
async fn a_report_names_the_last_call() {
    let mut r = rig();
    assert_eq!(
        r.state.report("harassment", "x").await.unwrap_err(),
        "not_found"
    );
    be_in_a_call(&mut r).await;
    r.state.on_frame_settled(&ended("c1", "hangup")).await;
    r.state.report("harassment", "x").await.unwrap();
    assert_eq!(r.api.calls("report"), 1);
    assert!(r.api.log.lock().unwrap().contains(&"report:c1".to_owned()));
}

#[test]
fn devices_are_saved_in_voice_json_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let r = rig_in(Some(dir.path().to_path_buf()));
    r.state
        .set_devices(Some("Microfone X".into()), None)
        .unwrap();
    let raw = std::fs::read_to_string(dir.path().join("voice.json")).unwrap();
    assert!(raw.contains("Microfone X"));
    let back = super::read_devices(dir.path());
    assert_eq!(back.input.as_deref(), Some("Microfone X"));
    assert_eq!(back.output, None);
    assert_eq!(
        super::read_devices(&dir.path().join("nada")),
        Devices::default()
    );
}

// --- Rodada de correcao 1 -----------------------------------------------------

#[tokio::test]
async fn on_frame_returns_promptly_while_the_connect_is_slow() {
    let r = rig();
    r.state.start("alva_b").await.unwrap();
    server_has_active(&r, "c1");
    let gate = Arc::new(Notify::new());
    *r.link.join_gate.lock().unwrap() = Some(Arc::clone(&gate));
    tokio::time::timeout(
        Duration::from_secs(2),
        r.state.on_frame(&answered("c1", "manual")),
    )
    .await
    .expect("o quadro do SSE nao pode esperar o connect");
    r.link.join_started.notified().await;
    assert_eq!(r.state.status().phase, "connecting");
    gate.notify_one();
    r.state.settle().await;
    assert_eq!(r.link.joins.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn on_frame_returns_promptly_while_the_leave_is_slow() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    let gate = Arc::new(Notify::new());
    *r.link.leave_gate.lock().unwrap() = Some(Arc::clone(&gate));
    tokio::time::timeout(
        Duration::from_secs(2),
        r.state.on_frame(&ended("c1", "hangup")),
    )
    .await
    .expect("o quadro do SSE nao pode esperar o leave");
    r.link.leave_started.notified().await;
    let s = r.state.status();
    assert_eq!(s.phase, "ended");
    assert_eq!(s.ended_reason.as_deref(), Some("hangup"));
    gate.notify_one();
    r.state.settle().await;
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_start_or_accept_during_a_slow_leave_is_refused_then_allowed() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    let gate = Arc::new(Notify::new());
    *r.link.leave_gate.lock().unwrap() = Some(Arc::clone(&gate));
    r.state.on_frame(&ended("c1", "hangup")).await;
    r.link.leave_started.notified().await;
    // Outro toque chega enquanto o leave anterior roda.
    r.state.on_frame(&ringing("c2")).await;
    assert_eq!(r.state.status().phase, "incoming");
    assert_eq!(r.state.accept().await.unwrap_err(), "busy");
    r.state.decline().await.unwrap();
    assert_eq!(r.state.start("alva_b").await.unwrap_err(), "busy");
    gate.notify_one();
    r.state.settle().await;
    r.state.start("alva_b").await.unwrap();
    assert_eq!(r.state.status().phase, "outgoing");
}

#[tokio::test]
async fn an_accept_after_a_slow_leave_is_allowed() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    let gate = Arc::new(Notify::new());
    *r.link.leave_gate.lock().unwrap() = Some(Arc::clone(&gate));
    r.state.on_frame(&ended("c1", "hangup")).await;
    r.link.leave_started.notified().await;
    r.state.on_frame(&ringing("c2")).await;
    assert_eq!(r.state.accept().await.unwrap_err(), "busy");
    assert_eq!(r.state.status().phase, "incoming");
    gate.notify_one();
    r.state.settle().await;
    r.state.accept().await.unwrap();
    r.drain_events().await;
    assert_eq!(r.state.status().phase, "active");
}

#[tokio::test]
async fn voice_joined_never_opens_a_ringer() {
    let (tx, _rx) = unbounded_channel();
    let link = super::RealLink::new(Arc::new(Mutex::new(Devices::default())), tx);
    link.cue(Cue::VoiceJoined);
    link.cue(Cue::MicOn);
    let slot = link.ring.lock().unwrap();
    assert!(slot.ringer.is_none());
    assert!(!slot.opening, "so o toque abre a saida");
}

#[tokio::test]
async fn no_voice_joined_when_an_end_is_pending() {
    let mut r = rig();
    r.state.on_frame(&ringing("c1")).await;
    let gate = Arc::new(Notify::new());
    *r.link.join_gate.lock().unwrap() = Some(Arc::clone(&gate));
    let accept = {
        let s = Arc::clone(&r.state);
        tokio::spawn(async move { s.accept().await })
    };
    r.link.join_started.notified().await;
    r.state.on_frame(&ended("c1", "hangup")).await;
    // O motor ja avisou `Connected` com o fim pedido.
    r.state.on_engine_event(EngineEvent::Connected).await;
    gate.notify_one();
    accept.await.unwrap().unwrap();
    r.drain_events().await;
    r.state.settle().await;
    assert_eq!(r.link.cue_count(Cue::VoiceJoined), 0);
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_logout_during_an_active_call_hangs_up_and_leaves() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    r.state.on_account_ended().await;
    assert_eq!(r.api.calls("hangup"), 1);
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 1);
    let s = r.state.status();
    assert_eq!(s.phase, "ended");
    assert!(!s.mic_on);
}

#[tokio::test]
async fn an_ended_session_leaves_the_room_and_stops_a_ring() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    r.state.on_account_ended().await;
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 1);
    // Sem ligacao, nao ha nada a fazer.
    r.state.on_account_ended().await;
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 1);
    // Um toque e recusado.
    r.state.on_frame(&ringing("c9")).await;
    r.state.on_account_ended().await;
    assert_eq!(r.state.status().phase, "idle");
    assert_eq!(r.api.calls("decline"), 1);
}

#[tokio::test]
async fn a_logout_during_the_connect_leaves_after_it_finishes() {
    let mut r = rig();
    r.state.on_frame(&ringing("c1")).await;
    let gate = Arc::new(Notify::new());
    *r.link.join_gate.lock().unwrap() = Some(Arc::clone(&gate));
    let accept = {
        let s = Arc::clone(&r.state);
        tokio::spawn(async move { s.accept().await })
    };
    r.link.join_started.notified().await;
    r.state.on_account_ended().await;
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 0);
    gate.notify_one();
    accept.await.unwrap().unwrap();
    r.drain_events().await;
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 1);
    assert_eq!(r.state.status().phase, "ended");
}

#[tokio::test]
async fn a_netplay_auto_answered_frame_twice_joins_once() {
    let mut r = rig();
    server_has_active(&r, "auto1");
    r.state
        .on_frame_settled(&answered("auto1", "netplay_auto"))
        .await;
    r.state
        .on_frame_settled(&answered("auto1", "netplay_auto"))
        .await;
    r.drain_events().await;
    assert_eq!(r.link.joins.load(Ordering::SeqCst), 1);
    assert_eq!(r.state.status().phase, "active");
}

// --- Rodada de correcao 2 -----------------------------------------------------

/// Reclama a vaga de uma ligacao automatica com o `active()` ainda lento.
async fn claim_auto_with_slow_active(r: &Rig) -> Arc<Notify> {
    server_has_active(r, "auto1");
    let gate = Arc::new(Notify::new());
    *r.api.active_gate.lock().unwrap() = Some(Arc::clone(&gate));
    r.state.on_frame(&answered("auto1", "netplay_auto")).await;
    assert_eq!(r.state.status().phase, "connecting");
    gate
}

#[tokio::test]
async fn an_ended_frame_during_the_auto_claim_prevents_the_join() {
    let r = rig();
    let gate = claim_auto_with_slow_active(&r).await;
    r.state.on_frame(&ended("auto1", "muted")).await;
    gate.notify_one();
    r.state.settle().await;
    assert_eq!(r.link.joins.load(Ordering::SeqCst), 0);
    let s = r.state.status();
    assert_eq!(s.phase, "ended");
    assert_eq!(s.ended_reason.as_deref(), Some("muted"));
}

#[tokio::test]
async fn a_hangup_during_the_auto_claim_prevents_the_join_and_tells_the_server() {
    let r = rig();
    let gate = claim_auto_with_slow_active(&r).await;
    r.state.hangup().await.unwrap();
    gate.notify_one();
    r.state.settle().await;
    assert_eq!(r.link.joins.load(Ordering::SeqCst), 0);
    assert!(r
        .api
        .log
        .lock()
        .unwrap()
        .contains(&"hangup:auto1".to_owned()));
    assert_eq!(r.state.status().phase, "ended");
}

#[tokio::test]
async fn a_logout_during_the_auto_claim_prevents_the_join() {
    let r = rig();
    let gate = claim_auto_with_slow_active(&r).await;
    r.state.on_account_ended().await;
    gate.notify_one();
    r.state.settle().await;
    assert_eq!(r.link.joins.load(Ordering::SeqCst), 0);
    assert_eq!(r.api.calls("hangup"), 1);
    assert_eq!(r.state.status().phase, "ended");
}

#[tokio::test]
async fn a_new_ring_during_the_logout_hangup_is_not_finished() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    let gate = Arc::new(Notify::new());
    *r.api.hangup_gate.lock().unwrap() = Some(Arc::clone(&gate));
    let logout = {
        let s = Arc::clone(&r.state);
        tokio::spawn(async move { s.on_account_ended().await })
    };
    r.api.hangup_started.notified().await;
    r.state.on_frame(&ringing("c2")).await;
    gate.notify_one();
    logout.await.unwrap();
    r.state.settle().await;
    let s = r.state.status();
    assert_eq!(s.phase, "incoming");
    assert_eq!(s.call.unwrap().id, "c2");
}

#[tokio::test]
async fn an_auto_answered_frame_during_a_slow_leave_is_held_and_joined_once() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    let gate = Arc::new(Notify::new());
    *r.link.leave_gate.lock().unwrap() = Some(Arc::clone(&gate));
    r.state.on_frame(&ended("c1", "hangup")).await;
    r.link.leave_started.notified().await;
    server_has_active(&r, "auto1");
    r.state.on_frame(&answered("auto1", "netplay_auto")).await;
    assert_eq!(r.link.joins.load(Ordering::SeqCst), 1, "espera o leave");
    gate.notify_one();
    r.state.settle().await;
    r.drain_events().await;
    assert_eq!(r.link.joins.load(Ordering::SeqCst), 2);
    assert_eq!(r.state.status().phase, "active");
    assert_eq!(r.state.status().call.unwrap().id, "auto1");
}

#[tokio::test]
async fn an_ended_frame_with_the_room_linked_but_not_yet_active_leaves() {
    let mut r = rig();
    be_in_a_call(&mut r).await;
    // O vao entre `linked = true` e `mark_connected` nao se abre com os
    // falsos (nao ha `await` nele): forca-se o estado.
    r.state.lock().phase = super::Phase::Connecting;
    r.state.on_frame_settled(&ended("c1", "hangup")).await;
    assert_eq!(r.link.leaves.load(Ordering::SeqCst), 1);
    assert_eq!(r.state.status().phase, "ended");
}
