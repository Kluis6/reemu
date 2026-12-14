//! Sonda de processos via `sysinfo` 0.40 e máquina de estados com estabilização
//! (anti-flap) para emissão limpa de `GameStarted` e `GameEnded`.
//!
//! Referência oficial (`sysinfo` 0.40):
//! https://docs.rs/sysinfo/0.40.5/sysinfo/struct.System.html

use crate::matcher::{ProcessSnapshot, RunningGame};
use std::time::{Duration, Instant};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// Coleta processos ativos do SO reutilizando uma única instância de `System`
/// (sem calcular uso de CPU/memória/threads para manter o polling barato).
pub struct SysinfoProcessProbe {
    sys: Option<System>,
}

impl Default for SysinfoProcessProbe {
    fn default() -> Self {
        Self::new()
    }
}

impl SysinfoProcessProbe {
    pub fn new() -> Self {
        Self {
            sys: System::new().ok(),
        }
    }

    pub fn snapshot(&mut self) -> Vec<ProcessSnapshot> {
        let Some(sys) = self.sys.as_mut() else {
            return Vec::new();
        };
        let kind = ProcessRefreshKind::nothing()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_cwd(UpdateKind::OnlyIfNotSet);
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);

        sys.processes()
            .iter()
            .map(|(pid, p)| ProcessSnapshot {
                pid: pid.as_u32(),
                name: p.name().to_os_string(),
                exe: p.exe().map(std::path::Path::to_path_buf),
                cmd: p.cmd().to_vec(),
                cwd: p.cwd().map(std::path::Path::to_path_buf),
                run_time_secs: p.run_time(),
            })
            .collect()
    }
}

/// Teto máximo de retroação pelo tempo de execução do processo (12 horas),
/// alinhado ao limite máximo de uma sessão no Alvanista (`720` minutos).
const MAX_BACKDATED_PROCESS_RUN_SECS: u64 = 12 * 3600;

