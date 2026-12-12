//! Voz 1x1 com Gamers do Alvanista, dentro do ReEmu.
//!
//! - `api`: o cliente das rotas de parceiro (`/api/partner/v1/voice/*`).
//! - `dto`: o que a interface ve (`voice-status`) e os conversores dos payloads.
//! - Este modulo: a maquina de estados da ligacao, movida pelos quadros
//!   `voice_call_*` do SSE de parceiro e pelos eventos do motor
//!   (`voice_chat::VoiceSession`), e os comandos Tauri.
//!
//! Regras que o estado garante:
//! - Uma conexao de voz por vez (D385): o gancho do som do jogo e global no
//!   processo. Iniciar, atender ou entrar sozinho com outra ligacao viva e
//!   recusado aqui, sem chamar a API.
//! - Uma conexao em andamento nunca e largada no meio: um fim que chega
//!   durante o `join` espera ele terminar e so entao sai (`leave`).
//! - Quando a sala cai por conta do servidor o microfone continua aberto ate
//!   `leave`: qualquer `Disconnected` do motor chama `leave`.
//! - A voz vive no processo pai e sobrevive a troca de jogo e ao respawn do
//!   `reemu-core-host` (D382); nada aqui depende da partida.
//!
//! Nenhuma linha de log carrega token, URL, nome de dispositivo ou corpo de
//! resposta.

pub mod api;
pub mod dto;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use voice_chat::{Cue, Devices, EngineEvent, Ringer, VoiceError, VoiceSession};

use self::api::{AlvanistaVoice, BoxFuture, NoAccountVoice, VoiceApi};
use self::dto::{VoiceCallDto, VoiceDevicesDto, VoiceJoinDto, VoiceStatusDto};
use crate::realtime::PartnerSseFrame;

pub const STATUS_EVENT: &str = "voice-status";

const DEVICES_FILE: &str = "voice.json";
/// O toque repete a cada 2 s e para em 30 s (o que o servidor deixa tocar).
const RING_CYCLE: Duration = Duration::from_secs(2);
const RING_MAX: Duration = Duration::from_secs(30);

/// Motivo mostrado quando a mesma conta entrou na ligacao em outro aparelho:
/// a ligacao segue la, este aparelho so sai.
pub const MOVED_ELSEWHERE: &str = "moved_elsewhere";
/// A sala caiu antes de o servidor dizer por que; o quadro de fim, que costuma
/// vir depois, troca este motivo pelo verdadeiro.
pub const ROOM_CLOSED: &str = "room_closed";

// --- O motor atras de uma trait (para os testes) ----------------------------

pub trait VoiceLink: Send + Sync {
    /// Entra na sala (abre microfone e saida). Volta quando a conexao termina.
    fn join(&self, url: String, token: String) -> BoxFuture<'_, Result<(), String>>;
    fn set_mic(&self, on: bool);
    /// Um som curto. Sem sala (o toque, antes de atender) sai por uma saida
    /// aberta so para isso.
    fn cue(&self, cue: Cue);
    /// Fecha a saida do toque, se ela estiver aberta.
    fn stop_ring(&self);
    /// Sai da sala e solta microfone, saida e o gancho do jogo.
    fn leave(&self) -> BoxFuture<'_, ()>;
}

/// O motor de verdade: uma `VoiceSession` por vez, e os eventos dela seguem
/// por `events` para a ponte (`pump`) que os entrega ao estado.
pub struct RealLink {
    devices: Arc<Mutex<Devices>>,
    events: UnboundedSender<EngineEvent>,
    session: Mutex<Option<VoiceSession>>,
    ring: Arc<Mutex<RingSlot>>,
}

/// A saida do toque. Abrir um dispositivo de audio pode travar por segundos,
/// entao abre numa thread de bloqueio; uma abertura que falha nao e repetida
/// no mesmo toque.
#[derive(Default)]
struct RingSlot {
    ringer: Option<Ringer>,
    opening: bool,
    failed: bool,
    /// Sobe a cada `stop_ring`: a abertura de um toque que ja acabou se descarta.
    gen: u64,
}

impl RealLink {
    pub fn new(devices: Arc<Mutex<Devices>>, events: UnboundedSender<EngineEvent>) -> Self {
        Self {
            devices,
            events,
            session: Mutex::new(None),
            ring: Arc::new(Mutex::new(RingSlot::default())),
        }
    }
}

fn engine_code(e: &VoiceError) -> &'static str {
    match e {
        VoiceError::Connect(_) => "connect_failed",
        VoiceError::NoInput => "no_microphone",
        VoiceError::NoOutput => "no_output",
        VoiceError::Audio(_) => "audio_failed",
    }
}

