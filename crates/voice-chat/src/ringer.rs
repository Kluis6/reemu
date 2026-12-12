//! Som curto fora de uma ligacao: o toque de quem esta sendo chamado precisa
//! soar antes de a pessoa atender, e ate la nao existe `VoiceSession`. Abre so
//! a saida de audio (sem microfone, sem sala, sem gancho do jogo) e toca os
//! sons pedidos; ao ser solta, fecha a saida.

use std::sync::{Arc, Mutex};

use ringbuf::traits::Split;
use ringbuf::HeapRb;

use crate::cues::{cue_pcm, Cue};
use crate::engine::VoiceError;
use crate::playout::{self, Mixer, OutputSpec, PlayoutHandle, PlayoutParts};
use std::sync::atomic::AtomicU32;

/// Tamanho do anel da referencia que ninguem le: o que sobra e descartado.
const SCRAP_RING: usize = 4800;

pub struct Ringer {
    mixer: Arc<Mutex<Mixer>>,
    playout: Option<PlayoutHandle>,
}

impl Ringer {
    /// Abre a saida pelo nome do `cpal` (`None` e a padrao).
    pub fn open(output: Option<String>) -> Result<Self, VoiceError> {
        Self::open_with(OutputSpec::Cpal(output))
    }

    pub(crate) fn open_with(spec: OutputSpec) -> Result<Self, VoiceError> {
        let mixer = Arc::new(Mutex::new(Mixer::new()));
        let (voice_ref, _unread) = HeapRb::<i16>::new(SCRAP_RING).split();
        let playout = playout::start(
            spec,
            PlayoutParts {
                mixer: Arc::clone(&mixer),
                voice_ref,
                latency_ms: Arc::new(AtomicU32::new(0)),
            },
        )?;
        Ok(Self {
            mixer,
            playout: Some(playout),
        })
    }

    /// Enfileira o som; sai pela saida aberta.
    pub fn play(&self, cue: Cue) {
        self.mixer
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push_cue(&cue_pcm(cue));
    }
}

impl Drop for Ringer {
    fn drop(&mut self) {
        if let Some(p) = self.playout.take() {
            p.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn a_ringer_plays_the_cue_and_releases_the_output() {
        let (io, _input, output) = crate::test_io::devices(false);
        let ringer = Ringer::open_with(OutputSpec::Test(io.output)).unwrap();
        assert!(output.is_open());
        ringer.play(Cue::Ringing);
        let started = Instant::now();
        let mut heard = false;
        while started.elapsed() < Duration::from_secs(3) && !heard {
            heard = output.take().iter().any(|&s| s != 0);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(heard, "o toque nao saiu pela saida");
        drop(ringer);
        assert!(!output.is_open(), "a saida ficou aberta depois de soltar");
    }
}
