//! Os tipos públicos do assento (opções, eventos, motivos de fim, contadores) e a ligação entre um
//! handle ([`crate::SeatHost`], [`crate::SeatGuest`]) e a task que conduz o assento.
//!
//! O handle fala com a task por três canais: os comandos (estado novo do controle, fechar) vão
//! por um `mpsc` sem limite, para que cada `send` vire uma mensagem e nada seja fundido no
//! caminho; os eventos voltam por outro `mpsc`; os contadores ficam num `watch`, que o handle lê
//! quando quiser. Largar o handle fecha o canal de comandos, e a task fecha o assento como se
//! tivesse recebido `close()`.

use std::time::Duration;

use tokio::sync::{mpsc, watch};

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
    /// abrir. Vencido, o assento fecha com [`CloseReason::ConnectTimeout`].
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
    /// [`SeatStats::rate_dropped`] e não é lido.
    pub max_rate: u32,
    /// Prazo de cada pedido ao servidor TURN (resolução, alocação, Refresh, ChannelBind).
    pub turn_timeout: Duration,
    /// Intervalo entre as religações dos canais TURN (abaixo dos 5 minutos da permissão).
    pub rebind_every: Duration,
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

/// A ponta do handle na ligação com a task do assento.
pub(crate) struct SeatLink {
    commands: mpsc::UnboundedSender<Command>,
    events: mpsc::UnboundedReceiver<SeatEvent>,
    stats: watch::Receiver<SeatStats>,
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

    /// Manda um comando à task; depois que ela acabou, não faz nada.
    pub(crate) fn command(&self, command: Command) {
        let _ = self.commands.send(command);
    }
}
