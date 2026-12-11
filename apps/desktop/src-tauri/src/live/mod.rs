//! Transmissão ao vivo do jogo, lado do app: guarda a torneira de quadros única
//! do processo e os pontos por onde o resto do app a alimenta e a zera.
//! A torneira é uma só porque o jogo é apresentado por dois caminhos (a bomba de
//! vídeo e o `poll_frame`) e os dois precisam enxergar a mesma marca de placa de vídeo.

pub mod api;
pub mod commands;
pub mod dev;
pub mod machine;
pub(crate) mod notice;
pub mod pipeline;
pub mod session;
pub mod whip;

use std::sync::OnceLock;

use live_feed::FrameTap;

static TAP: OnceLock<FrameTap> = OnceLock::new();

/// Os testes que mexem na torneira única do app (a marca de placa de vídeo, a captura)
/// seguram esta trava para não se atropelarem. É do `tokio` porque fica segura através
/// de `.await`.
#[cfg(test)]
pub(crate) static TAP_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A torneira do app. Uma só, para os dois pontos de captura.
pub fn tap() -> &'static FrameTap {
    TAP.get_or_init(FrameTap::new)
}

/// Chamado nos pontos de captura, na thread que apresenta o jogo.
pub fn offer_frame(frame: &domain::frame_source::Frame) {
    tap().offer(frame);
}

/// O que sobra a fazer, com ou sem transmissão: encerra a transmissão de desenvolvimento, se
/// houver, e zera a marca de placa de vídeo. Um quadro de placa de vídeo do jogo antigo que
/// chegue depois liga a marca de novo; ela se desfaz sozinha depois de
/// `live_feed::GPU_MARK_HEAL_FRAMES` quadros de CPU seguidos do jogo seguinte (cerca de 1,5 s
/// a 60 quadros por segundo).
async fn reset_local() {
    dev::stop_if_running().await;
    tap().reset_session();
}

/// Um jogo está sendo descarregado: encerra a transmissão no ar (volta depois de o `live/end`
/// ter sido tentado e a mídia parada), se o serviço existe, e então zera o resto.
pub async fn on_game_unloaded(app: &tauri::AppHandle) {
    if let Some(service) = commands::service_of(app) {
        service.game_unloaded().await;
    }
    reset_local().await;
}

/// A conta mudou (conexão ou desconexão): relê os fatos da transmissão em segundo plano. Não
/// espera, e não faz nada sem o serviço.
pub fn notify_account_changed(app: &tauri::AppHandle) {
    refresh_in_background(app);
}

/// As preferências do Meu Log mudaram e duas delas, o check-in automático e a visibilidade,
/// entram no portão da transmissão: relê os fatos em segundo plano, como `notify_account_changed`. Sem isto, o
/// cartão continuaria mostrando o bloqueio (ou o botão) de antes da mudança até o painel abrir
/// de novo.
pub fn notify_gamelog_prefs_changed(app: &tauri::AppHandle) {
    refresh_in_background(app);
}

/// A janela foi para a bandeja (`true`) ou voltou (`false`). Não espera, e não faz nada sem o
/// serviço.
pub fn notify_background(app: &tauri::AppHandle, hidden: bool) {
    if let Some(service) = commands::service_of(app) {
        service.set_background(hidden);
    }
}

/// Relê os fatos do serviço numa tarefa própria. Não espera, e não faz nada sem o serviço.
fn refresh_in_background(app: &tauri::AppHandle) {
    if let Some(service) = commands::service_of(app) {
        tauri::async_runtime::spawn(async move {
            service.refresh().await;
        });
    }
}

/// O app está fechando. Como `on_game_unloaded`, mas o `live/end` tem o orçamento curto de saída
/// e o DELETE do recurso de mídia é esperado, porque depois disto o processo acaba. Quem chama
/// põe um teto em volta.
pub async fn on_app_exit(app: &tauri::AppHandle) {
    if let Some(service) = commands::service_of(app) {
        service.app_exiting().await;
    }
    reset_local().await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::frame_source::{
        DmabufPlaneInfo, Frame, FrameMetadata, FrameOrigin, GpuTextureHandle,
    };

    struct FakeGpu;

    impl GpuTextureHandle for FakeGpu {
        fn slot(&self) -> u32 {
            0
        }
        fn take_plane(&self) -> Option<DmabufPlaneInfo> {
            None
        }
    }

    #[tokio::test]
    async fn the_app_has_one_tap_and_unloading_resets_it() {
        let _tap = TAP_TEST_LOCK.lock().await;
        tap().reset_session();
        let frame = Frame {
            origin: FrameOrigin::HardwareTexture(Box::new(FakeGpu)),
            metadata: FrameMetadata {
                native_width: 640,
                native_height: 480,
                aspect_ratio: 4.0 / 3.0,
                rotation_degrees: 0,
            },
        };
        assert!(!tap().gpu_session());
        offer_frame(&frame);
        assert!(tap().gpu_session());
        assert!(
            tap().gpu_session(),
            "a segunda chamada de tap() é o mesmo objeto"
        );
        assert!(std::ptr::eq(tap(), tap()));

        reset_local().await;
        assert!(!tap().gpu_session());
    }
}
