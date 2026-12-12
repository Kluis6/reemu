//! O que vai sair pela caixa de som (jogo e voz dos outros), para o
//! cancelamento de eco.
//!
//! Jogo e voz chegam aqui com latencias diferentes ate a caixa: o som do jogo
//! entra pelo gancho antes da fila do sumidouro dele (cerca de 125 ms), a voz
//! entra na hora da mistura, antes dos ~40 ms que a reproducao guarda a
//! frente. O AEC3 acha um atraso so para a referencia inteira, entao cada fila
//! segura o seu componente (`set_hold_ms`) pela diferenca, de modo que os dois
//! saiam na caixa o mesmo tempo depois de sair daqui.
//!
//! Os dois saem em canais separados, intercalados (jogo no canal 0, voz no 1),
//! e nao somados: o AEC3 tem um filtro linear por canal de referencia, e um
//! erro de poucos ms na latencia medida custa bem menos assim do que numa soma
//! (as medidas estao no historico, R-T3c).

use crate::{FRAME, RATE};
use std::collections::VecDeque;

/// Teto do que cada fila guarda acima da propria espera; o excesso mais antigo
/// sai.
pub const MAX_REF_MS: usize = 200;
/// Maior espera aceita para alinhar um componente com o outro.
pub const MAX_HOLD_MS: usize = 300;
/// Uma mudanca de latencia menor que isto nao mexe nas esperas: a medida
/// oscila a cada lote e cada mudanca desloca a referencia que o AEC3 ja achou.
const ALIGN_STEP_MS: u32 = 10;
/// A cada tantos quadros a fila descarta a folga que sobrou acima da espera
/// durante a janela inteira (a menor folga vista), se passar de
/// `SPARE_TOLERANCE`, deixando `SPARE_KEEP`: a captura acorda a cada 5 ms e os
/// lotes chegam com essa variacao, entao menos que isso faria a fila secar e
/// abrir buracos na referencia. As duas filas guardam a mesma folga, o
/// alinhamento entre elas nao muda.
const REGULATE_FRAMES: usize = 50;
const SPARE_TOLERANCE: usize = 20 * PER_MS;
const SPARE_KEEP: usize = 10 * PER_MS;
const PER_MS: usize = RATE as usize / 1000;

/// Canais da referencia, intercalados.
pub const REF_CHANNELS: usize = 2;
pub const GAME_CHANNEL: usize = 0;
pub const VOICE_CHANNEL: usize = 1;
/// Amostras de um quadro de 10 ms da referencia, os dois canais.
pub const REF_FRAME: usize = FRAME * REF_CHANNELS;
pub type RefFrame = [i16; REF_FRAME];

struct Queue {
    samples: VecDeque<i16>,
    /// Amostras que ficam na fila antes de qualquer uma sair.
    hold: usize,
    /// Menor folga acima da espera desde a ultima regulagem.
    spare_min: usize,
}

impl Queue {
    fn new() -> Self {
        Self {
            samples: VecDeque::new(),
            hold: 0,
            spare_min: usize::MAX,
        }
    }

    fn push(&mut self, samples: &[i16]) {
        self.samples.extend(samples);
        let cap = self.hold + MAX_REF_MS * PER_MS;
        if self.samples.len() > cap {
            self.samples.drain(..self.samples.len() - cap);
        }
    }

    /// Espera nova: menor, a diferenca mais antiga sai agora; maior, a fila
    /// segura ate juntar a espera.
    fn set_hold(&mut self, hold: usize) {
        if hold < self.hold {
            let drop = (self.hold - hold).min(self.samples.len());
            self.samples.drain(..drop);
        }
        self.hold = hold;
        self.spare_min = usize::MAX;
    }

    /// Poe no canal `channel` do quadro o que passou da espera; o que faltar
    /// fica como esta (silencio).
    fn pop_into(&mut self, out: &mut RefFrame, channel: usize) {
        let n = FRAME.min(self.samples.len().saturating_sub(self.hold));
        let slots = out.iter_mut().skip(channel).step_by(REF_CHANNELS);
        for (slot, s) in slots.zip(self.samples.drain(..n)) {
            *slot = s;
        }
        let spare = self.samples.len().saturating_sub(self.hold);
        self.spare_min = self.spare_min.min(spare);
    }

