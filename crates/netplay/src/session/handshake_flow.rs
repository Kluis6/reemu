//! Handshake da sessão: Hello dos dois lados, manifesto e opções do host,
//! conteúdo confirmado pelo convidado, estado do primeiro frame e Ready.

use super::{Action, EndReason, Notice, Role, Session, State};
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
            Err(_) => self.finish(EndReason::Incompatible, true, out),
            Ok(compat) => {
                if let Some(warning) = compat.version_warning {
                    out.push(Action::Notify(Notice::VersionWarning(warning)));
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

    pub(super) fn on_content_ok(&mut self, out: &mut Vec<Action>) {
        if self.cfg.role == Role::Host && self.state == State::Handshake && !self.started {
            out.push(Action::ServeInitialState);
        }
    }

    /// Convidado: o estado do primeiro frame da partida.
    pub(super) fn on_initial_state(&mut self, frame: Frame, bytes: Vec<u8>, out: &mut Vec<Action>) {
        if self.cfg.role != Role::Guest || self.state != State::Handshake || self.started {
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
        if self.cfg.role == Role::Host {
            let frames = input_delay_for(rtt_us, self.cfg.frame_us);
            self.input_delay = frames;
            self.rtt_eval_base = rtt_us;
            out.push(Action::SendControl(Control::InputDelay { frames }));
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
        self.last_local = None;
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
        self.last_local = (delay > 0).then(|| (self.start + delay - 1, 0));
        self.refresh_confirmed();
    }
}
