//! Alimentador da transmissão ao vivo: leva a imagem e o som do jogo até o FFmpeg.
//!
//! O caminho inteiro, em quatro passos:
//!
//! 1. A torneira de quadros copia os bytes do quadro de CPU no ponto em que o jogo
//!    é apresentado e entrega a cópia por um canal, sem nunca fazer a thread do jogo
//!    esperar. O som do jogo entra por um gancho que só copia amostras para um anel.
//! 2. O ritmo normaliza as duas fontes: a imagem vira RGBA 1280x720 a 30 quadros por
//!    segundo (o jogo é convertido, girado e encaixado com barras pretas) e o som
//!    vira blocos fixos de 20 ms. Cada escritor conta posição e nunca pula.
//! 3. O FFmpeg recebe imagem e som por portas locais, codifica (H.264 e Opus) e
//!    devolve RTP em portas locais.
//! 4. O publicador (`live-publish`) lê esse RTP e o envia ao servidor de mídia.
//!
//! Este arquivo guarda os valores fixos, os parâmetros e os erros da crate; cada
//! etapa mora no seu módulo.

use std::time::Duration;

mod audio;
mod encoder;
mod feeder;
mod fit;
mod frame;
mod pacer;
mod tap;

pub use audio::{audio_pair, AudioCounters, AudioInput, AudioPacer};
pub use encoder::{check_codecs, encoder_args, parse_encoders, CodecCheck};
pub use feeder::{FeedEnd, FeedEvent, FeedStats, Feeder, FeederConfig};
pub use fit::{blit_fit, fit_frame, fit_rect, Rect};
pub use frame::CapturedFrame;
pub use pacer::{average_into, PacerCounters, VideoPacer};
pub use tap::FrameTap;

/// Taxa do som que segue para o FFmpeg, em Hz.
pub const AUDIO_RATE: u32 = 48_000;
/// Quadros de áudio (um por canal) em cada bloco de 20 ms.
pub const AUDIO_CHUNK_FRAMES: usize = 960;
/// Quanto som o anel tenta manter guardado, em milissegundos.
pub const RING_TARGET_MS: u32 = 60;
/// Capacidade do anel de som, em milissegundos.
pub const RING_CAPACITY_MS: u32 = 120;
/// Correção máxima de ritmo do som para seguir o anel (1%).
pub const RATE_CORRECTION_MAX: f32 = 0.01;
/// Ganho da parte integral da correção de ritmo do som: quanto ela anda a cada bloco
/// por unidade de erro de enchimento do anel.
pub const RATE_INTEGRAL_GAIN: f32 = 1.0e-4;
/// Blocos de 20 ms em cada janela em que o som mede a taxa que o jogo entrega (2 s de agenda).
pub const RATE_WINDOW_CHUNKS: u32 = 100;
/// Desvio relativo, entre a taxa medida e a nominal, acima do qual a janela conta como fora.
pub const RATE_SNAP_THRESHOLD: f32 = 0.015;
/// Janelas seguidas, do mesmo lado, fora do limite para a taxa nominal ir até a medida.
pub const RATE_SNAP_WINDOWS: u32 = 3;
/// Blocos seguidos sem som novo que tornam a janela corrente não medida: não conta, e só
/// a segunda janela assim seguida zera a sequência de janelas fora do limite (uma sozinha, entre
/// janelas que valem, a deixa como está). Uma fonte que entrega som a cada quadro de jogo traz som novo a cada bloco ou a
/// cada dois; 60 ms sem nada é pausa, estado carregado ou travada, e o escritor que se atrasa
/// e recupera cai aqui também, porque os blocos da rajada de recuperação não veem som novo.
pub const RATE_STALL_CHUNKS: u32 = 3;
/// Quanto a taxa nominal pode se afastar da declarada (25%); além disso é avanço rápido ou
/// câmera lenta, não um core que declara errado, e o som continua descartando.
pub const RATE_NOMINAL_MAX_DEVIATION: f32 = 0.25;
/// Quantos quadros de imagem o atraso de vídeo segura.
pub const VIDEO_DELAY_SLOTS: usize = 1;
/// A partir deste número de pixels o quadro é "grande" e amostrado a 30 por segundo.
pub const LARGE_FRAME_PIXELS: u64 = 1280 * 720;
/// Quantos quadros de CPU seguidos, sem nenhum da placa de vídeo no meio, apagam a marca de
/// placa de vídeo da torneira. São cerca de 1,5 s de quadros a 60 por segundo e 1,8 s a 50:
/// longo o bastante para que um quadro de CPU avulso entre duas texturas nunca apague a marca, e
/// curto o bastante para que um quadro de placa de vídeo atrasado do jogo anterior, oferecido
/// depois do zerar, deixe de recusar o jogo seguinte antes que acabe a espera de 2 s do gatilho
/// de desenvolvimento.
pub const GPU_MARK_HEAL_FRAMES: u32 = 90;
/// Atraso acumulado além do qual o alimentador desiste de recuperar.
pub const BACKLOG_LIMIT: Duration = Duration::from_secs(2);
/// Prazo para o FFmpeg abrir as entradas depois de iniciado.
pub const ENCODER_START_DEADLINE: Duration = Duration::from_secs(10);

/// Parâmetros da transmissão.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeedParams {
    /// Largura do quadro de saída.
    pub width: u32,
    /// Altura do quadro de saída.
    pub height: u32,
    /// Quadros por segundo.
    pub fps: u32,
    /// Taxa do vídeo, em kbps.
    pub video_kbps: u32,
    /// Taxa do som, em kbps.
    pub audio_kbps: u32,
}

impl FeedParams {
    /// Os valores recomendados: 1280x720, 30 quadros por segundo, 2500 kbps de vídeo e 96 de som.
    pub const fn recommended() -> Self {
        Self {
            width: 1280,
            height: 720,
            fps: 30,
            video_kbps: 2500,
            audio_kbps: 96,
        }
    }
}

/// Falhas ao montar ou iniciar o alimentador.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FeedError {
    /// Nenhum FFmpeg utilizável foi encontrado.
    #[error("FFmpeg não encontrado")]
    NoEncoder,
    /// O FFmpeg existe, mas falta um dos codecs.
    #[error("o FFmpeg não tem libx264 ou libopus")]
    MissingCodecs { libx264: bool, libopus: bool },
    /// O sistema não conseguiu iniciar o processo.
    #[error("não foi possível iniciar o FFmpeg ({0:?})")]
    Spawn(std::io::ErrorKind),
    /// O FFmpeg não abriu as entradas dentro do prazo.
    #[error("o FFmpeg não abriu as entradas a tempo")]
    EncoderDidNotStart,
    /// O FFmpeg terminou logo depois de iniciado.
    #[error("o FFmpeg encerrou ao iniciar")]
    EncoderExited(Option<i32>),
    /// Outra transmissão já usa a captura.
    #[error("a captura já está em uso por outra transmissão")]
    Busy,
    /// O jogo apresenta pela GPU e não há quadro de CPU para copiar.
    #[error("o jogo desenha pela placa de vídeo")]
    GpuSession,
    /// A porta local do som não pôde ser aberta.
    #[error("porta local do som indisponível ({0:?})")]
    SoundPort(std::io::ErrorKind),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recommended_params_match_the_design() {
        let p = FeedParams::recommended();
        assert_eq!((p.width, p.height, p.fps), (1280, 720, 30));
        assert_eq!((p.video_kbps, p.audio_kbps), (2500, 96));
    }
}
