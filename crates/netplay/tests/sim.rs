//! Dois pares de sessão sobre um link simulado: convergência com e sem perda,
//! teto de rollback, deriva, desync com ressinc, pausa, silêncio, atraso de
//! input, handshake, pacotes adulterados e tamanho dos pacotes.

mod common;

use common::{assert_converged, run_match, Link, MatchConfig, Peer, Tamper, TamperKind, FRAME_US};
use netplay::delay::input_delay_for;
use netplay::handshake::Incompatible;
use netplay::proto::MAX_PACKET_BYTES;
use netplay::{EndReason, ErrorKind, Notice, State, MAX_ROLLBACK, RESYNC_TIMEOUT_US};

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
        assert!(
            matches!(
                peer.ended,
                Some(EndReason::Incompatible(Incompatible::Core(_)))
            ),
            "{:?}",
            peer.ended
        );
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
    // As opções chegam ao filho para aplicar antes de qualquer estado externo.
    assert_eq!(guest.applied_options, vec![(options.clone(), 0)]);
    assert!(host.applied_options.is_empty());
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
    let reason = Some(EndReason::Error(ErrorKind::PeerStoppedAcking));
    assert_eq!(peers[0].ended, reason);
    let frame = peers[0].session.current_frame();
    assert!(frame <= 64 + 2 + 1, "só encerrou no frame {frame}");
    assert_eq!(peers[1].ended, reason);
}

#[test]
fn resync_survives_a_late_state() {
    // O estado inteiro chega 2 s depois dos datagramas, como num uplink modesto:
    // o convidado espera parado, sem descartar os inputs que a re-simulação vai
    // pedir, e o prazo é de 10 s, não de 64 frames.
    let mut link = Link::clean(20_000);
    link.resync_state_lag_us = 2_000_000;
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
    let (asked_at, asked_frame) = first_notice(guest, |n| matches!(n, Notice::Desync { .. }))
        .expect("o convidado não viu o desync");
    let reason = Some(EndReason::Error(ErrorKind::ResyncTimeout));
    assert_eq!(guest.ended, reason);
    let ended_at = guest.ended_at.expect("o convidado não encerrou");
    assert!(
        ended_at >= asked_at + RESYNC_TIMEOUT_US
            && ended_at <= asked_at + RESYNC_TIMEOUT_US + 2 * u64::from(FRAME_US),
        "pediu a ressinc em {asked_at} µs e encerrou em {ended_at} µs"
    );
    // Parado o tempo todo: nem um frame ao vivo depois do pedido.
    assert_eq!(guest.session.current_frame(), asked_frame);
    assert_eq!(peers[0].ended, reason);
}

#[test]
fn resync_waits_stalled_not_running() {
    // O estado chega meio segundo depois do pedido; nesse meio-tempo o
    // convidado não roda nada: os frames dele estariam errados.
    let mut link = Link::clean(20_000);
    link.resync_state_lag_us = 500_000;
    let peers = run_match(MatchConfig {
        frames: 900,
        delay: 2,
        link,
        diverge_at: Some((1, 200)),
        ..MatchConfig::default()
    });
    let guest = &peers[1];
    let (asked_at, asked_frame) = first_notice(guest, |n| matches!(n, Notice::Desync { .. }))
        .expect("o convidado não viu o desync");
    let (resynced_at, _) = first_notice(guest, |n| matches!(n, Notice::Resynced { .. }))
        .expect("a ressinc não chegou");
    assert!(resynced_at >= asked_at + 500_000);
    let ran: Vec<_> = guest
        .live_frames
        .iter()
        .filter(|&&(t, _)| t > asked_at && t < resynced_at)
        .collect();
    assert!(
        ran.is_empty(),
        "rodou ao vivo esperando a ressinc pedida no frame {asked_frame}: {ran:?}"
    );
    let stalled = guest
        .stall_times
        .iter()
        .filter(|&&t| t > asked_at && t < resynced_at)
        .count() as u64;
    assert!(
        stalled + 2 >= (resynced_at - asked_at) / u64::from(FRAME_US),
        "só {stalled} ticks de stall na espera"
    );
    let waited = guest
        .notice_at
        .iter()
        .zip(&guest.notices)
        .filter(|((t, _), n)| *t >= asked_at && *t < resynced_at && **n == Notice::Stalled)
        .count();
    assert_eq!(waited, 1, "um aviso de stall na espera");
    for peer in &peers {
        assert_eq!(peer.ended, None);
    }
    assert_converged(&peers);
}

