//! Processamento de audio do libwebrtc exposto pelo SDK do LiveKit
//! (`livekit::webrtc::native::apm`): cancelamento de eco (AEC3), reducao de
//! ruido, ganho automatico (AGC2) e filtro de graves, todos ligados (D374).
//!
//! O SDK cria o modulo com `BuiltinAudioProcessingBuilder` e aplica so os
//! quatro interruptores (`webrtc-sys` 0.4.0, `include/livekit/apm.h`); o resto
//! da configuracao e o padrao do WebRTC.

use crate::reference::{RefFrame, REF_CHANNELS};
use crate::FRAME;
use livekit::webrtc::native::apm::AudioProcessingModule;

/// Teto do atraso aceito pelo `set_stream_delay_ms` do WebRTC (0 a 500 ms).
const MAX_DELAY_MS: i32 = 500;

pub struct Apm {
    inner: AudioProcessingModule,
}

impl Apm {
    pub fn new() -> Self {
        Self {
            inner: AudioProcessingModule::new(true, true, true, true),
        }
    }

    /// Um quadro de 10 ms: `reference` e o que sai pela caixa de som neste
    /// instante, em dois canais intercalados (jogo e voz recebida, ver
    /// `reference`), `mic` e o que o microfone captou e sai limpo. `delay_ms` e
    /// o atraso entre a referencia chegar aqui e o eco dela chegar no
    /// microfone; o AEC3 usa como alinhamento inicial e refina sozinho.
    pub fn process(
        &mut self,
        reference: &mut RefFrame,
        mic: &mut [i16; FRAME],
        delay_ms: i32,
    ) -> Result<(), String> {
        let rate = crate::RATE as i32;
        self.inner
            .process_reverse_stream(reference, rate, REF_CHANNELS as i32)
            .map_err(|e| e.message)?;
        self.inner
            .set_stream_delay_ms(delay_ms.clamp(0, MAX_DELAY_MS))
            .map_err(|e| e.message)?;
        self.inner
            .process_stream(mic, rate, 1)
            .map_err(|e| e.message)
    }
}

impl Default for Apm {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference::{Aligner, Reference, GAME_CHANNEL, REF_CHANNELS, REF_FRAME};
    use crate::{test_io, RATE};
    use livekit::webrtc::native::apm::AudioProcessingModule;

    fn rms(s: &[i16]) -> f64 {
        (s.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() / s.len().max(1) as f64).sqrt()
    }

    /// `secs` segundos de `music` no canal do jogo, com o microfone ouvindo a
    /// musica 40 ms depois e 6 dB abaixo, eco linear e sem ruido (o teto de
    /// laboratorio); devolve o rms dos ultimos 3 s do microfone e do que sai
    /// limpo.
    fn run(music: fn(i64) -> f32, with_reference: bool, secs: usize) -> (f64, f64) {
        let mut apm = Apm::new();
        let delay = 40 * i64::from(RATE / 1000);
        let frames = secs * 100;
        let tail = frames - 300;
        let (mut mic_in, mut out) = (Vec::new(), Vec::new());
        for k in 0..frames {
            let mut reference = [0i16; REF_FRAME];
            let mut mic = [0i16; FRAME];
            for i in 0..FRAME {
                let n = (k * FRAME + i) as i64;
                if with_reference {
                    reference[i * REF_CHANNELS + GAME_CHANNEL] = (music(n) * 32767.0) as i16;
                }
                mic[i] = (music(n - delay) * 0.5 * 32767.0) as i16;
            }
            if k >= tail {
                mic_in.extend_from_slice(&mic);
            }
            apm.process(&mut reference, &mut mic, 0).unwrap();
            if k >= tail {
                out.extend_from_slice(&mic);
            }
        }
        (rms(&mic_in), rms(&out))
    }

    /// (contra o controle sem referencia, contra o microfone), em dB, nos
    /// ultimos 3 s de `secs`.
    fn attenuation(name: &str, music: fn(i64) -> f32, secs: usize) -> (f64, f64) {
        let (mic, without) = run(music, false, secs);
        let (_, with) = run(music, true, secs);
        let vs_control = 20.0 * (without / with.max(1e-9)).log10();
        let vs_mic = 20.0 * (mic / with.max(1e-9)).log10();
        eprintln!(
            "apm {name} ({secs} s): microfone {mic:.0}, sem referencia {without:.0}, com referencia \
             {with:.1}: {vs_control:.1} dB contra o controle, {vs_mic:.1} dB contra o microfone"
        );
        (vs_control, vs_mic)
    }

    #[test]
    fn the_echo_of_the_reference_is_removed_from_the_microphone() {
        let (vs_control, _) = attenuation("song", test_io::song, 6);
        assert!(vs_control >= 15.0, "atenuou so {vs_control:.1} dB");
    }

    /// Musica de chip (pulso, quadrada e triangulo, sem ruido): o caso tonal
    /// que mais se parece com o som de um core de 8 bits. O AEC3 converge
    /// devagar nela: nos segundos 3 a 6 fica abaixo de 15 dB (o tempo de
    /// convergencia conhecido, no historico), entao o teste mede o regime, nos
    /// segundos 9 a 12 (R-T3d).
    #[test]
    fn the_echo_of_chiptune_music_is_removed_from_the_microphone() {
        let (vs_control, _) = attenuation("chiptune", test_io::chiptune, 12);
        assert!(vs_control >= 15.0, "atenuou so {vs_control:.1} dB");
    }

