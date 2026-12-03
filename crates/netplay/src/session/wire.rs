//! O que a sessão troca por datagrama: inputs com a janela de redundância,
//! acks, vantagem para a deriva, Ping e Pong, e os checksums que vão de carona.

use super::{
    Action, Notice, Role, Session, State, CHECKSUMS_KEPT, NO_ACK, PING_EVERY_US, RTT_ALPHA,
};
use crate::delay::{input_delay_for, should_reevaluate};
use crate::proto::{self, Control, InputPacket, PacketType};
use crate::{Frame, MAX_REDUNDANCY};

impl Session {
    pub(super) fn ping(&mut self, now_us: u64, out: &mut Vec<Action>) {
        let Some(next) = self.next_ping_us else {
            return;
        };
        if now_us < next {
            return;
        }
        self.next_ping_us = Some(now_us.saturating_add(PING_EVERY_US));
        out.push(Action::Send(self.encode_ping(PacketType::Ping, now_us)));
    }

    pub(super) fn encode_ping(&self, kind: PacketType, ping_us: u64) -> Vec<u8> {
        let packet = InputPacket {
            kind,
            current_frame: self.current,
            ack_frame: self.ack_frame(),
            local_advantage: 0,
            inputs: Vec::new(),
            checksum: None,
            analog: None,
            ping_us: Some(ping_us),
        };
        let mut bytes = Vec::with_capacity(proto::HEADER_BYTES + 8);
        proto::encode(&packet, &mut bytes);
        bytes
    }

    fn ack_frame(&self) -> Frame {
        self.queue
            .last_confirmed(self.remote_port)
            .unwrap_or(NO_ACK)
    }

    fn local_advantage(&self) -> i8 {
        let advantage = i64::from(self.current) - i64::from(self.remote_current);
        advantage.clamp(i64::from(i8::MIN), i64::from(i8::MAX)) as i8
    }

    /// Manda os inputs locais que o peer ainda não confirmou, do primeiro que
    /// falta a ele em diante, no máximo 16: começar pelo mais antigo garante
    /// que nenhum frame fica para trás quando a fila passa de 16.
    pub(super) fn send_inputs(&mut self, out: &mut Vec<Action>) {
        let Some((newest, _)) = self.last_local else {
            return;
        };
        let missing = self
            .remote_ack
            .map_or(self.start, |ack| ack.saturating_add(1))
            .max(self.start);
        let from = missing.min(newest);
        let through = newest.min(from.saturating_add(MAX_REDUNDANCY as Frame - 1));
        let inputs = self
            .queue
            .window(self.local_port, through, from.checked_sub(1));
        let packet = InputPacket {
            kind: PacketType::Input,
            current_frame: through,
            ack_frame: self.ack_frame(),
            local_advantage: self.local_advantage(),
            inputs,
            checksum: self.next_checksum_to_send(),
            analog: None,
            ping_us: None,
        };
        let mut bytes = Vec::with_capacity(proto::MAX_PACKET_BYTES);
        proto::encode(&packet, &mut bytes);
        out.push(Action::Send(bytes));
    }

    pub(super) fn on_pong(&mut self, ping_us: Option<u64>, now_us: u64, out: &mut Vec<Action>) {
        // Carimbo do futuro é lixo.
        let Some(sample) = ping_us.and_then(|sent| now_us.checked_sub(sent)) else {
            return;
        };
        let sample = sample.min(u64::from(u32::MAX)) as f64;
        self.rtt_us = Some(match self.rtt_us {
            None => sample,
            Some(rtt) => rtt + RTT_ALPHA * (sample - rtt),
        });
        if self.cfg.role != Role::Host || !self.in_match() {
            return;
        }
        let rtt = self.rtt();
        if should_reevaluate(self.rtt_eval_base, rtt, self.cfg.frame_us) {
            self.rtt_eval_base = rtt;
            let frames = input_delay_for(rtt, self.cfg.frame_us);
            if frames != self.input_delay {
                self.change_input_delay(frames, out);
            }
        }
    }

