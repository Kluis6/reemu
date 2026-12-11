//! Ritmo do vídeo: decide o quadro de saída de cada intervalo de 1/30 s.
//!
//! O jogo costuma produzir cerca de dois quadros por intervalo (a média deles
//! suaviza o movimento), às vezes nenhum (a saída anterior se repete). A saída
//! ainda passa por uma fila de atraso fixo, para a imagem casar com o som. Não há
//! relógio nem thread aqui: quem chama marca o fim de cada intervalo.

use std::collections::VecDeque;

use crate::{fit_frame, CapturedFrame};

/// Contadores do que o ritmo fez, para o diagnóstico da transmissão.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PacerCounters {
    /// Intervalos sem imagem nova em que a saída anterior se repetiu.
    pub repeated: u64,
    /// Intervalos em que dois quadros foram misturados.
    pub blended: u64,
    /// Quadros que o encaixe recusou (tamanho inválido).
    pub refused: u64,
}

/// Decide o quadro de saída de cada intervalo de 1/30 s. Sem relógio: quem chama marca o tempo.
pub struct VideoPacer {
    out_w: u32,
    out_h: u32,
    /// Os dois últimos quadros do intervalo corrente, do mais antigo ao mais novo.
    pending: Vec<CapturedFrame>,
    /// A última saída produzida, antes do atraso.
    current: Vec<u8>,
    /// Buffers de encaixe reaproveitados a cada intervalo.
    fit_a: Vec<u8>,
    fit_b: Vec<u8>,
    scratch: Vec<u8>,
    /// Saídas ainda em atraso, da mais antiga para a mais nova.
    delay: VecDeque<Vec<u8>>,
    /// O que `finish_slot` devolve.
    shown: Vec<u8>,
    counters: PacerCounters,
}

/// Preto opaco do tamanho da saída.
fn black(out_w: u32, out_h: u32) -> Vec<u8> {
    let len = out_w as usize * out_h as usize * 4;
    let mut v = vec![0u8; len];
    for px in v.chunks_exact_mut(4) {
        px[3] = 255;
    }
    v
}

impl VideoPacer {
    /// Cria o ritmo para a saída `out_w` x `out_h`, atrasada em `delay_slots` intervalos.
    pub fn new(out_w: u32, out_h: u32, delay_slots: usize) -> Self {
        Self {
            out_w,
            out_h,
            pending: Vec::with_capacity(3),
            current: black(out_w, out_h),
            fit_a: Vec::new(),
            fit_b: Vec::new(),
            scratch: Vec::new(),
            delay: (0..delay_slots).map(|_| black(out_w, out_h)).collect(),
            shown: black(out_w, out_h),
            counters: PacerCounters::default(),
        }
    }

    /// Um quadro que chegou durante o intervalo corrente. Só os dois últimos contam.
    pub fn push(&mut self, frame: CapturedFrame) {
        if self.pending.len() == 2 {
            self.pending.remove(0);
        }
        self.pending.push(frame);
    }

    /// Fecha o intervalo e devolve o RGBA a escrever (`out_w` x `out_h` x 4 bytes).
    pub fn finish_slot(&mut self) -> &[u8] {
        let mut frames = std::mem::take(&mut self.pending);
        // Um quadro `single` não entra em mistura: vale só o último.
        if frames.len() == 2 && (frames[0].single || frames[1].single) {
            frames.remove(0);
        }
        let (w, h) = (self.out_w, self.out_h);
        let mut ok_a = false;
        let mut ok_b = false;
        match frames.as_slice() {
            [only] => {
                ok_b = fit_frame(&mut self.fit_b, &mut self.scratch, only, w, h);
            }
            [first, second] => {
                ok_a = fit_frame(&mut self.fit_a, &mut self.scratch, first, w, h);
                ok_b = fit_frame(&mut self.fit_b, &mut self.scratch, second, w, h);
            }
            _ => {}
        }
        let refused = frames.len() - usize::from(ok_a) - usize::from(ok_b);
        self.counters.refused += refused as u64;
        match (ok_a, ok_b) {
            (true, true) => {
                average_into(&mut self.current, &self.fit_a, &self.fit_b);
                self.counters.blended += 1;
            }
            (true, false) => self.current.copy_from_slice(&self.fit_a),
            (false, true) => self.current.copy_from_slice(&self.fit_b),
            (false, false) => self.counters.repeated += 1,
        }
        // Devolve o pending vazio para reaproveitar a capacidade.
        frames.clear();
        self.pending = frames;

        if let Some(mut older) = self.delay.pop_front() {
            // `shown` vira a saída mais antiga; o buffer que ela ocupava guarda a atual.
            std::mem::swap(&mut self.shown, &mut older);
            older.copy_from_slice(&self.current);
            self.delay.push_back(older);
        } else {
            self.shown.copy_from_slice(&self.current);
        }
        &self.shown
    }

