//! Dois pares de sessão sobre um link simulado: convergência com e sem perda,
//! teto de rollback, deriva, desync com ressinc, pausa, silêncio, atraso de
//! input, handshake e tamanho dos pacotes.

mod common;

use common::{assert_converged, run_match, Link, MatchConfig, Peer, Tamper, TamperKind, FRAME_US};
use netplay::delay::input_delay_for;
use netplay::proto::MAX_PACKET_BYTES;
use netplay::{EndReason, Notice, State, MAX_ROLLBACK};

/// 30 ms de ida, jitter de 15 ms, 10% de perda, 5% de reordenação.
fn lossy() -> MatchConfig {
    MatchConfig {
        frames: 3000,
        delay: 2,
        link: Link::new(30_000, 15_000, 10, 5, 7),
        ..MatchConfig::default()
    }
}

fn rollback_max(peer: &Peer) -> u32 {
    peer.session.stats().rollback_max
}

/// (instante, frame) do primeiro aviso que satisfaz `pred`.
fn first_notice(peer: &Peer, pred: impl Fn(&Notice) -> bool) -> Option<(u64, u32)> {
    peer.notices
        .iter()
        .position(pred)
        .map(|i| peer.notice_at[i])
}

fn count_notices(peer: &Peer, pred: impl Fn(&Notice) -> bool) -> usize {
    peer.notices.iter().filter(|n| pred(n)).count()
}

#[test]
fn lockstep_without_loss_converges() {
    let peers = run_match(MatchConfig {
        frames: 600,
        delay: 2,
        link: Link::clean(20_000),
        ..MatchConfig::default()
    });
    for peer in &peers {
        assert_eq!(peer.ended, None);
        assert!(rollback_max(peer) <= MAX_ROLLBACK);
    }
    assert_converged(&peers);
}

#[test]
fn lossy_link_still_converges() {
    let peers = run_match(lossy());
    for peer in &peers {
        assert_eq!(peer.ended, None);
        assert!(rollback_max(peer) <= MAX_ROLLBACK);
    }
    // A perda e o jitter forçam predições erradas: o teste exercita o rollback.
    assert!(peers.iter().any(|p| !p.rollbacks.is_empty()));
    assert_converged(&peers);
}

#[test]
fn rollback_never_exceeds_the_cap() {
    // 20 frames sem nada do host chegar ao convidado. Botões mudando a cada
    // frame: um input perdido para sempre vira máquinas diferentes, não sorte
    // de predição.
    let peers = run_match(MatchConfig {
        frames: 900,
        delay: 2,
        link: Link::clean(20_000),
        cut_at: Some((300, Some(0), 20 * u64::from(FRAME_US))),
        change_every: 1,
        ..MatchConfig::default()
    });
    assert!(peers.iter().any(|p| p.count("Stall") > 0), "ninguém parou");
    for peer in &peers {
        assert_eq!(peer.ended, None);
        assert!(
            rollback_max(peer) <= MAX_ROLLBACK,
            "rollback de {}",
            rollback_max(peer)
        );
    }
    assert_converged(&peers);
}

#[test]
fn drift_control_slows_the_fast_side() {
    let peers = run_match(MatchConfig {
        frames: 1800,
        delay: 2,
        link: Link::clean(20_000),
        speed: [1.02, 1.0],
        ..MatchConfig::default()
    });
    assert!(
        !peers[0].slowdowns.is_empty(),
        "o lado rápido não desacelerou"
    );
    assert!(peers[1].slowdowns.is_empty(), "o lado lento desacelerou");
    // Controle proporcional: só alcança o lado lento com slowdown 0,02, isto é,
    // com deriva de 0,02 / 0,005 + 0,5 = 4,5 frames; o teto é esse, abaixo do stall de 8.
    let drift = peers[0].session.stats().drift_frames;
    assert!(
        drift > 0.5 && drift < 5.0,
        "deriva de {drift} frames no fim"
    );
    assert_converged(&peers);
}

#[test]
fn drift_control_settles_small_drift() {
    let peers = run_match(MatchConfig {
        frames: 1800,
        delay: 2,
        link: Link::clean(20_000),
        speed: [1.005, 1.0],
        ..MatchConfig::default()
    });
    assert!(
        !peers[0].slowdowns.is_empty(),
        "o lado rápido não desacelerou"
    );
    assert!(peers[1].slowdowns.is_empty(), "o lado lento desacelerou");
    // Erro de regime do controle proporcional: 0,005 / 0,005 + 0,5 = 1,5 frame.
    let drift = peers[0].session.stats().drift_frames;
    assert!(drift < 2.0, "deriva de {drift} frames no fim");
    assert_converged(&peers);
}

