//! Estereo intercalado na taxa do core para mono 48 kHz, interpolacao linear.

use crate::RATE;

pub struct ToMono48k {
    prev: Option<i16>,
    pos: f64,
}

impl ToMono48k {
    pub fn new() -> Self {
        Self {
            prev: None,
            pos: 0.0,
        }
    }

    /// Mistura em mono (media dos dois canais) e leva a 48 kHz. O estado
    /// (ultima amostra e fase fracionaria) atravessa as chamadas, entao pedacos
    /// de qualquer tamanho dao a mesma duracao. Uma amostra de estereo sobrando
    /// no fim de um pedaco impar e descartada.
    pub fn push(&mut self, stereo: &[i16], from_rate: u32, out: &mut Vec<i16>) {
        let mono = stereo
            .chunks_exact(2)
            .map(|p| ((i32::from(p[0]) + i32::from(p[1])) / 2) as i16);
        if from_rate == RATE || from_rate == 0 {
            self.prev = None;
            self.pos = 0.0;
            out.extend(mono);
            return;
        }
        let step = f64::from(from_rate) / f64::from(RATE);
        let mut v: Vec<i16> = Vec::with_capacity(stereo.len() / 2 + 1);
        let mut it = mono.peekable();
        let Some(&first) = it.peek() else {
            return;
        };
        // v[0] e a ultima amostra do pedaco anterior (ou a primeira, no inicio).
        v.push(self.prev.unwrap_or(first));
        v.extend(it);
        let last = v.len() - 1;
        let mut t = self.pos;
        loop {
            let idx = t.floor() as usize;
            if idx + 1 > last {
                break;
            }
            let frac = t - idx as f64;
            let a = f64::from(v[idx]);
            let b = f64::from(v[idx + 1]);
            out.push((a + (b - a) * frac).round() as i16);
            t += step;
        }
        self.pos = t - last as f64;
        self.prev = Some(v[last]);
    }
}

impl Default for ToMono48k {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampler_keeps_duration_across_odd_rates() {
        let mut r = ToMono48k::new();
        let mut out = Vec::new();
        // 1 s a 32040 Hz: 32040 quadros estereo = 64080 amostras, em pedacos de 534.
        let input: Vec<i16> = (0..64_080).map(|i| ((i % 200) as i16) * 50).collect();
        for chunk in input.chunks(534) {
            r.push(chunk, 32_040, &mut out);
        }
        let n = out.len() as i64;
        assert!((n - 48_000).abs() <= 2, "saiu {n} amostras");
    }

    #[test]
    fn resampler_passes_48k_through_as_mono_average() {
        let mut r = ToMono48k::new();
        let mut out = Vec::new();
        r.push(&[100, 200, -50, 50, 7, 8], 48_000, &mut out);
        assert_eq!(out, vec![150, 0, 7]);
    }
}
