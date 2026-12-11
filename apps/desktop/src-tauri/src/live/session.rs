//! O condutor da transmissão ao vivo: dá vida à máquina de `machine`. Executa cada efeito que
//! ela pede (as chamadas ao servidor, a mídia, a sessão de jogo), devolve os resultados como
//! entradas e atende os comandos da interface. Os comandos do Tauri e o ciclo de vida do app o
//! montam por cima.
//!
//! O desenho do laço:
//!
//! - Uma tarefa só (`Conductor::run`) é dona da `Machine`, da `MediaPort` e da tentativa em
//!   curso. Ela espera, num único `select`, um comando, a resposta de uma chamada ao servidor, a
//!   volta da chamada de mídia em andamento e o relógio (`Timing::tick`, que escoa os eventos da
//!   mídia e manda `Tick` quando `next_wake` venceu). Fora dela só há a cópia da vista que
//!   `LiveService::view` lê, posta ali depois de cada entrada.
//! - Cada tentativa de começar é uma geração, com o seu `Cancel`. As chamadas ao servidor correm
//!   em tarefas próprias, marcadas com a geração, e voltam por um canal. Quando a tentativa acaba,
//!   as dela são abortadas, o `Cancel` dispara, e nada que ainda chegue dela vai para a máquina. A
//!   resposta do `allowance` não é de tentativa nenhuma e sempre é entregue. Toda chamada devolve
//!   exatamente uma entrada: a tarefa leva uma resposta de erro que sai sozinha se ela morrer ou
//!   passar do teto (`CALL_CEILING`).
//! - A chamada de mídia em andamento (uma por vez; a seguinte espera numa fila) vive no próprio
//!   laço e é consultada no mesmo `select` que o resto. Enquanto ela anda, os eventos da mídia
//!   esperam na fila dela, e os comandos, o relógio e as respostas do servidor seguem atendidos.
//! - Quando uma tentativa acaba, a troca de publicador em andamento é largada na hora, antes de
//!   qualquer espera. A partida da mídia nunca é largada: o `live/end` (limitado pelo orçamento) e
//!   a volta da partida cancelada (sem teto; se demorar, um aviso no log e a espera continua) são
//!   esperados juntos, e só depois a mídia para. Esse fim corre dentro do laço: nenhum comando
//!   seguinte é atendido antes dele, e quem pediu (encerrar, descarregar o jogo, fechar o app) só
//!   tem a resposta depois dele. Por isso a parada da mídia é local e o DELETE do recurso WHIP
//!   segue sozinho, sem ser esperado; só a saída do app o espera, porque depois dela o processo
//!   acaba.
//! - Nada guarda acesso exclusivo à `Pipeline` enquanto um fim espera: a troca leva a `Pipeline`
//!   emprestada e a devolve ao ser largada.
//! - `refresh` lê os fatos no contexto de quem chama e só então os manda ao laço: um `/me` lento
//!   nunca segura um encerramento. A ordem vem de um contador: `refresh` tira um número antes de
//!   ler qualquer fato, e o laço, quando atende o descarregar do jogo ou o fechar do app, tira um
//!   número novo para si. O laço guarda o número mais alto que já valeu e descarta os fatos com
//!   número menor (quem pediu tem a resposta do mesmo jeito; a máquina não vê nada). Assim uma
//!   leitura que começou antes de o jogo fechar, ou antes de uma leitura mais nova, nunca reabre
//!   o portão, no ar ou fora dele.
//!
//! A credencial de envio (`Ingest`) só atravessa o condutor a caminho da mídia: nada aqui a
//! registra, e nada que a guarde deriva `Debug`.

use std::collections::VecDeque;
use std::future::Future;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::pin::Pin;
#[cfg(test)]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use chrono::{DateTime, TimeDelta, Utc};
use live_feed::{FeedError, FeedParams};
use log::{debug, info, warn};
use tauri::async_runtime::JoinHandle;
use tauri::Manager;
use tokio::sync::{mpsc, oneshot};
use tokio::time::MissedTickBehavior;

use super::api::{self, Ingest, Refusal};
use super::dev::stats_line;
use super::machine::{
    Effect, Facts, Input, Machine, MediaProblem, Notice, Now, SessionProblem, View,
    FIRST_CONNECTION, RENEW_BEFORE,
};
use super::pipeline::{Cancel, Pipeline, PipelineConfig, PipelineError, PipelineEvent};
use crate::alvanista::config::{SCOPE_GAMELOG, SCOPE_LIVE};
use crate::alvanista::Alvanista;
use crate::gamelog::{GamelogState, LiveSessionFacts};

/// O teto de uma chamada ao servidor, da sincronização da sessão de jogo e de uma troca de
/// publicador. O cliente do Alvanista dá 15 s a cada pedido, mas uma chamada pode somar o pedido,
/// a renovação do par e a repetição, e a leitura do chaveiro não tem prazo. Passado o teto, a
/// chamada volta como falha.
const CALL_CEILING: Duration = Duration::from_secs(60);

/// Um futuro que pode ir para outra thread. O app não usa a crate `futures`.
pub(crate) type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A mídia da transmissão: a `Pipeline` de verdade (`RealMedia`) ou uma de mentira nos testes.
///
/// `start` e `swap` devolvem futuros que não prendem a porta, para o condutor consultá-los no
/// mesmo `select` em que atende o resto. O de `start` nunca é largado: quem desiste dispara o
/// `Cancel` e espera a volta. O de `swap` pode ser largado a qualquer momento. `stop` não faz
/// nada quando não há transmissão, e pode ser chamado de novo.
pub(crate) trait MediaPort: Send {
    fn start(
        &mut self,
        ingest: Ingest,
        ffmpeg: PathBuf,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<(), MediaProblem>>;
    fn swap(&mut self, ingest: Ingest) -> BoxFuture<'static, Result<(), MediaProblem>>;
    fn stop(&mut self, wait_delete: bool) -> BoxFuture<'_, ()>;
    fn try_event(&mut self) -> Option<PipelineEvent>;
}

/// A sessão de jogo e a máquina onde ela roda: a de verdade (`GameSession`) ou uma de mentira.
pub(crate) trait SessionPort: Send + Sync {
    fn facts(&self) -> LiveSessionFacts;
    /// Sincroniza a sessão de jogo e lê o `session_id` do cartão.
    fn ensure_card(&self) -> BoxFuture<'_, Result<i64, SessionProblem>>;
    /// O jogo desenha pela placa de vídeo.
    fn gpu_game(&self) -> bool;
    /// O FFmpeg com os dois codecs; `None` sem FFmpeg ou sem um deles.
    fn encoder(&self) -> BoxFuture<'_, Option<PathBuf>>;
    /// Avisa a pessoa, fora da janela. Não espera nada: o condutor a chama no meio do laço.
    fn notify(&self, notice: Notice);
}

/// Como o condutor alcança a conta do Alvanista.
pub(crate) trait AlvaPort: Send + Sync {
    fn alva(&self) -> &Alvanista;
}

impl AlvaPort for Arc<Alvanista> {
    fn alva(&self) -> &Alvanista {
        self
    }
}

impl AlvaPort for tauri::AppHandle {
    /// Pressupõe o `Alvanista` no estado do app: quem monta o serviço só o faz no ramo em que ele
    /// foi guardado (o que tem SQLite).
    fn alva(&self) -> &Alvanista {
        self.state::<Alvanista>().inner()
    }
}

/// Os tempos do condutor.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Timing {
    /// O ritmo do relógio: escoa os eventos da mídia e confere `next_wake`.
    pub tick: Duration,
    /// O orçamento do `live/end` de um encerramento.
    pub end_budget: Duration,
    /// Quanto vale a leitura da permissão do plano (`/me`).
    pub me_max_age: Duration,
    /// O orçamento do `live/end` quando o app está fechando.
    pub exit_end_budget: Duration,
    /// Quanto a volta da partida cancelada demora antes de virar um aviso no log. A espera não
    /// tem teto: passado este tempo, ela continua.
    pub start_back_warning: Duration,
}

impl Timing {
    pub(crate) const fn product() -> Self {
        Self {
            tick: Duration::from_millis(250),
            end_budget: Duration::from_secs(6),
            me_max_age: Duration::from_secs(5 * 60),
            exit_end_budget: Duration::from_secs(2),
            start_back_warning: Duration::from_secs(3),
        }
    }
}

/// A transmissão como a interface a usa. O laço do condutor vive enquanto houver um
/// `Arc<LiveService>`.
pub struct LiveService {
    commands: mpsc::UnboundedSender<Command>,
    shared: Arc<Shared>,
    alva: Arc<dyn AlvaPort>,
    session: Arc<dyn SessionPort>,
    timing: Timing,
}

impl LiveService {
    pub(crate) fn new(
        alva: Arc<dyn AlvaPort>,
        session: Arc<dyn SessionPort>,
        media: Box<dyn MediaPort>,
        timing: Timing,
        on_change: Arc<dyn Fn(View) + Send + Sync>,
    ) -> Arc<LiveService> {
        let machine = Machine::new();
        let shared = Arc::new(Shared {
            view: Mutex::new(machine.view()),
            order: AtomicU64::new(0),
            #[cfg(test)]
            ahead: Mutex::new(Duration::ZERO),
            #[cfg(test)]
            in_flight: AtomicUsize::new(0),
        });
        let (commands, command_rx) = mpsc::unbounded_channel();
        let (replies, answers) = mpsc::unbounded_channel();
        let conductor = Conductor {
            machine,
            media,
            session: Arc::clone(&session),
            alva: Arc::clone(&alva),
            shared: Arc::clone(&shared),
            on_change,
            timing,
            commands: command_rx,
            answers,
            replies,
            attempt: None,
            generations: 0,
            free_calls: Vec::new(),
            media_call: None,
            media_queue: VecDeque::new(),
            encoder: None,
            facts_floor: 0,
        };
        tauri::async_runtime::spawn(conductor.run());
        Arc::new(LiveService {
            commands,
            shared,
            alva,
            session,
            timing,
        })
    }

    /// Relê os fatos (a sessão de jogo, a permissão do plano, as permissões da conta, a placa
    /// de vídeo e o FFmpeg) e os entrega à máquina. Volta depois de o laço tê-los tratado, sem
    /// esperar a resposta do `allowance` que eles disparem. Fatos lidos antes de outros mais
    /// novos, ou antes de o laço atender o descarregar do jogo ou o fechar do app, são
    /// descartados: a máquina não os vê.
    pub(crate) async fn refresh(&self) {
        // O número sai antes de qualquer leitura.
        let order = self.shared.next_order();
        let (facts, encoder) = self.read_facts().await;
        self.send(|done| Command::Facts {
            order,
            facts,
            encoder,
            done,
        })
        .await;
    }

    pub(crate) async fn press_start(&self) {
        self.press(Input::StartPressed, self.timing.end_budget)
            .await;
    }

    /// Volta depois de o `live/end` ter sido tentado e a mídia parada, sem esperar o servidor de
    /// mídia apagar a sessão.
    pub(crate) async fn press_end(&self) {
        self.press(Input::EndPressed, self.timing.end_budget).await;
    }

    /// Volta depois de o `live/end` ter sido tentado e a mídia parada.
    pub(crate) async fn game_unloaded(&self) {
        self.press(Input::GameUnloaded, self.timing.end_budget)
            .await;
    }

    /// O app está fechando: o `live/end` tem o orçamento curto de saída, e a mídia para depois
    /// dele, esperando o DELETE. Quem chama põe um teto em volta.
    pub(crate) async fn app_exiting(&self) {
        self.press(Input::AppExiting, self.timing.exit_end_budget)
            .await;
    }

    /// A janela foi para a bandeja (`true`) ou voltou (`false`). Não espera: o canal é ordenado,
    /// então duas chamadas seguidas chegam à máquina na ordem em que foram feitas.
    pub(crate) fn set_background(&self, hidden: bool) {
        let (done, _) = oneshot::channel();
        let _ = self.commands.send(Command::Press {
            input: Input::Background(hidden),
            end_budget: self.timing.end_budget,
            done,
        });
    }

    /// A vista atual da máquina.
    pub(crate) fn view(&self) -> View {
        lock(&self.shared.view).clone()
    }

    async fn press(&self, input: Input, end_budget: Duration) {
        self.send(|done| Command::Press {
            input,
            end_budget,
            done,
        })
        .await;
    }