#[test]
fn injected_divergence_is_detected_within_60_frames() {
    let peers = run_match(MatchConfig {
        frames: 600,
        delay: 2,
        link: Link::clean(20_000),
        diverge_at: Some((1, 200)),
        ..MatchConfig::default()
    });
    let (host, guest) = (&peers[0], &peers[1]);
    let (_, frame) = first_notice(guest, |n| matches!(n, Notice::Desync { .. }))
        .expect("o convidado não viu o desync");
    assert!(frame <= 260, "desync visto só no frame {frame}");
    assert!(host.count("ServeResync") >= 1);
    assert!(first_notice(guest, |n| matches!(n, Notice::Resynced { .. })).is_some());
    for peer in &peers {
        assert_eq!(peer.ended, None);
    }
    assert_converged(&peers);
}

#[test]
fn three_resyncs_in_a_minute_end_the_match() {
    let peers = run_match(MatchConfig {
        frames: 1500,
        delay: 2,
        link: Link::clean(20_000),
        diverge_at: Some((1, 200)),
        more_divergences: vec![(1, 500), (1, 800)],
        ..MatchConfig::default()
    });
    for peer in &peers {
        assert_eq!(peer.ended, Some(EndReason::Desync));
    }
    let guest = &peers[1];
    assert_eq!(
        count_notices(guest, |n| matches!(n, Notice::Resynced { .. })),
        2
    );
}

#[test]
fn pause_is_mirrored_and_resumable() {
    let peers = run_match(MatchConfig {
        frames: 600,
        delay: 2,
        link: Link::clean(20_000),
        pause_at: Some((100, 120)),
        ..MatchConfig::default()
    });
    let (host, guest) = (&peers[0], &peers[1]);
    assert!(guest.notices.contains(&Notice::PeerPaused { by: 0 }));
    assert!(guest.notices.contains(&Notice::PeerResumed));
    assert!(host.paused_ticks >= 120);
    assert!(guest.paused_ticks >= 100);
    for peer in &peers {
        assert_eq!(peer.runs_while_paused, 0, "frame rodou em pausa");
        assert_eq!(peer.ended, None);
        assert!(peer.session.current_frame() >= 600, "não voltou a avançar");
    }
    assert_converged(&peers);
}

#[test]
fn silence_marks_unstable_at_5s_and_ends_at_15s() {
    let peers = run_match(MatchConfig {
        frames: 100_000,
        delay: 2,
        link: Link::clean(20_000),
        cut_at: Some((100, None, u64::MAX)),
        ..MatchConfig::default()
    });
    // O último datagrama chega um atraso depois do corte; o aviso sai no tick seguinte.
    let slack = 20_000 + 2 * u64::from(FRAME_US);
    for peer in &peers {
        let cut = peer.cut_us.expect("o link não foi cortado");
        assert_eq!(
            count_notices(peer, |n| matches!(n, Notice::Unstable { .. })),
            1
        );
        let (at, _) = first_notice(peer, |n| matches!(n, Notice::Unstable { .. })).unwrap();
        assert!(
            at >= cut + 5_000_000 && at <= cut + 5_000_000 + slack,
            "instável em {at}"
        );
        assert_eq!(peer.ended, Some(EndReason::PeerLost));
        assert_eq!(peer.ended_count, 1);
        assert_eq!(peer.after_end, 0);
        let ended = peer.ended_at.unwrap();
        assert!(
            ended >= cut + 15_000_000 && ended <= cut + 15_000_000 + slack,
            "fim em {ended}"
        );
    }
}

#[test]
fn silence_while_paused_still_ends_the_match() {
    let peers = run_match(MatchConfig {
        frames: 100_000,
        delay: 2,
        link: Link::clean(20_000),
        pause_at: Some((100, u32::MAX)),
        cut_at: Some((100, None, u64::MAX)),
        ..MatchConfig::default()
    });
    assert!(peers[1].notices.contains(&Notice::PeerPaused { by: 0 }));
    for peer in &peers {
        let cut = peer.cut_us.expect("o link não foi cortado");
        assert_eq!(peer.ended, Some(EndReason::PeerLost));
        assert_eq!(peer.ended_count, 1);
        assert_eq!(peer.after_end, 0);
        assert!(
            peer.stall_times.iter().all(|&t| t < cut),
            "Stall depois da pausa"
        );
    }
}

