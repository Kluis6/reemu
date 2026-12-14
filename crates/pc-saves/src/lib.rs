//! PC cloud saves for the Alvanista Companion (spec cloud-save-pc, D89-D103).
//! Pure engine: the Tauri crate hosts it and owns the window.

pub mod api;
pub mod detect;
pub mod engine;
pub mod manifest;
pub mod placeholders;
pub mod reconcile;
pub mod restore;
pub mod scan;
pub mod state;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("manifest: {0}")]
    Manifest(String),
    #[error("path: {0}")]
    Path(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("api {status}: {code}")]
    Api {
        status: u16,
        code: String,
        body: String,
    },
    #[error("network: {0}")]
    Network(String),
    #[error("state: {0}")]
    State(String),
}
