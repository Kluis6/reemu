//! Os quatro canais que ligam o motor de netplay a um transporte qualquer.
//!
//! O motor (crate `netplay`) não faz I/O: fala `Action::Send` e
//! `Action::SendControl` para fora e lê `receive` e `receive_control` de
//! dentro. [`Link`] é essa borda vista do filho: dois canais de datagramas sem
//! garantia (podem perder, duplicar ou chegar fora de ordem) e dois de controle
//! confiáveis e ordenados, com cada mensagem entregue inteira e uma vez só.
//! Quem alimenta os canais é o transporte: aqui o [`LoopbackLink`] (um
//! `UdpSocket` e um ARQ parar-e-esperar, para os testes de dois filhos e para
//! o modo de desenvolvimento no loopback de um PC); os links de rede local e
//! de internet chegam no PR 4, com o link QUIC do `netplay-transport`, que
//! devolve um [`Link`] com a mesma forma.
//!
//! Erros do transporte chegam por [`Link::errors`], um `Receiver<LinkError>`,
//! escolhido em vez de um `last_error()`: o filho já drena os canais a cada
//! frame e drena este junto, sem trava compartilhada, e um erro não some por
//! ter sido sobrescrito pelo seguinte. Mensagem de controle acima de
//! [`MAX_CONTROL_BYTES`] não sai e vira [`LinkError::Oversize`].
//!
//! Esta crate é só transporte (o código de conexão do modo manual fica no
//! app) e não depende de `tokio` nem do motor.

pub mod loopback;

pub use loopback::{BoundLoopback, LoopbackLink, ARQ_RESEND};

use std::sync::mpsc::{Receiver, Sender};

/// Os dois canais do motor (datagramas sem garantia; controle confiável e
/// ordenado), vistos do filho.
///
/// Fecho: [`Link::stop`] pede o fim e espera as threads do transporte
/// terminarem; antes de acabar, o controle que já estava na fila ainda sai e
/// espera o ack por até 500 ms, então o `stop` volta em pouco mais que isso.
/// Soltar qualquer um dos dois `Sender` de saída também encerra o transporte,
/// sem ninguém esperar as threads: soltar o `dgram_tx` (ou o `Link` inteiro)
/// dá ao controle na fila os mesmos 500 ms; soltar só o `ctrl_tx`, o tempo de
/// o controle que faltava ter ack.
pub struct Link {
    /// Datagramas para o par (`Action::Send`).
    pub dgram_tx: Sender<Vec<u8>>,
    /// Datagramas do par (`Session::receive`).
    pub dgram_rx: Receiver<Vec<u8>>,
    /// Mensagens de controle para o par (`Action::SendControl` já codificada).
    pub ctrl_tx: Sender<Vec<u8>>,
    /// Mensagens de controle do par, em ordem (`Session::receive_control`).
    pub ctrl_rx: Receiver<Vec<u8>>,
    /// Erros do transporte: mensagem grande demais, falha do socket.
    pub errors: Receiver<LinkError>,
    /// Encerra as threads do transporte e espera por elas (o controle na
    /// fila tem até 500 ms); depois dele os `Sender` falham.
    pub stop: Box<dyn FnOnce() + Send>,
}

/// Teto de uma mensagem de controle (o estado do frame 0 é a maior).
pub const MAX_CONTROL_BYTES: usize = 64 * 1024 * 1024;

/// Erro do transporte, entregue por [`Link::errors`] ou ao abrir o link.
#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    #[error("socket: {0}")]
    Io(#[from] std::io::Error),
    #[error("mensagem de controle de {0} bytes passa de 64 MiB")]
    Oversize(usize),
}