    /// Fim da janela: a folga que nunca foi usada e atraso a mais; sai.
    fn regulate(&mut self) {
        if self.spare_min != usize::MAX && self.spare_min > SPARE_TOLERANCE {
            let drop = self.spare_min - SPARE_KEEP;
            self.samples.drain(..drop.min(self.samples.len()));
        }
        self.spare_min = usize::MAX;
    }
}

pub struct Reference {
    game: Queue,
    voice: Queue,
    frames: usize,
}

impl Reference {
    pub fn new() -> Self {
        Self {
            game: Queue::new(),
            voice: Queue::new(),
            frames: 0,
        }
    }

    pub fn push_game(&mut self, mono_48k: &[i16]) {
        self.game.push(mono_48k);
    }

    pub fn push_voice(&mut self, mono_48k: &[i16]) {
        self.voice.push(mono_48k);
    }

    /// Quanto cada componente espera aqui antes de sair, em ms (ate
    /// `MAX_HOLD_MS`). Vale de imediato.
    pub fn set_hold_ms(&mut self, game_ms: usize, voice_ms: usize) {
        let game = game_ms.min(MAX_HOLD_MS) * PER_MS;
        let voice = voice_ms.min(MAX_HOLD_MS) * PER_MS;
        if game != self.game.hold {
            self.game.set_hold(game);
        }
        if voice != self.voice.hold {
            self.voice.set_hold(voice);
        }
    }

    /// Proximo quadro de 10 ms, intercalado: jogo no `GAME_CHANNEL`, voz no
    /// `VOICE_CHANNEL`, cada um depois da propria espera e sem mexer no valor
    /// (nada e somado, nada satura). O que faltar numa fila e silencio so no
    /// canal dela. Jogo e voz chegam em lotes e em relogios diferentes do
    /// microfone; a cada `REGULATE_FRAMES` a folga que sobrou a janela inteira
    /// sai, para o atraso de cada fila voltar a ser a espera dela.
    pub fn pop_frame(&mut self) -> RefFrame {
        let mut out = [0i16; REF_FRAME];
        self.game.pop_into(&mut out, GAME_CHANNEL);
        self.voice.pop_into(&mut out, VOICE_CHANNEL);
        self.frames += 1;
        if self.frames == REGULATE_FRAMES {
            self.frames = 0;
            self.game.regulate();
            self.voice.regulate();
        }
        out
    }
}

impl Default for Reference {
    fn default() -> Self {
        Self::new()
    }
}

/// Esperas de cada componente e o atraso comum ate a caixa, em ms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Alignment {
    pub game_hold_ms: u32,
    pub voice_hold_ms: u32,
    /// Latencia ate a caixa depois da espera, igual para os dois: a do
    /// caminho mais curto. Somada a latencia de entrada, e o atraso do APM.
    pub common_ms: u32,
}

/// Escolhe as esperas a partir das latencias medidas, com histerese.
pub struct Aligner {
    game_hold_ms: u32,
    voice_hold_ms: u32,
}

impl Aligner {
    pub fn new() -> Self {
        Self {
            game_hold_ms: 0,
            voice_hold_ms: 0,
        }
    }

    /// `game_ms`: do gancho do jogo ate a caixa (`None` sem jogo tocando);
    /// `voice_ms`: da mistura da voz ate a caixa. O caminho mais longo espera a
    /// diferenca: um componente que demora mais a tocar entra na referencia
    /// mais tarde, e os dois chegam ao APM com o mesmo atraso ate o eco.
    pub fn update(&mut self, game_ms: Option<u32>, voice_ms: u32) -> Alignment {
        let max = MAX_HOLD_MS as u32;
        let (game_target, voice_target, common) = match game_ms {
            None => (0, 0, voice_ms),
            Some(g) => (
                g.saturating_sub(voice_ms).min(max),
                voice_ms.saturating_sub(g).min(max),
                g.min(voice_ms),
            ),
        };
        let moved = |cur: u32, target: u32| cur.abs_diff(target) >= ALIGN_STEP_MS;
        if game_ms.is_none()
            || moved(self.game_hold_ms, game_target)
            || moved(self.voice_hold_ms, voice_target)
        {
            self.game_hold_ms = game_target;
            self.voice_hold_ms = voice_target;
        }
        Alignment {
            game_hold_ms: self.game_hold_ms,
            voice_hold_ms: self.voice_hold_ms,
            common_ms: common,
        }
    }
}

