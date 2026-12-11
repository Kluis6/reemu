//! Ajudantes de netplay dos testes de dois filhos da `EmuSession`: `netplay_loopback.rs` (o link
//! de loopback, com `REEMU_NETPLAY_LINK=loopback`) e `netplay_quic.rs` (o transporte de verdade)
//! usam os mesmos: os eventos guardados com a hora de chegada ([`Events`]), um lado da partida
//! ([`Side`]), o preparo e a conexão dos dois lados, o início da partida e o input sintético do
//! harness de determinismo ([`InputScript`]).

use super::{load, rom, session};
use core_ipc::{NetplayEvent, PortInput};
use emu_session::{srm_path, EmuSession, NetplayPrepareArgs};
use netplay::{Role, Stats};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Prazo do `Connected` depois do `netplay_peer` e do `Running` depois do
/// `netplay_start`.
pub const CONNECT_WITHIN: Duration = Duration::from_secs(10);
/// Intervalo entre duas olhadas nos eventos.
pub const POLL: Duration = Duration::from_millis(50);
/// Botões da partida com o core falso: a máscara das fichas verificadas.
pub const BUTTONS: u16 = 0x0fff;
/// Semente do input sintético (a padrão do harness de determinismo).
pub const SEED: u64 = 1;

/// O preparo no papel `role` com o core falso, sem STUN nem relay.
pub fn prepare_args(role: Role) -> NetplayPrepareArgs {
    NetplayPrepareArgs {
        session_id: "sessao-de-teste".into(),
        role,
        system: "nes".into(),
        buttons: BUTTONS,
        forced_options: Vec::new(),
        stun_servers: Vec::new(),
        relay: None,
        rom_offer: false,
        relay_only: false,
    }
}

/// O que muda de uma partida de teste para outra no preparo e no início.
#[derive(Clone, Copy)]
pub struct Rules {
    /// `system_id` do preparo.
    pub system: &'static str,
    /// Botões verificados do core (`NetplayVerified::buttons`).
    pub buttons: u16,
    /// O `input_delay` do `netplay_start` do host; o convidado segue o host.
    pub host_delay: Option<u8>,
}

/// O core falso, com o atraso escolhido pelo motor.
pub const FAKE: Rules = Rules {
    system: "nes",
    buttons: BUTTONS,
    host_delay: None,
};

/// Os eventos de netplay de um lado, cada um com a hora em que o sink o
/// recebeu.
#[derive(Clone, Default)]
pub struct Events(Arc<Mutex<Vec<(Instant, NetplayEvent)>>>);

impl Events {
    /// Liga um sink novo à sessão.
    pub fn attach(s: &EmuSession) -> Self {
        let events = Self::default();
        let seen = events.clone();
        s.set_netplay_sink(Arc::new(move |ev| {
            seen.0.lock().unwrap().push((Instant::now(), ev));
        }));
        events
    }

    /// Quantos eventos chegaram: o índice do próximo.
    pub fn len(&self) -> usize {
        self.0.lock().unwrap().len()
    }

    /// Nenhum evento chegou ainda.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, i: usize) -> NetplayEvent {
        self.0.lock().unwrap()[i].1.clone()
    }

    /// A hora de chegada do evento `i`.
    pub fn at(&self, i: usize) -> Instant {
        self.0.lock().unwrap()[i].0
    }

    /// O primeiro evento a partir de `from` que casa com `pred`: índice e hora.
    pub fn find(
        &self,
        from: usize,
        pred: impl Fn(&NetplayEvent) -> bool,
    ) -> Option<(usize, Instant)> {
        let events = self.0.lock().unwrap();
        (from..events.len())
            .find(|&i| pred(&events[i].1))
            .map(|i| (i, events[i].0))
    }

    /// Quantos eventos a partir de `from` casam com `pred`.
    pub fn count(&self, from: usize, pred: impl Fn(&NetplayEvent) -> bool) -> usize {
        let events = self.0.lock().unwrap();
        events[from.min(events.len())..]
            .iter()
            .filter(|(_, e)| pred(e))
            .count()
    }

    /// Espera, olhando a cada [`POLL`], um evento a partir de `from` que case
    /// com `pred`; passado o `deadline`, falha com o que chegou.
    pub fn wait_for(
        &self,
        from: usize,
        deadline: Instant,
        what: &str,
        pred: impl Fn(&NetplayEvent) -> bool,
    ) -> (usize, Instant) {
        loop {
            if let Some(found) = self.find(from, &pred) {
                return found;
            }
            assert!(
                Instant::now() < deadline,
                "{what}: não chegou no prazo; chegou {}",
                self.summary()
            );
            sleep(POLL);
        }
    }

    /// Os `Stats` a partir de `from`, com a hora.
    pub fn stats(&self, from: usize) -> Vec<(Instant, Stats)> {
        let events = self.0.lock().unwrap();
        events[from.min(events.len())..]
            .iter()
            .filter_map(|(t, e)| match e {
                NetplayEvent::Stats(s) => Some((*t, *s)),
                _ => None,
            })
            .collect()
    }

    /// O último `Stats`.
    pub fn last_stats(&self) -> Option<Stats> {
        self.stats(0).last().map(|(_, s)| *s)
    }

    /// O `input_delay` do `Running`.
    pub fn running_delay(&self) -> Option<u8> {
        let events = self.0.lock().unwrap();
        events.iter().find_map(|(_, e)| match e {
            NetplayEvent::Running { input_delay } => Some(*input_delay),
            _ => None,
        })
    }

    /// Os eventos sem os `Stats`, mais o último `Stats`: o que a mensagem de
    /// falha mostra.
    pub fn summary(&self) -> String {
        let events = self.0.lock().unwrap();
        let mut out: Vec<String> = events
            .iter()
            .filter(|(_, e)| !matches!(e, NetplayEvent::Stats(_)))
            .map(|(_, e)| format!("{e:?}"))
            .collect();
        if let Some((_, last)) = events
            .iter()
            .rev()
            .find(|(_, e)| matches!(e, NetplayEvent::Stats(_)))
        {
            out.push(format!("último {last:?}"));
        }
        format!("[{}]", out.join(", "))
    }

    /// Nenhum `Desync` nem `Error` na partida inteira.
    pub fn assert_clean(&self, side: &str) {
        let bad = self.count(0, |e| {
            matches!(e, NetplayEvent::Desync { .. } | NetplayEvent::Error(_))
        });
        assert_eq!(bad, 0, "{side}: {}", self.summary());
    }
}

