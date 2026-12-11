//! A sessão de uma transmissão ao vivo como máquina de estados, sem E/S.
//!
//! Tudo o que acontece entra como `Input` (o que o condutor sabe, as respostas do servidor, os
//! eventos da mídia, os botões, o relógio) e tudo o que deve ser feito sai como `Effect`. A
//! máquina não chama rede, não lê relógio e não tem tarefa assíncrona: o tempo entra por `Now`
//! em cada chamada, e o condutor pergunta a `Machine::next_wake` quando mandar o próximo
//! `Tick`. Por isso ela é a parte da transmissão que se testa por inteiro sem rede.
//!
//! Três regras atravessam todas as transições: nunca dois `StartMedia` na mesma tentativa;
//! nunca um `live/end` sobre uma transmissão que o servidor já encerrou; toda mídia pedida é
//! parada. A máquina também só aceita o resultado que está esperando: a resposta atrasada de
//! uma chamada que ela já abandonou não muda nada.
//!
//! A credencial de envio (`Ingest`) só passa por aqui para sair num efeito; nada que a guarde
//! deriva `Debug`.

use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use live_feed::FeedEnd;
use live_publish::FailReason;

use super::api::{Allowance, CurrentLive, EndReason, Ingest, LiveState, Refusal, StartAnswer};
use super::pipeline::{PipelineEnd, PipelineEvent};
use crate::alvanista::client::LiveEntitlement;

/// Prazo total de começar: do botão até o servidor dizer que a transmissão está no ar.
pub(crate) const START_DEADLINE: Duration = Duration::from_secs(45);
/// A primeira consulta ao `current`, contada da primeira conexão da mídia.
pub(crate) const CURRENT_FIRST: Duration = Duration::from_secs(2);
/// O ritmo das consultas ao `current` depois da primeira.
pub(crate) const CURRENT_EVERY: Duration = Duration::from_secs(10);
/// De quanto em quanto tempo a sessão de jogo é sincronizada com a transmissão no ar.
pub(crate) const SYNC_EVERY: Duration = Duration::from_secs(30 * 60);
/// Quanto antes do fim da credencial a renovação começa (só em plano sem limite).
pub(crate) const RENEW_BEFORE: Duration = Duration::from_secs(5 * 60);
/// O mínimo entre a credencial entrar em uso e a renovação seguinte, digam o que disserem os
/// relógios: com o relógio local adiantado, toda validade parece vencida, e sem piso cada troca
/// pediria outra no mesmo instante.
pub(crate) const RENEW_FLOOR: Duration = Duration::from_secs(5 * 60);
/// Quanto dura a tentativa de reconectar depois de uma queda.
pub(crate) const RECONNECT_WINDOW: Duration = Duration::from_secs(30);
/// O intervalo entre uma tentativa de reconexão que falhou e a seguinte.
pub(crate) const RECONNECT_RETRY: Duration = Duration::from_secs(3);
/// Quanto a mídia espera a primeira conexão depois de a oferta ser aceita (vai para a
/// `Pipeline`, não é um prazo da máquina).
pub(crate) const FIRST_CONNECTION: Duration = Duration::from_secs(15);
/// Até quanto depois de uma troca de publicador que falhou um fechamento da sessão de mídia
/// ainda é consequência da troca, e não o servidor fechando uma transmissão sadia.
pub(crate) const SWAP_AFTERMATH: Duration = Duration::from_secs(10);
/// Quanto a janela pode ficar na bandeja com a transmissão no ar: o jogo fica pausado e quem
/// assiste vê um quadro parado. Passado o prazo, a transmissão é encerrada.
pub(crate) const BACKGROUND_LIMIT: Duration = Duration::from_secs(10 * 60);
/// Até quanto depois do toque a resposta do plano ainda começa a transmissão sozinha. Passado o
/// prazo, a resposta só deixa a fase pronta: quem tocou e seguiu em frente não vai ao ar depois.
pub(crate) const START_INTENT_LIMIT: Duration = Duration::from_secs(10);

/// O instante de uma entrada, nos dois relógios: o monotônico para os prazos, o de parede para
/// comparar com as horas que o servidor manda.
#[derive(Clone, Copy)]
pub(crate) struct Now {
    pub mono: Instant,
    pub utc: DateTime<Utc>,
}

/// Por que a transmissão não pode começar agora.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Block {
    /// Falta a permissão de transmitir ou a do diário de jogo, ou a autorização acabou.
    NeedsAuth,
    /// O check-in automático está desligado: transmitir criaria um cartão que a pessoa desligou.
    AutoCheckinOff,
    /// O jogo desenha pela placa de vídeo, e a transmissão só copia quadros de CPU.
    GpuGame,
    /// Sem FFmpeg ou sem os codecs.
    NoFfmpeg,
    /// O jogo não tem identificação no catálogo.
    NoCatalogGame,
    /// A transmissão está pausada no servidor.
    Paused,
    /// O tempo de hoje acabou.
    DailyLimit { resets_at: Option<DateTime<Utc>> },
    /// O orçamento do período acabou.
    Budget { resets_at: Option<DateTime<Utc>> },
    /// O plano não inclui transmissão.
    Tier,
    /// O check-in da sessão é privado: o seletor do painel diz isso (parada local) ou o
    /// servidor recusou o início por esse motivo.
    VisibilityPrivate,
    /// Não há sessão de jogo (cartão) para transmitir.
    NoSession,
    /// O servidor está sem capacidade agora.
    Capacity,
    /// O servidor não respondeu de um jeito que o ReEmu entenda.
    Unreachable,
}

/// Por que uma transmissão acabou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EndCause {
    /// O servidor encerrou, com este motivo (o botão de encerrar também vira `Host`).
    Server(EndReason),
    /// O FFmpeg saiu, travou ou parou de aceitar escrita.
    EncoderStopped,
    /// O jogo passou a desenhar pela placa de vídeo.
    GpuGame,
    /// A conexão caiu e não voltou.
    ConnectionLost,
    /// A sessão de mídia fechou com a transmissão ainda aberta no servidor.
    MediaClosed,
    /// A transmissão não chegou a começar.
    StartFailed,
    /// A autorização acabou no ar.
    AuthEnded,
    /// A janela ficou na bandeja além de `BACKGROUND_LIMIT`.
    BackgroundTimeout,
}

/// O que a pessoa precisa saber e não está olhando a janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Notice {
    /// A janela foi para a bandeja e a transmissão segue no ar.
    StillLive,
    /// A transmissão foi encerrada porque a janela não voltou a tempo.
    EndedInBackground,
}

/// A fase da transmissão, como a tela a mostra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Phase {
    Unavailable,
    Blocked(Block),
    Ready,
    Starting,
    AwaitingVideo,
    Live,
    Reconnecting,
    Ended(EndCause),
}

impl Phase {
    /// Há uma tentativa de transmitir: uma transmissão aberta ou sendo aberta ou retomada. O
    /// `match` não tem caso coringa, para que uma fase nova tenha de ser classificada aqui.
    pub(crate) fn on_air(&self) -> bool {
        match self {
            Phase::Starting | Phase::AwaitingVideo | Phase::Live | Phase::Reconnecting => true,
            Phase::Unavailable | Phase::Blocked(_) | Phase::Ready | Phase::Ended(_) => false,
        }
    }
}

/// O que o condutor sabe sem perguntar ao servidor de transmissão.
#[derive(Debug, Clone)]
pub(crate) struct Facts {
    pub in_game: bool,
    pub entitlement: Option<LiveEntitlement>,
    pub scope_live: bool,
    pub scope_gamelog: bool,
    pub auto_checkin: bool,
    /// A visibilidade das preferências do Meu Log é `private`: o cartão do check-in é privado e o
    /// servidor recusaria a transmissão.
    pub visibility_private: bool,
    pub gpu_game: bool,
    pub ffmpeg_ok: bool,
    pub catalog_game: bool,
}

/// O que acontece. Sem `Debug`: a resposta do `start` leva a credencial.
pub(crate) enum Input {
    /// O que o condutor sabe agora, mandado a cada mudança.
    Facts(Facts),
    /// A resposta de `Effect::FetchAllowance`.
    Allowance(Result<Allowance, Refusal>),
    /// O botão de transmitir (também o "tentar de novo").
    StartPressed,
    /// O botão de encerrar.
    EndPressed,
    /// O jogo foi descarregado.
    GameUnloaded,
    /// O aplicativo está fechando.
    AppExiting,
    /// A janela foi para a bandeja (`true`) ou voltou (`false`).
    Background(bool),
    /// O resultado de `Effect::EnsureSession`: o `session_id` do cartão, depois do `sync`.
    SessionReady(Result<i64, SessionProblem>),
    /// A resposta de `Effect::CallStart`.
    StartAnswered(Result<StartAnswer, Refusal>),
    /// `Pipeline::start` (de `StartMedia`) ou `swap_publisher` (de `SwapMedia`) voltou.
    MediaStarted(Result<(), MediaProblem>),
    /// Um evento da mídia.
    Media(PipelineEvent),
    /// A resposta de `Effect::PollCurrent`.
    Current(Result<Option<CurrentLive>, Refusal>),
    /// O relógio, mandado quando `Machine::next_wake` chega.
    Tick,
}

/// Por que a sessão de jogo não ficou pronta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SessionProblem {
    /// O `sync` respondeu sem cartão.
    NoCard,
    /// O `sync` falhou.
    Failed,
}

/// Por que a mídia não começou (ou a troca de publicador não deu certo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MediaProblem {
    /// O FFmpeg não subiu.
    Encoder,
    /// O jogo desenha pela placa de vídeo.
    Gpu,
    /// O servidor de mídia recusou a oferta.
    Refused,
    /// Outra falha.
    Failed,
    /// A partida foi cancelada.
    Cancelled,
}

/// O que o condutor deve fazer, na ordem da lista. Sem `Debug`: `StartMedia` e `SwapMedia`
/// levam a credencial.
pub(crate) enum Effect {
    /// Consultar o `allowance` e devolver `Input::Allowance`.
    FetchAllowance,
    /// Sincronizar a sessão de jogo (`play-sessions/sync`) e devolver `Input::SessionReady`.
    EnsureSession,
    /// Chamar o `start` desta sessão de jogo e devolver `Input::StartAnswered`.
    CallStart { session_id: i64 },
    /// Iniciar a mídia com esta ingestão e devolver `Input::MediaStarted`.
    StartMedia { ingest: Ingest },
    /// Trocar o publicador da mídia por esta ingestão e devolver `Input::MediaStarted`.
    SwapMedia { ingest: Ingest },
    /// Cancelar o que ainda estiver a caminho de começar (sessão, `start`, partida da mídia).
    CancelStart,
    /// Parar a mídia; com `wait_delete`, esperando o DELETE do recurso WHIP. Só a saída do app
    /// espera: o condutor executa o fim no próprio laço, e uma espera pelo servidor de mídia
    /// seguraria qualquer comando seguinte. Nas outras saídas o DELETE segue sozinho.
    StopMedia { wait_delete: bool },
    /// Consultar o `current` e devolver `Input::Current`.
    PollCurrent,
    /// Encerrar a transmissão no servidor (`live/end`).
    CallEnd,
    /// O estado visível mudou: emitir o evento com `Machine::view`. A resposta da partida em
    /// `Starting` muda a vista (endereço da página, limites) sem `Changed`: a interface a recebe
    /// no `Changed` seguinte.
    Changed,
    /// Avisar a pessoa, fora da janela. Vem depois dos outros efeitos na lista, e o condutor o
    /// pede por último, depois do `live/end` e da parada da mídia da mesma entrada.
    Notify(Notice),
}

/// O que a tela mostra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct View {
    pub phase: Phase,
    pub unlimited: bool,
    pub max_seconds: Option<u32>,
    pub daily_seconds_left: Option<u32>,
    pub started_at: Option<DateTime<Utc>>,
    pub ends_at: Option<DateTime<Utc>>,
    pub viewers: u32,
    pub watch_url: Option<String>,
}

/// O intervalo entre uma renovação da credencial que falhou e a seguinte.
const RENEW_RETRY: Duration = Duration::from_secs(30);
/// O mais longe que uma hora do servidor vai no relógio local (a soma no `Instant` não pode
/// estourar).
const FARTHEST: Duration = Duration::from_secs(366 * 24 * 60 * 60);

/// A consulta ao `allowance`: uma por vez.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum AllowanceCall {
    #[default]
    Idle,
    /// A caminho; a resposta vale.
    Pending,
    /// A caminho, mas pedida antes de o portão parar numa condição local, ou antes de uma
    /// transmissão começar: a resposta é ignorada. Se quem assentou a fase depois do pedido foi
    /// o portão, ele é consultado de novo e, aberto, pede outra; se foi uma tentativa de
    /// transmitir (um fim, a recusa do `start`, a sessão sem cartão), a resposta só é
    /// descartada e a fase fica.
    Stale,
}

/// Os números do plano que a vista mostra.
#[derive(Default)]
struct PlanView {
    unlimited: bool,
    max_seconds: Option<u32>,
    daily_seconds_left: Option<u32>,
}

/// Os números da última transmissão que a vista mostra.
#[derive(Default)]
struct AirView {
    started_at: Option<DateTime<Utc>>,
    ends_at: Option<DateTime<Utc>>,
    viewers: u32,
    watch_url: Option<String>,
}

/// Para que serve a sincronização da sessão a caminho.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SessionCall {
    /// A da partida: o `session_id` que o `start` leva.
    Begin,
    /// A periódica no ar: o resultado é ignorado.
    Sync,
}

/// Para que serve o `start` a caminho.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StartCall {
    /// O da partida: a resposta inicia a mídia.
    Begin,
    /// O da reconexão: a resposta troca o publicador.
    Reconnect,
    /// O da renovação da credencial: a resposta troca o publicador.
    Renew,
    /// A mídia voltou sozinha antes da resposta: ela é descartada.
    Discard,
}

/// Para que serve a consulta ao `current` a caminho.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PollCall {
    /// A do ritmo de 10 s.
    Regular,
    /// A que decide uma queda (`Air::decision`), pedida depois dela.
    Decide,
}

/// O fim de uma queda quando o `current` diz que a transmissão segue aberta (ou falha).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fallback {
    /// A conexão não voltou: o ReEmu encerra no servidor.
    ConnectionLost,
    /// A sessão de mídia fechou sem culpa de uma troca: encerra só aqui, sem `live/end`.
    MediaClosed,
}

/// Para que serve a troca de publicador a caminho.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SwapFor {
    Reconnect,
    Renew,
}

/// Uma troca de publicador a caminho, com o fim da credencial que ela põe em uso, no relógio
/// local e como o servidor o mandou.
#[derive(Clone, Copy)]
struct Swap {
    purpose: SwapFor,
    token_expires: Instant,
    token_expires_at: DateTime<Utc>,
}

/// A transmissão em andamento: o que está a caminho e os prazos armados. Fora do ar é o valor
/// padrão, e cada transmissão começa com um novo; por isso o resultado atrasado de uma
/// chamada abandonada não acha nada à sua espera.
#[derive(Default)]
struct Air {
    /// O prazo de começar, até o servidor dizer que está no ar.
    start_deadline: Option<Instant>,
    /// A sessão de jogo do cartão.
    session_id: Option<i64>,
    session_call: Option<SessionCall>,
    start_call: Option<StartCall>,
    /// O `start` já respondeu `Ok`: há uma transmissão no servidor para o `live/end`.
    opened: bool,
    /// `StartMedia` saiu: toda saída do ar pede `StopMedia`.
    media_requested: bool,
    /// O resultado de `StartMedia` ainda não voltou.
    media_starting: bool,
    /// A mídia acabou sozinha (`Media(Ended(_))`): nada mais vai para ela além de `StopMedia`.
    media_ended: bool,
    swap: Option<Swap>,
    /// Quando falhou a última troca de publicador.
    swap_failed_at: Option<Instant>,
    /// A mídia já conectou alguma vez: a transmissão passou de `Starting`.
    connected_once: bool,
    /// O servidor já disse que a transmissão está no ar.
    went_live: bool,
    /// Plano sem limite: a credencial é renovada antes de acabar.
    unlimited: bool,
    /// O fim da credencial em uso, no relógio local.
    token_expires: Option<Instant>,
    /// O fim da credencial em uso como o servidor o mandou: uma renovação só troca por uma
    /// credencial que acabe depois dele, comparação que não depende do relógio local.
    token_expires_at: Option<DateTime<Utc>>,
    /// Quando a credencial em uso entrou em uso (a resposta da partida, ou a volta de uma troca
    /// que deu certo): nenhuma renovação sai antes de `RENEW_FLOOR` depois disto.
    token_since: Option<Instant>,
    /// A transmissão que a partida abriu. Uma resposta da reconexão, da renovação ou do
    /// `current` com outra não é desta: o servidor já encerrou esta.
    live_id: Option<String>,
    /// A próxima consulta ao `current`.
    poll_at: Option<Instant>,
    poll_call: Option<PollCall>,
    /// Uma queda que espera o `current` decidir. Enquanto ela espera, nenhum prazo corre.
    decision: Option<Fallback>,
    /// A próxima sincronização da sessão no ar.
    sync_at: Option<Instant>,
    /// A próxima renovação da credencial (ou nova tentativa dela).
    renew_at: Option<Instant>,
    /// O fim da janela de reconexão.
    window_end: Option<Instant>,
    /// A próxima tentativa de reconexão.
    retry_at: Option<Instant>,
    /// O prazo da janela na bandeja: armado uma vez por estada na bandeja, vale em todas as
    /// fases no ar e sai com a transmissão (`leave` zera a `Air` inteira).
    background_end: Option<Instant>,
}

impl Air {
    fn media_alive(&self) -> bool {
        self.media_requested && !self.media_ended
    }

    /// A sessão de jogo, se nada estiver a caminho do `start` nem da mídia: uma chamada por vez.
    fn idle_session(&self) -> Option<i64> {
        let idle = self.start_call.is_none() && self.swap.is_none() && self.media_alive();
        self.session_id.filter(|_| idle)
    }

    /// Marca a renovação para `at`, nunca antes do piso depois de a credencial em uso entrar em
    /// uso. Todo caminho que marca a renovação passa por aqui, então nenhum `CallStart` de
    /// renovação sai antes do piso.
    fn arm_renewal(&mut self, at: Instant) {
        let floor = self.token_since.map(|since| since + RENEW_FLOOR);
        self.renew_at = Some(floor.map_or(at, |floor| at.max(floor)));
    }

    /// A credencial que acaba em `at` rende mais que a em uso?
    fn extends(&self, at: DateTime<Utc>) -> bool {
        self.token_expires_at.map_or(true, |in_use| at > in_use)
    }

    /// `live_id` é a transmissão que a partida abriu?
    fn is_ours(&self, live_id: &str) -> bool {
        self.live_id.as_deref().map_or(true, |ours| ours == live_id)
    }
}

/// Como uma transmissão sai do ar.
#[derive(Clone, Copy)]
struct Leave {
    cancel_start: bool,
    /// Pede `live/end`, se o `start` chegou a responder `Ok`.
    call_end: bool,
    /// O `StopMedia` espera o DELETE: só na saída do app.
    wait_delete: bool,
}

impl Leave {
    /// O servidor decidiu (ou recusou): não há `live/end` a chamar.
    const QUIET: Leave = Leave {
        cancel_start: false,
        call_end: false,
        wait_delete: false,
    };
    /// O ReEmu decidiu sozinho (a mídia ou a conexão): encerra no servidor.
    const LOCAL: Leave = Leave {
        cancel_start: false,
        call_end: true,
        wait_delete: false,
    };
    /// A pessoa ou o prazo desistiram: cancela o que estiver a caminho e encerra no servidor.
    fn giving_up(wait_delete: bool) -> Leave {
        Leave {
            cancel_start: true,
            call_end: true,
            wait_delete,
        }
    }
}

/// Os efeitos de uma entrada, montados na ordem fixa: `CancelStart`, `Changed`, o trabalho na
/// ordem em que foi pedido, `CallEnd`, `StopMedia`. A fase já é a final quando a lista sai: a
/// tela não espera o `live/end` nem o DELETE para mudar.
#[derive(Default)]
struct Out {
    cancel_start: bool,
    changed: bool,
    work: Vec<Effect>,
    call_end: bool,
    stop_media: Option<bool>,
    notices: Vec<Notice>,
}

impl Out {
    fn into_effects(self) -> Vec<Effect> {
        let mut effects = Vec::with_capacity(self.work.len() + 4 + self.notices.len());
        if self.cancel_start {
            effects.push(Effect::CancelStart);
        }
        if self.changed {
            effects.push(Effect::Changed);
        }
        effects.extend(self.work);
        if self.call_end {
            effects.push(Effect::CallEnd);
        }
        if let Some(wait_delete) = self.stop_media {
            effects.push(Effect::StopMedia { wait_delete });
        }
        effects.extend(self.notices.into_iter().map(Effect::Notify));
        effects
    }
}

/// A sessão de uma transmissão. Ver a documentação do módulo.
pub(crate) struct Machine {
    phase: Phase,
    /// O último `Facts`: o "tentar de novo" passa pelo portão sem esperar outro.
    facts: Option<Facts>,
    allowance: AllowanceCall,
    /// A fase fora do ar foi deixada por uma tentativa de transmitir (um fim, a recusa do
    /// `start`, a sessão sem cartão), e o portão não foi consultado desde então.
    settled_by_attempt: bool,
    /// O toque saiu de um fim voluntário: a resposta do plano que libera a transmissão a
    /// começa, sem um segundo toque. Qualquer outra decisão de fase a apaga.
    start_intent: Option<Instant>,
    /// A janela está na bandeja. Lembrado em toda fase, no ar ou fora dele: uma transmissão que
    /// começa com a janela já escondida nasce com o prazo armado.
    in_background: bool,
    plan: PlanView,
    shown: AirView,
    air: Air,
    /// O instante da última entrada: `next_wake` nunca devolve um instante anterior a ele.
    last_now: Option<Instant>,
}

impl Default for Machine {
    fn default() -> Self {
        Self {
            phase: Phase::Unavailable,
            facts: None,
            allowance: AllowanceCall::Idle,
            settled_by_attempt: false,
            start_intent: None,
            in_background: false,
            plan: PlanView::default(),
            shown: AirView::default(),
            air: Air::default(),
            last_now: None,
        }
    }
}

impl Machine {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn phase(&self) -> &Phase {
        &self.phase
    }

    /// Trata uma entrada e devolve o que o condutor deve fazer, na ordem.
    ///
    /// Num `Tick` em que vários prazos venceram, cada fase os trata numa ordem fixa, e um prazo
    /// que encerra ou desiste dispensa os seguintes. Em toda fase no ar o prazo da janela na
    /// bandeja vem primeiro; depois, em `Starting`, o prazo de começar; em `AwaitingVideo`, o
    /// prazo de começar e depois a consulta ao `current`; em `Live`, a consulta ao `current`, a
    /// sincronização da sessão e a renovação da credencial; em `Reconnecting`, o fim da janela
    /// e depois a nova tentativa.
    pub(crate) fn handle(&mut self, now: Now, input: Input) -> Vec<Effect> {
        self.last_now = Some(now.mono);
        let mut out = Out::default();
        match self.phase {
            Phase::Starting => self.starting(now, input, &mut out),
            Phase::AwaitingVideo => self.awaiting_video(now, input, &mut out),
            Phase::Live => self.live(now, input, &mut out),
            Phase::Reconnecting => self.reconnecting(now, input, &mut out),
            Phase::Unavailable | Phase::Blocked(_) | Phase::Ready | Phase::Ended(_) => {
                self.off_air(now, input, &mut out)
            }
        }
        self.keep_renewal_armed(now);
        out.into_effects()
    }

    /// Quando o condutor deve mandar o próximo `Tick`: o mais cedo dos prazos que valem na
    /// fase, nunca antes da última entrada. `None` fora do ar e enquanto uma queda espera o
    /// `current` decidir.
    pub(crate) fn next_wake(&self) -> Option<Instant> {
        if self.air.decision.is_some() {
            return None;
        }
        let air = &self.air;
        let background = air.background_end;
        let armed = match self.phase {
            Phase::Starting => [air.start_deadline, None, None, background],
            Phase::AwaitingVideo => [air.start_deadline, air.poll_at, None, background],
            Phase::Live => [air.poll_at, air.sync_at, air.renew_at, background],
            Phase::Reconnecting => [air.window_end, air.retry_at, None, background],
            Phase::Unavailable | Phase::Blocked(_) | Phase::Ready | Phase::Ended(_) => {
                return None;
            }
        };
        let earliest = armed.into_iter().flatten().min()?;
        Some(self.last_now.map_or(earliest, |last| earliest.max(last)))
    }

