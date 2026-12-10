//! A transmissão inteira de um jogo: o alimentador (imagem e som do jogo até o FFmpeg), o
//! publicador (o RTP do FFmpeg até o servidor de mídia) e a troca WHIP que os apresenta.
//!
//! A ordem da partida foi medida e não muda: o FFmpeg sobe e abre as entradas antes do POST do
//! WHIP, porque o servidor encerra uma sessão sem mídia pouco depois de conectar. Daí em diante
//! uma thread própria é dona do alimentador, do publicador e das portas locais de RTP: lê os
//! eventos dos dois e os repassa como eventos da transmissão.
//!
//! Com a transmissão no ar, o publicador pode ser trocado por outro (outro servidor, outra
//! credencial) sem reiniciar o FFmpeg nem trocar as portas: `Pipeline::swap_publisher`.
//!
//! A `Pipeline` tem os próprios prazos: a resolução do nome, o POST do WHIP e a primeira conexão
//! acabam sozinhos, uma partida em andamento pode ser cancelada (`Cancel`) e o recurso do
//! servidor é apagado em qualquer saída, inclusive quando a `Pipeline` é solta sem `stop`.
//!
//! A URL do WHIP e a credencial chegam prontas de quem chama e nunca vão para log, erro nem
//! evento; por isso os tipos que as guardam não derivam `Debug`. Tudo o que bloqueia (subir o
//! FFmpeg, parar o alimentador ou o publicador, esperar a thread) roda numa tarefa bloqueante do
//! runtime do app ou na própria thread da transmissão, nunca numa thread assíncrona.

use std::io::ErrorKind;
use std::net::{IpAddr, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use audio_desktop::tap::{set_live_audio_hook, StreamAudioHook};
use live_feed::{
    AudioInput, FeedEnd, FeedError, FeedEvent, FeedParams, FeedStats, Feeder, FeederConfig,
};
use live_publish::{
    FailReason, PendingPublisher, PublishError, PublishStats, Publisher, PublisherConfig,
    PublisherEvent, RtpIntake,
};
use log::{info, warn};

use super::whip::{WhipAnswer, WhipClient, WhipError};

/// De quanto em quanto tempo a thread da transmissão olha os eventos dos dois lados.
const OWNER_TICK: Duration = Duration::from_millis(50);
/// Intervalo dos `Stats` do alimentador. O `Stats` da transmissão sai no ritmo do publicador e
/// leva o último número do alimentador; medido a cada segundo, esse número nunca está velho.
const FEED_STATS_INTERVAL: Duration = Duration::from_secs(1);
/// Quanto a resolução do nome do servidor pode levar. O resolvedor do sistema não tem prazo
/// próprio e roda numa tarefa bloqueante que não se interrompe; passado o prazo, a espera por
/// ele é abandonada e a resolução falha com `NoAddress` (a chamada bloqueante segue até voltar
/// sozinha).
const RESOLVE_DEADLINE: Duration = Duration::from_secs(5);
/// Quanto `swap_publisher` espera a thread da transmissão aceitar e concluir a troca. Ela só
/// precisa de uma volta do relógio, de iniciar o publicador novo e de parar o antigo (que
/// volta em poucos segundos mesmo sem rede); passado o prazo, uma troca ainda não aceita é
/// desistida.
const SWAP_HANDOVER_DEADLINE: Duration = Duration::from_secs(15);

/// O pedido de cancelamento de uma partida. Clones compartilham o mesmo pedido: quem inicia a
/// transmissão guarda um e quem a cancela usa outro.
#[derive(Clone, Default)]
pub struct Cancel {
    shared: Arc<CancelShared>,
}

#[derive(Default)]
struct CancelShared {
    flag: AtomicBool,
    wake: tokio::sync::Notify,
}

impl Cancel {
    /// Pede o cancelamento. Vale para sempre e acorda quem espera em `cancelled`.
    pub fn cancel(&self) {
        self.shared.flag.store(true, Ordering::SeqCst);
        self.shared.wake.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.shared.flag.load(Ordering::SeqCst)
    }

    /// Volta quando o cancelamento foi pedido, antes ou depois de a espera começar.
    pub async fn cancelled(&self) {
        loop {
            // O registro vem antes da leitura da bandeira: um `cancel` entre as duas acorda
            // esta espera em vez de se perder.
            let woken = self.shared.wake.notified();
            tokio::pin!(woken);
            woken.as_mut().enable();
            if self.is_cancelled() {
                return;
            }
            woken.await;
        }
    }
}

/// Como iniciar uma transmissão. Guarda a URL do WHIP e a credencial: não deriva `Debug`.
pub struct PipelineConfig {
    /// O executável do FFmpeg.
    pub ffmpeg: PathBuf,
    /// O recurso WHIP do servidor de mídia (o alvo do POST da oferta).
    pub whip_url: String,
    /// A credencial de publicação, enviada só no cabeçalho `Authorization`.
    pub bearer: Option<String>,
    /// Tamanho, ritmo e taxas da transmissão.
    pub params: FeedParams,
    /// Quanto esperar o primeiro `Connected` depois que a oferta foi aceita. Sem ele nesse
    /// tempo, a transmissão acaba com `PipelineEnd::NeverConnected`.
    pub first_connection: Duration,
}

/// Por que a transmissão acabou sem ninguém pedir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipelineEnd {
    /// Nenhum `Connected` no prazo da primeira conexão: a rede pode estar bloqueada mesmo com a
    /// troca WHIP aceita.
    NeverConnected,
    /// O alimentador acabou (o FFmpeg saiu ou travou, ou o jogo passou a desenhar pela placa).
    Feed(FeedEnd),
    /// A publicação acabou (o servidor encerrou a sessão ou a biblioteca WebRTC falhou).
    Publish(FailReason),
}

/// O que a transmissão conta a quem a dirige.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipelineEvent {
    /// A mídia está chegando ao servidor (a primeira vez, ou a volta de um `Disconnected`).
    Connected,
    /// O caminho até o servidor parou de responder; a publicação continua tentando.
    Disconnected,
    /// A cada medida do publicador, com o último diagnóstico do alimentador. Não é sinal de
    /// progresso: antes do `Connected` o publicador também mede, com nada enviado.
    Stats {
        publish: PublishStats,
        feed: FeedStats,
    },
    /// A transmissão acabou. É o último evento.
    Ended(PipelineEnd),
}