    /// Manda um comando e espera o laço atendê-lo. Sem laço, volta na hora.
    async fn send(&self, command: impl FnOnce(Done) -> Command) {
        let (done, answered) = oneshot::channel();
        if self.commands.send(command(done)).is_ok() {
            let _ = answered.await;
        }
    }

    /// Os fatos, lidos aqui e não no laço. Fora de jogo o cartão nem aparece: nada mais é lido.
    async fn read_facts(&self) -> (Facts, Option<PathBuf>) {
        let session = self.session.facts();
        if !session.in_game {
            let facts = Facts {
                in_game: false,
                entitlement: None,
                scope_live: false,
                scope_gamelog: false,
                auto_checkin: session.auto_checkin,
                visibility_private: session.visibility_private,
                gpu_game: false,
                ffmpeg_ok: false,
                catalog_game: session.catalog_game,
            };
            return (facts, None);
        }
        let gpu_game = self.session.gpu_game();
        let encoder = self.session.encoder().await;
        let alva = self.alva.alva();
        let entitlement = alva.live_entitlement(self.timing.me_max_age).await;
        let scope_live = alva.has_scope(SCOPE_LIVE).await;
        let scope_gamelog = alva.has_scope(SCOPE_GAMELOG).await;
        let facts = Facts {
            in_game: true,
            entitlement,
            scope_live,
            scope_gamelog,
            auto_checkin: session.auto_checkin,
            visibility_private: session.visibility_private,
            gpu_game,
            ffmpeg_ok: encoder.is_some(),
            catalog_game: session.catalog_game,
        };
        (facts, encoder)
    }

    /// Só nos testes: adianta o relógio do condutor.
    #[cfg(test)]
    fn advance_clock(&self, by: Duration) {
        *lock(&self.shared.ahead) += by;
    }

    /// Só nos testes: volta quando todo comando mandado antes foi atendido e toda chamada ao
    /// servidor que o laço fez já voltou e foi tratada.
    #[cfg(test)]
    async fn quiet(&self) {
        loop {
            while self.shared.in_flight.load(Ordering::SeqCst) > 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            self.send(Command::Barrier).await;
            if self.shared.in_flight.load(Ordering::SeqCst) == 0 {
                return;
            }
        }
    }
}

/// O que o laço divide com o `LiveService`.
struct Shared {
    /// A vista da máquina depois da última entrada.
    view: Mutex<View>,
    /// O contador que ordena os fatos: `refresh` tira um número antes de ler, e o laço tira um
    /// ao atender o descarregar do jogo ou o fechar do app.
    order: AtomicU64,
    /// Só nos testes: quanto o relógio do condutor está adiantado.
    #[cfg(test)]
    ahead: Mutex<Duration>,
    /// Só nos testes: chamadas ao servidor cuja resposta o laço ainda não tratou.
    #[cfg(test)]
    in_flight: AtomicUsize,
}

impl Shared {
    /// O próximo número da ordem dos fatos; o primeiro é 1.
    fn next_order(&self) -> u64 {
        self.order.fetch_add(1, Ordering::SeqCst) + 1
    }

    fn now(&self) -> Now {
        let ahead = self.ahead();
        Now {
            mono: Instant::now() + ahead,
            utc: Utc::now() + TimeDelta::from_std(ahead).unwrap_or(TimeDelta::zero()),
        }
    }

    #[cfg(not(test))]
    fn ahead(&self) -> Duration {
        Duration::ZERO
    }

    #[cfg(test)]
    fn ahead(&self) -> Duration {
        *lock(&self.ahead)
    }
}

/// A resposta de um comando.
type Done = oneshot::Sender<()>;

/// O que a interface pede ao laço. Sem `Debug`: as entradas não têm.
enum Command {
    /// Os fatos relidos, com o FFmpeg que a mídia vai usar e o número tirado antes da leitura.
    Facts {
        order: u64,
        facts: Facts,
        encoder: Option<PathBuf>,
        done: Done,
    },
    /// Um botão, o descarregar do jogo ou o fechar do app. `end_budget` limita o `live/end` que
    /// a entrada pedir.
    Press {
        input: Input,
        end_budget: Duration,
        done: Done,
    },
    /// Só nos testes: responde quando tudo o que veio antes foi atendido.
    #[cfg(test)]
    Barrier(Done),
}

/// O resultado de uma chamada ao servidor. Sem geração: vale sempre (o `allowance`).
struct Answer {
    generation: Option<u64>,
    input: Input,
}

/// O lado da tarefa de uma chamada ao servidor. Se a tarefa acaba sem responder (pânico,
/// aborto, teto vencido), a resposta de erro sai quando ela é solta.
struct Reply {
    tx: mpsc::UnboundedSender<Answer>,
    generation: Option<u64>,
    fallback: Option<Input>,
}

impl Reply {
    fn send(mut self, input: Input) {
        self.fallback = None;
        let _ = self.tx.send(Answer {
            generation: self.generation,
            input,
        });
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        if let Some(input) = self.fallback.take() {
            let _ = self.tx.send(Answer {
                generation: self.generation,
                input,
            });
        }
    }
}

/// Uma tentativa de começar: a geração, o pedido de cancelamento da partida e as chamadas ao
/// servidor dela que podem estar a caminho.
struct Attempt {
    generation: u64,
    cancel: Cancel,
    calls: Vec<JoinHandle<()>>,
}

/// Um pedido à mídia que espera a vez. Sem `Debug`: leva a credencial.
enum MediaJob {
    Start(Ingest),
    Swap(Ingest),
}

/// A chamada de mídia em andamento.
struct MediaCall {
    generation: u64,
    /// A partida (nunca largada) ou a troca (largada num fim).
    starting: bool,
    /// O cancelamento da partida.
    cancel: Option<Cancel>,
    future: Guarded,
}

/// O futuro de uma chamada de mídia, com o pânico virando `MediaProblem::Failed`: a máquina
/// recebe a volta mesmo assim.
struct Guarded(Option<BoxFuture<'static, Result<(), MediaProblem>>>);

impl Future for Guarded {
    type Output = Result<(), MediaProblem>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let Some(future) = self.0.as_mut() else {
            return Poll::Ready(Err(MediaProblem::Failed));
        };
        match catch_unwind(AssertUnwindSafe(|| future.as_mut().poll(cx))) {
            Ok(Poll::Pending) => Poll::Pending,
            Ok(Poll::Ready(result)) => {
                self.0 = None;
                Poll::Ready(result)
            }
            Err(_) => {
                warn!(target: "live", "a chamada de mídia entrou em pânico");
                self.0 = None;
                Poll::Ready(Err(MediaProblem::Failed))
            }
        }
    }
}

/// O que acordou o laço.
enum Wake {
    Command(Option<Command>),
    Answer(Answer),
    Media(Result<(), MediaProblem>),
    Tick,
}

/// O laço do condutor. Ver a documentação do módulo.
struct Conductor {
    machine: Machine,
    media: Box<dyn MediaPort>,
    session: Arc<dyn SessionPort>,
    alva: Arc<dyn AlvaPort>,
    shared: Arc<Shared>,
    on_change: Arc<dyn Fn(View) + Send + Sync>,
    timing: Timing,
    commands: mpsc::UnboundedReceiver<Command>,
    answers: mpsc::UnboundedReceiver<Answer>,
    /// O lado que as chamadas ao servidor levam. Guardado aqui, o canal nunca fecha.
    replies: mpsc::UnboundedSender<Answer>,
    attempt: Option<Attempt>,
    /// A última geração dada; a primeira tentativa é a 1.
    generations: u64,
    /// As chamadas que não são de tentativa nenhuma (o `allowance`).
    free_calls: Vec<JoinHandle<()>>,
    media_call: Option<MediaCall>,
    media_queue: VecDeque<(u64, MediaJob)>,
    /// O FFmpeg dos últimos fatos.
    encoder: Option<PathBuf>,
    /// O número mais alto que já valeu: fatos com número menor foram lidos antes dele.
    facts_floor: u64,
}