    /// Como a referencia chega ao APM.
    #[derive(Clone, Copy, Debug)]
    enum Shape {
        /// Jogo e voz em canais separados: o que o motor faz.
        TwoChannels,
        /// Jogo e voz somados num canal so, alinhados do mesmo jeito; so para
        /// comparar com a forma que o motor usa.
        Summed,
    }

    const GAME_PATH_MS: u32 = 165;
    const VOICE_PATH_MS: u32 = 40;

    /// Jogo (`song`) e voz (`talk`) tocando juntos pelo caminho do motor
    /// (`Reference` e `Aligner`, como na captura): o jogo ecoa no microfone
    /// `GAME_PATH_MS` depois de entrar na referencia, a voz `VOICE_PATH_MS`
    /// depois, os dois 6 dB abaixo, eco linear. A latencia do jogo chega ao
    /// `Aligner` com `game_error_ms` a menos que a real. Devolve quantos dB o
    /// que sai limpo fica abaixo do eco do jogo e do eco da voz, nos ultimos
    /// 3 s de `secs`.
    fn game_and_voice(shape: Shape, game_error_ms: u32, secs: usize) -> (f64, f64) {
        let ms = i64::from(RATE / 1000);
        let mut engine = Apm::new();
        let mut summed = AudioProcessingModule::new(true, true, true, true);
        let mut reference = Reference::new();
        let mut aligner = Aligner::new();
        let frames = secs * 100;
        let tail = frames - 300;
        let (mut game_echo, mut voice_echo, mut out) = (0.0f64, 0.0f64, Vec::new());
        for k in 0..frames {
            let mut game = [0i16; FRAME];
            let mut voice = [0i16; FRAME];
            let mut mic = [0i16; FRAME];
            for i in 0..FRAME {
                let n = (k * FRAME + i) as i64;
                game[i] = (test_io::song(n) * 32767.0) as i16;
                voice[i] = (test_io::talk(n) * 32767.0) as i16;
                let g = test_io::song(n - i64::from(GAME_PATH_MS) * ms) * 0.5 * 32767.0;
                let v = test_io::talk(n - i64::from(VOICE_PATH_MS) * ms) * 0.5 * 32767.0;
                if k >= tail {
                    game_echo += f64::from(g).powi(2);
                    voice_echo += f64::from(v).powi(2);
                }
                mic[i] = (g + v).clamp(-32768.0, 32767.0) as i16;
            }
            reference.push_game(&game);
            reference.push_voice(&voice);
            let align = aligner.update(Some(GAME_PATH_MS - game_error_ms), VOICE_PATH_MS);
            reference.set_hold_ms(align.game_hold_ms as usize, align.voice_hold_ms as usize);
            let delay = align.common_ms as i32;
            let mut far = reference.pop_frame();
            match shape {
                Shape::TwoChannels => engine.process(&mut far, &mut mic, delay).unwrap(),
                Shape::Summed => {
                    let mut sum: [i16; FRAME] = std::array::from_fn(|i| {
                        let pair = &far[i * REF_CHANNELS..(i + 1) * REF_CHANNELS];
                        let s: i32 = pair.iter().map(|&x| i32::from(x)).sum();
                        s.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
                    });
                    summed
                        .process_reverse_stream(&mut sum, RATE as i32, 1)
                        .unwrap();
                    summed.set_stream_delay_ms(delay).unwrap();
                    summed.process_stream(&mut mic, RATE as i32, 1).unwrap();
                }
            }
            if k >= tail {
                out.extend_from_slice(&mic);
            }
        }
        let n = (300 * FRAME) as f64;
        let residual = rms(&out).max(1e-9);
        let below = |echo: f64| 20.0 * ((echo / n).sqrt() / residual).log10();
        let (game_db, voice_db) = (below(game_echo), below(voice_echo));
        eprintln!(
            "apm jogo e voz, {shape:?}, erro de {game_error_ms} ms ({secs} s): \
             {game_db:.1} dB abaixo do eco do jogo, {voice_db:.1} dB abaixo do eco da voz"
        );
        (game_db, voice_db)
    }

    /// R-T3a e R-T3c: o jogo 125 ms mais longe da caixa que a voz, os dois
    /// tocando juntos. Com as esperas certas os dois ecos ficam pelo menos
    /// 20 dB abaixo nos segundos 6 a 9; sem elas (referencia desalinhada) o
    /// jogo fica perto de 16 dB e a voz perto de 14 dB, e o teste falha.
    #[test]
    fn game_and_voice_echoes_are_removed_when_their_paths_differ() {
        let (game, voice) = game_and_voice(Shape::TwoChannels, 0, 9);
        assert!(game >= 20.0, "eco do jogo so {game:.1} dB abaixo");
        assert!(voice >= 20.0, "eco da voz so {voice:.1} dB abaixo");
    }

    /// R-T3c: com alguns ms de erro na latencia medida do jogo, a referencia
    /// em dois canais cancela mais que a soma alinhada do mesmo jeito, nos dois
    /// componentes (medidas no historico).
    #[test]
    fn two_channels_beat_the_aligned_sum_when_the_latency_is_off() {
        for error in [3, 8] {
            let two = game_and_voice(Shape::TwoChannels, error, 20);
            let sum = game_and_voice(Shape::Summed, error, 20);
            assert!(
                two.0 > sum.0 && two.1 > sum.1,
                "erro de {error} ms: dois canais {two:?} dB, soma {sum:?} dB"
            );
        }
    }

    #[test]
    fn process_accepts_a_delay_out_of_range() {
        let mut apm = Apm::new();
        let mut r = [0i16; REF_FRAME];
        let mut m = [0i16; FRAME];
        apm.process(&mut r, &mut m, -5).unwrap();
        apm.process(&mut r, &mut m, 10_000).unwrap();
    }
}