#[test]
fn duplicate_packets_do_not_roll_back() {
    // Atraso de 3 frames contra 10 ms de ida: nenhum input chega tarde.
    let config = |duplicate: bool| {
        let mut link = Link::clean(10_000);
        link.duplicate = duplicate;
        MatchConfig {
            frames: 600,
            delay: 3,
            link,
            ..MatchConfig::default()
        }
    };
    let clean = run_match(config(false));
    let doubled = run_match(config(true));
    for i in 0..2 {
        assert!(clean[i].rollbacks.is_empty(), "rollback no link limpo");
        assert_eq!(doubled[i].rollbacks, clean[i].rollbacks);
        assert!(
            doubled[i].received >= 2 * clean[i].received - 10,
            "o link não duplicou"
        );
    }
    assert_converged(&doubled);
}

#[test]
fn input_delay_change_keeps_every_frame() {
    let peers = run_match(MatchConfig {
        frames: 700,
        delay: 2,
        link: Link::clean(20_000),
        delay_changes: vec![(100, 4), (300, 1)],
        ..MatchConfig::default()
    });
    for peer in &peers {
        assert_eq!(peer.ended, None);
        assert!(rollback_max(peer) <= MAX_ROLLBACK);
        assert!(peer.notices.contains(&Notice::InputDelay(4)));
        assert!(peer.notices.contains(&Notice::InputDelay(1)));
        assert_eq!(peer.session.stats().input_delay, 1);
    }
    assert!(peers[0].session.current_frame() > 600);
    assert_converged(&peers);
}

#[test]
fn handshake_refuses_a_different_core_before_any_frame() {
    let peers = run_match(MatchConfig {
        guest_core: Some("bsnes"),
        ..MatchConfig::default()
    });
    for peer in &peers {
        assert_eq!(peer.ended, Some(EndReason::Incompatible));
        assert_eq!(peer.count("RunFrame"), 0);
        assert_eq!(peer.count("LoadExternalState"), 0);
    }
}

#[test]
fn handshake_delivers_frame_zero_and_options() {
    let options = vec![
        ("snes9x_region".to_string(), "PAL".to_string()),
        ("snes9x_overclock".to_string(), "disabled".to_string()),
    ];
    let peers = run_match(MatchConfig {
        start_frame: 37,
        link: Link::clean(40_000),
        options: options.clone(),
        stop_when_running: true,
        ..MatchConfig::default()
    });
    let (host, guest) = (&peers[0], &peers[1]);
    let served = host
        .served_state
        .expect("o host não serviu o estado inicial");
    assert_eq!(served.frame, 37);
    assert_eq!(guest.machine, served);
    assert_eq!(guest.count("LookUpContent"), 1);
    assert_eq!(guest.count("RunFrame"), 0);
    assert_eq!(*guest.session.state(), State::Running);
    assert_eq!(guest.session.current_frame(), 37);
    assert_eq!(guest.session.peer_options(), options.as_slice());
    // 40 ms de ida: RTT de 80 ms, atraso de 2 frames.
    let expected = input_delay_for(80_000, FRAME_US);
    assert_eq!(expected, 2);
    assert_eq!(guest.session.stats().input_delay, expected);
    assert_eq!(host.session.stats().input_delay, expected);
}

#[test]
fn packets_stay_under_the_size_cap() {
    let peers = run_match(lossy());
    for peer in &peers {
        assert!(!peer.datagrams.is_empty());
        let biggest = peer.datagrams.iter().copied().max().unwrap_or(0);
        assert!(biggest <= MAX_PACKET_BYTES, "datagrama de {biggest} bytes");
    }
}

#[test]
fn resync_repairs_a_guest_that_runs_ahead() {
    // O convidado adiantado descarta inputs abaixo do frame atual do host, que
    // é de onde o host serve a ressinc; a re-simulação precisa deles.
    let peers = run_match(MatchConfig {
        frames: 1500,
        delay: 2,
        link: Link::clean(20_000),
        speed: [1.0, 1.005],
        diverge_at: Some((1, 1210)),
        ..MatchConfig::default()
    });
    let guest = &peers[1];
    assert_eq!(
        count_notices(guest, |n| matches!(n, Notice::Resynced { .. })),
        1
    );
    for peer in &peers {
        assert_eq!(peer.ended, None);
    }
    assert_converged(&peers);
}