#[test]
fn an_absurd_frame_in_one_packet_does_not_freeze_the_match() {
    // Um único datagrama do convidado diz estar no frame u32::MAX - 1000.
    // Aceito, ele prenderia a vantagem do host em -128 e a deriva pararia os
    // dois lados para sempre, sem silêncio para encerrar.
    let mut link = Link::clean(20_000);
    link.tamper = Some(Tamper {
        from: 1,
        until_us: u64::MAX,
        kind: TamperKind::CurrentFrameOnce {
            at_us: 3_000_000,
            frame: u32::MAX - 1000,
        },
    });
    let peers = run_match(MatchConfig {
        frames: 900,
        delay: 2,
        link,
        ..MatchConfig::default()
    });
    assert_eq!(peers[0].session.stats().dropped_packets, 1);
    for peer in &peers {
        assert_eq!(peer.ended, None);
        assert!(peer.session.current_frame() >= 900, "a partida parou");
        assert!(peer.session.stats().drift_frames.abs() < 2.0);
    }
    assert_converged(&peers);
}

#[test]
fn unstable_then_stable_when_packets_return() {
    // 7 s sem datagrama nenhum, nos dois sentidos: instável aos 5 s, estável
    // quando o primeiro pacote volta, e a partida segue.
    let cut = 7_000_000;
    let peers = run_match(MatchConfig {
        frames: 900,
        delay: 2,
        link: Link::clean(20_000),
        cut_at: Some((100, None, cut)),
        ..MatchConfig::default()
    });
    let slack = 20_000 + 2 * u64::from(FRAME_US);
    for peer in &peers {
        let cut_at = peer.cut_us.expect("o link não foi cortado");
        assert_eq!(peer.ended, None);
        assert_eq!(
            count_notices(peer, |n| matches!(n, Notice::Unstable { .. })),
            1
        );
        assert_eq!(count_notices(peer, |n| *n == Notice::Stable), 1);
        let (unstable_at, _) =
            first_notice(peer, |n| matches!(n, Notice::Unstable { .. })).unwrap_or_default();
        let (stable_at, _) = first_notice(peer, |n| *n == Notice::Stable).unwrap_or_default();
        assert!(unstable_at < stable_at);
        assert!(
            stable_at >= cut_at + cut && stable_at <= cut_at + cut + slack,
            "estável em {stable_at}, corte em {cut_at}"
        );
        let silent_max = peer
            .tick_stats
            .iter()
            .map(|(_, s)| s.silent_us)
            .max()
            .unwrap_or(0);
        assert!(
            silent_max >= cut - slack && silent_max <= cut + slack,
            "silêncio máximo de {silent_max} µs"
        );
        let (_, last) = peer.tick_stats.last().expect("nenhum tick");
        assert!(last.silent_us < 2 * u64::from(FRAME_US));
    }
    assert_converged(&peers);
}