impl VoiceLink for RealLink {
    fn join(&self, url: String, token: String) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            // O toque solta a saida antes de a sala abrir a sua.
            self.stop_ring();
            let devices = self
                .devices
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            match VoiceSession::connect(&url, &token, devices, self.events.clone()).await {
                Ok(session) => {
                    *self.session.lock().unwrap_or_else(|p| p.into_inner()) = Some(session);
                    Ok(())
                }
                Err(e) => {
                    // A mensagem do motor nao traz token, URL nem corpo.
                    log::warn!("voice.join_failed code={}", engine_code(&e));
                    Err(engine_code(&e).to_owned())
                }
            }
        })
    }

    fn set_mic(&self, on: bool) {
        if let Some(s) = self
            .session
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            s.set_mic(on);
        }
    }

    fn cue(&self, cue: Cue) {
        if let Some(s) = self
            .session
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            s.play_cue(cue);
            return;
        }
        // Sem sala: so o toque tem o que tocar, e so ele abre a saida.
        if !matches!(cue, Cue::Ringing) {
            return;
        }
        let mut slot = self.ring.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(r) = slot.ringer.as_ref() {
            r.play(cue);
            return;
        }
        if slot.opening || slot.failed {
            return;
        }
        slot.opening = true;
        let gen = slot.gen;
        drop(slot);
        let output = self
            .devices
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .output
            .clone();
        let ring = Arc::clone(&self.ring);
        tokio::task::spawn_blocking(move || {
            let opened = Ringer::open(output);
            let mut slot = ring.lock().unwrap_or_else(|p| p.into_inner());
            slot.opening = false;
            match opened {
                Ok(r) => {
                    if slot.gen == gen {
                        r.play(Cue::Ringing);
                        slot.ringer = Some(r);
                    }
                }
                Err(e) => {
                    log::warn!("voice.ring_unavailable code={}", engine_code(&e));
                    if slot.gen == gen {
                        slot.failed = true;
                    }
                }
            }
        });
    }

    fn stop_ring(&self) {
        let mut slot = self.ring.lock().unwrap_or_else(|p| p.into_inner());
        slot.gen += 1;
        slot.failed = false;
        slot.ringer = None;
    }

    fn leave(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            let session = self
                .session
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take();
            if let Some(s) = session {
                s.leave().await;
            }
        })
    }
}

/// Entrega ao estado os eventos que o motor manda pelo canal.
pub(crate) async fn pump(state: Arc<VoiceState>, mut rx: UnboundedReceiver<EngineEvent>) {
    while let Some(ev) = rx.recv().await {
        state.on_engine_event(ev).await;
    }
}

// --- Dispositivos escolhidos (voice.json) ------------------------------------

#[derive(Debug, Default, Serialize, Deserialize)]
struct DevicesFile {
    #[serde(default)]
    input: Option<String>,
    #[serde(default)]
    output: Option<String>,
}

/// Os dispositivos guardados, pelo nome que o sistema mostra. O nome e o que o
/// `cpal` oferece hoje; um id seria mais firme contra dois aparelhos iguais.
pub(crate) fn read_devices(data_dir: &Path) -> Devices {
    std::fs::read(data_dir.join(DEVICES_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice::<DevicesFile>(&b).ok())
        .map(|f| Devices {
            input: f.input,
            output: f.output,
        })
        .unwrap_or_default()
}

fn write_devices(data_dir: &Path, devices: &Devices) -> Result<(), String> {
    let file = DevicesFile {
        input: devices.input.clone(),
        output: devices.output.clone(),
    };
    let bytes = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
    std::fs::write(data_dir.join(DEVICES_FILE), bytes).map_err(|e| e.to_string())
}

// --- O estado ----------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Disabled,
    Idle,
    Outgoing,
    Incoming,
    Connecting,
    Active,
    Ended,
}

impl Phase {
    fn as_str(self) -> &'static str {
        match self {
            Phase::Disabled => "disabled",
            Phase::Idle => "idle",
            Phase::Outgoing => "outgoing",
            Phase::Incoming => "incoming",
            Phase::Connecting => "connecting",
            Phase::Active => "active",
            Phase::Ended => "ended",
        }
    }

    /// Sem ligacao: pode comecar, receber ou entrar numa.
    fn is_free(self) -> bool {
        matches!(self, Phase::Disabled | Phase::Idle | Phase::Ended)
    }
}

/// Um fim que chegou com uma operacao ainda no meio.
#[derive(Debug, Clone)]
enum PendingEnd {
    /// O servidor ja encerrou, com este motivo.
    Server(String),
    /// A pessoa desligou.
    Local,
}

impl PendingEnd {
    fn reason(self) -> String {
        match self {
            PendingEnd::Server(r) => r,
            PendingEnd::Local => "hangup".to_owned(),
        }
    }
}

struct Inner {
    phase: Phase,
    call: Option<VoiceCallDto>,
    mic_on: bool,
    speaking: Vec<String>,
    error: Option<String>,
    needs_scope: bool,
    ended_reason: Option<String>,
    /// Uma operacao (ligar, atender, entrar sozinho) segura a vaga: nenhuma
    /// outra comeca ate ela acabar.
    busy: bool,
    /// `VoiceLink::join` em andamento: nunca e largado no meio.
    connecting: bool,
    /// Ha uma sala viva neste lado, ainda sem `leave`.
    linked: bool,
    /// Um `leave` roda: a vaga segue ocupada ate ele acabar, para um desmonte
    /// velho nunca soltar o gancho do jogo de uma sala nova.
    leaving: bool,
    /// Uma ligacao automatica reclamada, ainda sem a `active()` de volta: o
    /// id ja vale para um fim, um desligar ou a saida da conta.
    claimed_id: Option<String>,
    /// Quadro `netplay_auto` que chegou com um `leave` rodando: o ultimo fica
    /// guardado e entra quando a vaga solta.
    held_auto: Option<String>,
    pending_end: Option<PendingEnd>,
    /// `Disconnected` que chegou com o `join` ainda no meio.
    early_disconnect: Option<String>,
    /// O som de "voz entrou" ja tocou nesta ligacao.
    joined_cue: bool,
    ring_gen: u64,
    last_call_id: Option<String>,
    ring_cycle: Duration,
    ring_max: Duration,
    last_emitted: Option<VoiceStatusDto>,
}