    pub(crate) fn view(&self) -> View {
        View {
            phase: self.phase.clone(),
            unlimited: self.plan.unlimited,
            max_seconds: self.plan.max_seconds,
            daily_seconds_left: self.plan.daily_seconds_left,
            started_at: self.shown.started_at,
            ends_at: self.shown.ends_at,
            viewers: self.shown.viewers,
            watch_url: self.shown.watch_url.clone(),
        }
    }

    // ---- Fora do ar: o portão de entrada ----

    /// `Unavailable`, `Blocked`, `Ready` e `Ended`. O portão decide a fase; `Changed` sai
    /// quando a fase ou os números da vista mudam. Nenhum resultado de chamada é esperado aqui.
    /// Um fim fica até alguém agir: os fatos relidos só o trocam por uma parada local, e só o
    /// "tentar de novo" consulta o plano.
    fn off_air(&mut self, now: Now, input: Input, out: &mut Out) {
        if matches!(input, Input::StartPressed) && self.phase == Phase::Ready {
            self.begin(now, out);
            return;
        }
        let before = self.view();
        match input {
            Input::Facts(facts) => {
                self.facts = Some(facts);
                if matches!(self.phase, Phase::Ended(_)) {
                    self.local_gate();
                } else {
                    self.gate(out);
                }
            }
            Input::Allowance(answer) => self.allowance_answered(now, answer, out),
            Input::StartPressed => {
                if matches!(self.phase, Phase::Ended(_) | Phase::Blocked(_)) {
                    // O botão e o prazo da bandeja são fins sem falha: um toque basta.
                    let voluntary = matches!(
                        self.phase,
                        Phase::Ended(
                            EndCause::Server(EndReason::Host) | EndCause::BackgroundTimeout
                        )
                    );
                    self.gate(out);
                    // Depois de um fim voluntário, um toque basta: se o portão ainda espera o
                    // plano, a resposta liberada começa a transmissão.
                    if voluntary && matches!(self.phase, Phase::Ended(_)) {
                        self.start_intent = Some(now.mono);
                    }
                }
            }
            Input::GameUnloaded => {
                if let Some(facts) = self.facts.as_mut() {
                    facts.in_game = false;
                }
                self.gate(out);
            }
            // Fora do ar só se lembra: a fase, a vista e a intenção de começar não mudam.
            Input::Background(hidden) => self.in_background = hidden,
            Input::EndPressed
            | Input::AppExiting
            | Input::Tick
            | Input::SessionReady(_)
            | Input::StartAnswered(_)
            | Input::MediaStarted(_)
            | Input::Media(_)
            | Input::Current(_) => {}
        }
        if self.view() != before {
            out.changed = true;
        }
    }

    /// O portão de entrada: a primeira condição que casar decide. As condições locais nunca
    /// chamam o servidor; passando por todas, sai uma consulta ao `allowance` (uma por vez) e
    /// a fase fica até a resposta.
    fn gate(&mut self, out: &mut Out) {
        self.settled_by_attempt = false;
        if self.local_gate() {
            return;
        }
        if self.allowance == AllowanceCall::Idle {
            self.allowance = AllowanceCall::Pending;
            out.work.push(Effect::FetchAllowance);
        }
    }

    /// A parte do portão que o ReEmu decide sozinho. Devolve se uma parada local decidiu a
    /// fase.
    fn local_gate(&mut self) -> bool {
        let Some(phase) = self
            .facts
            .as_ref()
            .map_or(Some(Phase::Unavailable), local_stop)
        else {
            return false;
        };
        if self.allowance == AllowanceCall::Pending {
            self.allowance = AllowanceCall::Stale;
        }
        self.settle(phase);
        true
    }

    /// O portão decidiu: os números da transmissão anterior e os do plano saem da vista, porque
    /// já não se sabe se valem. Uma resposta do `allowance` põe os do plano de volta.
    fn settle(&mut self, phase: Phase) {
        self.phase = phase;
        self.start_intent = None;
        self.settled_by_attempt = false;
        self.plan = PlanView::default();
        self.shown = AirView::default();
    }

    fn allowance_answered(&mut self, now: Now, answer: Result<Allowance, Refusal>, out: &mut Out) {
        match std::mem::take(&mut self.allowance) {
            AllowanceCall::Idle => self.start_intent = None,
            // A fase que uma tentativa deixou não se reabre sozinha.
            AllowanceCall::Stale if self.settled_by_attempt => self.start_intent = None,
            // A intenção segue: se o portão consultar o plano de novo, a resposta dessa
            // consulta a usa; se uma parada local decidir, `settle` a apaga.
            AllowanceCall::Stale => self.gate(out),
            AllowanceCall::Pending => {
                let intent = std::mem::take(&mut self.start_intent).is_some_and(|pressed| {
                    now.mono.saturating_duration_since(pressed) <= START_INTENT_LIMIT
                });
                match answer {
                    Err(refusal) => self.settle(Phase::Blocked(block_from(&refusal))),
                    Ok(allowance) => {
                        self.settle(phase_from_allowance(&allowance));
                        self.plan = PlanView {
                            unlimited: allowance.unlimited,
                            max_seconds: allowance.max_seconds,
                            daily_seconds_left: allowance.daily_seconds_left,
                        };
                        if intent && self.phase == Phase::Ready {
                            self.begin(now, out);
                        }
                    }
                }
            }
        }
    }

    /// `Ready` e o botão: a transmissão começa pela sessão de jogo, com o prazo de 45 s armado.
    fn begin(&mut self, now: Now, out: &mut Out) {
        // Uma consulta ao `allowance` a caminho não decide mais nada desta transmissão.
        if self.allowance == AllowanceCall::Pending {
            self.allowance = AllowanceCall::Stale;
        }
        self.phase = Phase::Starting;
        self.shown = AirView::default();
        self.air = Air {
            start_deadline: Some(now.mono + START_DEADLINE),
            session_call: Some(SessionCall::Begin),
            ..Air::default()
        };
        out.changed = true;
        out.work.push(Effect::EnsureSession);
        // A janela já estava na bandeja: a transmissão nasce com o prazo armado.
        if self.in_background {
            self.arm_background(now, out);
        }
    }

    /// A janela foi para a bandeja com a transmissão no ar: o prazo começa a contar e a pessoa é
    /// avisada de que quem assiste segue vendo o jogo.
    fn arm_background(&mut self, now: Now, out: &mut Out) {
        self.air.background_end = Some(now.mono + BACKGROUND_LIMIT);
        out.notices.push(Notice::StillLive);
    }

    /// A janela foi para a bandeja ou voltou. Repetir o que já vale não faz nada: o prazo é um só
    /// por estada, e voltar à bandeja depois de voltar da bandeja é outra estada.
    fn background_changed(&mut self, now: Now, hidden: bool, out: &mut Out) {
        if hidden == self.in_background {
            return;
        }
        self.in_background = hidden;
        if hidden {
            self.arm_background(now, out);
        } else {
            self.air.background_end = None;
        }
    }

    /// O prazo da janela na bandeja venceu? Encerra como quem desiste, e avisa.
    fn background_deadline_passed(&mut self, now: Now, out: &mut Out) -> bool {
        if !due(self.air.background_end, now) {
            return false;
        }
        self.leave(
            Phase::Ended(EndCause::BackgroundTimeout),
            Leave::giving_up(false),
            out,
        );
        out.notices.push(Notice::EndedInBackground);
        true
    }

    // ---- No ar: uma função por fase ----

    /// `Starting`: do botão até a primeira conexão da mídia.
    fn starting(&mut self, now: Now, input: Input, out: &mut Out) {
        match input {
            Input::SessionReady(answer) if self.air.session_call == Some(SessionCall::Begin) => {
                self.air.session_call = None;
                match answer {
                    Ok(id) => {
                        self.air.session_id = Some(id);
                        self.air.start_call = Some(StartCall::Begin);
                        out.work.push(Effect::CallStart { session_id: id });
                    }
                    Err(SessionProblem::NoCard) => {
                        self.leave(Phase::Blocked(Block::NoSession), Leave::QUIET, out)
                    }
                    Err(SessionProblem::Failed) => {
                        self.leave(Phase::Blocked(Block::Unreachable), Leave::QUIET, out)
                    }
                }
            }
            Input::StartAnswered(answer) if self.air.start_call == Some(StartCall::Begin) => {
                self.air.start_call = None;
                match answer {
                    // O servidor recusou: nada a desmontar, nada a encerrar.
                    Err(refusal) => {
                        self.leave(Phase::Blocked(block_from(&refusal)), Leave::QUIET, out)
                    }
                    Ok(answer) => self.start_media(now, answer, out),
                }
            }
            Input::Media(PipelineEvent::Connected) if self.air.media_alive() => {
                self.air.connected_once = true;
                self.air.poll_at = Some(now.mono + CURRENT_FIRST);
                self.phase = Phase::AwaitingVideo;
                out.changed = true;
            }
            Input::Tick => {
                if self.air.decision.is_none() && !self.background_deadline_passed(now, out) {
                    self.start_deadline_passed(now, out);
                }
            }
            other => self.on_air(now, other, out),
        }
    }

    /// `AwaitingVideo`: a mídia conectou e o servidor ainda não disse que está no ar.
    fn awaiting_video(&mut self, now: Now, input: Input, out: &mut Out) {
        match input {
            Input::Media(PipelineEvent::Disconnected) if self.air.media_alive() => {
                self.disconnected(now, out)
            }
            Input::Tick => {
                if self.air.decision.is_some()
                    || self.background_deadline_passed(now, out)
                    || self.start_deadline_passed(now, out)
                {
                    return;
                }
                self.poll_tick(now, out);
            }
            other => self.on_air(now, other, out),
        }
    }

    /// `Live`: no ar. As consultas ao `current` seguem no ritmo, a sessão é sincronizada a cada
    /// 30 min e, no plano sem limite, a credencial é renovada antes de acabar.
    fn live(&mut self, now: Now, input: Input, out: &mut Out) {
        match input {
            Input::Media(PipelineEvent::Disconnected) if self.air.media_alive() => {
                self.disconnected(now, out)
            }
            Input::Tick => {
                if self.air.decision.is_some() || self.background_deadline_passed(now, out) {
                    return;
                }
                self.poll_tick(now, out);
                self.sync_tick(now, out);
                self.renew_tick(now, out);
            }
            other => self.on_air(now, other, out),
        }
    }

    /// `Reconnecting`: a mídia caiu; o `start` é chamado de novo para trocar o publicador,
    /// dentro de uma janela de 30 s. Vencida a janela, o `current` decide.
    fn reconnecting(&mut self, now: Now, input: Input, out: &mut Out) {
        match input {
            Input::Media(PipelineEvent::Connected) if self.air.media_alive() => {
                self.reconnected(out)
            }
            Input::Tick => {
                if self.air.decision.is_some() || self.background_deadline_passed(now, out) {
                    return;
                }
                if due(self.air.window_end, now) {
                    self.decide(Fallback::ConnectionLost, out);
                    return;
                }
                if due(self.air.retry_at, now) {
                    self.air.retry_at = None;
                    if let Some(id) = self.air.idle_session() {
                        self.air.start_call = Some(StartCall::Reconnect);
                        out.work.push(Effect::CallStart { session_id: id });
                    }
                }
            }
            other => self.on_air(now, other, out),
        }
    }

    /// O que vale igual em todas as fases no ar.
    fn on_air(&mut self, now: Now, input: Input, out: &mut Out) {
        match input {
            // O portão não mexe numa transmissão no ar; os fatos ficam para quando ela acabar.
            Input::Facts(facts) => self.facts = Some(facts),
            Input::Allowance(_) => self.allowance = AllowanceCall::Idle,
            Input::StartPressed | Input::Tick => {}
            Input::EndPressed => self.leave(
                Phase::Ended(EndCause::Server(EndReason::Host)),
                Leave::giving_up(false),
                out,
            ),
            Input::GameUnloaded => {
                if let Some(facts) = self.facts.as_mut() {
                    facts.in_game = false;
                }
                self.unload(false, out);
            }
            Input::AppExiting => self.unload(true, out),
            Input::Background(hidden) => self.background_changed(now, hidden, out),
            Input::SessionReady(_) => {
                // A sincronização periódica no ar: o resultado é ignorado.
                if self.air.session_call == Some(SessionCall::Sync) {
                    self.air.session_call = None;
                }
            }
            Input::StartAnswered(answer) => self.start_answered_on_air(now, answer, out),
            Input::MediaStarted(result) => self.media_started(now, result, out),
            Input::Media(PipelineEvent::Ended(end)) if self.air.media_alive() => {
                self.media_ended(now, end, out)
            }
            // Os `Stats` são do condutor; `Connected` e `Disconnected` fora de hora não mudam nada.
            Input::Media(_) => {}
            Input::Current(answer) => self.current_answered(now, answer, out),
        }
    }

    // ---- Transições ----

    /// Sai do ar para `phase`. Toda saída depois de a mídia ter sido pedida para a mídia; o
    /// `live/end` só sai se o `start` chegou a responder `Ok`.
    fn leave(&mut self, phase: Phase, how: Leave, out: &mut Out) {
        out.cancel_start |= how.cancel_start;
        out.changed = true;
        out.call_end |= how.call_end && self.air.opened;
        if self.air.media_requested {
            out.stop_media = Some(how.wait_delete);
        }
        self.phase = phase;
        self.settled_by_attempt = true;
        self.air = Air::default();
    }

    /// O jogo saiu, ou o aplicativo está fechando: o cartão fica indisponível. Só o fechar do
    /// aplicativo espera o DELETE, porque depois dele o processo acaba.
    fn unload(&mut self, wait_delete: bool, out: &mut Out) {
        self.leave(Phase::Unavailable, Leave::giving_up(wait_delete), out);
        self.plan = PlanView::default();
        self.shown = AirView::default();
    }

    /// O prazo de começar venceu? Encerra como partida que falhou.
    fn start_deadline_passed(&mut self, now: Now, out: &mut Out) -> bool {
        if !due(self.air.start_deadline, now) {
            return false;
        }
        self.leave(
            Phase::Ended(EndCause::StartFailed),
            Leave::giving_up(false),
            out,
        );
        true
    }

    /// A resposta `Ok` do `start` da partida: a mídia é pedida uma única vez, e a credencial da
    /// resposta é a em uso desde agora.
    fn start_media(&mut self, now: Now, answer: StartAnswer, out: &mut Out) {
        let token_expires = answer_token_expires(now, &answer);
        let air = &mut self.air;
        air.opened = true;
        air.media_requested = true;
        air.media_starting = true;
        air.unlimited = answer.unlimited;
        air.token_expires = Some(token_expires);
        air.token_expires_at = Some(answer.ingest.token_expires_at);
        air.token_since = Some(now.mono);
        air.live_id = Some(answer.live_id);
        if answer.unlimited {
            air.arm_renewal(renew_instant(now, token_expires));
        }
        self.plan.unlimited = answer.unlimited;
        self.plan.max_seconds = answer.max_seconds;
        self.shown.watch_url = Some(answer.watch_url);
        out.work.push(Effect::StartMedia {
            ingest: answer.ingest,
        });
    }

    /// A mídia caiu: o `start` é chamado de novo, uma vez, e a janela de 30 s começa. Um
    /// `start` ou uma troca já a caminho servem à reconexão.
    fn disconnected(&mut self, now: Now, out: &mut Out) {
        self.phase = Phase::Reconnecting;
        out.changed = true;
        let air = &mut self.air;
        air.window_end = Some(now.mono + RECONNECT_WINDOW);
        air.retry_at = None;
        if air.start_call.is_some() {
            air.start_call = Some(StartCall::Reconnect);
        } else if let Some(swap) = air.swap.as_mut() {
            swap.purpose = SwapFor::Reconnect;
        } else if let Some(id) = air.session_id {
            air.start_call = Some(StartCall::Reconnect);
            out.work.push(Effect::CallStart { session_id: id });
        }
    }

    /// A mídia voltou: a reconexão acaba, e um `start` que ainda responda é descartado.
    fn reconnected(&mut self, out: &mut Out) {
        let air = &mut self.air;
        air.window_end = None;
        air.retry_at = None;
        if air.start_call == Some(StartCall::Reconnect) {
            air.start_call = Some(StartCall::Discard);
        }
        // Uma desistência em andamento perde o motivo; a consulta dela vira uma do ritmo.
        if air.decision.take().is_some() && air.poll_call == Some(PollCall::Decide) {
            air.poll_call = Some(PollCall::Regular);
        }
        self.phase = if air.went_live {
            Phase::Live
        } else {
            Phase::AwaitingVideo
        };
        out.changed = true;
    }

    /// Uma resposta do `start` fora de `Starting`: a da reconexão ou a da renovação.
    fn start_answered_on_air(
        &mut self,
        now: Now,
        answer: Result<StartAnswer, Refusal>,
        out: &mut Out,
    ) {
        let Some(call) = self.air.start_call.take() else {
            return;
        };
        // Depois de a mídia acabar, ou de a reconexão desistir, nada mais vai para a mídia.
        if !self.air.media_alive() || self.air.decision.is_some() {
            return;
        }
        match (call, answer) {
            (StartCall::Begin | StartCall::Discard, _) => {}
            // Outra transmissão: o servidor já tinha encerrado esta, e o pedido abriu uma nova.
            // Nada é trocado; o `live/end` fecha a nova e a transmissão termina.
            (StartCall::Reconnect | StartCall::Renew, Ok(answer))
                if !self.air.is_ours(&answer.live_id) =>
            {
                let cause = match call {
                    StartCall::Reconnect => EndCause::ConnectionLost,
                    _ => EndCause::Server(EndReason::Other),
                };
                self.leave(Phase::Ended(cause), Leave::LOCAL, out)
            }
            (StartCall::Reconnect, Ok(answer)) => self.swap(now, SwapFor::Reconnect, answer, out),
            // Uma credencial que não acaba depois da em uso (o servidor não estendeu): é uma
            // renovação que falhou, e trocar por ela só congelaria quem assiste.
            (StartCall::Renew, Ok(answer)) if !self.air.extends(answer.ingest.token_expires_at) => {
                self.retry_renewal(now)
            }
            (StartCall::Renew, Ok(answer)) => self.swap(now, SwapFor::Renew, answer, out),
            (StartCall::Reconnect, Err(Refusal::AuthEnded | Refusal::MissingScope)) => {
                self.leave(Phase::Ended(EndCause::AuthEnded), Leave::QUIET, out)
            }
            (StartCall::Reconnect, Err(_)) => self.retry_reconnect(now),
            (StartCall::Renew, Err(_)) => self.retry_renewal(now),
        }
    }

    fn swap(&mut self, now: Now, purpose: SwapFor, answer: StartAnswer, out: &mut Out) {
        let token_expires = answer_token_expires(now, &answer);
        self.air.swap = Some(Swap {
            purpose,
            token_expires,
            token_expires_at: answer.ingest.token_expires_at,
        });
        out.work.push(Effect::SwapMedia {
            ingest: answer.ingest,
        });
    }

    /// Uma tentativa de reconexão falhou: a seguinte sai em 3 s, se couber na janela.
    fn retry_reconnect(&mut self, now: Now) {
        let at = now.mono + RECONNECT_RETRY;
        self.air.retry_at = self.air.window_end.filter(|end| at < *end).map(|_| at);
    }

    /// Uma renovação falhou: a seguinte sai em 30 s (nunca antes do piso), enquanto a credencial
    /// em uso valer.
    fn retry_renewal(&mut self, now: Now) {
        let at = now.mono + RENEW_RETRY;
        match self.air.token_expires {
            Some(end) if at < end => self.air.arm_renewal(at),
            _ => self.air.renew_at = None,
        }
    }

    /// No plano sem limite, com a mídia viva, a credencial em uso sempre tem uma renovação
    /// marcada, uma chamada ao `start` a caminho ou uma troca a caminho. Conferido depois de
    /// cada entrada, e não em cada caminho, porque uma queda reaproveita a chamada ou a troca
    /// da renovação, e a volta da mídia pode descartar a resposta ou deixar a troca falhar sem
    /// que nada marque a renovação de novo. A marca é a da credencial em uso, 5 min antes do
    /// fim; se esse instante já passou, a nova tentativa sai em 30 s, enquanto ela valer; nos
    /// dois casos, nunca antes do piso.
    fn keep_renewal_armed(&mut self, now: Now) {
        let air = &self.air;
        let covered = air.renew_at.is_some() || air.start_call.is_some() || air.swap.is_some();
        if !air.unlimited || !air.media_alive() || covered {
            return;
        }
        let Some(expires) = air.token_expires else {
            return;
        };
        let ahead = expires
            .checked_sub(RENEW_BEFORE)
            .filter(|at| *at > now.mono);
        match ahead {
            Some(at) => self.air.arm_renewal(at),
            None => self.retry_renewal(now),
        }
    }

    /// `Pipeline::start` ou `swap_publisher` voltou.
    fn media_started(&mut self, now: Now, result: Result<(), MediaProblem>, out: &mut Out) {
        if self.air.media_starting {
            self.air.media_starting = false;
            if let Err(problem) = result {
                let cause = match problem {
                    MediaProblem::Encoder => EndCause::EncoderStopped,
                    MediaProblem::Gpu => EndCause::GpuGame,
                    MediaProblem::Refused | MediaProblem::Failed | MediaProblem::Cancelled => {
                        EndCause::StartFailed
                    }
                };
                self.leave(Phase::Ended(cause), Leave::LOCAL, out);
            }
            return;
        }
        let Some(swap) = self.air.swap.take() else {
            return;
        };
        match result {
            // A credencial nova está em uso desde agora: a renovação seguinte se mede por ela, e
            // uma troca anterior que falhou já não explica um fechamento da sessão de mídia.
            Ok(()) => {
                let air = &mut self.air;
                air.token_expires = Some(swap.token_expires);
                air.token_expires_at = Some(swap.token_expires_at);
                air.token_since = Some(now.mono);
                air.swap_failed_at = None;
                if air.unlimited {
                    air.arm_renewal(renew_instant(now, swap.token_expires));
                }
            }
            Err(_) => {
                self.air.swap_failed_at = Some(now.mono);
                if !self.air.media_alive() || self.air.decision.is_some() {
                    return;
                }
                match swap.purpose {
                    SwapFor::Reconnect if self.phase == Phase::Reconnecting => {
                        self.retry_reconnect(now)
                    }
                    SwapFor::Reconnect => {}
                    SwapFor::Renew => self.retry_renewal(now),
                }
            }
        }
    }

    /// A mídia acabou sozinha. O que o ReEmu sabe explicar encerra já; uma sessão de mídia que
    /// fechou, ou um publicador novo que nunca conectou, esperam o `current` decidir.
    fn media_ended(&mut self, now: Now, end: PipelineEnd, out: &mut Out) {
        self.air.media_ended = true;
        match end {
            PipelineEnd::Feed(FeedEnd::GpuFrame) => {
                self.leave(Phase::Ended(EndCause::GpuGame), Leave::LOCAL, out)
            }
            PipelineEnd::Feed(
                FeedEnd::EncoderExited(_) | FeedEnd::EncoderStalled | FeedEnd::Io,
            ) => self.leave(Phase::Ended(EndCause::EncoderStopped), Leave::LOCAL, out),
            // A transmissão nunca passou de `Starting`: a partida falhou.
            PipelineEnd::NeverConnected if !self.air.connected_once => {
                self.leave(Phase::Ended(EndCause::StartFailed), Leave::LOCAL, out)
            }
            PipelineEnd::NeverConnected => self.decide(Fallback::ConnectionLost, out),
            PipelineEnd::Publish(FailReason::Closed | FailReason::Engine) => {
                // Num servidor que fecha a sessão anterior quando a oferta nova chega, uma
                // troca que falha mata o publicador antigo: o fechamento é da troca.
                let blame_swap = self.air.swap.is_some()
                    || self
                        .air
                        .swap_failed_at
                        .is_some_and(|at| now.mono.saturating_duration_since(at) <= SWAP_AFTERMATH);
                let fallback = if blame_swap {
                    Fallback::ConnectionLost
                } else {
                    Fallback::MediaClosed
                };
                self.decide(fallback, out);
            }
        }
    }

