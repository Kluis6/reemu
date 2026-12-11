//! Handshake da sessão: Hello dos dois lados, manifesto e opções do host,
//! conteúdo confirmado pelo convidado, estado do primeiro frame e Ready.

use super::{Action, EndReason, ErrorKind, Notice, Role, Session, State, MAX_START_FRAME};
use crate::delay::input_delay_for;
use crate::handshake::{check_hello, Hello, Manifest};
use crate::input::InputQueue;
use crate::proto::Control;
use crate::{Frame, MAX_PORTS};

impl Session {
    pub(super) fn on_hello(&mut self, remote: Hello, out: &mut Vec<Action>) {
        if self.state != State::Handshake || self.started {
            return;
        }
        let result = match &self.local_hello {
            Some(local) => check_hello(local, &remote),
            None => {
                self.early_hello = Some(remote);
                return;
            }
        };
        match result {
            Err(why) => self.finish(EndReason::Incompatible(why), true, out),
            Ok(compat) => {
                if let Some((local, remote)) = compat.version_warning {
                    out.push(Action::Notify(Notice::VersionWarning { local, remote }));
                }
                if self.cfg.role == Role::Host {
                    out.push(Action::SendControl(Control::Manifest(
                        self.cfg.manifest.clone(),
                    )));
                    out.push(Action::SendControl(Control::Options(
                        self.cfg.options.clone(),
                    )));
                }
            }
        }
    }

    pub(super) fn on_manifest(&mut self, manifest: Manifest, out: &mut Vec<Action>) {
        if self.cfg.role != Role::Guest
            || self.state != State::Handshake
            || self.host_manifest.is_some()
        {
            return;
        }
        self.host_manifest = Some(manifest.clone());
        out.push(Action::LookUpContent(manifest));
    }

    /// Convidado: as opções do core do host, para o filho aplicar antes do
    /// estado inicial. Só no handshake: opção trocada no meio da partida
    /// desincronizaria os dois lados.
    pub(super) fn on_options(&mut self, options: Vec<(String, String)>, out: &mut Vec<Action>) {
        if self.cfg.role != Role::Guest || self.state != State::Handshake || self.started {
            return;
        }
        out.push(Action::ApplyOptions(options.clone()));
        self.peer_options = options;
    }

    pub(super) fn on_content_ok(&mut self, out: &mut Vec<Action>) {
        if self.cfg.role == Role::Host && self.state == State::Handshake && !self.started {
            out.push(Action::ServeInitialState);
        }
    }

    pub(super) fn on_request_rom(&mut self, out: &mut Vec<Action>) {
        if self.cfg.role != Role::Host || self.state != State::Handshake || self.started {
            return;
        }
        if !self.cfg.manifest.rom_offer
            || self.cfg.manifest.rom_size == 0
            || self.cfg.manifest.rom_size > crate::MAX_ROM_OFFER_BYTES
        {
            self.finish(
                EndReason::Incompatible(crate::handshake::Incompatible::Content),
                true,
                out,
            );
            return;
        }
        if self.rom_served {
            return;
        }
        self.rom_served = true;
        out.push(Action::ServeRom);
    }

    /// Convidado: o estado do primeiro frame da partida.
    pub(super) fn on_initial_state(&mut self, frame: Frame, bytes: Vec<u8>, out: &mut Vec<Action>) {
        if self.cfg.role != Role::Guest || self.state != State::Handshake || self.started {
            return;
        }
        // Frame vindo da rede: perto do topo, as contas dos frames estourariam.
        if frame > MAX_START_FRAME {
            self.finish(EndReason::Error(ErrorKind::StartFrameTooHigh), true, out);
            return;
        }
        out.push(Action::LoadExternalState { frame, bytes });
        self.start_match(frame);
        out.push(Action::SendControl(Control::Ready { rtt_us: self.rtt() }));
    }

    pub(super) fn on_ready(&mut self, rtt_us: u32, out: &mut Vec<Action>) {
        if !self.started || self.state != State::Handshake {
            return;
        }
        // O host decide: o atraso escolhido, se houver, senão o do RTT.
        if self.cfg.role == Role::Host {
            if !self.delay_manual {
                self.input_delay = input_delay_for(rtt_us, self.cfg.frame_us);
            }
            self.rtt_eval_base = rtt_us;
            out.push(Action::SendControl(Control::InputDelay {
                frames: self.input_delay,
                manual: self.delay_manual,
            }));
            out.push(Action::SendControl(Control::Ready { rtt_us }));
        }
        self.enter_running();
    }