impl Inner {
    fn new() -> Self {
        Self {
            phase: Phase::Idle,
            call: None,
            mic_on: false,
            speaking: Vec::new(),
            error: None,
            needs_scope: false,
            ended_reason: None,
            busy: false,
            connecting: false,
            linked: false,
            leaving: false,
            claimed_id: None,
            held_auto: None,
            pending_end: None,
            early_disconnect: None,
            joined_cue: false,
            ring_gen: 0,
            last_call_id: None,
            ring_cycle: RING_CYCLE,
            ring_max: RING_MAX,
            last_emitted: None,
        }
    }

    fn snapshot(&self) -> VoiceStatusDto {
        VoiceStatusDto {
            phase: self.phase.as_str().to_owned(),
            call: self.call.clone(),
            mic_on: self.mic_on,
            speaking: self.speaking.clone(),
            error: self.error.clone(),
            needs_scope: self.needs_scope,
            ended_reason: self.ended_reason.clone(),
        }
    }

    /// Acaba a ligacao deste lado. Nao mexe na sala: quem chama ja a soltou.
    fn finish(&mut self, reason: Option<String>, error: Option<String>) {
        self.phase = Phase::Ended;
        self.mic_on = false;
        self.speaking.clear();
        self.ended_reason = reason;
        self.error = error;
        self.pending_end = None;
        self.early_disconnect = None;
        self.connecting = false;
        self.linked = false;
        self.busy = false;
        self.claimed_id = None;
        self.ring_gen += 1;
    }

    fn go_idle(&mut self) {
        self.phase = Phase::Idle;
        self.call = None;
        self.mic_on = false;
        self.speaking.clear();
        self.ended_reason = None;
        self.error = None;
        self.ring_gen += 1;
    }

    /// Comeca uma ligacao nova do zero (sem rastro da anterior).
    fn begin(&mut self, phase: Phase, call: Option<VoiceCallDto>) {
        self.phase = phase;
        self.call = call;
        self.mic_on = false;
        self.speaking.clear();
        self.ended_reason = None;
        self.error = None;
        self.pending_end = None;
        self.early_disconnect = None;
        self.joined_cue = false;
        self.linked = false;
        self.claimed_id = None;
    }

    fn call_id(&self) -> Option<&str> {
        self.call
            .as_ref()
            .map(|c| c.id.as_str())
            .or(self.claimed_id.as_deref())
    }
}

pub type StatusSink = Arc<dyn Fn(&VoiceStatusDto) + Send + Sync>;

pub struct VoiceState {
    me: Weak<VoiceState>,
    api: Arc<dyn VoiceApi>,
    link: Arc<dyn VoiceLink>,
    devices: Arc<Mutex<Devices>>,
    data_dir: Option<PathBuf>,
    sink: StatusSink,
    inner: Mutex<Inner>,
    #[cfg(test)]
    tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

impl VoiceState {
    pub fn new(
        api: Arc<dyn VoiceApi>,
        link: Arc<dyn VoiceLink>,
        devices: Arc<Mutex<Devices>>,
        data_dir: Option<PathBuf>,
        sink: StatusSink,
    ) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            me: me.clone(),
            api,
            link,
            devices,
            data_dir,
            sink,
            inner: Mutex::new(Inner::new()),
            #[cfg(test)]
            tasks: Mutex::new(Vec::new()),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Muda o estado e avisa a interface se o que ela ve mudou.
    fn update<R>(&self, f: impl FnOnce(&mut Inner) -> R) -> R {
        let (out, fresh) = {
            let mut inner = self.lock();
            let out = f(&mut inner);
            let snap = inner.snapshot();
            let changed = inner.last_emitted.as_ref() != Some(&snap);
            if changed {
                inner.last_emitted = Some(snap.clone());
            }
            (out, changed.then_some(snap))
        };
        if let Some(snap) = fresh {
            (self.sink)(&snap);
        }
        out
    }

    /// Roda em segundo plano o que um quadro do SSE nao pode esperar (rede,
    /// audio): o laco do SSE e de todos.
    fn spawn_with<F, Fut>(&self, f: F)
    where
        F: FnOnce(Arc<VoiceState>) -> Fut,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        let Some(me) = self.me.upgrade() else { return };
        let handle = tokio::spawn(f(me));
        #[cfg(test)]
        self.tasks
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(handle);
        #[cfg(not(test))]
        drop(handle);
    }

    /// Espera o trabalho em segundo plano ja disparado (so nos testes).
    #[cfg(test)]
    pub async fn settle(&self) {
        loop {
            let next = self.tasks.lock().unwrap_or_else(|p| p.into_inner()).pop();
            match next {
                Some(h) => {
                    let _ = h.await;
                }
                None => break,
            }
        }
    }

    pub fn status(&self) -> VoiceStatusDto {
        self.lock().snapshot()
    }

    /// Ajusta o ritmo do toque (os testes encurtam).
    #[cfg(test)]
    pub fn set_ring_timing(&self, cycle: Duration, max: Duration) {
        let mut inner = self.lock();
        inner.ring_cycle = cycle;
        inner.ring_max = max;
    }