impl Conductor {
    async fn run(mut self) {
        let mut ticker = tokio::time::interval(self.timing.tick);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            let wake = tokio::select! {
                biased;
                command = self.commands.recv() => Wake::Command(command),
                Some(answer) = self.answers.recv() => Wake::Answer(answer),
                result = media_returns(&mut self.media_call) => Wake::Media(result),
                _ = ticker.tick() => Wake::Tick,
            };
            match wake {
                Wake::Command(None) => break,
                Wake::Command(Some(command)) => self.command(command).await,
                Wake::Answer(answer) => self.answer(answer).await,
                Wake::Media(result) => self.media_returned(result).await,
                Wake::Tick => self.tick().await,
            }
        }
        self.shutdown().await;
    }

    async fn command(&mut self, command: Command) {
        match command {
            Command::Facts {
                order,
                facts,
                encoder,
                done,
            } => {
                if order < self.facts_floor {
                    debug!(
                        target: "live",
                        "fatos lidos antes de uma entrada mais nova descartados"
                    );
                } else {
                    self.facts_floor = order;
                    self.encoder = encoder;
                    let budget = self.timing.end_budget;
                    self.apply(Input::Facts(facts), budget).await;
                }
                let _ = done.send(());
            }
            Command::Press {
                input,
                end_budget,
                done,
            } => {
                // O número é tirado aqui, no atendimento, e não por quem pediu: cai também o
                // `refresh` que começou a ler entre o pedido e o atendimento.
                if matches!(input, Input::GameUnloaded | Input::AppExiting) {
                    self.facts_floor = self.shared.next_order();
                }
                self.apply(input, end_budget).await;
                let _ = done.send(());
            }
            #[cfg(test)]
            Command::Barrier(done) => {
                let _ = done.send(());
            }
        }
    }

    async fn answer(&mut self, answer: Answer) {
        #[cfg(test)]
        self.shared.in_flight.fetch_sub(1, Ordering::SeqCst);
        if !self.is_current(answer.generation) {
            debug!(target: "live", "resposta de uma tentativa que já acabou descartada");
            return;
        }
        note(&answer.input, self.shared.now().utc);
        let budget = self.timing.end_budget;
        self.apply(answer.input, budget).await;
    }

    async fn media_returned(&mut self, result: Result<(), MediaProblem>) {
        let Some(call) = self.media_call.take() else {
            return;
        };
        if self.is_current(Some(call.generation)) {
            if let Err(problem) = &result {
                debug!(target: "live", "a mídia voltou com falha: {problem:?}");
            }
            let budget = self.timing.end_budget;
            self.apply(Input::MediaStarted(result), budget).await;
        } else {
            debug!(target: "live", "volta da mídia de uma tentativa que já acabou descartada");
        }
        self.next_media_job();
    }

    /// O relógio: os eventos da mídia (enquanto nenhuma chamada dela anda) e, se o prazo
    /// venceu, o `Tick`.
    async fn tick(&mut self) {
        while self.media_call.is_none() {
            let Some(event) = self.media.try_event() else {
                break;
            };
            match event {
                // Os contadores do publicador recomeçam a cada publicador: a linha só registra.
                PipelineEvent::Stats { publish, feed } => {
                    info!(target: "live", "{}", stats_line(&publish, &feed))
                }
                event => {
                    let budget = self.timing.end_budget;
                    self.apply(Input::Media(event), budget).await;
                }
            }
        }
        let now = self.shared.now();
        if self
            .machine
            .next_wake()
            .is_some_and(|wake| now.mono >= wake)
        {
            let budget = self.timing.end_budget;
            self.apply(Input::Tick, budget).await;
        }
    }

    /// Uma entrada na máquina e os efeitos dela, na ordem. `CallEnd` e `StopMedia`, que vêm por
    /// último, correm aqui mesmo, esperados (`finish`).
    async fn apply(&mut self, input: Input, end_budget: Duration) {
        let was_on_air = self.machine.phase().on_air();
        let effects = self.machine.handle(self.shared.now(), input);
        *lock(&self.shared.view) = self.machine.view();
        let is_on_air = self.machine.phase().on_air();
        if was_on_air && !is_on_air {
            self.end_attempt();
        }
        if !was_on_air && is_on_air {
            self.begin_attempt();
        }
        let mut call_end = false;
        let mut stop = None;
        let mut notices = Vec::new();
        for effect in effects {
            match effect {
                Effect::CancelStart => self.cancel_start(),
                Effect::Changed => (self.on_change)(self.machine.view()),
                Effect::FetchAllowance => self.fetch_allowance(),
                Effect::EnsureSession => self.ensure_session(),
                Effect::CallStart { session_id } => self.call_start(session_id),
                Effect::PollCurrent => self.poll_current(),
                Effect::StartMedia { ingest } => self.queue_media(MediaJob::Start(ingest)),
                Effect::SwapMedia { ingest } => self.queue_media(MediaJob::Swap(ingest)),
                Effect::Notify(notice) => notices.push(notice),
                Effect::CallEnd => call_end = true,
                Effect::StopMedia { wait_delete } => stop = Some(wait_delete),
            }
        }
        if call_end || stop.is_some() {
            self.finish(call_end, stop, end_budget).await;
        }
        // Os avisos saem por último: o que diz que a transmissão acabou só aparece depois de o
        // `live/end` e a parada da mídia terem acontecido.
        for notice in notices {
            self.session.notify(notice);
        }
    }

    fn begin_attempt(&mut self) {
        self.generations += 1;
        self.attempt = Some(Attempt {
            generation: self.generations,
            cancel: Cancel::default(),
            calls: Vec::new(),
        });
    }

    /// A tentativa saiu do ar: a troca em andamento é largada antes de qualquer espera, a fila
    /// da mídia se esvazia, a partida é cancelada e as chamadas ao servidor dela, abortadas.
    fn end_attempt(&mut self) {
        if self.media_call.as_ref().is_some_and(|call| !call.starting) {
            self.media_call = None;
        }
        self.media_queue.clear();
        if let Some(attempt) = self.attempt.take() {
            attempt.cancel.cancel();
            for call in attempt.calls {
                call.abort();
            }
        }
    }

    /// Um resultado sem geração vale sempre; um com geração, só na tentativa dele.
    fn is_current(&self, generation: Option<u64>) -> bool {
        match generation {
            None => true,
            Some(g) => self.attempt.as_ref().is_some_and(|a| a.generation == g),
        }
    }

    /// A geração da tentativa em curso; fora do ar, zero, que nenhuma tentativa tem.
    fn generation(&self) -> u64 {
        self.attempt.as_ref().map_or(0, |a| a.generation)
    }

    fn cancel_start(&self) {
        if let Some(cancel) = self.media_call.as_ref().and_then(|c| c.cancel.as_ref()) {
            cancel.cancel();
        }
    }

    /// Uma chamada ao servidor numa tarefa própria. Ela devolve exatamente uma entrada: a da
    /// chamada, ou `fallback` se a tarefa morrer, for abortada ou passar do teto.
    fn spawn_call<F>(&mut self, generation: Option<u64>, fallback: Input, call: F)
    where
        F: Future<Output = Input> + Send + 'static,
    {
        #[cfg(test)]
        self.shared.in_flight.fetch_add(1, Ordering::SeqCst);
        let reply = Reply {
            tx: self.replies.clone(),
            generation,
            fallback: Some(fallback),
        };
        let task = tauri::async_runtime::spawn(async move {
            // Passado o teto, `reply` é solto sem resposta e entrega a de erro.
            if let Ok(input) = tokio::time::timeout(CALL_CEILING, call).await {
                reply.send(input);
            }
        });
        let calls = match (generation, self.attempt.as_mut()) {
            (Some(_), Some(attempt)) => &mut attempt.calls,
            _ => &mut self.free_calls,
        };
        calls.retain(|call| !call.inner().is_finished());
        calls.push(task);
    }

    fn fetch_allowance(&mut self) {
        let alva = Arc::clone(&self.alva);
        self.spawn_call(None, Input::Allowance(Err(Refusal::Network)), async move {
            Input::Allowance(api::allowance(alva.alva()).await)
        });
    }

    fn ensure_session(&mut self) {
        let session = Arc::clone(&self.session);
        self.spawn_call(
            Some(self.generation()),
            Input::SessionReady(Err(SessionProblem::Failed)),
            async move { Input::SessionReady(session.ensure_card().await) },
        );
    }

    fn call_start(&mut self, session_id: i64) {
        let alva = Arc::clone(&self.alva);
        self.spawn_call(
            Some(self.generation()),
            Input::StartAnswered(Err(Refusal::Network)),
            async move { Input::StartAnswered(api::start(alva.alva(), session_id).await) },
        );
    }

    fn poll_current(&mut self) {
        let alva = Arc::clone(&self.alva);
        self.spawn_call(
            Some(self.generation()),
            Input::Current(Err(Refusal::Network)),
            async move { Input::Current(api::current(alva.alva()).await) },
        );
    }

    fn queue_media(&mut self, job: MediaJob) {
        self.media_queue.push_back((self.generation(), job));
        self.next_media_job();
    }

    /// Começa o próximo pedido à mídia, se nenhum anda. Um pedido de tentativa que já acabou é
    /// descartado. A partida leva o FFmpeg dos últimos fatos e o `Cancel` da tentativa; a troca
    /// tem o teto das chamadas (largá-la é permitido).
    fn next_media_job(&mut self) {
        if self.media_call.is_some() {
            return;
        }
        while let Some((generation, job)) = self.media_queue.pop_front() {
            let Some(attempt) = self.attempt.as_ref().filter(|a| a.generation == generation) else {
                continue;
            };
            let cancel = attempt.cancel.clone();
            self.media_call = Some(match job {
                MediaJob::Start(ingest) => {
                    let future = match self.encoder.clone() {
                        Some(ffmpeg) => self.media.start(ingest, ffmpeg, cancel.clone()),
                        None => Box::pin(std::future::ready(Err(MediaProblem::Encoder))),
                    };
                    MediaCall {
                        generation,
                        starting: true,
                        cancel: Some(cancel),
                        future: Guarded(Some(future)),
                    }
                }
                MediaJob::Swap(ingest) => {
                    let swap = self.media.swap(ingest);
                    let future: BoxFuture<'static, Result<(), MediaProblem>> =
                        Box::pin(async move {
                            tokio::time::timeout(CALL_CEILING, swap)
                                .await
                                .unwrap_or(Err(MediaProblem::Failed))
                        });
                    MediaCall {
                        generation,
                        starting: false,
                        cancel: None,
                        future: Guarded(Some(future)),
                    }
                }
            });
            return;
        }
    }

    /// O fim de uma tentativa, esperado aqui: nenhuma troca segue a caminho; o `live/end` e a
    /// volta da partida cancelada correm juntos; a mídia para depois dos dois. A volta da
    /// partida não tem teto: se demorar mais que `Timing::start_back_warning`, sai um aviso e a
    /// espera continua.
    async fn finish(&mut self, call_end: bool, stop: Option<bool>, budget: Duration) {
        if self.media_call.as_ref().is_some_and(|call| !call.starting) {
            self.media_call = None;
        }
        let starting = self.media_call.take();
        let alva = Arc::clone(&self.alva);
        let end = async move {
            if call_end {
                end_live(alva.alva(), budget).await;
            }
        };
        let warning = self.timing.start_back_warning;
        let back = async move {
            if let Some(mut call) = starting {
                // O teto só dá a hora do aviso: o futuro segue com a chamada e é esperado até
                // voltar.
                let result = match tokio::time::timeout(warning, &mut call.future).await {
                    Ok(result) => result,
                    Err(_) => {
                        warn!(
                            target: "live",
                            "a partida cancelada ainda não voltou após {} ms; a espera continua",
                            warning.as_millis()
                        );
                        (&mut call.future).await
                    }
                };
                debug!(target: "live", "a partida cancelada voltou: {result:?}");
            }
        };
        tokio::join!(end, back);
        if let Some(wait_delete) = stop {
            self.media.stop(wait_delete).await;
        }
    }

    /// O último `LiveService` foi solto: nada mais vai para o servidor; a partida que ainda ande
    /// é cancelada e esperada, e a mídia para sem esperar o DELETE.
    async fn shutdown(&mut self) {
        self.end_attempt();
        for call in self.free_calls.drain(..) {
            call.abort();
        }
        self.finish(false, Some(false), Duration::ZERO).await;
    }
}

/// A volta da chamada de mídia em andamento; sem chamada, nunca.
async fn media_returns(call: &mut Option<MediaCall>) -> Result<(), MediaProblem> {
    match call {
        Some(call) => (&mut call.future).await,
        None => std::future::pending().await,
    }
}

/// O `live/end`, limitado por um único teto em volta (que cobre também uma eventual renovação do
/// par e registra o estouro como estouro de orçamento, sem que o prazo interno do `reqwest`
/// devolva `Refusal::Network` antes).
async fn end_live(alva: &Alvanista, budget: Duration) {
    match tokio::time::timeout(budget, api::end(alva, None)).await {
        Ok(Ok(())) => debug!(target: "live", "live/end respondeu"),
        Ok(Err(refusal)) => warn!(target: "live", "live/end falhou: {refusal:?}"),
        Err(_) => warn!(
            target: "live",
            "live/end passou do orçamento de {} ms",
            budget.as_millis()
        ),
    }
}

/// Registra a transmissão aberta no servidor, ou a falha de uma chamada, antes de a resposta ir
/// para a máquina. Da resposta do `start` só saem os identificadores: a ingestão fica de fora.
/// A validade restante é comparada com `answer.server_now` (cabeçalho `Date`) e só cai para `now`
/// local quando a resposta não traz `Date`.
fn note(input: &Input, now: DateTime<Utc>) {
    match input {
        Input::StartAnswered(Ok(answer)) => {
            info!(
                target: "live",
                "transmissão {} aberta no servidor (sessão {}, post {}, estado {:?})",
                answer.live_id,
                answer.session_id,
                answer.post_id,
                answer.state
            );
            let reference = answer.server_now.unwrap_or(now);
            let short = (answer.ingest.token_expires_at - reference)
                .to_std()
                .map_or(true, |left| left < RENEW_BEFORE);
            if answer.unlimited && short {
                warn!(
                    target: "live",
                    "a credencial da transmissão sem limite chegou com menos de {} min de \
                     validade: o servidor não estendeu a credencial (ou não enviou Date e o \
                     relógio local está adiantado)",
                    RENEW_BEFORE.as_secs() / 60
                );
            }
        }
        Input::Allowance(Err(refusal)) => {
            debug!(target: "live", "allowance recusado: {refusal:?}")
        }
        Input::SessionReady(Err(problem)) => {
            debug!(target: "live", "a sessão de jogo não ficou pronta: {problem:?}")
        }
        Input::StartAnswered(Err(refusal)) => {
            debug!(target: "live", "start recusado: {refusal:?}")
        }
        Input::Current(Err(refusal)) => debug!(target: "live", "current recusado: {refusal:?}"),
        _ => {}
    }
}

/// O que uma falha da `Pipeline` quer dizer para a sessão.
pub(crate) fn media_problem_from(e: &PipelineError) -> MediaProblem {
    match e {
        PipelineError::Feed(FeedError::GpuSession) => MediaProblem::Gpu,
        PipelineError::Feed(_) => MediaProblem::Encoder,
        PipelineError::Whip(_) => MediaProblem::Refused,
        PipelineError::Cancelled => MediaProblem::Cancelled,
        PipelineError::BadUrl
        | PipelineError::NoAddress
        | PipelineError::Publish(_)
        | PipelineError::Ended => MediaProblem::Failed,
    }
}

/// O lugar de um valor que se empresta; na mídia de verdade, a `Pipeline` em uso.
type Slot<T> = Arc<Mutex<Option<T>>>;

/// A mídia de verdade: embrulha a `Pipeline`.
#[derive(Default)]
pub(crate) struct RealMedia {
    slot: Slot<Pipeline>,
}

impl MediaPort for RealMedia {
    fn start(
        &mut self,
        ingest: Ingest,
        ffmpeg: PathBuf,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<(), MediaProblem>> {
        let slot = Arc::clone(&self.slot);
        let config = PipelineConfig {
            ffmpeg,
            whip_url: ingest.url.expose().to_owned(),
            bearer: Some(ingest.token.expose().to_owned()),
            params: FeedParams::recommended(),
            first_connection: FIRST_CONNECTION,
        };
        Box::pin(async move {
            match Pipeline::start(config, cancel).await {
                Ok(pipeline) => {
                    let previous = lock(&slot).replace(pipeline);
                    if let Some(previous) = previous {
                        previous.stop_detached().await;
                    }
                    Ok(())
                }
                Err(e) => {
                    if e == PipelineError::Cancelled {
                        debug!(target: "live", "a partida da transmissão foi cancelada");
                    } else {
                        warn!(target: "live", "a transmissão não começou: {e}");
                    }
                    Err(media_problem_from(&e))
                }
            }
        })
    }

    fn swap(&mut self, ingest: Ingest) -> BoxFuture<'static, Result<(), MediaProblem>> {
        let slot = Arc::clone(&self.slot);
        Box::pin(async move {
            let Some(mut lease) = Lease::take(&slot, stop_surplus) else {
                return Err(MediaProblem::Failed);
            };
            let Some(pipeline) = lease.get() else {
                return Err(MediaProblem::Failed);
            };
            let swapped = pipeline
                .swap_publisher(ingest.url.expose(), Some(ingest.token.expose()))
                .await;
            drop(lease);
            swapped.map_err(|e| {
                warn!(target: "live", "a troca de publicador falhou: {e}");
                media_problem_from(&e)
            })
        })
    }

