//! Junta amostras soltas em quadros de 10 ms.

use crate::FRAME;

pub struct Framer {
    buf: Vec<i16>,
}

impl Framer {
    pub fn new() -> Self {
        Self {
            buf: Vec::with_capacity(FRAME * 2),
        }
    }

    /// Acrescenta as amostras e empurra em `out` cada quadro completo; o resto
    /// (menos de um quadro) fica para a proxima chamada.
    pub fn push(&mut self, mono_48k: &[i16], out: &mut Vec<[i16; FRAME]>) {
        self.buf.extend_from_slice(mono_48k);
        let whole = self.buf.len() / FRAME * FRAME;
        for chunk in self.buf[..whole].chunks_exact(FRAME) {
            let mut frame = [0i16; FRAME];
            frame.copy_from_slice(chunk);
            out.push(frame);
        }
        self.buf.drain(..whole);
    }
}

impl Default for Framer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framer_emits_whole_10ms_frames_and_keeps_the_rest() {
        let mut f = Framer::new();
        let mut out = Vec::new();
        let input: Vec<i16> = (0..1000).map(|i| i as i16).collect();
        f.push(&input, &mut out);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0][0], 0);
        assert_eq!(out[1][FRAME - 1], 959);
        // 40 sobraram; mais 440 completam o terceiro quadro, sem perder amostra.
        f.push(&vec![5; 440], &mut out);
        assert_eq!(out.len(), 3);
        assert_eq!(out[2][0], 960);
        assert_eq!(out[2][39], 999);
        assert_eq!(out[2][40], 5);
    }
}