    fn note_api_error(&self, code: &str) {
        match code {
            "needs_consent" => self.update(|i| i.needs_scope = true),
            "voice_disabled" => self.update(|i| {
                if i.phase.is_free() {
                    i.phase = Phase::Disabled;
                }
            }),
            _ => {}
        }
    }

    // --- Toque ----------------------------------------------------------------

    fn start_ring(&self) {
        let (gen, call_id) = self.update(|i| {
            i.ring_gen += 1;
            (i.ring_gen, i.call_id().unwrap_or_default().to_owned())
        });
        self.link.cue(Cue::Ringing);
        if let Some(me) = self.me.upgrade() {
            tokio::spawn(async move { me.ring_loop(gen, call_id).await });
        }
    }

    fn stop_ring(&self) {
        self.update(|i| i.ring_gen += 1);
        self.link.stop_ring();
    }

    async fn ring_loop(&self, gen: u64, call_id: String) {
        let (cycle, max) = {
            let i = self.lock();
            (i.ring_cycle, i.ring_max)
        };
        let started = Instant::now();
        loop {
            tokio::time::sleep(cycle).await;
            if self.lock().ring_gen != gen {
                return;
            }
            if started.elapsed() >= max {
                let expired = self.update(|i| {
                    let same = i.ring_gen == gen
                        && i.phase == Phase::Incoming
                        && i.call_id() == Some(call_id.as_str());
                    if same {
                        i.go_idle();
                    }
                    same
                });
                if expired {
                    self.link.stop_ring();
                    log::info!("voice.ring_expired");
                }
                return;
            }
            self.link.cue(Cue::Ringing);
        }
    }

    // --- Conexao --------------------------------------------------------------

    /// Entra na sala com a credencial. O `join` nunca e largado no meio: um
    /// fim que chega enquanto ele roda espera aqui.
    async fn connect_flow(&self, call_id: &str, join: VoiceJoinDto) -> Result<(), String> {
        self.update(|i| {
            i.connecting = true;
            i.phase = Phase::Connecting;
        });
        let result = self.link.join(join.url, join.token).await;
        match result {
            Err(code) => {
                let pending = self.update(|i| i.pending_end.take());
                self.update(|i| i.finish(None, Some(code.clone())));
                log::warn!("voice.connect_failed code={code}");
                if pending.is_none() {
                    // O servidor ainda acha que a pessoa esta na ligacao.
                    let _ = self.api.hangup(call_id).await;
                }
                Err(code)
            }
            Ok(()) => {
                // A vaga so e solta aqui, junto com `linked`: um desligar que
                // chegue depois ja encontra a sala para largar.
                let (pending, early) = self.update(|i| {
                    i.connecting = false;
                    i.linked = true;
                    i.busy = false;
                    (i.pending_end.take(), i.early_disconnect.take())
                });
                if let Some(p) = pending {
                    self.teardown(Some(p.reason()), None).await;
                    return Ok(());
                }
                if let Some(reason) = early {
                    self.handle_disconnect(&reason).await;
                    return Ok(());
                }
                self.mark_connected();
                Ok(())
            }
        }
    }

    /// Acaba a ligacao deste lado e, se havia sala, a marca como saindo (a
    /// vaga fica ocupada ate `finish_leave`). Sai da sala uma vez so: um
    /// `Disconnected` que o proprio `leave` anuncia nao encontra sala para largar.
    fn begin_teardown(&self, reason: Option<String>, error: Option<String>) -> bool {
        self.update(|i| {
            let was = std::mem::replace(&mut i.linked, false);
            i.finish(reason, error);
            if was {
                i.leaving = true;
            }
            was
        })
    }

    async fn finish_leave(&self) {
        self.link.leave().await;
        let held = self.update(|i| {
            i.leaving = false;
            i.held_auto.take()
        });
        if let Some(id) = held {
            self.on_answered(&id, "netplay_auto");
        }
    }

    async fn teardown(&self, reason: Option<String>, error: Option<String>) {
        if self.begin_teardown(reason, error) {
            self.finish_leave().await;
        }
    }

    /// Como `teardown`, mas o `leave` (que leva segundos) corre fora de quem
    /// chama: o quadro do SSE volta logo.
    fn teardown_in_background(&self, reason: Option<String>, error: Option<String>) {
        if self.begin_teardown(reason, error) {
            self.spawn_with(|me| async move { me.finish_leave().await });
        }
    }

    /// Entrou: ativa, microfone ligado (D373) e o som de "voz entrou", uma vez
    /// por ligacao (o motor repete `Connected` a cada reconexao).
    fn mark_connected(&self) {
        let play = self.update(|i| {
            if !(i.connecting || i.linked) || !matches!(i.phase, Phase::Connecting | Phase::Active)
            {
                return false;
            }
            // Um fim ja pedido: nao anuncia uma entrada que vai ser desfeita.
            if i.pending_end.is_some() {
                return false;
            }
            i.phase = Phase::Active;
            i.error = None;
            let first = !i.joined_cue;
            i.joined_cue = true;
            // So a primeira entrada liga o microfone (D373): o motor repete
            // `Connected` a cada reconexao e o mudo sobrevive a ela.
            if first {
                i.mic_on = true;
            }
            first
        });
        if play {
            self.link.cue(Cue::VoiceJoined);
            log::info!("voice.joined");
        }
    }

