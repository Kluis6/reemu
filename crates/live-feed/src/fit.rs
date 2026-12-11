//! Encaixe do quadro do jogo no quadro fixo de saída.
//!
//! O jogo pode ter qualquer tamanho, proporção e rotação; a saída é sempre do mesmo
//! tamanho. Aqui o jogo é centralizado com barras pretas, sem esticar, por geometria
//! pura (sem GPU), para rodar nas threads do alimentador.

use crate::frame::CapturedFrame;
use domain::frame_source::{rotate_rgba, to_rgba8_into};

/// Maior lado aceito num quadro de entrada.
const MAX_SIDE: u32 = 8192;

/// Retângulo, em pixels, dentro do quadro de saída.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Onde o jogo cabe no quadro de saída. `src_w` e `src_h` são do quadro antes de girar.
/// Com saída de largura ou altura zero devolve o retângulo vazio `(0, 0, 0, 0)`.
pub fn fit_rect(
    src_w: u32,
    src_h: u32,
    aspect: f32,
    rotation: u16,
    out_w: u32,
    out_h: u32,
) -> Rect {
    if out_w == 0 || out_h == 0 {
        return Rect {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        };
    }
    let mut a = if aspect.is_finite() && aspect > 0.0 {
        aspect
    } else {
        src_w as f32 / src_h.max(1) as f32
    };
    if matches!(rotation, 90 | 270) {
        a = 1.0 / a;
    }
    let (ow, oh) = (out_w as f32, out_h as f32);
    let (w, h) = if a >= ow / oh {
        (out_w, (ow / a).round() as u32)
    } else {
        ((oh * a).round() as u32, out_h)
    };
    let w = w.clamp(1, out_w.max(1));
    let h = h.clamp(1, out_h.max(1));
    Rect {
        x: (out_w - w) / 2,
        y: (out_h - h) / 2,
        w,
        h,
    }
}

/// Preenche `dst` inteiro: preto opaco fora de `rect`, vizinho mais próximo dentro.
pub fn blit_fit(
    dst: &mut [u8],
    out_w: u32,
    out_h: u32,
    src: &[u8],
    src_w: u32,
    src_h: u32,
    rect: Rect,
) {
    for px in dst.chunks_exact_mut(4) {
        px.copy_from_slice(&[0, 0, 0, 255]);
    }
    if rect.w == 0 || rect.h == 0 || src_w == 0 || src_h == 0 {
        return;
    }
    let (ow, oh) = (out_w as usize, out_h as usize);
    for dy in 0..rect.h as usize {
        let oy = rect.y as usize + dy;
        if oy >= oh {
            break;
        }
        let sy = dy * src_h as usize / rect.h as usize;
        for dx in 0..rect.w as usize {
            let ox = rect.x as usize + dx;
            if ox >= ow {
                break;
            }
            let sx = dx * src_w as usize / rect.w as usize;
            let s = (sy * src_w as usize + sx) * 4;
            let d = (oy * ow + ox) * 4;
            if let (Some(sp), Some(dp)) = (src.get(s..s + 4), dst.get_mut(d..d + 4)) {
                dp.copy_from_slice(sp);
            }
        }
    }
}