    pub(super) fn on_input(&mut self, packet: &InputPacket, out: &mut Vec<Action>) {
        if !self.started {
            return;
        }
        // Do mais novo ao mais velho; abaixo do primeiro não confirmado tudo já está na fila.
        for (back, &input) in packet.inputs.iter().rev().enumerate() {
            let Some(frame) = packet.current_frame.checked_sub(back as Frame) else {
                break;
            };
            if frame < self.first_unconfirmed {
                break;
            }
            if !self
                .queue
                .add_confirmed(self.remote_port, frame, input, self.current)
                || frame >= self.current
            {
                continue;
            }
            let used = frame
                .checked_sub(self.used_base)
                .and_then(|i| self.used.get(i as usize));
            if used.is_some_and(|used| used[self.remote_port] != input) {
                self.schedule_rollback(frame);
            }
        }
        self.remote_current = self.remote_current.max(packet.current_frame);
        if packet.ack_frame != NO_ACK {
            self.remote_ack = Some(
                self.remote_ack
                    .map_or(packet.ack_frame, |ack| ack.max(packet.ack_frame)),
            );
        }
        self.refresh_confirmed();
        let drift = self
            .drift
            .observe(self.local_advantage(), packet.local_advantage);
        self.slowdown = drift.slowdown;
        self.drift_stall = drift.stall;
        self.drift_frames = drift.ema_frames;
        if let Some((frame, sum)) = packet.checksum {
            self.store_remote_checksum(frame, sum);
        }
        self.compare_checksums(out);
    }

    /// O checksum local confirmado mais recente que ainda não foi mandado.
    fn next_checksum_to_send(&mut self) -> Option<(Frame, u32)> {
        let confirmed_below = self.first_unconfirmed;
        let last_sent = self.last_sent_checksum;
        let next = self
            .checksums
            .iter()
            .rev()
            .find(|&&(frame, _)| frame < confirmed_below && last_sent.is_none_or(|s| frame > s))
            .copied();
        if let Some((frame, _)) = next {
            self.last_sent_checksum = Some(frame);
        }
        next
    }

    fn store_remote_checksum(&mut self, frame: Frame, sum: u32) {
        if let Some(entry) = self.remote_checksums.iter_mut().find(|(f, _)| *f == frame) {
            entry.1 = sum;
            return;
        }
        if self.remote_checksums.len() == CHECKSUMS_KEPT {
            self.remote_checksums.pop_front();
        }
        self.remote_checksums.push_back((frame, sum));
    }

    /// Compara cada checksum do peer com o local do mesmo frame, quando esse já
    /// está confirmado (todas as portas confirmadas até ele).
    pub(super) fn compare_checksums(&mut self, out: &mut Vec<Action>) {
        let mut i = 0;
        while i < self.remote_checksums.len() {
            let (frame, remote) = self.remote_checksums[i];
            let local = (frame < self.first_unconfirmed)
                .then(|| self.checksums.iter().find(|(f, _)| *f == frame))
                .flatten()
                .map(|&(_, sum)| sum);
            let Some(local) = local else {
                i += 1;
                continue;
            };
            self.remote_checksums.remove(i);
            if local != remote {
                self.on_desync(frame, out);
            }
        }
    }

    /// O convidado pede o estado ao host; o host só avisa.
    fn on_desync(&mut self, frame: Frame, out: &mut Vec<Action>) {
        if self.awaiting_resync {
            return;
        }
        out.push(Action::Notify(Notice::Desync { frame }));
        if self.cfg.role == Role::Guest {
            out.push(Action::SendControl(Control::ResyncReq {
                frame: self.first_unconfirmed,
            }));
            self.awaiting_resync = true;
            if self.state != State::Paused {
                self.state = State::Resyncing;
            }
        }
    }
}
