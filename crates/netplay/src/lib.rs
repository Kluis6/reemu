//! Motor de netplay por rollback do ReEmu. Entra pacote e frame, sai ação;
//! quem faz I/O é o filho.
//!
//! Este crate não toca em socket, relógio de parede nem tokio: cada decisão é
//! função dos pacotes recebidos, do frame atual e das constantes abaixo, o que
//! permite testar o motor inteiro com entradas roteirizadas: a [`Session`]
//! compõe a fila, o anel, a deriva, o checksum, o handshake e o protocolo.

/// Número do frame lógico do emulador.
pub type Frame = u32;

/// Estado de um controle em um frame, empacotado em bits.
pub type Input = u32;

/// Versão do protocolo de rede; um peer com outra versão é recusado no handshake.
pub const PROTOCOL_VERSION: u8 = 1;

/// Portas de controle da sessão. Na v1 são duas: host e convidado.
pub const MAX_PORTS: usize = 2;

/// Quantidade de slots do anel de estados salvos.
pub const RING_SLOTS: usize = 16;

/// Maior rollback aceito, em frames.
pub const MAX_ROLLBACK: u32 = 8;

/// Maior número de inputs redundantes enviados num único pacote.
pub const MAX_REDUNDANCY: usize = 16;

/// Atraso de input máximo em ajuste manual; o automático vai até 3.
pub const MAX_INPUT_DELAY: u8 = 4;

/// Período, em frames, da checagem de checksum quando a RAM do sistema é conhecida.
pub const CHECKSUM_EVERY: Frame = 60;

/// Período, em frames, da checagem de checksum para estados grandes sem RAM do sistema.
pub const CHECKSUM_EVERY_LARGE: Frame = 300;

/// Tamanho, em bytes, a partir do qual o estado serializado passa a ser checado com menos frequência.
pub const LARGE_STATE_BYTES: usize = 2 * 1024 * 1024;

/// Tempo sem nenhum pacote do peer após o qual a sessão é marcada como instável, em microssegundos.
pub const UNSTABLE_AFTER_US: u64 = 5_000_000;

/// Tempo sem nenhum pacote do peer após o qual a partida encerra, em microssegundos.
pub const DISCONNECT_AFTER_US: u64 = 15_000_000;

/// A ressinc de número `MAX_RESYNCS_PER_MINUTE` dentro de 60 s encerra a
/// partida com `Desync`: cabem duas por minuto, e a terceira encerra. Os dois
/// lados contam: o convidado os estados que recebe, o host os pedidos que atende.
pub const MAX_RESYNCS_PER_MINUTE: u32 = 3;

/// Prazo para o estado da ressinc chegar ao convidado, contado do pedido, em
/// microssegundos. Passado o prazo, a partida encerra com erro.
pub const RESYNC_TIMEOUT_US: u64 = 10_000_000;

/// Teto da ROM transferida por oferta no handshake (64 MiB, D199 / seção 7.2).
pub const MAX_ROM_OFFER_BYTES: u64 = 64 * 1024 * 1024;

pub mod checksum;
pub mod delay;
pub mod drift;
pub mod handshake;
pub mod input;
pub mod proto;
pub mod ring;
pub mod session;

pub use session::{Action, Config, EndReason, ErrorKind, Notice, Role, Session, State, Stats};