/// Converte, gira e encaixa. `false`: quadro recusado, `dst` intocado.
pub fn fit_frame(
    dst: &mut Vec<u8>,
    scratch: &mut Vec<u8>,
    frame: &CapturedFrame,
    out_w: u32,
    out_h: u32,
) -> bool {
    let (w, h) = (frame.width, frame.height);
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || out_w == 0 || out_h == 0 {
        return false;
    }
    to_rgba8_into(scratch, &frame.data, w, h, frame.pitch, frame.format);
    let rect = fit_rect(
        w,
        h,
        frame.aspect_ratio,
        frame.rotation_degrees,
        out_w,
        out_h,
    );
    dst.resize(out_w as usize * out_h as usize * 4, 0);
    if matches!(frame.rotation_degrees, 90 | 180 | 270) {
        let (rotated, rw, rh) = rotate_rgba(std::mem::take(scratch), w, h, frame.rotation_degrees);
        blit_fit(dst, out_w, out_h, &rotated, rw, rh, rect);
        *scratch = rotated;
    } else {
        blit_fit(dst, out_w, out_h, scratch, w, h, rect);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::frame_source::SoftwarePixelFormat;

    const BLACK: [u8; 4] = [0, 0, 0, 255];

    fn px(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    fn frame(w: u32, h: u32, aspect: f32, rotation: u16, data: Vec<u8>) -> CapturedFrame {
        CapturedFrame {
            data,
            width: w,
            height: h,
            pitch: w * 4,
            format: SoftwarePixelFormat::Rgba8888,
            aspect_ratio: aspect,
            rotation_degrees: rotation,
            single: false,
        }
    }

    #[test]
    fn four_by_three_gets_side_bars() {
        assert_eq!(
            fit_rect(256, 224, 4.0 / 3.0, 0, 1280, 720),
            Rect {
                x: 160,
                y: 0,
                w: 960,
                h: 720
            }
        );
    }

    #[test]
    fn sixteen_by_nine_fills() {
        assert_eq!(
            fit_rect(1920, 1080, 16.0 / 9.0, 0, 1280, 720),
            Rect {
                x: 0,
                y: 0,
                w: 1280,
                h: 720
            }
        );
    }

    #[test]
    fn wider_than_the_frame_gets_top_bars() {
        assert_eq!(
            fit_rect(640, 320, 2.0, 0, 1280, 720),
            Rect {
                x: 0,
                y: 40,
                w: 1280,
                h: 640
            }
        );
    }

    #[test]
    fn quarter_turn_inverts_the_aspect() {
        let want = Rect {
            x: 370,
            y: 0,
            w: 540,
            h: 720,
        };
        assert_eq!(fit_rect(288, 224, 4.0 / 3.0, 90, 1280, 720), want);
        assert_eq!(fit_rect(288, 224, 4.0 / 3.0, 270, 1280, 720), want);
    }

    #[test]
    fn half_turn_keeps_the_aspect() {
        assert_eq!(
            fit_rect(256, 224, 4.0 / 3.0, 180, 1280, 720),
            Rect {
                x: 160,
                y: 0,
                w: 960,
                h: 720
            }
        );
    }

    #[test]
    fn missing_aspect_uses_the_pixels() {
        for aspect in [0.0, f32::NAN, -1.0] {
            assert_eq!(
                fit_rect(320, 240, aspect, 0, 1280, 720),
                Rect {
                    x: 160,
                    y: 0,
                    w: 960,
                    h: 720
                }
            );
        }
    }

    #[test]
    fn handhelds() {
        assert_eq!(
            fit_rect(240, 160, 1.5, 0, 1280, 720),
            Rect {
                x: 100,
                y: 0,
                w: 1080,
                h: 720
            }
        );
        assert_eq!(
            fit_rect(160, 144, 10.0 / 9.0, 0, 1280, 720),
            Rect {
                x: 240,
                y: 0,
                w: 800,
                h: 720
            }
        );
    }

    #[test]
    fn never_collapses_to_zero() {
        assert_eq!(
            fit_rect(1000, 1, 1000.0, 0, 8, 8),
            Rect {
                x: 0,
                y: 3,
                w: 8,
                h: 1
            }
        );
    }

    #[test]
    fn blit_scales_and_blacks_the_bars() {
        let red = [255, 0, 0, 255];
        let blue = [0, 0, 255, 255];
        let src: Vec<u8> = [red, blue].concat();
        let mut dst = vec![9u8; 8 * 2 * 4];
        blit_fit(
            &mut dst,
            8,
            2,
            &src,
            2,
            1,
            Rect {
                x: 2,
                y: 0,
                w: 4,
                h: 2,
            },
        );
        let want = [BLACK, BLACK, red, red, blue, blue, BLACK, BLACK];
        for y in 0..2 {
            for (x, c) in want.iter().enumerate() {
                assert_eq!(px(&dst, 8, x as u32, y), *c, "x={x} y={y}");
            }
        }
    }

    #[test]
    fn frame_lands_centered() {
        let f = frame(2, 2, 1.0, 0, vec![77; 2 * 2 * 4]);
        let (mut dst, mut scratch) = (Vec::new(), Vec::new());
        assert!(fit_frame(&mut dst, &mut scratch, &f, 4, 2));
        for y in 0..2 {
            for x in [1, 2] {
                let p = px(&dst, 4, x, y);
                assert_eq!(&p[..3], &[77, 77, 77]);
            }
            for x in [0, 3] {
                assert_eq!(px(&dst, 4, x, y), BLACK);
            }
        }
    }

    #[test]
    fn quarter_turn_swaps_the_shape() {
        let (red, blue) = ([255, 0, 0, 255], [0, 0, 255, 255]);
        // Quadro 2x1, vermelho à esquerda e azul à direita. Giro anti-horário de 90:
        // a coluna da direita sobe, então azul em cima. Em 270 a ordem é a oposta.
        for (rotation, top, bottom) in [(90, blue, red), (270, red, blue)] {
            let f = frame(2, 1, 2.0, rotation, [red, blue].concat());
            let (mut dst, mut scratch) = (Vec::new(), Vec::new());
            assert!(fit_frame(&mut dst, &mut scratch, &f, 4, 4));
            for y in 0..4 {
                let want = if y < 2 { top } else { bottom };
                for x in [1, 2] {
                    assert_eq!(px(&dst, 4, x, y), want, "rot={rotation} x={x} y={y}");
                }
                for x in [0, 3] {
                    assert_eq!(px(&dst, 4, x, y), BLACK, "rot={rotation} x={x} y={y}");
                }
            }
        }
    }

    #[test]
    fn absurd_frame_is_refused() {
        for (w, h) in [(0, 4), (4, 0), (8193, 4)] {
            let f = frame(w, h, 1.0, 0, vec![0; 16]);
            let (mut dst, mut scratch) = (vec![9u8; 5], Vec::new());
            assert!(!fit_frame(&mut dst, &mut scratch, &f, 4, 2));
            assert_eq!(dst, vec![9u8; 5]);
        }
    }

    #[test]
    fn short_data_does_not_panic() {
        let f = frame(4, 4, 1.0, 0, vec![200; 8]);
        let (mut dst, mut scratch) = (Vec::new(), Vec::new());
        assert!(fit_frame(&mut dst, &mut scratch, &f, 8, 4));
        assert_eq!(dst.len(), 8 * 4 * 4);
        // Com menos bytes que a primeira linha, a conversão zera o quadro todo
        // (inclusive o alfa): dentro do retângulo (colunas 2 a 5) sai tudo zero e
        // nas barras o preto opaco.
        for y in 0..4 {
            for x in 0..8 {
                let want = if (2..6).contains(&x) {
                    [0, 0, 0, 0]
                } else {
                    BLACK
                };
                assert_eq!(px(&dst, 8, x, y), want, "x={x} y={y}");
            }
        }
    }

    #[test]
    fn zero_output_is_an_empty_rect() {
        let empty = Rect {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        };
        for (ow, oh) in [(0, 720), (1280, 0), (0, 0)] {
            assert_eq!(fit_rect(256, 224, 4.0 / 3.0, 0, ow, oh), empty);
        }
        let mut dst: Vec<u8> = Vec::new();
        blit_fit(&mut dst, 0, 0, &[1, 2, 3, 4], 1, 1, empty);
        assert!(dst.is_empty());
    }
}
