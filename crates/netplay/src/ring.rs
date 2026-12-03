//! Anel de estados salvos para o rollback. Cada slot guarda o frame ao qual
//! pertence e os bytes do estado serializado; os buffers são reaproveitados,
//! então depois do aquecimento nenhum frame realoca memória.

use crate::Frame;

/// Anel de estados salvos indexado por frame.
///
/// Escolha do slot em [`StateRing::slot_for`]: se algum slot já pertence ao
/// frame pedido, ele é reaproveitado; senão usa-se um slot livre; senão, o
/// slot do frame mais antigo é substituído.
pub struct StateRing {
    slots: Vec<(Option<Frame>, Vec<u8>)>,
}

impl StateRing {
    /// Cria o anel com `slots` posições (no mínimo uma), cada buffer já com
    /// `capacity_hint` bytes de capacidade.
    pub fn new(slots: usize, capacity_hint: usize) -> Self {
        let slots = (0..slots.max(1))
            .map(|_| (None, Vec::with_capacity(capacity_hint)))
            .collect();
        Self { slots }
    }

    /// Slot para o estado do início do frame `frame` (substitui o mais antigo);
    /// o Vec vem vazio mas com a capacidade preservada.
    pub fn slot_for(&mut self, frame: Frame) -> &mut Vec<u8> {
        let index = self.pick_slot(frame);
        let slot = &mut self.slots[index];
        slot.0 = Some(frame);
        slot.1.clear();
        &mut slot.1
    }

    /// Bytes do estado guardado para `frame`, se ainda estiver no anel.
    ///
    /// Um slot reservado por [`StateRing::slot_for`] mas sem bytes escritos
    /// conta como ausente: restaurar um buffer vazio seria carregar um estado corrompido.
    pub fn get(&self, frame: Frame) -> Option<&[u8]> {
        self.slots
            .iter()
            .find(|(tag, bytes)| *tag == Some(frame) && !bytes.is_empty())
            .map(|(_, bytes)| bytes.as_slice())
    }

    /// Frame mais antigo guardado no anel.
    pub fn oldest(&self) -> Option<Frame> {
        self.slots.iter().filter_map(|(tag, _)| *tag).min()
    }

    /// Frame mais recente guardado no anel.
    pub fn newest(&self) -> Option<Frame> {
        self.slots.iter().filter_map(|(tag, _)| *tag).max()
    }

    /// Esquece todos os frames, mantendo a capacidade dos buffers.
    pub fn clear(&mut self) {
        for (tag, bytes) in &mut self.slots {
            *tag = None;
            bytes.clear();
        }
    }

    /// Índice do slot a usar para `frame`: o próprio slot do frame, depois um
    /// livre, depois o do frame mais antigo.
    fn pick_slot(&self, frame: Frame) -> usize {
        if let Some(index) = self.slots.iter().position(|(tag, _)| *tag == Some(frame)) {
            return index;
        }
        if let Some(index) = self.slots.iter().position(|(tag, _)| tag.is_none()) {
            return index;
        }
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(index, (tag, _))| tag.map(|frame| (frame, index)))
            .min()
            .map_or(0, |(_, index)| index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RING_SLOTS;

    #[test]
    fn stores_and_finds_by_frame() {
        let mut ring = StateRing::new(RING_SLOTS, 8);
        ring.slot_for(3).extend_from_slice(b"tres");
        ring.slot_for(4).extend_from_slice(b"quatro");

        assert_eq!(ring.get(3), Some(&b"tres"[..]));
        assert_eq!(ring.get(4), Some(&b"quatro"[..]));
        assert_eq!(ring.get(5), None);
        assert_eq!(ring.oldest(), Some(3));
        assert_eq!(ring.newest(), Some(4));
    }

    #[test]
    fn reserved_but_unwritten_slot_is_absent() {
        let mut ring = StateRing::new(RING_SLOTS, 8);
        ring.slot_for(3);
        assert_eq!(ring.get(3), None);

        ring.slot_for(3).push(7);
        assert_eq!(ring.get(3), Some(&[7u8][..]));
    }

    #[test]
    fn overwrites_the_oldest_when_full() {
        let mut ring = StateRing::new(RING_SLOTS, 8);
        for frame in 0..17 {
            ring.slot_for(frame).push(frame as u8);
        }

        assert_eq!(ring.get(0), None);
        assert!(ring.get(1).is_some());
        assert_eq!(ring.oldest(), Some(1));
    }

    #[test]
    fn slot_keeps_its_capacity() {
        const ONE_MB: usize = 1024 * 1024;
        let mut ring = StateRing::new(RING_SLOTS, 0);
        ring.slot_for(0).resize(ONE_MB, 0);
        for frame in 1..RING_SLOTS as Frame {
            ring.slot_for(frame);
        }

        // Anel cheio: o frame 16 cai no slot do frame 0 (o mais antigo).
        let slot = ring.slot_for(16);
        assert!(slot.capacity() >= ONE_MB);
        assert_eq!(slot.len(), 0);
    }

    #[test]
    fn same_frame_twice_reuses_the_slot() {
        let mut ring = StateRing::new(RING_SLOTS, 8);
        ring.slot_for(5).push(1);
        ring.slot_for(5).push(2);

        // Um único slot consumido: os demais 15 continuam livres para outros frames.
        for frame in 100..115 {
            ring.slot_for(frame).push(0);
        }
        assert_eq!(ring.get(5), Some(&[2u8][..]));
        assert_eq!(ring.oldest(), Some(5));
    }

    #[test]
    fn clear_forgets_everything() {
        let mut ring = StateRing::new(RING_SLOTS, 8);
        ring.slot_for(7).push(9);
        ring.clear();

        assert_eq!(ring.get(7), None);
        assert_eq!(ring.oldest(), None);
        assert_eq!(ring.newest(), None);
    }
}