/// Um lado da partida: a sessão com o jogo aberto e o sink ligado. No `drop`
/// fecha o jogo e apaga o que o teste criou para ele (`scratch`).
pub struct Side {
    pub s: EmuSession,
    pub events: Events,
    /// Arquivos e pastas do teste, apagados no `drop`.
    pub scratch: Vec<PathBuf>,
}

impl Side {
    /// Sessão nova, com o sink ligado, e o core falso aberto em `rom`.
    pub fn fake(rom: PathBuf) -> Self {
        let s = session();
        let events = Events::attach(&s);
        load(&s, &rom).expect("load");
        let srm = srm_path(&std::env::temp_dir(), rom.to_str().unwrap());
        Self {
            s,
            events,
            scratch: vec![rom, srm],
        }
    }

    /// O mesmo, numa ROM nova.
    pub fn open() -> Self {
        Self::fake(rom())
    }
}

impl Drop for Side {
    fn drop(&mut self) {
        // O `unload` grava o `.srm`; só depois os arquivos saem.
        let _ = self.s.unload();
        for path in &self.scratch {
            if path.is_dir() {
                let _ = std::fs::remove_dir_all(path);
            } else {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// O que um lado publicou no preparo: a impressão digital e os candidatos.
pub type Published = (String, Vec<String>);

/// O preparo dos dois lados, na ordem do app (host, depois convidado), com o `system_id` e os
/// botões de `rules`. Devolve o que cada um publicou.
pub fn prepare_both(host: &Side, guest: &Side, rules: Rules) -> (Published, Published) {
    let args = |role| NetplayPrepareArgs {
        system: rules.system.into(),
        buttons: rules.buttons,
        ..prepare_args(role)
    };
    let from_host = host
        .s
        .netplay_prepare(args(Role::Host))
        .expect("preparo do host");
    let from_guest = guest
        .s
        .netplay_prepare(args(Role::Guest))
        .expect("preparo do convidado");
    (from_host, from_guest)
}

/// Cada lado recebe o que o outro publicou (`published`, na ordem de [`prepare_both`]) e os dois
/// têm de ver o `Connected` em até `within` do `netplay_peer`. Devolve a hora do `netplay_peer`.
pub fn peer_both(
    host: &Side,
    guest: &Side,
    published: (Published, Published),
    within: Duration,
) -> Instant {
    let ((fp_h, cand_h), (fp_g, cand_g)) = published;
    let (from_h, from_g) = (host.events.len(), guest.events.len());
    let peered = Instant::now();
    host.s.netplay_peer(fp_g, cand_g).unwrap();
    guest.s.netplay_peer(fp_h, cand_h).unwrap();
    let connected = |e: &NetplayEvent| matches!(e, NetplayEvent::Connected);
    let deadline = peered + within;
    let (_, conn_h) = host
        .events
        .wait_for(from_h, deadline, "Connected do host", connected);
    let (_, conn_g) = guest
        .events
        .wait_for(from_g, deadline, "Connected do convidado", connected);
    assert!(host.s.netplay_active() && guest.s.netplay_active());
    println!(
        "Connected {:?}/{:?} depois do peer",
        conn_h - peered,
        conn_g - peered
    );
    peered
}

/// Leva host e convidado do jogo aberto ao `Connected`, na ordem do app: [`prepare_both`] e
/// [`peer_both`], com o `Connected` dos dois em até 10 s do `netplay_peer`. Ninguém começou: o
/// handshake corre até o portão do `netplay_start`.
pub fn connect(host: &Side, guest: &Side, rules: Rules) {
    peer_both(
        host,
        guest,
        prepare_both(host, guest, rules),
        CONNECT_WITHIN,
    );
}

/// Os dois começam a partida já conectada (host na porta 0, convidado na 1) e têm de ver o
/// `Running` em até 10 s do `netplay_start`. Devolve a hora do último dos dois `Running`.
pub fn start_both(host: &Side, guest: &Side, rules: Rules) -> Instant {
    let (from_h, from_g) = (host.events.len(), guest.events.len());
    let started = Instant::now();
    host.s.netplay_start(rules.host_delay, 0).unwrap();
    guest.s.netplay_start(None, 1).unwrap();
    let running = |e: &NetplayEvent| matches!(e, NetplayEvent::Running { .. });
    let deadline = started + CONNECT_WITHIN;
    let (_, run_h) = host
        .events
        .wait_for(from_h, deadline, "Running do host", running);
    let (_, run_g) = guest
        .events
        .wait_for(from_g, deadline, "Running do convidado", running);
    println!(
        "Running {:?}/{:?} depois do start",
        run_h - started,
        run_g - started
    );
    run_h.max(run_g)
}

/// Leva host e convidado do jogo aberto à partida rodando: [`connect`] e [`start_both`]. Devolve
/// a hora do último dos dois `Running`.
pub fn start_match(host: &Side, guest: &Side, rules: Rules) -> Instant {
    connect(host, guest, rules);
    start_both(host, guest, rules)
}

/// Gerador xorshift64*: determinístico e sem dependência. Cópia do harness de
/// determinismo (`core-loader-desktop/tests/netplay_harness.rs`).
pub fn xorshift(seed: u64) -> impl FnMut() -> u64 {
    // estado zero travaria o gerador
    let mut s = if seed == 0 {
        0x9E37_79B9_7F4A_7C15
    } else {
        seed
    };
    move || {
        s ^= s >> 12;
        s ^= s << 25;
        s ^= s >> 27;
        s.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

/// Máscaras do retropad de uma porta, uma por frame: a máscara muda a cada 8
/// a 40 frames; só os ids 0 a 11 (nunca L2, R2, L3 nem R3), nunca Start e
/// Select juntos, e só dentro de `buttons`. Cópia do harness.
pub fn seeded_masks(seed: u64, frames: u32, buttons: u16) -> Vec<u16> {
    const ALLOWED: u16 = 0x0fff;
    const SELECT: u16 = 1 << 2;
    const START: u16 = 1 << 3;
    let mut next = xorshift(seed);
    let mut out = Vec::with_capacity(frames as usize);
    while out.len() < frames as usize {
        let mut mask = (next() as u16) & ALLOWED & buttons;
        if mask & SELECT != 0 && mask & START != 0 {
            mask &= !SELECT;
        }
        let hold = 8 + (next() % 33) as usize; // 8..=40
        for _ in 0..hold.min(frames as usize - out.len()) {
            out.push(mask);
        }
    }
    out
}

/// Input sintético dos dois lados, um valor por frame, com o gerador do
/// harness: o host toca a sequência da porta 0 e o convidado a da porta 1
/// (sementes por porta como no `seeded_inputs` do harness), cada um na porta
/// 0 da própria sessão, que na partida é o input local nos dois papéis. O
/// frame da vez sai do relógio desde a criação, não do frame da partida: quem
/// leva o input de um lado ao outro é o motor.
pub struct InputScript {
    host: Vec<u16>,
    guest: Vec<u16>,
    fps: f64,
    start: Instant,
    pushed: Option<usize>,
}

impl InputScript {
    pub fn new(frames: u32, buttons: u16, fps: f64) -> Self {
        let port = |p: u64| {
            seeded_masks(
                SEED ^ p.wrapping_mul(0xD1B5_4A32_D192_ED03),
                frames.max(1),
                buttons,
            )
        };
        Self {
            host: port(0),
            guest: port(1),
            fps,
            start: Instant::now(),
            pushed: None,
        }
    }

    /// Manda às duas sessões o input do frame da vez, se o frame mudou desde a
    /// última chamada. Passado o fim do roteiro, segura o último valor.
    pub fn push(&mut self, host: &EmuSession, guest: &EmuSession) {
        let frame = (self.start.elapsed().as_secs_f64() * self.fps) as usize;
        let i = frame.min(self.host.len() - 1);
        if self.pushed == Some(i) {
            return;
        }
        self.pushed = Some(i);
        let pad = |mask| PortInput {
            joypad_mask: mask,
            ..PortInput::default()
        };
        host.push_test_input(0, pad(self.host[i]));
        guest.push_test_input(0, pad(self.guest[i]));
    }
}
