//! Etapa em que o laço do `reemu-core-host` está, para o diagnóstico do
//! fechamento. Quando o `Shutdown` chega e o filho não sai, o leitor do canal
//! registra no log onde o laço ficou preso (o app o mata depois de 3 s, e
//! sem isto o log não diz em que ponto). Custa uma escrita atômica por etapa.

use std::sync::atomic::{AtomicU8, Ordering};

/// Etapas do laço do filho e da desmontagem do core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Stage {
    /// Esperando ou tratando mensagem do app.
    Message = 0,
    /// `retro_run` e a leitura do quadro.
    RunFrame,
    /// OpenGL: esperando a GPU terminar o quadro (fence ou `glFinish`).
    GlSync,
    /// Mandando o quadro ou o áudio ao app.
    Send,
    /// Dormindo até o próximo quadro.
    Pace,
    /// `retro_unload_game`.
    UnloadGame,
    /// `context_destroy` do HW render.
    ContextDestroy,
    /// `retro_deinit`.
    Deinit,
    /// Soltando o contexto OpenGL e o anel (o `glFinish` antes de apagar).
    GlRelease,
    /// Desmontagem do core feita; saindo do processo.
    Exit,
}

static STAGE: AtomicU8 = AtomicU8::new(Stage::Message as u8);

/// Marca a etapa atual.
pub fn set(stage: Stage) {
    STAGE.store(stage as u8, Ordering::Relaxed);
}

/// Etapa atual, em texto para o log.
pub fn current() -> &'static str {
    match STAGE.load(Ordering::Relaxed) {
        0 => "esperando ou tratando mensagem",
        1 => "retro_run (rodando o quadro)",
        2 => "esperando a GPU terminar o quadro (OpenGL)",
        3 => "mandando quadro ou áudio ao app",
        4 => "esperando o próximo quadro",
        5 => "retro_unload_game",
        6 => "context_destroy",
        7 => "retro_deinit",
        8 => "soltando o contexto OpenGL e o anel",
        9 => "desmontagem feita, saindo",
        _ => "desconhecida",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_stage() {
        set(Stage::Deinit);
        assert_eq!(current(), "retro_deinit");
        set(Stage::Message);
        assert_eq!(current(), "esperando ou tratando mensagem");
    }
}