/// Falhas ao iniciar a transmissão ou ao trocar o publicador (`swap_publisher`). Nenhuma leva a
/// URL, a credencial ou o SDP.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)] // sem `Copy`: `PublishError` não é
pub enum PipelineError {
    #[error("endereço do servidor de mídia inválido")]
    BadUrl,
    #[error("o endereço do servidor de mídia não resolveu")]
    NoAddress,
    #[error(transparent)]
    Feed(#[from] FeedError),
    #[error("{0}")]
    Publish(PublishError),
    #[error(transparent)]
    Whip(#[from] WhipError),
    #[error("a partida foi cancelada")]
    Cancelled,
    /// A transmissão já tinha acabado quando a troca de publicador chegou a ela.
    #[error("a transmissão já acabou")]
    Ended,
}

/// Alimentador + publicador + troca WHIP. Não conhece o Alvanista: recebe a URL e a credencial
/// prontas.
///
/// Uma espera é de quem chama: a que vem depois de um `Disconnected`. Um novo `Connected` pode
/// vir; se não vier, quem chama para a transmissão, e uma nova tentativa é outra `Pipeline` ou
/// uma troca de publicador (`swap_publisher`).
///
/// Não deriva `Debug`: guarda o recurso WHIP e a credencial. Soltar sem `stop` encerra tudo do
/// mesmo jeito, apaga o recurso numa tarefa do runtime e espera o publicador e o alimentador
/// pararem: em código assíncrono, chame `stop` ou `stop_detached`.
pub struct Pipeline {
    events: Receiver<PipelineEvent>,
    hook: HookTicket,
    /// Os comandos para a thread da transmissão. Soltar este lado pede a ela que pare.
    wake: Option<Sender<Command>>,
    thread: Option<JoinHandle<()>>,
    /// O alvo do DELETE, se o servidor deu um recurso da mesma origem. Dividido com a thread
    /// da transmissão: é ela quem o troca ao aceitar uma troca de publicador.
    whip: WhipSlot,
    /// A marca de troca em andamento, dividida com a thread da transmissão: `swap_publisher` a
    /// liga e desliga (ver `SwapInFlight`), a thread só a lê.
    swapping: Arc<AtomicBool>,
}

/// A sessão WHIP guardada da transmissão, com a thread dona como outra escritora.
type WhipSlot = Arc<Mutex<Option<WhipSession>>>;

impl Pipeline {
    /// Sobe o FFmpeg, liga o som do jogo, faz a troca WHIP e começa a publicar. Numa falha,
    /// desfaz o que já tinha ligado: o gancho de som sai, o alimentador para (o que mata o FFmpeg
    /// e solta a torneira) e, se o servidor já tinha aceitado a oferta, o recurso é apagado.
    /// Nenhuma saída espera o DELETE do recurso; ele segue sozinho numa tarefa do runtime.
    ///
    /// Voltar `Ok` quer dizer que o servidor aceitou a oferta, não que a mídia chega lá: a
    /// espera depois de um `Disconnected` é de quem chama (ver o tipo). O primeiro `Connected`
    /// tem o prazo `first_connection`, contado do fim da partida, e a `Pipeline` o impõe
    /// sozinha.
    ///
    /// `cancel` interrompe a partida em qualquer passo: a resolução do nome e o POST são
    /// largados na hora, e a subida do FFmpeg (que roda numa tarefa bloqueante e não se
    /// interrompe) deixa de ser esperada na hora e se desmonta sozinha quando acabar. Um
    /// cancelamento volta `Cancelled`.
    ///
    /// O futuro de `start` não deve ser largado: quem quer desistir cancela pelo `Cancel`.
    /// Largado durante a subida, o par (entrada RTP, alimentador) é solto numa thread do
    /// runtime, as portas antes do FFmpeg.
    pub async fn start(config: PipelineConfig, cancel: Cancel) -> Result<Pipeline, PipelineError> {
        let PipelineConfig {
            ffmpeg,
            whip_url,
            bearer,
            params,
            first_connection,
        } = config;
        if cancel.is_cancelled() {
            return Err(PipelineError::Cancelled);
        }
        // 1. O endereço do servidor, para o publicador escolher a interface de rede.
        let ip = tokio::select! {
            () = cancel.cancelled() => return Err(PipelineError::Cancelled),
            ip = resolve_server_ip(&whip_url) => ip?,
        };
        if cancel.is_cancelled() {
            return Err(PipelineError::Cancelled);
        }
        // 2 e 3. As portas locais de RTP e o FFmpeg, que tem até 10 s para abrir as entradas.
        let (intake, feeder) = bring_up(ffmpeg, params, &cancel).await?;
        // 4. O som do jogo passa a entrar no alimentador.
        let hook = HookTicket::install(feeder.audio_input());
        if cancel.is_cancelled() {
            undo(hook, feeder, intake).await;
            return Err(PipelineError::Cancelled);
        }
        // 5. A oferta, o POST do WHIP e a resposta.
        let pending = match PendingPublisher::new(PublisherConfig::new(ip)) {
            Ok(pending) => pending,
            Err(e) => {
                undo(hook, feeder, intake).await;
                return Err(PipelineError::Publish(e));
            }
        };
        let offer = pending.offer_sdp().to_owned();
        let http = match WhipClient::new() {
            Ok(http) => http,
            Err(e) => {
                undo(hook, feeder, intake).await;
                return Err(PipelineError::Whip(e));
            }
        };
        let posted = tokio::select! {
            () = cancel.cancelled() => None,
            posted = http.post_offer(&whip_url, bearer.as_deref(), &offer) => Some(posted),
        };
        let WhipAnswer { sdp, resource } = match posted {
            Some(Ok(answer)) => answer,
            Some(Err(e)) => {
                undo(hook, feeder, intake).await;
                return Err(PipelineError::Whip(e));
            }
            // O servidor pode ter criado o recurso antes de o POST ser largado; sem a resposta
            // não há como saber onde ele está.
            None => {
                undo(hook, feeder, intake).await;
                return Err(PipelineError::Cancelled);
            }
        };
        // Daqui em diante qualquer saída apaga o recurso sem esperar o DELETE: soltar a sessão
        // o solta numa tarefa do runtime.
        let whip = resource.map(|resource| WhipSession::new(http, resource, bearer));
        if cancel.is_cancelled() {
            undo(hook, feeder, intake).await;
            drop(whip);
            return Err(PipelineError::Cancelled);
        }
        let hook_id = hook.id();
        let launched =
            blocking(move || launch(pending, &sdp, intake, feeder, hook_id, first_connection))
                .await
                .unwrap_or(Err(PipelineError::Publish(PublishError::Socket(
                    ErrorKind::Other,
                ))));
        match launched {
            Ok(running) => {
                info!(target: "live", "transmissão iniciada");
                let pipeline = Pipeline {
                    events: running.events,
                    hook,
                    wake: Some(running.wake),
                    thread: Some(running.thread),
                    whip: Arc::new(Mutex::new(whip)),
                    swapping: running.swapping,
                };
                if cancel.is_cancelled() {
                    pipeline.stop_detached().await;
                    return Err(PipelineError::Cancelled);
                }
                Ok(pipeline)
            }
            Err(e) => {
                // `launch` já parou o alimentador; o gancho sai e a sessão solta o DELETE.
                drop(hook);
                drop(whip);
                Err(e)
            }
        }
    }

    /// Próximo evento, sem esperar.
    pub fn try_event(&self) -> Option<PipelineEvent> {
        self.events.try_recv().ok()
    }

    /// Encerra a transmissão, nesta ordem: tira o gancho de som, para o publicador, para o
    /// alimentador (o que mata o FFmpeg e solta a torneira), espera a thread e apaga o recurso
    /// WHIP (melhor esforço: o servidor pode já ter soltado a sessão).
    pub async fn stop(mut self) {
        self.stop_local().await;
        let session = lock(&self.whip).take();
        if let Some(session) = session {
            session.delete().await;
        }
    }

    /// Troca o publicador por um novo (outro servidor, outra credencial) sem tocar no
    /// alimentador nem no FFmpeg: a mídia passa para a sessão nova sem que o codificador saiba.
    ///
    /// Nesta ordem: resolve o endereço do servidor novo, monta o publicador pendente, liga a
    /// marca de troca em andamento, faz o POST da oferta com a credencial nova e entrega à
    /// thread da transmissão o pendente e a resposta. A thread inicia o publicador novo (a mídia
    /// passa a ir para ele), aposenta o antigo (os eventos dele deixam de contar a partir daí) e
    /// o para; a sessão WHIP antiga é solta, e o `Drop` dela apaga o recurso antigo, a não ser
    /// que ele seja o mesmo do novo (ver `hand_over`). A marca desliga em qualquer saída deste
    /// método.
    ///
    /// Uma falha antes do POST deixa o publicador antigo como estava e devolve o erro. Uma troca
    /// que falha depois do POST aceito apaga o recurso novo e devolve o erro; o publicador
    /// antigo segue em uso se o servidor não o fechou. Num servidor que fecha a sessão anterior
    /// quando a oferta nova chega (o servidor de teste local faz isso), ele já foi fechado, e
    /// essa troca termina a transmissão com `Publish(Closed)`: com a marca ligada, a thread
    /// guarda o fechamento do publicador em uso em vez de terminar na hora, e ele só vira o fim
    /// se a troca acabar sem ser aceita (ver `Generations`). O futuro largado não devolve nada:
    /// largado antes de a thread aceitar a troca, o recurso novo é apagado; largado depois, a
    /// troca vale até o fim, e a sessão guardada já é a nova.
    ///
    /// Largar este futuro em qualquer espera continua sendo uma desistência legítima, com uma
    /// ressalva: largado durante o POST, o recurso que o servidor já tenha criado não é apagado,
    /// porque sem a resposta não há como saber onde ele está.
    ///
    /// O futuro é levado até o fim ou largado. Guardado sem ser consultado do POST em diante,
    /// ele deixa a marca de troca em andamento ligada, e um fechamento guardado do publicador em
    /// uso espera enquanto o futuro estiver parado.
    ///
    /// Os contadores do publicador (pacotes, descartes) recomeçam do zero; os do alimentador
    /// seguem.
    pub async fn swap_publisher(
        &mut self,
        whip_url: &str,
        bearer: Option<&str>,
    ) -> Result<(), PipelineError> {
        let ip = resolve_server_ip(whip_url).await?;
        let pending =
            PendingPublisher::new(PublisherConfig::new(ip)).map_err(PipelineError::Publish)?;
        let offer = pending.offer_sdp().to_owned();
        let http = WhipClient::new()?;
        // Do POST em diante a thread sabe que há uma troca: o servidor pode fechar o publicador
        // em uso assim que a oferta nova chegar, antes de o comando da troca chegar à thread.
        // Declarado antes de `abandon`, este guarda é solto depois dele: com o futuro largado,
        // a desistência já vale quando a marca desliga.
        let _in_flight = SwapInFlight::raise(&self.swapping);
        let WhipAnswer { sdp, resource } = http.post_offer(whip_url, bearer, &offer).await?;
        // Daqui em diante qualquer saída apaga o recurso novo: o `Drop` da sessão cobre as que
        // largam o futuro ou voltam com erro.
        let session =
            resource.map(|resource| WhipSession::new(http, resource, bearer.map(str::to_owned)));

        let state = Arc::new(AtomicU8::new(SWAP_PENDING));
        let abandon = AbandonSwap(Arc::clone(&state));
        let (reply, mut answered) = tokio::sync::oneshot::channel();
        let command = Command::Swap(Box::new(SwapCommand {
            pending,
            answer: sdp,
            session,
            slot: Arc::clone(&self.whip),
            state: Arc::clone(&state),
            reply,
        }));
        // Sem thread (a transmissão acabou), o comando volta no erro e é solto aqui: o
        // publicador pendente fecha e a sessão nova apaga o recurso.
        let sent = self.wake.as_ref().map(|wake| wake.send(command));
        if !matches!(sent, Some(Ok(()))) {
            return Err(PipelineError::Ended);
        }
        let outcome = match tokio::time::timeout(SWAP_HANDOVER_DEADLINE, &mut answered).await {
            Ok(answer) => answer,
            Err(_) => {
                // A thread não aceitou a tempo: desiste, a não ser que ela tenha aceitado
                // agora mesmo, caso em que a resposta já vem.
                if abandon_swap(&state) {
                    return Err(PipelineError::Publish(PublishError::Socket(
                        ErrorKind::TimedOut,
                    )));
                }
                answered.await
            }
        };
        drop(abandon);
        // Sem resposta: a thread acabou sem responder, e a troca não chegou a valer.
        outcome.unwrap_or(Err(PipelineError::Ended))
    }

    /// A mesma parada local de `stop` (o gancho, o publicador, o alimentador e a thread), mas
    /// sem esperar o DELETE: ele segue sozinho numa tarefa do runtime. Para quem não pode
    /// esperar o servidor, como o descarregar do jogo.
    pub async fn stop_detached(mut self) {
        self.stop_local().await;
        // Soltar a sessão solta o DELETE.
        drop(lock(&self.whip).take());
    }

    async fn stop_local(&mut self) {
        release_hook(self.hook.id());
        // A thread para o publicador e depois o alimentador, e termina.
        drop(self.wake.take());
        if let Some(thread) = self.thread.take() {
            let _ = blocking(move || thread.join()).await;
        }
    }
}

impl Drop for Pipeline {
    /// O caminho de quem soltou sem `stop`: a mesma parada, esperando aqui, e o DELETE do
    /// recurso sai sozinho quando o campo `whip` é solto, depois deste método.
    fn drop(&mut self) {
        release_hook(self.hook.id());
        drop(self.wake.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// IP do servidor a partir da URL, preferindo IPv4.
pub(crate) async fn resolve_server_ip(url: &str) -> Result<IpAddr, PipelineError> {
    resolve_server_ip_with(url, system_resolver).await
}

/// O resolvedor do sistema: todos os endereços de `name`.
fn system_resolver(name: String, port: u16) -> std::io::Result<Vec<IpAddr>> {
    (name.as_str(), port)
        .to_socket_addrs()
        .map(|addrs| addrs.map(|addr| addr.ip()).collect())
}

/// `resolve_server_ip` com o resolvedor de nomes por parâmetro, para o teste do prazo. Um nome
/// que não resolve em `RESOLVE_DEADLINE` é `NoAddress`.
async fn resolve_server_ip_with(
    url: &str,
    resolver: impl FnOnce(String, u16) -> std::io::Result<Vec<IpAddr>> + Send + 'static,
) -> Result<IpAddr, PipelineError> {
    let parsed = url::Url::parse(url).map_err(|_| PipelineError::BadUrl)?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(PipelineError::BadUrl);
    }
    let name = match parsed.host() {
        Some(url::Host::Ipv4(ip)) => return Ok(IpAddr::V4(ip)),
        Some(url::Host::Ipv6(ip)) => return Ok(IpAddr::V6(ip)),
        Some(url::Host::Domain(name)) => name.to_owned(),
        None => return Err(PipelineError::BadUrl),
    };
    let port = parsed.port_or_known_default().unwrap_or(80);
    // O resolvedor do sistema bloqueia: roda numa tarefa bloqueante, e a espera por ela tem prazo.
    let found =
        tokio::time::timeout(RESOLVE_DEADLINE, blocking(move || resolver(name, port))).await;
    let Ok(Some(Ok(ips))) = found else {
        return Err(PipelineError::NoAddress);
    };
    ips.iter()
        .copied()
        .find(IpAddr::is_ipv4)
        .or_else(|| ips.first().copied())
        .ok_or(PipelineError::NoAddress)
}

/// Roda `work` numa tarefa bloqueante do runtime do app. `None` se a tarefa não chegou ao fim
/// (um pânico, ou o runtime encerrando).
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    tauri::async_runtime::spawn_blocking(work).await.ok()
}

/// Abre as portas locais de RTP e sobe o FFmpeg numa tarefa bloqueante. Se `cancel` vem antes de
/// ela acabar, volta `Cancelled` na hora e a tarefa, que ninguém espera mais, é desmontada por
/// outra tarefa bloqueante: o alimentador para (o que mata o FFmpeg e solta a torneira) e as
/// portas fecham, nunca numa thread do runtime assíncrono.
async fn bring_up(
    ffmpeg: PathBuf,
    params: FeedParams,
    cancel: &Cancel,
) -> Result<(RtpIntake, Feeder), PipelineError> {
    let (done, mut result) = tokio::sync::oneshot::channel();
    tauri::async_runtime::spawn_blocking(move || {
        // Sem ninguém recebendo (a partida foi largada), o valor devolvido por `send` é solto
        // aqui mesmo, nesta thread bloqueante.
        let _ = done.send(spin_up(ffmpeg, params));
    });
    tokio::select! {
        () = cancel.cancelled() => {
            tauri::async_runtime::spawn_blocking(move || {
                if let Ok(Ok((intake, feeder))) = result.blocking_recv() {
                    feeder.stop();
                    drop(intake);
                }
            });
            Err(PipelineError::Cancelled)
        }
        brought = &mut result => brought.unwrap_or(Err(PipelineError::Feed(FeedError::Spawn(
            ErrorKind::Other,
        )))),
    }
}

/// O trabalho bloqueante de `bring_up`. Se o alimentador não sobe, as portas fecham aqui mesmo.
fn spin_up(ffmpeg: PathBuf, params: FeedParams) -> Result<(RtpIntake, Feeder), PipelineError> {
    let intake = RtpIntake::bind().map_err(PipelineError::Publish)?;
    let mut feed = FeederConfig::new(ffmpeg, intake.video_port(), intake.audio_port());
    feed.params = params;
    feed.stats_interval = FEED_STATS_INTERVAL;
    let feeder = Feeder::start(feed, super::tap())?;
    // O publicador carimba os pacotes pelo tempo de mídia, contado do tempo zero do
    // alimentador.
    intake.set_media_origin(feeder.time_zero());
    Ok((intake, feeder))
}

/// Desfaz uma partida que já tinha o alimentador e o gancho de som: o gancho sai primeiro, e o
/// alimentador para e as portas fecham numa tarefa bloqueante.
async fn undo(hook: HookTicket, feeder: Feeder, intake: RtpIntake) {
    drop(hook);
    let _ = blocking(move || {
        feeder.stop();
        drop(intake);
    })
    .await;
}

/// A thread da transmissão no ar.
struct Running {
    events: Receiver<PipelineEvent>,
    wake: Sender<Command>,
    thread: JoinHandle<()>,
    /// A marca de troca em andamento, cujo outro lado é da thread.
    swapping: Arc<AtomicBool>,
}

/// O que a `Pipeline` pede à thread da transmissão. Soltar o lado que envia é o pedido de parar.
enum Command {
    /// Passar a mídia para um publicador novo.
    Swap(Box<SwapCommand>),
}

/// A troca ainda não foi aceita nem desistida.
const SWAP_PENDING: u8 = 0;
/// A thread aceitou a troca: vale até o fim, mesmo que quem pediu largue a espera.
const SWAP_COMMITTED: u8 = 1;
/// Quem pediu desistiu antes de a thread aceitar: a thread recusa.
const SWAP_ABANDONED: u8 = 2;

/// Uma troca de publicador a caminho da thread da transmissão. Guarda o SDP da resposta e a
/// sessão WHIP nova: não deriva `Debug`.
struct SwapCommand {
    pending: PendingPublisher,
    answer: String,
    /// A sessão do recurso novo. Solta sem entrar em uso, apaga o recurso.
    session: Option<WhipSession>,
    /// Onde a sessão em uso fica guardada; a thread a troca ao aceitar.
    slot: WhipSlot,
    state: Arc<AtomicU8>,
    reply: tokio::sync::oneshot::Sender<Result<(), PipelineError>>,
}

/// Soltar este guarda (o `swap_publisher` largado numa espera) desiste de uma troca que a thread
/// ainda não aceitou. Uma já aceita não é desfeita.
struct AbandonSwap(Arc<AtomicU8>);

impl Drop for AbandonSwap {
    fn drop(&mut self) {
        abandon_swap(&self.0);
    }
}

/// Quem pediu a troca desiste dela. `true` se a desistência valeu: a thread ainda não a tinha
/// aceitado e agora vai recusá-la. `false` se ela já tinha sido aceita (ou desistida antes).
fn abandon_swap(state: &AtomicU8) -> bool {
    state
        .compare_exchange(
            SWAP_PENDING,
            SWAP_ABANDONED,
            Ordering::AcqRel,
            Ordering::Acquire,
        )
        .is_ok()
}

/// A thread da transmissão aceita a troca. `true` se a aceitação valeu: quem pediu ainda não
/// tinha desistido, e daqui em diante a troca vale até o fim. `false` se ele já desistiu.
fn commit_swap(state: &AtomicU8) -> bool {
    state
        .compare_exchange(
            SWAP_PENDING,
            SWAP_COMMITTED,
            Ordering::AcqRel,
            Ordering::Acquire,
        )
        .is_ok()
}

/// A marca de troca em andamento, ligada enquanto este guarda vive. `swap_publisher` o cria
/// logo antes do POST da oferta nova, e ele é solto em toda saída: sucesso, erro, prazo vencido
/// e futuro largado. Uma troca por vez: `swap_publisher` pede `&mut self`.
struct SwapInFlight(Arc<AtomicBool>);

impl SwapInFlight {
    fn raise(mark: &Arc<AtomicBool>) -> SwapInFlight {
        mark.store(true, Ordering::SeqCst);
        SwapInFlight(Arc::clone(mark))
    }
}

impl Drop for SwapInFlight {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Último passo da partida, fora do runtime assíncrono: aplica a resposta do servidor e entrega
/// o publicador, o alimentador e as portas à thread da transmissão. Se a resposta é recusada,
/// desfaz a partida aqui mesmo, na ordem da parada.
fn launch(
    pending: PendingPublisher,
    answer: &str,
    intake: RtpIntake,
    feeder: Feeder,
    hook: u64,
    first_connection: Duration,
) -> Result<Running, PipelineError> {
    let publisher = match pending.start(answer, &intake) {
        Ok(publisher) => publisher,
        Err(e) => {
            release_hook(hook);
            feeder.stop();
            drop(intake);
            return Err(PipelineError::Publish(e));
        }
    };
    let (events_tx, events) = mpsc::channel();
    let (wake, wake_rx) = mpsc::channel();
    let swapping = Arc::new(AtomicBool::new(false));
    let generations = Generations::new(first_connection, Instant::now());
    let owner = Owner {
        publisher,
        publisher_generation: generations.current(),
        feeder,
        intake,
        hook,
        events: events_tx,
        wake: wake_rx,
        swapping: Arc::clone(&swapping),
        generations,
    };
    // Se a thread não nasce, o `Owner` é solto dentro do `spawn`, o que para o publicador e o
    // alimentador; o gancho sai quando quem chamou solta o bilhete.
    let thread = thread::Builder::new()
        .name("live-pipeline".into())
        .spawn(move || owner.run())
        .map_err(|e| PipelineError::Publish(PublishError::Socket(e.kind())))?;
    Ok(Running {
        events,
        wake,
        thread,
        swapping,
    })
}

/// O que a thread da transmissão possui. O `Publisher` é `Send` e não é `Sync`: uma thread só
/// cuida dele.
struct Owner {
    publisher: Publisher,
    /// A geração do `publisher` em uso (ver `Generations`).
    publisher_generation: u64,
    feeder: Feeder,
    intake: RtpIntake,
    hook: u64,
    events: Sender<PipelineEvent>,
    wake: Receiver<Command>,
    /// A marca de troca em andamento, que `swap_publisher` liga e desliga.
    swapping: Arc<AtomicBool>,
    generations: Generations,
}

/// O prazo do primeiro `Connected`: uma regra pura do relógio que a thread dona alimenta.
struct FirstConnection {
    limit: Duration,
    /// De onde o prazo conta. Recomeçar o prazo é trocar o valor inteiro por
    /// `FirstConnection::new(limit, agora)`: atribuir só um novo instante não rearma nada
    /// depois de um `Connected`, que desliga o prazo para sempre.
    since: Instant,
    connected: bool,
}

impl FirstConnection {
    fn new(limit: Duration, since: Instant) -> FirstConnection {
        FirstConnection {
            limit,
            since,
            connected: false,
        }
    }

    /// Chegou um `Connected`: o prazo nunca mais vale.
    fn connected(&mut self) {
        self.connected = true;
    }

    /// `Some(NeverConnected)` se `now` passou do prazo sem nenhum `Connected`.
    fn check(&self, now: Instant) -> Option<PipelineEnd> {
        let late = now.saturating_duration_since(self.since) >= self.limit;
        (!self.connected && late).then_some(PipelineEnd::NeverConnected)
    }
}

/// O que o `Owner` fez com um evento de um publicador.
#[derive(Debug, PartialEq, Eq)]
enum Routed {
    /// Vira este evento da transmissão.
    Event(PipelineEvent),
    /// A transmissão acabou por este motivo.
    End(PipelineEnd),
    /// Era de um publicador aposentado: não conta.
    Ignored,
    /// Fechamento guardado: um `Failed(Closed)` do publicador em uso durante uma troca espera o
    /// resultado dela.
    Held,
}

/// As regras dos publicadores da transmissão. Puro: a thread dona o alimenta.
///
/// - Cada publicador em uso tem uma geração, a troca aceita abre a seguinte, e só a geração em
///   uso conta. Essa conferência é defensiva: a thread só lê o canal do publicador em uso e
///   solta o antigo, com o canal, dentro da própria troca, então nenhum evento de uma geração
///   antiga chega a ela.
/// - O prazo do primeiro `Connected` recomeça a cada troca aceita.
/// - O fechamento guardado: com uma troca em andamento (a marca que `swap_publisher` liga logo
///   antes do POST da oferta nova), um `Failed(Closed)` do publicador em uso não termina a
///   transmissão, fica guardado. Um servidor que fecha a sessão anterior quando a oferta nova
///   chega o manda antes de a thread saber da troca. A troca aceita descarta o guardado: o
///   publicador fechado já foi substituído. A marca desligada sem a troca aceita faz do guardado
///   o fim, `Publish(Closed)`: nesse servidor o publicador em uso já está fechado. Qualquer outra
///   falha, e um `Failed(Closed)` sem troca em andamento, termina na hora.
struct Generations {
    current: u64,
    first: FirstConnection,
    /// Um `Failed(Closed)` do publicador em uso chegou durante uma troca e espera o resultado
    /// dela.
    held: bool,
}

impl Generations {
    /// A primeira geração é a do publicador com que a transmissão começa; `first_connection`
    /// conta de `now`.
    fn new(first_connection: Duration, now: Instant) -> Generations {
        Generations {
            current: 1,
            first: FirstConnection::new(first_connection, now),
            held: false,
        }
    }

    /// A geração do publicador em uso.
    fn current(&self) -> u64 {
        self.current
    }

    /// A troca foi aceita em `now`: abre a geração seguinte e devolve o número dela. O prazo do
    /// primeiro `Connected` recomeça de `now`, qualquer que fosse a situação do anterior: a rede
    /// do servidor novo ainda não provou nada. Um fechamento guardado é descartado: o publicador
    /// que ele fechou já foi substituído.
    fn accept_swap(&mut self, now: Instant) -> u64 {
        self.current += 1;
        self.first = FirstConnection::new(self.first.limit, now);
        self.held = false;
        self.current
    }

    /// Traduz um evento do publicador da geração `generation`. Só a geração em uso conta. Com
    /// `swap_in_flight`, um `Failed(Closed)` fica guardado (`Held`) em vez de terminar.
    fn route(
        &mut self,
        generation: u64,
        event: PublisherEvent,
        feed: &FeedStats,
        swap_in_flight: bool,
    ) -> Routed {
        if generation != self.current {
            return Routed::Ignored;
        }
        match event {
            PublisherEvent::Connected => {
                self.first.connected();
                Routed::Event(PipelineEvent::Connected)
            }
            PublisherEvent::Disconnected => Routed::Event(PipelineEvent::Disconnected),
            PublisherEvent::Stats(publish) => Routed::Event(PipelineEvent::Stats {
                publish,
                feed: *feed,
            }),
            PublisherEvent::Failed(FailReason::Closed) if swap_in_flight => {
                self.held = true;
                Routed::Held
            }
            PublisherEvent::Failed(reason) => Routed::End(PipelineEnd::Publish(reason)),
        }
    }

    /// `Some(NeverConnected)` se o prazo do primeiro `Connected` da geração em uso venceu.
    fn check(&self, now: Instant) -> Option<PipelineEnd> {
        self.first.check(now)
    }

    /// Há um fechamento guardado. Enquanto houver, a thread dona não lê o canal do publicador
    /// em uso: fechado, ele seria lido como `Publish(Engine)`.
    fn holding(&self) -> bool {
        self.held
    }

    /// O fim que um fechamento guardado vira: `Some(Publish(Closed))` quando há um e a troca já
    /// não está em andamento (`swap_in_flight` falso) sem ter sido aceita; `None` nos outros
    /// casos. Devolve o fim uma vez só.
    fn release(&mut self, swap_in_flight: bool) -> Option<PipelineEnd> {
        if !self.held || swap_in_flight {
            return None;
        }
        self.held = false;
        Some(PipelineEnd::Publish(FailReason::Closed))
    }
}

impl Owner {
    /// Repassa os eventos até alguém pedir a parada, um dos lados acabar ou o prazo da primeira
    /// conexão vencer; então para tudo, na ordem da parada, e, se foi um fim, o conta como
    /// último evento. No meio do caminho aceita a troca do publicador.
    fn run(mut self) {
        let mut feed = FeedStats::default();
        let end = loop {
            match self.wake.recv_timeout(OWNER_TICK) {
                Err(RecvTimeoutError::Timeout) => {}
                Ok(Command::Swap(swap)) => self.swap(*swap),
                // `stop` ou o `Drop` da `Pipeline` soltaram o outro lado.
                Err(RecvTimeoutError::Disconnected) => break None,
            }
            if let Some(end) = self.feed_events(&mut feed) {
                break Some(end);
            }
            if let Some(end) = self.publish_events(&feed) {
                break Some(end);
            }
            // Um fechamento guardado vira o fim quando a troca acabou sem ser aceita.
            if let Some(end) = self.generations.release(self.swap_in_flight()) {
                break Some(end);
            }
            // Depois dos eventos: um `Connected` que chegou junto com o prazo vence.
            if let Some(end) = self.generations.check(Instant::now()) {
                break Some(end);
            }
        };
        let Owner {
            publisher,
            feeder,
            intake,
            hook,
            events,
            ..
        } = self;
        release_hook(hook);
        publisher.stop();
        feeder.stop();
        drop(intake);
        if let Some(end) = end {
            // A única linha que diz por que uma transmissão acabou sozinha.
            warn!(target: "live", "transmissão encerrada: {end:?}");
            // Ninguém lendo (a `Pipeline` já foi solta): nada a fazer.
            let _ = events.send(PipelineEvent::Ended(end));
        }
    }

    /// Guarda o último diagnóstico do alimentador. `Some` se ele acabou.
    fn feed_events(&self, latest: &mut FeedStats) -> Option<PipelineEnd> {
        loop {
            match self.feeder.events().try_recv() {
                Ok(FeedEvent::Stats(stats)) => *latest = stats,
                Ok(FeedEvent::Ended(end)) => return Some(PipelineEnd::Feed(end)),
                Err(TryRecvError::Empty) => return None,
                // Canal fechado sem `Ended`: o alimentador acabou do mesmo jeito.
                Err(TryRecvError::Disconnected) => return Some(PipelineEnd::Feed(FeedEnd::Io)),
            }
        }
    }

    /// A marca de troca em andamento, agora.
    fn swap_in_flight(&self) -> bool {
        self.swapping.load(Ordering::SeqCst)
    }

    /// Repassa os eventos do publicador. `Some` se ele acabou.
    fn publish_events(&mut self, feed: &FeedStats) -> Option<PipelineEnd> {
        loop {
            // Com um fechamento guardado o canal não é lido (ver `Generations::holding`).
            if self.generations.holding() {
                return None;
            }
            let received = self.publisher.events().try_recv();
            let event = match received {
                Ok(event) => event,
                Err(TryRecvError::Empty) => return None,
                // Canal fechado sem `Failed`: a publicação acabou (ver `Publisher::events`).
                Err(TryRecvError::Disconnected) => {
                    return Some(PipelineEnd::Publish(FailReason::Engine))
                }
            };
            let swap_in_flight = self.swap_in_flight();
            match self
                .generations
                .route(self.publisher_generation, event, feed, swap_in_flight)
            {
                // Ninguém lendo (a `Pipeline` já foi solta): nada a fazer.
                Routed::Event(event) => {
                    let _ = self.events.send(event);
                }
                Routed::End(end) => return Some(end),
                Routed::Held => info!(
                    target: "live",
                    "transmissão: o servidor fechou o publicador em uso durante uma troca; o fim \
                     espera o resultado dela"
                ),
                Routed::Ignored => {}
            }
        }
    }

    /// Aceita a troca de publicador, na ordem: inicia o pendente no `intake` (a mídia passa para
    /// a sessão nova), aposenta o antigo (os eventos dele deixam de contar, e um fechamento dele
    /// guardado durante a troca é descartado), guarda a sessão WHIP nova, para o antigo e só
    /// então solta a sessão antiga, o que apaga o recurso dela, a não ser que ele seja o mesmo da
    /// sessão nova (ver `hand_over`). Se quem pediu já desistiu, ou se o pendente não inicia, o
    /// publicador antigo segue em uso e a sessão nova, solta sem uso, apaga o recurso novo; um
    /// fechamento do antigo guardado durante a troca continua guardado e vira o fim quando a
    /// marca desligar. O alimentador não é tocado.
    fn swap(&mut self, swap: SwapCommand) {
        let SwapCommand {
            pending,
            answer,
            session,
            slot,
            state,
            reply,
        } = swap;
        if !commit_swap(&state) {
            drop(pending);
            drop(session);
            let _ = reply.send(Err(PipelineError::Cancelled));
            return;
        }
        let publisher = match pending.start(&answer, &self.intake) {
            Ok(publisher) => publisher,
            Err(e) => {
                warn!(target: "live", "transmissão: a troca de publicador falhou ({e})");
                drop(session);
                let _ = reply.send(Err(PipelineError::Publish(e)));
                return;
            }
        };
        let old = std::mem::replace(&mut self.publisher, publisher);
        let held = self.generations.holding();
        self.publisher_generation = self.generations.accept_swap(Instant::now());
        if held {
            info!(
                target: "live",
                "transmissão: troca aceita; o fechamento guardado do publicador antigo foi \
                 descartado"
            );
        }
        let old_session = hand_over(&slot, session);
        old.stop();
        // A sessão antiga que `hand_over` devolve tem um recurso que não é o da nova: o `Drop`
        // dela o apaga (um 404 conta como feito).
        drop(old_session);
        info!(target: "live", "transmissão: publicador trocado");
        let _ = reply.send(Ok(()));
    }
}

/// O que o DELETE do recurso precisa. Guarda a credencial: não deriva `Debug`.
struct WhipSession {
    /// O cliente sem redirecionamento do POST.
    http: WhipClient,
    /// O recurso que o servidor deu, da mesma origem da oferta.
    resource: String,
    bearer: Option<String>,
    /// O DELETE já foi tentado, ou a sessão foi aposentada porque o recurso dela segue com
    /// outra: soltar a sessão não manda DELETE.
    settled: bool,
}

impl WhipSession {
    fn new(http: WhipClient, resource: String, bearer: Option<String>) -> WhipSession {
        WhipSession {
            http,
            resource,
            bearer,
            settled: false,
        }
    }

    /// Melhor esforço: um 404 (sessão já solta pelo servidor) conta como feito. Se quem espera
    /// larga a espera no meio, a sessão é solta sem ter sido marcada e o `Drop` apaga o recurso.
    async fn delete(mut self) {
        delete_resource(&self.http, &self.resource, self.bearer.as_deref()).await;
        self.settled = true;
    }

    /// Solta a sessão sem DELETE: o recurso dela segue em uso por outra sessão.
    fn retire(mut self) {
        self.settled = true;
    }
}

/// O recurso de uma sessão antiga é o mesmo da nova quando as duas URLs guardadas são iguais.
/// A comparação é exata: as duas já passaram por `resource_from` ao chegar. Sem recurso de um
/// dos lados, não é o mesmo.
fn same_resource(old: Option<&str>, new: Option<&str>) -> bool {
    matches!((old, new), (Some(old), Some(new)) if old == new)
}

/// Guarda `session` em `slot` como a sessão em uso e devolve a antiga, para quem chama a soltar
/// (o que apaga o recurso dela). Se o recurso da antiga é o mesmo da nova (`same_resource`), a
/// antiga é aposentada aqui, sem DELETE, e nada volta: num servidor que dá uma URL de recurso
/// por caminho, e não por sessão, esse DELETE apagaria a sessão nova.
fn hand_over(slot: &WhipSlot, session: Option<WhipSession>) -> Option<WhipSession> {
    let mut stored = lock(slot);
    let same = same_resource(
        stored.as_ref().map(|old| old.resource.as_str()),
        session.as_ref().map(|new| new.resource.as_str()),
    );
    let old = std::mem::replace(&mut *stored, session);
    drop(stored);
    match old {
        Some(old) if same => {
            old.retire();
            info!(
                target: "live",
                "transmissão: o recurso novo é o mesmo do antigo; o antigo não foi apagado"
            );
            None
        }
        old => old,
    }
}

impl Drop for WhipSession {
    /// Uma sessão que não apagou o recurso nem foi aposentada o apaga numa tarefa do runtime,
    /// sem esperar.
    fn drop(&mut self) {
        if self.settled {
            return;
        }
        let http = self.http.clone();
        let resource = std::mem::take(&mut self.resource);
        let bearer = self.bearer.take();
        tauri::async_runtime::spawn(async move {
            delete_resource(&http, &resource, bearer.as_deref()).await;
        });
    }
}

/// O DELETE do recurso. A falha é só registrada, sem a URL: `WhipError` não a carrega.
async fn delete_resource(http: &WhipClient, resource: &str, bearer: Option<&str>) {
    if let Err(e) = http.delete(resource, bearer).await {
        warn!(target: "live", "transmissão: o recurso WHIP não foi apagado ({e})");
    }
}

/// Quem instalou por último o gancho de som da transmissão (zero: ninguém). O gancho é um só
/// no processo; uma transmissão só o tira se ele ainda for dela, para que uma que acabou
/// sozinha não cale a seguinte.
static HOOK_OWNER: Mutex<u64> = Mutex::new(0);
/// O próximo bilhete; começa em 1 porque zero quer dizer ninguém.
static NEXT_TICKET: AtomicU64 = AtomicU64::new(1);

/// O gancho de som de uma transmissão. Soltar o bilhete tira o gancho, se ele ainda for dela.
struct HookTicket(u64);

impl HookTicket {
    /// Liga o som do jogo à entrada do alimentador. O fecho roda na thread de áudio e não faz
    /// nada além de entregar as amostras ao anel.
    fn install(input: AudioInput) -> HookTicket {
        Self::install_hook(Arc::new(move |samples: &[i16], rate: u32| {
            input.push(samples, rate)
        }))
    }

    /// Instala `hook` como o gancho de som da transmissão e fica dono dele.
    fn install_hook(hook: StreamAudioHook) -> HookTicket {
        let id = NEXT_TICKET.fetch_add(1, Ordering::Relaxed);
        let mut owner = lock(&HOOK_OWNER);
        set_live_audio_hook(Some(hook));
        *owner = id;
        HookTicket(id)
    }

    fn id(&self) -> u64 {
        self.0
    }
}

impl Drop for HookTicket {
    fn drop(&mut self) {
        release_hook(self.0);
    }
}

/// Tira o gancho de som se ele ainda é o do bilhete `id`. Pode ser chamada mais de uma vez.
fn release_hook(id: u64) {
    let mut owner = lock(&HOOK_OWNER);
    if *owner == id {
        set_live_audio_hook(None);
        *owner = 0;
    }
}

/// Toma uma trava; uma trava envenenada não pode impedir o gancho de sair.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// O bilhete dono do gancho de som agora, se houver.
#[cfg(test)]
fn hook_owner() -> Option<u64> {
    let owner = *lock(&HOOK_OWNER);
    (owner != 0).then_some(owner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::time::Instant;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn resolves_an_ip_literal() {
        let ip = resolve_server_ip("http://127.0.0.1:8889/a/whip").await;
        assert_eq!(ip, Ok(IpAddr::from([127, 0, 0, 1])));
    }

    #[tokio::test]
    async fn prefers_ipv4_for_a_name() {
        let ip = resolve_server_ip("http://localhost:1/a")
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(ip.is_ipv4() && ip.is_loopback(), "{ip}");
    }

    #[tokio::test]
    async fn bad_urls_are_refused() {
        for url in ["nada", "ftp://x/y"] {
            assert_eq!(
                resolve_server_ip(url).await,
                Err(PipelineError::BadUrl),
                "{url}"
            );
        }
    }

    #[tokio::test]
    async fn missing_ffmpeg_fails_clean() {
        let _tap = crate::live::TAP_TEST_LOCK.lock().await;
        crate::live::tap().reset_session();
        let config = || PipelineConfig {
            ffmpeg: PathBuf::from("definitely-not-a-real-ffmpeg-binary"),
            whip_url: "http://127.0.0.1:9/whip".into(),
            bearer: None,
            params: FeedParams::recommended(),
            first_connection: Duration::from_secs(60),
        };
        let first = Pipeline::start(config(), Cancel::default()).await.err();
        assert_eq!(first, Some(PipelineError::Feed(FeedError::NoEncoder)));
        // Só isto: o erro do alimentador chega como `Feed`, e uma falha antes de a torneira ser
        // anexada e de o gancho ser instalado não deixa nada para trás. A limpeza de uma falha
        // depois desses passos é de `a_refused_offer_frees_the_tap_and_the_hook`.
        let second = Pipeline::start(config(), Cancel::default()).await.err();
        assert_eq!(second, Some(PipelineError::Feed(FeedError::NoEncoder)));
        assert_eq!(hook_owner(), None, "o gancho de som ficou instalado");
    }

    /// Um gancho que conta as chamadas com a taxa `rate`, que só o teste que o criou usa.
    fn counting_hook(rate: u32) -> (StreamAudioHook, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&calls);
        let hook: StreamAudioHook = Arc::new(move |_: &[i16], got: u32| {
            if got == rate {
                seen.fetch_add(1, Ordering::SeqCst);
            }
        });
        (hook, calls)
    }

    #[test]
    fn an_older_ticket_does_not_remove_a_newer_hook() {
        let _hook = crate::live::TAP_TEST_LOCK.blocking_lock();
        const RATE: u32 = 44_123;
        let (hook_a, calls_a) = counting_hook(RATE);
        let (hook_b, calls_b) = counting_hook(RATE);
        let a = HookTicket::install_hook(hook_a);
        let b = HookTicket::install_hook(hook_b);
        release_hook(a.id());
        drop(a);
        assert_eq!(hook_owner(), Some(b.id()));
        audio_desktop::tap::push_game_samples(&[1, 2, 3, 4], RATE);
        assert_eq!(calls_b.load(Ordering::SeqCst), 1, "o gancho novo saiu");
        assert_eq!(calls_a.load(Ordering::SeqCst), 0);
        drop(b);
        assert_eq!(hook_owner(), None);
    }

    #[test]
    fn dropping_a_ticket_releases_its_hook() {
        let _hook = crate::live::TAP_TEST_LOCK.blocking_lock();
        const RATE: u32 = 44_124;
        let (hook, calls) = counting_hook(RATE);
        let ticket = HookTicket::install_hook(hook);
        assert_eq!(hook_owner(), Some(ticket.id()));
        drop(ticket);
        assert_eq!(hook_owner(), None);
        audio_desktop::tap::push_game_samples(&[1, 2, 3, 4], RATE);
        assert_eq!(
            calls.load(Ordering::SeqCst),
            0,
            "o gancho continuou recebendo"
        );
    }

    fn ffmpeg_bin() -> PathBuf {
        std::env::var_os("FFMPEG_BIN")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("ffmpeg"))
    }

    /// Com um FFmpeg de verdade: a partida passa do alimentador e do gancho e só falha no POST.
    #[tokio::test]
    #[ignore]
    async fn a_refused_offer_frees_the_tap_and_the_hook() {
        let _tap = crate::live::TAP_TEST_LOCK.lock().await;
        crate::live::tap().reset_session();
        // Uma porta que acabou de ser solta: ninguém escuta nela.
        let closed = std::net::TcpListener::bind("127.0.0.1:0").expect("porta");
        let port = closed.local_addr().expect("endereço").port();
        drop(closed);
        let config = PipelineConfig {
            ffmpeg: ffmpeg_bin(),
            whip_url: format!("http://127.0.0.1:{port}/whip"),
            bearer: None,
            params: FeedParams::recommended(),
            first_connection: Duration::from_secs(60),
        };
        let result = Pipeline::start(config, Cancel::default()).await.err();
        assert_eq!(result, Some(PipelineError::Whip(WhipError::Network)));
        assert_eq!(hook_owner(), None, "o gancho de som ficou instalado");
        // A torneira está livre: um alimentador novo a anexa, e ao parar a solta de novo.
        let attached = blocking(|| {
            let intake = RtpIntake::bind().map_err(PipelineError::Publish)?;
            let config = FeederConfig::new(ffmpeg_bin(), intake.video_port(), intake.audio_port());
            let feeder = Feeder::start(config, crate::live::tap())?;
            feeder.stop();
            drop(intake);
            Ok::<(), PipelineError>(())
        })
        .await;
        assert_eq!(attached, Some(Ok(())), "a torneira ficou presa");
    }

    /// Espera `condition`, olhando a cada 25 ms, por no máximo `ceiling`. `true` se ela valeu.
    async fn wait_for(ceiling: Duration, mut condition: impl FnMut() -> bool) -> bool {
        let end = tokio::time::Instant::now() + ceiling;
        loop {
            if condition() {
                return true;
            }
            if tokio::time::Instant::now() >= end {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// Os pedidos que o servidor de teste recebeu, esperando até `want` deles por no máximo
    /// `ceiling`.
    async fn requests_within(
        server: &MockServer,
        ceiling: Duration,
        want: usize,
    ) -> Vec<wiremock::Request> {
        let end = tokio::time::Instant::now() + ceiling;
        loop {
            let got = server.received_requests().await.unwrap_or_default();
            if got.len() >= want || tokio::time::Instant::now() >= end {
                return got;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    fn session_for(server: &MockServer, resource: &str) -> WhipSession {
        WhipSession::new(
            WhipClient::new().unwrap(),
            format!("{}{resource}", server.uri()),
            Some("abc".into()),
        )
    }

    #[tokio::test]
    async fn dropping_a_whip_session_deletes_the_resource() {
        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .and(path("/recurso"))
            .and(header("authorization", "Bearer abc"))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;
        drop(session_for(&server, "/recurso"));
        let got = requests_within(&server, Duration::from_secs(2), 1).await;
        assert_eq!(got.len(), 1, "o DELETE não chegou");
        assert_eq!(got[0].method.as_str(), "DELETE");
        assert_eq!(got[0].url.path(), "/recurso");
    }

    #[tokio::test]
    async fn a_deleted_whip_session_does_not_delete_twice() {
        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .respond_with(ResponseTemplate::new(204))
            .mount(&server)
            .await;
        session_for(&server, "/recurso").delete().await;
        // A sessão apagada foi solta ao fim do `delete`. Para saber que nenhum segundo DELETE
        // vem a caminho, uma sessão de sentinela é solta depois: quando o dela chega, o que
        // viesse da primeira já teria chegado.
        drop(session_for(&server, "/fim"));
        let got = requests_within(&server, Duration::from_secs(2), 2).await;
        let paths: Vec<&str> = got.iter().map(|r| r.url.path()).collect();
        assert!(paths.contains(&"/fim"), "o sentinela não chegou: {paths:?}");
        assert_eq!(
            paths.iter().filter(|p| **p == "/recurso").count(),
            1,
            "{paths:?}"
        );
    }

    /// Os caminhos dos DELETE que o servidor recebeu, esperando até que um deles seja `until`
    /// por no máximo `ceiling`.
    async fn deletes_until(server: &MockServer, until: &str, ceiling: Duration) -> Vec<String> {
        let end = tokio::time::Instant::now() + ceiling;
        loop {
            let got = deletes_on(server).await;
            if got.iter().any(|p| p == until) || tokio::time::Instant::now() >= end {
                return got;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// Um servidor de teste que aceita todo DELETE.
    async fn deleting_server() -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .respond_with(ResponseTemplate::new(204))
            .mount(&server)
            .await;
        server
    }

    #[test]
    fn sessions_are_the_same_resource_only_when_the_urls_are_equal() {
        let one = "http://127.0.0.1:8889/whip/sessao-1";
        assert!(same_resource(Some(one), Some(one)));
        assert!(!same_resource(
            Some(one),
            Some("http://127.0.0.1:8889/whip/sessao-2")
        ));
        // A comparação é exata: as duas URLs já passaram por `resource_from`.
        assert!(!same_resource(
            Some(one),
            Some("http://127.0.0.1:8889/whip/sessao-1/")
        ));
        assert!(!same_resource(Some(one), None));
        assert!(!same_resource(None, Some(one)));
        assert!(!same_resource(None, None));
    }

    #[tokio::test]
    async fn an_old_session_with_the_same_resource_is_retired_without_a_delete() {
        let server = deleting_server().await;
        let slot: WhipSlot = Arc::new(Mutex::new(Some(session_for(&server, "/recurso"))));
        drop(hand_over(&slot, Some(session_for(&server, "/recurso"))));
        // Para saber que nenhum DELETE vem a caminho, uma sessão de sentinela é solta depois:
        // quando o dela chega, o que viesse da antiga já teria chegado.
        drop(session_for(&server, "/fim"));
        let got = deletes_until(&server, "/fim", Duration::from_secs(2)).await;
        assert!(got.iter().any(|p| p == "/fim"), "o sentinela não chegou");
        assert_eq!(
            got.iter().filter(|p| *p == "/recurso").count(),
            0,
            "a sessão antiga apagou o recurso que a nova usa"
        );
        // A sessão guardada é a nova. Aposentada aqui, para não mandar DELETE depois do teste.
        let stored = lock(&slot).take();
        assert!(stored.is_some(), "a sessão nova não ficou guardada");
        if let Some(session) = stored {
            session.retire();
        }
    }

    #[tokio::test]
    async fn an_old_session_with_another_resource_is_deleted() {
        let server = deleting_server().await;
        let slot: WhipSlot = Arc::new(Mutex::new(Some(session_for(&server, "/antigo"))));
        drop(hand_over(&slot, Some(session_for(&server, "/novo"))));
        let got = deletes_until(&server, "/antigo", Duration::from_secs(2)).await;
        assert!(
            got.iter().any(|p| p == "/antigo"),
            "o recurso antigo não foi apagado"
        );
        // O sentinela, para saber que nenhum DELETE do recurso novo vem a caminho.
        drop(session_for(&server, "/fim"));
        let got = deletes_until(&server, "/fim", Duration::from_secs(2)).await;
        assert!(got.iter().any(|p| p == "/fim"), "o sentinela não chegou");
        let count = |wanted: &str| got.iter().filter(|p| *p == wanted).count();
        assert_eq!(
            count("/antigo"),
            1,
            "o recurso antigo foi apagado mais de uma vez"
        );
        assert_eq!(count("/novo"), 0, "o recurso novo foi apagado");
        let stored = lock(&slot).take();
        assert!(stored.is_some(), "a sessão nova não ficou guardada");
        if let Some(session) = stored {
            session.retire();
        }
    }

    #[tokio::test]
    async fn a_start_cancelled_before_it_begins_returns_cancelled() {
        let _tap = crate::live::TAP_TEST_LOCK.lock().await;
        crate::live::tap().reset_session();
        let cancel = Cancel::default();
        cancel.cancel();
        assert!(cancel.is_cancelled());
        let config = PipelineConfig {
            ffmpeg: PathBuf::from("definitely-not-a-real-ffmpeg-binary"),
            whip_url: "http://127.0.0.1:9/whip".into(),
            bearer: None,
            params: FeedParams::recommended(),
            first_connection: Duration::from_secs(60),
        };
        // Não chegou ao alimentador (o erro seria `Feed`): nada foi ligado, e o gancho de som
        // não ficou instalado.
        let result = Pipeline::start(config, cancel).await.err();
        assert_eq!(result, Some(PipelineError::Cancelled));
        assert_eq!(hook_owner(), None, "o gancho de som ficou instalado");
        // A segunda partida, sem cancelamento, chega ao alimentador e falha como de costume:
        // o cancelamento não deixou nada preso.
        let again = PipelineConfig {
            ffmpeg: PathBuf::from("definitely-not-a-real-ffmpeg-binary"),
            whip_url: "http://127.0.0.1:9/whip".into(),
            bearer: None,
            params: FeedParams::recommended(),
            first_connection: Duration::from_secs(60),
        };
        let second = Pipeline::start(again, Cancel::default()).await.err();
        assert_eq!(second, Some(PipelineError::Feed(FeedError::NoEncoder)));
        assert_eq!(hook_owner(), None, "o gancho de som ficou instalado");
    }

    #[tokio::test]
    async fn a_cancel_wakes_a_waiter_that_started_before_it() {
        let cancel = Cancel::default();
        let waiter = cancel.clone();
        let task = tokio::spawn(async move { waiter.cancelled().await });
        tokio::task::yield_now().await;
        cancel.cancel();
        let woke = tokio::time::timeout(Duration::from_secs(2), task).await;
        assert!(woke.is_ok(), "o cancelamento não acordou quem esperava");
        // Quem pergunta depois também vê.
        tokio::time::timeout(Duration::from_secs(2), cancel.cancelled())
            .await
            .unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_name_that_never_resolves_gives_no_address_within_the_deadline() {
        // O resolvedor só volta quando o teste o solta (ou depois de 30 s, para não prender uma
        // tarefa bloqueante para sempre se o teste falhar).
        let (hold, release) = mpsc::channel::<()>();
        let started = tokio::time::Instant::now();
        let real_start = Instant::now();
        // Quando volta, o resolvedor devolve um endereço de verdade: sem o prazo, a resposta
        // seria `Ok` (e só depois do teto dele), e o teste falharia.
        let result = resolve_server_ip_with("http://nunca.invalid:80/a", move |_, _| {
            let _ = release.recv_timeout(Duration::from_secs(30));
            Ok(vec![IpAddr::from([127, 0, 0, 1])])
        })
        .await;
        assert_eq!(result, Err(PipelineError::NoAddress));
        assert!(
            started.elapsed() <= RESOLVE_DEADLINE,
            "levou {:?}",
            started.elapsed()
        );
        assert!(
            real_start.elapsed() < Duration::from_secs(10),
            "esperou o resolvedor em tempo real: {:?}",
            real_start.elapsed()
        );
        drop(hold);
    }

    #[test]
    fn the_first_connection_deadline_ends_as_never_connected() {
        let t0 = Instant::now();
        let limit = Duration::from_secs(15);
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let first = FirstConnection::new(limit, t0);
        assert_eq!(first.check(at(0)), None);
        assert_eq!(first.check(at(14_900)), None);
        assert_eq!(first.check(at(15_000)), Some(PipelineEnd::NeverConnected));
        assert_eq!(first.check(at(60_000)), Some(PipelineEnd::NeverConnected));
        // Com um `Connected` antes do prazo, o prazo nunca mais vale.
        let mut first = FirstConnection::new(limit, t0);
        first.connected();
        for ms in [0, 14_900, 15_000, 3_600_000] {
            assert_eq!(first.check(at(ms)), None, "{ms} ms");
        }
    }

    #[test]
    fn events_of_a_retired_publisher_are_ignored() {
        let t0 = Instant::now();
        let feed = FeedStats::default();
        let mut generations = Generations::new(Duration::from_secs(15), t0);
        let first = generations.current();
        assert_eq!(
            generations.route(first, PublisherEvent::Connected, &feed, false),
            Routed::Event(PipelineEvent::Connected)
        );
        let second = generations.accept_swap(t0 + Duration::from_secs(1));
        assert_ne!(first, second);
        // Nada que a geração antiga conte vale depois da troca: nem o fim, nem a queda, nem a
        // volta, nem os números.
        for event in [
            PublisherEvent::Failed(FailReason::Closed),
            PublisherEvent::Failed(FailReason::Engine),
            PublisherEvent::Disconnected,
            PublisherEvent::Connected,
            PublisherEvent::Stats(PublishStats::default()),
        ] {
            let label = format!("{event:?}");
            assert_eq!(
                generations.route(first, event, &feed, false),
                Routed::Ignored,
                "{label}"
            );
        }
        // A geração nova conta.
        assert_eq!(
            generations.route(second, PublisherEvent::Connected, &feed, false),
            Routed::Event(PipelineEvent::Connected)
        );
        assert_eq!(
            generations.route(second, PublisherEvent::Disconnected, &feed, false),
            Routed::Event(PipelineEvent::Disconnected)
        );
        assert_eq!(
            generations.route(
                second,
                PublisherEvent::Failed(FailReason::Closed),
                &feed,
                false
            ),
            Routed::End(PipelineEnd::Publish(FailReason::Closed))
        );
    }

    /// Com a primeira geração já conectada, uma troca aceita recomeça o prazo do primeiro
    /// `Connected`: sem `Connected` da geração nova, ele vence `first_connection` depois da
    /// troca; com um antes disso, nunca mais vence.
    #[test]
    fn a_swap_restarts_the_first_connection_deadline() {
        let t0 = Instant::now();
        let limit = Duration::from_secs(15);
        let feed = FeedStats::default();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let build = || {
            let mut generations = Generations::new(limit, t0);
            let first = generations.current();
            generations.route(first, PublisherEvent::Connected, &feed, false);
            // Com a primeira geração conectada, o prazo não vale mais.
            assert_eq!(generations.check(at(60_000)), None);
            let second = generations.accept_swap(at(100_000));
            (generations, first, second)
        };
        // Sem `Connected` da geração nova: o prazo conta da troca.
        let (mut generations, first, _) = build();
        assert_eq!(generations.check(at(100_000)), None);
        assert_eq!(generations.check(at(114_900)), None);
        // Um `Connected` da geração antiga que chegue tarde não desliga o prazo novo.
        generations.route(first, PublisherEvent::Connected, &feed, false);
        assert_eq!(
            generations.check(at(115_000)),
            Some(PipelineEnd::NeverConnected)
        );
        // Com um `Connected` da geração nova antes do prazo, nunca mais.
        let (mut generations, _, second) = build();
        generations.route(second, PublisherEvent::Connected, &feed, false);
        for ms in [100_000, 114_900, 115_000, 3_600_000] {
            assert_eq!(generations.check(at(ms)), None, "{ms} ms");
        }
    }

    /// Uma transmissão com uma troca em andamento cujo publicador em uso já contou
    /// `Failed(Closed)`: o fechamento ficou guardado.
    fn with_a_held_close(now: Instant) -> Generations {
        let mut generations = Generations::new(Duration::from_secs(15), now);
        let current = generations.current();
        let closed = PublisherEvent::Failed(FailReason::Closed);
        assert_eq!(
            generations.route(current, closed, &FeedStats::default(), true),
            Routed::Held
        );
        generations
    }

    #[test]
    fn a_close_during_a_pending_swap_is_held() {
        let mut generations = Generations::new(Duration::from_secs(15), Instant::now());
        let current = generations.current();
        let closed = PublisherEvent::Failed(FailReason::Closed);
        assert_eq!(
            generations.route(current, closed, &FeedStats::default(), true),
            Routed::Held
        );
        assert!(generations.holding());
        // Com a troca ainda em andamento, o fechamento segue guardado.
        assert_eq!(generations.release(true), None);
        assert!(generations.holding());
    }

    #[test]
    fn a_held_close_is_discarded_when_the_swap_is_accepted() {
        let t0 = Instant::now();
        let mut generations = with_a_held_close(t0);
        generations.accept_swap(t0 + Duration::from_secs(1));
        assert!(!generations.holding());
        assert_eq!(generations.release(false), None);
    }

    #[test]
    fn a_held_close_ends_the_pipeline_when_the_swap_ends_without_acceptance() {
        let mut generations = with_a_held_close(Instant::now());
        assert_eq!(
            generations.release(false),
            Some(PipelineEnd::Publish(FailReason::Closed))
        );
        // O fim sai uma vez só.
        assert_eq!(generations.release(false), None);
    }

    #[test]
    fn a_close_without_a_pending_swap_ends_at_once() {
        let mut generations = Generations::new(Duration::from_secs(15), Instant::now());
        let current = generations.current();
        let closed = PublisherEvent::Failed(FailReason::Closed);
        assert_eq!(
            generations.route(current, closed, &FeedStats::default(), false),
            Routed::End(PipelineEnd::Publish(FailReason::Closed))
        );
        assert!(!generations.holding());
    }

    #[test]
    fn another_failure_during_a_pending_swap_ends_at_once() {
        let mut generations = Generations::new(Duration::from_secs(15), Instant::now());
        let current = generations.current();
        let engine = PublisherEvent::Failed(FailReason::Engine);
        assert_eq!(
            generations.route(current, engine, &FeedStats::default(), true),
            Routed::End(PipelineEnd::Publish(FailReason::Engine))
        );
        assert!(!generations.holding());
    }

    #[test]
    fn an_abandoned_swap_cannot_be_committed() {
        // Pelo prazo vencido em `swap_publisher`.
        let state = AtomicU8::new(SWAP_PENDING);
        assert!(abandon_swap(&state));
        assert!(!commit_swap(&state), "a thread aceitou uma troca desistida");
        assert_eq!(state.load(Ordering::SeqCst), SWAP_ABANDONED);
        // Pelo futuro largado: o guarda solto desiste.
        let state = Arc::new(AtomicU8::new(SWAP_PENDING));
        drop(AbandonSwap(Arc::clone(&state)));
        assert!(!commit_swap(&state), "a thread aceitou uma troca desistida");
        assert_eq!(state.load(Ordering::SeqCst), SWAP_ABANDONED);
    }

    #[test]
    fn a_committed_swap_cannot_be_abandoned() {
        let state = AtomicU8::new(SWAP_PENDING);
        assert!(commit_swap(&state));
        assert!(
            !abandon_swap(&state),
            "quem pediu desistiu de uma troca aceita"
        );
        assert_eq!(state.load(Ordering::SeqCst), SWAP_COMMITTED);
    }

    #[test]
    fn dropping_the_guard_after_the_commit_changes_nothing() {
        let state = Arc::new(AtomicU8::new(SWAP_PENDING));
        let guard = AbandonSwap(Arc::clone(&state));
        assert!(commit_swap(&state));
        drop(guard);
        assert_eq!(
            state.load(Ordering::SeqCst),
            SWAP_COMMITTED,
            "o guarda solto desfez a aceitação"
        );
    }

    #[test]
    fn the_swap_mark_clears_when_its_guard_drops() {
        let mark = Arc::new(AtomicBool::new(false));
        let guard = SwapInFlight::raise(&mark);
        assert!(mark.load(Ordering::SeqCst), "a marca não ligou");
        drop(guard);
        assert!(!mark.load(Ordering::SeqCst), "a marca não desligou");
    }

    /// Os processos FFmpeg filhos deste processo de teste. Nunca por nome em toda a máquina:
    /// outros FFmpeg podem estar rodando e não são destes testes.
    fn ffmpeg_children() -> Vec<sysinfo::Pid> {
        let Ok(mut system) = sysinfo::System::new() else {
            return Vec::new();
        };
        system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        let me = sysinfo::Pid::from_u32(std::process::id());
        system
            .processes()
            .values()
            .filter(|p| p.parent() == Some(me))
            .filter(|p| {
                p.name()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains("ffmpeg")
            })
            .map(|p| p.pid())
            .collect()
    }

    /// Nenhum FFmpeg filho novo (fora de `baseline`) está vivo, esperando até `ceiling`.
    async fn no_new_ffmpeg_child(baseline: &[sysinfo::Pid], ceiling: Duration) -> bool {
        wait_for(ceiling, || {
            ffmpeg_children().iter().all(|pid| baseline.contains(pid))
        })
        .await
    }

    /// A torneira está livre: um alimentador novo a anexa e a solta ao parar.
    async fn the_tap_is_free(ceiling: Duration) -> bool {
        let end = tokio::time::Instant::now() + ceiling;
        loop {
            let tried = blocking(|| {
                let intake = RtpIntake::bind().map_err(PipelineError::Publish)?;
                let config =
                    FeederConfig::new(ffmpeg_bin(), intake.video_port(), intake.audio_port());
                let feeder = Feeder::start(config, crate::live::tap())?;
                feeder.stop();
                drop(intake);
                Ok::<(), PipelineError>(())
            })
            .await;
            match tried {
                Some(Ok(())) => return true,
                Some(Err(PipelineError::Feed(FeedError::Busy)))
                    if tokio::time::Instant::now() < end =>
                {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                _ => return false,
            }
        }
    }

    /// Uma oferta de WHIP que o servidor de teste segura por 5 s antes de responder.
    async fn slow_whip_server() -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/whip"))
            .respond_with(
                ResponseTemplate::new(201)
                    .set_delay(Duration::from_secs(5))
                    .set_body_string("v=0\r\n"),
            )
            .mount(&server)
            .await;
        server
    }

    fn real_config(whip_url: String, first_connection: Duration) -> PipelineConfig {
        PipelineConfig {
            ffmpeg: ffmpeg_bin(),
            whip_url,
            bearer: None,
            params: FeedParams::recommended(),
            first_connection,
        }
    }

    /// Com um FFmpeg de verdade: um cancelamento enquanto o codificador ainda sobe volta em até
    /// 1 s, a oferta nunca sai, e a partida desmonta tudo sozinha.
    #[tokio::test]
    #[ignore]
    async fn a_start_cancelled_during_the_bring_up_frees_everything() {
        let _tap = crate::live::TAP_TEST_LOCK.lock().await;
        crate::live::tap().reset_session();
        let baseline = ffmpeg_children();
        let server = slow_whip_server().await;
        let cancel = Cancel::default();
        let config = real_config(format!("{}/whip", server.uri()), Duration::from_secs(60));
        let start = Pipeline::start(config, cancel.clone());
        tokio::pin!(start);
        // A primeira volta da partida resolve o endereço (um IP, sem espera nenhuma) e para na
        // subida, que roda numa tarefa bloqueante e só acaba quando o FFmpeg abre as entradas.
        // Não há outra espera antes dela: pendente aqui quer dizer parada na subida.
        let first = std::future::poll_fn(|cx| {
            std::task::Poll::Ready(std::future::Future::poll(start.as_mut(), cx))
        })
        .await;
        assert!(first.is_pending(), "a partida não parou na subida");
        cancel.cancel();
        let cancelled_at = Instant::now();
        let result = start.await.err();
        let returned = Instant::now();
        assert_eq!(result, Some(PipelineError::Cancelled));
        assert!(
            returned.saturating_duration_since(cancelled_at) <= Duration::from_secs(1),
            "o cancelamento demorou {:?}",
            returned.saturating_duration_since(cancelled_at)
        );
        assert!(
            no_new_ffmpeg_child(&baseline, Duration::from_secs(12)).await,
            "sobrou um FFmpeg filho"
        );
        assert_eq!(hook_owner(), None, "o gancho de som ficou instalado");
        assert!(
            the_tap_is_free(Duration::from_secs(12)).await,
            "a torneira ficou presa"
        );
        // A oferta nunca saiu. Um pedido de sentinela vai depois: quando ele chega, uma oferta
        // que tivesse saído antes já teria chegado.
        WhipClient::new()
            .unwrap()
            .delete(&format!("{}/sentinela", server.uri()), None)
            .await
            .unwrap();
        let requests = server.received_requests().await.unwrap_or_default();
        assert!(
            requests.iter().any(|r| r.url.path() == "/sentinela"),
            "o sentinela não chegou"
        );
        assert!(
            requests.iter().all(|r| r.method.as_str() != "POST"),
            "a oferta saiu depois do cancelamento"
        );
    }

    /// O mesmo, com o cancelamento no meio do POST do WHIP (o servidor já recebeu a oferta).
    #[tokio::test]
    #[ignore]
    async fn a_start_cancelled_during_the_post_frees_everything() {
        let _tap = crate::live::TAP_TEST_LOCK.lock().await;
        crate::live::tap().reset_session();
        let baseline = ffmpeg_children();
        let server = Arc::new(slow_whip_server().await);
        let cancel = Cancel::default();
        let trigger = cancel.clone();
        let watched = Arc::clone(&server);
        let canceller = tokio::spawn(async move {
            requests_within(&watched, Duration::from_secs(30), 1).await;
            trigger.cancel();
            Instant::now()
        });
        let config = real_config(format!("{}/whip", server.uri()), Duration::from_secs(60));
        let result = Pipeline::start(config, cancel).await.err();
        let returned = Instant::now();
        let cancelled_at = canceller.await.unwrap();
        assert_eq!(result, Some(PipelineError::Cancelled));
        assert!(
            returned.saturating_duration_since(cancelled_at) <= Duration::from_secs(1),
            "o cancelamento demorou {:?}",
            returned.saturating_duration_since(cancelled_at)
        );
        assert!(
            no_new_ffmpeg_child(&baseline, Duration::from_secs(12)).await,
            "sobrou um FFmpeg filho"
        );
        assert_eq!(hook_owner(), None, "o gancho de som ficou instalado");
        assert!(
            the_tap_is_free(Duration::from_secs(12)).await,
            "a torneira ficou presa"
        );
    }

    /// Um corpo que a leitura da resposta aceita como SDP (começa com `v=0`) e com o qual o
    /// publicador não inicia.
    const UNSTARTABLE_ANSWER: &str = "v=0\r\n";

    /// O 201 de um servidor que dá `resource` como recurso e responde `UNSTARTABLE_ANSWER`.
    fn unstartable(resource: &str) -> ResponseTemplate {
        ResponseTemplate::new(201)
            .insert_header("Location", resource)
            .set_body_string(UNSTARTABLE_ANSWER)
    }

    /// Com um FFmpeg de verdade: o servidor aceita a oferta com uma resposta com que o
    /// publicador não inicia e segura o DELETE por 5 s. A partida volta o erro sem esperar o
    /// DELETE, que chega assim mesmo, e não deixa nada para trás.
    #[tokio::test]
    #[ignore]
    async fn a_start_whose_answer_does_not_launch_returns_without_waiting_for_the_delete() {
        let _tap = crate::live::TAP_TEST_LOCK.lock().await;
        crate::live::tap().reset_session();
        let baseline = ffmpeg_children();
        let server = MockServer::start().await;
        // A hora em que o servidor recebeu o POST.
        let posted: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
        let seen = Arc::clone(&posted);
        Mock::given(method("POST"))
            .and(path("/whip"))
            .respond_with(move |_: &wiremock::Request| {
                *lock(&seen) = Some(Instant::now());
                unstartable("/whip/recurso")
            })
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path("/whip/recurso"))
            .respond_with(ResponseTemplate::new(204).set_delay(Duration::from_secs(5)))
            .mount(&server)
            .await;
        let config = real_config(format!("{}/whip", server.uri()), Duration::from_secs(60));
        let result = Pipeline::start(config, Cancel::default()).await.err();
        let returned = Instant::now();
        assert!(
            matches!(result, Some(PipelineError::Publish(_))),
            "{result:?}"
        );
        let posted_at = (*lock(&posted)).expect("o POST não chegou ao servidor");
        let waited = returned.saturating_duration_since(posted_at);
        assert!(
            waited <= Duration::from_secs(2),
            "a partida voltou {waited:?} depois do POST: esperou o DELETE"
        );
        let deletes = deletes_until(&server, "/whip/recurso", Duration::from_secs(12)).await;
        assert!(
            deletes.iter().any(|p| p == "/whip/recurso"),
            "o recurso não recebeu DELETE"
        );
        assert!(
            no_new_ffmpeg_child(&baseline, Duration::from_secs(12)).await,
            "sobrou um FFmpeg filho"
        );
        assert_eq!(hook_owner(), None, "o gancho de som ficou instalado");
        assert!(
            the_tap_is_free(Duration::from_secs(12)).await,
            "a torneira ficou presa"
        );
    }

    /// A resposta guardada do servidor de teste local, para a oferta dada: os `mid` da oferta e
    /// o candidato num endereço onde ninguém escuta.
    fn stored_answer_for(offer: &str, dead_port: u16) -> String {
        const STORED: &str = include_str!(
            "../../../../../crates/live-publish/src/testdata/mediamtx-1.21.4-answer.sdp"
        );
        let mids = |sdp: &str| -> Vec<String> {
            sdp.lines()
                .filter_map(|l| l.trim_end().strip_prefix("a=mid:"))
                .map(str::to_owned)
                .collect()
        };
        let wanted = mids(offer);
        let mut next = wanted.iter();
        let mut out = String::new();
        for line in STORED.lines().map(str::trim_end) {
            if line.starts_with("a=group:BUNDLE") {
                out.push_str("a=group:BUNDLE ");
                out.push_str(&wanted.join(" "));
            } else if line.starts_with("a=mid:") {
                out.push_str("a=mid:");
                out.push_str(next.next().map_or("", String::as_str));
            } else if line.starts_with("a=candidate:") {
                out.push_str(&line.replace(" 8189 ", &format!(" {dead_port} ")));
            } else {
                out.push_str(line);
            }
            out.push_str("\r\n");
        }
        out
    }

    /// Com um FFmpeg de verdade e um servidor que aceita a oferta mas nunca deixa a mídia
    /// chegar: a transmissão acaba sozinha no prazo da primeira conexão.
    #[tokio::test]
    #[ignore]
    async fn a_pipeline_that_never_connects_ends_by_itself() {
        let _tap = crate::live::TAP_TEST_LOCK.lock().await;
        crate::live::tap().reset_session();
        let baseline = ffmpeg_children();
        // Uma porta UDP que acabou de ser solta: ninguém escuta nela.
        let dead_port = {
            let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
            socket.local_addr().unwrap().port()
        };
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/whip"))
            .respond_with(move |request: &wiremock::Request| {
                let offer = String::from_utf8_lossy(&request.body).into_owned();
                ResponseTemplate::new(201)
                    .insert_header("Location", "/whip/recurso")
                    .set_body_string(stored_answer_for(&offer, dead_port))
            })
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path("/whip/recurso"))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;
        let config = real_config(format!("{}/whip", server.uri()), Duration::from_secs(1));
        let pipeline = Pipeline::start(config, Cancel::default())
            .await
            .unwrap_or_else(|e| panic!("a partida falhou: {e}"));
        // A busca de filhos enxerga o FFmpeg desta transmissão: sem isso, o "nenhum sobrou"
        // abaixo valeria por nada.
        assert!(
            ffmpeg_children().iter().any(|pid| !baseline.contains(pid)),
            "a busca não achou o FFmpeg filho"
        );
        let mut ended = None;
        let arrived = wait_for(Duration::from_secs(3), || {
            while let Some(event) = pipeline.try_event() {
                match event {
                    PipelineEvent::Ended(end) => {
                        ended = Some(end);
                        return true;
                    }
                    PipelineEvent::Connected => panic!("conectou a um endereço morto"),
                    _ => {}
                }
            }
            false
        })
        .await;
        assert!(arrived, "a transmissão não acabou sozinha");
        assert_eq!(ended, Some(PipelineEnd::NeverConnected));
        // O FFmpeg foi parado pela própria thread, antes de qualquer `stop`.
        assert!(
            no_new_ffmpeg_child(&baseline, Duration::from_secs(12)).await,
            "sobrou um FFmpeg filho"
        );
        // O `stop` depois do fim ainda apaga o recurso (`expect(1)` acima).
        pipeline.stop().await;
    }

    /// Um servidor de teste que aceita a oferta com a resposta guardada, dá `resource` como
    /// recurso e aceita o DELETE dele.
    async fn accepting_whip_server(resource: &'static str, dead_port: u16) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/whip"))
            .respond_with(move |request: &wiremock::Request| {
                let offer = String::from_utf8_lossy(&request.body).into_owned();
                ResponseTemplate::new(201)
                    .insert_header("Location", resource)
                    .set_body_string(stored_answer_for(&offer, dead_port))
            })
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path(resource))
            .respond_with(ResponseTemplate::new(204))
            .mount(&server)
            .await;
        server
    }

    /// Os DELETE que o servidor recebeu até agora.
    async fn deletes_on(server: &MockServer) -> Vec<String> {
        server
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.method.as_str() == "DELETE")
            .map(|r| r.url.path().to_owned())
            .collect()
    }

    /// Uma porta UDP que acabou de ser solta: ninguém escuta nela.
    fn dead_udp_port() -> u16 {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.local_addr().unwrap().port()
    }

    /// Com um FFmpeg de verdade: uma troca que o servidor novo recusa volta o erro e deixa a
    /// transmissão como estava.
    #[tokio::test]
    #[ignore]
    async fn a_refused_swap_leaves_the_broadcast_as_it_was() {
        let _tap = crate::live::TAP_TEST_LOCK.lock().await;
        crate::live::tap().reset_session();
        let baseline = ffmpeg_children();
        let first = accepting_whip_server("/whip/antigo", dead_udp_port()).await;
        let refusing = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/whip"))
            .respond_with(ResponseTemplate::new(403))
            .mount(&refusing)
            .await;
        let config = real_config(format!("{}/whip", first.uri()), Duration::from_secs(60));
        let mut pipeline = Pipeline::start(config, Cancel::default())
            .await
            .unwrap_or_else(|e| panic!("a partida falhou: {e}"));
        let encoder: Vec<_> = ffmpeg_children()
            .into_iter()
            .filter(|pid| !baseline.contains(pid))
            .collect();
        assert_eq!(encoder.len(), 1, "esperava um FFmpeg filho: {encoder:?}");

        let result = pipeline
            .swap_publisher(&format!("{}/whip", refusing.uri()), None)
            .await;
        assert_eq!(result, Err(PipelineError::Whip(WhipError::Status(403))));

        // Nenhum fim chega em 1 s.
        let mut ended = false;
        wait_for(Duration::from_secs(1), || {
            while let Some(event) = pipeline.try_event() {
                ended |= matches!(event, PipelineEvent::Ended(_));
            }
            ended
        })
        .await;
        assert!(!ended, "a transmissão acabou depois de uma troca recusada");
        assert_eq!(deletes_on(&first).await, Vec::<String>::new());
        let after: Vec<_> = ffmpeg_children()
            .into_iter()
            .filter(|pid| !baseline.contains(pid))
            .collect();
        assert_eq!(after, encoder, "o FFmpeg filho mudou");

        // O recurso antigo continua o da transmissão: parar o apaga.
        pipeline.stop().await;
        assert_eq!(deletes_on(&first).await, vec!["/whip/antigo".to_owned()]);
        assert!(
            no_new_ffmpeg_child(&baseline, Duration::from_secs(12)).await,
            "sobrou um FFmpeg filho"
        );
    }

    /// Com um FFmpeg de verdade: o POST da troca é aceito com um recurso novo e uma resposta com
    /// que o publicador novo não inicia. A troca volta o erro, o recurso novo é apagado e o
    /// antigo não, a transmissão segue com o publicador antigo, e a parada apaga o recurso
    /// antigo.
    #[tokio::test]
    #[ignore]
    async fn a_swap_whose_answer_does_not_start_keeps_the_old_publisher() {
        let _tap = crate::live::TAP_TEST_LOCK.lock().await;
        crate::live::tap().reset_session();
        let baseline = ffmpeg_children();
        let first = accepting_whip_server("/whip/antigo", dead_udp_port()).await;
        let second = MockServer::start().await;
        for (offer, resource) in [("/whip", "/whip/novo"), ("/sentinela", "/whip/sentinela")] {
            Mock::given(method("POST"))
                .and(path(offer))
                .respond_with(unstartable(resource))
                .mount(&second)
                .await;
        }
        Mock::given(method("DELETE"))
            .respond_with(ResponseTemplate::new(204))
            .mount(&second)
            .await;
        let config = real_config(format!("{}/whip", first.uri()), Duration::from_secs(60));
        let mut pipeline = Pipeline::start(config, Cancel::default())
            .await
            .unwrap_or_else(|e| panic!("a partida falhou: {e}"));
        let encoder: Vec<_> = ffmpeg_children()
            .into_iter()
            .filter(|pid| !baseline.contains(pid))
            .collect();
        assert_eq!(encoder.len(), 1, "esperava um FFmpeg filho: {encoder:?}");

        let result = pipeline
            .swap_publisher(&format!("{}/whip", second.uri()), None)
            .await;
        assert!(
            matches!(result, Err(PipelineError::Publish(_))),
            "{result:?}"
        );
        let got = deletes_until(&second, "/whip/novo", Duration::from_secs(5)).await;
        assert!(
            got.iter().any(|p| p == "/whip/novo"),
            "o recurso novo não foi apagado"
        );
        // Sentinela: a thread só responde a uma segunda troca depois de terminar a volta que
        // seguiu a primeira, a volta em que um fim seria contado. Acabada a transmissão, a
        // resposta seria `Ended`.
        let sentinel = pipeline
            .swap_publisher(&format!("{}/sentinela", second.uri()), None)
            .await;
        assert!(
            matches!(sentinel, Err(PipelineError::Publish(_))),
            "a transmissão acabou depois da troca que não iniciou: {sentinel:?}"
        );
        while let Some(event) = pipeline.try_event() {
            assert!(!matches!(event, PipelineEvent::Ended(_)), "{event:?}");
        }
        assert!(
            deletes_on(&first).await.is_empty(),
            "a troca que não iniciou apagou o recurso antigo"
        );
        let after: Vec<_> = ffmpeg_children()
            .into_iter()
            .filter(|pid| !baseline.contains(pid))
            .collect();
        assert_eq!(after, encoder, "o FFmpeg filho mudou");

        // O recurso antigo continua o da transmissão: parar o apaga.
        pipeline.stop().await;
        let old = deletes_on(&first).await;
        assert!(
            old.len() == 1 && old[0] == "/whip/antigo",
            "a parada não apagou o recurso antigo uma vez só"
        );
        let new = deletes_on(&second).await;
        assert_eq!(
            new.iter().filter(|p| *p == "/whip/novo").count(),
            1,
            "o recurso novo foi apagado mais de uma vez"
        );
        assert!(
            no_new_ffmpeg_child(&baseline, Duration::from_secs(12)).await,
            "sobrou um FFmpeg filho"
        );
    }

    /// Com um FFmpeg de verdade: a subida entrega à entrada RTP o tempo zero do alimentador como
    /// origem do tempo de mídia. Sem ela, o publicador carimbaria os pacotes pela hora em que
    /// chegam, e nada mais falharia.
    #[tokio::test]
    #[ignore]
    async fn the_bring_up_gives_the_feeder_time_zero_to_the_intake() {
        let _tap = crate::live::TAP_TEST_LOCK.lock().await;
        crate::live::tap().reset_session();
        let baseline = ffmpeg_children();
        let checked = blocking(|| {
            let (intake, feeder) = spin_up(ffmpeg_bin(), FeedParams::recommended())?;
            let same = intake.media_origin_instant() == Some(feeder.time_zero());
            feeder.stop();
            drop(intake);
            Ok::<bool, PipelineError>(same)
        })
        .await;
        assert_eq!(
            checked,
            Some(Ok(true)),
            "a origem do tempo de mídia não é o tempo zero do alimentador"
        );
        assert!(
            no_new_ffmpeg_child(&baseline, Duration::from_secs(12)).await,
            "sobrou um FFmpeg filho"
        );
    }

    /// Com um FFmpeg de verdade: uma troca aceita apaga o recurso antigo, mantém o codificador e
    /// passa o recurso novo para a parada.
    #[tokio::test]
    #[ignore]
    async fn an_accepted_swap_deletes_the_old_resource_and_keeps_the_encoder() {
        let _tap = crate::live::TAP_TEST_LOCK.lock().await;
        crate::live::tap().reset_session();
        let baseline = ffmpeg_children();
        let first = accepting_whip_server("/whip/antigo", dead_udp_port()).await;
        let second = accepting_whip_server("/whip/novo", dead_udp_port()).await;
        let config = real_config(format!("{}/whip", first.uri()), Duration::from_secs(60));
        let mut pipeline = Pipeline::start(config, Cancel::default())
            .await
            .unwrap_or_else(|e| panic!("a partida falhou: {e}"));
        let encoder: Vec<_> = ffmpeg_children()
            .into_iter()
            .filter(|pid| !baseline.contains(pid))
            .collect();
        assert_eq!(encoder.len(), 1, "esperava um FFmpeg filho: {encoder:?}");

        let result = pipeline
            .swap_publisher(&format!("{}/whip", second.uri()), None)
            .await;
        assert_eq!(result, Ok(()));

        let end = tokio::time::Instant::now() + Duration::from_secs(5);
        while deletes_on(&first).await.is_empty() && tokio::time::Instant::now() < end {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(
            deletes_on(&first).await,
            vec!["/whip/antigo".to_owned()],
            "o recurso antigo não foi apagado, ou foi apagado mais de uma vez"
        );
        let after: Vec<_> = ffmpeg_children()
            .into_iter()
            .filter(|pid| !baseline.contains(pid))
            .collect();
        assert_eq!(after, encoder, "o FFmpeg filho mudou");
        assert_eq!(deletes_on(&second).await, Vec::<String>::new());
        while let Some(event) = pipeline.try_event() {
            assert!(!matches!(event, PipelineEvent::Ended(_)), "{event:?}");
        }

        pipeline.stop().await;
        assert_eq!(deletes_on(&second).await, vec!["/whip/novo".to_owned()]);
        assert_eq!(deletes_on(&first).await, vec!["/whip/antigo".to_owned()]);
        assert!(
            no_new_ffmpeg_child(&baseline, Duration::from_secs(12)).await,
            "sobrou um FFmpeg filho"
        );
    }

    #[test]
    fn pipeline_errors_carry_no_url() {
        for e in [
            PipelineError::Whip(WhipError::Status(403)),
            PipelineError::BadUrl,
        ] {
            for text in [format!("{e}"), format!("{e:?}")] {
                assert!(!text.contains("http"), "{text}");
            }
        }
    }
}
