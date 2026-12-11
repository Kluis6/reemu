//! Os tipos públicos do assento (opções, eventos, motivos de fim, contadores) e a ligação entre um
//! handle ([`crate::SeatHost`], [`crate::SeatGuest`]) e a task que conduz o assento.
//!
//! O handle fala com a task por três canais: os comandos (estado novo do controle, fechar) vão
//! por um `mpsc` sem limite, para que cada `send` vire uma mensagem e nada seja fundido no
//! caminho; os eventos voltam por outro `mpsc`; os contadores ficam num `watch`, que o handle lê
//! quando quiser.
//!
//! O fim pedido por este lado tem duas metades. A marca de fim ([`EndMark`]) é ligada na hora,
//! por `close()` ou pelo `drop` do handle, e quem a confere para sem esperar a task: o leitor do
//! controle do host ([`crate::PadReader`]) passa a ver `None`, e o remetente do convidado
//! ([`crate::PadSender`]) deixa de mandar. Depois vai o pedido à task, `Command::Close`, também
//! no `drop`: o remetente clonado segura o canal de comandos aberto, então o fim do canal não
//! pode ser o sinal de handle largado, e um clone vivo nunca segura o assento.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use crate::pad::PadState;

/// Rótulo do data channel do controle. Um canal com outro rótulo é ignorado.
pub const PAD_CHANNEL_LABEL: &str = "pad";

/// Prazos e limites de um assento.
///
/// Um prazo zero fecha o assento na primeira volta da task depois de começar a contar; um prazo
/// grande demais para o relógio (como `Duration::MAX`) nunca vence.
#[derive(Debug, Clone)]
pub struct SeatOptions {
    /// Prazo, desde a chamada de `accept` (host) ou de `start` (convidado), para o canal `pad`
    /// abrir. Vencido, o assento fecha com [`CloseReason::ConnectTimeout`]. Acima de uns 18,75 s,
    /// uma oferta que ninguém responde acaba antes como [`CloseReason::PeerClosed`] (o ICE
    /// desiste e fica `Disconnected`).
    pub connect_timeout: Duration,
    /// No host: quanto tempo sem nenhuma mensagem no canal `pad` fecha o assento
    /// ([`CloseReason::Silent`]). Conta da conexão, e toda mensagem do canal recomeça a conta,
    /// até a atrasada, a ilegível e a que passa do teto de taxa.
    pub silence_timeout: Duration,
    /// No convidado: com o controle parado, de quanto em quanto tempo o estado atual sai de novo.
    /// Abaixo de 20 ms vale 20 ms (com zero, o estado sairia a cada volta do relógio).
    pub keepalive: Duration,
    /// Teto de duração do assento, desde a conexão ([`CloseReason::MaxDuration`]).
    pub max_duration: Duration,
    /// No host: teto de mensagens por segundo no canal `pad`, conferido antes da leitura. O
    /// balde guarda meio segundo de mensagens; o que passa do teto conta em
    /// [`SeatStats::rate_dropped`] e não é lido. Zero descarta toda mensagem pelo teto, e cada
    /// uma ainda recomeça a conta do silêncio: o assento fica aberto sem nunca aplicar o
    /// controle. Não passe zero.
    pub max_rate: u32,
    /// Prazo de cada pedido ao servidor TURN (resolução, alocação, Refresh, ChannelBind).
    pub turn_timeout: Duration,
    /// Intervalo entre as religações dos canais TURN (abaixo dos 5 minutos da permissão).
    pub rebind_every: Duration,
    /// No host: quanto tempo depois da última mensagem aceita o controle deixa de valer, com o
    /// assento ainda aberto (`latest_pad()` e [`crate::PadReader::latest`] devolvem `None`); 500
    /// ms por padrão. O keepalive do convidado leva o estado atual com sequência nova e é aceito,
    /// então um botão segurado continua valendo; uma rede parada não deixa o último estado
    /// aplicado até o silêncio fechar o assento, e a próxima mensagem aceita volta a valer. A
    /// idade é conferida a cada leitura, sem relógio na task. Zero: o controle nunca vale (toda
    /// leitura acha o estado velho); um valor grande demais para o relógio nunca envelhece.
    pub stale_after: Duration,
}

impl Default for SeatOptions {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(15),
            silence_timeout: Duration::from_secs(10),
            keepalive: Duration::from_millis(100),
            max_duration: Duration::from_secs(4 * 60 * 60),
            max_rate: 250,
            turn_timeout: Duration::from_secs(5),
            rebind_every: Duration::from_secs(4 * 60),
            stale_after: Duration::from_millis(500),
        }
    }
}

/// O que acontece com um assento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeatEvent {
    /// O canal `pad` abriu: daqui em diante o controle passa.
    Connected,
    /// O assento acabou. É sempre o último evento.
    Closed(CloseReason),
}

