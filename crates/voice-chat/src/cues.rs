//! Sons curtos gerados em codigo, sem arquivo.

use crate::RATE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    MicOn,
    MicOff,
    VoiceJoined,
    Ringing,
}

/// Tom puro com envelope (ataque e queda de 10 ms) para nao estalar.
fn tone(freq: f32, ms: u32, out: &mut Vec<i16>) {
    let n = (RATE * ms / 1000) as usize;
    let edge = (RATE / 100) as usize;
    for i in 0..n {
        let env = (i.min(n - 1 - i) as f32 / edge as f32).min(1.0);
        let phase = 2.0 * std::f32::consts::PI * freq * i as f32 / RATE as f32;
        out.push((phase.sin() * env * 0.25 * f32::from(i16::MAX)) as i16);
    }
}

fn silence(ms: u32, out: &mut Vec<i16>) {
    out.resize(out.len() + (RATE * ms / 1000) as usize, 0);
}

/// PCM mono 48 kHz do som pedido. Todos duram entre 60 e 400 ms.
pub fn cue_pcm(cue: Cue) -> Vec<i16> {
    let mut pcm = Vec::new();
    match cue {
        Cue::MicOn => {
            tone(660.0, 70, &mut pcm);
            tone(880.0, 90, &mut pcm);
        }
        Cue::MicOff => {
            tone(880.0, 70, &mut pcm);
            tone(550.0, 90, &mut pcm);
        }
        Cue::VoiceJoined => {
            tone(523.0, 80, &mut pcm);
            tone(784.0, 120, &mut pcm);
        }
        Cue::Ringing => {
            tone(440.0, 150, &mut pcm);
            silence(40, &mut pcm);
            tone(440.0, 150, &mut pcm);
        }
    }
    pcm
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cues_are_short_and_mic_on_differs_from_mic_off() {
        for cue in [Cue::MicOn, Cue::MicOff, Cue::VoiceJoined, Cue::Ringing] {
            let pcm = cue_pcm(cue);
            let ms = pcm.len() as u32 * 1000 / RATE;
            assert!((60..=400).contains(&ms), "{cue:?} dura {ms} ms");
            assert!(pcm.iter().any(|&s| s != 0));
        }
        assert_ne!(cue_pcm(Cue::MicOn), cue_pcm(Cue::MicOff));
    }
}
