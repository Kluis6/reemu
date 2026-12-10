//! Netplay pela `EmuSession` pelo transporte de verdade: dois `reemu-core-host`, cada um na sua
//! sessão, sem `REEMU_NETPLAY_LINK`. O filho prepara o socket da partida, o certificado e os
//! candidatos (`netplay_transport::link::prepare`) e conecta pela sonda e pelo QUIC pinado na
//! impressão digital do outro (`netplay_transport::link::connect`), com o core falso, que espelha
//! frame e input na RAM (um rollback errado vira `Desync`).
//!
//! Sem STUN nem relay, os candidatos são só os endereços locais roteados desta máquina (o
//! levantamento nunca publica loopback), e os dois filhos se encontram por eles, sem sair dela.
//! Uma máquina sem interface com rota não tem candidato, e o teste falha dizendo isso. O preparo
//! só pelo relay sem credencial também não tem candidato, e o filho o recusa deste lado; esse
//! teste não usa a rede.
//!
//! Os ajudantes vêm de `common::netplay`, os mesmos de `netplay_loopback.rs`; o `lock()` de
//! `common` serializa com os outros testes que sobem filho. Orçamento: uns 10 s.

pub mod common;

use common::lock;
use common::netplay::{
    peer_both, prepare_args, prepare_both, start_both, InputScript, Side, BUTTONS, CONNECT_WITHIN,
    FAKE,
};
use core_ipc::{NetplayEvent, PathKind};
use emu_session::{NetplayPrepareArgs, SessionError};
use netplay::Role;
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Quanto a partida anda com input dos dois lados, no mínimo.
const PLAY_FOR: Duration = Duration::from_secs(5);
/// Prazo para os dois passarem do frame 200 depois do `Running`: o frame 200 roda ~3,3 s depois
/// dele, o pai o vê no `Stats` seguinte (~4 s), e o dobro dá folga a uma máquina carregada.
const FRAME_200_WITHIN: Duration = Duration::from_secs(8);
/// Prazo do `Ended` dos dois lados depois do `netplay_stop` do host.
const ENDED_WITHIN: Duration = Duration::from_secs(5);