    fn stop(&mut self, wait_delete: bool) -> BoxFuture<'_, ()> {
        let pipeline = lock(&self.slot).take();
        Box::pin(async move {
            match pipeline {
                Some(pipeline) if wait_delete => pipeline.stop().await,
                Some(pipeline) => pipeline.stop_detached().await,
                None => {}
            }
        })
    }

    fn try_event(&mut self) -> Option<PipelineEvent> {
        lock(&self.slot).as_ref().and_then(Pipeline::try_event)
    }
}

/// Uma `Pipeline` que sobrou depois de uma troca (outra ocupou o lugar): para sem esperar o
/// servidor. O condutor faz uma chamada de mídia por vez, então isso não acontece.
fn stop_surplus(pipeline: Pipeline) {
    tauri::async_runtime::spawn(pipeline.stop_detached());
}

/// Um valor emprestado do lugar; na mídia de verdade, a `Pipeline` emprestada a uma troca de
/// publicador. Soltar o empréstimo (a troca acabou ou foi largada) devolve o valor ao lugar,
/// onde `stop` o encontra: nada fica preso a ele enquanto um encerramento espera. Se outro
/// valor ocupou o lugar nesse meio tempo, o emprestado não o substitui e vai para `surplus`.
struct Lease<T> {
    slot: Slot<T>,
    value: Option<T>,
    surplus: fn(T),
}

impl<T> Lease<T> {
    /// Tira o valor do lugar; `None` se o lugar está vazio.
    fn take(slot: &Slot<T>, surplus: fn(T)) -> Option<Lease<T>> {
        let value = lock(slot).take()?;
        Some(Lease {
            slot: Arc::clone(slot),
            value: Some(value),
            surplus,
        })
    }

    fn get(&mut self) -> Option<&mut T> {
        self.value.as_mut()
    }
}

impl<T> Drop for Lease<T> {
    fn drop(&mut self) {
        let Some(value) = self.value.take() else {
            return;
        };
        let surplus = {
            let mut slot = lock(&self.slot);
            if slot.is_none() {
                *slot = Some(value);
                None
            } else {
                Some(value)
            }
        };
        if let Some(value) = surplus {
            (self.surplus)(value);
        }
    }
}

/// A sessão de jogo de verdade: o diário de jogo, a torneira e o FFmpeg do app.
pub(crate) struct GameSession {
    app: tauri::AppHandle,
}

impl GameSession {
    pub(crate) fn new(app: tauri::AppHandle) -> Self {
        Self { app }
    }
}

impl SessionPort for GameSession {
    fn facts(&self) -> LiveSessionFacts {
        match self.app.try_state::<Arc<GamelogState>>() {
            Some(gamelog) => gamelog.live_session_facts(),
            None => LiveSessionFacts {
                in_game: false,
                catalog_game: false,
                auto_checkin: false,
                visibility_private: false,
                session_id: None,
                has_card: false,
            },
        }
    }

    /// A sincronização de sempre do diário de jogo, que não chama o servidor com o check-in
    /// automático desligado e por isso nunca cria um cartão que a pessoa desligou. Depois dela,
    /// só um cartão já existente dá o `session_id`.
    fn ensure_card(&self) -> BoxFuture<'_, Result<i64, SessionProblem>> {
        Box::pin(async move {
            if let Err(e) = crate::gamelog::sync_play_session_for_live(&self.app).await {
                debug!(target: "live", "a sincronização da sessão de jogo falhou: {e}");
                return Err(SessionProblem::Failed);
            }
            let facts = self.facts();
            match facts.session_id {
                Some(id) if facts.has_card => Ok(id),
                _ => Err(SessionProblem::NoCard),
            }
        })
    }

    fn gpu_game(&self) -> bool {
        super::tap().gpu_session()
    }

    /// Pede a notificação do sistema; uma falha dela fica só no log.
    fn notify(&self, notice: Notice) {
        super::notice::show(&self.app, notice);
    }

    /// Achar a pasta de dados e o FFmpeg e conferir os codecs mexe no disco e roda executáveis:
    /// numa tarefa bloqueante.
    fn encoder(&self) -> BoxFuture<'_, Option<PathBuf>> {
        let app = self.app.clone();
        Box::pin(async move {
            tauri::async_runtime::spawn_blocking(move || {
                let ffmpeg = crate::gamelog::discover_ffmpeg_bin(&crate::data_dir(&app))?;
                let codecs = live_feed::check_codecs(&ffmpeg).ok()?;
                codecs.ok().then_some(ffmpeg)
            })
            .await
            .ok()
            .flatten()
        })
    }
}

