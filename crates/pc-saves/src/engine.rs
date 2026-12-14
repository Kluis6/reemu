//! The Cloud Save engine (spec D89, D90, D93, D96, D102): detects and matches
//! installed games, scans their save sets, asks the reconciler what to do
//! with each one, uploads batches, downloads and applies snapshots, watches
//! the save folders with a per-game debounce, never writes to disk while the
//! game runs, runs a periodic pulse, and publishes `GameView`s and `Event`s
//! to the host.
//!
//! Locking: every cycle or state change of one game holds that game's own
//! cycle lock (`cycle_lock`), so two cycles never race on one state file and
//! a game is only ever reconciled once at a time. The shared maps (`known`,
//! `cloud`, `docs`) are only held for short reads and writes, never across
//! hashing, sleeping or the network, so a long upload of one game never
//! blocks another game or the window.

use crate::api::{api_error_code, BatchPart, CloudSnapshotRow, CloudVersion, SaveApi};
use crate::detect::{detect_all, match_installed, roots_for, Installed, MatchOutcome, Sources};
use crate::manifest::{Cloud, Manifest, ManifestEntry};
use crate::placeholders::Roots;
use crate::reconcile::{decide, CloudView, Decision, Facts, WaitReason};
use crate::restore::{
    applicable_templates, apply, check_snapshot_paths, fetch_snapshot_files, ApplyMode, ApplyReport,
};
use crate::scan::{
    build_snapshot, os_label, scan_game, Detected, Excluded, HashCache, Scan, ScanOptions,
    SnapshotDoc,
};
use crate::state::{Conflict, GameState, StateStore};
use crate::Error;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, Mutex};

/// How long a game left waiting (running, or mid-write) is given before the
/// run loop looks at it again, without waiting for a whole pulse.
const WAITING_RECHECK: Duration = Duration::from_secs(30);

/// Snapshot documents are immutable per version; this many are remembered.
const DOC_CACHE_MAX: usize = 256;

/// Engine error code for a file that changed between the scan and the read
/// of an upload.
pub const CODE_CHANGED_WHILE_UPLOADING: &str = "changed_while_uploading";
/// Engine error code for a restore that could not move every superseded
/// file aside.
pub const CODE_LEFT_IN_PLACE: &str = "left_in_place";
/// Engine error code for a save file the upload could not read (permission
/// denied, or gone between the scan and the read).
pub const CODE_UNREADABLE: &str = "unreadable";
/// Engine error code for a failure that reached no server (DNS, timeout).
pub const CODE_NETWORK: &str = "network";
/// Engine error code for a game whose save set is empty while its base is
/// not (ruling R-C28): nothing is uploaded until the files are back, or the
/// game is disabled and re-enabled, which forgets the base and brings the
/// cloud copy back to disk (R-C43).
pub const CODE_LOCAL_EMPTY: &str = "local_empty";
/// Engine error code for a restore or download that found bytes on disk the
/// base did not know and moved them aside before writing (ruling R-C25); the
/// message is the bare path of where they went (ruling R-C45).
pub const CODE_LOCAL_CHANGES_KEPT: &str = "local_changes_kept";
/// Engine error code (and pause reason) for a full storage quota: the plan
/// includes saves, but the space is used up (ruling R-C31). The server says
/// so as a 402 `tier_insufficient` naming `emu_saves_quota_mb`, or as 507.
pub const CODE_QUOTA_EXCEEDED: &str = "quota_exceeded";

/// Engine error code for a cloud snapshot refused before anything was
/// written: a path outside the game's templates, a denied extension, or
/// another game's key (rulings R-C26, R-C46). The message is the reason.
pub const CODE_SNAPSHOT_REJECTED: &str = "snapshot_rejected";

/// The quota key a 402 names when the storage, not the plan, is the limit.
const STORAGE_QUOTA_KEY: &str = "emu_saves_quota_mb";

/// HTTP statuses of a batch the server refuses as malformed: resending the
/// same set can never succeed, so the game is parked (ruling R-C27).
const REFUSED_BATCH_STATUSES: &[u16] = &[400, 413, 422];

pub trait ProcessProbe: Send + Sync {
    /// True when any process belongs to the game: its executable, one of its
    /// command-line arguments or its working directory lies under
    /// `install_dir` or names one of `launch_exes` (spec D90: never write
    /// while the game runs).
    fn any_running_under(&self, install_dir: &Path, launch_exes: &[PathBuf]) -> bool;
}

/// The real probe: one process listing per call.
pub struct SysinfoProbe;

/// A path as lowercase components, whatever its spelling: backslashes and
/// forward slashes alike, the `\\?\` verbatim prefix dropped, and Wine's
/// `Z:` drive (which maps to `/`) dropped, so that
/// `Z:\home\deck\Game\Game.exe` from a Proton command line and
/// `/home/deck/Game` from the launcher compare equal component-wise.
fn norm_components(p: &str) -> Vec<String> {
    let s = p.trim().trim_matches('"').replace('\\', "/");
    let s = s.strip_prefix("//?/").unwrap_or(&s);
    let lower = s.to_lowercase();
    let lower = lower.strip_prefix("z:").unwrap_or(&lower);
    lower
        .split('/')
        .filter(|c| !c.is_empty() && *c != ".")
        .map(str::to_string)
        .collect()
}

fn under(path: &[String], dir: &[String]) -> bool {
    !dir.is_empty() && path.len() >= dir.len() && path[..dir.len()] == dir[..]
}

/// The lowercase file names a process may be recognised by when its name is
/// all that can be read: the launch executables' own names or, when the
/// manifest names none, every `.exe` directly under the install folder
/// (one directory listing per probe call).
fn fallback_names(install_dir: &Path, launch_exes: &[PathBuf]) -> Vec<String> {
    if !launch_exes.is_empty() {
        return launch_exes
            .iter()
            .filter_map(|l| norm_components(&l.to_string_lossy()).pop())
            .collect();
    }
    if install_dir.as_os_str().is_empty() {
        return Vec::new();
    }
    std::fs::read_dir(install_dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .map(|e| e.file_name().to_string_lossy().to_lowercase())
                .filter(|n| n.ends_with(".exe"))
                .collect()
        })
        .unwrap_or_default()
}

/// The pure matcher behind `SysinfoProbe`. Under Proton or Wine the process
/// is `wine64-preloader` and the game only shows up in its arguments, so the
/// arguments and working directory are looked at as well as the exe. On
/// Windows, sysinfo reads an elevated or anti-cheat-protected process from a
/// non-elevated Companion as an empty exe with no arguments and no working
/// directory (reading them needs `PROCESS_VM_READ`); only its name survives,
/// so when the exe or the arguments are missing the name is matched,
/// case-insensitively, against `fallback_names`.
pub fn process_matches(
    exe: Option<&Path>,
    cmd: &[OsString],
    cwd: Option<&Path>,
    name: &OsStr,
    install_dir: &Path,
    launch_exes: &[PathBuf],
) -> bool {
    let names = fallback_names(install_dir, launch_exes);
    matches_with_names(exe, cmd, cwd, name, install_dir, launch_exes, &names)
}

fn matches_with_names(
    exe: Option<&Path>,
    cmd: &[OsString],
    cwd: Option<&Path>,
    name: &OsStr,
    install_dir: &Path,
    launch_exes: &[PathBuf],
    names: &[String],
) -> bool {
    let dir = norm_components(&install_dir.to_string_lossy());
    let exes: Vec<Vec<String>> = launch_exes
        .iter()
        .map(|l| norm_components(&l.to_string_lossy()))
        .filter(|l| !l.is_empty())
        .collect();
    let hit = |p: &str| {
        let c = norm_components(p);
        !c.is_empty() && (under(&c, &dir) || exes.contains(&c))
    };
    if exe.is_some_and(|e| hit(&e.to_string_lossy()))
        || cmd.iter().any(|a| hit(&a.to_string_lossy()))
        || cwd.is_some_and(|d| under(&norm_components(&d.to_string_lossy()), &dir))
    {
        return true;
    }
    let exe_unread = exe.is_none_or(|e| e.as_os_str().is_empty());
    if exe_unread || cmd.is_empty() {
        let n = name.to_string_lossy().to_lowercase();
        return !n.is_empty() && names.contains(&n);
    }
    false
}