    // --- Eventos do motor -----------------------------------------------------

    pub async fn on_engine_event(&self, ev: EngineEvent) {
        match ev {
            EngineEvent::Connected => self.mark_connected(),
            EngineEvent::Reconnecting => log::info!("voice.reconnecting"),
            EngineEvent::Speakers(ids) => self.update(|i| {
                if i.phase == Phase::Active {
                    i.speaking = ids;
                }
            }),
            EngineEvent::Disconnected { reason } => {
                let act = self.update(|i| {
                    if i.linked {
                        true
                    } else {
                        // `CLIENT_INITIATED` e o eco do nosso proprio `leave`.
                        if i.connecting && reason != "CLIENT_INITIATED" {
                            i.early_disconnect = Some(reason.clone());
                        }
                        false
                    }
                });
                if act {
                    self.handle_disconnect(&reason).await;
                }
            }
        }
    }

    /// A sala caiu por fora (nao fomos nos): sempre sai, para fechar o
    /// microfone. `DUPLICATE_IDENTITY` e a mesma conta entrando em outro
    /// aparelho: a ligacao segue la, entao nao ha `hangup` na API.
    async fn handle_disconnect(&self, reason: &str) {
        let id = self.update(|i| i.call_id().map(str::to_owned));
        log::info!("voice.engine_disconnect reason={reason}");
        match reason {
            "DUPLICATE_IDENTITY" => {
                self.teardown(Some(MOVED_ELSEWHERE.to_owned()), None).await;
            }
            "ROOM_DELETED" | "PARTICIPANT_REMOVED" => {
                self.teardown(Some(ROOM_CLOSED.to_owned()), None).await;
            }
            _ => {
                self.teardown(None, Some("connection_lost".to_owned()))
                    .await;
                if let Some(id) = id {
                    let _ = self.api.hangup(&id).await;
                }
            }
        }
    }

    // --- Quadros do SSE -------------------------------------------------------

    pub async fn on_frame(&self, frame: &PartnerSseFrame) {
        let call_id = frame
            .data
            .get("call_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        match frame.event_type.as_str() {
            "voice_call_ringing" => self.on_ringing(&frame.data),
            "voice_call_answered" => {
                let origin = frame
                    .data
                    .get("origin")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                self.on_answered(&call_id, origin);
            }
            "voice_call_cancelled" => {
                let reason = frame
                    .data
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                self.on_cancelled(&call_id, reason);
            }
            "voice_call_ended" => {
                let reason = frame
                    .data
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("hangup");
                self.on_ended(&call_id, reason);
            }
            _ => {}
        }
    }

    fn on_ringing(&self, data: &Value) {
        let Some(call) = VoiceCallDto::from_ringing_frame(data) else {
            return;
        };
        let rings = self.update(|i| {
            if !i.phase.is_free() || i.busy {
                return false;
            }
            i.last_call_id = Some(call.id.clone());
            i.begin(Phase::Incoming, Some(call));
            true
        });
        if rings {
            log::info!("voice.ringing");
            self.start_ring();
        }
    }

    fn on_cancelled(&self, call_id: &str, reason: &str) {
        // So um toque que ainda toca aqui para: a ligacao que este app atendeu
        // ja esta em `connecting` ou `active` e segue (o servidor manda o
        // `answered_elsewhere` tambem ao aparelho que atendeu).
        let stopped = self.update(|i| {
            if i.phase == Phase::Incoming && !i.busy && i.call_id() == Some(call_id) {
                i.go_idle();
                true
            } else {
                false
            }
        });
        if stopped {
            self.link.stop_ring();
            log::info!("voice.ring_cancelled reason={reason}");
        }
    }

    fn on_answered(&self, call_id: &str, origin: &str) {
        if call_id.is_empty() {
            return;
        }
        // Quem liga: o outro lado atendeu. Ou a ligacao automatica do netplay,
        // que ja nasce ativa para os dois: nao toca, entra sozinha.
        let claimed = self.update(|i| {
            if i.leaving && origin == "netplay_auto" && i.phase.is_free() {
                i.held_auto = Some(call_id.to_owned());
                return false;
            }
            if i.busy || i.leaving {
                return false;
            }
            let caller_side = i.phase == Phase::Outgoing && i.call_id() == Some(call_id);
            let auto = i.phase.is_free() && origin == "netplay_auto";
            if !(caller_side || auto) {
                return false;
            }
            if auto {
                i.last_call_id = Some(call_id.to_owned());
                i.begin(Phase::Connecting, None);
                i.claimed_id = Some(call_id.to_owned());
            } else {
                i.phase = Phase::Connecting;
            }
            i.busy = true;
            true
        });
        if !claimed {
            return;
        }
        log::info!("voice.answered origin={origin}");
        let call_id = call_id.to_owned();
        self.spawn_with(|me| async move { me.answered_flow(&call_id).await });
    }

    /// O que vem depois de reclamar a vaga: busca a entrada fresca e conecta.
    async fn answered_flow(&self, call_id: &str) {
        let fetched = self.api.active().await;
        if let Some(p) = self.update(|i| i.pending_end.take()) {
            self.update(|i| i.finish(Some(p.reason()), None));
            return;
        }
        match fetched {
            Ok((Some(call), Some(join))) if call.id == call_id && call.state == "active" => {
                self.update(|i| i.call = Some(call));
                let _ = self.connect_flow(call_id, join).await;
            }
            Ok(_) => {
                // Acabou entre o aviso e a busca.
                self.update(|i| i.finish(Some("hangup".to_owned()), None));
            }
            Err(code) => {
                self.note_api_error(&code);
                self.update(|i| i.finish(None, Some(code)));
            }
        }
    }