/// Por que um assento acabou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseReason {
    /// O canal `pad` não abriu dentro de `connect_timeout`.
    ConnectTimeout,
    /// O host ficou `silence_timeout` sem mensagem no canal `pad`.
    Silent,
    /// O assento chegou a `max_duration`.
    MaxDuration,
    /// A alocação TURN deste lado parou (manutenção falhou ou o socket parou de receber).
    RelayLost,
    /// A outra ponta encerrou a conexão, ou a conexão WebRTC falhou.
    PeerClosed,
    /// Este lado fechou: `close()` ou o handle largado.
    Local,
}

/// Contadores de um assento.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SeatStats {
    /// Host: mensagens que chegaram no canal `pad`.
    pub received: u64,
    /// Host: mensagens aplicadas (lidas e mais novas que a última aplicada).
    pub accepted: u64,
    /// Host: mensagens lidas, mas com sequência velha (atrasadas ou repetidas).
    pub stale: u64,
    /// Host: mensagens recusadas pelo teto de taxa.
    pub rate_dropped: u64,
    /// Host: mensagens que não são do formato v2.
    pub malformed: u64,
    /// Convidado: mensagens mandadas.
    pub sent: u64,
}

/// O que um handle pede à task do assento.
pub(crate) enum Command {
    /// Estado novo do controle (só o convidado manda).
    Pad(PadState),
    /// Fechar o assento.
    Close,
}

/// O último estado do controle aceito pelo host e quando ele foi aceito, no `watch` que o leitor
/// lê. O relógio é o do tokio, para um teste com o tempo parado (`tokio::time::pause`) valer.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Applied {
    pub(crate) pad: PadState,
    pub(crate) at: Instant,
}

/// A marca de fim do lado do handle: ligada por `close()` ou pelo `drop` do handle antes de o
/// pedido chegar à task, e conferida a cada chamada pelo leitor e pelo remetente clonados. Só
/// guarda um `Arc`: um clone não segura nada vivo.
#[derive(Debug, Clone, Default)]
pub(crate) struct EndMark(Arc<AtomicBool>);

impl EndMark {
    fn set(&self) {
        self.0.store(true, Ordering::Release);
    }

    /// Este lado já pediu o fim.
    pub(crate) fn is_set(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// A ponta do handle na ligação com a task do assento. Nunca é clonada: largá-la é largar o
/// handle, e isso fecha o assento ([`Drop`]).
pub(crate) struct SeatLink {
    commands: mpsc::UnboundedSender<Command>,
    events: mpsc::UnboundedReceiver<SeatEvent>,
    stats: watch::Receiver<SeatStats>,
    ended: EndMark,
}

/// A ponta da task na ligação com o handle.
pub(crate) struct DriverLink {
    pub(crate) commands: mpsc::UnboundedReceiver<Command>,
    pub(crate) events: mpsc::UnboundedSender<SeatEvent>,
    pub(crate) stats: watch::Sender<SeatStats>,
}

/// Cria as duas pontas da ligação entre um handle e a task do assento.
pub(crate) fn link() -> (SeatLink, DriverLink) {
    let (comandos, pedidos) = mpsc::unbounded_channel();
    let (avisos, eventos) = mpsc::unbounded_channel();
    let (contadores, leitura) = watch::channel(SeatStats::default());
    let handle = SeatLink {
        commands: comandos,
        events: eventos,
        stats: leitura,
        ended: EndMark::default(),
    };
    let task = DriverLink {
        commands: pedidos,
        events: avisos,
        stats: contadores,
    };
    (handle, task)
}

impl SeatLink {
    /// O próximo evento; `None` depois do `Closed`, quando a task já acabou.
    pub(crate) async fn next_event(&mut self) -> Option<SeatEvent> {
        self.events.recv().await
    }

    /// Os contadores agora (os últimos, depois que a task acaba).
    pub(crate) fn stats(&self) -> SeatStats {
        *self.stats.borrow()
    }

    /// Liga a marca de fim e só depois pede o fim à task: quem confere a marca para na hora, e o
    /// `Closed` vem da task. Depois que ela acabou, o pedido não faz nada.
    pub(crate) fn close(&self) {
        self.ended.set();
        let _ = self.commands.send(Command::Close);
    }

    /// Um remetente de comandos e a marca de fim, para um [`crate::PadSender`].
    pub(crate) fn sender_parts(&self) -> (mpsc::UnboundedSender<Command>, EndMark) {
        (self.commands.clone(), self.ended.clone())
    }

    /// A marca de fim, para um [`crate::PadReader`].
    pub(crate) fn end_mark(&self) -> EndMark {
        self.ended.clone()
    }
}

impl Drop for SeatLink {
    /// O handle largado fecha o assento como `close()`. O pedido vai explícito porque um
    /// [`crate::PadSender`] clonado segura o canal de comandos aberto.
    fn drop(&mut self) {
        self.close();
    }
}
