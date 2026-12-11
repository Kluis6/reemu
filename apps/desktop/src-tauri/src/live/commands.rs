//! A transmissão ao vivo vista pela interface: o tipo que ela recebe, o evento a cada mudança,
//! os quatro comandos e a montagem do serviço no app.
//!
//! O serviço (`LiveService`) só existe quando o app abriu o banco, porque é o mesmo caso em que
//! o `Alvanista` está no estado do Tauri. Sem ele, os comandos respondem a vista de
//! "indisponível" e não fazem nada. Autorizar a transmissão não tem comando próprio: a interface
//! usa `alvanista_connect` com as permissões `live` e `gamelog`. Conexão e desconexão avisam o
//! serviço direto (`notify_account_changed`), a gravação da preferência de check-in automático
//! também (`notify_gamelog_prefs_changed`), e a renovação do perfil feita quando o app abre
//! chega pelo evento do Alvanista; nos três casos o serviço refaz a leitura dos fatos.
//!
//! O DTO nunca leva endereço nenhum, nem o da página pública: a interface só sabe se pode abrir
//! a página, e quem a abre é o Rust.

use std::sync::{mpsc, Arc};
#[cfg(test)]
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Listener, Manager};

use super::api::EndReason;
use super::machine::{Block, EndCause, Phase, View};
use super::session::{GameSession, LiveService, RealMedia, Timing};
use crate::alvanista;
use crate::background::{BackgroundRuntime, ResourceCaps, WorkloadGuard, WorkloadSpec};

/// O evento emitido a cada mudança visível da transmissão, com um `LiveStateDto`.
pub const LIVE_STATE_EVENT: &str = "live-state-changed";

/// A fase da transmissão, como a interface a recebe.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "LivePhase"))]
pub enum LivePhase {
    Unavailable,
    Blocked,
    Ready,
    Starting,
    AwaitingVideo,
    Live,
    Reconnecting,
    Ended,
}

/// Por que a transmissão não pode começar agora.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "LiveBlock"))]
pub enum LiveBlock {
    NeedsAuth,
    AutoCheckinOff,
    GpuGame,
    NoFfmpeg,
    NoCatalogGame,
    Paused,
    DailyLimit,
    Budget,
    Tier,
    VisibilityPrivate,
    NoSession,
    Capacity,
    Unreachable,
}

/// Por que uma transmissão acabou.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "LiveEnd"))]
pub enum LiveEnd {
    Host,
    SessionEnded,
    TimeLimit,
    BudgetLimit,
    BitrateLimit,
    SignalLost,
    NeverStarted,
    NodeLost,
    Admin,
    Other,
    EncoderStopped,
    GpuGame,
    ConnectionLost,
    MediaClosed,
    StartFailed,
    AuthEnded,
    BackgroundTimeout,
}

/// O estado da transmissão que a interface mostra. Horas em RFC 3339, UTC.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "LiveState"))]
pub struct LiveStateDto {
    pub phase: LivePhase,
    pub block: Option<LiveBlock>,
    pub end: Option<LiveEnd>,
    pub unlimited: bool,
    pub max_seconds: Option<u32>,
    pub daily_seconds_left: Option<u32>,
    /// Só nos bloqueios de tempo do dia e de orçamento.
    pub resets_at: Option<String>,
    pub started_at: Option<String>,
    /// Só no ar, em plano com limite.
    pub ends_at: Option<String>,
    pub viewers: u32,
    /// Há uma página pública para abrir. O endereço fica no Rust.
    pub can_open_page: bool,
}