fn effective_origin(now: Instant, first_seen: Instant, process_run_secs: u64) -> Instant {
    let capped = Duration::from_secs(process_run_secs.min(MAX_BACKDATED_PROCESS_RUN_SECS));
    match now.checked_sub(capped) {
        Some(proc_start) if proc_start < first_seen => proc_start,
        _ => first_seen,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DetectorEvent {
    GameStarted {
        game: RunningGame,
        started_at: Instant,
    },
    GameEnded {
        game: RunningGame,
        started_at: Instant,
        ended_at: Instant,
    },
}

/// Máquina de estados de detecção:
/// - Exige que o mesmo jogo fique visível por `min_stable` antes de promover
///   a `active` e emitir `GameStarted` (evita disparos por splash/crash),
///   preservando o instante real de entrada no processo (`started_at`).
/// - Tolera ausência breve por até `exit_grace` antes de emitir `GameEnded`,
///   reportando `ended_at` no último instante em que o processo estava vivo.
pub struct StabilityTracker {
    min_stable: Duration,
    exit_grace: Duration,
    active: Option<RunningGame>,
    active_started_at: Option<Instant>,
    last_seen_at: Option<Instant>,
    missing_since: Option<Instant>,
    pending: Option<(RunningGame, Instant, Instant)>,
}

impl StabilityTracker {
    pub fn new(min_stable: Duration, exit_grace: Duration) -> Self {
        Self {
            min_stable,
            exit_grace,
            active: None,
            active_started_at: None,
            last_seen_at: None,
            missing_since: None,
            pending: None,
        }
    }

    pub fn set_min_stable(&mut self, min_stable: Duration) {
        self.min_stable = min_stable;
    }

    pub fn active(&self) -> Option<&RunningGame> {
        self.active.as_ref()
    }

    pub fn active_started_at(&self) -> Option<Instant> {
        self.active_started_at
    }

    pub fn pending(&self) -> Option<&RunningGame> {
        self.pending.as_ref().map(|(g, _, _)| g)
    }

    /// Zera o estado emitindo `GameEnded` se havia um jogo ativo (ex.: quando
    /// a pessoa desliga o detector ou inicia um jogo emulado no ReEmu).
    pub fn clear(&mut self) -> Option<DetectorEvent> {
        self.pending = None;
        self.missing_since = None;
        let ended_at = self.last_seen_at.take().unwrap_or_else(Instant::now);
        let started_at = self.active_started_at.take().unwrap_or(ended_at);
        self.active.take().map(|game| DetectorEvent::GameEnded {
            game,
            started_at,
            ended_at,
        })
    }

    fn take_ended_active(&mut self, fallback_now: Instant) -> Option<DetectorEvent> {
        let game = self.active.take()?;
        let ended_at = self.last_seen_at.take().unwrap_or(fallback_now);
        let started_at = self.active_started_at.take().unwrap_or(ended_at);
        self.missing_since = None;
        Some(DetectorEvent::GameEnded {
            game,
            started_at,
            ended_at,
        })
    }

    pub fn observe(&mut self, observed: Option<RunningGame>, now: Instant) -> Vec<DetectorEvent> {
        let mut events = Vec::new();

        match observed {
            Some(cand) => {
                if let Some(active) = &self.active {
                    if active.key == cand.key {
                        // Mesmo jogo continua rodando: atualiza metadados, marca visto agora e limpa graça de saída.
                        let current_start = self.active_started_at.unwrap_or(now);
                        self.active_started_at =
                            Some(effective_origin(now, current_start, cand.process_run_secs));
                        self.last_seen_at = Some(now);
                        self.active = Some(cand);
                        self.missing_since = None;
                        self.pending = None;
                        return events;
                    }
                }

                // Outro jogo (ou nenhum ativo ainda): acompanha estabilidade do candidato.
                let (promote, cand_origin) = match &self.pending {
                    Some((p, seen_since, first_origin)) if p.key == cand.key => {
                        let origin = effective_origin(now, *first_origin, cand.process_run_secs);
                        (
                            now.saturating_duration_since(*seen_since) >= self.min_stable,
                            origin,
                        )
                    }
                    _ => {
                        let origin = effective_origin(now, now, cand.process_run_secs);
                        self.pending = Some((cand.clone(), now, origin));
                        (self.min_stable.is_zero(), origin)
                    }
                };

                // Enquanto o candidato não estabiliza, o jogo ativo anterior pode estar ausente.
                if self.active.is_some() && !promote {
                    let missing_since = *self.missing_since.get_or_insert(now);
                    if now.saturating_duration_since(missing_since) >= self.exit_grace {
                        if let Some(ev) = self.take_ended_active(missing_since) {
                            events.push(ev);
                        }
                    }
                }

                if promote {
                    if let Some(ev) = self.take_ended_active(now) {
                        events.push(ev);
                    }
                    self.missing_since = None;
                    self.pending = None;
                    self.active_started_at = Some(cand_origin);
                    self.last_seen_at = Some(now);
                    self.active = Some(cand.clone());
                    events.push(DetectorEvent::GameStarted {
                        game: cand,
                        started_at: cand_origin,
                    });
                }
            }
            None => {
                self.pending = None;
                if self.active.is_some() {
                    let missing_since = *self.missing_since.get_or_insert(now);
                    if now.saturating_duration_since(missing_since) >= self.exit_grace {
                        if let Some(ev) = self.take_ended_active(missing_since) {
                            events.push(ev);
                        }
                    }
                }
            }
        }

        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::Store;
    use crate::matcher::DetectionSource;
    use std::path::PathBuf;

    fn mk_game(id: &str, title: &str) -> RunningGame {
        RunningGame {
            key: format!("steam:{id}"),
            store: Store::Steam,
            store_id: id.into(),
            title: title.into(),
            install_dir: PathBuf::from(format!("/games/{id}")),
            source: DetectionSource::ProcessPath,
            matched_process: Some(format!("{id}.exe")),
            process_run_secs: 0,
        }
    }

    #[test]
    fn requires_min_stable_before_starting_and_grace_before_ending() {
        let mut tracker = StabilityTracker::new(Duration::from_secs(30), Duration::from_secs(10));
        let t0 = Instant::now();
        let g = mk_game("100", "Hades");

        assert!(tracker.observe(Some(g.clone()), t0).is_empty());
        assert!(tracker.active().is_none());

        // Ainda abaixo de 30s.
        assert!(tracker
            .observe(Some(g.clone()), t0 + Duration::from_secs(20))
            .is_empty());

        // Aos 30s, promove a ativo preservando t0 como started_at!
        assert_eq!(
            tracker.observe(Some(g.clone()), t0 + Duration::from_secs(30)),
            vec![DetectorEvent::GameStarted {
                game: g.clone(),
                started_at: t0,
            }]
        );
        assert_eq!(tracker.active(), Some(&g));

        // Ausência breve de 5s não encerra.
        assert!(tracker
            .observe(None, t0 + Duration::from_secs(35))
            .is_empty());
        assert!(tracker
            .observe(Some(g.clone()), t0 + Duration::from_secs(40))
            .is_empty());

        // Ausência de >= 10s encerra reportando ended_at no último instante vivo (t0 + 40s)!
        assert!(tracker
            .observe(None, t0 + Duration::from_secs(50))
            .is_empty());
        assert_eq!(
            tracker.observe(None, t0 + Duration::from_secs(60)),
            vec![DetectorEvent::GameEnded {
                game: g,
                started_at: t0,
                ended_at: t0 + Duration::from_secs(40),
            }]
        );
        assert!(tracker.active().is_none());
    }

    #[test]
    fn backdates_started_at_when_process_was_already_running() {
        let mut tracker = StabilityTracker::new(Duration::from_secs(30), Duration::from_secs(10));
        let base = Instant::now();
        let t0 = base + Duration::from_secs(600);
        let mut g = mk_game("300", "Heretic + Hexen");
        g.process_run_secs = 300; // já rodava há 5 minutos antes do ReEmu observar

        assert!(tracker.observe(Some(g.clone()), t0).is_empty());
        g.process_run_secs = 330;
        let events = tracker.observe(Some(g.clone()), t0 + Duration::from_secs(30));
        assert_eq!(
            events,
            vec![DetectorEvent::GameStarted {
                game: g,
                started_at: base + Duration::from_secs(300),
            }]
        );
    }

    #[test]
    fn splash_screen_that_closes_early_never_emits_started() {
        let mut tracker = StabilityTracker::new(Duration::from_secs(30), Duration::from_secs(10));
        let t0 = Instant::now();
        let g = mk_game("200", "Splash");

        assert!(tracker.observe(Some(g), t0).is_empty());
        assert!(tracker
            .observe(None, t0 + Duration::from_secs(10))
            .is_empty());
        assert!(tracker.active().is_none());
        assert!(tracker.pending().is_none());
    }

    #[test]
    fn switching_games_ends_previous_then_starts_next() {
        let mut tracker = StabilityTracker::new(Duration::from_secs(15), Duration::from_secs(10));
        let t0 = Instant::now();
        let a = mk_game("1", "Game A");
        let b = mk_game("2", "Game B");

        tracker.observe(Some(a.clone()), t0);
        assert_eq!(
            tracker.observe(Some(a.clone()), t0 + Duration::from_secs(15)),
            vec![DetectorEvent::GameStarted {
                game: a.clone(),
                started_at: t0,
            }]
        );

        // B aparece em t+20, A some; em t+30 A expira por grace (ended_at = t+15); em t+35 B estabiliza (started_at = t+20).
        assert!(tracker
            .observe(Some(b.clone()), t0 + Duration::from_secs(20))
            .is_empty());
        assert_eq!(
            tracker.observe(Some(b.clone()), t0 + Duration::from_secs(30)),
            vec![DetectorEvent::GameEnded {
                game: a,
                started_at: t0,
                ended_at: t0 + Duration::from_secs(15),
            }]
        );
        assert_eq!(
            tracker.observe(Some(b.clone()), t0 + Duration::from_secs(35)),
            vec![DetectorEvent::GameStarted {
                game: b,
                started_at: t0 + Duration::from_secs(20),
            }]
        );
    }
}