impl Default for Aligner {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As amostras de um canal do quadro intercalado.
    fn channel(f: &RefFrame, ch: usize) -> Vec<i16> {
        f.iter().skip(ch).step_by(REF_CHANNELS).copied().collect()
    }

    #[test]
    fn game_and_voice_keep_their_own_channel_at_full_scale() {
        let mut r = Reference::new();
        // Nada e somado: dois componentes altos nao estouram um ao outro.
        r.push_game(&[30_000; FRAME]);
        r.push_voice(&[30_000; FRAME]);
        let f = r.pop_frame();
        assert!(channel(&f, GAME_CHANNEL).iter().all(|&s| s == 30_000));
        assert!(channel(&f, VOICE_CHANNEL).iter().all(|&s| s == 30_000));
        // O fundo de escala de cada canal passa como esta.
        r.push_game(&[i16::MIN; FRAME]);
        r.push_voice(&[i16::MAX; FRAME]);
        let f = r.pop_frame();
        assert!(channel(&f, GAME_CHANNEL).iter().all(|&s| s == i16::MIN));
        assert!(channel(&f, VOICE_CHANNEL).iter().all(|&s| s == i16::MAX));
        // Intercalado: jogo, voz, jogo, voz.
        r.push_game(&[100; FRAME]);
        r.push_voice(&[23; FRAME]);
        let f = r.pop_frame();
        assert_eq!(f.len(), FRAME * 2);
        assert_eq!(f[..4], [100, 23, 100, 23]);
    }

    #[test]
    fn reference_drops_the_oldest_past_200ms() {
        let mut r = Reference::new();
        let cap = MAX_REF_MS * 48;
        // 300 ms de jogo numerado: so os ultimos 200 ms ficam.
        let input: Vec<i16> = (0..cap + 100 * 48).map(|i| (i % 30_000) as i16).collect();
        r.push_game(&input);
        let first = r.pop_frame();
        assert_eq!(channel(&first, GAME_CHANNEL)[0], input[100 * 48]);
        let mut popped = 1;
        while r.pop_frame().iter().any(|&s| s != 0) {
            popped += 1;
        }
        assert!(popped <= MAX_REF_MS / 10);
    }

    /// Onde a marca `value` saiu no canal `ch`, em amostras desde o quadro
    /// `pushed_at`.
    fn lag(frames: &[RefFrame], pushed_at: usize, ch: usize, value: i16) -> Option<usize> {
        frames.iter().enumerate().find_map(|(k, f)| {
            let i = channel(f, ch).iter().position(|&s| s == value)?;
            Some((k - pushed_at) * FRAME + i)
        })
    }

    /// Empurra jogo e voz de 10 em 10 ms, tira um quadro por vez, com as
    /// marcas 1000 (jogo) e 7 (voz) no quadro `mark`; `extra(k, r)` roda depois
    /// de cada empurrao.
    fn lockstep(
        r: &mut Reference,
        frames: usize,
        mark: usize,
        mut extra: impl FnMut(usize, &mut Reference),
    ) -> Vec<RefFrame> {
        let mut out = Vec::new();
        for k in 0..frames {
            let mut g = [0i16; FRAME];
            let mut v = [0i16; FRAME];
            if k == mark {
                g[0] = 1000;
                v[1] = 7;
            }
            r.push_game(&g);
            r.push_voice(&v);
            extra(k, r);
            out.push(r.pop_frame());
        }
        out
    }

    #[test]
    fn a_held_queue_comes_out_later_by_its_hold() {
        let mut r = Reference::new();
        r.set_hold_ms(100, 0);
        let out = lockstep(&mut r, 40, 5, |_, _| {});
        assert_eq!(lag(&out, 5, VOICE_CHANNEL, 7), Some(1));
        assert_eq!(lag(&out, 5, GAME_CHANNEL, 1000), Some(100 * 48));
    }