    /// Uma queda que só o servidor sabe explicar: pergunta ao `current`. Até a resposta a fase
    /// fica, nenhum prazo corre e nada mais vai para a mídia. Uma consulta já a caminho é de
    /// antes da queda; se ela não decidir, sai outra.
    fn decide(&mut self, fallback: Fallback, out: &mut Out) {
        let air = &mut self.air;
        air.decision = air.decision.or(Some(fallback));
        air.window_end = None;
        air.retry_at = None;
        if air.poll_call.is_none() {
            air.poll_call = Some(PollCall::Decide);
            out.work.push(Effect::PollCurrent);
        }
    }

    /// Uma resposta do `current`.
    fn current_answered(
        &mut self,
        now: Now,
        answer: Result<Option<CurrentLive>, Refusal>,
        out: &mut Out,
    ) {
        let Some(call) = self.air.poll_call.take() else {
            return;
        };
        // Outra transmissão no `current` quer dizer que esta já não existe.
        let answer = match answer {
            Ok(Some(live)) if !self.air.is_ours(&live.live_id) => Ok(None),
            other => other,
        };
        // O que encerra em qualquer caso, sem `live/end`: o servidor já encerrou, ou a
        // autorização acabou e não há como chamá-lo.
        let settled = match &answer {
            Ok(Some(live)) if live.state == LiveState::Ended => Some(EndCause::Server(
                live.end_reason.unwrap_or(EndReason::Other),
            )),
            Ok(None) => Some(EndCause::Server(EndReason::Other)),
            Err(Refusal::AuthEnded | Refusal::MissingScope) => Some(EndCause::AuthEnded),
            Ok(Some(_)) | Err(_) => None,
        };
        if let Some(cause) = settled {
            self.leave(Phase::Ended(cause), Leave::QUIET, out);
            return;
        }
        if let Some(fallback) = self.air.decision {
            if call == PollCall::Regular {
                self.air.poll_call = Some(PollCall::Decide);
                out.work.push(Effect::PollCurrent);
                return;
            }
            let (cause, how) = match fallback {
                Fallback::ConnectionLost => (EndCause::ConnectionLost, Leave::LOCAL),
                Fallback::MediaClosed => (EndCause::MediaClosed, Leave::QUIET),
            };
            self.leave(Phase::Ended(cause), how, out);
            return;
        }
        // Uma consulta do ritmo que falhou não encerra nada: a seguinte fica no ritmo.
        if let Ok(Some(live)) = answer {
            self.current_on_air(now, live, out);
        }
    }

    /// Uma resposta do ritmo com a transmissão aberta (pendente ou no ar).
    fn current_on_air(&mut self, now: Now, live: CurrentLive, out: &mut Out) {
        let before = self.view();
        if live.max_seconds.is_some() {
            self.plan.max_seconds = live.max_seconds;
        }
        self.shown.watch_url = Some(live.watch_url);
        if live.state == LiveState::Live {
            self.shown.started_at = live.started_at;
            self.shown.ends_at = live.ends_at;
            self.shown.viewers = live.viewers;
            let air = &mut self.air;
            air.went_live = true;
            air.start_deadline = None;
            if air.sync_at.is_none() {
                air.sync_at = Some(now.mono + SYNC_EVERY);
            }
            if self.phase == Phase::AwaitingVideo {
                self.phase = Phase::Live;
            }
        }
        // O fim marcado pelo servidor, mais perto que a próxima consulta, a adianta para ele.
        if let Some(ends_at) = live.ends_at {
            let at = local_instant(now, ends_at);
            if at > now.mono && self.air.poll_at.map_or(true, |poll| at < poll) {
                self.air.poll_at = Some(at);
            }
        }
        if self.view() != before {
            out.changed = true;
        }
    }

    // ---- Prazos ----

    /// A consulta do ritmo: uma por vez, a seguinte 10 s depois.
    fn poll_tick(&mut self, now: Now, out: &mut Out) {
        if !due(self.air.poll_at, now) {
            return;
        }
        self.air.poll_at = Some(now.mono + CURRENT_EVERY);
        if self.air.poll_call.is_none() {
            self.air.poll_call = Some(PollCall::Regular);
            out.work.push(Effect::PollCurrent);
        }
    }

    /// A sincronização da sessão no ar: uma por vez, a cada 30 min.
    fn sync_tick(&mut self, now: Now, out: &mut Out) {
        if !due(self.air.sync_at, now) {
            return;
        }
        self.air.sync_at = Some(now.mono + SYNC_EVERY);
        if self.air.session_call.is_none() {
            self.air.session_call = Some(SessionCall::Sync);
            out.work.push(Effect::EnsureSession);
        }
    }

    /// A renovação da credencial (armada só no plano sem limite, nunca antes do piso). Com
    /// outra chamada ao `start` ou uma troca a caminho, fica para 30 s depois.
    fn renew_tick(&mut self, now: Now, out: &mut Out) {
        if !due(self.air.renew_at, now) {
            return;
        }
        match self.air.idle_session() {
            Some(id) => {
                self.air.renew_at = None;
                self.air.start_call = Some(StartCall::Renew);
                out.work.push(Effect::CallStart { session_id: id });
            }
            None => self.air.arm_renewal(now.mono + RENEW_RETRY),
        }
    }
}

/// O portão de entrada, nas condições que o ReEmu decide sozinho: a primeira que casar.
fn local_stop(facts: &Facts) -> Option<Phase> {
    let entitled = facts.entitlement.is_some_and(|e| e.enabled);
    if !facts.in_game || !entitled {
        return Some(Phase::Unavailable);
    }
    let block = if !facts.scope_live || !facts.scope_gamelog {
        Block::NeedsAuth
    } else if !facts.auto_checkin {
        Block::AutoCheckinOff
    } else if facts.gpu_game {
        Block::GpuGame
    } else if !facts.ffmpeg_ok {
        Block::NoFfmpeg
    } else if !facts.catalog_game {
        Block::NoCatalogGame
    } else if facts.visibility_private {
        // A última: só se pede para afrouxar uma preferência de privacidade quando nada mais
        // impede a transmissão.
        Block::VisibilityPrivate
    } else {
        return None;
    };
    Some(Phase::Blocked(block))
}

/// A fase que a resposta do `allowance` decide.
fn phase_from_allowance(allowance: &Allowance) -> Phase {
    if !allowance.enabled {
        Phase::Blocked(Block::Tier)
    } else if allowance.paused {
        Phase::Blocked(Block::Paused)
    } else if !allowance.unlimited && allowance.daily_seconds_left == Some(0) {
        Phase::Blocked(Block::DailyLimit {
            resets_at: allowance.daily_resets_at,
        })
    } else {
        Phase::Ready
    }
}

/// O bloqueio que uma recusa do servidor mostra.
pub(crate) fn block_from(refusal: &Refusal) -> Block {
    match refusal {
        Refusal::Paused => Block::Paused,
        Refusal::Tier => Block::Tier,
        Refusal::NoSession => Block::NoSession,
        Refusal::VisibilityPrivate => Block::VisibilityPrivate,
        Refusal::BudgetExhausted { resets_at } => Block::Budget {
            resets_at: *resets_at,
        },
        Refusal::DailyLimit { resets_at } => Block::DailyLimit {
            resets_at: *resets_at,
        },
        Refusal::Capacity => Block::Capacity,
        Refusal::MissingScope | Refusal::AuthEnded => Block::NeedsAuth,
        Refusal::Unavailable | Refusal::Billing | Refusal::InvalidRequest | Refusal::Network => {
            Block::Unreachable
        }
    }
}

fn due(deadline: Option<Instant>, now: Now) -> bool {
    deadline.is_some_and(|at| now.mono >= at)
}

/// Uma hora do servidor no relógio local, contada a partir da hora de referência `reference`
/// (`answer.server_now` do cabeçalho `Date`, ou `now.utc` quando ausente):
/// `agora + (hora do servidor - referência)`. Uma hora que já passou vira o próprio instante da
/// resposta, nunca um anterior a ele.
fn instant_from_reference(mono: Instant, reference: DateTime<Utc>, at: DateTime<Utc>) -> Instant {
    let ahead = (at - reference)
        .to_std()
        .unwrap_or(Duration::ZERO)
        .min(FARTHEST);
    mono.checked_add(ahead).unwrap_or(mono)
}

fn local_instant(now: Now, at: DateTime<Utc>) -> Instant {
    instant_from_reference(now.mono, now.utc, at)
}

fn answer_token_expires(now: Now, answer: &StartAnswer) -> Instant {
    instant_from_reference(
        now.mono,
        answer.server_now.unwrap_or(now.utc),
        answer.ingest.token_expires_at,
    )
}