#[test]
fn guest_delay_request_is_applied_by_the_host_only() {
    // No mesmo instante o host escolhe 1 e o convidado pede 4. Só as mensagens
    // do host mudam o convidado, então os dois terminam com 4, e o convidado só
    // muda depois de uma ida e volta.
    let one_way = 20_000;
    let peers = run_match(MatchConfig {
        frames: 700,
        delay: 2,
        link: Link::clean(one_way),
        delay_changes: vec![(300, 1)],
        guest_delay_requests: vec![(300, 4)],
        ..MatchConfig::default()
    });
    let (host, guest) = (&peers[0], &peers[1]);
    let &(asked_at, asked) = guest.delay_requests.first().expect("o convidado não pediu");
    assert_eq!(asked, 4);
    let (applied_at, _) = first_notice(guest, |n| *n == Notice::InputDelay(4))
        .expect("o convidado não aplicou o eco do host");
    assert!(
        applied_at >= asked_at + 2 * one_way,
        "o convidado aplicou em {applied_at} µs o que pediu em {asked_at} µs"
    );
    assert!(host.notices.contains(&Notice::InputDelay(1)));
    assert!(host.notices.contains(&Notice::InputDelay(4)));
    for peer in &peers {
        assert_eq!(peer.ended, None);
        assert_eq!(peer.session.stats().input_delay, 4);
        assert!(rollback_max(peer) <= MAX_ROLLBACK);
    }
    assert_converged(&peers);
}

#[test]
fn manual_delay_survives_rtt_reevaluation() {
    // O RTT sobe de 20 ms para 160 ms no frame 300. Automático, o atraso
    // acompanha (de 1 para 3); escolhido, pela configuração do host ou por
    // `set_input_delay`, ele fica.
    let shifted = |auto_delay: bool, host_delay_pref: Option<u8>| {
        run_match(MatchConfig {
            frames: 1200,
            delay: 1,
            link: Link::clean(10_000),
            auto_delay,
            host_delay_pref,
            link_delay_at: Some((300, 80_000)),
            ..MatchConfig::default()
        })
    };

    let automatic = shifted(true, None);
    for peer in &automatic {
        assert!(
            peer.notices.contains(&Notice::InputDelay(3)),
            "o automático não acompanhou o RTT"
        );
        assert_eq!(peer.session.stats().input_delay, 3);
    }
    assert_converged(&automatic);

    for (name, peers) in [
        ("configuração do host", shifted(true, Some(1))),
        ("set_input_delay", shifted(false, None)),
    ] {
        for peer in &peers {
            assert_eq!(peer.ended, None);
            assert_eq!(peer.session.stats().input_delay, 1, "{name}");
            assert!(
                !peer
                    .notices
                    .iter()
                    .any(|n| matches!(n, Notice::InputDelay(d) if *d != 1)),
                "{name}: o RTT mudou o atraso escolhido"
            );
        }
        assert_converged(&peers);
    }
}

#[test]
fn resync_repairs_on_a_lossy_link() {
    // Como `resync_repairs_a_guest_that_runs_ahead`, mas com perda de 10%,
    // jitter e reordenação: o checksum de carona pode se perder, e a ressinc
    // ainda conserta uma vez só.
    let peers = run_match(MatchConfig {
        frames: 1800,
        speed: [1.0, 1.005],
        diverge_at: Some((1, 1210)),
        ..lossy()
    });
    let guest = &peers[1];
    assert_eq!(
        count_notices(guest, |n| matches!(n, Notice::Resynced { .. })),
        1
    );
    for peer in &peers {
        assert_eq!(peer.ended, None);
        assert!(rollback_max(peer) <= MAX_ROLLBACK);
    }
    assert_converged(&peers);
}

#[test]
fn rollback_average_covers_the_last_60_frames() {
    // Na perda há rollback; no fim, com os inputs congelados e o link curado,
    // a média do HUD volta a 0 enquanto o máximo da partida fica.
    let peers = run_match(lossy());
    assert!(peers.iter().any(|p| p.session.stats().rollback_max > 0));
    for peer in &peers {
        let during = peer
            .tick_stats
            .iter()
            .map(|(_, s)| s.rollback_frames_avg)
            .fold(0.0f32, f32::max);
        let stats = peer.session.stats();
        assert_eq!(during > 0.0, stats.rollback_max > 0);
        assert_eq!(
            stats.rollback_frames_avg, 0.0,
            "a média não esqueceu a perda"
        );
    }
}