    #[test]
    fn the_backlog_above_the_hold_is_trimmed_without_touching_the_hold() {
        let mut r = Reference::new();
        r.set_hold_ms(100, 0);
        // 150 ms a mais de jogo de uma vez (um lote atrasado): sem a regulagem
        // o jogo sairia 250 ms depois da voz para sempre.
        let out = lockstep(&mut r, 200, 150, |k, r| {
            if k == 3 {
                r.push_game(&[0; 15 * FRAME]);
            }
        });
        assert_eq!(lag(&out, 150, VOICE_CHANNEL, 7), Some(1));
        let game = lag(&out, 150, GAME_CHANNEL, 1000).expect("marca do jogo");
        assert!(
            (100 * 48..=100 * 48 + SPARE_KEEP).contains(&game),
            "jogo saiu {game} amostras depois; a espera devia voltar a 100 ms"
        );
    }

    #[test]
    fn a_new_hold_takes_effect_at_once() {
        let mut r = Reference::new();
        r.set_hold_ms(100, 0);
        let mut out = lockstep(&mut r, 20, usize::MAX, |_, _| {});
        // Espera menor: a diferenca sai de uma vez, nada de esperar a regulagem.
        r.set_hold_ms(40, 0);
        out.extend(lockstep(&mut r, 20, 0, |_, _| {}));
        assert_eq!(lag(&out, 20, GAME_CHANNEL, 1000), Some(40 * 48));
        // Espera maior: a fila segura o jogo e a voz segue igual.
        r.set_hold_ms(150, 0);
        let more = lockstep(&mut r, 30, 0, |_, _| {});
        assert_eq!(lag(&more, 0, GAME_CHANNEL, 1000), Some(150 * 48));
        assert_eq!(lag(&more, 0, VOICE_CHANNEL, 7), Some(1));
        // A voz tambem pode ser a que espera.
        r.set_hold_ms(0, 30);
        let voice = lockstep(&mut r, 30, 10, |_, _| {});
        assert_eq!(lag(&voice, 10, VOICE_CHANNEL, 7), Some(30 * 48 + 1));
    }

    #[test]
    fn the_longer_path_is_held_by_the_difference() {
        let mut a = Aligner::new();
        assert_eq!(
            a.update(Some(165), 40),
            Alignment {
                game_hold_ms: 125,
                voice_hold_ms: 0,
                common_ms: 40
            }
        );
        let mut a = Aligner::new();
        assert_eq!(
            a.update(Some(30), 70),
            Alignment {
                game_hold_ms: 0,
                voice_hold_ms: 40,
                common_ms: 30
            }
        );
    }

    #[test]
    fn without_a_game_nothing_is_held() {
        let mut a = Aligner::new();
        a.update(Some(165), 40);
        assert_eq!(
            a.update(None, 40),
            Alignment {
                game_hold_ms: 0,
                voice_hold_ms: 0,
                common_ms: 40
            }
        );
    }

    #[test]
    fn small_swings_keep_the_hold() {
        let mut a = Aligner::new();
        a.update(Some(165), 40);
        assert_eq!(a.update(Some(171), 40).game_hold_ms, 125);
        assert_eq!(a.update(Some(160), 44).game_hold_ms, 125);
        assert_eq!(a.update(Some(180), 40).game_hold_ms, 140);
    }

    #[test]
    fn the_hold_never_passes_the_limit() {
        let mut a = Aligner::new();
        assert_eq!(a.update(Some(2_000), 40).game_hold_ms, MAX_HOLD_MS as u32);
        assert_eq!(a.update(Some(40), 2_000).voice_hold_ms, MAX_HOLD_MS as u32);
    }

    #[test]
    fn each_channel_is_silent_where_its_queue_ran_out() {
        let mut r = Reference::new();
        assert_eq!(r.pop_frame(), [0i16; REF_FRAME]);
        // Jogo curto, voz cheia: so o fim do canal do jogo fica em silencio.
        r.push_game(&[9; 10]);
        r.push_voice(&[5; FRAME]);
        let f = r.pop_frame();
        let game = channel(&f, GAME_CHANNEL);
        assert_eq!(&game[..10], &[9; 10]);
        assert!(game[10..].iter().all(|&s| s == 0));
        assert!(channel(&f, VOICE_CHANNEL).iter().all(|&s| s == 5));
        // Sem jogo nenhum, a voz sai no canal dela do mesmo jeito.
        r.push_voice(&[5; 10]);
        let f = r.pop_frame();
        assert!(channel(&f, GAME_CHANNEL).iter().all(|&s| s == 0));
        let voice = channel(&f, VOICE_CHANNEL);
        assert_eq!(&voice[..10], &[5; 10]);
        assert!(voice[10..].iter().all(|&s| s == 0));
    }
}