fn rfc3339(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn end_of(cause: EndCause) -> LiveEnd {
    match cause {
        EndCause::Server(reason) => match reason {
            EndReason::Host => LiveEnd::Host,
            EndReason::SessionEnded => LiveEnd::SessionEnded,
            EndReason::TimeLimit => LiveEnd::TimeLimit,
            EndReason::BudgetLimit => LiveEnd::BudgetLimit,
            EndReason::BitrateLimit => LiveEnd::BitrateLimit,
            EndReason::SignalLost => LiveEnd::SignalLost,
            EndReason::NeverStarted => LiveEnd::NeverStarted,
            EndReason::NodeLost => LiveEnd::NodeLost,
            EndReason::Admin => LiveEnd::Admin,
            EndReason::Other => LiveEnd::Other,
        },
        EndCause::EncoderStopped => LiveEnd::EncoderStopped,
        EndCause::GpuGame => LiveEnd::GpuGame,
        EndCause::ConnectionLost => LiveEnd::ConnectionLost,
        EndCause::MediaClosed => LiveEnd::MediaClosed,
        EndCause::StartFailed => LiveEnd::StartFailed,
        EndCause::AuthEnded => LiveEnd::AuthEnded,
        EndCause::BackgroundTimeout => LiveEnd::BackgroundTimeout,
    }
}

/// O bloqueio como a interface o recebe e, nos dois de limite, a hora em que ele sai.
fn live_block(block: &Block) -> (LiveBlock, Option<DateTime<Utc>>) {
    match block {
        Block::NeedsAuth => (LiveBlock::NeedsAuth, None),
        Block::AutoCheckinOff => (LiveBlock::AutoCheckinOff, None),
        Block::GpuGame => (LiveBlock::GpuGame, None),
        Block::NoFfmpeg => (LiveBlock::NoFfmpeg, None),
        Block::NoCatalogGame => (LiveBlock::NoCatalogGame, None),
        Block::Paused => (LiveBlock::Paused, None),
        Block::DailyLimit { resets_at } => (LiveBlock::DailyLimit, *resets_at),
        Block::Budget { resets_at } => (LiveBlock::Budget, *resets_at),
        Block::Tier => (LiveBlock::Tier, None),
        Block::VisibilityPrivate => (LiveBlock::VisibilityPrivate, None),
        Block::NoSession => (LiveBlock::NoSession, None),
        Block::Capacity => (LiveBlock::Capacity, None),
        Block::Unreachable => (LiveBlock::Unreachable, None),
    }
}

/// A vista da máquina como o DTO da interface, contra o site do Alvanista de sempre.
pub(crate) fn dto_from(view: &View) -> LiveStateDto {
    dto_from_against(view, &alvanista::config::base_urls().0)
}

/// `dto_from` contra um site dado. Os testes usam esta, com um site fixo, para não depender de
/// quem roda ter `REEMU_ALVANISTA_BASE` definido.
fn dto_from_against(view: &View, site_base: &str) -> LiveStateDto {
    let mut block = None;
    let mut end = None;
    let mut resets_at = None;
    let phase = match &view.phase {
        Phase::Unavailable => LivePhase::Unavailable,
        Phase::Blocked(b) => {
            let (b, resets) = live_block(b);
            block = Some(b);
            resets_at = resets.map(rfc3339);
            LivePhase::Blocked
        }
        Phase::Ready => LivePhase::Ready,
        Phase::Starting => LivePhase::Starting,
        Phase::AwaitingVideo => LivePhase::AwaitingVideo,
        Phase::Live => LivePhase::Live,
        Phase::Reconnecting => LivePhase::Reconnecting,
        Phase::Ended(cause) => {
            end = Some(end_of(*cause));
            LivePhase::Ended
        }
    };
    LiveStateDto {
        phase,
        block,
        end,
        unlimited: view.unlimited,
        max_seconds: view.max_seconds,
        daily_seconds_left: view.daily_seconds_left,
        resets_at,
        started_at: view.started_at.map(rfc3339),
        ends_at: view.ends_at.map(rfc3339),
        viewers: view.viewers,
        // O mesmo critério de `live_open_page`: o botão só aparece para o que ele abriria.
        can_open_page: view
            .watch_url
            .as_deref()
            .is_some_and(|url| alvanista::is_site_url_against(url, site_base)),
    }
}

/// A vista de quando não há serviço.
fn unavailable() -> LiveStateDto {
    dto_from(&View {
        phase: Phase::Unavailable,
        unlimited: false,
        max_seconds: None,
        daily_seconds_left: None,
        started_at: None,
        ends_at: None,
        viewers: 0,
        watch_url: None,
    })
}

/// Esta fase segura o trabalho de fundo (o app não pode estacionar os laços de vídeo e rede)?
/// São as fases no ar: há uma transmissão aberta ou sendo retomada.
pub(crate) fn holds_background_workload(phase: &Phase) -> bool {
    phase.on_air()
}

enum Request {
    Hold(bool),
    /// Só nos testes: avisa quando todo pedido anterior foi atendido.
    #[cfg(test)]
    Settle(mpsc::Sender<()>),
}

/// Quem segura o trabalho de fundo enquanto a transmissão está no ar.
///
/// Pedir ou soltar o guarda chama o observador do `BackgroundRuntime`, e o observador pode mexer
/// no menu da bandeja, o que espera a thread principal. Na saída do app a thread principal espera
/// o condutor da transmissão, então o condutor nunca pode fazer isso ele mesmo. O guarda vive numa
/// thread própria do sistema (uma tarefa do runtime também ficaria parada), que atende os pedidos
/// na ordem; quem pede só os põe na fila e volta.
pub(crate) struct WorkloadKeeper {
    requests: Option<mpsc::Sender<Request>>,
}

impl WorkloadKeeper {
    pub(crate) fn new(runtime: impl Fn() -> Option<BackgroundRuntime> + Send + 'static) -> Self {
        let (requests, inbox) = mpsc::channel::<Request>();
        let spawned = std::thread::Builder::new()
            .name("live-workload".to_owned())
            .spawn(move || {
                let mut guard: Option<WorkloadGuard> = None;
                while let Ok(request) = inbox.recv() {
                    match request {
                        Request::Hold(true) => {
                            if guard.is_none() {
                                if let Some(bg) = runtime() {
                                    let caps =
                                        ResourceCaps::NETWORK_IO.union(ResourceCaps::VIDEO_SURFACE);
                                    guard = Some(bg.acquire(WorkloadSpec::new(
                                        "live",
                                        "Transmissão ao vivo",
                                        caps,
                                    )));
                                }
                            }
                        }
                        Request::Hold(false) => guard = None,
                        #[cfg(test)]
                        Request::Settle(done) => {
                            let _ = done.send(());
                        }
                    }
                }
            });
        match spawned {
            Ok(_) => Self {
                requests: Some(requests),
            },
            Err(e) => {
                log::warn!(target: "live", "a thread do trabalho de fundo não nasceu: {e}");
                Self { requests: None }
            }
        }
    }

    /// Pede que o trabalho de fundo fique seguro (`true`) ou solto (`false`). Não espera.
    pub(crate) fn hold(&self, hold: bool) {
        let Some(requests) = &self.requests else {
            return;
        };
        if requests.send(Request::Hold(hold)).is_err() {
            log::warn!(target: "live", "o trabalho de fundo da transmissão ficou sem dono");
        }
    }

    #[cfg(test)]
    fn settle(&self) {
        let (done, back) = mpsc::channel();
        if let Some(requests) = &self.requests {
            if requests.send(Request::Settle(done)).is_ok() {
                let _ = back.recv_timeout(Duration::from_secs(5));
            }
        }
    }
}

pub(crate) fn service_of(app: &AppHandle) -> Option<Arc<LiveService>> {
    app.try_state::<Arc<LiveService>>()
        .map(|s| Arc::clone(s.inner()))
}

/// Monta o serviço da transmissão e o põe no estado do app. Só se chama onde o `Alvanista` já
/// está no estado: o serviço o alcança por ele.
pub(crate) fn install(app: &AppHandle) {
    let for_runtime = app.clone();
    let keeper = WorkloadKeeper::new(move || {
        for_runtime
            .try_state::<BackgroundRuntime>()
            .map(|bg| bg.inner().clone())
    });
    let for_change = app.clone();
    // Roda dentro do laço do condutor: não espera, não chama o serviço de volta, não toca o
    // `BackgroundRuntime` (o observador dele pode esperar a thread principal, que na saída do app
    // espera este laço) e não entra em pânico (um pânico aqui mataria o laço em silêncio).
    let on_change: Arc<dyn Fn(View) + Send + Sync> = Arc::new(move |view: View| {
        keeper.hold(holds_background_workload(&view.phase));
        let dto = dto_from(&view);
        crate::live_seats::notify_live_phase(&for_change, dto.phase == LivePhase::Live);
        if let Err(e) = for_change.emit(LIVE_STATE_EVENT, dto) {
            log::warn!(target: "live", "não avisou a interface da mudança: {e}");
        }
    });
    let service = LiveService::new(
        Arc::new(app.clone()),
        Arc::new(GameSession::new(app.clone())),
        Box::new(RealMedia::default()),
        Timing::product(),
        on_change,
    );
    app.manage(service);

    // A renovação do perfil feita quando o app abre emite este evento: refaz a leitura dos fatos.
    // Conexão e desconexão não o emitem; chegam por `notify_account_changed`, e a preferência de
    // check-in automático por `notify_gamelog_prefs_changed`. Reler os fatos não emite este
    // evento, então não há laço.
    let for_account = app.clone();
    app.listen(alvanista::STATUS_EVENT, move |_| {
        let app = for_account.clone();
        tauri::async_runtime::spawn(async move {
            if let Some(service) = service_of(&app) {
                service.refresh().await;
            }
        });
    });
}

/// O estado atual da transmissão. Com `refresh`, relê antes os fatos (o painel faz isso ao
/// abrir). A leitura não espera a resposta do servidor sobre o plano: o estado devolvido pode
/// ainda ser o de antes dela, e o seguinte chega por `LIVE_STATE_EVENT`. Quem chama se inscreve
/// no evento antes de chamar.
#[tauri::command]
pub async fn live_state(app: AppHandle, refresh: Option<bool>) -> Result<LiveStateDto, String> {
    let Some(service) = service_of(&app) else {
        return Ok(unavailable());
    };
    if refresh == Some(true) {
        service.refresh().await;
    }
    Ok(dto_from(&service.view()))
}

/// Aperta "Transmitir". Relê os fatos antes, para começar com os do momento do clique.
#[tauri::command]
pub async fn live_start(app: AppHandle) -> Result<(), String> {
    let Some(service) = service_of(&app) else {
        return Ok(());
    };
    service.refresh().await;
    service.press_start().await;
    Ok(())
}

/// Aperta "Encerrar".
#[tauri::command]
pub async fn live_end(app: AppHandle) -> Result<(), String> {
    if let Some(service) = service_of(&app) {
        service.press_end().await;
    }
    Ok(())
}

/// Abre a página pública da transmissão no navegador, só pelo caminho que recusa endereço fora
/// do site do Alvanista.
#[tauri::command]
pub async fn live_open_page(app: AppHandle) -> Result<(), String> {
    let url = service_of(&app)
        .and_then(|service| service.view().watch_url)
        .ok_or_else(|| "failed".to_owned())?;
    alvanista::open_in_browser(&url).map_err(|_| "failed".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Condvar, Mutex};
    use std::time::Instant;

    fn view(phase: Phase) -> View {
        View {
            phase,
            unlimited: false,
            max_seconds: None,
            daily_seconds_left: None,
            started_at: None,
            ends_at: None,
            viewers: 0,
            watch_url: None,
        }
    }

    fn utc(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .expect("hora de teste")
            .with_timezone(&Utc)
    }

    fn name_of(value: impl Serialize) -> String {
        match serde_json::to_value(value).expect("serializa") {
            Value::String(s) => s,
            other => panic!("esperava texto, veio {other}"),
        }
    }

    #[test]
    fn the_dto_carries_every_phase_block_and_end() {
        let phases = [
            (Phase::Unavailable, "unavailable"),
            (Phase::Ready, "ready"),
            (Phase::Starting, "starting"),
            (Phase::AwaitingVideo, "awaitingVideo"),
            (Phase::Live, "live"),
            (Phase::Reconnecting, "reconnecting"),
        ];
        for (phase, name) in phases {
            let dto = dto_from(&view(phase));
            assert_eq!(name_of(dto.phase), name);
            assert!(dto.block.is_none() && dto.end.is_none());
        }

        let blocks = [
            (Block::NeedsAuth, "needsAuth"),
            (Block::AutoCheckinOff, "autoCheckinOff"),
            (Block::GpuGame, "gpuGame"),
            (Block::NoFfmpeg, "noFfmpeg"),
            (Block::NoCatalogGame, "noCatalogGame"),
            (Block::Paused, "paused"),
            (Block::DailyLimit { resets_at: None }, "dailyLimit"),
            (Block::Budget { resets_at: None }, "budget"),
            (Block::Tier, "tier"),
            (Block::VisibilityPrivate, "visibilityPrivate"),
            (Block::NoSession, "noSession"),
            (Block::Capacity, "capacity"),
            (Block::Unreachable, "unreachable"),
        ];
        for (block, name) in blocks {
            let dto = dto_from(&view(Phase::Blocked(block)));
            assert_eq!(name_of(dto.phase), "blocked");
            assert_eq!(name_of(dto.block.expect("bloqueio")), name);
            assert!(dto.end.is_none());
        }

        let ends = [
            (EndCause::Server(EndReason::Host), "host"),
            (EndCause::Server(EndReason::SessionEnded), "sessionEnded"),
            (EndCause::Server(EndReason::TimeLimit), "timeLimit"),
            (EndCause::Server(EndReason::BudgetLimit), "budgetLimit"),
            (EndCause::Server(EndReason::BitrateLimit), "bitrateLimit"),
            (EndCause::Server(EndReason::SignalLost), "signalLost"),
            (EndCause::Server(EndReason::NeverStarted), "neverStarted"),
            (EndCause::Server(EndReason::NodeLost), "nodeLost"),
            (EndCause::Server(EndReason::Admin), "admin"),
            (EndCause::Server(EndReason::Other), "other"),
            (EndCause::EncoderStopped, "encoderStopped"),
            (EndCause::GpuGame, "gpuGame"),
            (EndCause::ConnectionLost, "connectionLost"),
            (EndCause::MediaClosed, "mediaClosed"),
            (EndCause::StartFailed, "startFailed"),
            (EndCause::AuthEnded, "authEnded"),
            (EndCause::BackgroundTimeout, "backgroundTimeout"),
        ];
        for (cause, name) in ends {
            let dto = dto_from(&view(Phase::Ended(cause)));
            assert_eq!(name_of(dto.phase), "ended");
            assert_eq!(name_of(dto.end.expect("motivo")), name);
            assert!(dto.block.is_none());
        }
    }

    /// O site de produção, fixo: os testes do DTO não leem `REEMU_ALVANISTA_BASE`.
    const SITE: &str = "https://www.alvanista.com";

    #[test]
    fn the_dto_has_no_url_and_no_secret() {
        let mut on_air = view(Phase::Live);
        on_air.watch_url = Some("https://www.alvanista.com/watch/abc?token=segredo".to_owned());
        on_air.started_at = Some(utc("2026-12-06T16:00:00Z"));
        on_air.viewers = 3;
        let dto = dto_from_against(&on_air, SITE);
        assert!(dto.can_open_page);
        let json = serde_json::to_string(&dto).expect("serializa");
        for forbidden in ["http", "watch", "token", "ingest"] {
            assert!(
                !json.contains(forbidden),
                "o DTO não pode conter {forbidden}"
            );
        }
        assert!(!dto_from_against(&view(Phase::Live), SITE).can_open_page);
    }

    #[test]
    fn the_page_is_offered_only_when_the_command_would_open_it() {
        let offered = |url: Option<&str>, site: &str| {
            let mut on_air = view(Phase::Live);
            on_air.watch_url = url.map(str::to_owned);
            dto_from_against(&on_air, site).can_open_page
        };
        let page = "https://www.alvanista.com/live/22222222-2222-2222-2222-222222222222";
        assert!(offered(Some(page), SITE));
        assert!(!offered(
            Some("https://evil.example/live/22222222-2222-2222-2222-222222222222"),
            SITE
        ));
        assert!(!offered(None, SITE));

        // O critério segue o site dado, que é o mesmo que `live_open_page` confere.
        let local = "http://127.0.0.1:3000";
        assert!(offered(
            Some("http://127.0.0.1:3000/live/22222222-2222-2222-2222-222222222222"),
            local
        ));
        assert!(!offered(Some(page), local));
    }

    #[test]
    fn times_leave_as_rfc3339_utc() {
        let mut on_air = view(Phase::Live);
        on_air.ends_at = Some(utc("2026-12-06T17:03:05Z"));
        on_air.started_at = Some(utc("2026-12-06T16:03:05Z"));
        let dto = dto_from(&on_air);
        assert_eq!(dto.ends_at.as_deref(), Some("2026-12-06T17:03:05Z"));
        assert_eq!(dto.started_at.as_deref(), Some("2026-12-06T16:03:05Z"));
    }

    #[test]
    fn resets_at_exists_only_for_daily_limit_and_budget() {
        let at = Some(utc("2026-12-07T03:00:00Z"));
        let with_reset = [
            Block::DailyLimit { resets_at: at },
            Block::Budget { resets_at: at },
        ];
        for block in with_reset {
            let dto = dto_from(&view(Phase::Blocked(block)));
            assert_eq!(dto.resets_at.as_deref(), Some("2026-12-07T03:00:00Z"));
        }
        let without = [
            Block::NeedsAuth,
            Block::AutoCheckinOff,
            Block::GpuGame,
            Block::NoFfmpeg,
            Block::NoCatalogGame,
            Block::Paused,
            Block::Tier,
            Block::VisibilityPrivate,
            Block::NoSession,
            Block::Capacity,
            Block::Unreachable,
        ];
        for block in without {
            let dto = dto_from(&view(Phase::Blocked(block)));
            assert!(dto.resets_at.is_none());
        }
        assert!(dto_from(&view(Phase::Live)).resets_at.is_none());
    }

    /// Uma porta que o observador do `BackgroundRuntime` atravessa, ou fica parado nela.
    #[derive(Clone)]
    struct Gate(Arc<(Mutex<bool>, Condvar)>);

    impl Gate {
        fn new(open: bool) -> Self {
            Self(Arc::new((Mutex::new(open), Condvar::new())))
        }
        fn set(&self, open: bool) {
            *self.0 .0.lock().unwrap() = open;
            self.0 .1.notify_all();
        }
        /// Espera a porta abrir, com teto, para um teste que falha não ficar parado.
        fn pass(&self) {
            let open = self.0 .0.lock().unwrap();
            let _ = self
                .0
                 .1
                .wait_timeout_while(open, Duration::from_secs(10), |open| !*open)
                .unwrap();
        }
    }

    fn wait_for(limit: Duration, mut condition: impl FnMut() -> bool) -> bool {
        let until = Instant::now() + limit;
        while Instant::now() < until {
            if condition() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        condition()
    }

    fn live_workloads(runtime: &BackgroundRuntime) -> usize {
        runtime
            .status()
            .workloads
            .iter()
            .filter(|w| w.kind == "live")
            .count()
    }

    /// Um `BackgroundRuntime` de verdade cujo observador conta as chamadas e passa pela porta.
    fn observed(gate: &Gate) -> (BackgroundRuntime, Arc<AtomicUsize>, Arc<WorkloadKeeper>) {
        let runtime = BackgroundRuntime::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let (g, c) = (gate.clone(), Arc::clone(&calls));
        runtime.set_observer(Arc::new(move |_| {
            c.fetch_add(1, Ordering::SeqCst);
            g.pass();
        }));
        let handle = runtime.clone();
        let keeper = Arc::new(WorkloadKeeper::new(move || Some(handle.clone())));
        (runtime, calls, keeper)
    }

    /// Pede em outra thread e diz se o pedido voltou enquanto o observador estava parado.
    fn request_while_parked(
        keeper: &Arc<WorkloadKeeper>,
        hold: bool,
        calls: &Arc<AtomicUsize>,
        entered: usize,
        gate: &Gate,
    ) -> bool {
        let returned = Arc::new(AtomicBool::new(false));
        let (k, r) = (Arc::clone(keeper), Arc::clone(&returned));
        let asker = std::thread::spawn(move || {
            k.hold(hold);
            r.store(true, Ordering::SeqCst);
        });
        let parked = wait_for(Duration::from_secs(5), || {
            calls.load(Ordering::SeqCst) >= entered
        });
        let came_back = wait_for(Duration::from_secs(2), || returned.load(Ordering::SeqCst));
        gate.set(true);
        asker.join().unwrap();
        assert!(parked, "o observador devia ter sido chamado");
        came_back
    }

    #[test]
    fn asking_for_the_background_workload_never_waits_for_the_observer() {
        let gate = Gate::new(false);
        let (runtime, calls, keeper) = observed(&gate);
        let came_back = request_while_parked(&keeper, true, &calls, 1, &gate);
        assert!(came_back, "o pedido esperou o observador");
        assert!(wait_for(Duration::from_secs(5), || live_workloads(
            &runtime
        ) == 1));
    }

    #[test]
    fn releasing_the_background_workload_never_waits_for_the_observer() {
        let gate = Gate::new(true);
        let (runtime, calls, keeper) = observed(&gate);
        keeper.hold(true);
        assert!(wait_for(Duration::from_secs(5), || live_workloads(
            &runtime
        ) == 1));
        assert!(wait_for(Duration::from_secs(5), || calls
            .load(Ordering::SeqCst)
            == 1));
        gate.set(false);
        let came_back = request_while_parked(&keeper, false, &calls, 2, &gate);
        assert!(came_back, "a soltura esperou o observador");
        assert!(wait_for(Duration::from_secs(5), || live_workloads(
            &runtime
        ) == 0));
    }

    #[test]
    fn the_background_workload_follows_the_last_request() {
        let gate = Gate::new(true);
        let (runtime, calls, keeper) = observed(&gate);
        for hold in [true, false, true, true] {
            keeper.hold(hold);
        }
        keeper.settle();
        assert!(wait_for(Duration::from_secs(5), || {
            calls.load(Ordering::SeqCst) == 3 && live_workloads(&runtime) == 1
        }));
        keeper.hold(true);
        keeper.settle();
        assert_eq!(live_workloads(&runtime), 1, "um guarda só");
        assert_eq!(
            calls.load(Ordering::SeqCst),
            3,
            "o segundo pedido não adquire"
        );
    }

    #[test]
    fn only_the_on_air_phases_hold_the_background_workload() {
        let holding = [
            Phase::Starting,
            Phase::AwaitingVideo,
            Phase::Live,
            Phase::Reconnecting,
        ];
        for phase in holding {
            assert!(holds_background_workload(&phase), "{phase:?} segura");
        }
        let free = [
            Phase::Unavailable,
            Phase::Blocked(Block::Tier),
            Phase::Ready,
            Phase::Ended(EndCause::StartFailed),
        ];
        for phase in free {
            assert!(!holds_background_workload(&phase), "{phase:?} solta");
        }
    }
}