    /// Zera a partida no frame inicial.
    pub(super) fn start_match(&mut self, frame: Frame) {
        self.started = true;
        self.start = frame;
        self.current = frame;
        self.queue = InputQueue::new(MAX_PORTS);
        self.ring.clear();
        self.used.clear();
        self.used_base = frame;
        self.first_unconfirmed = frame;
        self.discard_floor = 0;
        self.remote_current = frame;
        self.remote_frontier = frame;
        self.segment_turn = 0;
        self.last_local = None;
        self.swaps.clear();
    }

    /// Os primeiros `input_delay` frames da porta local saem confirmados com 0:
    /// ninguém apertou nada antes de a partida começar.
    fn enter_running(&mut self) {
        self.state = State::Running;
        let delay = Frame::from(self.input_delay);
        for frame in self.start..self.start.saturating_add(delay) {
            self.queue
                .add_confirmed(self.local_port, frame, 0, self.current);
        }
        self.last_local = (delay > 0).then(|| (self.start.saturating_add(delay - 1), 0));
        self.refresh_confirmed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Config;
    use crate::{MAX_ROLLBACK, PROTOCOL_VERSION};

    fn hello(role: Role) -> Hello {
        Hello {
            protocol_version: PROTOCOL_VERSION,
            app_version: "0.1.19".into(),
            os: "windows".into(),
            arch: "x86_64".into(),
            core_id: "snes9x".into(),
            library_version: "1.62".into(),
            serialization_quirks: 0,
            state_size: 12,
            fps: 60.0,
            sample_rate: 32_040.0,
            role,
        }
    }

    fn manifest() -> Manifest {
        Manifest {
            system: "snes".into(),
            rom_size: 524_288,
            crc32: 0xDEAD_BEEF,
            md5: "aaaa".into(),
            sha1: None,
            bios: Vec::new(),
            rom_offer: false,
        }
    }

    /// Convidado que recebe do host o estado inicial do `frame`.
    fn guest_with_initial_frame(frame: Frame) -> (Session, Vec<Action>) {
        let mut session = Session::new(Config {
            role: Role::Guest,
            local_port: 1,
            ports: 2,
            input_delay: None,
            frame_us: 16_667,
            state_size_hint: 12,
            has_system_ram: true,
            max_rollback: MAX_ROLLBACK,
            manifest: manifest(),
            options: Vec::new(),
        });
        let mut out = Vec::new();
        session.begin(hello(Role::Guest), 0, &mut out);
        session.receive_control(Control::Hello(hello(Role::Host)), 1, &mut out);
        session.receive_control(Control::Manifest(manifest()), 2, &mut out);
        session.provide_content(Some(manifest()), &mut out);
        out.clear();
        let state = Control::State {
            frame,
            bytes: vec![0; 12],
        };
        session.receive_control(state, 3, &mut out);
        (session, out)
    }

    #[test]
    fn initial_frame_near_the_top_ends_with_error() {
        let (mut session, out) = guest_with_initial_frame(Frame::MAX - 1);
        assert_eq!(
            out,
            vec![
                Action::SendControl(Control::Bye {
                    reason: EndReason::Error(ErrorKind::StartFrameTooHigh)
                }),
                Action::Ended(EndReason::Error(ErrorKind::StartFrameTooHigh)),
            ]
        );
        // Depois do fim, nada: nem pânico de soma, nem laço de bilhões de frames.
        let mut out = Vec::new();
        let delay = Control::InputDelay {
            frames: 4,
            manual: false,
        };
        session.receive_control(delay, 4, &mut out);
        session.receive_control(Control::Ready { rtt_us: 0 }, 5, &mut out);
        session.tick(1, 6, &mut out);
        assert!(out.is_empty());
        assert_eq!(
            *session.state(),
            State::Ended(EndReason::Error(ErrorKind::StartFrameTooHigh))
        );
    }

    #[test]
    fn initial_frame_at_the_limit_proceeds() {
        let (mut session, out) = guest_with_initial_frame(MAX_START_FRAME);
        assert!(matches!(
            out.first(),
            Some(Action::LoadExternalState { frame, .. }) if *frame == MAX_START_FRAME
        ));
        let mut out = Vec::new();
        let delay = Control::InputDelay {
            frames: 4,
            manual: false,
        };
        session.receive_control(delay, 4, &mut out);
        session.receive_control(Control::Ready { rtt_us: 0 }, 5, &mut out);
        assert_eq!(*session.state(), State::Running);
        session.tick(1, 6, &mut out);
        assert!(out.contains(&Action::RunFrame {
            frame: MAX_START_FRAME,
            inputs: [0, 0],
            live: true,
        }));
    }

    #[test]
    fn request_rom_is_refused_without_offer_or_over_limit_and_served_once_when_offered() {
        // Sem oferta: termina com Incompatible(Content) e manda Bye.
        let mut host_no_offer = Session::new(Config {
            role: Role::Host,
            local_port: 0,
            ports: 2,
            input_delay: None,
            frame_us: 16_667,
            state_size_hint: 12,
            has_system_ram: true,
            max_rollback: MAX_ROLLBACK,
            manifest: manifest(),
            options: vec![("k".into(), "v".into())],
        });
        let mut out = Vec::new();
        host_no_offer.begin(hello(Role::Host), 0, &mut out);
        out.clear();
        host_no_offer.receive_control(Control::RequestRom, 10, &mut out);
        assert_eq!(
            out,
            vec![
                Action::SendControl(Control::Bye {
                    reason: EndReason::Incompatible(crate::handshake::Incompatible::Content),
                }),
                Action::Ended(EndReason::Incompatible(
                    crate::handshake::Incompatible::Content
                )),
            ]
        );

        // Com oferta acima de 64 MiB: também recusa.
        let mut big = manifest();
        big.rom_offer = true;
        big.rom_size = crate::MAX_ROM_OFFER_BYTES + 1;
        let mut host_big = Session::new(Config {
            role: Role::Host,
            local_port: 0,
            ports: 2,
            input_delay: None,
            frame_us: 16_667,
            state_size_hint: 12,
            has_system_ram: true,
            max_rollback: MAX_ROLLBACK,
            manifest: big,
            options: Vec::new(),
        });
        out.clear();
        host_big.begin(hello(Role::Host), 0, &mut out);
        out.clear();
        host_big.receive_control(Control::RequestRom, 10, &mut out);
        assert!(matches!(
            host_big.state(),
            State::Ended(EndReason::Incompatible(
                crate::handshake::Incompatible::Content
            ))
        ));

        // Com oferta válida: pede ServeRom uma única vez, envia Manifesto +
        // Opções + Rom e conclui o handshake quando o convidado sobe com Hello.
        let mut offered = manifest();
        offered.rom_offer = true;
        offered.rom_size = 4;
        let mut host = Session::new(Config {
            role: Role::Host,
            local_port: 0,
            ports: 2,
            input_delay: None,
            frame_us: 16_667,
            state_size_hint: 12,
            has_system_ram: true,
            max_rollback: MAX_ROLLBACK,
            manifest: offered.clone(),
            options: vec![("opt".into(), "1".into())],
        });
        out.clear();
        host.begin(hello(Role::Host), 0, &mut out);
        out.clear();
        host.receive_control(Control::RequestRom, 10, &mut out);
        assert_eq!(out, vec![Action::ServeRom]);

        // Pedido duplicado não amplifica.
        out.clear();
        host.receive_control(Control::RequestRom, 11, &mut out);
        assert!(out.is_empty());

        host.provide_rom(vec![1, 2, 3, 4], &mut out);
        assert_eq!(
            out,
            vec![
                Action::SendControl(Control::Manifest(offered)),
                Action::SendControl(Control::Options(vec![("opt".into(), "1".into())])),
                Action::SendControl(Control::Rom {
                    bytes: vec![1, 2, 3, 4]
                }),
            ]
        );

        out.clear();
        host.receive_control(Control::Hello(hello(Role::Guest)), 20, &mut out);
        host.receive_control(Control::ContentOk, 25, &mut out);
        assert!(out.contains(&Action::ServeInitialState));
    }
}