    /// O que o ritmo fez até agora.
    pub fn counters(&self) -> PacerCounters {
        self.counters
    }
}

/// Média por byte, arredondada para cima: (a + b + 1) / 2. As três fatias têm o mesmo tamanho.
pub fn average_into(dst: &mut [u8], a: &[u8], b: &[u8]) {
    for ((d, &x), &y) in dst.iter_mut().zip(a).zip(b) {
        *d = (u16::from(x) + u16::from(y)).div_ceil(2) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::frame_source::SoftwarePixelFormat;

    fn frame(w: u32, h: u32, color: u8, single: bool) -> CapturedFrame {
        CapturedFrame {
            data: vec![color; (w * h * 4) as usize],
            width: w,
            height: h,
            pitch: w * 4,
            format: SoftwarePixelFormat::Rgba8888,
            aspect_ratio: 1.0,
            rotation_degrees: 0,
            single,
        }
    }

    fn all_rgb(out: &[u8], v: u8) -> bool {
        out.len() == 16 && out.chunks(4).all(|p| p[0] == v && p[1] == v && p[2] == v)
    }

    #[test]
    fn before_any_frame_is_black() {
        let mut p = VideoPacer::new(2, 2, 0);
        assert!(p.finish_slot().chunks(4).all(|p| p == [0, 0, 0, 255]));
    }

    #[test]
    fn one_frame_passes() {
        let mut p = VideoPacer::new(2, 2, 0);
        p.push(frame(2, 2, 30, false));
        assert!(all_rgb(p.finish_slot(), 30));
    }

    #[test]
    fn two_frames_average() {
        let mut p = VideoPacer::new(2, 2, 0);
        p.push(frame(2, 2, 100, false));
        p.push(frame(2, 2, 201, false));
        assert!(all_rgb(p.finish_slot(), 151));
        assert_eq!(p.counters().blended, 1);
    }

    #[test]
    fn three_frames_use_the_last_two() {
        let mut p = VideoPacer::new(2, 2, 0);
        p.push(frame(2, 2, 0, false));
        p.push(frame(2, 2, 100, false));
        p.push(frame(2, 2, 200, false));
        assert!(all_rgb(p.finish_slot(), 150));
    }

    #[test]
    fn no_new_frame_repeats_the_last() {
        let mut p = VideoPacer::new(2, 2, 0);
        p.push(frame(2, 2, 50, false));
        assert!(all_rgb(p.finish_slot(), 50));
        assert!(all_rgb(p.finish_slot(), 50));
        assert_eq!(p.counters().repeated, 1);
    }

    #[test]
    fn single_frames_are_not_blended() {
        let mut p = VideoPacer::new(2, 2, 0);
        p.push(frame(2, 2, 100, true));
        p.push(frame(2, 2, 200, true));
        assert!(all_rgb(p.finish_slot(), 200));
        p.push(frame(2, 2, 100, false));
        p.push(frame(2, 2, 200, true));
        assert!(all_rgb(p.finish_slot(), 200));
        assert_eq!(p.counters().blended, 0);
    }

    #[test]
    fn size_change_inside_a_slot_blends_after_fitting() {
        let mut p = VideoPacer::new(2, 2, 0);
        p.push(frame(2, 2, 100, false));
        p.push(frame(4, 4, 200, false));
        assert!(all_rgb(p.finish_slot(), 150));
    }

    #[test]
    fn refused_frame_keeps_the_last() {
        let mut p = VideoPacer::new(2, 2, 0);
        p.push(frame(2, 2, 50, false));
        assert!(all_rgb(p.finish_slot(), 50));
        p.push(frame(0, 2, 99, false));
        assert!(all_rgb(p.finish_slot(), 50));
        assert_eq!(p.counters().refused, 1);
    }

    #[test]
    fn delay_of_one_slot() {
        let mut p = VideoPacer::new(2, 2, 1);
        p.push(frame(2, 2, 10, false));
        assert!(p.finish_slot().chunks(4).all(|p| p == [0, 0, 0, 255]));
        p.push(frame(2, 2, 20, false));
        assert!(all_rgb(p.finish_slot(), 10));
        assert!(all_rgb(p.finish_slot(), 20));
        assert!(all_rgb(p.finish_slot(), 20));
    }

    #[test]
    fn average_rounds_up() {
        let mut dst = [0u8; 3];
        average_into(&mut dst, &[0, 1, 255], &[1, 2, 255]);
        assert_eq!(dst, [1, 2, 255]);
    }
}
