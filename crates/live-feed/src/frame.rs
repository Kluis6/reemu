//! O quadro de CPU copiado no ponto de captura.
//!
//! Guarda os bytes ainda no formato do core: a conversão, a rotação e o encaixe
//! acontecem depois, nas threads do alimentador, para a thread do jogo só copiar.

use domain::frame_source::SoftwarePixelFormat;

/// Os bytes de um quadro de CPU, copiados no ponto de captura, ainda no formato do core.
pub struct CapturedFrame {
    /// Bytes do quadro, com `pitch` bytes por linha.
    pub data: Vec<u8>,
    /// Largura em pixels, antes de girar.
    pub width: u32,
    /// Altura em pixels, antes de girar.
    pub height: u32,
    /// Bytes por linha em `data`.
    pub pitch: u32,
    /// Formato dos pixels em `data`.
    pub format: SoftwarePixelFormat,
    /// Proporção de exibição declarada pelo core (pode vir zerada ou inválida).
    pub aspect_ratio: f32,
    /// Rotação pedida pelo core: 0, 90, 180 ou 270 graus.
    pub rotation_degrees: u16,
    /// Quadro grande, amostrado a 30 por segundo na captura: não entra em mistura.
    pub single: bool,
}
