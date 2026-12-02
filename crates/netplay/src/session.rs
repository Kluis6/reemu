//! Sessão de netplay. A máquina de estados completa entra em uma tarefa posterior.

/// Papel do peer na sessão.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Role {
    Host,
    Guest,
}

/// Motivo do encerramento da sessão.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum EndReason {
    LocalLeft,
    PeerLeft,
    PeerLost,
    Desync,
    Incompatible,
    Error,
}