    fn on_ended(&self, call_id: &str, reason: &str) {
        enum Act {
            Nothing,
            Leave,
            Done,
        }
        let act = self.update(|i| {
            if i.call_id() != Some(call_id) {
                return Act::Nothing;
            }
            match i.phase {
                // Uma operacao no meio: ela termina e so entao sai.
                _ if i.busy || i.connecting => {
                    i.pending_end = Some(PendingEnd::Server(reason.to_owned()));
                    Act::Nothing
                }
                _ if i.linked => Act::Leave,
                Phase::Outgoing | Phase::Incoming | Phase::Active | Phase::Connecting => {
                    i.finish(Some(reason.to_owned()), None);
                    Act::Done
                }
                // A sala ja tinha caido: o quadro diz por que.
                Phase::Ended if i.ended_reason.as_deref() == Some(ROOM_CLOSED) => {
                    i.ended_reason = Some(reason.to_owned());
                    Act::Nothing
                }
                _ => Act::Nothing,
            }
        });
        match act {
            Act::Nothing => {}
            Act::Done => {
                self.link.stop_ring();
                log::info!("voice.ended reason={reason}");
            }
            Act::Leave => {
                self.teardown_in_background(Some(reason.to_owned()), None);
                log::info!("voice.ended reason={reason}");
            }
        }
    }

    // --- Comandos -------------------------------------------------------------

    /// Consulta a ligacao em que a conta esta: diz se a voz esta ligada no
    /// servidor, se falta o escopo, e pega um toque que o SSE nao trouxe.
    pub async fn probe(&self) -> VoiceStatusDto {
        match self.api.active().await {
            Err(code) => self.note_api_error(&code),
            Ok((call, join)) => {
                let ring = self.update(|i| {
                    i.needs_scope = false;
                    if i.phase == Phase::Disabled {
                        i.phase = Phase::Idle;
                    }
                    let Some(call) = call else { return false };
                    if call.state != "ringing" || !i.phase.is_free() || i.busy {
                        return false;
                    }
                    i.last_call_id = Some(call.id.clone());
                    // Com credencial, quem toca e quem ligou.
                    let phase = if join.is_some() {
                        Phase::Outgoing
                    } else {
                        Phase::Incoming
                    };
                    i.begin(phase, Some(call));
                    phase == Phase::Incoming
                });
                if ring {
                    self.start_ring();
                }
            }
        }
        self.status()
    }

    /// Liga para um Gamer. Uma conexao de voz por vez (D385): com outra
    /// ligacao viva, ou uma operacao no meio, a recusa e local.
    pub async fn start(&self, callee: &str) -> Result<VoiceStatusDto, String> {
        let claim = self.update(|i| {
            if i.phase == Phase::Disabled {
                return Err("voice_disabled");
            }
            if !matches!(i.phase, Phase::Idle | Phase::Ended) || i.busy || i.leaving {
                return Err("busy");
            }
            i.busy = true;
            i.error = None;
            Ok(())
        });
        if let Err(code) = claim {
            return Err(code.to_owned());
        }
        match self.api.start(callee).await {
            Err(code) => {
                self.note_api_error(&code);
                self.update(|i| {
                    i.busy = false;
                    i.error = Some(code.clone());
                });
                Err(code)
            }
            Ok((call, _join)) => {
                // A entrada do toque nao e usada: o app pega outra, fresca,
                // quando o outro lado atende.
                log::info!("voice.call_started");
                self.update(|i| {
                    i.needs_scope = false;
                    i.last_call_id = Some(call.id.clone());
                    i.begin(Phase::Outgoing, Some(call));
                    i.busy = false;
                });
                Ok(self.status())
            }
        }
    }

    /// Atende o toque. Uma ligacao que acabou no meio tempo vira `ended` com
    /// o codigo; sem o escopo, o toque continua e `needs_scope` avisa.
    pub async fn accept(&self) -> Result<VoiceStatusDto, String> {
        let claim = self.update(|i| {
            if i.phase != Phase::Incoming || i.busy {
                return Err("not_ringing");
            }
            if i.leaving {
                return Err("busy");
            }
            i.busy = true;
            i.phase = Phase::Connecting;
            i.error = None;
            i.call_id().map(str::to_owned).ok_or("not_ringing")
        });
        let id = claim.map_err(str::to_owned)?;
        self.stop_ring();
        match self.api.accept(&id).await {
            Err(code) => {
                self.note_api_error(&code);
                let pending = self.update(|i| i.pending_end.take());
                if let Some(p) = pending {
                    // A ligacao acabou enquanto o servidor respondia.
                    self.update(|i| i.finish(Some(p.reason()), None));
                } else if code == "needs_consent" {
                    self.update(|i| {
                        i.phase = Phase::Incoming;
                        i.busy = false;
                    });
                } else {
                    self.update(|i| i.finish(None, Some(code.clone())));
                }
                Err(code)
            }
            Ok(join) => {
                self.update(|i| i.needs_scope = false);
                if let Some(p) = self.update(|i| i.pending_end.take()) {
                    // O fim chegou enquanto o servidor respondia.
                    self.update(|i| i.finish(Some(p.reason()), None));
                    return Ok(self.status());
                }
                match self.connect_flow(&id, join).await {
                    Ok(()) => Ok(self.status()),
                    Err(code) => Err(code),
                }
            }
        }
    }

