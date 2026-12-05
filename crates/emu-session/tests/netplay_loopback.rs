//! Netplay pela `EmuSession`: os comandos da partida e os eventos que voltam
//! pelo sink. Por ora só o caminho sem jogo aberto, que não sobe processo
//! filho; a partida entre dois `reemu-core-host` ligados pelo link de loopback
//! entra aqui também.

use emu_session::{EmuSession, NetplayPrepareArgs, SessionConfig, SessionError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn session() -> EmuSession {
    let tmp = std::env::temp_dir();
    EmuSession::spawn(SessionConfig::new(tmp.clone(), tmp.clone(), tmp))
}

fn prepare_args(role: netplay::Role) -> NetplayPrepareArgs {
    NetplayPrepareArgs {
        session_id: "sessao-de-teste".into(),
        role,
        system: "nes".into(),
        buttons: 0x0fff,
        stun_servers: Vec::new(),
        relay: None,
        rom_offer: false,
        relay_only: false,
    }
}

/// Sem `load`, não há filho: o preparo falha na hora (não espera os 30 s do
/// `NetplayLocal`), os outros comandos também, o `netplay_stop` não é erro e
/// nenhum evento chega ao sink.
#[test]
fn netplay_commands_fail_cleanly_without_a_game() {
    let s = session();
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&events);
    s.set_netplay_sink(Arc::new(move |ev| seen.lock().unwrap().push(ev)));

    let t0 = Instant::now();
    for role in [netplay::Role::Host, netplay::Role::Guest] {
        let err = s
            .netplay_prepare(prepare_args(role))
            .expect_err("sem jogo, o preparo falha");
        assert!(matches!(err, SessionError::NoGame), "{err:?}");
    }
    assert!(
        t0.elapsed() < Duration::from_secs(2),
        "o preparo sem jogo devia falhar na hora, levou {:?}",
        t0.elapsed()
    );
    assert!(!s.netplay_active());

    let peer = s.netplay_peer(String::new(), vec!["127.0.0.1:9".into()]);
    assert!(matches!(peer, Err(SessionError::NoGame)), "{peer:?}");
    let start = s.netplay_start(None, 0);
    assert!(matches!(start, Err(SessionError::NoGame)), "{start:?}");
    let delay = s.netplay_set_input_delay(2);
    assert!(matches!(delay, Err(SessionError::NoGame)), "{delay:?}");
    let pause = s.netplay_pause(true);
    assert!(matches!(pause, Err(SessionError::NoGame)), "{pause:?}");
    s.netplay_stop().expect("sem filho, o stop não é erro");

    assert!(!s.netplay_active());
    assert!(events.lock().unwrap().is_empty(), "nenhum evento sem filho");
}