/// Toma uma trava; uma trava envenenada não pode parar a transmissão.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alvanista::client::Client;
    use crate::alvanista::store::test_support::{tokens, MemSecrets};
    use crate::alvanista::store::Store;
    use crate::live::api::{EndReason, Secret};
    use crate::live::machine::{
        Block, EndCause, Notice, Phase, BACKGROUND_LIMIT, CURRENT_EVERY, CURRENT_FIRST,
        START_DEADLINE,
    };
    use crate::live::pipeline::PipelineEnd;
    use crate::live::whip::WhipError;
    use chrono::DateTime;
    use live_feed::FeedStats;
    use live_publish::{FailReason, PublishError, PublishStats};
    use serde_json::{json, Value};
    use std::sync::atomic::AtomicBool;
    use tokio::sync::Notify;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

    const ME: &str = "/api/partner/v1/me";
    const ALLOWANCE: &str = "/api/partner/v1/live/allowance";
    const START: &str = "/api/partner/v1/live/start";
    const CURRENT: &str = "/api/partner/v1/live/current";
    const END: &str = "/api/partner/v1/live/end";
    const ALL_SCOPES: [&str; 3] = ["profile:read", "gamelog", "live"];
    /// O teto de toda espera por condição.
    const CEILING: Duration = Duration::from_secs(5);
    /// A ingestão da resposta do `start` de um plano com limite.
    const START_URL: &str = "https://node.test/caminho-secreto/whip";
    const START_TOKEN: &str = "SEGREDO-DE-TESTE-123";
    /// A credencial de uma segunda resposta do `start` (a mesma, com a credencial trocada).
    const SECOND_TOKEN: &str = "SEGREDO-DE-TESTE-456";

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn s(secs: u64) -> Duration {
        Duration::from_secs(secs)
    }

    fn utc(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .unwrap()
            .with_timezone(&Utc)
    }

    /// O condutor dos testes: o relógio a cada 10 ms.
    fn quick() -> Timing {
        Timing {
            tick: ms(10),
            end_budget: s(2),
            me_max_age: s(300),
            exit_end_budget: s(1),
            start_back_warning: s(3),
        }
    }

    // ---- As respostas do servidor, copiadas do contrato ----

    /// O `/me` com transmissão, plano com limite.
    fn me_with_live() -> Value {
        json!({"id":"alva_1","username":"toy","avatar_url":null,"hero_url":null,"bio":null,"profile_url":"https://www.alvanista.com/users/toy","card":null,"entitlements":{"save_sync":true,"live":{"enabled":true,"unlimited":false,"promo":false,"max_seconds":180}}})
    }

    /// O `/me` com a transmissão desligada.
    fn me_without_live() -> Value {
        let mut v = me_with_live();
        v["entitlements"]["live"] = json!({"enabled":false});
        v
    }

    /// O `allowance` de um plano com limite.
    fn allowance_limited() -> Value {
        json!({"enabled":true,"unlimited":false,"promo":false,"max_seconds":180,"daily_seconds_left":360,"daily_resets_at":"2026-12-07T03:00:00Z","budget_cents":300,"budget_used_cents":2,"budget_resets_at":"2027-01-01T00:00:00Z","paused":false})
    }

    /// O `start` de um plano com limite.
    fn start_limited() -> Value {
        json!({"live_id":"11111111-1111-1111-1111-111111111111","session_id":123,"post_id":"22222222-2222-2222-2222-222222222222","state":"pending",
            "ingest":{"protocol":"whip","url":"https://node.test/caminho-secreto/whip","token":"SEGREDO-DE-TESTE-123","token_expires_at":"2026-12-06T17:04:00Z"},
            "max_seconds":180,
            "limits":{"enabled":true,"unlimited":false,"promo":false,"max_seconds":180,"daily_seconds_left":540,"daily_resets_at":"2026-12-07T03:00:00Z","budget_cents":300,"budget_used_cents":0,"budget_resets_at":"2027-01-01T00:00:00Z","paused":false},
            "recommended":{"resolution":"1280x720","video_bitrate_kbps":2500,"video_codec":"h264","audio_codec":"opus"},
            "watch_url":"https://www.alvanista.com/live/22222222-2222-2222-2222-222222222222"})
    }

    /// O `start` de um plano com limite, com a ingestão trocada.
    fn start_with(url: &str, token: &str) -> Value {
        let mut v = start_limited();
        v["ingest"]["url"] = json!(url);
        v["ingest"]["token"] = json!(token);
        v
    }

    /// A recusa do `start`: o tempo de hoje acabou.
    fn daily_limit_reached() -> Value {
        json!({"error":{"code":"daily_limit_reached","resets_at":"2026-12-07T03:00:00Z","upgrade_to":"patron"}})
    }

    /// A recusa: a transmissão está indisponível.
    fn live_unavailable() -> Value {
        json!({"error":{"code":"live_unavailable"}})
    }

    /// O `current`, pendente.
    fn current_pending() -> Value {
        json!({"live":{"live_id":"11111111-1111-1111-1111-111111111111","session_id":123,"post_id":"22222222-2222-2222-2222-222222222222","state":"pending","viewers":0,"max_seconds":180,"watch_url":"https://www.alvanista.com/live/22222222-2222-2222-2222-222222222222"}})
    }

    /// O `current`, no ar, com limite.
    fn current_live() -> Value {
        let mut v = current_pending();
        v["live"]["state"] = json!("live");
        v["live"]["viewers"] = json!(4);
        v["live"]["started_at"] = json!("2026-12-06T17:00:05Z");
        v["live"]["ends_at"] = json!("2026-12-06T17:03:05Z");
        v
    }

    /// O `current`, encerrada.
    fn current_ended() -> Value {
        let mut v = current_live();
        v["live"]["state"] = json!("ended");
        v["live"]["viewers"] = json!(0);
        v["live"]["ended_at"] = json!("2026-12-06T17:03:05Z");
        v["live"]["end_reason"] = json!("time_limit");
        v
    }

    // ---- O rastro: o que aconteceu, em ordem, no servidor e nas portas de mentira ----

    /// O nome de um pedido no rastro.
    fn hit(verb: &str, route: &str) -> String {
        format!("{verb} {route}")
    }

    #[derive(Default)]
    struct Trail(Mutex<Vec<(Instant, String)>>);

    impl Trail {
        fn push(&self, what: &str) {
            lock(&self.0).push((Instant::now(), what.to_owned()));
        }

        fn names(&self) -> Vec<String> {
            lock(&self.0).iter().map(|(_, name)| name.clone()).collect()
        }

        /// A posição e o instante da `n`-ésima vez (a partir de zero) de `what`.
        fn nth(&self, what: &str, n: usize) -> Option<(usize, Instant)> {
            lock(&self.0)
                .iter()
                .enumerate()
                .filter(|(_, (_, name))| name == what)
                .nth(n)
                .map(|(i, (at, _))| (i, *at))
        }

        fn position(&self, what: &str) -> Option<usize> {
            self.nth(what, 0).map(|(i, _)| i)
        }

        fn has(&self, what: &str) -> bool {
            self.position(what).is_some()
        }
    }

    /// Uma resposta do servidor de teste que anota o pedido no rastro ao recebê-lo.
    struct Noted {
        trail: Arc<Trail>,
        label: String,
        reply: ResponseTemplate,
    }

    impl Respond for Noted {
        fn respond(&self, _: &Request) -> ResponseTemplate {
            self.trail.push(&self.label);
            self.reply.clone()
        }
    }

    // ---- As portas de mentira ----

    /// O que a próxima partida da mídia faz.
    enum StartPlan {
        /// Volta `Ok` e entrega `Connected`.
        Connect,
        Fail(MediaProblem),
        /// Fica pendurada até o `Cancel` e volta `Cancelled` esse tempo depois dele.
        AfterCancel(Duration),
        /// Fica pendurada até o `Cancel` e só volta `Cancelled` depois do sinal.
        AfterSignal(Arc<Notify>),
        /// Entra em pânico.
        Panic,
    }

    /// O que a próxima troca de publicador faz.
    enum SwapPlan {
        Succeed,
        /// Nunca termina.
        Hang,
    }

    /// O que a mídia de mentira viu e fez.
    struct MediaProbe {
        trail: Arc<Trail>,
        start_plans: Mutex<VecDeque<StartPlan>>,
        swap_plans: Mutex<VecDeque<SwapPlan>>,
        events: Mutex<VecDeque<PipelineEvent>>,
        /// A URL e a credencial de cada partida e de cada troca.
        starts: Mutex<Vec<(String, String)>>,
        swaps: Mutex<Vec<(String, String)>>,
        /// O que cada partida devolveu.
        returned: Mutex<Vec<Result<(), MediaProblem>>>,
        stops: Mutex<Vec<bool>>,
        cancel_seen: AtomicBool,
        start_dropped: AtomicBool,
    }

    impl MediaProbe {
        fn new(trail: Arc<Trail>) -> Self {
            Self {
                trail,
                start_plans: Mutex::default(),
                swap_plans: Mutex::default(),
                events: Mutex::default(),
                starts: Mutex::default(),
                swaps: Mutex::default(),
                returned: Mutex::default(),
                stops: Mutex::default(),
                cancel_seen: AtomicBool::new(false),
                start_dropped: AtomicBool::new(false),
            }
        }

        fn push(&self, event: PipelineEvent) {
            lock(&self.events).push_back(event);
        }

        fn plan_start(&self, plan: StartPlan) {
            lock(&self.start_plans).push_back(plan);
        }
    }

    /// Anota a partida largada antes de voltar.
    struct StartWatch {
        probe: Arc<MediaProbe>,
        armed: bool,
    }

    impl Drop for StartWatch {
        fn drop(&mut self) {
            if self.armed {
                self.probe.start_dropped.store(true, Ordering::SeqCst);
            }
        }
    }

    /// Anota no rastro a troca largada.
    struct SwapWatch(Arc<MediaProbe>);

    impl Drop for SwapWatch {
        fn drop(&mut self) {
            self.0.trail.push("troca largada");
        }
    }

    struct FakeMedia(Arc<MediaProbe>);

    impl MediaPort for FakeMedia {
        fn start(
            &mut self,
            ingest: Ingest,
            _ffmpeg: PathBuf,
            cancel: Cancel,
        ) -> BoxFuture<'static, Result<(), MediaProblem>> {
            let probe = Arc::clone(&self.0);
            lock(&probe.starts).push((
                ingest.url.expose().to_owned(),
                ingest.token.expose().to_owned(),
            ));
            probe.trail.push("media.start");
            let plan = lock(&probe.start_plans)
                .pop_front()
                .unwrap_or(StartPlan::Connect);
            // Criado aqui, e não dentro do futuro: um futuro largado antes de ser consultado
            // também é anotado.
            let watch = StartWatch {
                probe: Arc::clone(&probe),
                armed: true,
            };
            Box::pin(async move {
                // O vigia inteiro vai para o futuro, e não só o campo que ele muda.
                let mut watch = watch;
                let result = match plan {
                    StartPlan::Connect => {
                        probe.push(PipelineEvent::Connected);
                        Ok(())
                    }
                    StartPlan::Fail(problem) => Err(problem),
                    StartPlan::Panic => panic!("a partida da mídia de mentira morreu"),
                    StartPlan::AfterCancel(delay) => {
                        cancel.cancelled().await;
                        probe.cancel_seen.store(true, Ordering::SeqCst);
                        tokio::time::sleep(delay).await;
                        Err(MediaProblem::Cancelled)
                    }
                    StartPlan::AfterSignal(signal) => {
                        cancel.cancelled().await;
                        probe.cancel_seen.store(true, Ordering::SeqCst);
                        signal.notified().await;
                        Err(MediaProblem::Cancelled)
                    }
                };
                watch.armed = false;
                lock(&probe.returned).push(result);
                probe.trail.push("media.start voltou");
                result
            })
        }

        fn swap(&mut self, ingest: Ingest) -> BoxFuture<'static, Result<(), MediaProblem>> {
            let probe = Arc::clone(&self.0);
            lock(&probe.swaps).push((
                ingest.url.expose().to_owned(),
                ingest.token.expose().to_owned(),
            ));
            probe.trail.push("media.swap");
            let plan = lock(&probe.swap_plans)
                .pop_front()
                .unwrap_or(SwapPlan::Succeed);
            match plan {
                SwapPlan::Succeed => Box::pin(std::future::ready(Ok(()))),
                SwapPlan::Hang => {
                    let watch = SwapWatch(probe);
                    Box::pin(async move {
                        let _watch = watch;
                        std::future::pending().await
                    })
                }
            }
        }

        fn stop(&mut self, wait_delete: bool) -> BoxFuture<'_, ()> {
            lock(&self.0.stops).push(wait_delete);
            self.0.trail.push(if wait_delete {
                "media.stop(true)"
            } else {
                "media.stop(false)"
            });
            Box::pin(std::future::ready(()))
        }

        fn try_event(&mut self) -> Option<PipelineEvent> {
            lock(&self.0.events).pop_front()
        }
    }

    /// Em jogo, do catálogo, com o check-in automático ligado e o cartão da sessão 123.
    fn playing() -> LiveSessionFacts {
        LiveSessionFacts {
            in_game: true,
            catalog_game: true,
            auto_checkin: true,
            visibility_private: false,
            session_id: Some(123),
            has_card: true,
        }
    }

    struct FakeSession {
        facts: Mutex<LiveSessionFacts>,
        gpu: AtomicBool,
        encoder: Mutex<Option<PathBuf>>,
        /// A próxima leitura do codificador para aqui até o sinal; as seguintes não param.
        hold: Mutex<Option<Arc<Notify>>>,
        /// A sincronização entra em pânico.
        dies: AtomicBool,
        trail: Arc<Trail>,
        /// Os avisos que a máquina pediu.
        notices: Mutex<Vec<Notice>>,
    }

    impl SessionPort for FakeSession {
        fn notify(&self, notice: Notice) {
            self.trail.push(&format!("aviso {notice:?}"));
            lock(&self.notices).push(notice);
        }

        fn facts(&self) -> LiveSessionFacts {
            lock(&self.facts).clone()
        }

        fn ensure_card(&self) -> BoxFuture<'_, Result<i64, SessionProblem>> {
            Box::pin(async move {
                self.trail.push("ensure_card");
                if self.dies.load(Ordering::SeqCst) {
                    panic!("a sincronização de mentira morreu");
                }
                Ok(123)
            })
        }

        fn gpu_game(&self) -> bool {
            self.gpu.load(Ordering::SeqCst)
        }

        fn encoder(&self) -> BoxFuture<'_, Option<PathBuf>> {
            Box::pin(async move {
                let hold = lock(&self.hold).take();
                if let Some(hold) = hold {
                    self.trail.push("leitura parada");
                    hold.notified().await;
                }
                lock(&self.encoder).clone()
            })
        }
    }

    // ---- O conjunto de um teste ----

    async fn alva_connected(server: &MockServer, scopes: &[&str]) -> Arc<Alvanista> {
        let secrets = Arc::new(MemSecrets::default());
        let db = db::connect_in_memory().await.unwrap();
        let store = Store::new(db, secrets);
        store.start_session(&tokens("live"), scopes).await.unwrap();
        Arc::new(Alvanista::new(Client::with_api(server.uri(), store)))
    }

    /// Espera `condition`, olhando a cada 10 ms, por no máximo `CEILING`.
    async fn wait_for(mut condition: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + CEILING;
        loop {
            if condition() {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            tokio::time::sleep(ms(10)).await;
        }
    }

    /// Um pedido ao condutor, com teto: um laço preso falha o teste em vez de pendurá-lo.
    async fn within<T>(what: &str, future: impl Future<Output = T>) -> T {
        match tokio::time::timeout(CEILING, future).await {
            Ok(value) => value,
            Err(_) => panic!("{what} não voltou dentro do teto"),
        }
    }

    struct Rig {
        /// Um servidor só deste teste, fora do conjunto que o `wiremock` reaproveita: um pedido
        /// atrasado de outro teste nunca chega a ele.
        server: MockServer,
        trail: Arc<Trail>,
        media: Arc<MediaProbe>,
        session: Arc<FakeSession>,
        views: Arc<Mutex<Vec<View>>>,
        service: Arc<LiveService>,
    }

    impl Rig {
        async fn new() -> Rig {
            Rig::with(&ALL_SCOPES, quick()).await
        }

        async fn with(scopes: &[&str], timing: Timing) -> Rig {
            let server = MockServer::builder().start().await;
            let trail = Arc::new(Trail::default());
            let alva = alva_connected(&server, scopes).await;
            let media = Arc::new(MediaProbe::new(Arc::clone(&trail)));
            let session = Arc::new(FakeSession {
                facts: Mutex::new(playing()),
                gpu: AtomicBool::new(false),
                encoder: Mutex::new(Some(PathBuf::from("ffmpeg-de-teste"))),
                hold: Mutex::new(None),
                dies: AtomicBool::new(false),
                trail: Arc::clone(&trail),
                notices: Mutex::default(),
            });
            let views = Arc::new(Mutex::new(Vec::new()));
            let seen = Arc::clone(&views);
            let service = LiveService::new(
                Arc::new(alva),
                Arc::clone(&session) as Arc<dyn SessionPort>,
                Box::new(FakeMedia(Arc::clone(&media))),
                timing,
                Arc::new(move |view: View| lock(&seen).push(view)),
            );
            Rig {
                server,
                trail,
                media,
                session,
                views,
                service,
            }
        }

        /// Responde `verb route` com `reply`, anotando cada pedido no rastro; com `times`, só os
        /// primeiros. Entre respostas para o mesmo pedido, vale a primeira montada.
        async fn serve(
            &self,
            verb: &str,
            route: &str,
            reply: ResponseTemplate,
            times: Option<u64>,
        ) {
            let mock = Mock::given(method(verb))
                .and(path(route))
                .respond_with(Noted {
                    trail: Arc::clone(&self.trail),
                    label: hit(verb, route),
                    reply,
                });
            let mock = match times {
                Some(n) => mock.up_to_n_times(n),
                None => mock,
            };
            mock.mount(&self.server).await;
        }

        async fn json(&self, verb: &str, route: &str, status: u16, body: Value) {
            let reply = ResponseTemplate::new(status).set_body_json(body);
            self.serve(verb, route, reply, None).await;
        }

        async fn json_once(&self, verb: &str, route: &str, status: u16, body: Value) {
            let reply = ResponseTemplate::new(status).set_body_json(body);
            self.serve(verb, route, reply, Some(1)).await;
        }

        /// O caminho feliz: o `/me` com transmissão, o `allowance` e o `start` de um plano com
        /// limite, a transmissão no ar no `current` e o `live/end` aceito.
        /// Quem precisa de outra resposta a monta antes.
        async fn serve_happy_path(&self) {
            self.json("GET", ME, 200, me_with_live()).await;
            self.json("GET", ALLOWANCE, 200, allowance_limited()).await;
            self.json("POST", START, 200, start_limited()).await;
            self.json("GET", CURRENT, 200, current_live()).await;
            self.serve("POST", END, ResponseTemplate::new(204), None)
                .await;
        }

        fn phase(&self) -> Phase {
            self.service.view().phase
        }

        async fn reaches(&self, phase: Phase) -> bool {
            wait_for(|| self.phase() == phase).await
        }

        async fn must_reach(&self, phase: Phase) {
            assert!(
                self.reaches(phase.clone()).await,
                "a fase não chegou a {phase:?}; está em {:?}",
                self.phase()
            );
        }

        async fn refresh(&self) {
            within("refresh()", self.service.refresh()).await;
        }

        async fn press_start(&self) {
            within("press_start()", self.service.press_start()).await;
        }

        async fn press_end(&self) {
            within("press_end()", self.service.press_end()).await;
        }

        async fn game_unloaded(&self) {
            within("game_unloaded()", self.service.game_unloaded()).await;
        }

        async fn app_exiting(&self) {
            within("app_exiting()", self.service.app_exiting()).await;
        }

        /// `refresh` e a resposta do `allowance`: pronta para transmitir.
        async fn ready(&self) {
            self.refresh().await;
            self.must_reach(Phase::Ready).await;
        }

        /// Começa e espera a mídia conectar.
        async fn on_air(&self) {
            self.ready().await;
            self.press_start().await;
            self.must_reach(Phase::AwaitingVideo).await;
        }

        /// Começa, espera a mídia conectar e o `current` dizer que está no ar.
        async fn live(&self) {
            self.on_air().await;
            self.service.advance_clock(CURRENT_FIRST);
            self.must_reach(Phase::Live).await;
        }

        /// Espera o laço ficar sem nada a fazer.
        async fn quiet(&self) {
            assert!(
                tokio::time::timeout(CEILING, self.service.quiet())
                    .await
                    .is_ok(),
                "o condutor não ficou quieto"
            );
        }

        async fn requests(&self) -> Vec<String> {
            self.server
                .received_requests()
                .await
                .unwrap_or_default()
                .iter()
                .map(|r| hit(r.method.as_str(), r.url.path()))
                .collect()
        }

        async fn hits(&self, verb: &str, route: &str) -> usize {
            let wanted = hit(verb, route);
            self.requests()
                .await
                .iter()
                .filter(|r| **r == wanted)
                .count()
        }

        /// Espera `n` pedidos `verb route` chegarem ao servidor.
        async fn hits_reach(&self, verb: &str, route: &str, n: usize) -> bool {
            let end = Instant::now() + CEILING;
            loop {
                if self.hits(verb, route).await >= n {
                    return true;
                }
                if Instant::now() >= end {
                    return false;
                }
                tokio::time::sleep(ms(10)).await;
            }
        }

        async fn trail_has(&self, what: &str) -> bool {
            wait_for(|| self.trail.has(what)).await
        }

        fn stops(&self) -> Vec<bool> {
            lock(&self.media.stops).clone()
        }

        /// Os avisos que a porta de mentira recebeu, na ordem.
        fn notices(&self) -> Vec<Notice> {
            lock(&self.session.notices).clone()
        }

        /// Um `refresh` numa tarefa própria, parado dentro da leitura (no codificador) até o
        /// sinal devolvido. Volta quando ele já parou, com os fatos da sessão de jogo lidos.
        async fn held_refresh(&self) -> (Arc<Notify>, tokio::task::JoinHandle<()>) {
            let hold = Arc::new(Notify::new());
            *lock(&self.session.hold) = Some(Arc::clone(&hold));
            let service = Arc::clone(&self.service);
            let refresh = tokio::spawn(async move { service.refresh().await });
            assert!(
                self.trail_has("leitura parada").await,
                "o refresh não parou na leitura"
            );
            (hold, refresh)
        }
    }

    // ---- O portão ----

    #[tokio::test]
    async fn local_blocks_send_nothing_to_the_server() {
        let rig = Rig::new().await;
        rig.serve_happy_path().await;
        lock(&rig.session.facts).auto_checkin = false;
        rig.refresh().await;
        assert_eq!(rig.phase(), Phase::Blocked(Block::AutoCheckinOff));
        rig.quiet().await;
        assert_eq!(rig.requests().await, vec![hit("GET", ME)]);

        let rig = Rig::with(&["profile:read", "gamelog"], quick()).await;
        rig.serve_happy_path().await;
        rig.refresh().await;
        assert_eq!(rig.phase(), Phase::Blocked(Block::NeedsAuth));
        rig.quiet().await;
        assert_eq!(rig.requests().await, vec![hit("GET", ME)]);
    }

    /// A releitura que a gravação da preferência dispara (`notify_gamelog_prefs_changed`) leva o
    /// cartão para os dois lados, sem o painel abrir de novo.
    #[tokio::test]
    async fn a_refresh_after_the_auto_checkin_preference_changes_moves_the_card() {
        let rig = Rig::new().await;
        rig.serve_happy_path().await;
        lock(&rig.session.facts).auto_checkin = false;
        rig.refresh().await;
        assert_eq!(rig.phase(), Phase::Blocked(Block::AutoCheckinOff));

        lock(&rig.session.facts).auto_checkin = true;
        rig.ready().await;
        assert_eq!(rig.hits("GET", ALLOWANCE).await, 1);

        lock(&rig.session.facts).auto_checkin = false;
        rig.refresh().await;
        assert_eq!(rig.phase(), Phase::Blocked(Block::AutoCheckinOff));
        rig.quiet().await;
        assert_eq!(rig.hits("GET", ALLOWANCE).await, 1);
    }

    #[tokio::test]
    async fn the_card_is_hidden_when_the_server_says_disabled() {
        let rig = Rig::new().await;
        rig.json("GET", ME, 200, me_without_live()).await;
        rig.serve_happy_path().await;
        rig.refresh().await;
        rig.quiet().await;
        assert_eq!(rig.phase(), Phase::Unavailable);
        assert_eq!(rig.requests().await, vec![hit("GET", ME)]);
    }

    #[tokio::test]
    async fn a_machine_without_the_encoder_blocks_without_asking_the_server() {
        let rig = Rig::new().await;
        rig.serve_happy_path().await;
        *lock(&rig.session.encoder) = None;
        rig.refresh().await;
        assert_eq!(rig.phase(), Phase::Blocked(Block::NoFfmpeg));
        rig.quiet().await;
        assert_eq!(rig.requests().await, vec![hit("GET", ME)]);
    }

    #[tokio::test]
    async fn a_gpu_game_blocks_without_asking_the_server() {
        let rig = Rig::new().await;
        rig.serve_happy_path().await;
        rig.session.gpu.store(true, Ordering::SeqCst);
        rig.refresh().await;
        assert_eq!(rig.phase(), Phase::Blocked(Block::GpuGame));
        rig.quiet().await;
        assert_eq!(rig.requests().await, vec![hit("GET", ME)]);
    }

    #[tokio::test]
    async fn refresh_reads_the_allowance_and_becomes_ready() {
        let rig = Rig::new().await;
        rig.serve_happy_path().await;
        rig.ready().await;
        let view = rig.service.view();
        assert!(!view.unlimited);
        assert_eq!(view.max_seconds, Some(180));
        assert_eq!(view.daily_seconds_left, Some(360));
        assert_eq!(rig.hits("GET", ALLOWANCE).await, 1);
        // A vista muda antes de `on_change` ser chamada, no mesmo passo do laço.
        assert!(wait_for(|| lock(&rig.views).iter().any(|v| v.phase == Phase::Ready)).await);
    }

    // ---- A ordem dos fatos ----

    #[tokio::test]
    async fn a_refresh_that_read_before_the_unload_never_reopens_the_gate() {
        let rig = Rig::new().await;
        rig.serve_happy_path().await;
        rig.ready().await;
        rig.quiet().await;
        let allowances = rig.hits("GET", ALLOWANCE).await;

        // Este `refresh` já leu que o jogo está carregado quando o jogo fecha.
        let (hold, stale) = rig.held_refresh().await;
        lock(&rig.session.facts).in_game = false;
        rig.game_unloaded().await;
        assert_eq!(rig.phase(), Phase::Unavailable);
        hold.notify_one();
        within("o refresh parado", stale).await.unwrap();
        rig.quiet().await;

        assert_eq!(rig.phase(), Phase::Unavailable);
        assert_eq!(rig.hits("GET", ALLOWANCE).await, allowances);
    }

    #[tokio::test]
    async fn an_older_refresh_never_overwrites_a_newer_one() {
        let rig = Rig::new().await;
        rig.serve_happy_path().await;

        // O mais antigo leu o check-in automático ligado; o mais novo, desligado.
        let (hold, older) = rig.held_refresh().await;
        lock(&rig.session.facts).auto_checkin = false;
        rig.refresh().await;
        assert_eq!(rig.phase(), Phase::Blocked(Block::AutoCheckinOff));
        hold.notify_one();
        within("o refresh parado", older).await.unwrap();
        rig.quiet().await;

        assert_eq!(rig.phase(), Phase::Blocked(Block::AutoCheckinOff));
        assert_eq!(rig.hits("GET", ALLOWANCE).await, 0);
    }

    // ---- Começar ----

    #[tokio::test]
    async fn the_begin_sequence_reaches_the_server_in_order() {
        let rig = Rig::new().await;
        rig.json_once("GET", CURRENT, 200, current_pending()).await;
        rig.serve_happy_path().await;
        rig.on_air().await;
        rig.service.advance_clock(CURRENT_FIRST);
        assert!(rig.hits_reach("GET", CURRENT, 1).await);
        // A resposta pendente foi tratada; a próxima consulta é a do ritmo.
        rig.quiet().await;
        assert_eq!(rig.phase(), Phase::AwaitingVideo);
        rig.service.advance_clock(CURRENT_EVERY);
        rig.must_reach(Phase::Live).await;

        let calls: Vec<String> = rig
            .requests()
            .await
            .into_iter()
            .filter(|r| *r != hit("GET", ME) && *r != hit("GET", ALLOWANCE))
            .collect();
        assert_eq!(calls.first(), Some(&hit("POST", START)));
        assert!(calls.len() >= 3, "{calls:?}");
        assert!(
            calls[1..].iter().all(|r| *r == hit("GET", CURRENT)),
            "{calls:?}"
        );

        let ensured = rig.trail.position("ensure_card");
        let started = rig.trail.position(&hit("POST", START));
        assert!(
            ensured.is_some() && started.is_some() && ensured < started,
            "{:?}",
            rig.trail.names()
        );
        let starts = lock(&rig.media.starts).clone();
        assert!(
            starts.len() == 1 && starts[0].0 == START_URL && starts[0].1 == START_TOKEN,
            "a mídia não recebeu a ingestão da resposta do start"
        );
    }

    #[tokio::test]
    async fn a_refused_start_never_starts_media() {
        let rig = Rig::new().await;
        rig.json("POST", START, 402, daily_limit_reached()).await;
        rig.serve_happy_path().await;
        rig.ready().await;
        rig.press_start().await;
        rig.must_reach(Phase::Blocked(Block::DailyLimit {
            resets_at: Some(utc("2026-12-07T03:00:00Z")),
        }))
        .await;
        rig.quiet().await;
        assert!(lock(&rig.media.starts).is_empty());
        assert_eq!(rig.hits("POST", END).await, 0);
        assert!(rig.stops().is_empty());
    }

    #[tokio::test]
    async fn commands_are_served_while_a_media_call_is_in_flight() {
        let rig = Rig::new().await;
        rig.serve_happy_path().await;
        rig.media.plan_start(StartPlan::AfterCancel(Duration::ZERO));
        rig.ready().await;
        rig.press_start().await;
        assert!(rig.trail_has("media.start").await);

        assert_eq!(rig.service.view().phase, Phase::Starting);
        assert!(
            tokio::time::timeout(CEILING, rig.service.refresh())
                .await
                .is_ok(),
            "refresh() ficou preso atrás da partida da mídia"
        );
        assert_eq!(rig.phase(), Phase::Starting);
        // O prazo de começar vence: só um `Tick` que chegue à máquina encerra a partida.
        rig.service.advance_clock(START_DEADLINE + s(1));
        rig.must_reach(Phase::Ended(EndCause::StartFailed)).await;
        // A vista muda antes de o fim correr: a partida vê o cancelamento logo depois.
        assert!(wait_for(|| rig.media.cancel_seen.load(Ordering::SeqCst)).await);
    }

    // ---- Encerrar ----

    #[tokio::test]
    async fn the_end_button_reaches_live_end_before_the_media_stops() {
        let rig = Rig::new().await;
        rig.serve_happy_path().await;
        rig.on_air().await;
        rig.press_end().await;
        assert_eq!(rig.phase(), Phase::Ended(EndCause::Server(EndReason::Host)));
        let ended = rig.trail.position(&hit("POST", END));
        let stopped = rig.trail.position("media.stop(false)");
        assert!(
            ended.is_some() && stopped.is_some() && ended < stopped,
            "{:?}",
            rig.trail.names()
        );
        // O botão não espera o servidor de mídia apagar a sessão.
        assert_eq!(rig.stops(), [false]);
    }

    #[tokio::test]
    async fn game_unloaded_returns_after_live_end_was_tried() {
        let rig = Rig::new().await;
        rig.serve_happy_path().await;
        rig.on_air().await;
        rig.game_unloaded().await;
        assert!(rig.requests().await.contains(&hit("POST", END)));
        assert!(rig.stops().contains(&false));
        assert_eq!(rig.phase(), Phase::Unavailable);
    }

    #[tokio::test]
    async fn a_slow_live_end_does_not_hold_the_unload_past_the_budget() {
        const OVERFLOW: &str = "live/end passou do orçamento de 300 ms";
        const NETWORK_FAIL: &str = "live/end falhou: Network";
        let before = crate::sync::test_support::captured_logs().len();
        let rig = Rig::with(
            &ALL_SCOPES,
            Timing {
                end_budget: ms(300),
                ..quick()
            },
        )
        .await;
        let slow = ResponseTemplate::new(204).set_delay(s(5));
        rig.serve("POST", END, slow, None).await;
        rig.serve_happy_path().await;
        rig.on_air().await;
        let began = Instant::now();
        rig.game_unloaded().await;
        assert!(began.elapsed() < s(1), "{:?}", began.elapsed());
        assert!(rig.requests().await.contains(&hit("POST", END)));
        assert!(rig.stops().contains(&false));
        let new_logs: Vec<String> = crate::sync::test_support::captured_logs()
            .into_iter()
            .skip(before)
            .collect();
        assert!(
            new_logs.iter().any(|line| line.contains(OVERFLOW)),
            "esperava registro de estouro de orçamento, viu: {new_logs:?}"
        );
        assert!(
            !new_logs.iter().any(|line| line.contains(NETWORK_FAIL)),
            "estouro de orçamento não deve parecer falha de rede: {new_logs:?}"
        );
    }

    #[tokio::test]
    async fn app_exit_stops_the_media_even_when_live_end_is_slow() {
        let rig = Rig::with(
            &ALL_SCOPES,
            Timing {
                exit_end_budget: ms(100),
                ..quick()
            },
        )
        .await;
        let slow = ResponseTemplate::new(204).set_delay(s(5));
        rig.serve("POST", END, slow, None).await;
        rig.serve_happy_path().await;
        rig.on_air().await;
        let began = Instant::now();
        rig.app_exiting().await;
        assert!(began.elapsed() < s(1), "{:?}", began.elapsed());
        assert!(rig.requests().await.contains(&hit("POST", END)));
        assert_eq!(rig.stops(), [true]);
        assert_eq!(rig.phase(), Phase::Unavailable);
    }

    #[tokio::test]
    async fn unloading_while_starting_cancels_and_ends() {
        let rig = Rig::new().await;
        rig.serve_happy_path().await;
        rig.media.plan_start(StartPlan::AfterCancel(Duration::ZERO));
        rig.ready().await;
        rig.press_start().await;
        assert!(rig.trail_has("media.start").await);
        rig.game_unloaded().await;
        assert!(rig.media.cancel_seen.load(Ordering::SeqCst));
        assert_eq!(
            lock(&rig.media.returned).as_slice(),
            [Err(MediaProblem::Cancelled)]
        );
        assert!(rig.requests().await.contains(&hit("POST", END)));
        assert_eq!(rig.phase(), Phase::Unavailable);
    }

    #[tokio::test]
    async fn a_cancelled_start_is_polled_until_it_returns() {
        let rig = Rig::new().await;
        rig.serve_happy_path().await;
        rig.media.plan_start(StartPlan::AfterCancel(ms(200)));
        rig.ready().await;
        rig.press_start().await;
        assert!(rig.trail_has("media.start").await);
        rig.game_unloaded().await;
        let back = rig.trail.position("media.start voltou");
        let stopped = rig.trail.position("media.stop(false)");
        assert!(
            back.is_some() && stopped.is_some() && back < stopped,
            "game_unloaded voltou antes da partida: {:?}",
            rig.trail.names()
        );
        assert!(!rig.media.start_dropped.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn a_cancelled_start_that_takes_long_is_reported_and_still_awaited() {
        const SLOW: &str = "a partida cancelada ainda não voltou";
        let slow_lines = || {
            crate::sync::test_support::captured_logs()
                .iter()
                .filter(|line| line.contains(SLOW))
                .count()
        };
        let before = slow_lines();
        let rig = Rig::with(
            &ALL_SCOPES,
            Timing {
                start_back_warning: ms(100),
                ..quick()
            },
        )
        .await;
        rig.serve_happy_path().await;
        let signal = Arc::new(Notify::new());
        rig.media
            .plan_start(StartPlan::AfterSignal(Arc::clone(&signal)));
        rig.ready().await;
        rig.press_start().await;
        assert!(rig.trail_has("media.start").await);

        let service = Arc::clone(&rig.service);
        let unload = tokio::spawn(async move { service.game_unloaded().await });
        assert!(
            wait_for(|| slow_lines() > before).await,
            "o aviso da partida demorada não saiu"
        );
        // O aviso não larga a partida: o descarregar segue esperando por ela.
        assert!(rig.media.cancel_seen.load(Ordering::SeqCst));
        assert!(!unload.is_finished());
        assert!(!rig.trail.has("media.start voltou"));
        assert!(!rig.media.start_dropped.load(Ordering::SeqCst));

        signal.notify_one();
        within("game_unloaded()", unload).await.unwrap();
        let back = rig.trail.position("media.start voltou");
        let stopped = rig.trail.position("media.stop(false)");
        assert!(
            back.is_some() && stopped.is_some() && back < stopped,
            "{:?}",
            rig.trail.names()
        );
        assert_eq!(
            lock(&rig.media.returned).as_slice(),
            [Err(MediaProblem::Cancelled)]
        );
        assert!(!rig.media.start_dropped.load(Ordering::SeqCst));
        assert_eq!(rig.phase(), Phase::Unavailable);
    }

    #[tokio::test]
    async fn ending_while_a_swap_is_in_flight_drops_the_swap_first() {
        let rig = Rig::new().await;
        rig.json_once("POST", START, 200, start_limited()).await;
        rig.json("POST", START, 200, start_with(START_URL, SECOND_TOKEN))
            .await;
        rig.serve_happy_path().await;
        lock(&rig.media.swap_plans).push_back(SwapPlan::Hang);
        rig.live().await;
        rig.media.push(PipelineEvent::Disconnected);
        assert!(rig.trail_has("media.swap").await);
        assert!(
            tokio::time::timeout(CEILING, rig.service.press_end())
                .await
                .is_ok(),
            "press_end() ficou preso atrás da troca"
        );
        let dropped = rig.trail.position("troca largada");
        let ended = rig.trail.position(&hit("POST", END));
        assert!(
            dropped.is_some() && ended.is_some() && dropped < ended,
            "{:?}",
            rig.trail.names()
        );
        assert_eq!(rig.stops(), [false]);
    }

    #[tokio::test]
    async fn a_retry_right_after_an_end_waits_for_live_end() {
        let rig = Rig::new().await;
        let held = ResponseTemplate::new(204).set_delay(ms(200));
        rig.serve("POST", END, held, None).await;
        rig.serve_happy_path().await;
        rig.on_air().await;
        tokio::join!(rig.press_end(), rig.press_start());
        assert!(rig.hits_reach("GET", ALLOWANCE, 2).await);
        let (_, ended_at) = rig.trail.nth(&hit("POST", END), 0).unwrap();
        let (_, retry_at) = rig.trail.nth(&hit("GET", ALLOWANCE), 1).unwrap();
        assert!(
            retry_at >= ended_at + ms(200),
            "o allowance da nova tentativa saiu antes da resposta do live/end"
        );
    }

    // ---- No ar ----

    #[tokio::test]
    async fn a_disconnect_asks_start_again_and_swaps_the_publisher() {
        let rig = Rig::new().await;
        rig.json_once("POST", START, 200, start_limited()).await;
        rig.json("POST", START, 200, start_with(START_URL, SECOND_TOKEN))
            .await;
        rig.serve_happy_path().await;
        rig.on_air().await;
        rig.media.push(PipelineEvent::Disconnected);
        assert!(wait_for(|| !lock(&rig.media.swaps).is_empty()).await);
        assert_eq!(rig.hits("POST", START).await, 2);
        let swaps = lock(&rig.media.swaps).clone();
        assert!(
            swaps.len() == 1 && swaps[0].1 == SECOND_TOKEN,
            "a troca não recebeu a credencial da segunda resposta"
        );
    }

    #[tokio::test]
    async fn ended_in_current_stops_the_media() {
        let rig = Rig::new().await;
        rig.json_once("GET", CURRENT, 200, current_live()).await;
        rig.json("GET", CURRENT, 200, current_ended()).await;
        rig.serve_happy_path().await;
        rig.live().await;
        rig.quiet().await;
        rig.service.advance_clock(CURRENT_EVERY);
        rig.must_reach(Phase::Ended(EndCause::Server(EndReason::TimeLimit)))
            .await;
        assert!(wait_for(|| rig.stops() == vec![false]).await);
        assert_eq!(rig.hits("POST", END).await, 0);
    }

    #[tokio::test]
    async fn the_window_going_to_the_background_reaches_the_machine_and_the_notice_the_port() {
        let rig = Rig::new().await;
        rig.serve_happy_path().await;
        rig.live().await;
        rig.quiet().await;
        rig.service.set_background(true);
        assert!(wait_for(|| rig.notices() == vec![Notice::StillLive]).await);
        // Voltar antes do prazo não avisa nem encerra.
        rig.service.set_background(false);
        rig.quiet().await;
        assert_eq!(rig.notices(), vec![Notice::StillLive]);
        assert_eq!(rig.phase(), Phase::Live);
    }

    #[tokio::test]
    async fn the_conductor_clock_sends_the_tick_of_the_background_limit() {
        let rig = Rig::new().await;
        rig.serve_happy_path().await;
        rig.live().await;
        rig.quiet().await;
        rig.service.set_background(true);
        assert!(wait_for(|| rig.notices() == vec![Notice::StillLive]).await);
        rig.service.advance_clock(BACKGROUND_LIMIT);
        rig.must_reach(Phase::Ended(EndCause::BackgroundTimeout))
            .await;
        assert!(
            wait_for(|| rig.notices() == vec![Notice::StillLive, Notice::EndedInBackground]).await
        );
        // O fim é o de quem desiste: o `live/end` sai e a mídia para sem esperar o DELETE.
        assert!(rig.hits_reach("POST", END, 1).await);
        assert!(wait_for(|| rig.stops() == vec![false]).await);
        // E o aviso de que acabou vem depois do `live/end` e da parada da mídia.
        let end = rig
            .trail
            .position(&hit("POST", END))
            .expect("o live/end saiu");
        let stop = rig
            .trail
            .position("media.stop(false)")
            .expect("a mídia parou");
        let notice = rig
            .trail
            .position("aviso EndedInBackground")
            .expect("o aviso saiu");
        assert!(end < stop && stop < notice, "{:?}", rig.trail.names());
    }

    #[tokio::test]
    async fn a_failed_current_still_answers_the_machine() {
        let rig = Rig::new().await;
        rig.json_once("GET", CURRENT, 200, current_live()).await;
        rig.json("GET", CURRENT, 503, live_unavailable()).await;
        rig.serve_happy_path().await;
        rig.live().await;
        rig.quiet().await;
        rig.media.push(PipelineEvent::Ended(PipelineEnd::Publish(
            FailReason::Closed,
        )));
        rig.must_reach(Phase::Ended(EndCause::MediaClosed)).await;
        assert!(wait_for(|| rig.stops() == vec![false]).await);
        assert_eq!(rig.hits("POST", END).await, 0);
    }

    #[tokio::test]
    async fn a_call_that_dies_still_answers_the_machine() {
        // Sem a resposta de erro, a fase ficaria em `Starting` até o prazo de começar (45 s), bem
        // depois do teto da espera.
        let rig = Rig::new().await;
        rig.serve_happy_path().await;
        rig.session.dies.store(true, Ordering::SeqCst);
        rig.ready().await;
        rig.press_start().await;
        rig.must_reach(Phase::Blocked(Block::Unreachable)).await;
        assert_eq!(rig.hits("POST", START).await, 0);

        rig.session.dies.store(false, Ordering::SeqCst);
        rig.media.plan_start(StartPlan::Panic);
        rig.press_start().await;
        rig.must_reach(Phase::Ready).await;
        rig.press_start().await;
        rig.must_reach(Phase::Ended(EndCause::StartFailed)).await;
        assert_eq!(lock(&rig.media.starts).len(), 1);
    }

    // ---- Tentativas ----

    #[tokio::test]
    async fn a_late_answer_of_an_old_attempt_never_reaches_a_new_one() {
        let rig = Rig::new().await;
        // A primeira resposta chega no meio da tentativa seguinte, antes da dela.
        let late = ResponseTemplate::new(200)
            .set_body_json(start_limited())
            .set_delay(ms(800));
        rig.serve("POST", START, late, Some(1)).await;
        let second = ResponseTemplate::new(200)
            .set_body_json(start_with(START_URL, SECOND_TOKEN))
            .set_delay(ms(1500));
        rig.serve("POST", START, second, None).await;
        rig.serve_happy_path().await;
        rig.ready().await;
        rig.press_start().await;
        assert!(rig.hits_reach("POST", START, 1).await);
        rig.press_end().await;
        rig.press_start().await;
        assert!(wait_for(|| !lock(&rig.media.starts).is_empty()).await);
        let starts = lock(&rig.media.starts).clone();
        assert!(
            starts.len() == 1 && starts[0].1 == SECOND_TOKEN,
            "a mídia começou com a resposta da tentativa anterior"
        );
    }

    #[tokio::test]
    async fn a_cancelled_start_of_an_old_attempt_never_fails_the_new_one() {
        let rig = Rig::new().await;
        rig.serve_happy_path().await;
        rig.media.plan_start(StartPlan::AfterCancel(ms(200)));
        rig.ready().await;
        rig.press_start().await;
        assert!(rig.trail_has("media.start").await);
        rig.press_end().await;
        rig.press_start().await;
        rig.must_reach(Phase::AwaitingVideo).await;

        assert_eq!(lock(&rig.media.starts).len(), 2);
        let first_back = rig.trail.position("media.start voltou");
        let second_start = rig.trail.nth("media.start", 1).map(|(i, _)| i);
        assert!(
            first_back.is_some() && second_start.is_some() && first_back < second_start,
            "{:?}",
            rig.trail.names()
        );
        assert!(!lock(&rig.views)
            .iter()
            .any(|v| v.phase == Phase::Ended(EndCause::StartFailed)));
    }

    // ---- Segredos ----

    #[tokio::test]
    async fn the_credential_never_reaches_a_log_a_view_or_an_error() {
        // A captura é do processo inteiro: instalada e no nível mais detalhado antes de a
        // transmissão começar, e conferida por uma linha de controle.
        crate::sync::test_support::captured_logs();
        log::set_max_level(log::LevelFilter::Trace);
        const CONTROL: &str = "linha de controle da captura do condutor 5c41e0";
        info!(target: "live", "{CONTROL}");
        assert!(
            crate::sync::test_support::captured_logs()
                .iter()
                .any(|line| line.contains(CONTROL)),
            "a captura do log não está funcionando"
        );

        // Valores só deste teste: outro teste do processo nunca os registra.
        const HOST: &str = "no-unico-do-condutor.test";
        const ROUTE: &str = "rota-unica-do-condutor";
        const TOKEN: &str = "CREDENCIAL-UNICA-DO-CONDUTOR-1";
        const SWAP_HOST: &str = "troca-unica-do-condutor.test";
        const SWAP_ROUTE: &str = "rota-da-troca-do-condutor";
        const SWAP_TOKEN: &str = "CREDENCIAL-UNICA-DO-CONDUTOR-2";
        let url = format!("https://{HOST}/{ROUTE}/whip");
        let swap_url = format!("https://{SWAP_HOST}/{SWAP_ROUTE}/whip");

        let rig = Rig::new().await;
        rig.json_once("POST", START, 200, start_with(&url, TOKEN))
            .await;
        rig.json_once("POST", START, 200, start_with(&swap_url, SWAP_TOKEN))
            .await;
        rig.json("POST", START, 200, start_with(&url, TOKEN)).await;
        rig.serve_happy_path().await;

        // Uma transmissão inteira: começar, ficar no ar, cair, trocar, voltar e encerrar.
        rig.live().await;
        rig.media.push(PipelineEvent::Stats {
            publish: PublishStats::default(),
            feed: FeedStats::default(),
        });
        rig.media.push(PipelineEvent::Disconnected);
        assert!(wait_for(|| !lock(&rig.media.swaps).is_empty()).await);
        rig.media.push(PipelineEvent::Connected);
        rig.must_reach(Phase::Live).await;
        rig.press_end().await;

        // E uma que falha: a mídia recusa a partida.
        rig.media.plan_start(StartPlan::Fail(MediaProblem::Refused));
        rig.press_start().await;
        rig.must_reach(Phase::Ended(EndCause::StartFailed)).await;
        rig.quiet().await;

        // Os segredos circularam até a mídia: o teste não passa por eles terem ficado parados.
        let starts = lock(&rig.media.starts).clone();
        let swaps = lock(&rig.media.swaps).clone();
        assert!(
            starts.len() == 2 && starts.iter().all(|(u, t)| *u == url && t == TOKEN),
            "a partida não recebeu a ingestão"
        );
        assert!(
            swaps.len() == 1 && swaps[0].0 == swap_url && swaps[0].1 == SWAP_TOKEN,
            "a troca não recebeu a ingestão"
        );

        let logs = crate::sync::test_support::captured_logs();
        let stats = stats_line(&PublishStats::default(), &FeedStats::default());
        assert!(
            logs.contains(&stats),
            "a linha de diagnóstico dos Stats não foi registrada"
        );
        let mut seen = logs;
        seen.extend(lock(&rig.views).iter().map(|view| format!("{view:?}")));
        for returned in lock(&rig.media.returned).iter() {
            seen.push(format!("{returned:?}"));
        }
        for (i, needle) in [
            TOKEN, SWAP_TOKEN, ROUTE, SWAP_ROUTE, HOST, SWAP_HOST, "ice-pwd",
        ]
        .iter()
        .enumerate()
        {
            assert!(
                !seen.iter().any(|line| line.contains(needle)),
                "o valor secreto número {i} apareceu no log, numa vista ou num erro"
            );
        }
    }

    // ---- As portas de verdade ----

    #[test]
    fn each_pipeline_error_maps_to_its_media_problem() {
        use std::io::ErrorKind;
        let cases = [
            (PipelineError::BadUrl, MediaProblem::Failed),
            (PipelineError::NoAddress, MediaProblem::Failed),
            (
                PipelineError::Feed(FeedError::GpuSession),
                MediaProblem::Gpu,
            ),
            (
                PipelineError::Feed(FeedError::NoEncoder),
                MediaProblem::Encoder,
            ),
            (
                PipelineError::Feed(FeedError::MissingCodecs {
                    libx264: false,
                    libopus: true,
                }),
                MediaProblem::Encoder,
            ),
            (
                PipelineError::Feed(FeedError::Spawn(ErrorKind::NotFound)),
                MediaProblem::Encoder,
            ),
            (
                PipelineError::Feed(FeedError::EncoderDidNotStart),
                MediaProblem::Encoder,
            ),
            (
                PipelineError::Feed(FeedError::EncoderExited(Some(1))),
                MediaProblem::Encoder,
            ),
            (PipelineError::Feed(FeedError::Busy), MediaProblem::Encoder),
            (
                PipelineError::Feed(FeedError::SoundPort(ErrorKind::AddrInUse)),
                MediaProblem::Encoder,
            ),
            (
                PipelineError::Publish(PublishError::NoRoute),
                MediaProblem::Failed,
            ),
            (
                PipelineError::Publish(PublishError::Socket(ErrorKind::TimedOut)),
                MediaProblem::Failed,
            ),
            (
                PipelineError::Publish(PublishError::AnswerRejected),
                MediaProblem::Failed,
            ),
            (
                PipelineError::Whip(WhipError::Status(403)),
                MediaProblem::Refused,
            ),
            (
                PipelineError::Whip(WhipError::Network),
                MediaProblem::Refused,
            ),
            (
                PipelineError::Whip(WhipError::BadAnswer),
                MediaProblem::Refused,
            ),
            (
                PipelineError::Whip(WhipError::BadCredential),
                MediaProblem::Refused,
            ),
            (PipelineError::Cancelled, MediaProblem::Cancelled),
            (PipelineError::Ended, MediaProblem::Failed),
        ];
        for (error, expected) in cases {
            assert_eq!(media_problem_from(&error), expected, "{error:?}");
        }
    }

    #[tokio::test]
    async fn stopping_the_real_media_port_without_a_pipeline_does_nothing() {
        let mut media = RealMedia::default();
        assert!(media.try_event().is_none());
        tokio::time::timeout(CEILING, media.stop(false))
            .await
            .unwrap();
        tokio::time::timeout(CEILING, media.stop(true))
            .await
            .unwrap();
        assert!(media.try_event().is_none());
    }

    /// Um valor qualquer no lugar da `Pipeline`: o número dele e onde o excedente se anota.
    struct Held {
        id: u32,
        surplus: Arc<Mutex<Vec<u32>>>,
    }

    fn note_surplus(held: Held) {
        lock(&held.surplus).push(held.id);
    }

    fn held_id(slot: &Slot<Held>) -> Option<u32> {
        lock(slot).as_ref().map(|held| held.id)
    }

    /// Uma troca largada enquanto espera o servidor (o condutor solta o futuro dela) devolve o
    /// valor ao lugar, onde o encerramento o encontra.
    #[tokio::test]
    async fn a_lease_dropped_midway_puts_the_value_back() {
        let surplus = Arc::new(Mutex::new(Vec::new()));
        let slot: Slot<Held> = Arc::new(Mutex::new(Some(Held {
            id: 1,
            surplus: Arc::clone(&surplus),
        })));
        let lent = Arc::clone(&slot);
        let mut swap = Box::pin(async move {
            let mut lease = Lease::take(&lent, note_surplus).unwrap();
            assert_eq!(lease.get().map(|held| held.id), Some(1));
            std::future::pending::<()>().await;
        });
        let first = std::future::poll_fn(|cx| Poll::Ready(swap.as_mut().poll(cx))).await;
        assert!(first.is_pending());
        // Emprestado, o valor sai do lugar.
        assert_eq!(held_id(&slot), None);
        assert!(Lease::take(&slot, note_surplus).is_none());
        drop(swap);
        assert_eq!(held_id(&slot), Some(1));
        assert!(lock(&surplus).is_empty());
    }

    /// Se outro valor ocupou o lugar durante o empréstimo, soltar o empréstimo não o troca: o
    /// emprestado vai para o excedente.
    #[test]
    fn a_lease_never_overwrites_a_newer_value() {
        let surplus = Arc::new(Mutex::new(Vec::new()));
        let held = |id| Held {
            id,
            surplus: Arc::clone(&surplus),
        };
        let slot: Slot<Held> = Arc::new(Mutex::new(Some(held(1))));
        let lease = Lease::take(&slot, note_surplus).unwrap();
        *lock(&slot) = Some(held(2));
        drop(lease);
        assert_eq!(held_id(&slot), Some(2));
        assert_eq!(*lock(&surplus), [1]);
    }

    fn ffmpeg_bin() -> PathBuf {
        std::env::var_os("FFMPEG_BIN")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("ffmpeg"))
    }

    /// Com o FFmpeg de verdade: a partida passa do alimentador e só falha na oferta.
    #[tokio::test]
    #[ignore]
    async fn the_real_media_port_maps_a_refused_offer_to_refused() {
        let _tap = crate::live::TAP_TEST_LOCK.lock().await;
        crate::live::tap().reset_session();
        let server = MockServer::builder().start().await;
        Mock::given(method("POST"))
            .and(path("/whip"))
            .respond_with(ResponseTemplate::new(403))
            .mount(&server)
            .await;
        let mut media = RealMedia::default();
        let ingest = Ingest {
            url: Secret::new(format!("{}/whip", server.uri())),
            token: Secret::new("SEGREDO-DE-TESTE-123".into()),
            token_expires_at: Utc::now() + TimeDelta::hours(1),
        };
        let result = media.start(ingest, ffmpeg_bin(), Cancel::default()).await;
        assert_eq!(result, Err(MediaProblem::Refused));
        assert_eq!(
            server.received_requests().await.unwrap_or_default().len(),
            1
        );
        tokio::time::timeout(CEILING, media.stop(false))
            .await
            .unwrap();
        assert!(media.try_event().is_none());
    }
}