    pub async fn decline(&self) -> Result<VoiceStatusDto, String> {
        let id = self.update(|i| {
            if i.phase != Phase::Incoming || i.busy {
                return None;
            }
            let id = i.call_id().map(str::to_owned);
            i.go_idle();
            id
        });
        let Some(id) = id else {
            return Err("not_ringing".to_owned());
        };
        self.link.stop_ring();
        // Se o servidor nao ouvir, o toque acaba sozinho em 30 s.
        let _ = self.api.decline(&id).await;
        Ok(self.status())
    }

    /// Desliga (ou cancela quem liga). Com a conexao no meio, deixa-a terminar
    /// e so entao sai.
    pub async fn hangup(&self) -> Result<VoiceStatusDto, String> {
        enum Act {
            Nothing,
            Deferred(String),
            Leave(String),
            Quiet(String),
        }
        let act = self.update(|i| {
            let Some(id) = i.call_id().map(str::to_owned) else {
                return Act::Nothing;
            };
            if !matches!(i.phase, Phase::Outgoing | Phase::Connecting | Phase::Active) {
                return Act::Nothing;
            }
            if i.busy || i.connecting {
                i.pending_end = Some(PendingEnd::Local);
                return Act::Deferred(id);
            }
            if i.linked {
                Act::Leave(id)
            } else {
                i.finish(Some("hangup".to_owned()), None);
                Act::Quiet(id)
            }
        });
        let id = match act {
            Act::Nothing => return Ok(self.status()),
            Act::Deferred(id) | Act::Quiet(id) => id,
            Act::Leave(id) => {
                self.teardown(Some("hangup".to_owned()), None).await;
                id
            }
        };
        log::info!("voice.hangup");
        // Se o servidor nao ouvir, a sala vazia o encerra (o varredor).
        let _ = self.api.hangup(&id).await;
        Ok(self.status())
    }

    /// A conta saiu (desconectou, ou a sessao acabou): desliga o que estiver
    /// no ar. Com o token ainda valendo, avisa o servidor primeiro; depois sai
    /// da sala e fecha o microfone.
    pub async fn on_account_ended(&self) {
        enum Act {
            Nothing,
            Decline(String),
            Hangup { id: String, leave: bool },
        }
        // O estado muda antes de qualquer `await`: o que chegar durante a
        // chamada ao servidor ja encontra a ligacao desfeita.
        let act = self.update(|i| {
            i.held_auto = None;
            let Some(id) = i.call_id().map(str::to_owned) else {
                return Act::Nothing;
            };
            match i.phase {
                Phase::Incoming if !i.busy => {
                    i.go_idle();
                    Act::Decline(id)
                }
                Phase::Incoming | Phase::Outgoing | Phase::Connecting | Phase::Active => {
                    if i.busy || i.connecting {
                        i.pending_end = Some(PendingEnd::Local);
                        Act::Hangup { id, leave: false }
                    } else {
                        Act::Hangup { id, leave: true }
                    }
                }
                _ => Act::Nothing,
            }
        });
        match act {
            Act::Nothing => {}
            Act::Decline(id) => {
                self.link.stop_ring();
                let _ = self.api.decline(&id).await;
                log::info!("voice.account_ended");
            }
            Act::Hangup { id, leave } => {
                let was = leave && self.begin_teardown(Some("hangup".to_owned()), None);
                let _ = self.api.hangup(&id).await;
                if was {
                    self.finish_leave().await;
                }
                log::info!("voice.account_ended");
            }
        }
    }

    /// Liga ou desliga o microfone da ligacao, com o som correspondente.
    pub fn set_mic(&self, on: bool) -> Result<VoiceStatusDto, String> {
        let ok = self.update(|i| {
            if i.phase == Phase::Active && i.linked {
                i.mic_on = on;
                true
            } else {
                false
            }
        });
        if !ok {
            return Err("not_in_call".to_owned());
        }
        self.link.set_mic(on);
        self.link.cue(if on { Cue::MicOn } else { Cue::MicOff });
        Ok(self.status())
    }

    /// Atalho do microfone: inverte o microfone so com a ligacao ativa. Em
    /// qualquer outra fase nao faz nada (sem som e sem erro). Nao bloqueia:
    /// `set_mic` e sincrono e so troca estado e dispara o som.
    pub fn toggle_mic_from_hotkey(&self) {
        let (active, mic_on) = {
            let i = self.lock();
            (i.phase == Phase::Active && i.linked, i.mic_on)
        };
        if !active {
            return;
        }
        if self.set_mic(!mic_on).is_ok() {
            log::info!("voice.hotkey_mic");
        }
    }

    pub async fn can_call(&self, other: &str) -> Result<bool, String> {
        self.api.can_call(other).await
    }

    pub async fn prefs(&self) -> Result<bool, String> {
        self.api.prefs().await
    }

    pub async fn set_prefs(&self, auto_netplay: bool) -> Result<bool, String> {
        self.api.set_prefs(auto_netplay).await
    }