impl ProcessProbe for SysinfoProbe {
    fn any_running_under(&self, install_dir: &Path, launch_exes: &[PathBuf]) -> bool {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
        let Ok(mut sys) = sysinfo::System::new() else {
            return false;
        };
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_exe(UpdateKind::OnlyIfNotSet)
                .with_cmd(UpdateKind::OnlyIfNotSet)
                .with_cwd(UpdateKind::OnlyIfNotSet),
        );
        let names = fallback_names(install_dir, launch_exes);
        sys.processes().values().any(|p| {
            matches_with_names(
                p.exe(),
                p.cmd(),
                p.cwd(),
                p.name(),
                install_dir,
                launch_exes,
                &names,
            )
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Status {
    UpToDate,
    Uploading,
    Downloading,
    Conflict,
    NoMatch,
    Unsupported { reason: String },
    TooLarge,
    Excluded,
    Waiting,
    Behind { error: String },
    NeverSynced,
}

#[derive(Clone, Debug, Serialize)]
pub struct GameView {
    pub key: String,
    pub title: String,
    pub store: String,
    /// The launcher's own id: Steam appid, GOG id, Epic catalogue item id (R-C8).
    pub store_id: String,
    pub install_dir: PathBuf,
    pub status: Status,
    pub enabled: bool,
    pub include_config: bool,
    pub total_bytes: u64,
    pub snapshot_count: i64,
    pub last_saved_at: Option<String>,
    pub last_device: Option<String>,
    pub excluded: Vec<Excluded>,
    pub cloud_flags: Cloud,
    pub manifest_name: Option<String>,
    /// Both sides of an open conflict, for the conflict card (R-C32); `None`
    /// when there is no conflict.
    pub conflict: Option<ConflictView>,
}

/// The dates the conflict card shows. `cloud_at` is when the cloud side was
/// written (the listing's `server_created_at` for `cloud_version`), and
/// `local_at` is the newest modification time among this device's files in
/// the last scan; either is `None` when it is not known.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ConflictView {
    pub cloud_version: String,
    pub cloud_at: Option<String>,
    pub local_at: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// A struct variant, not `Games(Vec<_>)`: serde cannot put an internal
    /// `type` tag on a bare sequence, so the list travels as `games`.
    Games {
        games: Vec<GameView>,
    },
    Progress {
        key: String,
        done: usize,
        total: usize,
    },
    Conflict {
        key: String,
        title: String,
    },
    /// `code` is the API's code (`reference_stale`, `tier_insufficient`,
    /// `device_paused`, ...) or one of the engine's `CODE_*`; the window maps
    /// it to a translated message and falls back to `message`.
    Error {
        key: Option<String>,
        code: Option<String>,
        message: String,
    },
    Quota {
        used_bytes: i64,
        limit_bytes: i64,
    },
}

/// See `EngineConfig::roots_override`.
pub type RootsOverride = Box<dyn Fn(&mut Roots) + Send + Sync>;

pub struct EngineConfig {
    pub state_dir: PathBuf,
    pub manifest: Manifest,
    pub sources: Sources,
    pub set_max_bytes: u64,
    pub device_label: String,
    pub pulse_every: Duration,
    pub debounce: Duration,
    /// Two scans this far apart must agree before a set is uploaded.
    pub stable_gap: Duration,
    /// Test hook: adjust the placeholder roots of every game (point
    /// `<winDocuments>` at a temp folder). Production leaves it `None`.
    pub roots_override: Option<RootsOverride>,
}

/// What identifies one detected, matched game; cloned out of `known` so a
/// cycle never holds the shared map.
#[derive(Clone)]
struct Game {
    key: String,
    name: String,
    entry: ManifestEntry,
    installed: Installed,
    roots: Roots,
}

/// A game plus what its latest scan found.
struct Known {
    game: Game,
    last_scan: Option<Arc<Scan>>,
    status: Status,
}

/// Which files a batch must send as bytes even when the cloud already holds
/// the same hash at that path.
#[derive(Clone, Debug)]
enum ForceBytes {
    Diff,
    Paths(BTreeSet<String>),
    All,
}

impl ForceBytes {
    fn covers(&self, path: &str) -> bool {
        match self {
            ForceBytes::Diff => false,
            ForceBytes::Paths(p) => p.contains(path),
            ForceBytes::All => true,
        }
    }

    /// After a 409 `reference_stale` the server names the reference it could
    /// not honour; that file travels as bytes next time. When it names none,
    /// everything does.
    fn after_stale(e: &Error) -> ForceBytes {
        let path = match e {
            Error::Api { body, .. } => serde_json::from_str::<serde_json::Value>(body)
                .ok()
                .and_then(|v| {
                    v.pointer("/error/path")
                        .and_then(|p| p.as_str())
                        .map(str::to_string)
                })
                .filter(|p| !p.is_empty()),
            _ => None,
        };
        match path {
            Some(p) => ForceBytes::Paths(BTreeSet::from([p])),
            None => ForceBytes::All,
        }
    }
}

/// Stored path to hash, the shape the reconciler compares.
fn hashes(scan: &Scan) -> BTreeMap<String, String> {
    scan.files
        .iter()
        .map(|f| (f.stored.clone(), f.hash.clone()))
        .collect()
}

/// Prefix of the engine's own "paused" and "unreadable" errors, which
/// travel as `Error::State` because the crate error has no variant for them.
const PAUSED_PREFIX: &str = "cloud save is paused: ";
const UNREADABLE_PREFIX: &str = "unreadable: ";
/// Prefix of the engine's refusal to resend a set the server already
/// refused as malformed; the code that parked it follows.
const PARKED_PREFIX: &str = "parked until the save set changes: ";
/// Prefix of the engine's refusal of a cloud snapshot (R-C46); the reason
/// follows.
const REJECTED_PREFIX: &str = "snapshot refused: ";

/// The engine's refusal of a cloud snapshot, carrying `reason`.
fn rejection(reason: &str) -> Error {
    Error::State(format!("{REJECTED_PREFIX}{reason}"))
}

/// The reason of a refusal made by `rejection`, when `e` is one.
fn rejection_reason(e: &Error) -> Option<&str> {
    match e {
        Error::State(s) => s.strip_prefix(REJECTED_PREFIX),
        _ => None,
    }
}

/// True for a 402 whose body names the storage quota: the plan includes
/// saves and the space is full (ruling R-C31).
fn is_storage_quota(status: u16, body: &str) -> bool {
    status == 402
        && serde_json::from_str::<serde_json::Value>(body)
            .ok()
            .and_then(|v| {
                v.pointer("/error/required_quota")
                    .and_then(|q| q.as_str())
                    .map(|q| q == STORAGE_QUOTA_KEY)
            })
            .unwrap_or(false)
}

/// The API code as the engine reports it: the server's own, except that a
/// 402 naming the storage quota reads `quota_exceeded`.
fn api_code(status: u16, code: &str, body: &str) -> String {
    if is_storage_quota(status, body) {
        CODE_QUOTA_EXCEEDED.to_string()
    } else {
        code.to_string()
    }
}

/// The machine-readable code of an error, when it has one.
fn code_of(e: &Error) -> Option<String> {
    match e {
        Error::Api { status, code, body } => Some(api_code(*status, code, body)),
        Error::Network(_) => Some(CODE_NETWORK.into()),
        Error::State(s) if s.starts_with(UNREADABLE_PREFIX) => Some(CODE_UNREADABLE.into()),
        Error::State(s) if s.starts_with(PARKED_PREFIX) => {
            Some(s[PARKED_PREFIX.len()..].to_string())
        }
        Error::State(s) if s.starts_with(REJECTED_PREFIX) => Some(CODE_SNAPSHOT_REJECTED.into()),
        _ => None,
    }
}

/// A fingerprint of a local set: every stored path with its hash (R-C27).
fn set_fingerprint(local: &BTreeMap<String, String>) -> String {
    let mut h = Sha256::new();
    for (path, hash) in local {
        h.update(path.as_bytes());
        h.update(b"\0");
        h.update(hash.as_bytes());
        h.update(b"\n");
    }
    hex::encode(h.finalize())
}

/// The short, stable form of an error for a game's status: its code when it
/// has one.
fn short_error(e: &Error) -> String {
    code_of(e).unwrap_or_else(|| e.to_string())
}

/// True for the engine's own "paused" refusals and for the answers that
/// cause a pause: both are reported once, by the pause, not per game. A
/// parked game's refusal is quiet too: its error was reported when the
/// server refused the set, and repeating it every cycle says nothing new.
/// So is a refused cloud snapshot, reported once per version by the cycle
/// that refused it (R-C46).
fn is_pause_error(e: &Error) -> bool {
    matches!(e, Error::State(s) if s.starts_with(PAUSED_PREFIX)
        || s.starts_with(PARKED_PREFIX)
        || s.starts_with(REJECTED_PREFIX))
        || pause_reason(e).is_some()
}

/// An engine-wide pause: why, and whether it stops everything or only
/// uploads.
#[derive(Clone, Debug, PartialEq)]
struct Pause {
    reason: String,
    /// True for `unauthorized` and `device_paused`: the device may not talk
    /// to the server at all. False for the plan and storage refusals
    /// (`tier_insufficient`, `quota_exceeded`), which only stop uploads:
    /// reads are free at any tier (spec D51), so downloads, keep-cloud and
    /// restore go on.
    everything: bool,
}

/// Errors that pause the engine rather than fail one game: the device token
/// is refused (401), the device was paused on the site, the plan does not
/// include saves (402 `tier_insufficient`) or the storage is full (507
/// `quota_exceeded`). Retrying any of them per game per pulse would only
/// hammer the server with requests it will refuse.
fn pause_reason(e: &Error) -> Option<Pause> {
    let Error::Api { status, code, body } = e else {
        return None;
    };
    if is_storage_quota(*status, body) {
        return Some(Pause {
            reason: CODE_QUOTA_EXCEEDED.into(),
            everything: false,
        });
    }
    if *status == 401 {
        return Some(Pause {
            reason: "unauthorized".into(),
            everything: true,
        });
    }
    if code == "device_paused" {
        return Some(Pause {
            reason: code.clone(),
            everything: true,
        });
    }
    let plan_or_storage = matches!(code.as_str(), "tier_insufficient" | "quota_exceeded");
    if *status == 402 || *status == 507 || plan_or_storage {
        return Some(Pause {
            reason: if code.is_empty() {
                status.to_string()
            } else {
                code.clone()
            },
            everything: false,
        });
    }
    None
}

/// True when a watch on `root` reports events for `path`: anything below it
/// for a recursive watch, only its direct children for a non-recursive one.
fn watch_covers(root: &Path, recursive: bool, path: &Path) -> bool {
    if recursive {
        path.starts_with(root)
    } else {
        path == root || path.parent() == Some(root)
    }
}

/// The listing's `server_created_at` for `version`, when the listing's head
/// for `key` is that version.
fn cloud_head_at(
    rows: &BTreeMap<String, CloudSnapshotRow>,
    key: &str,
    version: &str,
) -> Option<String> {
    rows.get(key)
        .and_then(|r| r.current.as_ref())
        .filter(|v| v.version_id == version)
        .map(|v| v.server_created_at.clone())
}

fn scan_options(g: &Game, st: &GameState, set_max_bytes: u64) -> ScanOptions {
    ScanOptions {
        include_config: st.include_config,
        set_max_bytes,
        store: g.installed.store.as_str().to_string(),
    }
}

/// Runs `scan_game` on the blocking pool: hashing a large save set must not
/// stall the async runtime.
async fn scan_blocking(
    entry: ManifestEntry,
    roots: Roots,
    opts: ScanOptions,
    mut cache: HashCache,
) -> Result<(Scan, HashCache), Error> {
    tokio::task::spawn_blocking(move || {
        let scan = scan_game(&entry, &roots, &opts, &mut cache)?;
        Ok((scan, cache))
    })
    .await
    .map_err(|e| Error::State(format!("scan task failed: {e}")))?
}

/// Resolves once `shutdown` is true or its sender is gone.
async fn stopped(shutdown: &mut tokio::sync::watch::Receiver<bool>) {
    loop {
        if *shutdown.borrow_and_update() {
            return;
        }
        if shutdown.changed().await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
type Hook = std::sync::Mutex<Option<Box<dyn FnMut() + Send>>>;

/// Deterministic seams for the tests; each hook fires once.
#[cfg(test)]
#[derive(Default)]
struct TestHooks {
    /// Between the two scans of a stability check.
    between_scans: Hook,
    /// After the upload plan is made, before the files are read.
    before_upload_read: Hook,
}

#[cfg(test)]
fn fire(h: &Hook) {
    let f = h.lock().unwrap().take();
    if let Some(mut f) = f {
        f();
    }
}

pub struct Engine {
    cfg: EngineConfig,
    api: Arc<dyn SaveApi>,
    probe: Arc<dyn ProcessProbe>,
    events: broadcast::Sender<Event>,
    store: StateStore,
    known: Mutex<BTreeMap<String, Known>>,
    unmatched: Mutex<Vec<Installed>>,
    /// One lock per game key: held for the whole of a cycle of that game.
    cycles: std::sync::Mutex<HashMap<String, Arc<Mutex<()>>>>,
    /// The last successful listing, by game key.
    cloud: Mutex<BTreeMap<String, CloudSnapshotRow>>,
    /// Snapshot documents already read, by (save id, version id).
    docs: Mutex<HashMap<(String, String), BTreeMap<String, String>>>,
    /// Engine-wide pause (401, device paused, 402, quota), while paused.
    paused: std::sync::Mutex<Option<Pause>>,
    /// Games whose last cycle ended waiting, for the run loop to look at again.
    recheck: std::sync::Mutex<BTreeSet<String>>,
    /// Games already told their save set is empty (R-C28), so the error is
    /// raised once per game until the set reappears.
    local_empty_reported: std::sync::Mutex<BTreeSet<String>>,
    /// The cloud head refused per game (R-C46), by game key: while it is
    /// still the head it is neither downloaded nor reported again.
    rejected: std::sync::Mutex<HashMap<String, String>>,
    waiting_recheck: Duration,
    #[cfg(test)]
    hooks: TestHooks,
}

impl Engine {
    pub fn new(
        cfg: EngineConfig,
        api: Arc<dyn SaveApi>,
        probe: Arc<dyn ProcessProbe>,
        events: broadcast::Sender<Event>,
    ) -> Engine {
        let store = StateStore::new(cfg.state_dir.clone());
        Engine {
            cfg,
            api,
            probe,
            events,
            store,
            known: Mutex::new(BTreeMap::new()),
            unmatched: Mutex::new(Vec::new()),
            cycles: std::sync::Mutex::new(HashMap::new()),
            cloud: Mutex::new(BTreeMap::new()),
            docs: Mutex::new(HashMap::new()),
            paused: std::sync::Mutex::new(None),
            recheck: std::sync::Mutex::new(BTreeSet::new()),
            local_empty_reported: std::sync::Mutex::new(BTreeSet::new()),
            rejected: std::sync::Mutex::new(HashMap::new()),
            waiting_recheck: WAITING_RECHECK,
            #[cfg(test)]
            hooks: TestHooks::default(),
        }
    }

    /// How soon `run` looks again at a game left waiting (default 30 s).
    pub fn with_waiting_recheck(mut self, every: Duration) -> Engine {
        self.waiting_recheck = every;
        self
    }

    fn emit(&self, e: Event) {
        // No receiver is not an error: the window may simply be closed.
        let _ = self.events.send(e);
    }

    fn emit_error(&self, key: Option<&str>, e: &Error) {
        self.emit(Event::Error {
            key: key.map(str::to_string),
            code: code_of(e),
            message: e.to_string(),
        });
    }

    /// Why the engine is paused, while it is, until `set_enabled`,
    /// `set_include_config`, `sync_now` or a successful `retry_pause` clears
    /// it. `unauthorized` and
    /// `device_paused` stop every cycle; `tier_insufficient` and
    /// `quota_exceeded` stop uploads only (spec D51).
    pub fn paused(&self) -> Option<String> {
        self.pause().map(|p| p.reason)
    }

    fn pause(&self) -> Option<Pause> {
        self.paused
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// The reason, when the pause stops every cycle.
    fn full_pause(&self) -> Option<String> {
        self.pause().filter(|p| p.everything).map(|p| p.reason)
    }

    fn clear_pause(&self) {
        *self.paused.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }

    /// Clears `pause` when it is still the stored one: a pause raised
    /// meanwhile for another reason stands. True when it was cleared.
    fn clear_checked_pause(&self, pause: &Pause) -> bool {
        let cleared = {
            let mut p = self.paused.lock().unwrap_or_else(|p| p.into_inner());
            if p.as_ref() == Some(pause) {
                *p = None;
                true
            } else {
                false
            }
        };
        if cleared {
            tracing::info!(reason = %pause.reason, "companion.saves.engine.pause_cleared");
        }
        cleared
    }

    /// Re-checks a pause and clears it when the server now accepts what it
    /// refused (ruling R-C34): a plan upgraded, a device resumed on the site,
    /// or space freed recovers without anyone opening the window.
    /// `device_paused` is re-checked with a write probe (ruling R-C42),
    /// because reads stay open for a paused device and a `quota()` answer
    /// proves nothing; a 423 keeps the pause without a word. The plan and
    /// storage refusals are re-checked with one `quota()` call, and
    /// `quota_exceeded` is only cleared when the answer shows room left.
    /// `unauthorized` is never re-checked here: the token itself was refused
    /// and only a new one helps. True when the pause was cleared; false when
    /// there was none, or it still holds (a repeat of the same refusal stays
    /// quiet). The pulse calls this once per cycle.
    pub async fn retry_pause(&self) -> bool {
        let Some(pause) = self.pause() else {
            return false;
        };
        if pause.reason == "unauthorized" {
            return false;
        }
        if pause.reason == "device_paused" {
            return match self.api.probe_write().await {
                Ok(()) => self.clear_checked_pause(&pause),
                Err(e) if api_error_code(&e) == Some("device_paused") => {
                    tracing::debug!("companion.saves.engine.still_paused");
                    false
                }
                Err(e) => {
                    self.maybe_pause(&e);
                    false
                }
            };
        }
        match self.api.quota().await {
            Ok(q) => {
                self.emit(Event::Quota {
                    used_bytes: q.used_bytes,
                    limit_bytes: q.limit_bytes,
                });
                if pause.reason == CODE_QUOTA_EXCEEDED
                    && q.limit_bytes > 0
                    && q.used_bytes >= q.limit_bytes
                {
                    return false;
                }
                self.clear_checked_pause(&pause)
            }
            Err(e) => {
                self.maybe_pause(&e);
                false
            }
        }
    }

    /// Enters the pause when `e` calls for it; one event on the way in.
    /// True when the engine is (now) paused because of `e`.
    fn maybe_pause(&self, e: &Error) -> bool {
        let Some(pause) = pause_reason(e) else {
            return false;
        };
        let reason = pause.reason.clone();
        let fresh = {
            let mut p = self.paused.lock().unwrap_or_else(|p| p.into_inner());
            // Never downgrade a full pause; an uploads-only one may widen.
            // A new pause, an escalation from upload-only to everything, or a
            // different reason at the same level all replace what is stored
            // and are announced; only a repeat of the same pause stays quiet.
            let fresh = match p.as_ref() {
                None => true,
                Some(cur) => {
                    (!cur.everything && pause.everything)
                        || (cur.everything == pause.everything && cur.reason != pause.reason)
                }
            };
            if fresh {
                *p = Some(pause);
            }
            fresh
        };
        if fresh {
            tracing::warn!(reason = %reason, "companion.saves.engine.paused");
            self.emit(Event::Error {
                key: None,
                code: Some(reason),
                message: e.to_string(),
            });
        }
        true
    }

    fn paused_error(reason: &str) -> Error {
        Error::State(format!("{PAUSED_PREFIX}{reason}"))
    }

    fn cycle_lock(&self, key: &str) -> Arc<Mutex<()>> {
        self.cycles
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .entry(key.to_string())
            .or_default()
            .clone()
    }

    fn mark_recheck(&self, key: &str) {
        self.recheck
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(key.to_string());
    }

    fn take_rechecks(&self) -> BTreeSet<String> {
        std::mem::take(&mut *self.recheck.lock().unwrap_or_else(|p| p.into_inner()))
    }

    fn load_state(&self, key: &str) -> Result<GameState, Error> {
        Ok(self.store.load(key)?.unwrap_or_else(|| GameState {
            key: key.to_string(),
            ..Default::default()
        }))
    }

    /// The persisted state of one game (a fresh default when there is none).
    pub async fn state(&self, key: &str) -> Result<GameState, Error> {
        self.load_state(key)
    }

    async fn game(&self, key: &str) -> Option<Game> {
        self.known.lock().await.get(key).map(|k| k.game.clone())
    }

    /// Records a game's latest status (and scan, when there is a new one).
    async fn publish(&self, key: &str, status: Status, scan: Option<Option<Arc<Scan>>>) {
        if let Some(k) = self.known.lock().await.get_mut(key) {
            k.status = status;
            if let Some(scan) = scan {
                k.last_scan = scan;
            }
        }
    }

    fn launch_exes(g: &Game) -> Vec<PathBuf> {
        g.entry
            .launch
            .iter()
            .filter_map(|t| crate::placeholders::expand(t, &g.roots))
            .filter(|e| !e.pattern.contains(['*', '?', '[']))
            .map(|e| PathBuf::from(e.pattern))
            .collect()
    }

    fn running(&self, g: &Game) -> bool {
        self.probe
            .any_running_under(&g.installed.install_dir, &Self::launch_exes(g))
    }

    /// Detect, match and scan every game. No network.
    pub async fn rescan(&self) -> Result<Vec<GameView>, Error> {
        // Manual picks live in the state of their "store:id" key (pick_manifest).
        let overrides: HashMap<String, String> = self
            .store
            .list()?
            .into_iter()
            .filter_map(|s| s.manual_pick.map(|p| (s.key, p)))
            .collect();
        let mut games = Vec::new();
        let mut unmatched = Vec::new();
        for inst in detect_all(&self.cfg.sources) {
            match match_installed(&self.cfg.manifest, inst, &overrides) {
                MatchOutcome::Matched(m) => {
                    let mut roots = roots_for(&m.installed, m.entry);
                    if let Some(f) = &self.cfg.roots_override {
                        f(&mut roots);
                    }
                    games.push(Game {
                        key: m.key,
                        name: m.name.to_string(),
                        entry: m.entry.clone(),
                        installed: m.installed,
                        roots,
                    });
                }
                MatchOutcome::NoMatch(i) => unmatched.push(i),
            }
        }
        let mut known = BTreeMap::new();
        for g in games {
            let lock = self.cycle_lock(&g.key);
            let (last_scan, status) = match lock.try_lock() {
                Ok(_cycle) => match self.scan_locked(&g).await {
                    Ok((status, scan)) => (scan, status),
                    Err(e) => (
                        None,
                        Status::Behind {
                            error: short_error(&e),
                        },
                    ),
                },
                // A cycle is running on this game right now: keep what it
                // last published rather than wait for its upload to finish.
                Err(_) => match self.known.lock().await.get(&g.key) {
                    Some(k) => (k.last_scan.clone(), k.status.clone()),
                    None => (None, Status::NeverSynced),
                },
            };
            known.insert(
                g.key.clone(),
                Known {
                    game: g,
                    last_scan,
                    status,
                },
            );
        }
        *self.known.lock().await = known;
        *self.unmatched.lock().await = unmatched;
        let views = self.views().await?;
        self.emit(Event::Games {
            games: views.clone(),
        });
        Ok(views)
    }

    /// Scans one game and works out its resting status. The caller holds the
    /// game's cycle lock: only the hash cache of the state is written here.
    async fn scan_locked(&self, g: &Game) -> Result<(Status, Option<Arc<Scan>>), Error> {
        let mut st = self.load_state(&g.key)?;
        if st.manifest_name.is_empty() {
            st.manifest_name = g.name.clone();
        }
        if let Some(reason) = g.entry.unsupported_reason() {
            self.store.save(&st)?;
            return Ok((Status::Unsupported { reason }, None));
        }
        let opts = scan_options(g, &st, self.cfg.set_max_bytes);
        let (scan, cache) =
            scan_blocking(g.entry.clone(), g.roots.clone(), opts, st.cache.clone()).await?;
        st.cache = cache;
        let status = if !st.enabled {
            Status::Excluded
        } else if scan.too_large {
            Status::TooLarge
        } else if st.conflict.is_some() {
            Status::Conflict
        } else if let Some(err) = &st.last_error {
            Status::Behind { error: err.clone() }
        } else if st.base_snapshot_version.is_none() {
            Status::NeverSynced
        } else if hashes(&scan) == st.base {
            Status::UpToDate
        } else {
            Status::Waiting
        };
        self.store.save(&st)?;
        Ok((status, Some(Arc::new(scan))))
    }

    /// Scans and publishes one game; the caller holds its cycle lock.
    async fn rescan_locked(&self, g: &Game) -> Result<(Status, Option<Arc<Scan>>), Error> {
        match self.scan_locked(g).await {
            Ok((status, scan)) => {
                self.publish(&g.key, status.clone(), Some(scan.clone()))
                    .await;
                Ok((status, scan))
            }
            Err(e) => {
                self.publish(
                    &g.key,
                    Status::Behind {
                        error: short_error(&e),
                    },
                    Some(None),
                )
                .await;
                Err(e)
            }
        }
    }

    async fn views(&self) -> Result<Vec<GameView>, Error> {
        let paused = self.full_pause();
        let cloud = self.cloud.lock().await.clone();
        let known: Vec<(Game, Option<Arc<Scan>>, Status)> = self
            .known
            .lock()
            .await
            .values()
            .map(|k| (k.game.clone(), k.last_scan.clone(), k.status.clone()))
            .collect();
        let mut out = Vec::new();
        for (g, scan, status) in known {
            let st = self.load_state(&g.key)?;
            let row = cloud.get(&g.key);
            let current = row.and_then(|r| r.current.as_ref());
            let conflict = st.conflict.as_ref().map(|c| ConflictView {
                cloud_version: c.cloud_version.clone(),
                cloud_at: c.cloud_at.clone().or_else(|| {
                    current
                        .filter(|v| v.version_id == c.cloud_version)
                        .map(|v| v.server_created_at.clone())
                }),
                local_at: scan
                    .as_ref()
                    .and_then(|s| s.files.iter().map(|f| f.mtime).max())
                    .map(|t| t.to_rfc3339()),
            });
            let status = match &paused {
                Some(reason) => Status::Behind {
                    error: reason.clone(),
                },
                None => status,
            };
            out.push(GameView {
                key: g.key.clone(),
                title: g.name.clone(),
                store: g.installed.store.as_str().to_string(),
                store_id: g.installed.store_id.clone(),
                install_dir: g.installed.install_dir.clone(),
                status,
                enabled: st.enabled,
                include_config: st.include_config,
                total_bytes: scan.as_ref().map(|s| s.total_bytes).unwrap_or(0),
                snapshot_count: row.map(|r| r.version_count).unwrap_or(0),
                last_saved_at: current.map(|v| v.server_created_at.clone()),
                last_device: current.and_then(|v| v.device_token_id.clone()),
                excluded: scan
                    .as_ref()
                    .map(|s| s.excluded.clone())
                    .unwrap_or_default(),
                cloud_flags: g.entry.cloud.clone(),
                manifest_name: Some(g.name.clone()),
                conflict,
            });
        }
        for i in self.unmatched.lock().await.iter() {
            out.push(GameView {
                key: format!("{}:{}", i.store.as_str(), i.store_id),
                title: i.title.clone(),
                store: i.store.as_str().to_string(),
                store_id: i.store_id.clone(),
                install_dir: i.install_dir.clone(),
                status: Status::NoMatch,
                enabled: false,
                include_config: false,
                total_bytes: 0,
                snapshot_count: 0,
                last_saved_at: None,
                last_device: None,
                excluded: vec![],
                cloud_flags: Cloud::default(),
                manifest_name: None,
                conflict: None,
            });
        }
        Ok(out)
    }

    async fn emit_games(&self) {
        if let Ok(games) = self.views().await {
            self.emit(Event::Games { games });
        }
    }

    /// Replaces the listing only when the call succeeded: an absent row must
    /// always mean "the server confirmed there is none", never "the listing
    /// failed" (the reconciler reads `None` as the cloud copy being gone).
    async fn refresh_cloud(&self) -> Result<(), Error> {
        let rows = self.api.list_pc_snapshots().await?;
        *self.cloud.lock().await = rows.into_iter().map(|r| (r.core.clone(), r)).collect();
        Ok(())
    }

    /// A failed listing: nothing is decided against a missing cloud view.
    /// A pausing error pauses the engine; any other marks the games behind.
    async fn listing_failed(&self, only: Option<&str>, e: &Error) {
        if !self.maybe_pause(e) {
            for k in self.known.lock().await.values_mut() {
                if only.is_some_and(|key| key != k.game.key) {
                    continue;
                }
                let idle = matches!(
                    k.status,
                    Status::Excluded | Status::Unsupported { .. } | Status::TooLarge
                );
                if !idle {
                    k.status = Status::Behind {
                        error: short_error(e),
                    };
                }
            }
            self.emit_error(only, e);
        }
        self.emit_games().await;
    }

    async fn snapshot_hashes(
        &self,
        save_id: &str,
        version_id: &str,
    ) -> Result<BTreeMap<String, String>, Error> {
        let id = (save_id.to_string(), version_id.to_string());
        if let Some(files) = self.docs.lock().await.get(&id) {
            return Ok(files.clone());
        }
        let bytes = self.api.download_version(save_id, version_id).await?;
        let doc: SnapshotDoc = serde_json::from_slice(&bytes)?;
        let files: BTreeMap<String, String> = doc
            .files
            .iter()
            .map(|f| (f.path.clone(), f.hash.clone()))
            .collect();
        let mut docs = self.docs.lock().await;
        if docs.len() >= DOC_CACHE_MAX {
            docs.clear();
        }
        docs.insert(id, files.clone());
        Ok(files)
    }

    /// The cloud side of one game from the last successful listing: `None`
    /// only when that listing had no row for it.
    async fn cloud_view(&self, key: &str) -> Result<Option<CloudView>, Error> {
        let row = self.cloud.lock().await.get(key).cloned();
        let Some(row) = row else { return Ok(None) };
        let Some(cur) = row.current else {
            return Ok(Some(CloudView {
                snapshot_version: None,
                files: BTreeMap::new(),
            }));
        };
        let files = self.snapshot_hashes(&row.save_id, &cur.version_id).await?;
        Ok(Some(CloudView {
            snapshot_version: Some(cur.version_id),
            files,
        }))
    }

    /// One pulse: the cloud listing once, then every game. While fully
    /// paused it does nothing but report, and a full pause stops the pulse
    /// where it is; while uploads are paused, every game is still reconciled
    /// and only its uploads are held back.
    pub async fn reconcile_all(&self) -> Result<(), Error> {
        if self.full_pause().is_some() {
            self.emit_games().await;
            return Ok(());
        }
        if let Err(e) = self.refresh_cloud().await {
            self.listing_failed(None, &e).await;
            return Err(e);
        }
        let keys: Vec<String> = self.known.lock().await.keys().cloned().collect();
        for key in keys {
            if self.full_pause().is_some() {
                break;
            }
            if let Err(e) = self.reconcile_one(&key).await {
                if !is_pause_error(&e) {
                    self.emit_error(Some(&key), &e);
                }
            }
        }
        if self.full_pause().is_none() {
            match self.api.quota().await {
                Ok(q) => self.emit(Event::Quota {
                    used_bytes: q.used_bytes,
                    limit_bytes: q.limit_bytes,
                }),
                Err(e) => {
                    if !self.maybe_pause(&e) {
                        self.emit_error(None, &e);
                    }
                }
            }
        }
        self.emit_games().await;
        Ok(())
    }

    /// Clears a pause and runs a pulse now.
    pub async fn sync_now(&self) -> Result<(), Error> {
        self.clear_pause();
        self.reconcile_all().await
    }

    /// One cycle of one game, with a fresh cloud listing. A failure is also
    /// reported as an `Event::Error` for that game (a pause is reported
    /// once, by the pause itself).
    pub async fn reconcile_game(&self, key: &str) -> Result<Decision, Error> {
        if let Some(reason) = self.full_pause() {
            return Err(Self::paused_error(&reason));
        }
        if let Err(e) = self.refresh_cloud().await {
            self.listing_failed(Some(key), &e).await;
            return Err(e);
        }
        let d = self.reconcile_one(key).await;
        if let Err(e) = &d {
            if !is_pause_error(e) {
                self.emit_error(Some(key), e);
            }
        }
        self.emit_games().await;
        d
    }

    /// Uploads are held back while any pause is on: the game says why and
    /// the cycle ends without sending anything.
    async fn upload_paused(&self, key: &str) -> Option<Error> {
        let reason = self.paused()?;
        self.publish(
            key,
            Status::Behind {
                error: reason.clone(),
            },
            None,
        )
        .await;
        Some(Self::paused_error(&reason))
    }

    /// One cycle under the game's cycle lock, against the current listing.
    async fn reconcile_one(&self, key: &str) -> Result<Decision, Error> {
        let lock = self.cycle_lock(key);
        let _cycle = lock.lock().await;
        let d = self.reconcile_locked(key, ForceBytes::Diff, false).await;
        // An emptied folder is not rechecked on a timer: nothing changes
        // until its files come back, which the watcher and the pulse see.
        if matches!(
            d,
            Ok(Decision::Waiting {
                reason: WaitReason::GameRunning | WaitReason::Unstable
            })
        ) {
            self.mark_recheck(key);
        }
        d
    }

    /// A failed cycle: the game is behind. A pausing error pauses the whole
    /// engine instead and is not kept against the game.
    async fn fail(&self, key: &str, st: &mut GameState, e: Error) -> Result<Decision, Error> {
        let msg = short_error(&e);
        self.publish(key, Status::Behind { error: msg.clone() }, None)
            .await;
        if !self.maybe_pause(&e) {
            st.last_error = Some(msg);
        }
        self.store.save(st)?;
        Err(e)
    }

    /// Uploads are held back while the set is the one the server refused as
    /// malformed (R-C27): the game stays behind with that error, and the
    /// refusal is quiet (`is_pause_error`), so no attempt and no event
    /// repeats until the set changes.
    async fn upload_parked(
        &self,
        key: &str,
        st: &GameState,
        local: &BTreeMap<String, String>,
    ) -> Option<Error> {
        let parked = st.parked_set.as_deref()?;
        if parked != set_fingerprint(local) {
            return None;
        }
        let code = st
            .last_error
            .clone()
            .unwrap_or_else(|| "validation_failed".into());
        self.publish(
            key,
            Status::Behind {
                error: code.clone(),
            },
            None,
        )
        .await;
        Some(Error::State(format!("{PARKED_PREFIX}{code}")))
    }

    /// Parks the set when the batch was refused as malformed (R-C27).
    fn park_if_refused(st: &mut GameState, local: &BTreeMap<String, String>, e: &Error) {
        if let Error::Api { status, .. } = e {
            if REFUSED_BATCH_STATUSES.contains(status) {
                st.parked_set = Some(set_fingerprint(local));
            }
        }
    }

    /// The error raised once per game when its save set is empty against a
    /// non-empty base (R-C28); forgotten as soon as the set reappears.
    fn note_local_empty(&self, key: &str, empty: bool) {
        let fresh = {
            let mut seen = self
                .local_empty_reported
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if empty {
                seen.insert(key.to_string())
            } else {
                seen.remove(key);
                false
            }
        };
        if fresh {
            tracing::warn!(key, "companion.saves.engine.local_empty");
            self.emit(Event::Error {
                key: Some(key.to_string()),
                code: Some(CODE_LOCAL_EMPTY.into()),
                message:
                    "the save folder is empty; nothing is uploaded until the files are back, \
                          or until the game is turned off and on again to bring the cloud copy back"
                        .into(),
            });
        }
    }

    /// True when `version` is the head this game already refused (R-C46).
    /// A different head forgets the refusal, so it is tried afresh.
    fn refused_before(&self, key: &str, version: &str) -> bool {
        let mut rejected = self.rejected.lock().unwrap_or_else(|p| p.into_inner());
        match rejected.get(key) {
            Some(v) if v == version => true,
            Some(_) => {
                rejected.remove(key);
                false
            }
            None => false,
        }
    }

    /// Remembers a refused head and says so, once per (game, version).
    fn note_refused(&self, key: &str, version: &str, reason: &str) {
        let fresh = self
            .rejected
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(key.to_string(), version.to_string())
            .as_deref()
            != Some(version);
        if fresh {
            tracing::warn!(
                key,
                version,
                reason,
                "companion.saves.engine.snapshot_rejected"
            );
            self.emit(Event::Error {
                key: Some(key.to_string()),
                code: Some(CODE_SNAPSHOT_REJECTED.into()),
                message: reason.to_string(),
            });
        }
    }

    /// The cycle proper. The caller holds the game's cycle lock.
    async fn reconcile_locked(
        &self,
        key: &str,
        force: ForceBytes,
        retried: bool,
    ) -> Result<Decision, Error> {
        let Some(g) = self.game(key).await else {
            return Err(Error::State(format!("unknown game {key}")));
        };
        let (status, scan) = self.rescan_locked(&g).await?;
        let mut st = self.load_state(key)?;
        if !st.enabled || matches!(status, Status::Unsupported { .. } | Status::TooLarge) {
            return Ok(Decision::UpToDate);
        }
        let Some(scan) = scan else {
            return Err(Error::State(format!("{key} has no scan")));
        };
        let local = hashes(&scan);
        let cloud = match self.cloud_view(key).await {
            Ok(c) => c,
            Err(e) => return self.fail(key, &mut st, e).await,
        };

        // Decide once on the cheap facts; only the branch that needs one of
        // the expensive facts (a process listing, a second scan) pays for it.
        let mut facts = Facts {
            base: &st.base,
            base_snapshot_version: st.base_snapshot_version.as_deref(),
            local: &local,
            cloud: cloud.as_ref(),
            game_running: false,
            local_stable: true,
        };
        match decide(&facts) {
            Decision::Download { .. } => facts.game_running = self.running(&g),
            Decision::Upload | Decision::FirstUpload | Decision::Conflict { .. } => {
                facts.local_stable = self.second_look(&g, &st, &scan).await?
            }
            _ => {}
        }
        let mut decision = decide(&facts);
        if matches!(decision, Decision::Conflict { .. }) && !facts.local_stable {
            // The local side of a conflict goes up before the conflict is
            // raised; a set still being written waits like any upload.
            decision = Decision::Waiting {
                reason: WaitReason::Unstable,
            };
        }
        // An open conflict is the user's to settle: the engine never
        // overwrites the disk on its own while one is pending.
        if st.conflict.is_some() {
            if let Decision::Download { version } = &decision {
                decision = Decision::Conflict {
                    cloud_version: version.clone(),
                };
            }
        }

        self.note_local_empty(
            key,
            decision
                == Decision::Waiting {
                    reason: WaitReason::LocalEmpty,
                },
        );

        let unstable = Decision::Waiting {
            reason: WaitReason::Unstable,
        };
        let status = match decision.clone() {
            Decision::UpToDate => {
                if let Some(c) = &cloud {
                    if c.snapshot_version.is_some() && c.files == local {
                        // Local already equals the cloud head: adopt it as base.
                        st.base = local.clone();
                        st.base_snapshot_version = c.snapshot_version.clone();
                    }
                }
                if st.conflict.is_some() {
                    Status::Conflict
                } else {
                    Status::UpToDate
                }
            }
            Decision::Upload | Decision::FirstUpload => {
                // R-C1: an ordinary upload pins the base it was diffed
                // against. A first upload (no cloud copy to diff against, the
                // copy gone included) pins whatever head the listing showed,
                // which is none when the copy is gone.
                let pin = if decision == Decision::Upload {
                    st.base_snapshot_version.clone()
                } else {
                    cloud.as_ref().and_then(|c| c.snapshot_version.clone())
                };
                if let Some(e) = self.upload_paused(key).await {
                    self.store.save(&st)?;
                    return Err(e);
                }
                if let Some(e) = self.upload_parked(key, &st, &local).await {
                    self.store.save(&st)?;
                    return Err(e);
                }
                self.publish(key, Status::Uploading, None).await;
                let res = self
                    .upload(
                        &g,
                        &scan,
                        &mut st,
                        &local,
                        cloud.as_ref(),
                        pin.as_deref(),
                        &force,
                    )
                    .await;
                match res {
                    Ok(true) if st.conflict.is_some() => Status::Conflict,
                    Ok(true) => Status::UpToDate,
                    Ok(false) => {
                        decision = unstable;
                        Status::Waiting
                    }
                    Err(e) if !retried && Self::retryable(&e) => {
                        return self.retry_after(key, e, force).await;
                    }
                    Err(e) => {
                        Self::park_if_refused(&mut st, &local, &e);
                        return self.fail(key, &mut st, e).await;
                    }
                }
            }
            Decision::Download { version } => {
                // A head already refused is not fetched or reported again
                // while it stays the head (R-C46).
                if self.refused_before(key, &version) {
                    let e = rejection(&format!("cloud copy {version} was refused earlier"));
                    return self.fail(key, &mut st, e).await;
                }
                self.publish(key, Status::Downloading, None).await;
                match self
                    .download_and_apply(&g, Some(&scan), &mut st, &version, ApplyMode::Plain)
                    .await
                {
                    Ok(Some(report)) => {
                        // The scan said local was the base; bytes that
                        // changed since (the game saving between the scan and
                        // the write) were moved aside, and the person hears
                        // where (R-C25).
                        if !report.backed_up_unexpected.is_empty() {
                            self.announce_kept(key, &report);
                        }
                        Status::UpToDate
                    }
                    Ok(None) => {
                        decision = Decision::Waiting {
                            reason: WaitReason::GameRunning,
                        };
                        Status::Waiting
                    }
                    Err(e) => {
                        if let Some(reason) = rejection_reason(&e) {
                            self.note_refused(key, &version, reason);
                        }
                        return self.fail(key, &mut st, e).await;
                    }
                }
            }
            Decision::Conflict { cloud_version } => {
                // When the cloud side was written, read before the local side
                // goes up and moves the head (R-C32).
                let cloud_at = cloud_head_at(&*self.cloud.lock().await, key, &cloud_version);
                let mut uploaded = true;
                if local != st.base {
                    // History is the safety net: the local side goes up as
                    // its own snapshot, on top of the cloud head it saw. With
                    // uploads paused the conflict is not raised yet: it is
                    // found again, and its local side sent, once they resume.
                    if let Some(e) = self.upload_paused(key).await {
                        self.store.save(&st)?;
                        return Err(e);
                    }
                    if let Some(e) = self.upload_parked(key, &st, &local).await {
                        self.store.save(&st)?;
                        return Err(e);
                    }
                    self.publish(key, Status::Uploading, None).await;
                    let res = self
                        .upload(
                            &g,
                            &scan,
                            &mut st,
                            &local,
                            cloud.as_ref(),
                            Some(cloud_version.as_str()),
                            &force,
                        )
                        .await;
                    match res {
                        Ok(ok) => uploaded = ok,
                        Err(e) if !retried && Self::retryable(&e) => {
                            return self.retry_after(key, e, force).await;
                        }
                        Err(e) => {
                            Self::park_if_refused(&mut st, &local, &e);
                            return self.fail(key, &mut st, e).await;
                        }
                    }
                }
                if uploaded {
                    let fresh = st.conflict.is_none();
                    let earlier = st.conflict.as_ref();
                    let cloud_at = cloud_at.or_else(|| {
                        earlier
                            .filter(|c| c.cloud_version == cloud_version)
                            .and_then(|c| c.cloud_at.clone())
                    });
                    st.conflict = Some(Conflict {
                        local_snapshot_version: st.base_snapshot_version.clone(),
                        since: earlier.map(|c| c.since).unwrap_or_else(chrono::Utc::now),
                        cloud_version,
                        cloud_at,
                    });
                    if fresh {
                        self.emit(Event::Conflict {
                            key: key.to_string(),
                            title: g.name.clone(),
                        });
                    }
                    Status::Conflict
                } else {
                    decision = unstable;
                    Status::Waiting
                }
            }
            Decision::Waiting { .. } => Status::Waiting,
        };
        self.publish(key, status, None).await;
        st.last_error = None;
        self.store.save(&st)?;
        Ok(decision)
    }

    /// Review Focus 5: a batch refused because a reference went stale or the
    /// snapshot moved is never resent as is.
    fn retryable(e: &Error) -> bool {
        matches!(
            api_error_code(e),
            Some("reference_stale") | Some("snapshot_moved")
        )
    }

    /// Re-reads the cloud and runs the cycle once more, still under the
    /// game's cycle lock. With `reference_stale` the stale file then travels
    /// as bytes; with `snapshot_moved` the fresh listing lets the reconciler
    /// see the cloud ahead and answer `Download` or `Conflict`.
    async fn retry_after(&self, key: &str, e: Error, force: ForceBytes) -> Result<Decision, Error> {
        tracing::info!(key, code = ?api_error_code(&e), "companion.saves.engine.retry");
        let force = if api_error_code(&e) == Some("reference_stale") {
            match (force, ForceBytes::after_stale(&e)) {
                (ForceBytes::Paths(mut a), ForceBytes::Paths(b)) => {
                    a.extend(b);
                    ForceBytes::Paths(a)
                }
                (ForceBytes::Diff, f) => f,
                _ => ForceBytes::All,
            }
        } else {
            force
        };
        if let Err(le) = self.refresh_cloud().await {
            self.listing_failed(Some(key), &le).await;
            return Err(le);
        }
        Box::pin(self.reconcile_locked(key, force, true)).await
    }

    /// Two scans `stable_gap` apart must agree (spec NFR-3); a file mid-write
    /// makes the set unstable and the upload waits for a later cycle. No
    /// shared lock is held across the sleep or the hashing; the game is
    /// looked up again afterwards in case a rescan dropped it meanwhile.
    async fn second_look(&self, g: &Game, st: &GameState, first: &Scan) -> Result<bool, Error> {
        tokio::time::sleep(self.cfg.stable_gap).await;
        #[cfg(test)]
        fire(&self.hooks.between_scans);
        if self.game(&g.key).await.is_none() {
            return Err(Error::State(format!("{} is no longer detected", g.key)));
        }
        let opts = scan_options(g, st, self.cfg.set_max_bytes);
        let (again, _) =
            scan_blocking(g.entry.clone(), g.roots.clone(), opts, st.cache.clone()).await?;
        let shape = |s: &Scan| -> BTreeMap<String, (String, u64)> {
            s.files
                .iter()
                .map(|f| (f.stored.clone(), (f.hash.clone(), f.size)))
                .collect()
        };
        Ok(!again.too_large && shape(&again) == shape(first))
    }

    /// Sends one snapshot: files the cloud head already holds at the same
    /// hash travel as references, the rest as bytes. On success the base
    /// becomes what was sent and its version the one the server returned.
    /// `Ok(false)` when a file changed between the scan and its read: nothing
    /// was sent, and the next cycle tries again.
    #[allow(clippy::too_many_arguments)]
    async fn upload(
        &self,
        g: &Game,
        scan: &Scan,
        st: &mut GameState,
        local: &BTreeMap<String, String>,
        cloud: Option<&CloudView>,
        pin: Option<&str>,
        force: &ForceBytes,
    ) -> Result<bool, Error> {
        let detected = Detected {
            store: g.installed.store.as_str().to_string(),
            os: os_label(g.roots.os).to_string(),
            device_label: self.cfg.device_label.clone(),
        };
        let doc = build_snapshot(
            &g.key,
            &g.name,
            &self.cfg.manifest.rev,
            detected,
            scan,
            chrono::Utc::now(),
        );
        let empty = BTreeMap::new();
        let cloud_files = cloud.map(|c| &c.files).unwrap_or(&empty);
        let by_stored: BTreeMap<&str, &Path> = scan
            .files
            .iter()
            .map(|f| (f.stored.as_str(), f.local.as_path()))
            .collect();
        let to_send: Vec<usize> = doc
            .files
            .iter()
            .enumerate()
            .filter(|(_, f)| force.covers(&f.path) || cloud_files.get(&f.path) != Some(&f.hash))
            .map(|(i, _)| i)
            .collect();
        let total = to_send.len();
        self.emit(Event::Progress {
            key: g.key.clone(),
            done: 0,
            total,
        });
        #[cfg(test)]
        fire(&self.hooks.before_upload_read);
        let mut parts = Vec::with_capacity(total);
        for (n, i) in to_send.into_iter().enumerate() {
            let f = &doc.files[i];
            let path = by_stored
                .get(f.path.as_str())
                .ok_or_else(|| Error::State(format!("{} vanished from the scan", f.path)))?
                .to_path_buf();
            let (size, hash) = (f.size, f.hash.clone());
            let read = tokio::task::spawn_blocking(move || -> std::io::Result<Option<Vec<u8>>> {
                let bytes = std::fs::read(&path)?;
                let same =
                    bytes.len() as u64 == size && hex::encode(Sha256::digest(&bytes)) == hash;
                Ok(same.then_some(bytes))
            })
            .await
            .map_err(|e| Error::State(format!("read task failed: {e}")))?;
            let bytes = match read {
                Ok(Some(b)) => b,
                Err(e) => {
                    // Not a file in motion but one we cannot read at all
                    // (permission denied, or gone): the user must hear of it.
                    return Err(Error::State(format!("{UNREADABLE_PREFIX}{}: {e}", f.path)));
                }
                // Changed between the scan and the read: never send bytes
                // that disagree with the document; the next cycle retries.
                Ok(None) => {
                    tracing::info!(key = %g.key, path = %f.path, code = CODE_CHANGED_WHILE_UPLOADING, "companion.saves.engine.unstable");
                    return Ok(false);
                }
            };
            parts.push(BatchPart { index: i, bytes });
            self.emit(Event::Progress {
                key: g.key.clone(),
                done: n + 1,
                total,
            });
        }
        let out = self
            .api
            .upload_batch(&serde_json::to_vec(&doc)?, parts, pin)
            .await?;
        st.base = local.clone();
        st.base_snapshot_version = Some(out.snapshot.version_id.clone());
        st.parked_set = None;
        // Keep the cached listing in step without another GET: the row now
        // points at the snapshot just written.
        {
            let mut cloud_rows = self.cloud.lock().await;
            let row = cloud_rows
                .entry(g.key.clone())
                .or_insert_with(|| CloudSnapshotRow {
                    save_id: out.snapshot.save_id.clone(),
                    core: g.key.clone(),
                    slug: Some(g.name.clone()),
                    version_count: 0,
                    current: None,
                });
            row.save_id = out.snapshot.save_id.clone();
            row.version_count += 1;
            row.current = Some(CloudVersion {
                version_id: out.snapshot.version_id.clone(),
                content_hash: String::new(),
                size_bytes: doc.total_bytes as i64,
                server_created_at: chrono::Utc::now().to_rfc3339(),
                device_token_id: None,
            });
        }
        let mut docs = self.docs.lock().await;
        if docs.len() >= DOC_CACHE_MAX {
            docs.clear();
        }
        docs.insert(
            (out.snapshot.save_id, out.snapshot.version_id),
            local.clone(),
        );
        Ok(true)
    }

    /// Fetches, verifies and applies one snapshot. `Ok(None)` when the game
    /// was found running before anything was written: nothing touched disk.
    /// The snapshot's paths must lie under the game's own templates (R-C26),
    /// and a target whose bytes are not the base's is moved aside rather than
    /// overwritten (R-C25). On success the base becomes the applied snapshot
    /// and the apply's report comes back; on failure the base is left alone
    /// (the restorer already put the disk back).
    async fn download_and_apply(
        &self,
        g: &Game,
        scan: Option<&Scan>,
        st: &mut GameState,
        version: &str,
        mode: ApplyMode,
    ) -> Result<Option<ApplyReport>, Error> {
        let row = self
            .cloud
            .lock()
            .await
            .get(&g.key)
            .cloned()
            .ok_or_else(|| Error::State(format!("{} has no cloud snapshot", g.key)))?;
        let bytes = self.api.download_version(&row.save_id, version).await?;
        let doc: SnapshotDoc = serde_json::from_slice(&bytes)?;
        if doc.key != g.key {
            return Err(rejection(&format!(
                "snapshot {version} belongs to {}, not {}",
                doc.key, g.key
            )));
        }
        let templates = applicable_templates(&g.entry, g.roots.os);
        // Refused as a whole before a single file is fetched (R-C26), and
        // marked as a refusal so the pulse can remember it (R-C46).
        if let Err(e) = check_snapshot_paths(&doc, &templates) {
            return Err(match e {
                Error::State(reason) => rejection(&reason),
                other => rejection(&other.to_string()),
            });
        }
        let total = doc.files.len();
        self.emit(Event::Progress {
            key: g.key.clone(),
            done: 0,
            total,
        });
        let fetched = fetch_snapshot_files(&*self.api, &doc, &templates).await?;
        if self.running(g) {
            return Ok(None);
        }
        let current: BTreeMap<String, PathBuf> = scan
            .map(|s| {
                s.files
                    .iter()
                    .map(|f| (f.stored.clone(), f.local.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let base: BTreeMap<String, String> = doc
            .files
            .iter()
            .map(|f| (f.path.clone(), f.hash.clone()))
            .collect();
        let roots = g.roots.clone();
        let expected = st.base.clone();
        let report = tokio::task::spawn_blocking(move || {
            apply(
                &doc,
                &fetched,
                &current,
                &expected,
                &templates,
                &roots,
                mode,
                chrono::Utc::now(),
            )
        })
        .await
        .map_err(|e| Error::State(format!("apply task failed: {e}")))??;
        if !report.left_in_place.is_empty() {
            let list: Vec<String> = report
                .left_in_place
                .iter()
                .map(|p| p.display().to_string())
                .collect();
            tracing::warn!(key = %g.key, files = ?list, "companion.saves.engine.left_in_place");
            self.emit(Event::Error {
                key: Some(g.key.clone()),
                code: Some(CODE_LEFT_IN_PLACE.into()),
                message: format!(
                    "restored, but could not move aside {} file(s) the snapshot no longer has: {}",
                    list.len(),
                    list.join(", ")
                ),
            });
        }
        self.emit(Event::Progress {
            key: g.key.clone(),
            done: total,
            total,
        });
        st.base = base;
        st.base_snapshot_version = Some(version.to_string());
        st.conflict = None;
        // A restored file carries the snapshot's mtime, so a cached
        // (size, mtime) could now vouch for the wrong hash: rehash next scan.
        st.cache = Default::default();
        Ok(Some(report))
    }

    /// Tells the person that bytes this device had not synced were moved
    /// aside, and where (R-C25): the conflict folder for replaced files,
    /// else the trash for files the snapshot did not have. The event's
    /// message is that bare path and nothing else (ruling R-C45): the window
    /// puts it into its own translated sentence.
    fn announce_kept(&self, key: &str, report: &ApplyReport) {
        let place = match (&report.backed_up_to, report.moved_to_trash.first()) {
            (Some(folder), _) => folder.display().to_string(),
            (None, Some(file)) => file
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            (None, None) => return,
        };
        tracing::warn!(key, folder = %place, "companion.saves.engine.local_changes_kept");
        self.emit(Event::Error {
            key: Some(key.to_string()),
            code: Some(CODE_LOCAL_CHANGES_KEPT.into()),
            message: place,
        });
    }

    /// Makes the cloud head the base, so the next cycle sees the disk as a
    /// local change against it and records the disk as the newest snapshot.
    async fn base_from_head(&self, key: &str, st: &mut GameState) -> Result<(), Error> {
        if let Some(c) = self.cloud_view(key).await? {
            if c.snapshot_version.is_some() {
                st.base = c.files;
                st.base_snapshot_version = c.snapshot_version;
            }
        }
        Ok(())
    }

    /// Turning a game on or off also clears an engine-wide pause. Turning a
    /// game back on whose save set is empty ends the wait (R-C28): the base
    /// is forgotten, its file list and its version alike (R-C40, R-C43), so
    /// the next cycle is first contact, which brings the cloud copy back to
    /// disk (the outcome a reinstall wants). The empty set itself is never
    /// pushed to other devices.
    pub async fn set_enabled(&self, key: &str, on: bool) -> Result<(), Error> {
        self.clear_pause();
        {
            let lock = self.cycle_lock(key);
            let _cycle = lock.lock().await;
            let mut st = self.load_state(key)?;
            let reenabled = on && !st.enabled;
            st.enabled = on;
            self.store.save(&st)?;
            if let Some(g) = self.game(key).await {
                // A failed scan is already published as the game's status.
                if let Ok((_, Some(scan))) = self.rescan_locked(&g).await {
                    if reenabled && scan.files.is_empty() {
                        let mut st = self.load_state(key)?;
                        if !st.base.is_empty() {
                            st.base.clear();
                            st.base_snapshot_version = None;
                            self.store.save(&st)?;
                            let _ = self.rescan_locked(&g).await;
                        }
                    }
                }
            }
            self.note_local_empty(key, false);
        }
        self.emit_games().await;
        Ok(())
    }

    /// A settings change also clears an engine-wide pause.
    pub async fn set_include_config(&self, key: &str, on: bool) -> Result<(), Error> {
        self.update_setting(key, |st| st.include_config = on).await
    }

    async fn update_setting(&self, key: &str, f: impl FnOnce(&mut GameState)) -> Result<(), Error> {
        self.clear_pause();
        {
            let lock = self.cycle_lock(key);
            let _cycle = lock.lock().await;
            let mut st = self.load_state(key)?;
            f(&mut st);
            self.store.save(&st)?;
            if let Some(g) = self.game(key).await {
                // A failed scan is already published as the game's status.
                let _ = self.rescan_locked(&g).await;
            }
        }
        self.emit_games().await;
        Ok(())
    }

    /// The cycle a user action ends with. While paused it is skipped: the
    /// action itself succeeded and the pause already told the user why
    /// nothing is being sent.
    async fn cycle_after_user_action(&self, key: &str) -> Result<(), Error> {
        match self.reconcile_game(key).await {
            Ok(_) => Ok(()),
            Err(e) if is_pause_error(&e) => {
                self.emit_games().await;
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// keep_cloud: the local files are backed up and the cloud side of the
    /// conflict is applied, then recorded again as the newest snapshot.
    /// keep_local: the disk stays as it is and becomes the newest snapshot
    /// on top of whatever the cloud head is now; nothing is downloaded.
    /// Either way the cloud head becomes the base, so the following cycle
    /// sees the disk as the local change and uploads it pinned to that head.
    pub async fn resolve_conflict(&self, key: &str, keep_cloud: bool) -> Result<(), Error> {
        {
            let lock = self.cycle_lock(key);
            let _cycle = lock.lock().await;
            let Some(g) = self.game(key).await else {
                return Err(Error::State(format!("unknown game {key}")));
            };
            let Some(c) = self.load_state(key)?.conflict else {
                return Ok(());
            };
            self.refresh_cloud().await?;
            let mut st = if keep_cloud {
                if self.running(&g) {
                    return Err(Error::State("close the game before resolving".into()));
                }
                let (_, scan) = self.rescan_locked(&g).await?;
                let mut st = self.load_state(key)?;
                if self
                    .download_and_apply(
                        &g,
                        scan.as_deref(),
                        &mut st,
                        &c.cloud_version,
                        ApplyMode::ConflictKeepCloud,
                    )
                    .await?
                    .is_none()
                {
                    return Err(Error::State("close the game before resolving".into()));
                }
                st
            } else {
                self.load_state(key)?
            };
            self.base_from_head(key, &mut st).await?;
            st.conflict = None;
            st.last_error = None;
            self.store.save(&st)?;
        }
        self.cycle_after_user_action(key).await
    }

    /// Apply an older snapshot, then record it again as the newest (S10).
    pub async fn restore(&self, key: &str, version_id: &str) -> Result<(), Error> {
        {
            let lock = self.cycle_lock(key);
            let _cycle = lock.lock().await;
            let Some(g) = self.game(key).await else {
                return Err(Error::State(format!("unknown game {key}")));
            };
            if self.running(&g) {
                return Err(Error::State("close the game before restoring".into()));
            }
            self.refresh_cloud().await?;
            let (_, scan) = self.rescan_locked(&g).await?;
            let mut st = self.load_state(key)?;
            // Offline play, a pause or the debounce can leave saves the cloud
            // never saw; the apply moves them aside instead of overwriting
            // them (R-C25), and the person is told where they went.
            let unsynced = scan.as_deref().is_some_and(|s| hashes(s) != st.base);
            let Some(report) = self
                .download_and_apply(&g, scan.as_deref(), &mut st, version_id, ApplyMode::Plain)
                .await?
            else {
                return Err(Error::State("close the game before restoring".into()));
            };
            if unsynced || !report.backed_up_unexpected.is_empty() {
                self.announce_kept(key, &report);
            }
            self.base_from_head(key, &mut st).await?;
            st.last_error = None;
            self.store.save(&st)?;
        }
        self.cycle_after_user_action(key).await
    }

    /// "No match" resolved by hand: remember the pick for store:id and rescan.
    pub async fn pick_manifest(
        &self,
        store: &str,
        store_id: &str,
        manifest_name: &str,
    ) -> Result<(), Error> {
        if !self.cfg.manifest.entries.contains_key(manifest_name) {
            return Err(Error::State(format!(
                "{manifest_name} is not in the manifest"
            )));
        }
        {
            let key = format!("{store}:{store_id}");
            let lock = self.cycle_lock(&key);
            let _cycle = lock.lock().await;
            let mut st = self.load_state(&key)?;
            st.manual_pick = Some(manifest_name.to_string());
            self.store.save(&st)?;
        }
        self.rescan().await?;
        Ok(())
    }

    /// The matched game whose watched folders hold `path`.
    async fn key_for_path(&self, path: &Path) -> Option<String> {
        let known = self.known.lock().await;
        known
            .values()
            .find(|k| {
                k.last_scan
                    .as_ref()
                    .map(|s| {
                        s.roots_watched
                            .iter()
                            .any(|(root, recursive)| watch_covers(root, *recursive, path))
                    })
                    .unwrap_or(false)
            })
            .map(|k| k.game.key.clone())
    }

    /// Collects the watched folders from the latest scans, each recursive only
    /// when a directory template named it (R-C33).
    async fn collect_watched_roots(&self) -> BTreeMap<PathBuf, bool> {
        let mut want: BTreeMap<PathBuf, bool> = BTreeMap::new();
        for s in self
            .known
            .lock()
            .await
            .values()
            .filter_map(|k| k.last_scan.as_ref())
        {
            for (root, recursive) in &s.roots_watched {
                *want.entry(root.clone()).or_insert(false) |= *recursive;
            }
        }
        want
    }

    async fn pulse(&self) {
        // A pause re-checks itself once per pulse (R-C34).
        self.retry_pause().await;
        if let Err(e) = self.rescan().await {
            self.emit_error(None, &e);
        }
        // reconcile_all reports its own errors as events.
        let _ = self.reconcile_all().await;
    }

    /// Polls watched save folders for `(size, mtime)` changes without kernel
    /// watcher crates (`notify`), preserving per-game trailing debounce, a
    /// recheck of games left waiting, and a periodic pulse timer. Every piece
    /// of work races `shutdown`, the first pulse included.
    pub async fn run(self: Arc<Self>, mut shutdown: tokio::sync::watch::Receiver<bool>) {
        use tokio::time::Instant;
        type WatchedSnapshot = BTreeMap<PathBuf, (u64, Option<std::time::SystemTime>)>;

        fn snapshot_watched_files(watched: &BTreeMap<PathBuf, bool>) -> WatchedSnapshot {
            let mut snap = BTreeMap::new();
            for (root, &recursive) in watched {
                if !root.exists() {
                    continue;
                }
                let max_depth = if recursive { usize::MAX } else { 1 };
                let walker = walkdir::WalkDir::new(root)
                    .follow_links(false)
                    .max_depth(max_depth)
                    .into_iter()
                    .filter_entry(|e| {
                        e.depth() == 0
                            || !e.file_name().to_string_lossy().starts_with(".alvanista-")
                    });
                for entry in walker.flatten() {
                    if !entry.file_type().is_file() {
                        continue;
                    }
                    let p = entry.path();
                    if !watch_covers(root, recursive, p) {
                        continue;
                    }
                    if let Ok(md) = entry.metadata() {
                        snap.insert(p.to_path_buf(), (md.len(), md.modified().ok()));
                    }
                }
            }
            snap
        }

        async fn merge_watched_roots(
            watched: &mut BTreeMap<PathBuf, bool>,
            prev_snap: &mut WatchedSnapshot,
            next_watched: BTreeMap<PathBuf, bool>,
        ) {
            prev_snap.retain(|p, _| {
                next_watched
                    .iter()
                    .any(|(root, &recursive)| watch_covers(root, recursive, p))
            });
            let added: BTreeMap<PathBuf, bool> = next_watched
                .iter()
                .filter(|(root, &recursive)| match watched.get(*root) {
                    None => true,
                    Some(&old_rec) => recursive && !old_rec,
                })
                .map(|(root, &recursive)| (root.clone(), recursive))
                .collect();
            *watched = next_watched;
            if !added.is_empty() {
                let added_snap =
                    tokio::task::spawn_blocking(move || snapshot_watched_files(&added))
                        .await
                        .unwrap_or_default();
                for (p, sig) in added_snap {
                    prev_snap.entry(p).or_insert(sig);
                }
            }
        }

        // Game key to the moment it is next looked at.
        let mut due: HashMap<String, Instant> = HashMap::new();
        let recheck_every = self.waiting_recheck.max(self.cfg.debounce);
        let queue_rechecks = |due: &mut HashMap<String, Instant>| {
            let at = Instant::now() + recheck_every;
            for key in self.take_rechecks() {
                due.entry(key)
                    .and_modify(|t| *t = (*t).min(at))
                    .or_insert(at);
            }
        };

        let first_scan = async {
            self.retry_pause().await;
            if let Err(e) = self.rescan().await {
                self.emit_error(None, &e);
            }
        };
        tokio::select! {
            _ = first_scan => {}
            _ = stopped(&mut shutdown) => return,
        }
        let mut watched = self.collect_watched_roots().await;
        let mut prev_snap = {
            let w = watched.clone();
            tokio::task::spawn_blocking(move || snapshot_watched_files(&w))
                .await
                .unwrap_or_default()
        };
        tokio::select! {
            _ = self.reconcile_all() => {}
            _ = stopped(&mut shutdown) => return,
        }
        let next_watched = self.collect_watched_roots().await;
        merge_watched_roots(&mut watched, &mut prev_snap, next_watched).await;
        queue_rechecks(&mut due);

        let poll_every = (self.cfg.debounce / 4).max(Duration::from_millis(25));
        let mut fs_poll = tokio::time::interval_at(Instant::now() + poll_every, poll_every);
        fs_poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        let mut pulse =
            tokio::time::interval_at(Instant::now() + self.cfg.pulse_every, self.cfg.pulse_every);
        pulse.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            let next = due.values().min().copied();
            let due_now = async move {
                match next {
                    Some(t) => tokio::time::sleep_until(t).await,
                    None => std::future::pending::<()>().await,
                }
            };
            tokio::select! {
                _ = stopped(&mut shutdown) => return,
                _ = fs_poll.tick() => {
                    let w = watched.clone();
                    let next_snap = tokio::task::spawn_blocking(move || snapshot_watched_files(&w))
                        .await
                        .unwrap_or_default();
                    let mut changed = Vec::new();
                    for (p, sig) in &next_snap {
                        if prev_snap.get(p) != Some(sig) {
                            changed.push(p.clone());
                        }
                    }
                    for p in prev_snap.keys() {
                        if !next_snap.contains_key(p) {
                            changed.push(p.clone());
                        }
                    }
                    prev_snap = next_snap;
                    for path in changed {
                        if let Some(key) = self.key_for_path(&path).await {
                            // Trailing debounce: every detected change pushes the deadline back.
                            due.insert(key, Instant::now() + self.cfg.debounce);
                        }
                    }
                }
                _ = due_now => {
                    let now = Instant::now();
                    let ready: Vec<String> = due.iter().filter(|(_, t)| **t <= now).map(|(k, _)| k.clone()).collect();
                    for key in &ready {
                        due.remove(key);
                    }
                    let work = async {
                        for key in ready {
                            // reconcile_game reports its own failures.
                            let _ = self.reconcile_game(&key).await;
                        }
                    };
                    tokio::select! {
                        _ = work => {}
                        _ = stopped(&mut shutdown) => return,
                    }
                    let next_watched = self.collect_watched_roots().await;
                    merge_watched_roots(&mut watched, &mut prev_snap, next_watched).await;
                    queue_rechecks(&mut due);
                }
                _ = pulse.tick() => {
                    tokio::select! {
                        _ = self.pulse() => {}
                        _ = stopped(&mut shutdown) => return,
                    }
                    let next_watched = self.collect_watched_roots().await;
                    merge_watched_roots(&mut watched, &mut prev_snap, next_watched).await;
                    queue_rechecks(&mut due);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::*;
    use crate::placeholders::Os;
    use crate::scan::{Detected, SnapshotDoc, SnapshotFile};
    use sha2::Digest;
    use std::collections::BTreeMap;
    use std::ffi::OsString;
    use std::sync::Mutex as StdMutex;
    use tempfile::TempDir;

    /// The in-memory cloud behind `FakeApi`.
    #[derive(Default)]
    struct FakeCloud {
        rows: Vec<CloudSnapshotRow>,
        blobs: BTreeMap<(String, String), Vec<u8>>,
        /// Every accepted batch: the document and the indices sent as parts.
        batches: Vec<(SnapshotDoc, Vec<usize>)>,
        /// The `base_version_id` of every upload attempt, accepted or not.
        bases: Vec<Option<String>>,
        /// Answer the next upload with 409 `reference_stale`, naming the
        /// first file the batch sent as a reference.
        stale_once: bool,
        /// Another device's snapshot, committed just before the next upload
        /// is looked at (so that upload's `base_version_id` is now behind).
        intrude: Option<(SnapshotDoc, Vec<BatchPart>)>,
        /// Fail the next listing with this HTTP status (502, 401, ...).
        fail_list_once: Option<u16>,
        /// Answer the next upload with 402 `tier_insufficient`.
        pay_once: bool,
        /// Answer the next upload with 402 `tier_insufficient` naming the
        /// storage quota (`required_quota: emu_saves_quota_mb`): the plan
        /// includes saves, the storage is full.
        full_once: bool,
        /// Answer the next upload with this status and code (400, 413, 422).
        reject_once: Option<(u16, String)>,
        /// What `quota()` answers: an error status and code, or the usage.
        quota_err: Option<(u16, String)>,
        quota_usage: Option<(i64, i64)>,
        /// The device is paused on the site: writes (an upload, the write
        /// probe) answer 423 `device_paused`, reads stay open.
        device_paused: bool,
        /// The write probe fails before reaching a server.
        probe_network: bool,
        /// Every `download_version` call, in order.
        downloads: Vec<(String, String)>,
        /// Optional hook fired once while `upload_batch` is executing, to
        /// simulate a game writing to disk mid-cycle.
        during_upload_once: Option<Box<dyn FnOnce() + Send>>,
        next_version: u32,
    }

    fn sha(b: &[u8]) -> String {
        hex::encode(sha2::Sha256::digest(b))
    }

    /// Stores one snapshot the way the server does: every part becomes a
    /// file version, every reference reuses the bytes of the latest version
    /// of that path, and the snapshot row moves to the new version.
    fn commit(c: &mut FakeCloud, mut doc: SnapshotDoc, parts: &[BatchPart]) -> BatchOutcome {
        c.next_version += 1;
        let ver = format!("v{}", c.next_version);
        let mut files = Vec::new();
        for (i, f) in doc.files.iter_mut().enumerate() {
            let save_id = format!("f-{}", f.path);
            let version_id = format!("{ver}-{i}");
            let bytes = match parts.iter().find(|p| p.index == i) {
                Some(p) => p.bytes.clone(),
                None => c
                    .blobs
                    .iter()
                    .rev()
                    .find(|((s, _), _)| *s == save_id)
                    .map(|(_, b)| b.clone())
                    .expect("reference to a known file"),
            };
            c.blobs.insert((save_id.clone(), version_id.clone()), bytes);
            f.save_id = Some(save_id.clone());
            f.version_id = Some(version_id.clone());
            files.push(FileOutcome {
                path: f.path.clone(),
                save_id,
                version_id,
                deduplicated: !parts.iter().any(|p| p.index == i),
            });
        }
        c.blobs.insert(
            ("snap".into(), ver.clone()),
            serde_json::to_vec(&doc).unwrap(),
        );
        c.rows.retain(|r| r.core != doc.key);
        c.rows.push(CloudSnapshotRow {
            save_id: "snap".into(),
            core: doc.key.clone(),
            slug: Some(doc.title.clone()),
            version_count: c.next_version as i64,
            current: Some(CloudVersion {
                version_id: ver.clone(),
                content_hash: "x".into(),
                size_bytes: 1,
                server_created_at: "2026-09-28T00:00:00Z".into(),
                device_token_id: Some("dev".into()),
            }),
        });
        c.batches
            .push((doc, parts.iter().map(|p| p.index).collect()));
        BatchOutcome {
            snapshot: Outcome {
                save_id: "snap".into(),
                version_id: ver,
                deduplicated: false,
            },
            files,
        }
    }

    /// What Alvanista's `SaveAuth` answers a write from a paused device.
    fn device_paused_error() -> Error {
        Error::Api {
            status: 423,
            code: "device_paused".into(),
            body: serde_json::json!({ "error": { "code": "device_paused" } }).to_string(),
        }
    }

    struct FakeApi(StdMutex<FakeCloud>);

    #[async_trait::async_trait]
    impl SaveApi for FakeApi {
        async fn list_pc_snapshots(&self) -> Result<Vec<CloudSnapshotRow>, Error> {
            let mut c = self.0.lock().unwrap();
            if let Some(status) = c.fail_list_once.take() {
                let code = if status == 401 {
                    "unauthorized"
                } else {
                    "Bad Gateway"
                };
                return Err(Error::Api {
                    status,
                    code: code.into(),
                    body: String::new(),
                });
            }
            Ok(c.rows.clone())
        }
        async fn download_version(&self, s: &str, v: &str) -> Result<Vec<u8>, Error> {
            let mut c = self.0.lock().unwrap();
            c.downloads.push((s.to_string(), v.to_string()));
            c.blobs
                .get(&(s.to_string(), v.to_string()))
                .cloned()
                .ok_or_else(|| Error::Api {
                    status: 404,
                    code: "save_not_found".into(),
                    body: String::new(),
                })
        }
        async fn upload_batch(
            &self,
            snapshot_json: &[u8],
            parts: Vec<BatchPart>,
            base_version_id: Option<&str>,
        ) -> Result<BatchOutcome, Error> {
            let hook = self.0.lock().unwrap().during_upload_once.take();
            if let Some(f) = hook {
                f();
            }
            let mut c = self.0.lock().unwrap();
            c.bases.push(base_version_id.map(str::to_string));
            let doc: SnapshotDoc = serde_json::from_slice(snapshot_json).unwrap();
            if c.device_paused {
                return Err(device_paused_error());
            }
            if c.pay_once {
                c.pay_once = false;
                return Err(Error::Api {
                    status: 402,
                    code: "tier_insufficient".into(),
                    body: serde_json::json!({ "error": { "code": "tier_insufficient" } })
                        .to_string(),
                });
            }
            if c.full_once {
                c.full_once = false;
                return Err(Error::Api {
                    status: 402,
                    code: "tier_insufficient".into(),
                    body: serde_json::json!({ "error": { "code": "tier_insufficient", "required_quota": "emu_saves_quota_mb", "required_value": 2048, "current_tier": "collector" } })
                        .to_string(),
                });
            }
            if let Some((status, code)) = c.reject_once.take() {
                return Err(Error::Api {
                    status,
                    body: serde_json::json!({ "error": { "code": code } }).to_string(),
                    code,
                });
            }
            if let Some((other, other_parts)) = c.intrude.take() {
                commit(&mut c, other, &other_parts);
            }
            if c.stale_once {
                c.stale_once = false;
                let path = doc
                    .files
                    .iter()
                    .enumerate()
                    .find(|(i, _)| !parts.iter().any(|p| p.index == *i))
                    .map(|(_, f)| f.path.clone())
                    .unwrap_or_default();
                return Err(Error::Api {
                    status: 409,
                    code: "reference_stale".into(),
                    body:
                        serde_json::json!({ "error": { "code": "reference_stale", "path": path } })
                            .to_string(),
                });
            }
            if let Some(bv) = base_version_id {
                let head = c
                    .rows
                    .iter()
                    .find(|r| r.core == doc.key)
                    .and_then(|r| r.current.as_ref())
                    .map(|v| v.version_id.clone());
                if let Some(head) = head {
                    if head != bv {
                        return Err(Error::Api {
                            status: 409,
                            code: "snapshot_moved".into(),
                            body: serde_json::json!({ "error": { "code": "snapshot_moved", "current_version_id": head } })
                                .to_string(),
                        });
                    }
                }
            }
            Ok(commit(&mut c, doc, &parts))
        }
        async fn quota(&self) -> Result<Quota, Error> {
            let c = self.0.lock().unwrap();
            if let Some((status, code)) = c.quota_err.clone() {
                return Err(Error::Api {
                    status,
                    body: serde_json::json!({ "error": { "code": code } }).to_string(),
                    code,
                });
            }
            let (used_bytes, limit_bytes) = c.quota_usage.unwrap_or((1, 10));
            Ok(Quota {
                used_bytes,
                limit_bytes,
            })
        }
        async fn probe_write(&self) -> Result<(), Error> {
            let c = self.0.lock().unwrap();
            if c.probe_network {
                return Err(Error::Network("connection refused".into()));
            }
            if c.device_paused {
                return Err(device_paused_error());
            }
            Ok(())
        }
    }

    struct FakeProbe(StdMutex<bool>);
    impl ProcessProbe for FakeProbe {
        fn any_running_under(&self, _: &Path, _: &[PathBuf]) -> bool {
            *self.0.lock().unwrap()
        }
    }

    /// A machine with one Steam game whose saves live under <winDocuments>.
    struct Rig {
        _dir: TempDir,
        api: Arc<FakeApi>,
        probe: Arc<FakeProbe>,
        engine: Arc<Engine>,
        save_dir: PathBuf,
        rx: broadcast::Receiver<Event>,
    }

    fn rig() -> Rig {
        rig_opts(
            Duration::from_millis(10),
            Duration::from_millis(50),
            WAITING_RECHECK,
        )
    }

    fn rig_opts(stable_gap: Duration, debounce: Duration, recheck: Duration) -> Rig {
        let dir = TempDir::new().unwrap();
        let root = dir.path().to_string_lossy().replace('\\', "/");
        let steam = dir.path().join("steam");
        std::fs::create_dir_all(steam.join("steamapps/common/Test Game")).unwrap();
        std::fs::write(
            steam.join("steamapps/libraryfolders.vdf"),
            format!("\"libraryfolders\"\n{{ \"0\" {{ \"path\" \"{root}/steam\" }} }}"),
        )
        .unwrap();
        std::fs::write(
            steam.join("steamapps/appmanifest_77.acf"),
            "\"AppState\" { \"appid\" \"77\" \"name\" \"Test Game\" \"installdir\" \"Test Game\" }",
        )
        .unwrap();
        let manifest = Manifest::parse_json(br#"{"rev":"r1","entries":{"Test Game":{"files":{"<winDocuments>/Test Game":{"tags":["save"],"when":[{"os":"windows"}]}},"installDir":{"Test Game":{}},"steam":{"id":77}}}}"#).unwrap();
        let save_dir = dir.path().join("Documents/Test Game");
        std::fs::create_dir_all(&save_dir).unwrap();
        let sources = Sources {
            steam_root: Some(steam),
            heroic_config_dirs: vec![],
            epic_manifests_dir: None,
            gog_registry: Box::new(Vec::new),
            home: dir.path().to_path_buf(),
        };
        let api = Arc::new(FakeApi(StdMutex::new(FakeCloud::default())));
        let probe = Arc::new(FakeProbe(StdMutex::new(false)));
        let (tx, rx) = broadcast::channel(256);
        let docs = dir.path().join("Documents");
        let cfg = EngineConfig {
            state_dir: dir.path().join("state"),
            manifest,
            sources,
            set_max_bytes: 1 << 20,
            device_label: "rig".into(),
            pulse_every: Duration::from_secs(600),
            debounce,
            stable_gap,
            // Point <winDocuments> at the temp folder, and pin the OS so the
            // Windows-only rule applies on a Linux runner too.
            roots_override: Some(Box::new(move |r: &mut Roots| {
                r.win_documents = docs.clone();
                r.os = Os::Windows;
            })),
        };
        let engine = Arc::new(
            Engine::new(cfg, api.clone(), probe.clone(), tx).with_waiting_recheck(recheck),
        );
        Rig {
            _dir: dir,
            api,
            probe,
            engine,
            save_dir,
            rx,
        }
    }

    const KEY: &str = "steam:77";

    #[tokio::test]
    async fn first_sync_uploads_the_set_and_records_the_base() {
        let r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        let games = r.engine.rescan().await.unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].key, KEY);
        assert_eq!(games[0].store_id, "77", "R-C8: the launcher's own id");
        assert_eq!(games[0].status, Status::NeverSynced);
        assert_eq!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::FirstUpload
        );
        {
            let c = r.api.0.lock().unwrap();
            assert_eq!(c.batches.len(), 1);
            assert_eq!(
                c.batches[0].0.files[0].path,
                "<winDocuments>/Test Game/slot1.sav"
            );
            assert_eq!(c.batches[0].1, vec![0], "the one file travelled as a part");
            assert_eq!(c.bases, vec![None], "a first upload pins nothing");
        }
        let st = r.engine.state(KEY).await.unwrap();
        assert_eq!(st.base_snapshot_version.as_deref(), Some("v1"));
        assert_eq!(st.base.len(), 1);
    }

    #[tokio::test]
    async fn second_cycle_sends_only_changes_and_references_the_rest() {
        let r = rig();
        std::fs::write(r.save_dir.join("a.sav"), b"a1").unwrap();
        std::fs::write(r.save_dir.join("b.sav"), b"b1").unwrap();
        r.engine.rescan().await.unwrap();
        r.engine.reconcile_game(KEY).await.unwrap();
        std::fs::write(r.save_dir.join("a.sav"), b"a2").unwrap();
        assert_eq!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::Upload
        );
        {
            let c = r.api.0.lock().unwrap();
            let (doc, parts) = &c.batches[1];
            let idx_a = doc
                .files
                .iter()
                .position(|f| f.path.ends_with("a.sav"))
                .unwrap();
            assert_eq!(parts, &vec![idx_a], "b travelled as a reference");
            assert_eq!(
                c.bases,
                vec![None, Some("v1".to_string())],
                "R-C1: the upload pins the base version"
            );
        }
        assert_eq!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::UpToDate,
            "a cycle with nothing new changes nothing"
        );
        assert_eq!(r.api.0.lock().unwrap().batches.len(), 2);
    }

    #[tokio::test]
    async fn cloud_ahead_downloads_when_the_game_is_closed_and_waits_while_it_runs() {
        let r = rig();
        // Device A already uploaded: seed the cloud directly.
        {
            let doc = SnapshotDoc {
                v: 1,
                key: KEY.into(),
                title: "Test Game".into(),
                manifest_rev: "r1".into(),
                detected: Detected {
                    store: "steam".into(),
                    os: "windows".into(),
                    device_label: "A".into(),
                },
                created_at: chrono::Utc::now(),
                files: vec![],
                total_bytes: 0,
                excluded: vec![],
            };
            let json = serde_json::to_vec(&doc).unwrap();
            r.api.upload_batch(&json, vec![], None).await.unwrap(); // v1 empty
            let mut doc2 = doc.clone();
            doc2.files.push(SnapshotFile {
                path: "<winDocuments>/Test Game/slot1.sav".into(),
                hash: sha(b"from-A"),
                size: 6,
                mtime: None,
                save_id: None,
                version_id: None,
            });
            doc2.total_bytes = 6;
            r.api
                .upload_batch(
                    &serde_json::to_vec(&doc2).unwrap(),
                    vec![BatchPart {
                        index: 0,
                        bytes: b"from-A".to_vec(),
                    }],
                    Some("v1"),
                )
                .await
                .unwrap(); // v2
        }
        r.engine.rescan().await.unwrap();
        *r.probe.0.lock().unwrap() = true;
        assert_eq!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::Waiting {
                reason: WaitReason::GameRunning
            }
        );
        assert!(
            !r.save_dir.join("slot1.sav").exists(),
            "nothing written while the game runs"
        );
        *r.probe.0.lock().unwrap() = false;
        assert!(matches!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::Download { .. }
        ));
        assert_eq!(
            std::fs::read(r.save_dir.join("slot1.sav")).unwrap(),
            b"from-A"
        );
        assert_eq!(
            r.engine
                .state(KEY)
                .await
                .unwrap()
                .base_snapshot_version
                .as_deref(),
            Some("v2")
        );
        assert_eq!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::UpToDate,
            "the applied snapshot is the new base"
        );
    }

    /// Seeds the cloud with another device's edit of `slot1.sav` on top of
    /// the snapshot at `base`.
    async fn other_device_writes(r: &Rig, base: &str, bytes: &[u8]) {
        let mut doc: SnapshotDoc =
            serde_json::from_slice(&r.api.download_version("snap", base).await.unwrap()).unwrap();
        doc.files[0].hash = sha(bytes);
        doc.files[0].size = bytes.len() as u64;
        doc.total_bytes = bytes.len() as u64;
        doc.files[0].save_id = None;
        doc.files[0].version_id = None;
        r.api
            .upload_batch(
                &serde_json::to_vec(&doc).unwrap(),
                vec![BatchPart {
                    index: 0,
                    bytes: bytes.to_vec(),
                }],
                Some(base),
            )
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn both_changed_uploads_marks_conflict_and_keep_cloud_backs_up() {
        let mut r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"mine").unwrap();
        r.engine.rescan().await.unwrap();
        r.engine.reconcile_game(KEY).await.unwrap(); // v1 = mine
        other_device_writes(&r, "v1", b"theirs").await; // v2
        std::fs::write(r.save_dir.join("slot1.sav"), b"mine-v2").unwrap();
        while r.rx.try_recv().is_ok() {}
        let d = r.engine.reconcile_game(KEY).await.unwrap();
        assert_eq!(
            d,
            Decision::Conflict {
                cloud_version: "v2".into()
            }
        );
        {
            let c = r.api.0.lock().unwrap();
            assert_eq!(
                c.batches.len(),
                3,
                "the local side went up as its own snapshot (history is the net)"
            );
            assert_eq!(
                c.bases.last().unwrap().as_deref(),
                Some("v2"),
                "the conflict upload pins the cloud version it saw, so the server accepts it"
            );
        }
        let mut saw_conflict_event = false;
        while let Ok(ev) = r.rx.try_recv() {
            saw_conflict_event |= matches!(ev, Event::Conflict { ref key, .. } if key == KEY);
        }
        assert!(saw_conflict_event);
        assert!(r.engine.state(KEY).await.unwrap().conflict.is_some());
        assert_eq!(
            std::fs::read(r.save_dir.join("slot1.sav")).unwrap(),
            b"mine-v2",
            "disk untouched"
        );
        // A later cycle does not quietly settle the conflict for the user.
        r.engine.reconcile_game(KEY).await.unwrap();
        assert!(r.engine.state(KEY).await.unwrap().conflict.is_some());
        let games = r.engine.rescan().await.unwrap();
        assert_eq!(games[0].status, Status::Conflict);

        r.engine.resolve_conflict(KEY, true).await.unwrap();
        assert_eq!(
            std::fs::read(r.save_dir.join("slot1.sav")).unwrap(),
            b"theirs"
        );
        let backups = find_named(r.save_dir.parent().unwrap(), ".alvanista-conflict-");
        assert_eq!(backups.len(), 1, "one conflict backup folder: {backups:?}");
        let st = r.engine.state(KEY).await.unwrap();
        assert!(st.conflict.is_none());
        // The kept cloud set is recorded again as the newest snapshot, so
        // another device does not pull the discarded local side back down.
        let c = r.api.0.lock().unwrap();
        assert_eq!(c.batches.len(), 4);
        assert_eq!(c.batches[3].0.files[0].hash, sha(b"theirs"));
        assert_eq!(st.base_snapshot_version.as_deref(), Some("v4"));
    }

    /// Every directory under `root` (at any depth) whose name starts with `prefix`.
    fn find_named(root: &Path, prefix: &str) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for e in walkdir::WalkDir::new(root).into_iter().flatten() {
            if e.file_type().is_dir() && e.file_name().to_string_lossy().starts_with(prefix) {
                out.push(e.path().to_path_buf());
            }
        }
        out
    }

    #[tokio::test]
    async fn keep_local_clears_the_conflict_and_keeps_the_disk() {
        let r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"mine").unwrap();
        r.engine.rescan().await.unwrap();
        r.engine.reconcile_game(KEY).await.unwrap(); // v1
        other_device_writes(&r, "v1", b"theirs").await; // v2
        std::fs::write(r.save_dir.join("slot1.sav"), b"mine-v2").unwrap();
        r.engine.reconcile_game(KEY).await.unwrap(); // conflict, v3 = mine-v2
        r.engine.resolve_conflict(KEY, false).await.unwrap();
        let st = r.engine.state(KEY).await.unwrap();
        assert!(st.conflict.is_none());
        assert_eq!(st.base_snapshot_version.as_deref(), Some("v3"));
        assert_eq!(
            std::fs::read(r.save_dir.join("slot1.sav")).unwrap(),
            b"mine-v2"
        );
        assert_eq!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::UpToDate
        );
        assert_eq!(r.api.0.lock().unwrap().batches.len(), 3);
    }

    #[tokio::test]
    async fn stale_reference_refreshes_cloud_and_reconciles_again() {
        let r = rig();
        std::fs::write(r.save_dir.join("a.sav"), b"a1").unwrap();
        std::fs::write(r.save_dir.join("b.sav"), b"b1").unwrap();
        r.engine.rescan().await.unwrap();
        r.engine.reconcile_game(KEY).await.unwrap();
        std::fs::write(r.save_dir.join("a.sav"), b"a2").unwrap();
        r.api.0.lock().unwrap().stale_once = true;
        let d = r.engine.reconcile_game(KEY).await.unwrap();
        assert_eq!(
            d,
            Decision::Upload,
            "after the 409 the engine re-read the cloud and, finding it unchanged, uploaded again"
        );
        let c = r.api.0.lock().unwrap();
        assert_eq!(c.batches.len(), 2);
        let (doc, parts) = &c.batches[1];
        let idx_b = doc
            .files
            .iter()
            .position(|f| f.path.ends_with("b.sav"))
            .unwrap();
        assert!(
            parts.contains(&idx_b),
            "the stale file travelled as bytes the second time: {parts:?}"
        );
        assert_eq!(c.bases.len(), 3, "one refused attempt, then the retry");
    }

    #[tokio::test]
    async fn snapshot_moved_refreshes_and_the_reconciler_sees_the_cloud_ahead() {
        let r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"mine").unwrap();
        r.engine.rescan().await.unwrap();
        r.engine.reconcile_game(KEY).await.unwrap(); // v1
        std::fs::write(r.save_dir.join("slot1.sav"), b"mine-v2").unwrap();
        // Another device commits between our listing and our upload.
        {
            let mut doc: SnapshotDoc =
                serde_json::from_slice(&r.api.download_version("snap", "v1").await.unwrap())
                    .unwrap();
            doc.files[0].hash = sha(b"theirs");
            doc.files[0].size = 6;
            doc.total_bytes = 6;
            r.api.0.lock().unwrap().intrude = Some((
                doc,
                vec![BatchPart {
                    index: 0,
                    bytes: b"theirs".to_vec(),
                }],
            ));
        }
        let d = r.engine.reconcile_game(KEY).await.unwrap();
        assert_eq!(
            d,
            Decision::Conflict {
                cloud_version: "v2".into()
            },
            "the refused upload was not retried blindly: the moved cloud made it a conflict"
        );
        {
            let c = r.api.0.lock().unwrap();
            assert_eq!(
                c.bases,
                vec![None, Some("v1".to_string()), Some("v2".to_string())]
            );
            assert_eq!(c.batches.len(), 3);
        }
        assert!(r.engine.state(KEY).await.unwrap().conflict.is_some());
    }

    #[tokio::test]
    async fn a_failed_listing_uploads_nothing_and_marks_the_game_behind() {
        let r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        r.engine.rescan().await.unwrap();
        r.engine.reconcile_game(KEY).await.unwrap(); // v1
                                                     // The cloud copy is fine; only the listing fails. Were the failure
                                                     // read as "no row", the reconciler would answer FirstUpload.
        r.api.0.lock().unwrap().fail_list_once = Some(502);
        assert!(r.engine.reconcile_all().await.is_err());
        r.api.0.lock().unwrap().fail_list_once = Some(502);
        assert!(r.engine.reconcile_game(KEY).await.is_err());
        assert_eq!(
            r.api.0.lock().unwrap().batches.len(),
            1,
            "no upload on a failed listing"
        );
        assert_eq!(
            r.api.0.lock().unwrap().bases.len(),
            1,
            "no upload was even attempted"
        );
        assert!(
            r.engine.paused().is_none(),
            "a 502 is transient, not a pause"
        );
        let views = r.engine.views().await.unwrap();
        assert!(
            matches!(views[0].status, Status::Behind { .. }),
            "{:?}",
            views[0].status
        );
        assert_eq!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::UpToDate,
            "the next good listing picks up where it left off"
        );
        assert_eq!(r.api.0.lock().unwrap().batches.len(), 1);
    }

    #[tokio::test]
    async fn disabled_games_and_too_large_sets_never_upload() {
        let r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        r.engine.rescan().await.unwrap();
        r.engine.set_enabled(KEY, false).await.unwrap();
        assert_eq!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::UpToDate
        );
        assert!(r.api.0.lock().unwrap().batches.is_empty());
        let games = r.engine.rescan().await.unwrap();
        assert_eq!(games[0].status, Status::Excluded);
        r.engine.set_enabled(KEY, true).await.unwrap();
        std::fs::write(r.save_dir.join("huge.sav"), vec![0u8; (1 << 20) + 1]).unwrap();
        let games = r.engine.rescan().await.unwrap();
        assert_eq!(games[0].status, Status::TooLarge);
        r.engine.reconcile_game(KEY).await.unwrap();
        assert!(r.api.0.lock().unwrap().batches.is_empty());
    }

    #[tokio::test]
    async fn a_file_still_being_written_waits_for_the_next_cycle() {
        let r = rig();
        // Written once before the first scan ...
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        r.engine.rescan().await.unwrap();
        // ... and once more between the two scans of the stability check.
        let path = r.save_dir.join("slot1.sav");
        *r.engine.hooks.between_scans.lock().unwrap() = Some(Box::new(move || {
            std::fs::write(&path, b"one-and-a-bit").unwrap();
        }));
        assert_eq!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::Waiting {
                reason: WaitReason::Unstable
            }
        );
        assert!(
            r.api.0.lock().unwrap().bases.is_empty(),
            "nothing attempted"
        );
        assert_eq!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::FirstUpload,
            "once quiet, the set goes up"
        );
        assert_eq!(
            r.api.0.lock().unwrap().batches[0].0.files[0].hash,
            sha(b"one-and-a-bit")
        );
    }