#[test]
fn high_rtt_does_not_starve_the_frontier() {
    // 360 ms de RTT são 21,6 frames: mais que uma janela de 16 por ida e volta.
    let peers = run_match(MatchConfig {
        frames: 1320,
        delay: 4,
        link: Link::clean(180_000),
        ..MatchConfig::default()
    });
    let stalls = peers[0].count("Stall");
    assert!(stalls < 40, "{stalls} ticks de stall no host");
    for peer in &peers {
        assert_eq!(peer.ended, None);
        // O custo da janela larga: no máximo um datagrama de input a mais por tick.
        assert!(
            peer.max_inputs_per_tick <= 2,
            "{} datagramas num tick",
            peer.max_inputs_per_tick
        );
    }
    assert_converged(&peers);
}

#[test]
fn a_peer_that_skips_one_frame_makes_us_stall_not_grow() {
    // O frame 500 do convidado some até os 12 s; depois volta a passar.
    let mut link = Link::clean(20_000);
    link.tamper = Some(Tamper {
        from: 1,
        until_us: 12_000_000,
        kind: TamperKind::DropFrame(500),
    });
    let peers = run_match(MatchConfig {
        frames: 1200,
        delay: 2,
        link,
        ..MatchConfig::default()
    });
    let host = &peers[0];
    let (stalled_at, frame) =
        first_notice(host, |n| *n == Notice::Stalled).expect("o host não parou");
    assert!(frame <= 500 + MAX_ROLLBACK, "parou só no frame {frame}");
    // Parado até a liberação: sem frame simulado, `used` e a fila não crescem.
    let held = host
        .stall_times
        .iter()
        .filter(|&&t| t >= stalled_at && t < 12_000_000)
        .count() as u64;
    assert!(
        held + 2 >= (12_000_000 - stalled_at) / u64::from(FRAME_US),
        "só {held} ticks parado"
    );
    for peer in &peers {
        assert_eq!(peer.ended, None);
        assert!(rollback_max(peer) <= MAX_ROLLBACK);
    }
    assert_converged(&peers);
}

#[test]
fn a_peer_that_never_acks_ends_with_error() {
    let mut link = Link::clean(20_000);
    link.tamper = Some(Tamper {
        from: 1,
        until_us: u64::MAX,
        kind: TamperKind::AckZero,
    });
    let peers = run_match(MatchConfig {
        frames: 600,
        delay: 2,
        link,
        ..MatchConfig::default()
    });
    assert_eq!(peers[0].ended, Some(EndReason::Error));
    let frame = peers[0].session.current_frame();
    assert!(frame <= 64 + 2 + 1, "só encerrou no frame {frame}");
    assert_eq!(peers[1].ended, Some(EndReason::Error));
}

#[test]
fn resync_survives_a_late_state() {
    // O estado inteiro chega 200 ms depois dos datagramas: o convidado não pode
    // ter descartado, enquanto esperava, os inputs que a re-simulação vai pedir.
    let mut link = Link::clean(20_000);
    link.resync_state_lag_us = 200_000;
    let peers = run_match(MatchConfig {
        frames: 1500,
        delay: 2,
        link,
        speed: [1.0, 1.005],
        diverge_at: Some((1, 1210)),
        ..MatchConfig::default()
    });
    let guest = &peers[1];
    assert_eq!(
        count_notices(guest, |n| matches!(n, Notice::Resynced { .. })),
        1
    );
    for peer in &peers {
        assert_eq!(peer.ended, None);
    }
    assert_converged(&peers);
}

#[test]
fn a_host_that_never_serves_the_resync_ends_with_error() {
    let mut link = Link::clean(20_000);
    link.drop_resync_state = true;
    let peers = run_match(MatchConfig {
        frames: 600,
        delay: 2,
        link,
        diverge_at: Some((1, 200)),
        ..MatchConfig::default()
    });
    let guest = &peers[1];
    let (_, asked_at) = first_notice(guest, |n| matches!(n, Notice::Desync { .. }))
        .expect("o convidado não viu o desync");
    assert_eq!(guest.ended, Some(EndReason::Error));
    let ended_at = guest.session.current_frame();
    assert!(
        ended_at <= asked_at + 64 + 8,
        "pediu a ressinc no frame {asked_at} e só encerrou no {ended_at}"
    );
    assert_eq!(peers[0].ended, Some(EndReason::Error));
}
