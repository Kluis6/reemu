//! Fila de inputs por porta e frame, com predição e janela de redundância.
//!
//! Cada porta guarda só os inputs confirmados (os do peer, recebidos pela rede,
//! e os locais, confirmados por definição). Um frame sem confirmação é
//! previsto repetindo o último input confirmado antes dele, ou 0 se não houver.
//! Frames vêm da rede e nunca provocam pânico aqui; só um índice de porta fora
//! do intervalo é erro de programação.

use std::collections::BTreeMap;

use crate::{Frame, Input, MAX_REDUNDANCY};

/// Frames além do atual que a fila aceita; o que passar disso é descartado.
pub const FUTURE_WINDOW: Frame = 64;

/// Inputs confirmados, por porta e frame.
#[derive(Debug, Clone)]
pub struct InputQueue {
    ports: Vec<BTreeMap<Frame, Input>>,
}

impl InputQueue {
    /// Cria a fila para `ports` portas, todas vazias.
    pub fn new(ports: usize) -> Self {
        Self {
            ports: vec![BTreeMap::new(); ports],
        }
    }

    /// Confirma o input de `port` no `frame`. Devolve `true` só quando o frame
    /// ainda não estava confirmado; o primeiro valor vence e um duplicado
    /// (igual ou diferente) devolve `false`. Frame além de
    /// `current + FUTURE_WINDOW` é ignorado.
    pub fn add_confirmed(
        &mut self,
        port: usize,
        frame: Frame,
        input: Input,
        current: Frame,
    ) -> bool {
        if frame > current.saturating_add(FUTURE_WINDOW) {
            return false;
        }
        match self.ports[port].entry(frame) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(input);
                true
            }
            std::collections::btree_map::Entry::Occupied(_) => false,
        }
    }

    /// Valor do input e se está confirmado. Sem confirmação, repete o último
    /// confirmado estritamente antes do frame, ou 0.
    pub fn input_for(&self, port: usize, frame: Frame) -> (Input, bool) {
        let map = &self.ports[port];
        if let Some(&input) = map.get(&frame) {
            return (input, true);
        }
        let predicted = map
            .range(..frame)
            .next_back()
            .map_or(0, |(_, &input)| input);
        (predicted, false)
    }

    /// Maior frame confirmado da porta, se houver.
    pub fn last_confirmed(&self, port: usize) -> Option<Frame> {
        self.ports[port].keys().next_back().copied()
    }

    /// Primeiro frame `>= from` em que alguma porta ainda não está confirmada.
    pub fn first_unconfirmed(&self, from: Frame) -> Frame {
        let mut frame = from;
        while self.ports.iter().all(|map| map.contains_key(&frame)) {
            match frame.checked_add(1) {
                Some(next) => frame = next,
                None => break,
            }
        }
        frame
    }

    /// Inputs confirmados de `port` dos frames `through - n + 1 ..= through`,
    /// com `n = min(16, through - acked)` (ou `min(16, through + 1)` sem ack).
    /// Frame sem confirmação na faixa sai como 0.
    pub fn window(&self, port: usize, through: Frame, acked: Option<Frame>) -> Vec<Input> {
        let pending = match acked {
            Some(acked) => u64::from(through.saturating_sub(acked)),
            None => u64::from(through) + 1,
        };
        let n = pending.min(MAX_REDUNDANCY as u64) as Frame;
        let start = through.saturating_sub(n.saturating_sub(1));
        let map = &self.ports[port];
        (start..=through)
            .take(n as usize)
            .map(|frame| map.get(&frame).copied().unwrap_or(0))
            .collect()
    }

    /// Descarta os inputs anteriores a `frame` em todas as portas.
    pub fn discard_before(&mut self, frame: Frame) {
        for map in &mut self.ports {
            *map = map.split_off(&frame);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prediction_repeats_the_last_confirmed_input() {
        let mut q = InputQueue::new(2);
        assert_eq!(q.input_for(1, 5), (0, false));
        assert!(q.add_confirmed(1, 3, 7, 3));
        assert_eq!(q.input_for(1, 4), (7, false));
        assert_eq!(q.input_for(1, 9), (7, false));
        assert_eq!(q.input_for(1, 2), (0, false));
    }

    #[test]
    fn confirmed_input_replaces_the_prediction() {
        let mut q = InputQueue::new(2);
        assert!(q.add_confirmed(1, 10, 5, 10));
        assert_eq!(q.input_for(1, 10), (5, true));
        assert_eq!(q.input_for(1, 11), (5, false));
    }

    #[test]
    fn duplicate_confirmed_is_not_new() {
        let mut q = InputQueue::new(2);
        assert!(q.add_confirmed(1, 10, 5, 10));
        assert!(!q.add_confirmed(1, 10, 5, 10));
        assert!(!q.add_confirmed(1, 10, 9, 10));
        assert_eq!(q.input_for(1, 10), (5, true));
    }

    #[test]
    fn inputs_far_in_the_future_are_ignored() {
        let mut q = InputQueue::new(2);
        assert!(!q.add_confirmed(1, 1_000_000, 1, 10));
        assert_eq!(q.last_confirmed(1), None);
    }

    #[test]
    fn window_caps_at_16_and_counts_from_the_ack() {
        let mut q = InputQueue::new(2);
        for f in 1..=30 {
            assert!(q.add_confirmed(0, f, f * 10, 30));
        }
        assert_eq!(q.window(0, 30, Some(26)).len(), 4);
        assert_eq!(q.window(0, 30, None).len(), 16);
        assert_eq!(q.window(0, 30, Some(29)), vec![300]);
    }

    #[test]
    fn first_unconfirmed_skips_confirmed_frames() {
        let mut q = InputQueue::new(2);
        for f in 0..5 {
            q.add_confirmed(0, f, 1, 5);
        }
        for f in 0..3 {
            q.add_confirmed(1, f, 1, 5);
        }
        assert_eq!(q.first_unconfirmed(0), 3);
        assert_eq!(q.first_unconfirmed(4), 4);
        q.add_confirmed(1, 3, 1, 5);
        q.add_confirmed(1, 4, 1, 5);
        assert_eq!(q.first_unconfirmed(0), 5);
    }

    #[test]
    fn discard_before_frees_memory() {
        let mut q = InputQueue::new(2);
        for f in 0..200 {
            q.add_confirmed(0, f, 9, f);
        }
        q.discard_before(100);
        assert_eq!(q.input_for(0, 50), (0, false));
        assert_eq!(q.input_for(0, 150), (9, true));
    }
}
