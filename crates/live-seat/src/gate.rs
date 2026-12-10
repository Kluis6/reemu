//! As duas portas de entrada das mensagens: a sequência (só a mais nova passa) e o teto de taxa.

use std::time::Instant;

const NANOS: u64 = 1_000_000_000;

/// Porta de sequência: aceita a primeira mensagem e depois só as mais novas.
///
/// "Mais nova" é a diferença com sinal em aritmética de volta do `u32`, então a sequência
/// atravessa o fim do `u32` e um salto de meia volta ou mais é recusado.
#[derive(Debug, Default)]
pub(crate) struct SeqGate {
    last: Option<u32>,
}

impl SeqGate {
    /// Diz se a mensagem com esta sequência deve ser aplicada.
    pub(crate) fn accept(&mut self, seq: u32) -> bool {
        let ok = match self.last {
            None => true,
            Some(last) => seq.wrapping_sub(last) as i32 > 0,
        };
        if ok {
            self.last = Some(seq);
        }
        ok
    }
}

/// Teto de mensagens por segundo: balde de fichas com reposição contínua.
///
/// O balde guarda no máximo `burst` fichas e repõe `per_second` por segundo: em qualquer janela
/// de `t` segundos passam no máximo `burst + per_second * t` mensagens. A conta é inteira: as
/// fichas são guardadas multiplicadas por 1_000_000_000, e cada nanossegundo que passa repõe
/// `per_second` unidades.
#[derive(Debug)]
pub(crate) struct RateCap {
    per_second: u64,
    /// O balde cheio, escalado por `NANOS`.
    cap: u64,
    /// Fichas escaladas por `NANOS`.
    tokens: u64,
    last: Instant,
}

impl RateCap {
    /// Cria o balde cheio, com `burst` fichas e reposição de `per_second` por segundo, no
    /// instante `now`.
    pub(crate) fn new(per_second: u32, burst: u32, now: Instant) -> Self {
        let cap = u64::from(burst) * NANOS;
        Self {
            per_second: u64::from(per_second),
            cap,
            tokens: cap,
            last: now,
        }
    }

    /// Gasta uma ficha se houver; repõe antes o que passou desde a última chamada.
    pub(crate) fn allow(&mut self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.last);
        self.last = self.last.max(now);
        let nanos = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
        self.tokens = self
            .tokens
            .saturating_add(nanos.saturating_mul(self.per_second))
            .min(self.cap);
        if self.tokens >= NANOS {
            self.tokens -= NANOS;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn seq_aceita_so_a_mais_nova() {
        let mut g = SeqGate::default();
        assert!(g.accept(1));
        assert!(g.accept(2));
        assert!(g.accept(3));
        assert!(!g.accept(2));
        assert!(!g.accept(3));
    }

    #[test]
    fn seq_atravessa_a_volta_do_u32() {
        let mut g = SeqGate::default();
        assert!(g.accept(u32::MAX - 1));
        assert!(g.accept(1));
    }

    #[test]
    fn seq_recusa_salto_de_meia_volta() {
        let mut g = SeqGate::default();
        assert!(g.accept(0));
        assert!(!g.accept(0x8000_0000));
    }

    #[test]
    fn teto_deixa_250_e_barra_a_251a() {
        let t0 = Instant::now();
        let mut c = RateCap::new(250, 250, t0);
        for _ in 0..250 {
            assert!(c.allow(t0));
        }
        assert!(!c.allow(t0));
    }

    #[test]
    fn teto_repoe_uma_ficha_a_cada_4_ms() {
        let t0 = Instant::now();
        let mut c = RateCap::new(250, 250, t0);
        for _ in 0..250 {
            assert!(c.allow(t0));
        }
        let t1 = t0 + Duration::from_millis(4);
        assert!(c.allow(t1));
        assert!(!c.allow(t1));
        let t2 = t1 + Duration::from_secs(1);
        for _ in 0..250 {
            assert!(c.allow(t2));
        }
        assert!(!c.allow(t2));
    }

    #[test]
    fn balde_menor_que_a_taxa_guarda_so_a_rajada() {
        let t0 = Instant::now();
        let mut c = RateCap::new(250, 125, t0);
        for _ in 0..125 {
            assert!(c.allow(t0));
        }
        assert!(!c.allow(t0));
        // Um segundo parado enche o balde só até a rajada, não até a taxa.
        let t1 = t0 + Duration::from_secs(1);
        for _ in 0..125 {
            assert!(c.allow(t1));
        }
        assert!(!c.allow(t1));
        // A reposição segue na taxa: 4 ms, uma ficha.
        let t2 = t1 + Duration::from_millis(4);
        assert!(c.allow(t2));
        assert!(!c.allow(t2));
    }
}
