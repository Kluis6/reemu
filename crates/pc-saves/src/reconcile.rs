//! Local vs remote save reconciliation (spec D90, D93). Pure: no I/O, no
//! clock reads, no process inspection. The caller supplies every fact
//! (`Facts`) and this module only turns them into a `Decision`.

use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct CloudView {
    pub snapshot_version: Option<String>,
    pub files: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WaitReason {
    GameRunning,
    Unstable,
    /// The base holds files but the local set is empty (ruling R-C28): an
    /// uninstall, a wiped folder or a moved library looks exactly like this,
    /// and uploading the empty set would make every other device trash its
    /// saves. The game waits until its files reappear, or until the person
    /// disables and re-enables it, which accepts the empty set.
    LocalEmpty,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Decision {
    UpToDate,
    Upload,
    FirstUpload,
    Download { version: String },
    Conflict { cloud_version: String },
    Waiting { reason: WaitReason },
}

pub struct Facts<'a> {
    pub base: &'a BTreeMap<String, String>,
    pub base_snapshot_version: Option<&'a str>,
    pub local: &'a BTreeMap<String, String>,
    /// `None` means the server CONFIRMED there is no snapshot for this game
    /// (the listing succeeded and had no row). A listing that failed or timed
    /// out must never be passed as `None`: the engine skips reconciliation
    /// for that pulse instead, otherwise a transient 502 would read as "the
    /// cloud copy is gone" and trigger a needless re-upload.
    pub cloud: Option<&'a CloudView>,
    pub game_running: bool,
    pub local_stable: bool,
}

/// The state machine of spec D90/D93: base x local x cloud. A running game
/// only guards writes to local disk (a download applying a snapshot); an
/// upload of files that have stopped changing is allowed while the game
/// runs, gated instead on `local_stable`.
pub fn decide(f: &Facts) -> Decision {
    let cloud_files = f.cloud.map(|c| &c.files);
    let cloud_version = f.cloud.and_then(|c| c.snapshot_version.as_deref());
    let has_base = f.base_snapshot_version.is_some() || !f.base.is_empty();

    // Ruling R-C28: files this device once synced are all gone. Whatever
    // the cloud did meanwhile, the only moves left are an upload of the
    // empty set (every other device would trash its saves) or a conflict
    // whose local side is that same empty set, so neither is made.
    if !f.base.is_empty() && f.local.is_empty() {
        return Decision::Waiting {
            reason: WaitReason::LocalEmpty,
        };
    }

    if !has_base {
        // First contact on this device: there is nothing yet to compare
        // local or cloud against, so the usual diff-against-base logic does
        // not apply.
        return match (f.local.is_empty(), cloud_version) {
            (true, None) => Decision::UpToDate,
            (false, None) => guard_stability(f, Decision::FirstUpload),
            (true, Some(v)) => guard_download(f, v),
            (false, Some(v)) => {
                if cloud_files.is_some_and(|cf| cf == f.local) {
                    // The cloud already holds exactly what is on disk here;
                    // adopt it as the base rather than calling it a fight.
                    Decision::UpToDate
                } else {
                    Decision::Conflict {
                        cloud_version: v.to_string(),
                    }
                }
            }
        };
    }

    let Some(cv) = cloud_version else {
        // A base exists, but the cloud copy is gone: deleted, a dangling
        // reference, whatever the cause. There is nothing left to diff
        // against, so this is treated exactly like a first upload. The
        // existing base is left untouched; uploading never destroys
        // anything locally, and it is what restores the copy other
        // devices need.
        return guard_stability(f, Decision::FirstUpload);
    };

    let local_changed = f.local != f.base;
    let cloud_changed = match f.base_snapshot_version {
        Some(bv) => cv != bv,
        None => true,
    };

    match (local_changed, cloud_changed) {
        (false, false) => Decision::UpToDate,
        (true, false) => guard_stability(f, Decision::Upload),
        (false, true) => guard_download(f, cv),
        (true, true) => {
            // Both sides moved. If the cloud happens to hold exactly the
            // local bytes, the base simply lagged behind an upload that
            // already reached the server; that is not a conflict.
            if cloud_files.is_some_and(|cf| cf == f.local) {
                Decision::UpToDate
            } else {
                Decision::Conflict {
                    cloud_version: cv.to_string(),
                }
            }
        }
    }
}

/// Gates a decision that only ever writes upward (an upload, or a first
/// upload) on the local file set having stopped changing. This is the only
/// guard an upload gets; a running game never blocks it, because D90 only
/// blocks writes to local disk, not reads of it.
fn guard_stability(f: &Facts, decision: Decision) -> Decision {
    if f.local_stable {
        decision
    } else {
        Decision::Waiting {
            reason: WaitReason::Unstable,
        }
    }
}

/// Gates a decision that writes to local disk (a download) on no game
/// process currently touching that disk.
fn guard_download(f: &Facts, version: &str) -> Decision {
    if f.game_running {
        Decision::Waiting {
            reason: WaitReason::GameRunning,
        }
    } else {
        Decision::Download {
            version: version.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn m(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }
    fn cloud(v: &str, pairs: &[(&str, &str)]) -> CloudView {
        CloudView {
            snapshot_version: Some(v.into()),
            files: m(pairs),
        }
    }
    fn facts<'a>(
        base: &'a BTreeMap<String, String>,
        bv: Option<&'a str>,
        local: &'a BTreeMap<String, String>,
        cloud: Option<&'a CloudView>,
    ) -> Facts<'a> {
        Facts {
            base,
            base_snapshot_version: bv,
            local,
            cloud,
            game_running: false,
            local_stable: true,
        }
    }

    #[test]
    fn nothing_changed_is_up_to_date() {
        let base = m(&[("a", "1")]);
        let c = cloud("v1", &[("a", "1")]);
        assert_eq!(
            decide(&facts(&base, Some("v1"), &base, Some(&c))),
            Decision::UpToDate
        );
    }

    #[test]
    fn local_changed_cloud_same_uploads() {
        let base = m(&[("a", "1")]);
        let local = m(&[("a", "2")]);
        let c = cloud("v1", &[("a", "1")]);
        assert_eq!(
            decide(&facts(&base, Some("v1"), &local, Some(&c))),
            Decision::Upload
        );
        // A new local file is a local change too; a deleted one as well.
        let local2 = m(&[("a", "1"), ("b", "9")]);
        assert_eq!(
            decide(&facts(&base, Some("v1"), &local2, Some(&c))),
            Decision::Upload
        );
    }

    /// Ruling R-C28: a set that vanished locally never goes up as an empty
    /// snapshot (every other device would trash its saves); it waits.
    #[test]
    fn an_empty_local_set_against_a_base_waits() {
        let base = m(&[("a", "1")]);
        let empty = m(&[]);
        let waiting = Decision::Waiting {
            reason: WaitReason::LocalEmpty,
        };
        let same = cloud("v1", &[("a", "1")]);
        assert_eq!(
            decide(&facts(&base, Some("v1"), &empty, Some(&same))),
            waiting
        );
        // Not even when the cloud moved (that would be a conflict whose local
        // side is the empty set) or when the cloud copy is gone.
        let moved = cloud("v2", &[("a", "2")]);
        assert_eq!(
            decide(&facts(&base, Some("v1"), &empty, Some(&moved))),
            waiting
        );
        assert_eq!(decide(&facts(&base, Some("v1"), &empty, None)), waiting);
        // An empty base (the empty set was already accepted here) is
        // unaffected.
        let none = m(&[]);
        assert_eq!(
            decide(&facts(&none, Some("v1"), &empty, Some(&same))),
            Decision::UpToDate
        );
    }

    #[test]
    fn cloud_changed_local_same_downloads() {
        let base = m(&[("a", "1")]);
        let c = cloud("v2", &[("a", "3")]);
        assert_eq!(
            decide(&facts(&base, Some("v1"), &base, Some(&c))),
            Decision::Download {
                version: "v2".into()
            }
        );
    }

    #[test]
    fn both_changed_is_a_conflict() {
        let base = m(&[("a", "1")]);
        let local = m(&[("a", "2")]);
        let c = cloud("v2", &[("a", "3")]);
        assert_eq!(
            decide(&facts(&base, Some("v1"), &local, Some(&c))),
            Decision::Conflict {
                cloud_version: "v2".into()
            }
        );
    }

    #[test]
    fn cloud_ahead_while_running_waits_then_applies() {
        let base = m(&[("a", "1")]);
        let c = cloud("v2", &[("a", "3")]);
        let mut f = facts(&base, Some("v1"), &base, Some(&c));
        f.game_running = true;
        assert_eq!(
            decide(&f),
            Decision::Waiting {
                reason: WaitReason::GameRunning
            }
        );
        f.game_running = false;
        assert_eq!(
            decide(&f),
            Decision::Download {
                version: "v2".into()
            }
        );
    }

    #[test]
    fn uploads_are_allowed_while_running_only_when_stable() {
        let base = m(&[("a", "1")]);
        let local = m(&[("a", "2")]);
        let c = cloud("v1", &[("a", "1")]);
        let mut f = facts(&base, Some("v1"), &local, Some(&c));
        f.game_running = true;
        assert_eq!(
            decide(&f),
            Decision::Upload,
            "a running game that stopped writing may upload (D90: the guard is on disk writes)"
        );
        f.local_stable = false;
        assert_eq!(
            decide(&f),
            Decision::Waiting {
                reason: WaitReason::Unstable
            }
        );
    }

    #[test]
    fn no_base_no_cloud_with_local_files_is_the_first_upload() {
        let empty = m(&[]);
        let local = m(&[("a", "1")]);
        assert_eq!(
            decide(&facts(&empty, None, &local, None)),
            Decision::FirstUpload
        );
        let c = CloudView {
            snapshot_version: None,
            files: m(&[]),
        };
        assert_eq!(
            decide(&facts(&empty, None, &local, Some(&c))),
            Decision::FirstUpload
        );
    }

    #[test]
    fn first_upload_waits_for_a_stable_local_set() {
        let empty = m(&[]);
        let local = m(&[("a", "1")]);
        let mut f = facts(&empty, None, &local, None);
        f.local_stable = false;
        assert_eq!(
            decide(&f),
            Decision::Waiting {
                reason: WaitReason::Unstable
            },
            "a first upload is gated on stability exactly like an ordinary upload"
        );
        f.local_stable = true;
        assert_eq!(decide(&f), Decision::FirstUpload);
    }

    #[test]
    fn no_base_cloud_only_downloads() {
        let empty = m(&[]);
        let c = cloud("v5", &[("a", "1")]);
        assert_eq!(
            decide(&facts(&empty, None, &empty, Some(&c))),
            Decision::Download {
                version: "v5".into()
            }
        );
    }

    #[test]
    fn first_sync_with_both_sides_is_a_conflict() {
        let empty = m(&[]);
        let local = m(&[("a", "1")]);
        let c = cloud("v5", &[("a", "9")]);
        assert_eq!(
            decide(&facts(&empty, None, &local, Some(&c))),
            Decision::Conflict {
                cloud_version: "v5".into()
            }
        );
        // ... unless the local files are exactly what the cloud has: then adopt the cloud as base.
        let same = cloud("v5", &[("a", "1")]);
        assert_eq!(
            decide(&facts(&empty, None, &local, Some(&same))),
            Decision::UpToDate
        );
    }

    #[test]
    fn nothing_anywhere_is_up_to_date() {
        let empty = m(&[]);
        assert_eq!(
            decide(&facts(&empty, None, &empty, None)),
            Decision::UpToDate
        );
    }

    #[test]
    fn cloud_gone_with_a_base_reuploads() {
        // A base exists (this device has synced before) but the cloud
        // side now reports nothing at all: the snapshot was deleted, or
        // the reference to it is gone. Local is untouched since the base
        // was recorded. This must not read as UpToDate: nothing durable
        // exists anywhere but here, so it needs to go back up.
        let base = m(&[("a", "1")]);
        let mut f = facts(&base, Some("v1"), &base, None);
        assert_eq!(decide(&f), Decision::FirstUpload);
        f.local_stable = false;
        assert_eq!(
            decide(&f),
            Decision::Waiting {
                reason: WaitReason::Unstable
            }
        );
        f.local_stable = true;

        // Same outcome when `cloud` is `Some` but carries no version yet
        // (an empty/uninitialised snapshot record rather than a missing
        // one).
        let c = CloudView {
            snapshot_version: None,
            files: m(&[]),
        };
        f.cloud = Some(&c);
        assert_eq!(decide(&f), Decision::FirstUpload);

        // The base itself is never consulted by `decide` beyond comparison;
        // nothing about this path implies it should be cleared. (`decide`
        // is pure and does not mutate `f.base`; the caller keeps it.)
        assert_eq!(f.base, &base);
    }
}
