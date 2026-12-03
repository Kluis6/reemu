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

/// Tempo sem confirmação após o qual a sessão é marcada como instável, em microssegundos.
pub const UNSTABLE_AFTER_US: u64 = 5_000_000;

/// Tempo sem confirmação após o qual o peer é desconectado, em microssegundos.
pub const DISCONNECT_AFTER_US: u64 = 15_000_000;

/// Quantidade máxima de resincronizações por minuto antes de encerrar a sessão.
pub const MAX_RESYNCS_PER_MINUTE: u32 = 3;

pub mod checksum;
pub mod delay;
pub mod drift;
pub mod handshake;
pub mod input;
pub mod proto;
pub mod ring;
pub mod session;

pub use session::{Action, Config, EndReason, Notice, Role, Session, State, Stats};
