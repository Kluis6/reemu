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
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DetectorEvent {
    GameStarted(RunningGame),
    GameEnded(RunningGame),
}

/// Máquina de estados de detecção:
/// - Exige que o mesmo jogo fique visível por `min_stable` antes de promover
///   a `active` e emitir `GameStarted` (evita disparos por splash/crash).
/// - Tolera ausência breve por até `exit_grace` antes de emitir `GameEnded`
///   (evita cortes quando um launcher passa o bastão ao executável do jogo).
pub struct StabilityTracker {
    min_stable: Duration,
    exit_grace: Duration,
    active: Option<RunningGame>,
    missing_since: Option<Instant>,
    pending: Option<(RunningGame, Instant)>,
}

impl StabilityTracker {
    pub fn new(min_stable: Duration, exit_grace: Duration) -> Self {
        Self {
            min_stable,
            exit_grace,
            active: None,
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

    pub fn pending(&self) -> Option<&RunningGame> {
        self.pending.as_ref().map(|(g, _)| g)
    }

    /// Zera o estado emitindo `GameEnded` se havia um jogo ativo (ex.: quando
    /// a pessoa desliga o detector ou inicia um jogo emulado no ReEmu).
    pub fn clear(&mut self) -> Option<DetectorEvent> {
        self.pending = None;
        self.missing_since = None;
        self.active.take().map(DetectorEvent::GameEnded)
    }

    pub fn observe(&mut self, observed: Option<RunningGame>, now: Instant) -> Vec<DetectorEvent> {
        let mut events = Vec::new();

        match observed {
            Some(cand) => {
                if let Some(active) = &self.active {
                    if active.key == cand.key {
                        // Mesmo jogo continua rodando: atualiza metadados e limpa graça de saída.
                        self.active = Some(cand);
                        self.missing_since = None;
                        self.pending = None;
                        return events;
                    }
                }

                // Outro jogo (ou nenhum ativo ainda): acompanha estabilidade do candidato.
                let promote = match &self.pending {
                    Some((p, since)) if p.key == cand.key => {
                        now.saturating_duration_since(*since) >= self.min_stable
                    }
                    _ => {
                        self.pending = Some((cand.clone(), now));
                        self.min_stable.is_zero()
                    }
                };

                // Enquanto o candidato não estabiliza, o jogo ativo anterior pode estar ausente.
                if self.active.is_some() && !promote {
                    let missing_since = *self.missing_since.get_or_insert(now);
                    if now.saturating_duration_since(missing_since) >= self.exit_grace {
                        if let Some(ended) = self.active.take() {
                            events.push(DetectorEvent::GameEnded(ended));
                        }
                        self.missing_since = None;
                    }
                }

                if promote {
                    if let Some(ended) = self.active.take() {
                        events.push(DetectorEvent::GameEnded(ended));
                    }
                    self.missing_since = None;
                    self.pending = None;
                    self.active = Some(cand.clone());
                    events.push(DetectorEvent::GameStarted(cand));
                }
            }
            None => {
                self.pending = None;
                if self.active.is_some() {
                    let missing_since = *self.missing_since.get_or_insert(now);
                    if now.saturating_duration_since(missing_since) >= self.exit_grace {
                        if let Some(ended) = self.active.take() {
                            events.push(DetectorEvent::GameEnded(ended));
                        }
                        self.missing_since = None;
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

        // Aos 30s, promove a ativo.
        assert_eq!(
            tracker.observe(Some(g.clone()), t0 + Duration::from_secs(30)),
            vec![DetectorEvent::GameStarted(g.clone())]
        );
        assert_eq!(tracker.active(), Some(&g));

        // Ausência breve de 5s não encerra.
        assert!(tracker
            .observe(None, t0 + Duration::from_secs(35))
            .is_empty());
        assert!(tracker
            .observe(Some(g.clone()), t0 + Duration::from_secs(40))
            .is_empty());

        // Ausência de >= 10s encerra.
        assert!(tracker
            .observe(None, t0 + Duration::from_secs(50))
            .is_empty());
        assert_eq!(
            tracker.observe(None, t0 + Duration::from_secs(60)),
            vec![DetectorEvent::GameEnded(g)]
        );
        assert!(tracker.active().is_none());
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
            vec![DetectorEvent::GameStarted(a.clone())]
        );

        // B aparece em t+20, A some; em t+30 A expira por grace; em t+35 B estabiliza.
        assert!(tracker
            .observe(Some(b.clone()), t0 + Duration::from_secs(20))
            .is_empty());
        assert_eq!(
            tracker.observe(Some(b.clone()), t0 + Duration::from_secs(30)),
            vec![DetectorEvent::GameEnded(a)]
        );
        assert_eq!(
            tracker.observe(Some(b.clone()), t0 + Duration::from_secs(35)),
            vec![DetectorEvent::GameStarted(b)]
        );
    }
}