/// Quando renovar uma credencial que acaba em `expires`: 5 min antes, nunca antes de agora.
fn renew_instant(now: Now, expires: Instant) -> Instant {
    expires
        .checked_sub(RENEW_BEFORE)
        .map_or(now.mono, |at| at.max(now.mono))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::api::Secret;
    use chrono::TimeDelta;
    use live_feed::FeedStats;
    use live_publish::PublishStats;

    const NONE: [&str; 0] = [];
    const ID: i64 = 123;
    const CALL_START: &str = "CallStart{123}";
    const STOP: &str = "StopMedia{wait_delete:false}";
    const STOP_WAITING: &str = "StopMedia{wait_delete:true}";
    const TOKEN: &str = "SEGREDO-DE-TESTE-123";
    const NEW_TOKEN: &str = "SEGREDO-DE-TESTE-456";
    const WHIP_URL: &str = "https://node.test/caminho-secreto/whip";
    const WATCH_URL: &str = "https://www.alvanista.com/live/22222222-2222-2222-2222-222222222222";
    /// O plano sem limite responde ao `start` em 2 s com a credencial de quatro horas: a
    /// renovação vence cinco minutos antes, em 2 s + 3 h 55 min.
    const RENEW_AT: u64 = 2 + 4 * 3600 - 5 * 60;
    const REASONS: [EndReason; 10] = [
        EndReason::Host,
        EndReason::SessionEnded,
        EndReason::TimeLimit,
        EndReason::BudgetLimit,
        EndReason::BitrateLimit,
        EndReason::SignalLost,
        EndReason::NeverStarted,
        EndReason::NodeLost,
        EndReason::Admin,
        EndReason::Other,
    ];

    fn s(secs: u64) -> Duration {
        Duration::from_secs(secs)
    }

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn utc(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .unwrap()
            .with_timezone(&Utc)
    }

    /// O nome de um efeito, para comparar listas sem `Debug` e sem nunca mostrar a credencial.
    fn name(effect: &Effect) -> String {
        match effect {
            Effect::FetchAllowance => "FetchAllowance".into(),
            Effect::EnsureSession => "EnsureSession".into(),
            Effect::CallStart { session_id } => format!("CallStart{{{session_id}}}"),
            Effect::StartMedia { .. } => "StartMedia".into(),
            Effect::SwapMedia { .. } => "SwapMedia".into(),
            Effect::CancelStart => "CancelStart".into(),
            Effect::StopMedia { wait_delete } => format!("StopMedia{{wait_delete:{wait_delete}}}"),
            Effect::PollCurrent => "PollCurrent".into(),
            Effect::CallEnd => "CallEnd".into(),
            Effect::Changed => "Changed".into(),
            Effect::Notify(_) => "Notify".into(),
        }
    }

    fn names(effects: &[Effect]) -> Vec<String> {
        effects.iter().map(name).collect()
    }

    fn has(effects: &[String], wanted: &str) -> bool {
        effects.iter().any(|e| e == wanted)
    }

    /// A máquina com um relógio de teste: o instante zero é um `Instant::now()` e a hora de
    /// parede fixa de 2026-12-06T17:00:00Z; o resto é soma de durações.
    struct Rig {
        m: Machine,
        mono0: Instant,
        utc0: DateTime<Utc>,
        elapsed: Duration,
    }

    impl Rig {
        fn new() -> Self {
            Self {
                m: Machine::new(),
                mono0: Instant::now(),
                utc0: utc("2026-12-06T17:00:00Z"),
                elapsed: Duration::ZERO,
            }
        }

        fn now(&self) -> Now {
            Now {
                mono: self.mono0 + self.elapsed,
                utc: self.utc0 + TimeDelta::from_std(self.elapsed).unwrap(),
            }
        }

        fn mono(&self, at: Duration) -> Instant {
            self.mono0 + at
        }

        /// Leva o relógio a `at`, contado do instante zero. O tempo do teste nunca volta.
        fn at(&mut self, at: Duration) -> &mut Self {
            assert!(at >= self.elapsed, "o relógio do teste não volta");
            self.elapsed = at;
            self
        }

        fn send_raw(&mut self, input: Input) -> Vec<Effect> {
            let now = self.now();
            self.m.handle(now, input)
        }

        fn send(&mut self, input: Input) -> Vec<String> {
            names(&self.send_raw(input))
        }

        fn tick(&mut self) -> Vec<String> {
            self.send(Input::Tick)
        }

        fn phase(&self) -> Phase {
            self.m.phase().clone()
        }
    }

    fn facts() -> Facts {
        Facts {
            in_game: true,
            entitlement: Some(LiveEntitlement {
                enabled: true,
                unlimited: Some(false),
                promo: Some(false),
                max_seconds: Some(180),
            }),
            scope_live: true,
            scope_gamelog: true,
            auto_checkin: true,
            visibility_private: false,
            gpu_game: false,
            ffmpeg_ok: true,
            catalog_game: true,
        }
    }

    fn facts_with(change: fn(&mut Facts)) -> Facts {
        let mut f = facts();
        change(&mut f);
        f
    }

    /// O `allowance` de um plano com limite.
    fn allowance_limited() -> Allowance {
        Allowance {
            enabled: true,
            unlimited: false,
            paused: false,
            max_seconds: Some(180),
            daily_seconds_left: Some(360),
            daily_resets_at: Some(utc("2026-12-07T03:00:00Z")),
            budget_resets_at: Some(utc("2027-01-01T00:00:00Z")),
        }
    }

    /// O `allowance` de um plano sem limite.
    fn allowance_unlimited() -> Allowance {
        Allowance {
            enabled: true,
            unlimited: true,
            paused: false,
            max_seconds: None,
            daily_seconds_left: None,
            daily_resets_at: None,
            budget_resets_at: Some(utc("2027-01-01T00:00:00Z")),
        }
    }

    /// O `allowance` de um plano sem transmissão.
    fn allowance_without_live() -> Allowance {
        Allowance {
            enabled: false,
            unlimited: false,
            paused: false,
            max_seconds: None,
            daily_seconds_left: None,
            daily_resets_at: None,
            budget_resets_at: None,
        }
    }

    fn ingest(token: &str, expires: DateTime<Utc>) -> Ingest {
        Ingest {
            url: Secret::new(WHIP_URL.into()),
            token: Secret::new(token.into()),
            token_expires_at: expires,
        }
    }

    /// A resposta do `start` de um plano com limite.
    fn start_limited() -> StartAnswer {
        StartAnswer {
            live_id: "11111111-1111-1111-1111-111111111111".into(),
            session_id: ID,
            post_id: "22222222-2222-2222-2222-222222222222".into(),
            state: LiveState::Pending,
            ingest: ingest(TOKEN, utc("2026-12-06T17:04:00Z")),
            server_now: None,
            max_seconds: Some(180),
            unlimited: false,
            watch_url: WATCH_URL.into(),
        }
    }

    /// A resposta do `start` de um plano sem limite, com a credencial até `expires`.
    fn start_unlimited(token: &str, expires: DateTime<Utc>) -> StartAnswer {
        StartAnswer {
            ingest: ingest(token, expires),
            max_seconds: None,
            unlimited: true,
            ..start_limited()
        }
    }

    fn current_pending() -> CurrentLive {
        CurrentLive {
            live_id: "11111111-1111-1111-1111-111111111111".into(),
            state: LiveState::Pending,
            viewers: 0,
            max_seconds: Some(180),
            started_at: None,
            ends_at: None,
            end_reason: None,
            watch_url: WATCH_URL.into(),
        }
    }

    fn current_live_limited() -> CurrentLive {
        CurrentLive {
            state: LiveState::Live,
            viewers: 4,
            started_at: Some(utc("2026-12-06T17:00:05Z")),
            ends_at: Some(utc("2026-12-06T17:03:05Z")),
            ..current_pending()
        }
    }

    fn current_live_unlimited() -> CurrentLive {
        CurrentLive {
            max_seconds: None,
            ends_at: None,
            ..current_live_limited()
        }
    }

    fn current_ended(reason: EndReason) -> CurrentLive {
        CurrentLive {
            state: LiveState::Ended,
            viewers: 0,
            end_reason: Some(reason),
            ..current_live_limited()
        }
    }

    fn connected() -> Input {
        Input::Media(PipelineEvent::Connected)
    }

    fn disconnected() -> Input {
        Input::Media(PipelineEvent::Disconnected)
    }

    fn media_end(end: PipelineEnd) -> Input {
        Input::Media(PipelineEvent::Ended(end))
    }

    fn on_air_answer(live: CurrentLive) -> Input {
        Input::Current(Ok(Some(live)))
    }

    #[derive(Clone, Copy)]
    enum Kind {
        /// Plano com limite.
        Limited,
        /// Plano sem limite, credencial de quatro horas.
        Unlimited,
        /// Plano sem limite com a credencial já vencida quando a resposta chega.
        UnlimitedExpired,
    }

    impl Kind {
        fn answer(self, at: DateTime<Utc>) -> StartAnswer {
            match self {
                Kind::Limited => start_limited(),
                Kind::Unlimited => start_unlimited(TOKEN, at + TimeDelta::hours(4)),
                Kind::UnlimitedExpired => start_unlimited(TOKEN, at - TimeDelta::hours(1)),
            }
        }

        fn on_air(self) -> CurrentLive {
            match self {
                Kind::Limited => current_live_limited(),
                Kind::Unlimited | Kind::UnlimitedExpired => current_live_unlimited(),
            }
        }
    }

    /// `Ready` com o plano com limite, no instante zero.
    fn ready() -> Rig {
        let mut rig = Rig::new();
        assert_eq!(rig.send(Input::Facts(facts())), ["FetchAllowance"]);
        assert_eq!(
            rig.send(Input::Allowance(Ok(allowance_limited()))),
            ["Changed"]
        );
        assert_eq!(rig.phase(), Phase::Ready);
        rig
    }

    /// `Starting` com o `start` a caminho: o botão em 0 s, a sessão pronta em 1 s.
    fn starting() -> Rig {
        let mut rig = ready();
        assert_eq!(rig.send(Input::StartPressed), ["Changed", "EnsureSession"]);
        assert_eq!(rig.at(s(1)).send(Input::SessionReady(Ok(ID))), [CALL_START]);
        rig
    }

    /// `Starting` com a mídia pedida: a resposta do `start` em 2 s.
    fn media_requested(kind: Kind) -> Rig {
        let mut rig = starting();
        rig.at(s(2));
        let answer = kind.answer(rig.now().utc);
        assert_eq!(rig.send(Input::StartAnswered(Ok(answer))), ["StartMedia"]);
        rig
    }

    /// `Starting` com a mídia de pé (em 3 s), ainda sem conexão.
    fn with_media(kind: Kind) -> Rig {
        let mut rig = media_requested(kind);
        assert_eq!(rig.at(s(3)).send(Input::MediaStarted(Ok(()))), NONE);
        rig
    }

    /// `AwaitingVideo`: a mídia conecta em 4 s; a primeira consulta fica para 6 s.
    fn awaiting(kind: Kind) -> Rig {
        let mut rig = with_media(kind);
        assert_eq!(rig.at(s(4)).send(connected()), ["Changed"]);
        assert_eq!(rig.phase(), Phase::AwaitingVideo);
        rig
    }

    /// `Live` em 6 s; a consulta seguinte fica para 16 s e a sincronização para 30 min depois.
    fn live(kind: Kind) -> Rig {
        let mut rig = awaiting(kind);
        assert_eq!(rig.at(s(6)).tick(), ["PollCurrent"]);
        assert_eq!(rig.send(on_air_answer(kind.on_air())), ["Changed"]);
        assert_eq!(rig.phase(), Phase::Live);
        rig
    }

    /// `Reconnecting`: no ar com limite, a mídia cai em 20 s e o `start` da reconexão sai. A
    /// janela vai até 50 s.
    fn reconnecting() -> Rig {
        let mut rig = live(Kind::Limited);
        assert_eq!(rig.at(s(20)).send(disconnected()), ["Changed", CALL_START]);
        assert_eq!(rig.phase(), Phase::Reconnecting);
        rig
    }

    /// No ar sem limite, com o `start` da renovação a caminho (em `RENEW_AT`). A consulta e a
    /// sincronização que venceram no mesmo `Tick` já responderam.
    fn renewing() -> Rig {
        let mut rig = live(Kind::Unlimited);
        let effects = rig.at(s(RENEW_AT)).tick();
        assert_eq!(effects, ["PollCurrent", "EnsureSession", CALL_START]);
        assert_eq!(rig.send(on_air_answer(current_live_unlimited())), NONE);
        assert_eq!(rig.send(Input::SessionReady(Ok(ID))), NONE);
        rig
    }

    /// As fases no ar com a mídia pedida.
    fn on_air_with_media() -> Vec<(&'static str, Rig)> {
        vec![
            ("Starting", with_media(Kind::Limited)),
            ("AwaitingVideo", awaiting(Kind::Limited)),
            ("Live", live(Kind::Limited)),
            ("Reconnecting", reconnecting()),
        ]
    }

    /// As fases fora do ar, inclusive as que acabam de deixar uma transmissão para trás.
    fn off_air() -> Vec<(&'static str, Rig)> {
        let mut gpu = ready();
        assert_eq!(
            gpu.send(Input::Facts(facts_with(|f| f.gpu_game = true))),
            ["Changed"]
        );
        let mut refused = starting();
        assert_eq!(
            refused
                .at(s(2))
                .send(Input::StartAnswered(Err(Refusal::Capacity))),
            ["Changed"]
        );
        let mut ended = live(Kind::Limited);
        assert_eq!(
            ended.at(s(30)).send(Input::EndPressed),
            ["CancelStart", "Changed", "CallEnd", STOP]
        );
        let mut unloaded = reconnecting();
        assert_eq!(
            unloaded.at(s(21)).send(Input::GameUnloaded),
            ["CancelStart", "Changed", "CallEnd", STOP]
        );
        vec![
            ("Unavailable", Rig::new()),
            ("Ready", ready()),
            ("Blocked local", gpu),
            ("Blocked pelo start", refused),
            ("Ended", ended),
            ("Unavailable depois do jogo", unloaded),
        ]
    }

    #[derive(Clone, Copy, Debug)]
    enum OnAir {
        Awaiting,
        Live,
        Reconnecting,
    }

    const POLLING: [OnAir; 3] = [OnAir::Awaiting, OnAir::Live, OnAir::Reconnecting];

    /// Uma fase no ar com uma consulta ao `current` a caminho.
    fn polling(phase: OnAir) -> Rig {
        match phase {
            OnAir::Awaiting => {
                let mut rig = awaiting(Kind::Limited);
                assert_eq!(rig.at(s(6)).tick(), ["PollCurrent"]);
                rig
            }
            OnAir::Live => {
                let mut rig = live(Kind::Limited);
                assert_eq!(rig.at(s(16)).tick(), ["PollCurrent"]);
                rig
            }
            OnAir::Reconnecting => {
                let mut rig = live(Kind::Limited);
                assert_eq!(rig.at(s(16)).tick(), ["PollCurrent"]);
                assert_eq!(rig.at(s(17)).send(disconnected()), ["Changed", CALL_START]);
                rig
            }
        }
    }

    // ---- O portão de entrada ----

    /// A partir de `Ready`, uma parada local muda a fase sem chamar o servidor.
    fn assert_local_stop(label: &str, change: fn(&mut Facts), expected: Phase) {
        let mut rig = ready();
        assert_eq!(
            rig.send(Input::Facts(facts_with(change))),
            ["Changed"],
            "{label}"
        );
        assert_eq!(rig.phase(), expected, "{label}");
    }

    #[test]
    fn the_gate_without_a_game_or_entitlement_is_unavailable() {
        assert_local_stop("fora do jogo", |f| f.in_game = false, Phase::Unavailable);
        assert_local_stop(
            "sem o direito no plano",
            |f| f.entitlement = None,
            Phase::Unavailable,
        );
        assert_local_stop(
            "direito desligado",
            |f| {
                f.entitlement = Some(LiveEntitlement {
                    enabled: false,
                    unlimited: None,
                    promo: None,
                    max_seconds: None,
                })
            },
            Phase::Unavailable,
        );
    }

    #[test]
    fn the_gate_without_both_permissions_asks_to_authorize() {
        let needs_auth = Phase::Blocked(Block::NeedsAuth);
        assert_local_stop(
            "sem a permissão live",
            |f| f.scope_live = false,
            needs_auth.clone(),
        );
        assert_local_stop(
            "sem a permissão gamelog",
            |f| f.scope_gamelog = false,
            needs_auth,
        );
    }

    #[test]
    fn the_gate_with_auto_checkin_off_blocks() {
        assert_local_stop(
            "check-in automático desligado",
            |f| f.auto_checkin = false,
            Phase::Blocked(Block::AutoCheckinOff),
        );
    }

    #[test]
    fn a_private_selector_stops_at_the_gate() {
        let mut rig = Rig::new();
        let seen = rig.send(Input::Facts(facts_with(|f| f.visibility_private = true)));
        assert!(!has(&seen, "FetchAllowance"), "{seen:?}");
        assert_eq!(rig.phase(), Phase::Blocked(Block::VisibilityPrivate));
    }

    /// A ordem das paradas locais, fixada: cada linha da tabela vale enquanto as de baixo
    /// também estão em falta, e perde para qualquer uma de cima.
    #[test]
    fn the_local_stops_come_in_a_fixed_order() {
        type Change = fn(&mut Facts);
        let stops: [(&str, Change, Phase); 6] = [
            (
                "permissão",
                |f| f.scope_live = false,
                Phase::Blocked(Block::NeedsAuth),
            ),
            (
                "check-in automático",
                |f| f.auto_checkin = false,
                Phase::Blocked(Block::AutoCheckinOff),
            ),
            (
                "jogo de placa de vídeo",
                |f| f.gpu_game = true,
                Phase::Blocked(Block::GpuGame),
            ),
            (
                "FFmpeg",
                |f| f.ffmpeg_ok = false,
                Phase::Blocked(Block::NoFfmpeg),
            ),
            (
                "catálogo",
                |f| f.catalog_game = false,
                Phase::Blocked(Block::NoCatalogGame),
            ),
            (
                "visibilidade privada",
                |f| f.visibility_private = true,
                Phase::Blocked(Block::VisibilityPrivate),
            ),
        ];
        let mut all_from_here = Facts {
            scope_live: false,
            auto_checkin: false,
            visibility_private: true,
            gpu_game: true,
            ffmpeg_ok: false,
            catalog_game: false,
            ..facts()
        };
        for (label, _, expected) in &stops {
            assert_eq!(
                local_stop(&all_from_here),
                Some(expected.clone()),
                "{label}"
            );
            // Tira a parada que acabou de decidir: a próxima da tabela passa a decidir.
            match *label {
                "permissão" => all_from_here.scope_live = true,
                "check-in automático" => all_from_here.auto_checkin = true,
                "jogo de placa de vídeo" => all_from_here.gpu_game = false,
                "FFmpeg" => all_from_here.ffmpeg_ok = true,
                "catálogo" => all_from_here.catalog_game = true,
                _ => all_from_here.visibility_private = false,
            }
        }
        assert_eq!(local_stop(&all_from_here), None);
        for (label, change, expected) in stops {
            assert_eq!(local_stop(&facts_with(change)), Some(expected), "{label}");
        }
    }

    #[test]
    fn the_intent_does_not_survive_a_private_selector() {
        let mut rig = pressed_again_after_the_end_button();
        assert_eq!(
            rig.send(Input::Facts(facts_with(|f| f.visibility_private = true))),
            ["Changed"]
        );
        assert_eq!(rig.phase(), Phase::Blocked(Block::VisibilityPrivate));
        assert_eq!(rig.send(Input::Facts(facts())), NONE);
        assert_eq!(
            rig.send(Input::Allowance(Ok(allowance_limited()))),
            ["FetchAllowance"]
        );
        let effects = rig.send(Input::Allowance(Ok(allowance_limited())));
        assert!(!has(&effects, "EnsureSession"), "{effects:?}");
        assert_eq!(rig.phase(), Phase::Ready);
    }

    /// A pessoa liga o check-in automático pelo conserto do cartão e depois desliga: cada
    /// releitura dos fatos leva o cartão junto, sem o painel abrir de novo.
    #[test]
    fn turning_auto_checkin_on_reads_the_plan_and_turning_it_off_blocks_again() {
        let off: fn(&mut Facts) = |f| f.auto_checkin = false;
        let mut rig = ready();
        assert_eq!(rig.send(Input::Facts(facts_with(off))), ["Changed"]);
        assert_eq!(rig.phase(), Phase::Blocked(Block::AutoCheckinOff));

        // Ligada: o portão abre e pergunta o plano; a fase espera a resposta.
        assert_eq!(rig.send(Input::Facts(facts())), ["FetchAllowance"]);
        assert_eq!(rig.phase(), Phase::Blocked(Block::AutoCheckinOff));
        assert_eq!(
            rig.send(Input::Allowance(Ok(allowance_limited()))),
            ["Changed"]
        );
        assert_eq!(rig.phase(), Phase::Ready);

        // Desligada de novo: bloqueia na hora, sem perguntar ao servidor.
        assert_eq!(rig.send(Input::Facts(facts_with(off))), ["Changed"]);
        assert_eq!(rig.phase(), Phase::Blocked(Block::AutoCheckinOff));
    }

    #[test]
    fn the_gate_with_a_gpu_game_blocks() {
        assert_local_stop(
            "jogo de placa de vídeo",
            |f| f.gpu_game = true,
            Phase::Blocked(Block::GpuGame),
        );
    }

    #[test]
    fn the_gate_without_ffmpeg_blocks() {
        assert_local_stop(
            "sem FFmpeg",
            |f| f.ffmpeg_ok = false,
            Phase::Blocked(Block::NoFfmpeg),
        );
    }

    #[test]
    fn the_gate_without_a_catalog_game_blocks() {
        assert_local_stop(
            "jogo fora do catálogo",
            |f| f.catalog_game = false,
            Phase::Blocked(Block::NoCatalogGame),
        );
    }

    #[test]
    fn the_gate_with_nothing_local_in_the_way_asks_the_allowance() {
        let mut rig = Rig::new();
        assert_eq!(rig.send(Input::Facts(facts())), ["FetchAllowance"]);
        assert_eq!(rig.phase(), Phase::Unavailable, "a fase espera a resposta");

        let mut rig = ready();
        assert_eq!(
            rig.send(Input::Facts(facts_with(|f| f.gpu_game = true))),
            ["Changed"]
        );
        assert_eq!(rig.send(Input::Facts(facts())), ["FetchAllowance"]);
        assert_eq!(rig.phase(), Phase::Blocked(Block::GpuGame));
        assert_eq!(
            rig.send(Input::Allowance(Ok(allowance_limited()))),
            ["Changed"]
        );
        assert_eq!(rig.phase(), Phase::Ready);
    }

    #[test]
    fn the_first_matching_gate_line_decides() {
        assert_local_stop(
            "fora do jogo e sem permissão",
            |f| {
                f.in_game = false;
                f.scope_live = false;
            },
            Phase::Unavailable,
        );
        assert_local_stop(
            "sem permissão e sem check-in",
            |f| {
                f.scope_gamelog = false;
                f.auto_checkin = false;
            },
            Phase::Blocked(Block::NeedsAuth),
        );
        assert_local_stop(
            "sem check-in e placa de vídeo",
            |f| {
                f.auto_checkin = false;
                f.gpu_game = true;
            },
            Phase::Blocked(Block::AutoCheckinOff),
        );
        assert_local_stop(
            "placa de vídeo e sem FFmpeg",
            |f| {
                f.gpu_game = true;
                f.ffmpeg_ok = false;
            },
            Phase::Blocked(Block::GpuGame),
        );
        assert_local_stop(
            "sem FFmpeg e fora do catálogo",
            |f| {
                f.ffmpeg_ok = false;
                f.catalog_game = false;
            },
            Phase::Blocked(Block::NoFfmpeg),
        );
    }

    #[test]
    fn local_blocks_never_ask_the_server() {
        type Change = fn(&mut Facts);
        let stops: [(&str, Change); 9] = [
            ("fora do jogo", |f| f.in_game = false),
            ("sem o direito", |f| f.entitlement = None),
            ("sem a permissão live", |f| f.scope_live = false),
            ("sem a permissão gamelog", |f| f.scope_gamelog = false),
            ("sem check-in", |f| f.auto_checkin = false),
            ("seletor privado", |f| f.visibility_private = true),
            ("placa de vídeo", |f| f.gpu_game = true),
            ("sem FFmpeg", |f| f.ffmpeg_ok = false),
            ("fora do catálogo", |f| f.catalog_game = false),
        ];
        for (label, change) in stops {
            let mut rig = Rig::new();
            let mut seen = rig.send(Input::Facts(facts_with(change)));
            seen.extend(rig.send(Input::StartPressed));
            seen.extend(rig.send(Input::Facts(facts_with(change))));
            seen.extend(rig.send(Input::StartPressed));
            assert!(!has(&seen, "FetchAllowance"), "{label}: {seen:?}");
            assert!(!has(&seen, "EnsureSession"), "{label}: {seen:?}");
        }
    }

    /// Uma máquina nova com o portão aberto e a resposta do `allowance` dada.
    fn answered(answer: Result<Allowance, Refusal>) -> (Rig, Vec<String>) {
        let mut rig = Rig::new();
        assert_eq!(rig.send(Input::Facts(facts())), ["FetchAllowance"]);
        let effects = rig.send(Input::Allowance(answer));
        (rig, effects)
    }

    #[test]
    fn an_allowance_without_live_blocks_as_tier() {
        let (rig, effects) = answered(Ok(allowance_without_live()));
        assert_eq!(effects, ["Changed"]);
        assert_eq!(rig.phase(), Phase::Blocked(Block::Tier));
    }

    #[test]
    fn a_paused_allowance_blocks_as_paused() {
        let paused = Allowance {
            paused: true,
            ..allowance_limited()
        };
        let (rig, effects) = answered(Ok(paused));
        assert_eq!(effects, ["Changed"]);
        assert_eq!(rig.phase(), Phase::Blocked(Block::Paused));
    }

    #[test]
    fn no_time_left_today_blocks_with_the_reset_time() {
        let spent = Allowance {
            daily_seconds_left: Some(0),
            ..allowance_limited()
        };
        let (rig, effects) = answered(Ok(spent));
        assert_eq!(effects, ["Changed"]);
        assert_eq!(
            rig.phase(),
            Phase::Blocked(Block::DailyLimit {
                resets_at: Some(utc("2026-12-07T03:00:00Z"))
            })
        );

        // Sem limite, o tempo do dia não conta.
        let unlimited = Allowance {
            daily_seconds_left: Some(0),
            ..allowance_unlimited()
        };
        let (rig, _) = answered(Ok(unlimited));
        assert_eq!(rig.phase(), Phase::Ready);
    }

    #[test]
    fn an_unlimited_allowance_is_ready_without_limits() {
        let (rig, effects) = answered(Ok(allowance_unlimited()));
        assert_eq!(effects, ["Changed"]);
        let view = rig.m.view();
        assert_eq!(view.phase, Phase::Ready);
        assert!(view.unlimited);
        assert_eq!(view.max_seconds, None);
        assert_eq!(view.daily_seconds_left, None);
    }

    #[test]
    fn a_limited_allowance_is_ready_with_its_limits() {
        let (rig, effects) = answered(Ok(allowance_limited()));
        assert_eq!(effects, ["Changed"]);
        let view = rig.m.view();
        assert_eq!(view.phase, Phase::Ready);
        assert!(!view.unlimited);
        assert_eq!(view.max_seconds, Some(180));
        assert_eq!(view.daily_seconds_left, Some(360));
    }

    #[test]
    fn a_refused_allowance_blocks_with_its_block() {
        let (rig, effects) = answered(Err(Refusal::Capacity));
        assert_eq!(effects, ["Changed"]);
        assert_eq!(rig.phase(), Phase::Blocked(Block::Capacity));
        let (rig, _) = answered(Err(Refusal::MissingScope));
        assert_eq!(rig.phase(), Phase::Blocked(Block::NeedsAuth));
        let (rig, _) = answered(Err(Refusal::Network));
        assert_eq!(rig.phase(), Phase::Blocked(Block::Unreachable));
    }

    #[test]
    fn each_refusal_maps_to_its_block() {
        let budget = Some(utc("2027-01-01T00:00:00Z"));
        let daily = Some(utc("2026-12-07T03:00:00Z"));
        let table = [
            (Refusal::Paused, Block::Paused),
            (Refusal::Tier, Block::Tier),
            (Refusal::NoSession, Block::NoSession),
            (Refusal::VisibilityPrivate, Block::VisibilityPrivate),
            (
                Refusal::BudgetExhausted { resets_at: budget },
                Block::Budget { resets_at: budget },
            ),
            (
                Refusal::BudgetExhausted { resets_at: None },
                Block::Budget { resets_at: None },
            ),
            (
                Refusal::DailyLimit { resets_at: daily },
                Block::DailyLimit { resets_at: daily },
            ),
            (Refusal::Capacity, Block::Capacity),
            (Refusal::MissingScope, Block::NeedsAuth),
            (Refusal::AuthEnded, Block::NeedsAuth),
            (Refusal::Unavailable, Block::Unreachable),
            (Refusal::Billing, Block::Unreachable),
            (Refusal::InvalidRequest, Block::Unreachable),
            (Refusal::Network, Block::Unreachable),
        ];
        for (refusal, block) in table {
            assert_eq!(block_from(&refusal), block, "{refusal:?}");
        }
    }

    #[test]
    fn only_one_allowance_query_at_a_time() {
        let mut rig = Rig::new();
        assert_eq!(rig.send(Input::Facts(facts())), ["FetchAllowance"]);
        assert_eq!(rig.send(Input::Facts(facts())), NONE);
        assert_eq!(rig.send(Input::Facts(facts())), NONE);
        assert_eq!(
            rig.send(Input::Allowance(Ok(allowance_limited()))),
            ["Changed"]
        );
        assert_eq!(rig.phase(), Phase::Ready);
        // Uma resposta que ninguém pediu não muda nada.
        assert_eq!(
            rig.send(Input::Allowance(Ok(allowance_without_live()))),
            NONE
        );
        assert_eq!(rig.phase(), Phase::Ready);
    }

    #[test]
    fn a_late_allowance_after_a_local_block_is_ignored() {
        let gpu = || facts_with(|f| f.gpu_game = true);

        let mut rig = Rig::new();
        assert_eq!(rig.send(Input::Facts(facts())), ["FetchAllowance"]);
        assert_eq!(rig.send(Input::Facts(gpu())), ["Changed"]);
        assert_eq!(rig.send(Input::Allowance(Ok(allowance_limited()))), NONE);
        assert_eq!(rig.phase(), Phase::Blocked(Block::GpuGame));
        assert_eq!(rig.send(Input::Facts(facts())), ["FetchAllowance"]);

        // O portão abre de novo com a consulta antiga ainda na rua: nenhuma segunda sai, a
        // resposta antiga é ignorada e só então uma consulta nova sai.
        let mut rig = Rig::new();
        assert_eq!(rig.send(Input::Facts(facts())), ["FetchAllowance"]);
        assert_eq!(rig.send(Input::Facts(gpu())), ["Changed"]);
        assert_eq!(rig.send(Input::Facts(facts())), NONE);
        assert_eq!(
            rig.send(Input::Allowance(Ok(allowance_limited()))),
            ["FetchAllowance"]
        );
        assert_eq!(rig.phase(), Phase::Blocked(Block::GpuGame));
        assert_eq!(
            rig.send(Input::Allowance(Ok(allowance_limited()))),
            ["Changed"]
        );
        assert_eq!(rig.phase(), Phase::Ready);
    }

    #[test]
    fn the_gate_announces_only_what_changed() {
        let mut rig = ready();
        assert_eq!(rig.send(Input::Facts(facts())), ["FetchAllowance"]);
        assert_eq!(rig.send(Input::Allowance(Ok(allowance_limited()))), NONE);
        assert_eq!(rig.send(Input::Facts(facts())), ["FetchAllowance"]);
        let less = Allowance {
            daily_seconds_left: Some(300),
            ..allowance_limited()
        };
        assert_eq!(rig.send(Input::Allowance(Ok(less))), ["Changed"]);
        assert_eq!(rig.m.view().daily_seconds_left, Some(300));
        let gpu = || facts_with(|f| f.gpu_game = true);
        assert_eq!(rig.send(Input::Facts(gpu())), ["Changed"]);
        assert_eq!(rig.send(Input::Facts(gpu())), NONE);
    }

    #[test]
    fn facts_off_air_go_through_the_gate() {
        for (label, mut rig) in off_air() {
            let before = rig.phase();
            if matches!(before, Phase::Ended(_)) {
                // Um fim não consulta o plano numa releitura: só uma parada local o troca.
                assert_eq!(rig.send(Input::Facts(facts())), NONE, "{label}");
                assert_eq!(rig.phase(), before, "{label}");
            } else {
                assert_eq!(
                    rig.send(Input::Facts(facts())),
                    ["FetchAllowance"],
                    "{label}"
                );
                assert_eq!(rig.phase(), before, "{label}: a fase espera a resposta");
                rig.send(Input::Allowance(Ok(allowance_limited())));
                assert_eq!(rig.phase(), Phase::Ready, "{label}");
            }
            assert_eq!(
                rig.send(Input::Facts(facts_with(|f| f.auto_checkin = false))),
                ["Changed"],
                "{label}"
            );
            assert_eq!(
                rig.phase(),
                Phase::Blocked(Block::AutoCheckinOff),
                "{label}"
            );
        }
    }

    #[test]
    fn retry_from_a_block_goes_back_through_the_gate() {
        let mut rig = starting();
        assert_eq!(
            rig.at(s(2))
                .send(Input::StartAnswered(Err(Refusal::Capacity))),
            ["Changed"]
        );
        assert_eq!(rig.phase(), Phase::Blocked(Block::Capacity));
        assert_eq!(rig.send(Input::StartPressed), ["FetchAllowance"]);
        assert_eq!(rig.phase(), Phase::Blocked(Block::Capacity));
        assert_eq!(
            rig.send(Input::Allowance(Ok(allowance_limited()))),
            ["Changed"]
        );
        assert_eq!(rig.phase(), Phase::Ready);

        // De um fim, o "tentar de novo" é o mesmo caminho.
        let mut rig = live(Kind::Limited);
        rig.at(s(30)).send(Input::EndPressed);
        assert_eq!(rig.send(Input::StartPressed), ["FetchAllowance"]);
        assert_eq!(rig.phase(), Phase::Ended(EndCause::Server(EndReason::Host)));
    }

    // ---- Um fim voluntário volta ao ar com um toque ----

    /// Uma transmissão encerrada pelo botão, com o toque de volta já dado e a consulta ao plano
    /// a caminho.
    fn pressed_again_after_the_end_button() -> Rig {
        let mut rig = live(Kind::Limited);
        rig.at(s(30)).send(Input::EndPressed);
        assert_eq!(rig.phase(), Phase::Ended(EndCause::Server(EndReason::Host)));
        assert_eq!(rig.send(Input::StartPressed), ["FetchAllowance"]);
        rig
    }

    #[test]
    fn a_voluntary_end_starts_again_with_one_press() {
        let mut rig = pressed_again_after_the_end_button();
        assert_eq!(
            rig.send(Input::Allowance(Ok(allowance_limited()))),
            ["Changed", "EnsureSession"]
        );
        assert_eq!(rig.phase(), Phase::Starting);
    }

    #[test]
    fn a_voluntary_end_that_the_plan_blocks_shows_the_block() {
        let mut rig = pressed_again_after_the_end_button();
        let spent = Allowance {
            daily_seconds_left: Some(0),
            ..allowance_limited()
        };
        let effects = rig.send(Input::Allowance(Ok(spent)));
        assert!(!has(&effects, "EnsureSession"), "{effects:?}");
        assert_eq!(
            rig.phase(),
            Phase::Blocked(Block::DailyLimit {
                resets_at: Some(utc("2026-12-07T03:00:00Z"))
            })
        );
        // Uma releitura dos fatos que leve a `Ready` não começa nada.
        let effects = rig.send(Input::Facts(facts()));
        assert_eq!(effects, ["FetchAllowance"]);
        let effects = rig.send(Input::Allowance(Ok(allowance_limited())));
        assert!(!has(&effects, "EnsureSession"), "{effects:?}");
        assert_eq!(rig.phase(), Phase::Ready);
    }

    #[test]
    fn the_intent_does_not_survive_a_local_stop() {
        let mut rig = pressed_again_after_the_end_button();
        assert_eq!(
            rig.send(Input::Facts(facts_with(|f| f.auto_checkin = false))),
            ["Changed"]
        );
        assert_eq!(rig.phase(), Phase::Blocked(Block::AutoCheckinOff));
        // Com os fatos de volta o portão consulta o plano e chega a `Ready`, sem começar. A
        // resposta velha da primeira consulta pede a nova.
        assert_eq!(rig.send(Input::Facts(facts())), NONE);
        assert_eq!(
            rig.send(Input::Allowance(Ok(allowance_limited()))),
            ["FetchAllowance"]
        );
        let effects = rig.send(Input::Allowance(Ok(allowance_limited())));
        assert!(!has(&effects, "EnsureSession"), "{effects:?}");
        assert_eq!(rig.phase(), Phase::Ready);
    }

    #[test]
    fn the_intent_counts_until_its_limit() {
        // O toque é em 30 s (ver `pressed_again_after_the_end_button`).
        let mut rig = pressed_again_after_the_end_button();
        let effects = rig
            .at(s(30) + START_INTENT_LIMIT - ms(1))
            .send(Input::Allowance(Ok(allowance_limited())));
        assert_eq!(effects, ["Changed", "EnsureSession"]);
        assert_eq!(rig.phase(), Phase::Starting);

        let mut rig = pressed_again_after_the_end_button();
        let effects = rig
            .at(s(30) + START_INTENT_LIMIT)
            .send(Input::Allowance(Ok(allowance_limited())));
        assert_eq!(effects, ["Changed", "EnsureSession"]);
    }

    #[test]
    fn a_late_plan_answer_only_leaves_the_phase_ready() {
        let mut rig = pressed_again_after_the_end_button();
        let effects = rig
            .at(s(30) + START_INTENT_LIMIT + ms(1))
            .send(Input::Allowance(Ok(allowance_limited())));
        assert!(!has(&effects, "EnsureSession"), "{effects:?}");
        assert_eq!(rig.phase(), Phase::Ready);
        // Sem intenção guardada: um novo toque começa, como num `Ready` qualquer.
        assert_eq!(rig.send(Input::StartPressed), ["Changed", "EnsureSession"]);
    }

    #[test]
    fn a_refused_plan_after_a_voluntary_end_blocks_and_starts_nothing_later() {
        let mut rig = pressed_again_after_the_end_button();
        let effects = rig.send(Input::Allowance(Err(Refusal::Network)));
        assert!(!has(&effects, "EnsureSession"), "{effects:?}");
        assert_eq!(rig.phase(), Phase::Blocked(Block::Unreachable));
        // Um `Ready` alcançado por outro caminho não começa sozinho.
        assert_eq!(rig.send(Input::Facts(facts())), ["FetchAllowance"]);
        let effects = rig.send(Input::Allowance(Ok(allowance_limited())));
        assert!(!has(&effects, "EnsureSession"), "{effects:?}");
        assert_eq!(rig.phase(), Phase::Ready);
    }

    #[test]
    fn other_ends_still_take_two_presses() {
        let mut lost = reconnecting();
        assert_eq!(lost.at(s(50)).tick(), ["PollCurrent"]);
        lost.send(on_air_answer(current_live_limited()));
        let mut signal = polling(OnAir::Live);
        signal.send(on_air_answer(current_ended(EndReason::SignalLost)));
        let mut encoder = live(Kind::Limited);
        encoder
            .at(s(10))
            .send(media_end(PipelineEnd::Feed(FeedEnd::EncoderStalled)));
        let mut failed = media_requested(Kind::Limited);
        failed
            .at(s(3))
            .send(Input::MediaStarted(Err(MediaProblem::Refused)));
        let mut closed = live(Kind::Limited);
        closed
            .at(s(10))
            .send(media_end(PipelineEnd::Publish(FailReason::Closed)));
        closed.send(on_air_answer(current_live_limited()));
        let mut auth = reconnecting();
        auth.at(s(21))
            .send(Input::StartAnswered(Err(Refusal::AuthEnded)));
        let rigs = [
            ("ConnectionLost", EndCause::ConnectionLost, lost),
            (
                "Server(SignalLost)",
                EndCause::Server(EndReason::SignalLost),
                signal,
            ),
            ("EncoderStopped", EndCause::EncoderStopped, encoder),
            ("StartFailed", EndCause::StartFailed, failed),
            ("MediaClosed", EndCause::MediaClosed, closed),
            ("AuthEnded", EndCause::AuthEnded, auth),
        ];
        for (label, cause, mut rig) in rigs {
            assert_eq!(rig.phase(), Phase::Ended(cause), "{label}");
            assert_eq!(rig.send(Input::StartPressed), ["FetchAllowance"], "{label}");
            let effects = rig.send(Input::Allowance(Ok(allowance_limited())));
            assert!(!has(&effects, "EnsureSession"), "{label}: {effects:?}");
            assert_eq!(rig.phase(), Phase::Ready, "{label}");
        }
    }

    // ---- Um fim fica até alguém agir ----

    /// Transmissões que acabaram, uma por causa: a conexão perdida, o fim do servidor, o
    /// codificador parado, o botão e a partida que falhou.
    fn ends() -> Vec<(&'static str, Rig)> {
        let mut lost = reconnecting();
        assert_eq!(lost.at(s(50)).tick(), ["PollCurrent"]);
        lost.send(on_air_answer(current_live_limited()));
        let mut server = polling(OnAir::Live);
        server.send(on_air_answer(current_ended(EndReason::SignalLost)));
        let mut encoder = live(Kind::Limited);
        encoder
            .at(s(10))
            .send(media_end(PipelineEnd::Feed(FeedEnd::EncoderStalled)));
        let mut host = live(Kind::Limited);
        host.at(s(10)).send(Input::EndPressed);
        let mut failed = media_requested(Kind::Limited);
        failed
            .at(s(3))
            .send(Input::MediaStarted(Err(MediaProblem::Refused)));
        let rigs = vec![
            ("conexão perdida", lost),
            ("fim do servidor", server),
            ("codificador parado", encoder),
            ("botão de encerrar", host),
            ("partida que falhou", failed),
        ];
        let causes: Vec<Phase> = rigs.iter().map(|(_, rig)| rig.phase()).collect();
        assert_eq!(
            causes,
            [
                Phase::Ended(EndCause::ConnectionLost),
                Phase::Ended(EndCause::Server(EndReason::SignalLost)),
                Phase::Ended(EndCause::EncoderStopped),
                Phase::Ended(EndCause::Server(EndReason::Host)),
                Phase::Ended(EndCause::StartFailed),
            ]
        );
        rigs
    }

    #[test]
    fn rereading_the_facts_after_an_end_keeps_the_cause() {
        for (label, mut rig) in ends() {
            let before = rig.m.view();
            for _ in 0..3 {
                assert_eq!(rig.send(Input::Facts(facts())), NONE, "{label}");
                assert_eq!(rig.m.view(), before, "{label}");
            }
            // O "tentar de novo" ainda consulta o plano.
            assert_eq!(rig.send(Input::StartPressed), ["FetchAllowance"], "{label}");
            assert_eq!(rig.m.view(), before, "{label}: a fase espera a resposta");
        }
    }

    #[test]
    fn facts_after_an_end_still_apply_the_local_stops() {
        type Change = fn(&mut Facts);
        let stops: [(&str, Change, Phase); 3] = [
            (
                "jogo descarregado",
                |f| f.in_game = false,
                Phase::Unavailable,
            ),
            (
                "placa de vídeo",
                |f| f.gpu_game = true,
                Phase::Blocked(Block::GpuGame),
            ),
            (
                "sem a permissão live",
                |f| f.scope_live = false,
                Phase::Blocked(Block::NeedsAuth),
            ),
        ];
        for (stop, change, expected) in stops {
            for (label, mut rig) in ends() {
                assert_eq!(
                    rig.send(Input::Facts(facts_with(change))),
                    ["Changed"],
                    "{label}: {stop}"
                );
                assert_eq!(rig.phase(), expected, "{label}: {stop}");
            }
        }
    }

    /// `Ready` com uma consulta ao `allowance` a caminho, pedida pela releitura do clique, e o
    /// botão já apertado: a consulta fica velha.
    fn pressed_with_an_allowance_out() -> Rig {
        let mut rig = ready();
        assert_eq!(rig.send(Input::Facts(facts())), ["FetchAllowance"]);
        assert_eq!(rig.send(Input::StartPressed), ["Changed", "EnsureSession"]);
        rig
    }

    /// Tentativas que acabam fora do ar com a consulta velha ainda a caminho: a recusa do
    /// `start`, a sessão sem cartão e a partida que falhou.
    fn attempts_ended_with_an_allowance_out() -> Vec<(&'static str, Rig)> {
        let mut refused = pressed_with_an_allowance_out();
        assert_eq!(
            refused.at(s(1)).send(Input::SessionReady(Ok(ID))),
            [CALL_START]
        );
        assert_eq!(
            refused
                .at(s(2))
                .send(Input::StartAnswered(Err(Refusal::Capacity))),
            ["Changed"]
        );
        let mut no_card = pressed_with_an_allowance_out();
        assert_eq!(
            no_card
                .at(s(1))
                .send(Input::SessionReady(Err(SessionProblem::NoCard))),
            ["Changed"]
        );
        let mut failed = pressed_with_an_allowance_out();
        assert_eq!(
            failed.at(s(1)).send(Input::SessionReady(Ok(ID))),
            [CALL_START]
        );
        assert_eq!(
            failed
                .at(s(2))
                .send(Input::StartAnswered(Ok(start_limited()))),
            ["StartMedia"]
        );
        assert_eq!(
            failed
                .at(s(3))
                .send(Input::MediaStarted(Err(MediaProblem::Refused))),
            ["Changed", "CallEnd", STOP]
        );
        vec![
            ("recusa do start", refused),
            ("sessão sem cartão", no_card),
            ("partida que falhou", failed),
        ]
    }

    #[test]
    fn a_stale_allowance_after_an_attempt_settled_the_phase_is_dropped() {
        for (label, mut rig) in attempts_ended_with_an_allowance_out() {
            let before = rig.m.view();
            assert!(
                matches!(
                    before.phase,
                    Phase::Blocked(Block::Capacity)
                        | Phase::Blocked(Block::NoSession)
                        | Phase::Ended(EndCause::StartFailed)
                ),
                "{label}: {:?}",
                before.phase
            );
            assert_eq!(
                rig.send(Input::Allowance(Ok(allowance_limited()))),
                NONE,
                "{label}"
            );
            assert_eq!(rig.m.view(), before, "{label}");
            // A consulta voltou a "nenhuma": o "tentar de novo" pede outra na hora.
            assert_eq!(rig.send(Input::StartPressed), ["FetchAllowance"], "{label}");
        }
    }

    #[test]
    fn a_retry_with_the_stale_allowance_still_out_asks_again_when_it_returns() {
        // O "tentar de novo" chega antes da resposta velha: a consulta nova espera ela voltar,
        // e o portão, consultado depois da tentativa, é quem a recebe.
        for (label, mut rig) in attempts_ended_with_an_allowance_out() {
            let before = rig.phase();
            assert_eq!(rig.send(Input::StartPressed), NONE, "{label}");
            assert_eq!(
                rig.send(Input::Allowance(Ok(allowance_limited()))),
                ["FetchAllowance"],
                "{label}"
            );
            assert_eq!(rig.phase(), before, "{label}");
            assert_eq!(
                rig.send(Input::Allowance(Ok(allowance_limited()))),
                ["Changed"],
                "{label}"
            );
            assert_eq!(rig.phase(), Phase::Ready, "{label}");
        }
    }

    #[test]
    fn unloading_the_game_off_air_makes_the_card_unavailable() {
        let mut rig = ready();
        assert_eq!(rig.send(Input::GameUnloaded), ["Changed"]);
        assert_eq!(rig.phase(), Phase::Unavailable);
        assert_eq!(rig.send(Input::StartPressed), NONE);
        assert_eq!(rig.send(Input::Facts(facts())), ["FetchAllowance"]);
    }

    // ---- A transmissão ----

    #[test]
    fn the_begin_sequence_runs_in_order() {
        let mut rig = ready();
        assert_eq!(rig.send(Input::StartPressed), ["Changed", "EnsureSession"]);
        assert_eq!(rig.phase(), Phase::Starting);
        assert_eq!(rig.at(s(1)).send(Input::SessionReady(Ok(ID))), [CALL_START]);
        let effects = rig
            .at(s(2))
            .send_raw(Input::StartAnswered(Ok(start_limited())));
        assert_eq!(names(&effects), ["StartMedia"]);
        let Some(Effect::StartMedia { ingest }) = effects.first() else {
            panic!("esperava StartMedia");
        };
        assert!(
            ingest.url.expose() == WHIP_URL,
            "a mídia não recebeu a URL da resposta"
        );
        assert!(
            ingest.token.expose() == TOKEN,
            "a mídia não recebeu a credencial da resposta"
        );
        let view = rig.m.view();
        assert_eq!(view.phase, Phase::Starting);
        assert_eq!(view.max_seconds, Some(180));
        assert!(!view.unlimited);
        assert_eq!(view.watch_url.as_deref(), Some(WATCH_URL));

        assert_eq!(rig.at(s(3)).send(Input::MediaStarted(Ok(()))), NONE);
        assert_eq!(rig.at(s(4)).send(connected()), ["Changed"]);
        assert_eq!(rig.phase(), Phase::AwaitingVideo);
        assert_eq!(rig.m.next_wake(), Some(rig.mono(s(6))));
        assert_eq!(rig.at(ms(5_999)).tick(), NONE);
        assert_eq!(rig.at(s(6)).tick(), ["PollCurrent"]);
        assert_eq!(rig.send(on_air_answer(current_pending())), NONE);
        assert_eq!(rig.phase(), Phase::AwaitingVideo);
        assert_eq!(rig.at(ms(15_999)).tick(), NONE);
        assert_eq!(rig.at(s(16)).tick(), ["PollCurrent"]);
        assert_eq!(rig.send(on_air_answer(current_live_limited())), ["Changed"]);
        assert_eq!(rig.phase(), Phase::Live);
        let view = rig.m.view();
        assert_eq!(view.viewers, 4);
        assert_eq!(view.started_at, Some(utc("2026-12-06T17:00:05Z")));
        assert_eq!(view.ends_at, Some(utc("2026-12-06T17:03:05Z")));
    }

    #[test]
    fn a_second_start_press_while_starting_is_ignored() {
        let mut rig = ready();
        assert_eq!(rig.send(Input::StartPressed), ["Changed", "EnsureSession"]);
        assert_eq!(rig.send(Input::StartPressed), NONE);
        assert_eq!(rig.at(s(1)).send(Input::StartPressed), NONE);
        assert_eq!(rig.phase(), Phase::Starting);
        assert_eq!(rig.send(Input::SessionReady(Ok(ID))), [CALL_START]);
        assert_eq!(rig.send(Input::StartPressed), NONE);
        assert_eq!(rig.send(Input::SessionReady(Ok(ID))), NONE);
    }

    #[test]
    fn start_presses_on_air_change_nothing() {
        let mut rigs = on_air_with_media();
        rigs.push(("Starting sem mídia", starting()));
        for (label, mut rig) in rigs {
            let before = rig.m.view();
            assert_eq!(rig.send(Input::StartPressed), NONE, "{label}");
            assert_eq!(rig.m.view(), before, "{label}");
        }
    }

    #[test]
    fn a_session_without_a_card_blocks_as_no_session() {
        let mut rig = ready();
        rig.send(Input::StartPressed);
        assert_eq!(
            rig.at(s(1))
                .send(Input::SessionReady(Err(SessionProblem::NoCard))),
            ["Changed"]
        );
        assert_eq!(rig.phase(), Phase::Blocked(Block::NoSession));
        assert_eq!(rig.m.next_wake(), None);
    }

    #[test]
    fn a_failed_session_sync_blocks_as_unreachable() {
        let mut rig = ready();
        rig.send(Input::StartPressed);
        assert_eq!(
            rig.at(s(1))
                .send(Input::SessionReady(Err(SessionProblem::Failed))),
            ["Changed"]
        );
        assert_eq!(rig.phase(), Phase::Blocked(Block::Unreachable));
        assert_eq!(rig.m.next_wake(), None);
    }

    #[test]
    fn every_start_refusal_becomes_its_block_without_live_end() {
        let cases = [
            (Refusal::Unavailable, Block::Unreachable),
            (Refusal::InvalidRequest, Block::Unreachable),
            (Refusal::Paused, Block::Paused),
            (Refusal::Billing, Block::Unreachable),
            (Refusal::Tier, Block::Tier),
            (Refusal::NoSession, Block::NoSession),
            (Refusal::VisibilityPrivate, Block::VisibilityPrivate),
            (
                Refusal::BudgetExhausted {
                    resets_at: Some(utc("2027-01-01T00:00:00Z")),
                },
                Block::Budget {
                    resets_at: Some(utc("2027-01-01T00:00:00Z")),
                },
            ),
            (
                Refusal::DailyLimit {
                    resets_at: Some(utc("2026-12-07T03:00:00Z")),
                },
                Block::DailyLimit {
                    resets_at: Some(utc("2026-12-07T03:00:00Z")),
                },
            ),
            (Refusal::Capacity, Block::Capacity),
            (Refusal::MissingScope, Block::NeedsAuth),
            (Refusal::Network, Block::Unreachable),
            (Refusal::AuthEnded, Block::NeedsAuth),
        ];
        for (refusal, block) in cases {
            let mut rig = starting();
            let effects = rig
                .at(s(2))
                .send(Input::StartAnswered(Err(refusal.clone())));
            assert_eq!(effects, ["Changed"], "{refusal:?}");
            assert_eq!(rig.phase(), Phase::Blocked(block), "{refusal:?}");
            assert_eq!(rig.m.next_wake(), None, "{refusal:?}");
            assert_eq!(rig.at(s(60)).tick(), NONE, "{refusal:?}");
        }
    }

    #[test]
    fn a_failure_after_start_calls_live_end() {
        let mut rig = media_requested(Kind::Limited);
        assert_eq!(
            rig.at(s(3))
                .send(Input::MediaStarted(Err(MediaProblem::Encoder))),
            ["Changed", "CallEnd", STOP]
        );
        assert_eq!(rig.phase(), Phase::Ended(EndCause::EncoderStopped));
    }

    #[test]
    fn each_media_start_failure_ends_with_its_cause() {
        let cases = [
            (MediaProblem::Encoder, EndCause::EncoderStopped),
            (MediaProblem::Gpu, EndCause::GpuGame),
            (MediaProblem::Refused, EndCause::StartFailed),
            (MediaProblem::Failed, EndCause::StartFailed),
            (MediaProblem::Cancelled, EndCause::StartFailed),
        ];
        for (problem, cause) in cases {
            let mut rig = media_requested(Kind::Limited);
            assert_eq!(
                rig.at(s(3)).send(Input::MediaStarted(Err(problem))),
                ["Changed", "CallEnd", STOP],
                "{problem:?}"
            );
            assert_eq!(rig.phase(), Phase::Ended(cause), "{problem:?}");
        }
    }

    #[test]
    fn the_start_deadline_is_forty_five_seconds() {
        let mut rig = with_media(Kind::Limited);
        assert_eq!(rig.m.next_wake(), Some(rig.mono(s(45))));
        assert_eq!(rig.at(ms(44_999)).tick(), NONE);
        assert_eq!(rig.phase(), Phase::Starting);
        assert_eq!(
            rig.at(s(45)).tick(),
            ["CancelStart", "Changed", "CallEnd", STOP]
        );
        assert_eq!(rig.phase(), Phase::Ended(EndCause::StartFailed));

        // Conectada, mas o servidor nunca diz que está no ar.
        let mut rig = awaiting(Kind::Limited);
        for t in [6, 16, 26, 36] {
            assert_eq!(rig.at(s(t)).tick(), ["PollCurrent"]);
            assert_eq!(rig.send(on_air_answer(current_pending())), NONE);
        }
        assert_eq!(rig.at(s(44)).tick(), NONE);
        assert_eq!(rig.phase(), Phase::AwaitingVideo);
        assert_eq!(
            rig.at(s(45)).tick(),
            ["CancelStart", "Changed", "CallEnd", STOP]
        );
        assert_eq!(rig.phase(), Phase::Ended(EndCause::StartFailed));

        // No ar, o prazo de começar já não vale.
        let mut rig = live(Kind::Limited);
        assert!(!has(&rig.at(s(46)).tick(), "CallEnd"));
        assert_eq!(rig.phase(), Phase::Live);
    }

    #[test]
    fn polls_follow_the_ten_second_rhythm_on_air() {
        let mut rig = live(Kind::Limited);
        assert_eq!(rig.at(ms(15_999)).tick(), NONE);
        assert_eq!(rig.at(s(16)).tick(), ["PollCurrent"]);
        assert_eq!(rig.send(on_air_answer(current_live_limited())), NONE);
        assert_eq!(rig.at(s(25)).tick(), NONE);
        assert_eq!(rig.at(s(26)).tick(), ["PollCurrent"]);
        // Uma consulta por vez: sem resposta, a da vez seguinte não sai.
        assert_eq!(rig.at(s(36)).tick(), NONE);
        assert_eq!(
            rig.at(s(37)).send(on_air_answer(current_live_limited())),
            NONE
        );
        assert_eq!(rig.at(s(46)).tick(), ["PollCurrent"]);
    }

    #[test]
    fn a_current_answer_on_air_announces_only_changes() {
        let mut rig = live(Kind::Limited);
        let mut answer = current_live_limited();
        assert_eq!(rig.at(s(16)).tick(), ["PollCurrent"]);
        assert_eq!(rig.send(on_air_answer(answer.clone())), NONE);

        answer.viewers = 5;
        assert_eq!(rig.at(s(26)).tick(), ["PollCurrent"]);
        assert_eq!(rig.send(on_air_answer(answer.clone())), ["Changed"]);
        assert_eq!(rig.m.view().viewers, 5);

        answer.ends_at = Some(utc("2026-12-06T17:04:05Z"));
        assert_eq!(rig.at(s(36)).tick(), ["PollCurrent"]);
        assert_eq!(rig.send(on_air_answer(answer.clone())), ["Changed"]);

        answer.started_at = Some(utc("2026-12-06T17:00:06Z"));
        assert_eq!(rig.at(s(46)).tick(), ["PollCurrent"]);
        assert_eq!(rig.send(on_air_answer(answer.clone())), ["Changed"]);

        assert_eq!(rig.at(s(56)).tick(), ["PollCurrent"]);
        assert_eq!(rig.send(on_air_answer(answer)), NONE);
        assert_eq!(rig.phase(), Phase::Live);
    }

    #[test]
    fn ended_in_current_tears_down_without_live_end() {
        for phase in POLLING {
            for reason in REASONS {
                let mut rig = polling(phase);
                assert_eq!(
                    rig.send(on_air_answer(current_ended(reason))),
                    ["Changed", STOP],
                    "{phase:?} {reason:?}"
                );
                assert_eq!(
                    rig.phase(),
                    Phase::Ended(EndCause::Server(reason)),
                    "{phase:?} {reason:?}"
                );
            }
            // Encerrada sem motivo legível.
            let mut rig = polling(phase);
            let no_reason = CurrentLive {
                end_reason: None,
                ..current_ended(EndReason::Admin)
            };
            assert_eq!(rig.send(on_air_answer(no_reason)), ["Changed", STOP]);
            assert_eq!(
                rig.phase(),
                Phase::Ended(EndCause::Server(EndReason::Other)),
                "{phase:?}"
            );
        }
    }

    #[test]
    fn a_vanished_live_in_current_ends_without_live_end() {
        for phase in POLLING {
            let mut rig = polling(phase);
            assert_eq!(
                rig.send(Input::Current(Ok(None))),
                ["Changed", STOP],
                "{phase:?}"
            );
            assert_eq!(
                rig.phase(),
                Phase::Ended(EndCause::Server(EndReason::Other)),
                "{phase:?}"
            );
        }
    }

    #[test]
    fn another_live_in_current_is_no_live() {
        let other_live = CurrentLive {
            live_id: OTHER_LIVE.into(),
            ..current_live_limited()
        };
        let other_ended = CurrentLive {
            live_id: OTHER_LIVE.into(),
            ..current_ended(EndReason::Host)
        };
        for phase in POLLING {
            for live in [other_live.clone(), other_ended.clone()] {
                let mut rig = polling(phase);
                assert_eq!(
                    rig.send(on_air_answer(live)),
                    ["Changed", STOP],
                    "{phase:?}"
                );
                assert_eq!(
                    rig.phase(),
                    Phase::Ended(EndCause::Server(EndReason::Other)),
                    "{phase:?}"
                );
            }
        }
    }

    #[test]
    fn auth_ended_on_air_tears_down_and_asks_to_authorize() {
        for phase in POLLING {
            for refusal in [Refusal::AuthEnded, Refusal::MissingScope] {
                let mut rig = polling(phase);
                assert_eq!(
                    rig.send(Input::Current(Err(refusal.clone()))),
                    ["Changed", STOP],
                    "{phase:?} {refusal:?}"
                );
                assert_eq!(rig.phase(), Phase::Ended(EndCause::AuthEnded));
                let effects = rig.send(Input::Facts(facts_with(|f| f.scope_live = false)));
                assert_eq!(effects, ["Changed"], "{phase:?} {refusal:?}");
                assert_eq!(rig.phase(), Phase::Blocked(Block::NeedsAuth));
            }
        }
    }

    #[test]
    fn failed_current_polls_never_end_the_broadcast() {
        let mut rig = live(Kind::Limited);
        for i in 0..20 {
            let t = 16 + i * 10;
            assert_eq!(rig.at(s(t)).tick(), ["PollCurrent"], "consulta {i}");
            assert_eq!(rig.send(Input::Current(Err(Refusal::Network))), NONE);
            assert_eq!(rig.phase(), Phase::Live);
        }
        let others = [
            Refusal::Unavailable,
            Refusal::Paused,
            Refusal::Billing,
            Refusal::Tier,
            Refusal::NoSession,
            Refusal::VisibilityPrivate,
            Refusal::BudgetExhausted { resets_at: None },
            Refusal::DailyLimit { resets_at: None },
            Refusal::Capacity,
            Refusal::InvalidRequest,
        ];
        let mut t = 216;
        for refusal in others {
            assert_eq!(rig.at(s(t)).tick(), ["PollCurrent"], "{refusal:?}");
            assert_eq!(rig.send(Input::Current(Err(refusal))), NONE);
            assert_eq!(rig.phase(), Phase::Live);
            t += 10;
        }

        let mut rig = awaiting(Kind::Limited);
        assert_eq!(rig.at(s(6)).tick(), ["PollCurrent"]);
        assert_eq!(rig.send(Input::Current(Err(Refusal::Network))), NONE);
        assert_eq!(rig.phase(), Phase::AwaitingVideo);
        assert_eq!(rig.at(s(16)).tick(), ["PollCurrent"]);
    }

    #[test]
    fn the_session_is_synced_every_thirty_minutes_on_air() {
        let mut rig = live(Kind::Limited);
        let effects = rig.at(s(6 + 1799)).tick();
        assert_eq!(effects, ["PollCurrent"]);
        assert_eq!(rig.send(on_air_answer(current_live_limited())), NONE);
        assert_eq!(rig.at(s(6 + 1800)).tick(), ["EnsureSession"]);
        // O resultado no ar é ignorado, venha como vier.
        assert_eq!(
            rig.send(Input::SessionReady(Err(SessionProblem::NoCard))),
            NONE
        );
        assert_eq!(rig.phase(), Phase::Live);
        assert_eq!(rig.at(s(6 + 3600)).tick(), ["PollCurrent", "EnsureSession"]);
        assert_eq!(rig.send(Input::SessionReady(Ok(999))), NONE);
        assert_eq!(rig.phase(), Phase::Live);
    }

    #[test]
    fn an_unlimited_plan_renews_five_minutes_before_expiry() {
        let mut rig = live(Kind::Unlimited);
        let effects = rig.at(s(RENEW_AT - 60)).tick();
        assert!(!has(&effects, CALL_START), "{effects:?}");
        assert_eq!(rig.at(s(RENEW_AT)).tick(), [CALL_START]);
        rig.at(s(RENEW_AT + 1));
        let fresh = start_unlimited(NEW_TOKEN, rig.now().utc + TimeDelta::hours(4));
        let effects = rig.send_raw(Input::StartAnswered(Ok(fresh)));
        assert_eq!(names(&effects), ["SwapMedia"]);
        let Some(Effect::SwapMedia { ingest }) = effects.first() else {
            panic!("esperava SwapMedia");
        };
        assert!(
            ingest.token.expose() == NEW_TOKEN,
            "a troca não recebeu a credencial nova"
        );
        assert_eq!(
            rig.at(s(RENEW_AT + 2)).send(Input::MediaStarted(Ok(()))),
            NONE
        );
        assert_eq!(rig.phase(), Phase::Live);
        // A renovação seguinte sai pela credencial nova.
        let next = RENEW_AT + 1 + 4 * 3600 - 5 * 60;
        assert!(!has(&rig.at(s(next - 1)).tick(), CALL_START));
        assert!(has(&rig.at(s(next)).tick(), CALL_START));
    }

    #[test]
    fn a_limited_plan_never_renews() {
        let mut rig = live(Kind::Limited);
        // Passa do fim da transmissão e do fim da credencial (17:04).
        for t in (16..=4200).step_by(10) {
            let effects = rig.at(s(t)).tick();
            assert!(!has(&effects, CALL_START), "em {t} s: {effects:?}");
            if has(&effects, "PollCurrent") {
                rig.send(on_air_answer(current_live_limited()));
            }
            if has(&effects, "EnsureSession") {
                rig.send(Input::SessionReady(Ok(ID)));
            }
        }
        assert_eq!(rig.phase(), Phase::Live);
    }

    #[test]
    fn a_failed_renewal_keeps_the_broadcast() {
        let mut rig = renewing();
        assert_eq!(rig.send(Input::StartAnswered(Err(Refusal::Network))), NONE);
        assert_eq!(rig.phase(), Phase::Live);
        // Tenta de novo a cada 30 s enquanto a credencial em uso valer (até 2 s + 4 h).
        let expires = 2 + 4 * 3600;
        let mut t = RENEW_AT + 30;
        loop {
            assert!(!has(&rig.at(s(t - 1)).tick(), CALL_START), "em {} s", t - 1);
            assert!(has(&rig.at(s(t)).tick(), CALL_START), "em {t} s");
            assert_eq!(rig.send(Input::StartAnswered(Err(Refusal::Network))), NONE);
            if t + 30 >= expires {
                break;
            }
            t += 30;
        }
        for t in [expires, expires + 600] {
            assert!(!has(&rig.at(s(t)).tick(), CALL_START), "em {t} s");
        }
        assert_eq!(rig.phase(), Phase::Live);
    }

    #[test]
    fn a_failed_renewal_swap_keeps_the_broadcast() {
        let mut rig = renewing();
        rig.at(s(RENEW_AT + 1));
        let fresh = start_unlimited(NEW_TOKEN, rig.now().utc + TimeDelta::hours(4));
        assert_eq!(rig.send(Input::StartAnswered(Ok(fresh))), ["SwapMedia"]);
        assert_eq!(
            rig.at(s(RENEW_AT + 2))
                .send(Input::MediaStarted(Err(MediaProblem::Failed))),
            NONE
        );
        assert_eq!(rig.phase(), Phase::Live);
        assert!(!has(&rig.at(s(RENEW_AT + 31)).tick(), CALL_START));
        assert!(has(&rig.at(s(RENEW_AT + 32)).tick(), CALL_START));
    }

    // ---- A renovação nunca fica sem marca ----

    /// O fim da credencial da partida, no plano sem limite: 2 s + 4 h.
    const EXPIRES: u64 = 2 + 4 * 3600;

    /// Uma resposta `Ok` ao `start` com uma credencial nova de quatro horas.
    fn fresh_answer(rig: &Rig) -> StartAnswer {
        start_unlimited(NEW_TOKEN, rig.now().utc + TimeDelta::hours(4))
    }

    /// No ar, com a credencial da partida em uso e já dentro dos 5 min de antecedência: a partir
    /// de `from`, o instante em que nada mais ficou a caminho (nem chamada ao `start`, nem
    /// troca), a renovação sai de novo em 30 s, e não antes.
    fn assert_renewal_rearmed(rig: &mut Rig, from: u64) {
        assert!(from + 30 < EXPIRES);
        assert!(rig.m.next_wake().is_some(), "nenhum prazo armado");
        let (early, due) = (from + 29, from + 30);
        let effects = rig.at(s(early)).tick();
        assert!(!has(&effects, CALL_START), "em {early} s: {effects:?}");
        let effects = rig.at(s(due)).tick();
        assert!(has(&effects, CALL_START), "em {due} s: {effects:?}");
        assert_eq!(rig.phase(), Phase::Live);
    }

    #[test]
    fn a_drop_that_recovers_during_a_renewal_call_keeps_the_renewal_armed() {
        let mut rig = renewing();
        // A queda aproveita o `start` da renovação a caminho; a mídia volta antes da resposta,
        // que é descartada.
        assert_eq!(rig.at(s(RENEW_AT + 1)).send(disconnected()), ["Changed"]);
        assert_eq!(rig.at(s(RENEW_AT + 2)).send(connected()), ["Changed"]);
        assert_eq!(rig.phase(), Phase::Live);
        rig.at(s(RENEW_AT + 3));
        let answer = fresh_answer(&rig);
        assert_eq!(rig.send(Input::StartAnswered(Ok(answer))), NONE);
        assert_renewal_rearmed(&mut rig, RENEW_AT + 3);
    }

    #[test]
    fn a_drop_that_recovers_during_a_renewal_swap_keeps_the_renewal_armed() {
        let mut rig = renewing();
        rig.at(s(RENEW_AT + 1));
        let answer = fresh_answer(&rig);
        assert_eq!(rig.send(Input::StartAnswered(Ok(answer))), ["SwapMedia"]);
        // A queda aproveita a troca a caminho; a mídia volta, e a troca falha depois.
        assert_eq!(rig.at(s(RENEW_AT + 2)).send(disconnected()), ["Changed"]);
        assert_eq!(rig.at(s(RENEW_AT + 3)).send(connected()), ["Changed"]);
        assert_eq!(
            rig.at(s(RENEW_AT + 4))
                .send(Input::MediaStarted(Err(MediaProblem::Failed))),
            NONE
        );
        assert_eq!(rig.phase(), Phase::Live);
        // A credencial em uso segue a da partida: a renovação é medida por ela, não pela nova.
        assert_renewal_rearmed(&mut rig, RENEW_AT + 4);
    }

    #[test]
    fn a_renewal_answer_that_becomes_a_failed_reconnect_swap_keeps_the_renewal_armed() {
        let mut rig = renewing();
        // A resposta da renovação chega já na reconexão e vira a troca dela, que falha.
        assert_eq!(rig.at(s(RENEW_AT + 1)).send(disconnected()), ["Changed"]);
        rig.at(s(RENEW_AT + 2));
        let answer = fresh_answer(&rig);
        assert_eq!(rig.send(Input::StartAnswered(Ok(answer))), ["SwapMedia"]);
        assert_eq!(
            rig.at(s(RENEW_AT + 3))
                .send(Input::MediaStarted(Err(MediaProblem::Failed))),
            NONE
        );
        assert_eq!(rig.phase(), Phase::Reconnecting);
        // A mídia volta sozinha antes da nova tentativa de reconexão.
        assert_eq!(rig.at(s(RENEW_AT + 4)).send(connected()), ["Changed"]);
        assert_renewal_rearmed(&mut rig, RENEW_AT + 3);
    }

    #[test]
    fn a_refused_reconnect_during_a_renewal_keeps_the_renewal_armed() {
        let mut rig = renewing();
        // O `start` da renovação, aproveitado pela reconexão, é recusado; a mídia volta sozinha
        // antes da nova tentativa.
        assert_eq!(rig.at(s(RENEW_AT + 1)).send(disconnected()), ["Changed"]);
        assert_eq!(
            rig.at(s(RENEW_AT + 2))
                .send(Input::StartAnswered(Err(Refusal::Network))),
            NONE
        );
        assert_eq!(rig.at(s(RENEW_AT + 3)).send(connected()), ["Changed"]);
        assert_eq!(rig.phase(), Phase::Live);
        assert_renewal_rearmed(&mut rig, RENEW_AT + 2);
    }

    #[test]
    fn a_give_up_that_recovers_after_the_renewal_answer_keeps_the_renewal_armed() {
        let mut rig = renewing();
        assert_eq!(rig.at(s(RENEW_AT + 1)).send(disconnected()), ["Changed"]);
        // A janela vence com o `start` da renovação a caminho; a resposta chega durante a
        // desistência e é descartada; depois a mídia volta.
        assert_eq!(rig.at(s(RENEW_AT + 31)).tick(), ["PollCurrent"]);
        rig.at(s(RENEW_AT + 32));
        let answer = fresh_answer(&rig);
        assert_eq!(rig.send(Input::StartAnswered(Ok(answer))), NONE);
        assert_eq!(rig.at(s(RENEW_AT + 33)).send(connected()), ["Changed"]);
        assert_eq!(rig.send(on_air_answer(current_live_unlimited())), NONE);
        assert_eq!(rig.phase(), Phase::Live);
        assert_renewal_rearmed(&mut rig, RENEW_AT + 32);
    }

    #[test]
    fn a_give_up_that_recovers_before_the_renewal_answer_keeps_the_renewal_armed() {
        let mut rig = renewing();
        assert_eq!(rig.at(s(RENEW_AT + 1)).send(disconnected()), ["Changed"]);
        // A janela vence com o `start` da renovação a caminho; a mídia volta durante a
        // desistência, e a resposta que chega depois é descartada.
        assert_eq!(rig.at(s(RENEW_AT + 31)).tick(), ["PollCurrent"]);
        assert_eq!(rig.at(s(RENEW_AT + 32)).send(connected()), ["Changed"]);
        assert_eq!(rig.send(on_air_answer(current_live_unlimited())), NONE);
        rig.at(s(RENEW_AT + 33));
        let answer = fresh_answer(&rig);
        assert_eq!(rig.send(Input::StartAnswered(Ok(answer))), NONE);
        assert_eq!(rig.phase(), Phase::Live);
        assert_renewal_rearmed(&mut rig, RENEW_AT + 33);
    }

    #[test]
    fn a_give_up_that_recovers_after_a_failed_renewal_swap_keeps_the_renewal_armed() {
        let mut rig = renewing();
        rig.at(s(RENEW_AT + 1));
        let answer = fresh_answer(&rig);
        assert_eq!(rig.send(Input::StartAnswered(Ok(answer))), ["SwapMedia"]);
        assert_eq!(rig.at(s(RENEW_AT + 2)).send(disconnected()), ["Changed"]);
        // A janela vence com a troca da renovação a caminho; ela falha durante a desistência,
        // e depois a mídia volta.
        assert_eq!(rig.at(s(RENEW_AT + 32)).tick(), ["PollCurrent"]);
        assert_eq!(
            rig.at(s(RENEW_AT + 33))
                .send(Input::MediaStarted(Err(MediaProblem::Failed))),
            NONE
        );
        assert_eq!(rig.at(s(RENEW_AT + 34)).send(connected()), ["Changed"]);
        assert_eq!(rig.send(on_air_answer(current_live_unlimited())), NONE);
        assert_eq!(rig.phase(), Phase::Live);
        assert_renewal_rearmed(&mut rig, RENEW_AT + 33);
    }

    // ---- A renovação tem piso e só troca por uma credencial que rende mais ----

    /// A validade da credencial da partida no plano sem limite, como o servidor a mandou: a
    /// resposta chega às 17:00:02 com quatro horas.
    fn first_expiry() -> DateTime<Utc> {
        utc("2026-12-06T21:00:02Z")
    }

    /// A renovação responde com uma credencial que não acaba depois da em uso: é uma renovação
    /// que falhou, sem troca, e a tentativa seguinte sai 30 s depois.
    fn assert_renewal_not_extended(expires: DateTime<Utc>) {
        let mut rig = renewing();
        rig.at(s(RENEW_AT + 1));
        let answer = start_unlimited(NEW_TOKEN, expires);
        assert_eq!(rig.send(Input::StartAnswered(Ok(answer))), NONE);
        assert_eq!(rig.phase(), Phase::Live);
        assert_renewal_rearmed(&mut rig, RENEW_AT + 1);
    }

    #[test]
    fn a_renewal_answer_with_the_same_expiry_is_a_failed_renewal() {
        assert_renewal_not_extended(first_expiry());
    }

    #[test]
    fn a_renewal_answer_with_an_earlier_expiry_is_a_failed_renewal() {
        assert_renewal_not_extended(first_expiry() - TimeDelta::minutes(1));
    }

    /// Leva o relógio de `from` a `to`, um `Tick` por segundo, responde o que o ritmo pede e
    /// devolve os segundos em que saiu um `CallStart`.
    fn renewals_between(rig: &mut Rig, from: u64, to: u64) -> Vec<u64> {
        let mut calls = Vec::new();
        for t in from..=to {
            let effects = rig.at(s(t)).tick();
            if has(&effects, "PollCurrent") {
                rig.send(on_air_answer(current_live_unlimited()));
            }
            if has(&effects, "EnsureSession") {
                rig.send(Input::SessionReady(Ok(ID)));
            }
            if has(&effects, CALL_START) {
                calls.push(t);
            }
        }
        calls
    }

    #[test]
    fn a_credential_read_as_expired_renews_no_sooner_than_the_floor() {
        // A credencial da partida, em uso desde 2 s, já vencida pelo relógio local: a renovação
        // espera o piso de 5 min.
        let mut rig = live(Kind::UnlimitedExpired);
        assert_eq!(renewals_between(&mut rig, 7, 302), [302]);
        // O servidor estende (a validade nova é mais tarde que a em uso), mas o relógio local
        // ainda a lê como vencida.
        rig.at(s(303));
        let answer = start_unlimited(NEW_TOKEN, rig.now().utc - TimeDelta::hours(1));
        assert_eq!(rig.send(Input::StartAnswered(Ok(answer))), ["SwapMedia"]);
        assert_eq!(rig.at(s(304)).send(Input::MediaStarted(Ok(()))), NONE);
        // A credencial nova entrou em uso em 304 s: a renovação seguinte, só 5 min depois.
        assert_eq!(renewals_between(&mut rig, 305, 604), [604]);
        assert_eq!(rig.phase(), Phase::Live);
    }

    #[test]
    fn server_date_prevents_5m_renewal_loops_when_the_local_clock_is_far_ahead() {
        let mut rig = starting();
        rig.at(s(2));
        // Relógio local adiantado em 3 h 58 min frente ao `Date` do servidor: pelo relógio local
        // faltariam só 2 min, mas pelo `server_now` a credencial vale 4 h inteiras.
        let server_now = rig.now().utc - TimeDelta::hours(3) - TimeDelta::minutes(58);
        let expires = server_now + TimeDelta::hours(4);
        let mut answer = start_unlimited(TOKEN, expires);
        answer.server_now = Some(server_now);
        assert_eq!(rig.send(Input::StartAnswered(Ok(answer))), ["StartMedia"]);
        assert_eq!(rig.at(s(3)).send(Input::MediaStarted(Ok(()))), NONE);
        assert_eq!(rig.at(s(4)).send(connected()), ["Changed"]);
        assert_eq!(rig.at(s(6)).tick(), ["PollCurrent"]);
        assert_eq!(
            rig.send(on_air_answer(current_live_unlimited())),
            ["Changed"]
        );

        assert!(renewals_between(&mut rig, 7, 600).is_empty());
        assert!(!has(&rig.at(s(RENEW_AT - 1)).tick(), CALL_START));
        assert!(has(&rig.at(s(RENEW_AT)).tick(), CALL_START));

        // Na troca de renovação o relógio local continua adiantado em 3 h 58 min.
        rig.at(s(RENEW_AT + 1));
        let next_server_now = rig.now().utc - TimeDelta::hours(3) - TimeDelta::minutes(58);
        let mut next_answer = start_unlimited(NEW_TOKEN, next_server_now + TimeDelta::hours(4));
        next_answer.server_now = Some(next_server_now);
        assert_eq!(
            rig.send(Input::StartAnswered(Ok(next_answer))),
            ["SwapMedia"]
        );
        assert_eq!(
            rig.at(s(RENEW_AT + 2)).send(Input::MediaStarted(Ok(()))),
            NONE
        );
        assert!(renewals_between(&mut rig, RENEW_AT + 3, RENEW_AT + 600).is_empty());
    }

    #[test]
    fn server_date_renews_before_real_expiry_when_the_local_clock_is_behind() {
        let mut rig = starting();
        rig.at(s(2));
        // Relógio local atrasado em 20 min frente ao `Date` do servidor: sem `server_now`, a
        // renovação só sairia aos 4 h 15 min (15 min depois do vencimento real).
        let server_now = rig.now().utc + TimeDelta::minutes(20);
        let mut answer = start_unlimited(TOKEN, server_now + TimeDelta::hours(4));
        answer.server_now = Some(server_now);
        assert_eq!(rig.send(Input::StartAnswered(Ok(answer))), ["StartMedia"]);
        assert_eq!(rig.at(s(3)).send(Input::MediaStarted(Ok(()))), NONE);
        assert_eq!(rig.at(s(4)).send(connected()), ["Changed"]);
        assert_eq!(rig.at(s(6)).tick(), ["PollCurrent"]);
        assert_eq!(
            rig.send(on_air_answer(current_live_unlimited())),
            ["Changed"]
        );

        assert!(!has(&rig.at(s(RENEW_AT - 1)).tick(), CALL_START));
        assert!(has(&rig.at(s(RENEW_AT)).tick(), CALL_START));
    }

    #[test]
    fn a_disconnect_calls_start_again_and_swaps() {
        let mut rig = live(Kind::Limited);
        assert_eq!(rig.at(s(20)).send(disconnected()), ["Changed", CALL_START]);
        assert_eq!(rig.phase(), Phase::Reconnecting);
        // A transmissão aberta: o servidor devolve a mesma validade, só a credencial muda.
        let fresh = StartAnswer {
            ingest: ingest(NEW_TOKEN, utc("2026-12-06T17:04:00Z")),
            ..start_limited()
        };
        let effects = rig.at(s(21)).send_raw(Input::StartAnswered(Ok(fresh)));
        assert_eq!(names(&effects), ["SwapMedia"]);
        let Some(Effect::SwapMedia { ingest }) = effects.first() else {
            panic!("esperava SwapMedia");
        };
        assert!(
            ingest.token.expose() == NEW_TOKEN,
            "a troca não recebeu a credencial nova"
        );
        assert_eq!(rig.at(s(22)).send(Input::MediaStarted(Ok(()))), NONE);
        assert_eq!(rig.phase(), Phase::Reconnecting);
        assert_eq!(rig.at(s(23)).send(connected()), ["Changed"]);
        assert_eq!(rig.phase(), Phase::Live);
    }

    #[test]
    fn a_reconnect_answer_with_the_same_expiry_still_swaps() {
        // Para a transmissão aberta o servidor devolve a mesma validade: a reconexão não compara.
        let mut rig = live(Kind::Unlimited);
        assert_eq!(rig.at(s(20)).send(disconnected()), ["Changed", CALL_START]);
        let same = start_unlimited(NEW_TOKEN, first_expiry());
        assert_eq!(
            rig.at(s(21)).send(Input::StartAnswered(Ok(same))),
            ["SwapMedia"]
        );
        assert_eq!(rig.at(s(22)).send(Input::MediaStarted(Ok(()))), NONE);
        assert_eq!(rig.at(s(23)).send(connected()), ["Changed"]);
        assert_eq!(rig.phase(), Phase::Live);
    }

    // ---- Uma resposta com outra transmissão ----

    /// Uma transmissão que não é a aberta pela partida.
    const OTHER_LIVE: &str = "33333333-3333-3333-3333-333333333333";
    /// Outro caminho de ingestão para a mesma transmissão.
    const MOVED_WHIP_URL: &str = "https://outro-node.test/outro-caminho/whip";

    /// A mesma resposta, com outra transmissão.
    fn another_live(answer: StartAnswer) -> StartAnswer {
        StartAnswer {
            live_id: OTHER_LIVE.into(),
            ..answer
        }
    }

    /// A mesma resposta, com outro caminho de ingestão.
    fn moved(mut answer: StartAnswer) -> StartAnswer {
        answer.ingest.url = Secret::new(MOVED_WHIP_URL.into());
        answer
    }

    #[test]
    fn a_reconnect_answer_with_another_live_ends_both() {
        // O servidor já tinha encerrado a transmissão: o pedido da reconexão abriu outra.
        let mut rig = reconnecting();
        let answer = another_live(StartAnswer {
            ingest: ingest(NEW_TOKEN, utc("2026-12-06T17:04:21Z")),
            ..start_limited()
        });
        assert_eq!(
            rig.at(s(21)).send(Input::StartAnswered(Ok(answer))),
            ["Changed", "CallEnd", STOP]
        );
        assert_eq!(rig.phase(), Phase::Ended(EndCause::ConnectionLost));
        assert_eq!(rig.at(s(60)).tick(), NONE);
    }

    #[test]
    fn a_renewal_answer_with_another_live_ends_both() {
        // A validade nova rende mais que a em uso: é a outra transmissão que decide.
        let mut rig = renewing();
        rig.at(s(RENEW_AT + 1));
        let answer = another_live(fresh_answer(&rig));
        assert_eq!(
            rig.send(Input::StartAnswered(Ok(answer))),
            ["Changed", "CallEnd", STOP]
        );
        assert_eq!(
            rig.phase(),
            Phase::Ended(EndCause::Server(EndReason::Other))
        );
        assert_eq!(rig.at(s(RENEW_AT + 60)).tick(), NONE);
    }

    #[test]
    fn the_same_live_on_another_ingest_still_swaps() {
        // Reconexão: a troca leva o caminho novo.
        let mut rig = reconnecting();
        let answer = moved(StartAnswer {
            ingest: ingest(NEW_TOKEN, utc("2026-12-06T17:04:00Z")),
            ..start_limited()
        });
        let effects = rig.at(s(21)).send_raw(Input::StartAnswered(Ok(answer)));
        assert_eq!(names(&effects), ["SwapMedia"]);
        let Some(Effect::SwapMedia { ingest }) = effects.first() else {
            panic!("esperava SwapMedia");
        };
        assert!(
            ingest.url.expose() == MOVED_WHIP_URL,
            "a troca não recebeu o caminho novo"
        );
        assert_eq!(rig.phase(), Phase::Reconnecting);

        // Renovação.
        let mut rig = renewing();
        rig.at(s(RENEW_AT + 1));
        let answer = moved(fresh_answer(&rig));
        assert_eq!(rig.send(Input::StartAnswered(Ok(answer))), ["SwapMedia"]);
        assert_eq!(rig.phase(), Phase::Live);
    }

    #[test]
    fn a_reconnect_that_recovers_alone_discards_the_late_answer() {
        let mut rig = reconnecting();
        assert_eq!(rig.at(s(21)).send(connected()), ["Changed"]);
        assert_eq!(rig.phase(), Phase::Live);
        assert_eq!(
            rig.at(s(22))
                .send(Input::StartAnswered(Ok(start_limited()))),
            NONE
        );
        assert_eq!(rig.phase(), Phase::Live);
        // A queda seguinte chama o `start` de novo.
        assert_eq!(rig.at(s(23)).send(disconnected()), ["Changed", CALL_START]);
    }

    #[test]
    fn a_new_drop_reuses_the_start_call_still_out() {
        let mut rig = reconnecting();
        assert_eq!(rig.at(s(21)).send(connected()), ["Changed"]);
        // O `start` descartado ainda não voltou: ele serve à queda nova, sem um segundo.
        assert_eq!(rig.at(s(22)).send(disconnected()), ["Changed"]);
        assert_eq!(
            rig.at(s(23))
                .send(Input::StartAnswered(Ok(start_limited()))),
            ["SwapMedia"]
        );
    }

    #[test]
    fn a_reconnect_before_going_live_returns_to_awaiting_video() {
        let mut rig = awaiting(Kind::Limited);
        assert_eq!(rig.at(s(5)).send(disconnected()), ["Changed", CALL_START]);
        assert_eq!(rig.phase(), Phase::Reconnecting);
        assert_eq!(rig.at(s(6)).send(connected()), ["Changed"]);
        assert_eq!(rig.phase(), Phase::AwaitingVideo);
        assert_eq!(rig.send(Input::StartAnswered(Ok(start_limited()))), NONE);
    }

    #[test]
    fn the_reconnect_window_is_thirty_seconds() {
        let mut rig = reconnecting();
        assert_eq!(rig.m.next_wake(), Some(rig.mono(s(50))));
        assert_eq!(rig.at(ms(49_999)).tick(), NONE);
        assert_eq!(rig.phase(), Phase::Reconnecting);
        assert_eq!(rig.at(s(50)).tick(), ["PollCurrent"]);
        assert_eq!(rig.phase(), Phase::Reconnecting);
        // Desistindo, nenhum prazo resta: só a resposta decide.
        assert_eq!(rig.m.next_wake(), None);
        assert_eq!(rig.at(s(80)).tick(), NONE);
    }

    #[test]
    fn a_failed_reconnect_attempt_retries_in_three_seconds_within_the_window() {
        let mut rig = reconnecting();
        assert_eq!(
            rig.at(s(21))
                .send(Input::StartAnswered(Err(Refusal::Network))),
            NONE
        );
        assert_eq!(rig.m.next_wake(), Some(rig.mono(s(24))));
        assert_eq!(rig.at(ms(23_999)).tick(), NONE);
        assert_eq!(rig.at(s(24)).tick(), [CALL_START]);
        assert_eq!(
            rig.at(s(25))
                .send(Input::StartAnswered(Ok(start_limited()))),
            ["SwapMedia"]
        );
        assert_eq!(
            rig.at(s(26))
                .send(Input::MediaStarted(Err(MediaProblem::Failed))),
            NONE
        );
        assert_eq!(rig.at(ms(28_999)).tick(), NONE);
        assert_eq!(rig.at(s(29)).tick(), [CALL_START]);
        // Uma falha a 2,5 s do fim da janela não arma outra tentativa.
        assert_eq!(
            rig.at(ms(47_500))
                .send(Input::StartAnswered(Err(Refusal::Capacity))),
            NONE
        );
        assert_eq!(rig.at(ms(49_999)).tick(), NONE);
        assert_eq!(rig.at(s(50)).tick(), ["PollCurrent"]);
        assert_eq!(rig.phase(), Phase::Reconnecting);
    }

    #[test]
    fn a_reconnect_refused_for_lack_of_authorization_ends_as_auth_ended() {
        for refusal in [Refusal::AuthEnded, Refusal::MissingScope] {
            let mut rig = reconnecting();
            assert_eq!(
                rig.at(s(21))
                    .send(Input::StartAnswered(Err(refusal.clone()))),
                ["Changed", STOP],
                "{refusal:?}"
            );
            assert_eq!(rig.phase(), Phase::Ended(EndCause::AuthEnded));
        }
    }

    #[test]
    fn a_reconnect_that_gives_up_ends_as_the_server_says() {
        let mut rig = reconnecting();
        assert_eq!(rig.at(s(50)).tick(), ["PollCurrent"]);
        assert_eq!(
            rig.send(on_air_answer(current_ended(EndReason::SignalLost))),
            ["Changed", STOP]
        );
        assert_eq!(
            rig.phase(),
            Phase::Ended(EndCause::Server(EndReason::SignalLost))
        );
        // A resposta atrasada do `start` da reconexão não acha nada à espera.
        assert_eq!(rig.send(Input::StartAnswered(Ok(start_limited()))), NONE);
    }

    #[test]
    fn a_reconnect_that_gives_up_with_the_live_open_calls_live_end() {
        let mut rig = reconnecting();
        assert_eq!(rig.at(s(50)).tick(), ["PollCurrent"]);
        assert_eq!(
            rig.send(on_air_answer(current_live_limited())),
            ["Changed", "CallEnd", STOP]
        );
        assert_eq!(rig.phase(), Phase::Ended(EndCause::ConnectionLost));

        // Uma consulta que falha também desiste, com `live/end`.
        let mut rig = reconnecting();
        assert_eq!(rig.at(s(50)).tick(), ["PollCurrent"]);
        assert_eq!(
            rig.send(Input::Current(Err(Refusal::Network))),
            ["Changed", "CallEnd", STOP]
        );
        assert_eq!(rig.phase(), Phase::Ended(EndCause::ConnectionLost));
    }

    #[test]
    fn a_connection_back_during_the_give_up_keeps_the_broadcast() {
        let mut rig = reconnecting();
        assert_eq!(rig.at(s(50)).tick(), ["PollCurrent"]);
        assert_eq!(rig.at(s(51)).send(connected()), ["Changed"]);
        assert_eq!(rig.phase(), Phase::Live);
        assert_eq!(rig.send(on_air_answer(current_live_limited())), NONE);
        assert_eq!(rig.phase(), Phase::Live);
        assert!(rig.m.next_wake().is_some());
    }

    #[test]
    fn the_encoder_dying_ends_as_encoder_stopped() {
        let ends = [
            FeedEnd::EncoderExited(Some(1)),
            FeedEnd::EncoderExited(None),
            FeedEnd::EncoderStalled,
            FeedEnd::Io,
        ];
        for end in ends {
            for (label, mut rig) in on_air_with_media() {
                assert_eq!(
                    rig.send(media_end(PipelineEnd::Feed(end))),
                    ["Changed", "CallEnd", STOP],
                    "{label} {end:?}"
                );
                assert_eq!(
                    rig.phase(),
                    Phase::Ended(EndCause::EncoderStopped),
                    "{label} {end:?}"
                );
            }
        }
    }

    #[test]
    fn a_gpu_frame_on_air_ends_as_gpu_game() {
        for (label, mut rig) in on_air_with_media() {
            assert_eq!(
                rig.send(media_end(PipelineEnd::Feed(FeedEnd::GpuFrame))),
                ["Changed", "CallEnd", STOP],
                "{label}"
            );
            assert_eq!(rig.phase(), Phase::Ended(EndCause::GpuGame), "{label}");
        }
    }

    #[test]
    fn a_publisher_that_never_connects_ends_as_start_failed_or_as_a_lost_connection() {
        let mut rig = with_media(Kind::Limited);
        assert_eq!(
            rig.at(s(18)).send(media_end(PipelineEnd::NeverConnected)),
            ["Changed", "CallEnd", STOP]
        );
        assert_eq!(rig.phase(), Phase::Ended(EndCause::StartFailed));

        // Depois de conectar, é o publicador novo da reconexão que nunca conectou.
        let swapped = || {
            let mut rig = reconnecting();
            assert_eq!(
                rig.at(s(21))
                    .send(Input::StartAnswered(Ok(start_limited()))),
                ["SwapMedia"]
            );
            assert_eq!(rig.at(s(22)).send(Input::MediaStarted(Ok(()))), NONE);
            assert_eq!(
                rig.at(s(37)).send(media_end(PipelineEnd::NeverConnected)),
                ["PollCurrent"]
            );
            assert_eq!(rig.phase(), Phase::Reconnecting);
            // A mídia acabou: nenhuma nova tentativa sai, e a janela não conta mais.
            assert_eq!(rig.at(s(60)).tick(), NONE);
            rig
        };
        let mut rig = swapped();
        assert_eq!(
            rig.send(on_air_answer(current_live_limited())),
            ["Changed", "CallEnd", STOP]
        );
        assert_eq!(rig.phase(), Phase::Ended(EndCause::ConnectionLost));
        let mut rig = swapped();
        assert_eq!(
            rig.send(on_air_answer(current_ended(EndReason::SignalLost))),
            ["Changed", STOP]
        );
        assert_eq!(
            rig.phase(),
            Phase::Ended(EndCause::Server(EndReason::SignalLost))
        );
    }

    #[test]
    fn a_closed_media_session_with_the_live_still_open_ends_locally_without_live_end() {
        for reason in [FailReason::Closed, FailReason::Engine] {
            let mut rig = live(Kind::Limited);
            assert_eq!(
                rig.at(s(10)).send(media_end(PipelineEnd::Publish(reason))),
                ["PollCurrent"],
                "{reason:?}"
            );
            assert_eq!(rig.phase(), Phase::Live, "a fase espera a resposta");
            assert_eq!(rig.m.next_wake(), None);
            assert_eq!(rig.at(s(600)).tick(), NONE);
            assert_eq!(
                rig.send(on_air_answer(current_live_limited())),
                ["Changed", STOP],
                "{reason:?}"
            );
            assert_eq!(rig.phase(), Phase::Ended(EndCause::MediaClosed));
        }
        // Uma consulta que falha também acaba aqui, sem `live/end`.
        let mut rig = live(Kind::Limited);
        rig.at(s(10))
            .send(media_end(PipelineEnd::Publish(FailReason::Closed)));
        assert_eq!(
            rig.send(Input::Current(Err(Refusal::Network))),
            ["Changed", STOP]
        );
        assert_eq!(rig.phase(), Phase::Ended(EndCause::MediaClosed));
    }

    #[test]
    fn a_closed_media_session_after_a_server_cut_shows_the_server_reason() {
        let mut rig = live(Kind::Limited);
        assert_eq!(
            rig.at(s(10))
                .send(media_end(PipelineEnd::Publish(FailReason::Closed))),
            ["PollCurrent"]
        );
        assert_eq!(
            rig.send(on_air_answer(current_ended(EndReason::TimeLimit))),
            ["Changed", STOP]
        );
        assert_eq!(
            rig.phase(),
            Phase::Ended(EndCause::Server(EndReason::TimeLimit))
        );
    }

    #[test]
    fn a_closed_media_session_asks_the_current_again_after_an_older_answer() {
        let mut rig = live(Kind::Limited);
        assert_eq!(rig.at(s(16)).tick(), ["PollCurrent"]);
        // A consulta a caminho é de antes do fechamento: nenhuma segunda sai agora.
        assert_eq!(
            rig.at(s(17))
                .send(media_end(PipelineEnd::Publish(FailReason::Closed))),
            NONE
        );
        assert_eq!(
            rig.send(on_air_answer(current_live_limited())),
            ["PollCurrent"]
        );
        assert_eq!(rig.phase(), Phase::Live);
        assert_eq!(
            rig.send(on_air_answer(current_live_limited())),
            ["Changed", STOP]
        );
        assert_eq!(rig.phase(), Phase::Ended(EndCause::MediaClosed));
    }

    #[test]
    fn a_close_right_after_a_failed_swap_ends_as_connection_lost_with_live_end() {
        for after in [9, 10] {
            let mut rig = reconnecting();
            assert_eq!(
                rig.at(s(21))
                    .send(Input::StartAnswered(Ok(start_limited()))),
                ["SwapMedia"]
            );
            assert_eq!(
                rig.at(s(22))
                    .send(Input::MediaStarted(Err(MediaProblem::Failed))),
                NONE
            );
            assert_eq!(
                rig.at(s(22 + after))
                    .send(media_end(PipelineEnd::Publish(FailReason::Closed))),
                ["PollCurrent"],
                "{after} s depois"
            );
            assert_eq!(
                rig.send(on_air_answer(current_live_limited())),
                ["Changed", "CallEnd", STOP],
                "{after} s depois"
            );
            assert_eq!(rig.phase(), Phase::Ended(EndCause::ConnectionLost));
        }

        // A troca da renovação, no ar, segue a mesma regra.
        let mut rig = renewing();
        rig.at(s(RENEW_AT + 1));
        let fresh = start_unlimited(NEW_TOKEN, rig.now().utc + TimeDelta::hours(4));
        assert_eq!(rig.send(Input::StartAnswered(Ok(fresh))), ["SwapMedia"]);
        assert_eq!(
            rig.at(s(RENEW_AT + 2))
                .send(Input::MediaStarted(Err(MediaProblem::Failed))),
            NONE
        );
        assert_eq!(
            rig.at(s(RENEW_AT + 11))
                .send(media_end(PipelineEnd::Publish(FailReason::Closed))),
            ["PollCurrent"]
        );
        assert_eq!(
            rig.send(on_air_answer(current_live_unlimited())),
            ["Changed", "CallEnd", STOP]
        );
        assert_eq!(rig.phase(), Phase::Ended(EndCause::ConnectionLost));
    }

    #[test]
    fn a_close_right_after_a_failed_swap_shows_the_server_reason_when_it_ended() {
        let mut rig = reconnecting();
        rig.at(s(21))
            .send(Input::StartAnswered(Ok(start_limited())));
        rig.at(s(22))
            .send(Input::MediaStarted(Err(MediaProblem::Failed)));
        assert_eq!(
            rig.at(s(31))
                .send(media_end(PipelineEnd::Publish(FailReason::Closed))),
            ["PollCurrent"]
        );
        assert_eq!(
            rig.send(on_air_answer(current_ended(EndReason::SignalLost))),
            ["Changed", STOP]
        );
        assert_eq!(
            rig.phase(),
            Phase::Ended(EndCause::Server(EndReason::SignalLost))
        );
    }

    #[test]
    fn a_close_long_after_a_failed_swap_is_the_servers() {
        let mut rig = reconnecting();
        rig.at(s(21))
            .send(Input::StartAnswered(Ok(start_limited())));
        rig.at(s(22))
            .send(Input::MediaStarted(Err(MediaProblem::Failed)));
        assert_eq!(
            rig.at(s(33))
                .send(media_end(PipelineEnd::Publish(FailReason::Closed))),
            ["PollCurrent"]
        );
        assert_eq!(
            rig.send(on_air_answer(current_live_limited())),
            ["Changed", STOP]
        );
        assert_eq!(rig.phase(), Phase::Ended(EndCause::MediaClosed));
    }

    #[test]
    fn a_close_after_a_failed_swap_and_then_a_good_one_is_the_servers() {
        let mut rig = reconnecting();
        assert_eq!(
            rig.at(s(21))
                .send(Input::StartAnswered(Ok(start_limited()))),
            ["SwapMedia"]
        );
        assert_eq!(
            rig.at(s(22))
                .send(Input::MediaStarted(Err(MediaProblem::Failed))),
            NONE
        );
        assert_eq!(rig.at(s(25)).tick(), [CALL_START]);
        assert_eq!(
            rig.at(s(26))
                .send(Input::StartAnswered(Ok(start_limited()))),
            ["SwapMedia"]
        );
        assert_eq!(rig.at(s(27)).send(Input::MediaStarted(Ok(()))), NONE);
        assert_eq!(rig.at(s(28)).send(connected()), ["Changed"]);
        assert_eq!(rig.phase(), Phase::Live);
        // O publicador novo, saudável, fecha 8 s depois da troca que falhou: o fechamento é do
        // servidor, não daquela troca.
        assert_eq!(
            rig.at(s(30))
                .send(media_end(PipelineEnd::Publish(FailReason::Closed))),
            ["PollCurrent"]
        );
        assert_eq!(
            rig.send(on_air_answer(current_live_limited())),
            ["Changed", STOP]
        );
        assert_eq!(rig.phase(), Phase::Ended(EndCause::MediaClosed));
    }

    #[test]
    fn a_close_while_a_swap_is_in_flight_is_the_swaps() {
        let mut rig = reconnecting();
        assert_eq!(
            rig.at(s(21))
                .send(Input::StartAnswered(Ok(start_limited()))),
            ["SwapMedia"]
        );
        assert_eq!(
            rig.at(s(45))
                .send(media_end(PipelineEnd::Publish(FailReason::Engine))),
            ["PollCurrent"]
        );
        assert_eq!(
            rig.send(on_air_answer(current_live_limited())),
            ["Changed", "CallEnd", STOP]
        );
        assert_eq!(rig.phase(), Phase::Ended(EndCause::ConnectionLost));
        assert_eq!(
            rig.send(Input::MediaStarted(Err(MediaProblem::Failed))),
            NONE
        );
    }

    #[test]
    fn the_end_button_calls_live_end_and_does_not_wait_the_delete() {
        let host = Phase::Ended(EndCause::Server(EndReason::Host));
        // Antes de o `start` responder não há transmissão a encerrar nem mídia a parar.
        let mut rig = starting();
        assert_eq!(rig.send(Input::EndPressed), ["CancelStart", "Changed"]);
        assert_eq!(rig.phase(), host);

        for (label, mut rig) in on_air_with_media() {
            assert_eq!(
                rig.send(Input::EndPressed),
                ["CancelStart", "Changed", "CallEnd", STOP],
                "{label}"
            );
            assert_eq!(rig.phase(), host, "{label}");
            assert_eq!(rig.m.next_wake(), None, "{label}");
        }
    }

    #[test]
    fn unloading_the_game_calls_live_end_first_and_does_not_wait_the_delete() {
        let mut rig = starting();
        assert_eq!(rig.send(Input::GameUnloaded), ["CancelStart", "Changed"]);
        assert_eq!(rig.phase(), Phase::Unavailable);

        for (label, mut rig) in on_air_with_media() {
            assert_eq!(
                rig.send(Input::GameUnloaded),
                ["CancelStart", "Changed", "CallEnd", STOP],
                "{label}"
            );
            assert_eq!(rig.phase(), Phase::Unavailable, "{label}");
            let view = rig.m.view();
            assert_eq!(view.watch_url, None, "{label}");
            assert_eq!(view.viewers, 0, "{label}");
            // O jogo saiu: o portão não abre sem outro jogo.
            assert_eq!(rig.send(Input::StartPressed), NONE, "{label}");
        }
    }

    #[test]
    fn the_app_exiting_calls_live_end_and_waits_the_delete() {
        let mut rig = starting();
        assert_eq!(rig.send(Input::AppExiting), ["CancelStart", "Changed"]);
        assert_eq!(rig.phase(), Phase::Unavailable);

        for (label, mut rig) in on_air_with_media() {
            assert_eq!(
                rig.send(Input::AppExiting),
                ["CancelStart", "Changed", "CallEnd", STOP_WAITING],
                "{label}"
            );
            assert_eq!(rig.phase(), Phase::Unavailable, "{label}");
        }
    }

    #[test]
    fn the_app_exiting_off_air_does_nothing() {
        for (label, mut rig) in off_air() {
            let before = rig.m.view();
            assert_eq!(rig.send(Input::AppExiting), NONE, "{label}");
            assert_eq!(rig.m.view(), before, "{label}");
        }
    }

    #[test]
    fn facts_do_not_disturb_a_broadcast_on_air() {
        let mut rigs = on_air_with_media();
        rigs.push(("Starting sem mídia", starting()));
        for (label, mut rig) in rigs {
            let before = rig.m.view();
            let off = facts_with(|f| f.auto_checkin = false);
            assert_eq!(rig.send(Input::Facts(off)), NONE, "{label}");
            assert_eq!(
                rig.send(Input::Allowance(Ok(allowance_without_live()))),
                NONE,
                "{label}"
            );
            assert_eq!(rig.m.view(), before, "{label}");
        }

        // Os fatos que chegaram no ar valem quando a transmissão acaba.
        let mut rig = live(Kind::Limited);
        let off = facts_with(|f| f.auto_checkin = false);
        assert_eq!(rig.send(Input::Facts(off)), NONE);
        rig.at(s(30)).send(Input::EndPressed);
        assert_eq!(rig.send(Input::StartPressed), ["Changed"]);
        assert_eq!(rig.phase(), Phase::Blocked(Block::AutoCheckinOff));
    }

    #[test]
    fn an_allowance_asked_before_the_start_is_ignored_after_it() {
        let mut rig = ready();
        assert_eq!(rig.send(Input::Facts(facts())), ["FetchAllowance"]);
        assert_eq!(rig.send(Input::StartPressed), ["Changed", "EnsureSession"]);
        // A transmissão acaba antes de a resposta chegar: ela não reabre o cartão.
        assert_eq!(
            rig.at(s(1)).send(Input::GameUnloaded),
            ["CancelStart", "Changed"]
        );
        assert_eq!(rig.send(Input::Allowance(Ok(allowance_limited()))), NONE);
        assert_eq!(rig.phase(), Phase::Unavailable);
    }

    #[test]
    fn media_stats_change_nothing() {
        for (label, mut rig) in on_air_with_media() {
            let before = rig.m.view();
            let stats = PipelineEvent::Stats {
                publish: PublishStats::default(),
                feed: FeedStats::default(),
            };
            assert_eq!(rig.send(Input::Media(stats)), NONE, "{label}");
            assert_eq!(rig.m.view(), before, "{label}");
        }
    }

    #[test]
    fn server_times_become_local_deadlines() {
        let mut rig = live(Kind::Limited);
        assert_eq!(rig.at(s(16)).tick(), ["PollCurrent"]);
        let three_minutes = rig.now().utc + TimeDelta::minutes(3);
        let answer = CurrentLive {
            ends_at: Some(three_minutes),
            ..current_live_limited()
        };
        assert_eq!(rig.send(on_air_answer(answer)), ["Changed"]);
        assert_eq!(rig.m.view().ends_at, Some(three_minutes));
        assert_eq!(rig.m.next_wake(), Some(rig.mono(s(26))));

        // Um fim mais perto que a próxima consulta adianta a consulta para ele.
        assert_eq!(rig.at(s(26)).tick(), ["PollCurrent"]);
        let five_seconds = rig.now().utc + TimeDelta::seconds(5);
        let answer = CurrentLive {
            ends_at: Some(five_seconds),
            ..current_live_limited()
        };
        assert_eq!(rig.send(on_air_answer(answer)), ["Changed"]);
        assert_eq!(rig.m.view().ends_at, Some(five_seconds));
        assert_eq!(rig.m.next_wake(), Some(rig.mono(s(31))));
        assert_eq!(rig.at(s(31)).tick(), ["PollCurrent"]);

        // Uma hora do servidor que já passou nunca vira um prazo no passado.
        let past = rig.now().utc - TimeDelta::minutes(1);
        let answer = CurrentLive {
            ends_at: Some(past),
            ..current_live_limited()
        };
        rig.send(on_air_answer(answer));
        assert_eq!(rig.m.view().ends_at, Some(past));
        assert!(rig.m.next_wake().is_some_and(|w| w >= rig.now().mono));

        // A credencial já vencida na resposta: a renovação sai no piso, contado da resposta da
        // partida (2 s), nunca no passado.
        let mut rig = live(Kind::UnlimitedExpired);
        assert!(rig.m.next_wake().is_some_and(|w| w >= rig.now().mono));
        assert_eq!(rig.tick(), NONE);
        let floor = s(2) + RENEW_FLOOR;
        assert_eq!(rig.at(floor - ms(1)).tick(), ["PollCurrent"]);
        assert_eq!(rig.at(floor).tick(), [CALL_START]);

        let now = rig.now();
        assert_eq!(local_instant(now, now.utc - TimeDelta::hours(2)), now.mono);
        assert_eq!(
            local_instant(now, now.utc + TimeDelta::seconds(90)),
            now.mono + s(90)
        );
    }

    #[test]
    fn a_tick_after_ends_at_polls_current_instead_of_inventing_an_end() {
        let mut rig = live(Kind::Limited);
        assert_eq!(rig.at(s(6 + 600)).tick(), ["PollCurrent"]);
        assert_eq!(rig.phase(), Phase::Live);
        assert_eq!(
            rig.send(on_air_answer(current_ended(EndReason::TimeLimit))),
            ["Changed", STOP]
        );
        assert_eq!(
            rig.phase(),
            Phase::Ended(EndCause::Server(EndReason::TimeLimit))
        );
    }

    #[test]
    fn next_wake_is_the_earliest_armed_deadline() {
        assert_eq!(Rig::new().m.next_wake(), None);
        let mut rig = ready();
        assert_eq!(rig.m.next_wake(), None);
        rig.send(Input::StartPressed);
        assert_eq!(rig.m.next_wake(), Some(rig.mono(s(45))));
        let awaiting_rig = awaiting(Kind::Limited);
        assert_eq!(awaiting_rig.m.next_wake(), Some(awaiting_rig.mono(s(6))));
        let live_rig = live(Kind::Limited);
        assert_eq!(live_rig.m.next_wake(), Some(live_rig.mono(s(16))));
        let mut rig = reconnecting();
        assert_eq!(rig.m.next_wake(), Some(rig.mono(s(50))));
        rig.at(s(21))
            .send(Input::StartAnswered(Err(Refusal::Network)));
        assert_eq!(rig.m.next_wake(), Some(rig.mono(s(24))));
    }

    #[test]
    fn a_late_tick_handles_every_due_deadline_in_order() {
        let mut rig = live(Kind::Unlimited);
        assert_eq!(
            rig.at(s(RENEW_AT + 60)).tick(),
            ["PollCurrent", "EnsureSession", CALL_START]
        );

        // A janela vencida desiste antes da nova tentativa, que não sai.
        let mut rig = reconnecting();
        rig.at(s(21))
            .send(Input::StartAnswered(Err(Refusal::Network)));
        assert_eq!(rig.at(s(60)).tick(), ["PollCurrent"]);
        assert_eq!(rig.at(s(61)).tick(), NONE);

        // O prazo de começar vencido encerra antes da consulta.
        let mut rig = awaiting(Kind::Limited);
        assert_eq!(
            rig.at(s(60)).tick(),
            ["CancelStart", "Changed", "CallEnd", STOP]
        );
    }

    // ---- Em segundo plano no ar: o prazo que encerra ----

    const NOTIFY: &str = "Notify";
    const ENDS_ON_AIR: [&str; 5] = ["CancelStart", "Changed", "CallEnd", STOP, NOTIFY];

    /// Os avisos entre os efeitos, na ordem.
    fn notices(effects: &[Effect]) -> Vec<Notice> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Notify(notice) => Some(*notice),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn going_to_the_background_on_air_arms_the_limit_and_says_so() {
        let mut rig = live(Kind::Limited);
        let effects = rig.at(s(100)).send_raw(Input::Background(true));
        assert_eq!(names(&effects), [NOTIFY]);
        assert_eq!(notices(&effects), [Notice::StillLive]);
        let wake = rig.m.next_wake().expect("há um prazo armado");
        assert!(wake <= rig.mono(s(100) + BACKGROUND_LIMIT));
        assert_eq!(BACKGROUND_LIMIT, s(600));
    }

    #[test]
    fn the_limit_ends_the_broadcast() {
        let mut rig = live(Kind::Limited);
        rig.at(s(100)).send(Input::Background(true));
        // Um instante antes do prazo a transmissão segue no ar.
        let early = rig.at(s(100) + BACKGROUND_LIMIT - ms(1)).tick();
        assert!(!has(&early, "CallEnd") && !has(&early, NOTIFY), "{early:?}");
        assert_eq!(rig.phase(), Phase::Live);

        let effects = rig.at(s(100) + BACKGROUND_LIMIT).send_raw(Input::Tick);
        assert_eq!(names(&effects), ENDS_ON_AIR);
        assert_eq!(notices(&effects), [Notice::EndedInBackground]);
        assert_eq!(rig.phase(), Phase::Ended(EndCause::BackgroundTimeout));
        assert_eq!(rig.m.next_wake(), None);
    }

    #[test]
    fn coming_back_disarms_the_limit() {
        let mut rig = live(Kind::Limited);
        rig.at(s(100)).send(Input::Background(true));
        assert_eq!(rig.at(s(200)).send(Input::Background(false)), NONE);
        let effects = rig.at(s(100) + BACKGROUND_LIMIT).tick();
        assert!(
            !has(&effects, "CallEnd") && !has(&effects, NOTIFY),
            "{effects:?}"
        );
        assert_eq!(rig.phase(), Phase::Live);
    }

    #[test]
    fn every_phase_on_air_counts() {
        for (label, mut rig) in on_air_with_media() {
            let effects = rig.at(s(30)).send_raw(Input::Background(true));
            assert_eq!(names(&effects), [NOTIFY], "{label}");
            assert_eq!(notices(&effects), [Notice::StillLive], "{label}");
            // Nas fases que têm outros prazos mais cedo, o do plano de fundo vem primeiro.
            let effects = rig.at(s(30) + BACKGROUND_LIMIT).send_raw(Input::Tick);
            assert_eq!(names(&effects), ENDS_ON_AIR, "{label}");
            assert_eq!(notices(&effects), [Notice::EndedInBackground], "{label}");
            assert_eq!(
                rig.phase(),
                Phase::Ended(EndCause::BackgroundTimeout),
                "{label}"
            );
        }
    }

    #[test]
    fn off_air_the_background_is_silent() {
        for (label, mut rig) in off_air() {
            let before = rig.phase();
            assert_eq!(rig.send(Input::Background(true)), NONE, "{label}");
            assert_eq!(rig.phase(), before, "{label}");
            assert_eq!(rig.m.next_wake(), None, "{label}");
            assert_eq!(rig.send(Input::Background(false)), NONE, "{label}");
        }
    }

    #[test]
    fn another_end_in_the_background_adds_no_second_notice() {
        let mut server = polling(OnAir::Live);
        server.send(Input::Background(true));
        let effects = server.send_raw(on_air_answer(current_ended(EndReason::SignalLost)));
        assert!(notices(&effects).is_empty());
        assert_eq!(
            server.phase(),
            Phase::Ended(EndCause::Server(EndReason::SignalLost))
        );

        let mut pressed = live(Kind::Limited);
        pressed.at(s(100)).send(Input::Background(true));
        let effects = pressed.send_raw(Input::EndPressed);
        assert_eq!(names(&effects), ["CancelStart", "Changed", "CallEnd", STOP]);
        assert!(notices(&effects).is_empty());
        // O prazo foi com a transmissão: nada espera mais.
        assert_eq!(pressed.m.next_wake(), None);
    }

    #[test]
    fn a_repeated_background_true_neither_rearms_nor_repeats() {
        let mut rig = live(Kind::Limited);
        assert_eq!(rig.at(s(100)).send(Input::Background(true)), [NOTIFY]);
        assert_eq!(rig.at(s(300)).send(Input::Background(true)), NONE);
        // O prazo segue sendo o do primeiro `true`.
        let effects = rig.at(s(100) + BACKGROUND_LIMIT).send_raw(Input::Tick);
        assert_eq!(names(&effects), ENDS_ON_AIR);
    }

    #[test]
    fn a_new_broadcast_starts_without_the_old_limit() {
        let mut rig = live(Kind::Limited);
        rig.at(s(100)).send(Input::Background(true));
        rig.at(s(100) + BACKGROUND_LIMIT).send(Input::Tick);
        assert_eq!(rig.phase(), Phase::Ended(EndCause::BackgroundTimeout));
        // A janela volta, e a pessoa transmite de novo.
        let back = s(100) + BACKGROUND_LIMIT + s(1);
        assert_eq!(rig.at(back).send(Input::Background(false)), NONE);
        assert_eq!(rig.send(Input::StartPressed), ["FetchAllowance"]);
        let effects = rig.send(Input::Allowance(Ok(allowance_limited())));
        assert_eq!(effects, ["Changed", "EnsureSession"]);
        assert_eq!(rig.m.next_wake(), Some(rig.mono(back + START_DEADLINE)));
    }

    #[test]
    fn a_broadcast_that_begins_in_the_background_arms_the_limit() {
        let mut rig = ready();
        assert_eq!(rig.send(Input::Background(true)), NONE);
        let effects = rig.send_raw(Input::StartPressed);
        assert_eq!(names(&effects), ["Changed", "EnsureSession", NOTIFY]);
        assert_eq!(notices(&effects), [Notice::StillLive]);
        assert_eq!(rig.at(s(1)).send(Input::SessionReady(Ok(ID))), [CALL_START]);
        let answer = start_limited();
        assert_eq!(
            rig.at(s(2)).send(Input::StartAnswered(Ok(answer))),
            ["StartMedia"]
        );
        rig.at(s(3)).send(Input::MediaStarted(Ok(())));
        rig.at(s(4)).send(connected());
        let effects = rig.at(BACKGROUND_LIMIT).send_raw(Input::Tick);
        assert_eq!(names(&effects), ENDS_ON_AIR);
        assert_eq!(rig.phase(), Phase::Ended(EndCause::BackgroundTimeout));
    }

    #[test]
    fn an_end_by_the_background_limit_starts_again_with_one_press() {
        let mut rig = live(Kind::Limited);
        rig.at(s(100)).send(Input::Background(true));
        rig.at(s(100) + BACKGROUND_LIMIT).send(Input::Tick);
        assert_eq!(rig.phase(), Phase::Ended(EndCause::BackgroundTimeout));
        rig.send(Input::Background(false));
        assert_eq!(rig.send(Input::StartPressed), ["FetchAllowance"]);
        assert_eq!(
            rig.send(Input::Allowance(Ok(allowance_limited()))),
            ["Changed", "EnsureSession"]
        );
        assert_eq!(rig.phase(), Phase::Starting);
    }

    #[test]
    fn a_reconnection_keeps_the_limit_where_it_was() {
        let mut rig = live(Kind::Limited);
        rig.at(s(100)).send(Input::Background(true));
        rig.at(s(110)).send(disconnected());
        rig.at(s(115)).send(connected());
        assert_eq!(rig.phase(), Phase::Live);
        let effects = rig.at(s(100) + BACKGROUND_LIMIT).send_raw(Input::Tick);
        assert_eq!(names(&effects), ENDS_ON_AIR);
    }

    #[test]
    fn the_limit_waits_while_a_drop_decision_is_pending() {
        let mut rig = live(Kind::Limited);
        rig.at(s(100)).send(Input::Background(true));
        let dropped = rig
            .at(s(200))
            .send(media_end(PipelineEnd::Publish(FailReason::Closed)));
        assert_eq!(dropped, ["PollCurrent"]);
        // O prazo vence com a decisão no ar: o relógio não acorda e o tique nada faz.
        assert_eq!(rig.m.next_wake(), None);
        let late = rig.at(s(100) + BACKGROUND_LIMIT + s(1)).tick();
        assert_eq!(late, NONE);
        assert_eq!(rig.phase(), Phase::Live);
        // A decisão fecha a transmissão, e o aviso de fim no fundo não sai: o fim não foi o prazo.
        let effects = rig
            .at(s(100) + BACKGROUND_LIMIT + s(2))
            .send_raw(on_air_answer(current_live_limited()));
        assert_eq!(rig.phase(), Phase::Ended(EndCause::MediaClosed));
        assert!(notices(&effects).is_empty(), "{:?}", names(&effects));
        assert_eq!(rig.m.next_wake(), None);
        let after = rig.at(s(100) + BACKGROUND_LIMIT + s(3)).tick();
        assert_eq!(after, NONE);
    }

    // ---- Só o que a máquina espera ----

    /// Cada entrada de resultado que pode chegar fora de hora.
    fn results() -> Vec<(&'static str, Input)> {
        vec![
            ("SessionReady(Ok)", Input::SessionReady(Ok(ID))),
            (
                "SessionReady(NoCard)",
                Input::SessionReady(Err(SessionProblem::NoCard)),
            ),
            (
                "SessionReady(Failed)",
                Input::SessionReady(Err(SessionProblem::Failed)),
            ),
            (
                "StartAnswered(Ok)",
                Input::StartAnswered(Ok(start_limited())),
            ),
            (
                "StartAnswered(Err)",
                Input::StartAnswered(Err(Refusal::Capacity)),
            ),
            ("MediaStarted(Ok)", Input::MediaStarted(Ok(()))),
            (
                "MediaStarted(Encoder)",
                Input::MediaStarted(Err(MediaProblem::Encoder)),
            ),
            (
                "MediaStarted(Cancelled)",
                Input::MediaStarted(Err(MediaProblem::Cancelled)),
            ),
            ("Current(no ar)", on_air_answer(current_live_limited())),
            (
                "Current(encerrada)",
                on_air_answer(current_ended(EndReason::TimeLimit)),
            ),
            ("Current(nada)", Input::Current(Ok(None))),
            (
                "Current(AuthEnded)",
                Input::Current(Err(Refusal::AuthEnded)),
            ),
            ("Current(Network)", Input::Current(Err(Refusal::Network))),
            ("Media(Connected)", connected()),
            ("Media(Disconnected)", disconnected()),
            (
                "Media(Stats)",
                Input::Media(PipelineEvent::Stats {
                    publish: PublishStats::default(),
                    feed: FeedStats::default(),
                }),
            ),
            (
                "Media(NeverConnected)",
                media_end(PipelineEnd::NeverConnected),
            ),
            (
                "Media(Feed)",
                media_end(PipelineEnd::Feed(FeedEnd::EncoderExited(Some(1)))),
            ),
            (
                "Media(Publish)",
                media_end(PipelineEnd::Publish(FailReason::Closed)),
            ),
            ("Tick", Input::Tick),
            ("EndPressed", Input::EndPressed),
        ]
    }

    #[test]
    fn results_outside_a_broadcast_change_nothing() {
        for (phase, mut rig) in off_air() {
            for (input, value) in results() {
                let before = rig.m.view();
                let later = rig.elapsed + s(1);
                let effects = rig.at(later).send(value);
                assert_eq!(effects, NONE, "{phase}: {input}");
                assert_eq!(rig.m.view(), before, "{phase}: {input}");
            }
        }
    }

    #[test]
    fn a_late_start_answer_after_giving_up_is_dropped_without_live_end() {
        type Quit = fn(&mut Rig) -> Vec<String>;
        let quits: [(&str, Quit); 4] = [
            ("botão de encerrar", |rig| rig.send(Input::EndPressed)),
            ("jogo descarregado", |rig| rig.send(Input::GameUnloaded)),
            ("saída do app", |rig| rig.send(Input::AppExiting)),
            ("prazo de 45 s", |rig| rig.at(s(45)).tick()),
        ];
        for (label, quit) in quits {
            let mut rig = starting();
            assert_eq!(quit(&mut rig), ["CancelStart", "Changed"], "{label}");
            let late = rig.send(Input::StartAnswered(Ok(start_limited())));
            assert_eq!(late, NONE, "{label}");
            assert_eq!(rig.send(Input::MediaStarted(Ok(()))), NONE, "{label}");
        }

        // O mesmo com a partida da mídia a caminho: o cancelamento volta tarde e cai no vazio.
        let mut rig = media_requested(Kind::Limited);
        assert_eq!(
            rig.send(Input::EndPressed),
            ["CancelStart", "Changed", "CallEnd", STOP]
        );
        assert_eq!(
            rig.send(Input::MediaStarted(Err(MediaProblem::Cancelled))),
            NONE
        );
    }

    #[test]
    fn a_second_start_answer_while_starting_does_not_start_media_twice() {
        let mut rig = media_requested(Kind::Limited);
        assert_eq!(rig.send(Input::StartAnswered(Ok(start_limited()))), NONE);
        assert_eq!(rig.send(Input::StartAnswered(Err(Refusal::Capacity))), NONE);
        assert_eq!(rig.phase(), Phase::Starting);
    }

    // ---- Toda saída do ar para a mídia ----

    /// Como uma saída do ar terminou: a fase, os efeitos e se a entrada que a causou foi a
    /// saída do app.
    struct Ended {
        phase: Phase,
        effects: Vec<String>,
        app_exit: bool,
    }

    type Ending = fn() -> Ended;

    fn ending(
        label: &'static str,
        run: Ending,
        stop: &'static str,
    ) -> (&'static str, Ending, &'static str) {
        (label, run, stop)
    }

    fn last(rig: &mut Rig, input: Input) -> Ended {
        let app_exit = matches!(input, Input::AppExiting);
        let effects = rig.send(input);
        Ended {
            phase: rig.phase(),
            effects,
            app_exit,
        }
    }

    /// Toda saída do ar depois de a mídia ter sido pedida, com o `StopMedia` que ela emite. Uma
    /// saída nova entra aqui, e os dois testes abaixo passam a valer para ela.
    fn endings() -> Vec<(&'static str, Ending, &'static str)> {
        vec![
            ending(
                "a mídia não subiu: codificador",
                || {
                    let mut rig = media_requested(Kind::Limited);
                    last(&mut rig, Input::MediaStarted(Err(MediaProblem::Encoder)))
                },
                STOP,
            ),
            ending(
                "a mídia não subiu: placa de vídeo",
                || {
                    let mut rig = media_requested(Kind::Limited);
                    last(&mut rig, Input::MediaStarted(Err(MediaProblem::Gpu)))
                },
                STOP,
            ),
            ending(
                "a mídia não subiu: recusa",
                || {
                    let mut rig = media_requested(Kind::Limited);
                    last(&mut rig, Input::MediaStarted(Err(MediaProblem::Refused)))
                },
                STOP,
            ),
            ending(
                "a mídia não subiu: cancelada",
                || {
                    let mut rig = media_requested(Kind::Limited);
                    last(&mut rig, Input::MediaStarted(Err(MediaProblem::Cancelled)))
                },
                STOP,
            ),
            ending(
                "prazo de 45 s em Starting",
                || {
                    let mut rig = media_requested(Kind::Limited);
                    rig.at(s(45));
                    last(&mut rig, Input::Tick)
                },
                STOP,
            ),
            ending(
                "prazo de 45 s em AwaitingVideo",
                || {
                    let mut rig = awaiting(Kind::Limited);
                    rig.at(s(45));
                    last(&mut rig, Input::Tick)
                },
                STOP,
            ),
            ending(
                "current encerrada",
                || {
                    let mut rig = polling(OnAir::Live);
                    last(&mut rig, on_air_answer(current_ended(EndReason::Admin)))
                },
                STOP,
            ),
            ending(
                "current sem transmissão",
                || {
                    let mut rig = polling(OnAir::Live);
                    last(&mut rig, Input::Current(Ok(None)))
                },
                STOP,
            ),
            ending(
                "current sem autorização",
                || {
                    let mut rig = polling(OnAir::Live);
                    last(&mut rig, Input::Current(Err(Refusal::AuthEnded)))
                },
                STOP,
            ),
            ending(
                "reconexão sem autorização",
                || {
                    let mut rig = reconnecting();
                    last(&mut rig, Input::StartAnswered(Err(Refusal::AuthEnded)))
                },
                STOP,
            ),
            ending(
                "reconexão desiste, encerrada pelo servidor",
                || {
                    let mut rig = reconnecting();
                    rig.at(s(50)).tick();
                    last(
                        &mut rig,
                        on_air_answer(current_ended(EndReason::SignalLost)),
                    )
                },
                STOP,
            ),
            ending(
                "reconexão desiste, ainda aberta",
                || {
                    let mut rig = reconnecting();
                    rig.at(s(50)).tick();
                    last(&mut rig, on_air_answer(current_live_limited()))
                },
                STOP,
            ),
            ending(
                "o codificador saiu",
                || {
                    let mut rig = live(Kind::Limited);
                    last(
                        &mut rig,
                        media_end(PipelineEnd::Feed(FeedEnd::EncoderExited(Some(1)))),
                    )
                },
                STOP,
            ),
            ending(
                "o codificador travou",
                || {
                    let mut rig = awaiting(Kind::Limited);
                    last(
                        &mut rig,
                        media_end(PipelineEnd::Feed(FeedEnd::EncoderStalled)),
                    )
                },
                STOP,
            ),
            ending(
                "a escrita falhou",
                || {
                    let mut rig = reconnecting();
                    last(&mut rig, media_end(PipelineEnd::Feed(FeedEnd::Io)))
                },
                STOP,
            ),
            ending(
                "quadro de placa de vídeo",
                || {
                    let mut rig = with_media(Kind::Limited);
                    last(&mut rig, media_end(PipelineEnd::Feed(FeedEnd::GpuFrame)))
                },
                STOP,
            ),
            ending(
                "nunca conectou",
                || {
                    let mut rig = with_media(Kind::Limited);
                    last(&mut rig, media_end(PipelineEnd::NeverConnected))
                },
                STOP,
            ),
            ending(
                "o publicador novo nunca conectou",
                || {
                    let mut rig = reconnecting();
                    rig.at(s(21))
                        .send(Input::StartAnswered(Ok(start_limited())));
                    rig.at(s(22)).send(Input::MediaStarted(Ok(())));
                    rig.at(s(37)).send(media_end(PipelineEnd::NeverConnected));
                    last(&mut rig, on_air_answer(current_live_limited()))
                },
                STOP,
            ),
            ending(
                "a sessão de mídia fechou, ainda aberta",
                || {
                    let mut rig = live(Kind::Limited);
                    rig.send(media_end(PipelineEnd::Publish(FailReason::Closed)));
                    last(&mut rig, on_air_answer(current_live_limited()))
                },
                STOP,
            ),
            ending(
                "a sessão de mídia fechou, encerrada pelo servidor",
                || {
                    let mut rig = live(Kind::Limited);
                    rig.send(media_end(PipelineEnd::Publish(FailReason::Engine)));
                    last(
                        &mut rig,
                        on_air_answer(current_ended(EndReason::BudgetLimit)),
                    )
                },
                STOP,
            ),
            ending(
                "a troca falhou e a sessão fechou",
                || {
                    let mut rig = reconnecting();
                    rig.at(s(21))
                        .send(Input::StartAnswered(Ok(start_limited())));
                    rig.at(s(22))
                        .send(Input::MediaStarted(Err(MediaProblem::Failed)));
                    rig.at(s(23))
                        .send(media_end(PipelineEnd::Publish(FailReason::Closed)));
                    last(&mut rig, Input::Current(Err(Refusal::Network)))
                },
                STOP,
            ),
            ending(
                "a troca da renovação falhou e a sessão fechou",
                || {
                    let mut rig = renewing();
                    rig.at(s(RENEW_AT + 1));
                    let answer = fresh_answer(&rig);
                    rig.send(Input::StartAnswered(Ok(answer)));
                    rig.at(s(RENEW_AT + 2))
                        .send(Input::MediaStarted(Err(MediaProblem::Failed)));
                    rig.at(s(RENEW_AT + 3))
                        .send(media_end(PipelineEnd::Publish(FailReason::Closed)));
                    last(&mut rig, Input::Current(Err(Refusal::Network)))
                },
                STOP,
            ),
            ending(
                "botão de encerrar",
                || {
                    let mut rig = live(Kind::Limited);
                    last(&mut rig, Input::EndPressed)
                },
                STOP,
            ),
            ending(
                "jogo descarregado",
                || {
                    let mut rig = media_requested(Kind::Limited);
                    last(&mut rig, Input::GameUnloaded)
                },
                STOP,
            ),
            ending(
                "saída do app",
                || {
                    let mut rig = reconnecting();
                    last(&mut rig, Input::AppExiting)
                },
                STOP_WAITING,
            ),
        ]
    }

    /// Os `StopMedia` de uma lista de efeitos.
    fn stops(effects: &[String]) -> Vec<&String> {
        effects
            .iter()
            .filter(|e| e.starts_with("StopMedia"))
            .collect()
    }

    #[test]
    fn every_end_after_media_was_requested_stops_the_media() {
        for (label, run, stop) in endings() {
            let ended = run();
            assert!(
                matches!(ended.phase, Phase::Ended(_) | Phase::Unavailable),
                "{label}: {:?}",
                ended.phase
            );
            assert_eq!(
                stops(&ended.effects),
                [stop],
                "{label}: {:?}",
                ended.effects
            );
        }
    }

    /// O condutor espera os efeitos de fim no próprio laço: uma saída que esperasse o DELETE
    /// seguraria qualquer comando seguinte até o servidor de mídia responder. Só a saída do app
    /// espera, porque ali o processo vai morrer.
    #[test]
    fn only_the_app_exit_waits_the_delete() {
        let mut exits = 0;
        for (label, run, _) in endings() {
            let ended = run();
            let expected = if ended.app_exit { STOP_WAITING } else { STOP };
            assert_eq!(
                stops(&ended.effects),
                [expected],
                "{label}: {:?}",
                ended.effects
            );
            exits += usize::from(ended.app_exit);
        }
        assert_eq!(exits, 1, "a tabela precisa ter a saída do app");
    }
}