/// A partida inteira com o core falso pelo QUIC. O preparo sem STUN nem relay publica a impressão
/// digital (64 dígitos hex, uma por lado) e só candidatos diretos (`d6:` ou `d4:`), nenhum de
/// loopback. Depois do `netplay_peer`, cada lado vê, nesta ordem, `Probing`, `PathSelected` com
/// `Direct6` ou `Direct4` (a mesma classe nos dois) e `Connected`, em até 10 s. A partida começa,
/// anda pelo menos 5 s com o input sintético do harness nos dois lados e os dois passam do frame
/// 200, sem `Desync`, `Error` nem `Ended` no meio. O host sai, e cada lado vê exatamente um
/// `Ended` em até 5 s.
#[test]
fn two_children_play_a_match_over_quic_on_loopback() {
    let _g = lock();
    let host = Side::open();
    let guest = Side::open();

    let published = prepare_both(&host, &guest, FAKE);
    for (name, (fingerprint, candidates)) in [("host", &published.0), ("convidado", &published.1)] {
        assert_eq!(fingerprint.len(), 64, "{name}: impressão {fingerprint:?}");
        assert!(
            !candidates.is_empty(),
            "{name}: nenhum candidato; o teste precisa de uma interface com rota (IPv6 ou IPv4) \
             nesta máquina"
        );
        for candidate in candidates {
            assert!(
                candidate.starts_with("d6:") || candidate.starts_with("d4:"),
                "{name}: {candidate:?} não é candidato direto"
            );
            assert!(
                !candidate.contains("127.0.0.1") && !candidate.contains("[::1]"),
                "{name}: {candidate:?} é loopback"
            );
        }
    }
    assert_ne!(published.0 .0, published.1 .0, "uma impressão por lado");

    let (from_h, from_g) = (host.events.len(), guest.events.len());
    peer_both(&host, &guest, published, CONNECT_WITHIN);
    let mut kinds = Vec::new();
    for (name, side, from) in [("host", &host, from_h), ("convidado", &guest, from_g)] {
        let index = |what: &str, pred: fn(&NetplayEvent) -> bool| {
            side.events
                .find(from, pred)
                .map(|(i, _)| i)
                .unwrap_or_else(|| panic!("{name}: sem {what}; {}", side.events.summary()))
        };
        let probing = index("Probing", |e| matches!(e, NetplayEvent::Probing));
        let selected = index("PathSelected", |e| {
            matches!(e, NetplayEvent::PathSelected { .. })
        });
        let connected = index("Connected", |e| matches!(e, NetplayEvent::Connected));
        assert!(
            probing < selected && selected < connected,
            "{name}: fora de ordem; {}",
            side.events.summary()
        );
        let NetplayEvent::PathSelected { kind, rtt_ms } = side.events.get(selected) else {
            unreachable!("o índice é de um PathSelected");
        };
        assert!(
            matches!(kind, PathKind::Direct6 | PathKind::Direct4),
            "{name}: caminho {kind:?}"
        );
        assert!(rtt_ms < 1000, "{name}: RTT de {rtt_ms} ms na mesma máquina");
        println!("{name}: {kind:?}, RTT {rtt_ms} ms");
        kinds.push(kind);
    }
    assert_eq!(kinds[0], kinds[1], "a mesma classe nos dois lados");

    let running = start_both(&host, &guest, FAKE);
    let mut script = InputScript::new(600, BUTTONS, 60.0);
    let broken = |e: &NetplayEvent| {
        matches!(
            e,
            NetplayEvent::Desync { .. } | NetplayEvent::Error(_) | NetplayEvent::Ended { .. }
        )
    };
    loop {
        script.push(&host.s, &guest.s);
        for (name, side) in [("host", &host), ("convidado", &guest)] {
            if let Some((i, _)) = side.events.find(0, broken) {
                panic!(
                    "{name}: {:?} em {:?} de partida; {}",
                    side.events.get(i),
                    running.elapsed(),
                    side.events.summary()
                );
            }
        }
        let frame = |side: &Side| side.events.last_stats().map_or(0, |s| s.frame);
        let (h, g) = (frame(&host), frame(&guest));
        if running.elapsed() >= PLAY_FOR && h > 200 && g > 200 {
            break;
        }
        assert!(
            running.elapsed() < FRAME_200_WITHIN,
            "{FRAME_200_WITHIN:?} depois do Running, frames {h} e {g}; host {}; convidado {}",
            host.events.summary(),
            guest.events.summary()
        );
        sleep(Duration::from_millis(5));
    }
    host.events.assert_clean("host");
    guest.events.assert_clean("convidado");
    println!("host: {:?}", host.events.last_stats());
    println!("convidado: {:?}", guest.events.last_stats());

    let stopped = Instant::now();
    host.s.netplay_stop().unwrap();
    let ended = |e: &NetplayEvent| matches!(e, NetplayEvent::Ended { .. });
    for (name, side) in [("host", &host), ("convidado", &guest)] {
        side.events.wait_for(0, stopped + ENDED_WITHIN, name, ended);
    }
    // Um segundo `Ended` viria logo atrás do primeiro; meio segundo basta para vê-lo.
    sleep(Duration::from_millis(500));
    for (name, side) in [("host", &host), ("convidado", &guest)] {
        assert_eq!(
            side.events.count(0, ended),
            1,
            "{name}: {}",
            side.events.summary()
        );
        side.events.assert_clean(name);
    }
    assert!(!host.s.netplay_active() && !guest.s.netplay_active());
}

/// Só pelo relay e sem credencial, o levantamento não tem o que publicar: o filho falha o preparo
/// deste lado, com o `Error` no sink e `Netplay` no `netplay_prepare`, em vez de mandar ao pai
/// uma lista vazia que só daria erro na máquina do outro jogador ("nenhum candidato do outro
/// jogador serve"). Sem STUN, sem relay e com `relay_only`, nada é resolvido nem mandado.
#[test]
fn relay_only_without_relay_fails_the_preparation_on_this_side() {
    let _g = lock();
    let side = Side::open();
    let args = NetplayPrepareArgs {
        relay_only: true,
        ..prepare_args(Role::Host)
    };
    let err = side
        .s
        .netplay_prepare(args)
        .expect_err("sem candidato, o preparo falha");
    let SessionError::Netplay(why) = &err else {
        panic!("esperado Netplay, veio {err:?}");
    };
    assert!(why.contains("nenhum candidato local"), "{why}");
    assert!(
        side.events
            .find(0, |e| matches!(e, NetplayEvent::Error(_)))
            .is_some(),
        "{}",
        side.events.summary()
    );
    assert!(!side.s.netplay_active());
}
