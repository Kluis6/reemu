//! Controle de deriva: o lado adiantado desacelera levemente.

/// Resultado de uma observação.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drift {
    /// Fração do período do frame a somar neste lado, de 0,0 a 0,02
    /// (adimensional: 0,02 alonga cada frame em 2%).
    pub slowdown: f32,
    /// A deriva média chegou a 8 frames: este lado para até o outro alcançar.
    pub stall: bool,
    /// Deriva média, em frames: metade da diferença entre a vantagem local e a
    /// remota. Positiva quando este lado está adiantado.
    pub ema_frames: f32,
}

/// Média móvel exponencial do avanço relativo entre os lados.
pub struct DriftController {
    ema: f32,
    alpha: f32,
}

impl DriftController {
    /// `alpha`: peso de cada observação nova na média, de 0 a 1 (adimensional).
    /// A média começa em 0 frames.
    pub fn new(alpha: f32) -> Self {
        Self { ema: 0.0, alpha }
    }

    /// Uma observação. `local_adv` e `remote_adv` em frames: o frame atual de
    /// cada lado menos o último frame que ele viu do outro, como no pacote.
    pub fn observe(&mut self, local_adv: i8, remote_adv: i8) -> Drift {
        // Alarga antes de subtrair: i8 pode estourar em -128 - 127.
        let diff = i32::from(local_adv) - i32::from(remote_adv);
        let d = diff as f32 / 2.0;
        self.ema += self.alpha * (d - self.ema);
        let slowdown = if self.ema > 0.5 {
            ((self.ema - 0.5) * 0.005).min(0.02)
        } else {
            0.0
        };
        Drift {
            slowdown,
            stall: self.ema >= 8.0,
            ema_frames: self.ema,
        }
    }
    /// Zera a média: 0 frames de deriva.
    pub fn reset(&mut self) {
        self.ema = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(local: i8, remote: i8, n: usize) -> Drift {
        let mut c = DriftController::new(0.1);
        let mut d = c.observe(local, remote);
        for _ in 1..n {
            d = c.observe(local, remote);
        }
        d
    }

    #[test]
    fn symmetric_sides_do_not_slow_down() {
        let d = run(0, 0, 20);
        assert_eq!(d.slowdown, 0.0);
        assert!(!d.stall);
    }

    #[test]
    fn the_side_ahead_slows_down() {
        let d = run(4, -4, 200);
        assert!((d.ema_frames - 4.0).abs() < 1e-3);
        assert!((d.slowdown - 0.0175).abs() < 1e-3);
    }

    #[test]
    fn slowdown_caps_at_two_percent() {
        assert_eq!(run(14, -14, 200).slowdown, 0.02);
    }

    #[test]
    fn the_side_behind_never_speeds_up() {
        let d = run(-4, 4, 200);
        assert_eq!(d.slowdown, 0.0);
        assert!(!d.stall);
    }

    #[test]
    fn eight_frames_ahead_is_a_stall() {
        assert!(run(16, -16, 200).stall);
    }

    #[test]
    fn deadzone_is_half_a_frame() {
        assert_eq!(run(1, 0, 200).slowdown, 0.0);
        let mut c = DriftController::new(0.1);
        assert_eq!(c.observe(0, 0).slowdown, 0.0);
    }
}