    #[tokio::test]
    async fn a_file_changed_during_upload_waits_instead_of_falling_behind() {
        let r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        r.engine.rescan().await.unwrap();
        let path = r.save_dir.join("slot1.sav");
        *r.engine.hooks.before_upload_read.lock().unwrap() = Some(Box::new(move || {
            std::fs::write(&path, b"changed under our feet").unwrap();
        }));
        assert_eq!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::Waiting {
                reason: WaitReason::Unstable
            }
        );
        assert!(r.api.0.lock().unwrap().bases.is_empty(), "no batch left");
        let st = r.engine.state(KEY).await.unwrap();
        assert!(st.last_error.is_none(), "not recorded as an error");
        let views = r.engine.views().await.unwrap();
        assert_eq!(views[0].status, Status::Waiting);
        assert_eq!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::FirstUpload
        );
        assert_eq!(
            r.api.0.lock().unwrap().batches[0].0.files[0].hash,
            sha(b"changed under our feet")
        );
    }

    #[tokio::test]
    async fn restore_applies_an_older_snapshot_and_reuploads_it_as_newest() {
        let r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        r.engine.rescan().await.unwrap();
        r.engine.reconcile_game(KEY).await.unwrap(); // v1
        std::fs::write(r.save_dir.join("slot1.sav"), b"two").unwrap();
        r.engine.reconcile_game(KEY).await.unwrap(); // v2
        r.engine.restore(KEY, "v1").await.unwrap();
        assert_eq!(std::fs::read(r.save_dir.join("slot1.sav")).unwrap(), b"one");
        {
            let c = r.api.0.lock().unwrap();
            assert_eq!(
                c.batches.len(),
                3,
                "S10: the restored set is recorded again as the newest snapshot"
            );
        }
        assert_eq!(
            r.engine
                .state(KEY)
                .await
                .unwrap()
                .base_snapshot_version
                .as_deref(),
            Some("v3")
        );
    }

    #[tokio::test]
    async fn restore_refuses_while_the_game_runs() {
        let r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        r.engine.rescan().await.unwrap();
        r.engine.reconcile_game(KEY).await.unwrap(); // v1
        std::fs::write(r.save_dir.join("slot1.sav"), b"two").unwrap();
        r.engine.reconcile_game(KEY).await.unwrap(); // v2
        *r.probe.0.lock().unwrap() = true;
        assert!(r.engine.restore(KEY, "v1").await.is_err());
        assert_eq!(std::fs::read(r.save_dir.join("slot1.sav")).unwrap(), b"two");
    }

    #[tokio::test]
    async fn pick_manifest_resolves_a_no_match() {
        let r = rig();
        let root = r.save_dir.parent().unwrap().parent().unwrap().to_path_buf();
        let steam = root.join("steam");
        std::fs::create_dir_all(steam.join("steamapps/common/Odd Folder")).unwrap();
        std::fs::write(
            steam.join("steamapps/appmanifest_99.acf"),
            "\"AppState\" { \"appid\" \"99\" \"name\" \"Odd Name\" \"installdir\" \"Odd Folder\" }",
        )
        .unwrap();
        let games = r.engine.rescan().await.unwrap();
        let odd = games.iter().find(|g| g.store_id == "99").unwrap();
        assert_eq!(odd.status, Status::NoMatch);
        assert_eq!(odd.key, "steam:99");
        r.engine
            .pick_manifest("steam", "99", "Test Game")
            .await
            .unwrap();
        let games = r.engine.rescan().await.unwrap();
        assert!(games.iter().all(|g| g.status != Status::NoMatch));
        assert!(r
            .engine
            .pick_manifest("steam", "99", "Not In The Manifest")
            .await
            .is_err());
    }

    #[test]
    fn status_and_event_serialise_with_the_window_tags() {
        assert_eq!(
            serde_json::to_value(Event::Error {
                key: None,
                code: Some("tier_insufficient".into()),
                message: "m".into()
            })
            .unwrap(),
            serde_json::json!({ "type": "error", "key": null, "code": "tier_insufficient", "message": "m" })
        );
        assert_eq!(
            serde_json::to_value(Status::UpToDate).unwrap(),
            serde_json::json!({ "kind": "up_to_date" })
        );
        assert_eq!(
            serde_json::to_value(Status::Behind { error: "x".into() }).unwrap(),
            serde_json::json!({ "kind": "behind", "error": "x" })
        );
        assert_eq!(
            serde_json::to_value(Event::Games { games: vec![] }).unwrap(),
            serde_json::json!({ "type": "games", "games": [] })
        );
        assert_eq!(
            serde_json::to_value(Event::Progress {
                key: "k".into(),
                done: 1,
                total: 2
            })
            .unwrap(),
            serde_json::json!({ "type": "progress", "key": "k", "done": 1, "total": 2 })
        );
    }

    #[tokio::test]
    async fn run_debounces_a_save_into_one_upload_and_stops_on_shutdown() {
        let r = rig_opts(
            Duration::from_millis(10),
            Duration::from_millis(500),
            WAITING_RECHECK,
        );
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(r.engine.clone().run(stop_rx));
        // The first pass (rescan + one pulse) uploads the set.
        wait_for(|| r.api.0.lock().unwrap().batches.len() == 1).await;
        // A burst of writes coalesces into one further upload.
        for i in 0..5 {
            std::fs::write(r.save_dir.join("slot1.sav"), format!("burst-{i}")).unwrap();
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        wait_for(|| r.api.0.lock().unwrap().batches.len() >= 2).await;
        // Longer than the debounce: a late event would have shown by now.
        tokio::time::sleep(Duration::from_millis(900)).await;
        {
            let c = r.api.0.lock().unwrap();
            assert_eq!(c.batches.len(), 2, "one upload for the whole burst");
            assert_eq!(c.batches[1].0.files[0].hash, sha(b"burst-4"));
        }
        stop_tx.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("run returns on shutdown")
            .unwrap();
    }

    #[tokio::test]
    async fn run_catches_a_write_made_while_an_upload_is_in_flight() {
        let r = rig_opts(
            Duration::from_millis(10),
            Duration::from_millis(120),
            WAITING_RECHECK,
        );
        let save_file = r.save_dir.join("slot1.sav");
        std::fs::write(&save_file, b"initial").unwrap();
        let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(r.engine.clone().run(stop_rx));
        wait_for(|| r.api.0.lock().unwrap().batches.len() == 1).await;

        let mid_cycle_file = save_file.clone();
        r.api.0.lock().unwrap().during_upload_once = Some(Box::new(move || {
            std::fs::write(&mid_cycle_file, b"written-mid-cycle-longer").unwrap();
        }));
        std::fs::write(&save_file, b"first-edit").unwrap();

        // Sem depender do pulse de 10 min, o proximo tick de fs_poll enxerga a
        // gravacao ocorrida durante o ciclo de upload e envia o terceiro snapshot.
        wait_for(|| r.api.0.lock().unwrap().batches.len() == 3).await;
        {
            let c = r.api.0.lock().unwrap();
            assert_eq!(c.batches[1].0.files[0].hash, sha(b"first-edit"));
            assert_eq!(
                c.batches[2].0.files[0].hash,
                sha(b"written-mid-cycle-longer")
            );
        }
        stop_tx.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("run returns on shutdown")
            .unwrap();
    }

    /// Seeds the cloud as device A would, with `slot1.sav` holding `bytes`.
    async fn device_a_uploads(r: &Rig, bytes: &[u8]) {
        let doc = SnapshotDoc {
            v: 1,
            key: KEY.into(),
            title: "Test Game".into(),
            manifest_rev: "r1".into(),
            detected: Detected {
                store: "steam".into(),
                os: "windows".into(),
                device_label: "A".into(),
            },
            created_at: chrono::Utc::now(),
            files: vec![SnapshotFile {
                path: "<winDocuments>/Test Game/slot1.sav".into(),
                hash: sha(bytes),
                size: bytes.len() as u64,
                mtime: None,
                save_id: None,
                version_id: None,
            }],
            total_bytes: bytes.len() as u64,
            excluded: vec![],
        };
        r.api
            .upload_batch(
                &serde_json::to_vec(&doc).unwrap(),
                vec![BatchPart {
                    index: 0,
                    bytes: bytes.to_vec(),
                }],
                None,
            )
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn keep_local_after_the_cloud_moved_uploads_local_not_downloads() {
        let r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"mine").unwrap();
        r.engine.rescan().await.unwrap();
        r.engine.reconcile_game(KEY).await.unwrap(); // v1
        other_device_writes(&r, "v1", b"theirs").await; // v2
        std::fs::write(r.save_dir.join("slot1.sav"), b"mine-v2").unwrap();
        r.engine.reconcile_game(KEY).await.unwrap(); // conflict, v3 = mine-v2
                                                     // The other device moves the head again before the user decides.
        other_device_writes(&r, "v3", b"theirs-again").await; // v4
        r.engine.resolve_conflict(KEY, false).await.unwrap();
        assert_eq!(
            std::fs::read(r.save_dir.join("slot1.sav")).unwrap(),
            b"mine-v2",
            "the kept save was not overwritten"
        );
        {
            let c = r.api.0.lock().unwrap();
            assert_eq!(c.batches.len(), 5, "the kept local side went up again");
            assert_eq!(c.batches[4].0.files[0].hash, sha(b"mine-v2"));
            assert_eq!(
                c.bases.last().unwrap().as_deref(),
                Some("v4"),
                "pinned to the new head"
            );
        }
        assert_eq!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::UpToDate
        );
        assert_eq!(
            std::fs::read(r.save_dir.join("slot1.sav")).unwrap(),
            b"mine-v2"
        );
        let st = r.engine.state(KEY).await.unwrap();
        assert!(st.conflict.is_none());
        assert_eq!(st.base_snapshot_version.as_deref(), Some("v5"));
    }

    #[tokio::test]
    async fn first_sync_with_both_sides_is_a_conflict() {
        let r = rig();
        device_a_uploads(&r, b"from-A").await; // v1
        std::fs::write(r.save_dir.join("slot1.sav"), b"mine").unwrap();
        r.engine.rescan().await.unwrap();
        assert_eq!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::Conflict {
                cloud_version: "v1".into()
            }
        );
        {
            let c = r.api.0.lock().unwrap();
            assert_eq!(
                c.batches.len(),
                2,
                "the local side went up as its own snapshot"
            );
            assert_eq!(c.batches[1].0.files[0].hash, sha(b"mine"));
            assert_eq!(c.bases.last().unwrap().as_deref(), Some("v1"));
        }
        assert_eq!(
            std::fs::read(r.save_dir.join("slot1.sav")).unwrap(),
            b"mine",
            "disk untouched"
        );
        assert!(r.engine.state(KEY).await.unwrap().conflict.is_some());
    }

    #[tokio::test]
    async fn first_contact_with_identical_sides_adopts_the_base() {
        let r = rig();
        device_a_uploads(&r, b"same").await; // v1
        std::fs::write(r.save_dir.join("slot1.sav"), b"same").unwrap();
        r.engine.rescan().await.unwrap();
        assert_eq!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::UpToDate
        );
        let st = r.engine.state(KEY).await.unwrap();
        assert_eq!(st.base_snapshot_version.as_deref(), Some("v1"));
        assert_eq!(
            st.base.get("<winDocuments>/Test Game/slot1.sav"),
            Some(&sha(b"same"))
        );
        assert_eq!(r.api.0.lock().unwrap().batches.len(), 1, "no batch from us");
    }

    #[tokio::test]
    async fn a_wait_found_by_the_pulse_is_rechecked_before_the_next_pulse() {
        let mut r = rig_opts(
            Duration::from_millis(10),
            Duration::from_millis(50),
            Duration::from_millis(200),
        );
        device_a_uploads(&r, b"from-A").await; // v1: the cloud is ahead
        *r.probe.0.lock().unwrap() = true;
        while r.rx.try_recv().is_ok() {}
        let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(r.engine.clone().run(stop_rx));
        // The first pulse ends with a Games event; wait for it.
        let mut pulsed = false;
        for _ in 0..200 {
            match r.rx.try_recv() {
                Ok(Event::Games { games }) if games[0].status == Status::Waiting => {
                    pulsed = true;
                    break;
                }
                Ok(_) => {}
                Err(_) => tokio::time::sleep(Duration::from_millis(25)).await,
            }
        }
        assert!(pulsed, "the first pulse left the game waiting");
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(
            !r.save_dir.join("slot1.sav").exists(),
            "nothing written while running"
        );
        *r.probe.0.lock().unwrap() = false;
        // pulse_every is 600 s: only the recheck can apply it this soon.
        wait_for(|| r.save_dir.join("slot1.sav").exists()).await;
        wait_for(|| std::fs::read(r.save_dir.join("slot1.sav")).unwrap_or_default() == b"from-A")
            .await;
        stop_tx.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("run returns on shutdown")
            .unwrap();
    }

    /// Upload attempts the engine made (the fake records every attempt).
    fn attempts(r: &Rig) -> usize {
        r.api.0.lock().unwrap().bases.len()
    }

    #[tokio::test]
    async fn a_402_blocks_uploads_but_downloads_still_land() {
        let mut r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        r.engine.rescan().await.unwrap();
        r.engine.reconcile_all().await.unwrap(); // v1
        std::fs::write(r.save_dir.join("slot1.sav"), b"two").unwrap();
        while r.rx.try_recv().is_ok() {}
        r.api.0.lock().unwrap().pay_once = true;
        r.engine.reconcile_all().await.unwrap();
        assert_eq!(r.engine.paused().as_deref(), Some("tier_insufficient"));
        let after_402 = attempts(&r);
        assert_eq!(after_402, 2, "the refused upload was the one attempt");
        r.engine.reconcile_all().await.unwrap();
        r.engine.reconcile_all().await.unwrap();
        assert!(r.engine.reconcile_game(KEY).await.is_err());
        assert_eq!(
            attempts(&r),
            after_402,
            "no upload while the plan refuses them"
        );
        let mut pause_errors = 0;
        while let Ok(ev) = r.rx.try_recv() {
            if let Event::Error { code, .. } = ev {
                assert_eq!(code.as_deref(), Some("tier_insufficient"));
                pause_errors += 1;
            }
        }
        assert_eq!(pause_errors, 1, "one error event for the whole pause");
        assert_eq!(
            r.engine.views().await.unwrap()[0].status,
            Status::Behind {
                error: "tier_insufficient".into()
            },
            "the game whose upload was held back says why"
        );
        assert!(
            r.engine.state(KEY).await.unwrap().last_error.is_none(),
            "an engine-wide pause is not held against the game"
        );

        // Reads stay free (spec D51): another device moves the cloud and the
        // local side is back at the base, so the download goes through.
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        other_device_writes(&r, "v1", b"theirs").await; // v2
        let seeded = attempts(&r);
        assert!(matches!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::Download { .. }
        ));
        assert_eq!(
            std::fs::read(r.save_dir.join("slot1.sav")).unwrap(),
            b"theirs"
        );
        assert_eq!(attempts(&r), seeded);
        assert_eq!(r.engine.paused().as_deref(), Some("tier_insufficient"));
        assert_eq!(r.engine.views().await.unwrap()[0].status, Status::UpToDate);

        r.engine.set_enabled(KEY, true).await.unwrap();
        assert!(r.engine.paused().is_none());
        std::fs::write(r.save_dir.join("slot1.sav"), b"three").unwrap();
        r.engine.reconcile_all().await.unwrap();
        assert_eq!(attempts(&r), seeded + 1, "uploads resume");
    }

    #[tokio::test]
    async fn a_401_on_the_listing_pauses_and_sync_now_resumes() {
        let r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        r.engine.rescan().await.unwrap();
        r.api.0.lock().unwrap().fail_list_once = Some(401);
        assert!(r.engine.reconcile_all().await.is_err());
        assert_eq!(r.engine.paused().as_deref(), Some("unauthorized"));
        r.engine.reconcile_all().await.unwrap();
        assert!(r.api.0.lock().unwrap().bases.is_empty());
        assert!(
            r.engine.reconcile_game(KEY).await.is_err(),
            "unauthorized stops every cycle"
        );
        r.engine.sync_now().await.unwrap();
        assert!(r.engine.paused().is_none());
        assert_eq!(r.api.0.lock().unwrap().batches.len(), 1);
    }

    #[tokio::test]
    async fn a_file_that_cannot_be_read_during_upload_surfaces() {
        let mut r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        r.engine.rescan().await.unwrap();
        let path = r.save_dir.join("slot1.sav");
        *r.engine.hooks.before_upload_read.lock().unwrap() = Some(Box::new(move || {
            std::fs::remove_file(&path).unwrap();
        }));
        while r.rx.try_recv().is_ok() {}
        assert!(r.engine.reconcile_game(KEY).await.is_err());
        assert!(r.api.0.lock().unwrap().bases.is_empty(), "nothing sent");
        assert_eq!(
            r.engine.views().await.unwrap()[0].status,
            Status::Behind {
                error: CODE_UNREADABLE.into()
            }
        );
        let mut coded = false;
        while let Ok(ev) = r.rx.try_recv() {
            if let Event::Error { code, key, .. } = ev {
                coded |= code.as_deref() == Some(CODE_UNREADABLE) && key.as_deref() == Some(KEY);
            }
        }
        assert!(coded, "an error event with the unreadable code");
    }

    /// Every `Event::Error` code waiting in the receiver, in order.
    fn drain_error_codes(r: &mut Rig) -> Vec<Option<String>> {
        let mut out = Vec::new();
        while let Ok(ev) = r.rx.try_recv() {
            if let Event::Error { code, .. } = ev {
                out.push(code);
            }
        }
        out
    }

    /// Ruling R-C31: a 402 naming the storage quota is a full quota, not a
    /// plan that lacks saves.
    #[tokio::test]
    async fn a_402_for_the_storage_quota_pauses_as_quota_exceeded() {
        let mut r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        r.engine.rescan().await.unwrap();
        r.engine.reconcile_all().await.unwrap(); // v1
        std::fs::write(r.save_dir.join("slot1.sav"), b"two").unwrap();
        while r.rx.try_recv().is_ok() {}
        r.api.0.lock().unwrap().full_once = true;
        r.engine.reconcile_all().await.unwrap();
        assert_eq!(r.engine.paused().as_deref(), Some("quota_exceeded"));
        let codes = drain_error_codes(&mut r);
        assert_eq!(codes, vec![Some("quota_exceeded".to_string())]);
        assert_eq!(
            r.engine.views().await.unwrap()[0].status,
            Status::Behind {
                error: "quota_exceeded".into()
            }
        );
    }

    /// Ruling R-C27: a batch the server refuses as malformed (400, 413, 422)
    /// is not retried every pulse; the game is parked until its files change.
    #[tokio::test]
    async fn a_refused_batch_parks_the_game_until_its_files_change() {
        let mut r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        r.engine.rescan().await.unwrap();
        r.api.0.lock().unwrap().reject_once = Some((400, "validation_failed".into()));
        r.engine.reconcile_all().await.unwrap();
        assert_eq!(attempts(&r), 1);
        assert_eq!(
            r.engine.views().await.unwrap()[0].status,
            Status::Behind {
                error: "validation_failed".into()
            }
        );
        while r.rx.try_recv().is_ok() {}
        // The same files: no new attempt, and no new error either.
        r.engine.reconcile_all().await.unwrap();
        r.engine.reconcile_all().await.unwrap();
        assert_eq!(attempts(&r), 1, "a parked game is not retried");
        assert!(drain_error_codes(&mut r).is_empty());
        assert_eq!(
            r.engine.views().await.unwrap()[0].status,
            Status::Behind {
                error: "validation_failed".into()
            }
        );
        // A changed file is a new set: one attempt, which now succeeds.
        std::fs::write(r.save_dir.join("slot1.sav"), b"two").unwrap();
        r.engine.reconcile_all().await.unwrap();
        assert_eq!(attempts(&r), 2);
        assert_eq!(r.api.0.lock().unwrap().batches.len(), 1);
        assert_eq!(r.engine.views().await.unwrap()[0].status, Status::UpToDate);
    }

    /// Ruling R-C28: an emptied save folder never uploads an empty snapshot.
    #[tokio::test]
    async fn an_emptied_folder_waits_and_says_so_once() {
        let mut r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        r.engine.rescan().await.unwrap();
        r.engine.reconcile_game(KEY).await.unwrap(); // v1
        std::fs::remove_file(r.save_dir.join("slot1.sav")).unwrap();
        while r.rx.try_recv().is_ok() {}
        assert_eq!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::Waiting {
                reason: WaitReason::LocalEmpty
            }
        );
        r.engine.reconcile_all().await.unwrap();
        r.engine.sync_now().await.unwrap();
        assert_eq!(attempts(&r), 1, "the empty set never went up");
        let empties = drain_error_codes(&mut r)
            .into_iter()
            .filter(|c| c.as_deref() == Some("local_empty"))
            .count();
        assert_eq!(empties, 1, "reported once, not once per cycle");
        assert_eq!(r.engine.views().await.unwrap()[0].status, Status::Waiting);
        // Disabling and re-enabling ends the wait: nothing empty goes up,
        // the base is forgotten, and the next cycle is first contact, which
        // brings the cloud copy back (R-C40, R-C43).
        r.engine.set_enabled(KEY, false).await.unwrap();
        r.engine.set_enabled(KEY, true).await.unwrap();
        assert!(matches!(
            r.engine.reconcile_game(KEY).await.unwrap(),
            Decision::Download { .. }
        ));
        assert_eq!(attempts(&r), 1, "the empty set never went up");
        assert_eq!(std::fs::read(r.save_dir.join("slot1.sav")).unwrap(), b"one");
    }

    /// Ruling R-C43: re-enabling a game whose set is empty forgets the base
    /// version as well as its files, so a reinstall gets the cloud copy back
    /// on the next pulse instead of reading UpToDate over an empty folder.
    #[tokio::test]
    async fn re_enabling_an_empty_set_restores_the_cloud_copy_on_the_next_pulse() {
        let r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        r.engine.rescan().await.unwrap();
        r.engine.reconcile_game(KEY).await.unwrap(); // v1
        std::fs::remove_file(r.save_dir.join("slot1.sav")).unwrap();
        let st = r.engine.state(KEY).await.unwrap();
        assert!(!st.base.is_empty());
        r.engine.set_enabled(KEY, false).await.unwrap();
        r.engine.set_enabled(KEY, true).await.unwrap();
        let st = r.engine.state(KEY).await.unwrap();
        assert!(st.base.is_empty());
        assert_eq!(st.base_snapshot_version, None, "the base version goes too");
        assert_ne!(
            r.engine.views().await.unwrap()[0].status,
            Status::UpToDate,
            "not up to date while the cloud holds files the disk lacks"
        );
        r.engine.pulse().await;
        assert_eq!(
            std::fs::read(r.save_dir.join("slot1.sav")).unwrap(),
            b"one",
            "the cloud copy is back on disk"
        );
        assert_eq!(r.engine.views().await.unwrap()[0].status, Status::UpToDate);
        assert_eq!(
            r.engine
                .state(KEY)
                .await
                .unwrap()
                .base_snapshot_version
                .as_deref(),
            Some("v1")
        );
        assert_eq!(attempts(&r), 1, "nothing was uploaded");
    }

    /// Ruling R-C25: a Restore over saves the cloud never saw (offline play,
    /// a pause, the debounce) moves them aside instead of destroying them,
    /// and says where they went.
    #[tokio::test]
    async fn restore_keeps_unsynced_local_changes() {
        let mut r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        r.engine.rescan().await.unwrap();
        r.engine.reconcile_game(KEY).await.unwrap(); // v1
        std::fs::write(r.save_dir.join("slot1.sav"), b"two").unwrap();
        r.engine.reconcile_game(KEY).await.unwrap(); // v2
        std::fs::write(r.save_dir.join("slot1.sav"), b"three, never synced").unwrap();
        while r.rx.try_recv().is_ok() {}
        r.engine.restore(KEY, "v1").await.unwrap();
        assert_eq!(std::fs::read(r.save_dir.join("slot1.sav")).unwrap(), b"one");
        let backups = find_named(r.save_dir.parent().unwrap(), ".alvanista-conflict-");
        assert_eq!(backups.len(), 1, "{backups:?}");
        assert_eq!(
            std::fs::read(backups[0].join("slot1.sav")).unwrap(),
            b"three, never synced"
        );
        let mut told = None;
        while let Ok(ev) = r.rx.try_recv() {
            if let Event::Error { key, code, message } = ev {
                if code.as_deref() == Some(CODE_LOCAL_CHANGES_KEPT) {
                    assert_eq!(key.as_deref(), Some(KEY));
                    told = Some(message);
                }
            }
        }
        let told = told.expect("a local_changes_kept event");
        // Ruling R-C45: the message is the bare folder, which the window
        // interpolates into its own translated sentence.
        assert_eq!(
            told,
            backups[0].display().to_string(),
            "the message is the folder and nothing else"
        );
    }

    /// Ruling R-C26: the engine hands the game's templates to the restorer,
    /// so a snapshot naming a path outside them never lands.
    #[tokio::test]
    async fn a_snapshot_outside_the_games_templates_is_refused() {
        let r = rig();
        let doc = SnapshotDoc {
            v: 1,
            key: KEY.into(),
            title: "Test Game".into(),
            manifest_rev: "r1".into(),
            detected: Detected {
                store: "steam".into(),
                os: "windows".into(),
                device_label: "stolen".into(),
            },
            created_at: chrono::Utc::now(),
            files: vec![SnapshotFile {
                path: "<winDocuments>/Evil/x.sav".into(),
                hash: sha(b"x"),
                size: 1,
                mtime: None,
                save_id: None,
                version_id: None,
            }],
            total_bytes: 1,
            excluded: vec![],
        };
        r.api
            .upload_batch(
                &serde_json::to_vec(&doc).unwrap(),
                vec![BatchPart {
                    index: 0,
                    bytes: b"x".to_vec(),
                }],
                None,
            )
            .await
            .unwrap();
        r.engine.rescan().await.unwrap();
        let err = r.engine.reconcile_game(KEY).await.unwrap_err();
        assert!(
            err.to_string().contains("outside the game's templates"),
            "{err}"
        );
        let evil = r.save_dir.parent().unwrap().join("Evil/x.sav");
        assert!(!evil.exists());
        assert!(matches!(
            r.engine.views().await.unwrap()[0].status,
            Status::Behind { .. }
        ));
    }

    /// Ruling R-C32: the conflict card gets the cloud side's date from the
    /// listing as it stood when the conflict was raised (not the head the
    /// local upload then made), and the local side's newest mtime.
    #[tokio::test]
    async fn the_conflict_view_carries_both_dates() {
        let r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"mine").unwrap();
        r.engine.rescan().await.unwrap();
        r.engine.reconcile_game(KEY).await.unwrap(); // v1
        other_device_writes(&r, "v1", b"theirs").await; // v2
        std::fs::write(r.save_dir.join("slot1.sav"), b"mine-v2").unwrap();
        r.engine.reconcile_game(KEY).await.unwrap(); // conflict, v3 = mine-v2
        let view = r.engine.views().await.unwrap().remove(0);
        let c = view.conflict.clone().expect("a conflict view");
        assert_eq!(c.cloud_version, "v2");
        assert_eq!(c.cloud_at.as_deref(), Some("2026-09-28T00:00:00Z"));
        let mtime = std::fs::metadata(r.save_dir.join("slot1.sav"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(
            c.local_at,
            Some(chrono::DateTime::<chrono::Utc>::from(mtime).to_rfc3339())
        );
        assert_ne!(c.local_at, c.cloud_at, "never the same date twice");
        let json = serde_json::to_value(&view).unwrap();
        assert_eq!(json["conflict"]["cloud_version"], "v2");
        assert!(json["conflict"].get("cloud_at").is_some());
        assert!(json["conflict"].get("local_at").is_some());
        r.engine.resolve_conflict(KEY, false).await.unwrap();
        assert!(r.engine.views().await.unwrap()[0].conflict.is_none());
    }

    /// Ruling R-C34: a pause re-checks itself with one quota() call.
    #[tokio::test]
    async fn retry_pause_clears_a_pause_once_the_server_answers() {
        let mut r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        r.engine.rescan().await.unwrap();
        assert!(!r.engine.retry_pause().await, "no pause, nothing to clear");

        // A full storage quota clears only once there is room.
        r.api.0.lock().unwrap().full_once = true;
        r.engine.reconcile_all().await.unwrap();
        assert_eq!(r.engine.paused().as_deref(), Some("quota_exceeded"));
        r.api.0.lock().unwrap().quota_usage = Some((10, 10));
        assert!(!r.engine.retry_pause().await);
        assert_eq!(r.engine.paused().as_deref(), Some("quota_exceeded"));
        r.api.0.lock().unwrap().quota_usage = Some((4, 10));
        assert!(r.engine.retry_pause().await);
        assert!(r.engine.paused().is_none());

        // A plan refusal holds while quota() is refused too, quietly.
        std::fs::write(r.save_dir.join("slot1.sav"), b"two").unwrap();
        r.api.0.lock().unwrap().pay_once = true;
        r.engine.reconcile_all().await.unwrap();
        assert_eq!(r.engine.paused().as_deref(), Some("tier_insufficient"));
        while r.rx.try_recv().is_ok() {}
        r.api.0.lock().unwrap().quota_err = Some((402, "tier_insufficient".into()));
        assert!(!r.engine.retry_pause().await);
        assert_eq!(r.engine.paused().as_deref(), Some("tier_insufficient"));
        assert!(
            drain_error_codes(&mut r).is_empty(),
            "the same refusal again is not a new event"
        );
        r.api.0.lock().unwrap().quota_err = None;
        assert!(r.engine.retry_pause().await);
        assert!(r.engine.paused().is_none());
        let before = attempts(&r);
        r.engine.reconcile_all().await.unwrap();
        assert_eq!(attempts(&r), before + 1, "uploads resume");
    }

    /// Every `Event::Error` waiting on the receiver, as (code, message).
    fn drain_errors(r: &mut Rig) -> Vec<(Option<String>, String)> {
        let mut out = Vec::new();
        while let Ok(ev) = r.rx.try_recv() {
            if let Event::Error { code, message, .. } = ev {
                out.push((code, message));
            }
        }
        out
    }

    /// Ruling R-C42: reads stay open for a device paused on the site, so a
    /// successful `quota()` proves nothing; the pause is re-checked with a
    /// write probe, and a 423 keeps it without a word.
    #[tokio::test]
    async fn a_device_paused_on_the_site_stays_paused_until_a_write_is_accepted() {
        let mut r = rig();
        std::fs::write(r.save_dir.join("slot1.sav"), b"one").unwrap();
        r.engine.rescan().await.unwrap();
        r.api.0.lock().unwrap().device_paused = true;
        r.engine.reconcile_all().await.unwrap();
        assert_eq!(r.engine.paused().as_deref(), Some("device_paused"));
        assert_eq!(attempts(&r), 1);
        let codes = drain_error_codes(&mut r);
        assert_eq!(
            codes,
            vec![Some("device_paused".to_string())],
            "announced once"
        );

        // quota() answers (reads are open), the probe answers 423.
        assert!(r.engine.api.quota().await.is_ok());
        for _ in 0..3 {
            r.engine.pulse().await;
        }
        assert_eq!(r.engine.paused().as_deref(), Some("device_paused"));
        assert_eq!(attempts(&r), 1, "no upload is tried while paused");
        assert!(
            drain_error_codes(&mut r).is_empty(),
            "a pulse that finds the device still paused says nothing"
        );

        // A probe that reaches no server keeps the pause.
        r.api.0.lock().unwrap().probe_network = true;
        assert!(!r.engine.retry_pause().await);
        assert_eq!(r.engine.paused().as_deref(), Some("device_paused"));

        // Resumed on the site: the probe gets past SaveAuth, the pause clears.
        {
            let mut c = r.api.0.lock().unwrap();
            c.probe_network = false;
            c.device_paused = false;
        }
        assert!(r.engine.retry_pause().await);
        assert!(r.engine.paused().is_none());
        r.engine.reconcile_all().await.unwrap();
        assert_eq!(attempts(&r), 2, "uploads resume");
        assert_eq!(r.api.0.lock().unwrap().batches.len(), 1);
    }

    /// A snapshot whose one file lies outside the game's templates.
    fn hostile_doc() -> SnapshotDoc {
        SnapshotDoc {
            v: 1,
            key: KEY.into(),
            title: "Test Game".into(),
            manifest_rev: "r1".into(),
            detected: Detected {
                store: "steam".into(),
                os: "windows".into(),
                device_label: "stolen".into(),
            },
            created_at: chrono::Utc::now(),
            files: vec![SnapshotFile {
                path: "<winDocuments>/Evil/x.sav".into(),
                hash: sha(b"x"),
                size: 1,
                mtime: None,
                save_id: None,
                version_id: None,
            }],
            total_bytes: 1,
            excluded: vec![],
        }
    }

    /// Ruling R-C46: a refused snapshot is remembered by (game, version): it
    /// is not downloaded again and not reported again while it is still the
    /// cloud head, and a new head is tried afresh.
    #[tokio::test]
    async fn a_refused_snapshot_is_remembered_until_the_head_moves() {
        let mut r = rig();
        r.api
            .upload_batch(
                &serde_json::to_vec(&hostile_doc()).unwrap(),
                vec![BatchPart {
                    index: 0,
                    bytes: b"x".to_vec(),
                }],
                None,
            )
            .await
            .unwrap(); // v1, hostile
        r.engine.rescan().await.unwrap();
        for _ in 0..3 {
            r.engine.pulse().await;
        }
        let head_fetches = |r: &Rig| {
            r.api
                .0
                .lock()
                .unwrap()
                .downloads
                .iter()
                .filter(|d| d.0 == "snap" && d.1 == "v1")
                .count()
        };
        // One read for the reconciler's view of the cloud (then cached) and
        // one for the single Download attempt, whatever the pulse count.
        assert_eq!(head_fetches(&r), 2, "the refused head is not fetched again");
        let errors = drain_errors(&mut r);
        let refused: Vec<&(Option<String>, String)> = errors
            .iter()
            .filter(|(c, _)| c.as_deref() == Some("snapshot_rejected"))
            .collect();
        assert_eq!(refused.len(), 1, "reported once: {errors:?}");
        assert_eq!(
            refused[0].1, "snapshot path outside the game's templates: <winDocuments>/Evil/x.sav",
            "the message is the refusal reason"
        );
        assert_eq!(errors.len(), 1, "and nothing else: {errors:?}");
        assert_eq!(
            r.engine.views().await.unwrap()[0].status,
            Status::Behind {
                error: "snapshot_rejected".into()
            }
        );
        assert!(!r.save_dir.parent().unwrap().join("Evil/x.sav").exists());

        // A new head (a good one) is tried again, and lands.
        let mut good = hostile_doc();
        good.detected.device_label = "A".into();
        good.files[0].path = "<winDocuments>/Test Game/slot1.sav".into();
        r.api
            .upload_batch(
                &serde_json::to_vec(&good).unwrap(),
                vec![BatchPart {
                    index: 0,
                    bytes: b"x".to_vec(),
                }],
                Some("v1"),
            )
            .await
            .unwrap(); // v2
        r.engine.pulse().await;
        assert_eq!(std::fs::read(r.save_dir.join("slot1.sav")).unwrap(), b"x");
        assert_eq!(r.engine.views().await.unwrap()[0].status, Status::UpToDate);
    }

    #[test]
    fn a_non_recursive_watch_covers_only_direct_children() {
        let root = Path::new("/home/deck/Documents");
        assert!(watch_covers(root, false, &root.join("settings.ini")));
        assert!(!watch_covers(root, false, &root.join("Other/game.sav")));
        assert!(watch_covers(root, true, &root.join("Other/game.sav")));
        assert!(!watch_covers(root, true, Path::new("/home/deck/x")));
    }

    fn os(v: &[&str]) -> Vec<OsString> {
        v.iter().map(OsString::from).collect()
    }

    fn no_name() -> &'static OsStr {
        OsStr::new("")
    }

    #[test]
    fn the_process_matcher_sees_proton_command_lines() {
        let install = Path::new("/home/deck/.local/share/Steam/steamapps/common/Game");
        let preloader = Path::new(
            "/home/deck/.local/share/Steam/steamapps/common/Proton 9.0/files/bin/wine64-preloader",
        );
        let name = OsStr::new("wine64-preloader");
        let cmd = os(&[
            "/home/deck/.local/share/Steam/steamapps/common/Proton 9.0/proton",
            "waitforexitandrun",
            r"Z:\home\deck\.local\share\Steam\steamapps\common\Game\Game.exe",
        ]);
        assert!(process_matches(
            Some(preloader),
            &cmd,
            None,
            name,
            install,
            &[]
        ));
        let other = Path::new("/home/deck/.local/share/Steam/steamapps/common/Other");
        assert!(!process_matches(
            Some(preloader),
            &cmd,
            None,
            name,
            other,
            &[]
        ));
        // A folder whose name only starts like the install folder's is not it.
        let prefix_only = Path::new("/home/deck/.local/share/Steam/steamapps/common/Gam");
        assert!(!process_matches(
            Some(preloader),
            &cmd,
            None,
            name,
            prefix_only,
            &[]
        ));
    }

    #[test]
    fn the_process_matcher_sees_elevated_processes_without_an_exe() {
        let install = Path::new(r"D:\Games\Elden Ring");
        // No exe and no arguments (access denied), but the working directory.
        assert!(process_matches(
            None,
            &[],
            Some(Path::new(r"d:\games\ELDEN RING\Game")),
            no_name(),
            install,
            &[]
        ));
        // No exe, the path only in the arguments, spelt with forward slashes.
        assert!(process_matches(
            None,
            &os(&["D:/Games/Elden Ring/Game/eldenring.exe", "-eac"]),
            None,
            no_name(),
            install,
            &[]
        ));
        // A launch executable outside the install folder, named exactly.
        let launch = vec![PathBuf::from(r"C:\Launchers\start_protected_game.exe")];
        assert!(process_matches(
            None,
            &os(&[r"c:\launchers\START_PROTECTED_GAME.exe"]),
            None,
            no_name(),
            Path::new(r"D:\Elsewhere"),
            &launch
        ));
        // Unrelated processes, and an empty install folder, never match.
        assert!(!process_matches(
            Some(Path::new(r"C:\Windows\explorer.exe")),
            &os(&[r"C:\Windows\explorer.exe"]),
            Some(Path::new(r"C:\Windows")),
            OsStr::new("explorer.exe"),
            install,
            &launch
        ));
        assert!(!process_matches(
            Some(Path::new(r"C:\Windows\explorer.exe")),
            &[],
            None,
            no_name(),
            Path::new(""),
            &[]
        ));
    }

    /// What sysinfo 0.33 reports on Windows for an elevated or
    /// anti-cheat-protected process read from a non-elevated Companion: an
    /// empty exe, no arguments, no working directory; only the name.
    #[test]
    fn the_process_matcher_sees_an_elevated_game_by_name() {
        let d = TempDir::new().unwrap();
        let install = d.path().join("Game");
        std::fs::create_dir_all(install.join("bin")).unwrap();
        std::fs::write(install.join("Game.exe"), b"MZ").unwrap();
        std::fs::write(install.join("readme.txt"), b"x").unwrap();
        let empty = Some(Path::new(""));
        // No launch executables in the manifest: the .exe files directly
        // under the install folder stand in for them.
        assert!(process_matches(
            empty,
            &[],
            None,
            OsStr::new("game.EXE"),
            &install,
            &[]
        ));
        assert!(!process_matches(
            empty,
            &[],
            None,
            OsStr::new("notepad.exe"),
            &install,
            &[]
        ));
        assert!(!process_matches(
            empty,
            &[],
            None,
            OsStr::new("readme.txt"),
            &install,
            &[]
        ));
        // With launch executables, only their file names count.
        let launch = vec![install.join("bin").join("Real.exe")];
        assert!(process_matches(
            empty,
            &[],
            None,
            OsStr::new("Real.exe"),
            &install,
            &launch
        ));
        assert!(!process_matches(
            empty,
            &[],
            None,
            OsStr::new("Game.exe"),
            &install,
            &launch
        ));
        // A process whose exe and arguments were read is never matched by
        // name alone: a stranger's Game.exe elsewhere is not this game.
        assert!(!process_matches(
            Some(Path::new(r"C:\Other\Game.exe")),
            &os(&[r"C:\Other\Game.exe"]),
            None,
            OsStr::new("Game.exe"),
            &install,
            &[]
        ));
    }

    async fn wait_for(mut cond: impl FnMut() -> bool) {
        for _ in 0..200 {
            if cond() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("condition not reached in time");
    }
}