    /// Denuncia a ultima ligacao (a em curso ou a que acabou de acabar).
    pub async fn report(&self, reason: &str, description: &str) -> Result<(), String> {
        let id = self
            .lock()
            .last_call_id
            .clone()
            .ok_or_else(|| "not_found".to_owned())?;
        self.api.report(&id, reason, description).await
    }

    pub fn devices(&self) -> Devices {
        self.devices
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Guarda a escolha em `voice.json`; vale a partir da proxima ligacao.
    pub fn set_devices(&self, input: Option<String>, output: Option<String>) -> Result<(), String> {
        let next = Devices { input, output };
        if let Some(dir) = &self.data_dir {
            write_devices(dir, &next)?;
        }
        *self.devices.lock().unwrap_or_else(|p| p.into_inner()) = next;
        Ok(())
    }
}

// --- Montagem no app ---------------------------------------------------------

pub fn init(app: &AppHandle, data_dir: PathBuf) {
    let api: Arc<dyn VoiceApi> = match app.try_state::<crate::alvanista::Alvanista>() {
        Some(alva) => Arc::new(AlvanistaVoice::new(alva.client())),
        None => Arc::new(NoAccountVoice),
    };
    let devices = Arc::new(Mutex::new(read_devices(&data_dir)));
    let (tx, rx) = unbounded_channel();
    let link = Arc::new(RealLink::new(Arc::clone(&devices), tx));
    let handle = app.clone();
    let sink: StatusSink = Arc::new(move |status| {
        let _ = handle.emit(STATUS_EVENT, status);
    });
    let state = VoiceState::new(api, link, devices, Some(data_dir), sink);
    tauri::async_runtime::spawn(pump(Arc::clone(&state), rx));
    app.manage(state);
}

// --- Comandos Tauri ----------------------------------------------------------

#[tauri::command]
pub async fn voice_state(
    vs: State<'_, Arc<VoiceState>>,
    refresh: Option<bool>,
) -> Result<VoiceStatusDto, String> {
    if refresh == Some(true) {
        return Ok(vs.probe().await);
    }
    Ok(vs.status())
}

#[tauri::command]
pub async fn voice_call_start(
    vs: State<'_, Arc<VoiceState>>,
    alva_id: String,
) -> Result<VoiceStatusDto, String> {
    vs.start(&alva_id).await
}

#[tauri::command]
pub async fn voice_call_accept(vs: State<'_, Arc<VoiceState>>) -> Result<VoiceStatusDto, String> {
    vs.accept().await
}

#[tauri::command]
pub async fn voice_call_decline(vs: State<'_, Arc<VoiceState>>) -> Result<VoiceStatusDto, String> {
    vs.decline().await
}

#[tauri::command]
pub async fn voice_call_hangup(vs: State<'_, Arc<VoiceState>>) -> Result<VoiceStatusDto, String> {
    vs.hangup().await
}

/// Despacho do atalho de sistema `ToggleMicMute` (vem do caminho de entrada,
/// por isso nao espera nada).
pub fn hotkey_toggle_mic<R: tauri::Runtime>(app: AppHandle<R>) {
    if let Some(vs) = app.try_state::<Arc<VoiceState>>() {
        vs.toggle_mic_from_hotkey();
    }
}

#[tauri::command]
pub fn voice_set_mic(vs: State<'_, Arc<VoiceState>>, on: bool) -> Result<VoiceStatusDto, String> {
    vs.set_mic(on)
}

#[tauri::command]
pub async fn voice_can_call(
    vs: State<'_, Arc<VoiceState>>,
    alva_id: String,
) -> Result<bool, String> {
    vs.can_call(&alva_id).await
}

#[tauri::command]
pub async fn voice_prefs_get(vs: State<'_, Arc<VoiceState>>) -> Result<bool, String> {
    vs.prefs().await
}

#[tauri::command]
pub async fn voice_prefs_set(
    vs: State<'_, Arc<VoiceState>>,
    auto_netplay: bool,
) -> Result<bool, String> {
    vs.set_prefs(auto_netplay).await
}

#[tauri::command]
pub async fn voice_report(
    vs: State<'_, Arc<VoiceState>>,
    reason: String,
    description: String,
) -> Result<(), String> {
    vs.report(&reason, &description).await
}

fn devices_dto(vs: &VoiceState) -> VoiceDevicesDto {
    let (inputs, outputs) = voice_chat::list_devices();
    let chosen = vs.devices();
    VoiceDevicesDto {
        inputs,
        outputs,
        input: chosen.input,
        output: chosen.output,
    }
}

#[tauri::command]
pub async fn voice_devices(vs: State<'_, Arc<VoiceState>>) -> Result<VoiceDevicesDto, String> {
    let vs = Arc::clone(&vs);
    tauri::async_runtime::spawn_blocking(move || devices_dto(&vs))
        .await
        .map_err(|_| "failed".to_owned())
}

#[tauri::command]
pub async fn voice_set_devices(
    vs: State<'_, Arc<VoiceState>>,
    input: Option<String>,
    output: Option<String>,
) -> Result<VoiceDevicesDto, String> {
    vs.set_devices(input, output)?;
    let vs = Arc::clone(&vs);
    tauri::async_runtime::spawn_blocking(move || devices_dto(&vs))
        .await
        .map_err(|_| "failed".to_owned())
}
