//! Testes de um lado só da sessão, com o filho reduzido ao mínimo: o que o par
//! simulado de `tests/sim.rs` não deixa ver de perto.

use super::*;
use crate::proto::{InputPacket, NO_ACK};
use crate::PROTOCOL_VERSION;

/// Período de um frame a 60 fps, em µs.
const FRAME: u64 = 16_667;

fn hello(role: Role) -> Hello {
    Hello {
        protocol_version: PROTOCOL_VERSION,
        app_version: "0.1.19".into(),
        os: "windows".into(),
        arch: "x86_64".into(),
        core_id: "snes9x".into(),
        library_version: "1.62".into(),
        serialization_quirks: 0,
        state_size: 1,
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

fn config(role: Role) -> Config {
    Config {
        role,
        local_port: if role == Role::Host { 0 } else { 1 },
        ports: 2,
        input_delay: None,
        frame_us: FRAME as u32,
        state_size_hint: 1,
        has_system_ram: true,
        max_rollback: MAX_ROLLBACK,
        manifest: manifest(),
        options: Vec::new(),
    }
}

/// O filho no mínimo: um byte no anel a cada `SaveState`. Devolve as ações
/// para o teste olhar.
fn exec(session: &mut Session, out: Vec<Action>) -> Vec<Action> {
    for action in &out {
        if let Action::SaveState { frame } = action {
            session.ring_slot(*frame).push(1);
        }
    }
    out
}

/// Host em Running no frame 0, com atraso 0 (RTT 0).
fn running_host() -> Session {
    let mut host = Session::new(config(Role::Host));
    let mut out = Vec::new();
    host.begin(hello(Role::Host), 0, &mut out);
    host.receive_control(Control::Hello(hello(Role::Guest)), 0, &mut out);
    host.receive_control(Control::ContentOk, 0, &mut out);
    host.provide_initial_state(0, vec![0], Vec::new(), &mut out);
    host.receive_control(Control::Ready { rtt_us: 0 }, 0, &mut out);
    assert_eq!(*host.state(), State::Running);
    host
}

/// Convidado em Running no frame 0, com atraso 0.
fn running_guest() -> Session {
    let mut guest = Session::new(config(Role::Guest));
    let mut out = Vec::new();
    guest.begin(hello(Role::Guest), 0, &mut out);
    guest.receive_control(Control::Hello(hello(Role::Host)), 0, &mut out);
    guest.receive_control(Control::Manifest(manifest()), 0, &mut out);
    guest.provide_content(Some(manifest()), &mut out);
    let state = Control::State {
        frame: 0,
        bytes: vec![0],
    };
    guest.receive_control(state, 0, &mut out);
    let delay = Control::InputDelay {
        frames: 0,
        manual: false,
    };
    guest.receive_control(delay, 0, &mut out);
    guest.receive_control(Control::Ready { rtt_us: 0 }, 0, &mut out);
    assert_eq!(*guest.state(), State::Running);
    guest
}

/// Datagrama de input do peer, um input por frame até `current_frame`.
fn datagram(
    current_frame: Frame,
    ack_frame: Frame,
    inputs: Vec<Input>,
    checksum: Option<(Frame, u32)>,
) -> Vec<u8> {
    let packet = InputPacket {
        kind: PacketType::Input,
        current_frame,
        ack_frame,
        local_advantage: 0,
        inputs,
        checksum,
        analog: None,
        ping_us: None,
    };
    let mut bytes = Vec::new();
    proto::encode(&packet, &mut bytes);
    bytes
}

fn tick(session: &mut Session, now_us: u64) -> Vec<Action> {
    let mut out = Vec::new();
    session.tick(1, now_us, &mut out);
    exec(session, out)
}

#[test]
fn serving_a_resync_stalls_until_the_state_is_provided() {
    let mut host = running_host();
    let mut now = 0;
    for _ in 0..3 {
        now += FRAME;
        tick(&mut host, now);
    }
    assert_eq!(host.current_frame(), 3);
    let mut out = Vec::new();
    host.receive_control(Control::ResyncReq { frame: 0 }, now, &mut out);
    assert_eq!(
        out,
        vec![
            Action::LoadState { frame: 0 },
            Action::ServeResync { frame: 0 }
        ]
    );
    // Sem `provide_resync_state`, o core está no frame 0: nada roda.
    for _ in 0..2 {
        now += FRAME;
        let out = tick(&mut host, now);
        assert!(out.contains(&Action::Stall));
        assert!(
            !out.iter()
                .any(|a| matches!(a, Action::RunFrame { .. } | Action::LoadState { .. })),
            "rodou frame com o ServeResync sem resposta: {out:?}"
        );
    }
    assert_eq!(host.current_frame(), 3);
    let mut out = Vec::new();
    host.provide_resync_state(0, vec![0], &mut out);
    let out = exec(&mut host, out);
    assert!(matches!(
        out.first(),
        Some(Action::SendControl(Control::ResyncState { frame: 0, .. }))
    ));
    now += FRAME;
    let out = tick(&mut host, now);
    assert!(out.contains(&Action::RunFrame {
        frame: 3,
        inputs: [1, 0],
        live: true,
    }));
}

#[test]
fn the_host_counts_resync_requests() {
    let serve = |host: &mut Session, now_us: u64| {
        let mut out = Vec::new();
        host.receive_control(Control::ResyncReq { frame: 0 }, now_us, &mut out);
        let served = out == vec![Action::ServeResync { frame: 0 }];
        if served {
            host.provide_resync_state(0, vec![0], &mut Vec::new());
        }
        (served, out)
    };

    // O terceiro pedido em 60 s encerra.
    let mut host = running_host();
    assert!(serve(&mut host, 1_000_000).0);
    assert!(serve(&mut host, 2_000_000).0);
    let (served, out) = serve(&mut host, 3_000_000);
    assert!(!served);
    assert_eq!(
        out,
        vec![
            Action::SendControl(Control::Bye {
                reason: EndReason::Desync
            }),
            Action::Ended(EndReason::Desync),
        ]
    );

    // Mais de 60 s depois do primeiro, o primeiro já não conta.
    let mut host = running_host();
    for now_us in [1_000_000, 2_000_000, 61_500_000] {
        assert!(serve(&mut host, now_us).0, "pedido em {now_us} recusado");
    }
    assert_eq!(*host.state(), State::Running);
}

/// Convidado que rodou o frame 0 (checksum 111) e recebeu do host o checksum
/// 222 do mesmo frame: pediu a ressinc.
fn guest_awaiting_resync() -> Session {
    let mut guest = running_guest();
    let out = tick(&mut guest, FRAME);
    assert!(out.contains(&Action::Checksum { frame: 0 }));
    let mut out = Vec::new();
    guest.report_checksum(0, 111, &mut out);
    guest.receive(
        &datagram(0, NO_ACK, vec![0], Some((0, 222))),
        FRAME,
        &mut out,
    );
    assert!(out.contains(&Action::SendControl(Control::ResyncReq { frame: 1 })));
    guest
}

#[test]
fn resync_state_must_be_asked_for_and_in_range() {
    // Um estado que ninguém pediu é ignorado.
    let mut guest = running_guest();
    let mut out = Vec::new();
    let state = Control::ResyncState {
        frame: 0,
        bytes: vec![0],
    };
    guest.receive_control(state, 1, &mut out);
    assert!(out.is_empty(), "{out:?}");

    // Depois do pedido, um frame que o host não poderia ter servido encerra: o
    // input local mais novo é o do frame 0, então o host confirmou no máximo
    // até ele e serve no máximo o frame 1.
    let mut guest = guest_awaiting_resync();
    let mut out = Vec::new();
    let state = Control::ResyncState {
        frame: 2,
        bytes: vec![0],
    };
    guest.receive_control(state, 2 * FRAME, &mut out);
    let reason = EndReason::Error(ErrorKind::ResyncFrameOutOfRange);
    assert_eq!(
        out,
        vec![
            Action::SendControl(Control::Bye {
                reason: reason.clone()
            }),
            Action::Ended(reason),
        ]
    );

    // Dentro da faixa, carrega.
    let mut guest = guest_awaiting_resync();
    let mut out = Vec::new();
    let state = Control::ResyncState {
        frame: 1,
        bytes: vec![0],
    };
    guest.receive_control(state, 2 * FRAME, &mut out);
    assert_eq!(
        out.first(),
        Some(&Action::LoadExternalState {
            frame: 1,
            bytes: vec![0]
        })
    );
    assert!(out.contains(&Action::Notify(Notice::Resynced { frame: 1 })));
}

#[test]
fn absurd_frame_or_ack_counts_as_dropped() {
    let mut host = running_host();
    let mut out = Vec::new();
    // Atraso 0, antes do primeiro tick: nenhum input local foi mandado ainda.
    host.receive(&datagram(0, 0, vec![5], None), 1, &mut out);
    assert_eq!(host.stats().dropped_packets, 1);
    tick(&mut host, FRAME);
    // current = 1: o frame 66 passa da janela de 64.
    host.receive(&datagram(66, NO_ACK, vec![5], None), FRAME, &mut out);
    assert_eq!(host.stats().dropped_packets, 2);
    // Ack do frame 5, mas o input local mais novo é o do frame 0.
    host.receive(&datagram(0, 5, vec![5], None), FRAME, &mut out);
    assert_eq!(host.stats().dropped_packets, 3);
    // Um pacote são passa e confirma o frame 0.
    host.receive(&datagram(0, 0, vec![5], None), FRAME, &mut out);
    assert_eq!(host.stats().dropped_packets, 3);
    assert_eq!(host.first_unconfirmed, 1);
    assert_eq!(host.remote_ack, Some(0));
}

#[test]
fn guest_delay_choice_is_only_a_request() {
    let mut guest = running_guest();
    let mut out = Vec::new();
    guest.set_input_delay(3, &mut out);
    let request = Control::InputDelay {
        frames: 3,
        manual: true,
    };
    assert_eq!(out, vec![Action::SendControl(request.clone())]);
    assert_eq!(guest.stats().input_delay, 0, "o convidado aplicou sozinho");

    // O host aplica o pedido e ecoa; um pedido "automático" não existe.
    let mut host = running_host();
    let mut out = Vec::new();
    host.receive_control(request.clone(), 1, &mut out);
    assert_eq!(
        out,
        vec![
            Action::SendControl(request.clone()),
            Action::Notify(Notice::InputDelay(3)),
        ]
    );
    let mut out = Vec::new();
    let automatic = Control::InputDelay {
        frames: 1,
        manual: false,
    };
    host.receive_control(automatic, 2, &mut out);
    assert!(out.is_empty());
    assert_eq!(host.stats().input_delay, 3);

    // O convidado só muda com o eco.
    let mut out = Vec::new();
    guest.receive_control(request, 3, &mut out);
    assert_eq!(out, vec![Action::Notify(Notice::InputDelay(3))]);
    assert_eq!(guest.stats().input_delay, 3);
}

#[test]
fn swap_sides_is_host_authoritative_and_flips_ports_cleanly() {
    let mut host = running_host();
    let mut guest = running_guest();
    assert_eq!(host.active_local_port(), 0);
    assert_eq!(guest.active_local_port(), 1);

    // Convidado pede a troca: só sai `SwapSidesReq`, sem mudar localmente.
    let mut out = Vec::new();
    guest.swap_sides(&mut out);
    assert_eq!(out, vec![Action::SendControl(Control::SwapSidesReq)]);
    assert_eq!(guest.active_local_port(), 1);

    // Host recebe o pedido, agenda o frame futuro e notifica a nova porta (1).
    let mut host_out = Vec::new();
    host.receive_control(Control::SwapSidesReq, 1, &mut host_out);
    assert_eq!(host.active_local_port(), 1);
    let swap_ctrl = host_out
        .iter()
        .find_map(|a| match a {
            Action::SendControl(c @ Control::SwapSides { .. }) => Some(c.clone()),
            _ => None,
        })
        .expect("o host emite Control::SwapSides");
    let Control::SwapSides {
        effective_frame,
        swapped,
    } = swap_ctrl
    else {
        unreachable!();
    };
    assert!(swapped);
    assert!(
        host_out.contains(&Action::Notify(Notice::SidesSwapped { local_port: 1 })),
        "o host avisa que foi para a porta 1"
    );

    // Convidado recebe `SwapSides` e passa para a porta 0.
    let mut guest_out = Vec::new();
    guest.receive_control(swap_ctrl, 2, &mut guest_out);
    assert_eq!(guest.active_local_port(), 0);
    assert!(guest_out.contains(&Action::Notify(Notice::SidesSwapped { local_port: 0 })));

    // Avança os dois lados trocando pacotes reais além de `effective_frame`:
    // antes dele, host=0x11 sai na porta 0 e guest=0x22 na porta 1; a partir
    // dele, guest=0x22 sai na porta 0 e host=0x11 na porta 1.
    let total_frames = effective_frame + 6;
    let mut host_applied = vec![[0; MAX_PORTS]; total_frames as usize];
    let mut guest_applied = vec![[0; MAX_PORTS]; total_frames as usize];
    let record_runs = |actions: &[Action], table: &mut Vec<[Input; MAX_PORTS]>| {
        for a in actions {
            if let Action::RunFrame { frame, inputs, .. } = a {
                if let Some(slot) = table.get_mut(*frame as usize) {
                    *slot = *inputs;
                }
            }
        }
    };
    for f in 0..total_frames {
        let t = (f as u64 + 1) * FRAME;
        let mut h_actions = Vec::new();
        host.tick(0x11, t, &mut h_actions);
        let h_actions = exec(&mut host, h_actions);
        record_runs(&h_actions, &mut host_applied);

        let mut g_actions = Vec::new();
        guest.tick(0x22, t, &mut g_actions);
        let g_actions = exec(&mut guest, g_actions);
        record_runs(&g_actions, &mut guest_applied);

        for a in &h_actions {
            if let Action::Send(bytes) = a {
                let mut r = Vec::new();
                guest.receive(bytes, t, &mut r);
                let r = exec(&mut guest, r);
                record_runs(&r, &mut guest_applied);
            }
        }
        for a in &g_actions {
            if let Action::Send(bytes) = a {
                let mut r = Vec::new();
                host.receive(bytes, t, &mut r);
                let r = exec(&mut host, r);
                record_runs(&r, &mut host_applied);
            }
        }
    }
    // Executa qualquer rollback pendente agendado no último datagrama recebido.
    for side in [
        (&mut host, &mut host_applied),
        (&mut guest, &mut guest_applied),
    ] {
        let mut extra = Vec::new();
        side.0
            .tick(0, (total_frames as u64 + 1) * FRAME, &mut extra);
        let extra = exec(side.0, extra);
        record_runs(&extra, side.1);
    }

    for check_f in 0..(effective_frame + 4) {
        let expected = if check_f < effective_frame {
            [0x11, 0x22]
        } else {
            [0x22, 0x11]
        };
        assert_eq!(
            host_applied[check_f as usize], expected,
            "host frame {check_f}"
        );
        assert_eq!(
            guest_applied[check_f as usize], expected,
            "guest frame {check_f}"
        );
    }
}
