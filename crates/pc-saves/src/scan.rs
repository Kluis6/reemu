//! Scans a manifest entry's file templates on this machine into hashed
//! files, records what was left out and why, and builds the `snapshot.json`
//! document the server stores (spec D93, D95, D99).

use crate::manifest::ManifestEntry;
use crate::placeholders::{expand, rule_applies, stored_path, Os, Roots};
use crate::Error;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Extensions that are never a save: the scanner leaves them out of an
/// upload, and the restorer refuses a snapshot naming one (ruling R-C26).
/// Lowercase, compared against a lowercased path.
pub const DENIED_EXTENSIONS: &[&str] =
    &[".exe", ".dll", ".so", ".bat", ".cmd", ".ps1", ".sh", ".msi"];

/// The server refuses a snapshot document with more than 5000 files or more
/// than 5000 excluded entries outright (spec D99); mirrored here so a scan
/// never even offers an upload the server would reject.
const MAX_FILES: usize = 5000;
const MAX_EXCLUDED: usize = 5000;

/// Directories the restorer creates for moved-aside files (`.alvanista-trash`,
/// `.alvanista-conflict-<stamp>`); the scan never descends into them.
pub const ASIDE_PREFIX: &str = ".alvanista-";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocalFile {
    pub stored: String,
    pub local: PathBuf,
    pub size: u64,
    pub mtime: DateTime<Utc>,
    pub hash: String,
}

/// (size, mtime as unix nanoseconds) to hash, keyed by stored path. Rehashing
/// a 300 MB save on every pulse is what this avoids (spec NFR-2).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HashCache(pub BTreeMap<String, (u64, i64, String)>);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Excluded {
    pub path: String,
    pub reason: String,
}

pub struct ScanOptions {
    pub include_config: bool,
    pub set_max_bytes: u64,
    pub store: String,
}

#[derive(Debug, Default)]
pub struct Scan {
    pub files: Vec<LocalFile>,
    pub excluded: Vec<Excluded>,
    /// Existing directories to put a watcher on, each with whether the watch
    /// is recursive (ruling R-C33): a template naming a directory watches
    /// that directory and everything below it; a template naming a single
    /// file watches only its parent, not recursively, so a save that lives
    /// directly in Documents never puts a recursive watch on the whole of
    /// Documents. A folder both kinds of template name is watched
    /// recursively.
    pub roots_watched: Vec<(PathBuf, bool)>,
    pub too_large: bool,
    pub total_bytes: u64,
}

/// Streams the file through SHA-256 rather than reading it whole, so a large
/// save does not have to fit in memory at once.
pub fn hash_file(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

fn mtime_of(md: &std::fs::Metadata) -> DateTime<Utc> {
    md.modified()
        .ok()
        .map(DateTime::<Utc>::from)
        .unwrap_or_else(Utc::now)
}

/// Expands a pattern's wildcard segments against the filesystem, staying
/// under `root`. Segments without glob characters are joined directly.
fn glob_dirs(pattern: &str, root: &Path) -> Vec<PathBuf> {
    let root_str = root.to_string_lossy().replace('\\', "/");
    let rel = pattern.strip_prefix(root_str.as_str()).unwrap_or(pattern);
    let mut candidates = vec![root.to_path_buf()];
    for seg in rel.split('/').filter(|s| !s.is_empty()) {
        let mut next = Vec::new();
        if seg.contains('*') || seg.contains('?') || seg.contains('[') {
            let matcher = match globset::GlobBuilder::new(seg)
                .literal_separator(true)
                .build()
            {
                Ok(g) => g.compile_matcher(),
                Err(_) => return Vec::new(),
            };
            for c in &candidates {
                if let Ok(rd) = std::fs::read_dir(c) {
                    for e in rd.flatten() {
                        let name = e.file_name().to_string_lossy().into_owned();
                        if matcher.is_match(&name) {
                            next.push(e.path());
                        }
                    }
                }
            }
        } else {
            for c in &candidates {
                next.push(c.join(seg));
            }
        }
        candidates = next;
    }
    candidates.into_iter().filter(|p| p.exists()).collect()
}

/// Walks every applicable template, hashes what it names, and records what
/// was left out and why. Never follows a symlink, file or directory, found
/// under a template root (Plan Review Focus 2), and never leaves a
/// template's own root.
pub fn scan_game(
    entry: &ManifestEntry,
    roots: &Roots,
    opts: &ScanOptions,
    cache: &mut HashCache,
) -> Result<Scan, Error> {
    let mut out = Scan::default();
    let mut seen_local: BTreeSet<PathBuf> = BTreeSet::new();
    let mut watched: BTreeMap<PathBuf, bool> = BTreeMap::new();

    for (template, rule) in &entry.files {
        let is_save = rule.tags.iter().any(|t| t == "save");
        let is_config = rule.tags.iter().any(|t| t == "config");
        // A rule tagged only "config" is not a candidate at all unless the
        // caller opted in; it is simply not looked at this scan; the same
        // treatment a template for another OS gets below.
        if !(is_save || (is_config && opts.include_config)) {
            continue;
        }
        if !rule_applies(&rule.when, roots.os, &opts.store) {
            continue;
        }
        let Some(exp) = expand(template, roots) else {
            continue;
        };
        for matched in glob_dirs(&exp.pattern, &exp.root) {
            let md = match std::fs::symlink_metadata(&matched) {
                Ok(m) => m,
                Err(e) => {
                    let path = stored_path(template, &matched, &matched, roots)
                        .unwrap_or_else(|_| template.clone());
                    tracing::warn!(template = %template, error = %e, "saves.scan.unreadable");
                    out.excluded.push(Excluded {
                        path,
                        reason: "unreadable".into(),
                    });
                    continue;
                }
            };
            if md.file_type().is_symlink() {
                // Excluded paths travel in the snapshot document, so they are
                // always the stored form, never a local absolute path.
                out.excluded.push(Excluded {
                    path: stored_path(template, &matched, &matched, roots)
                        .unwrap_or_else(|_| template.clone()),
                    reason: "symlink".into(),
                });
                continue;
            }
            let (dir, files): (PathBuf, Vec<PathBuf>) = if md.is_dir() {
                watched.insert(matched.clone(), true);
                let mut found = Vec::new();
                // The restorer parks moved-aside files in `.alvanista-trash/`
                // and `.alvanista-conflict-<stamp>/` under the game's root
                // (spec D102); those folders are never scanned, or every file
                // put aside would come back as a save on the next pulse.
                let walker = walkdir::WalkDir::new(&matched)
                    .follow_links(false)
                    .into_iter()
                    .filter_entry(|e| {
                        e.depth() == 0 || !e.file_name().to_string_lossy().starts_with(ASIDE_PREFIX)
                    });
                for entry_result in walker {
                    match entry_result {
                        Ok(e) => {
                            let ft = e.file_type();
                            if ft.is_symlink() {
                                out.excluded.push(Excluded {
                                    path: stored_path(template, &matched, e.path(), roots)
                                        .unwrap_or_else(|_| template.clone()),
                                    reason: "symlink".into(),
                                });
                                continue;
                            }
                            if ft.is_file() {
                                found.push(e.path().to_path_buf());
                            }
                        }
                        Err(e) => {
                            // A directory walkdir cannot read (permissions,
                            // vanished mid-walk, a broken reparse point) must
                            // still surface, not disappear silently.
                            let path = e
                                .path()
                                .and_then(|p| stored_path(template, &matched, p, roots).ok())
                                .unwrap_or_else(|| template.clone());
                            tracing::warn!(template = %template, error = %e, "saves.scan.unreadable");
                            out.excluded.push(Excluded {
                                path,
                                reason: "unreadable".into(),
                            });
                        }
                    }
                }
                (matched.clone(), found)
            } else {
                // The template's own tail already names this file, so the
                // matched path itself is the D95 boundary; the file sits
                // zero components below it.
                if let Some(parent) = matched.parent() {
                    watched.entry(parent.to_path_buf()).or_insert(false);
                }
                (matched.clone(), vec![matched.clone()])
            };
            for local in files {
                if !seen_local.insert(local.clone()) {
                    continue;
                }
                let lower = local.to_string_lossy().to_ascii_lowercase();
                if DENIED_EXTENSIONS.iter().any(|ext| lower.ends_with(*ext)) {
                    out.excluded.push(Excluded {
                        path: stored_path(template, &dir, &local, roots)
                            .unwrap_or_else(|_| template.clone()),
                        reason: "denied_extension".into(),
                    });
                    continue;
                }
                // `.alvtmp` is the restorer's own tmp sibling (see
                // `restore::write_atomic`); one left by an interrupted
                // restore is never a save.
                if lower.ends_with(".tmp") || lower.ends_with(".alvtmp") {
                    continue;
                }
                let stored = match stored_path(template, &dir, &local, roots) {
                    Ok(s) => s,
                    Err(_) => {
                        out.excluded.push(Excluded {
                            path: template.clone(),
                            reason: "unreadable".into(),
                        });
                        continue;
                    }
                };
                let Ok(fmd) = std::fs::metadata(&local) else {
                    out.excluded.push(Excluded {
                        path: stored,
                        reason: "unreadable".into(),
                    });
                    continue;
                };
                let size = fmd.len();
                let mtime = mtime_of(&fmd);
                let mtime_ns = mtime.timestamp_nanos_opt().unwrap_or(0);
                let hash = match cache.0.get(&stored) {
                    Some((s, t, h)) if *s == size && *t == mtime_ns => h.clone(),
                    _ => match hash_file(&local) {
                        Ok(h) => h,
                        Err(_) => {
                            out.excluded.push(Excluded {
                                path: stored,
                                reason: "unreadable".into(),
                            });
                            continue;
                        }
                    },
                };
                cache
                    .0
                    .insert(stored.clone(), (size, mtime_ns, hash.clone()));
                out.total_bytes += size;
                out.files.push(LocalFile {
                    stored,
                    local,
                    size,
                    mtime,
                    hash,
                });
            }
        }
    }

    out.roots_watched = watched.into_iter().collect();

    // A file over the ceiling makes the total exceed it too, since its own
    // size counts towards the sum; the size check is belt and braces for a
    // ceiling of zero.
    let over_bytes = out.total_bytes > opts.set_max_bytes
        || out.files.iter().any(|f| f.size > opts.set_max_bytes);
    // Mirrors the server's own per-snapshot file-count ceiling (spec D99):
    // a set this large cannot be uploaded at all, regardless of its bytes.
    let over_count = out.files.len() > MAX_FILES;
    if over_bytes || over_count {
        out.too_large = true;
        let mut by_size: Vec<LocalFile> = std::mem::take(&mut out.files);
        by_size.sort_by_key(|f| std::cmp::Reverse(f.size));
        for f in by_size {
            out.excluded.push(Excluded {
                path: f.stored,
                reason: "too_large".into(),
            });
        }
    }

    // The server also refuses more than 5000 excluded entries in one
    // document (spec D99); cap locally so a pathological scan can never
    // build a snapshot the server would reject on this axis either.
    out.excluded.truncate(MAX_EXCLUDED);

    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Detected {
    pub store: String,
    pub os: String,
    pub device_label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SnapshotFile {
    pub path: String,
    pub hash: String,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtime: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SnapshotDoc {
    pub v: u32,
    pub key: String,
    pub title: String,
    pub manifest_rev: String,
    pub detected: Detected,
    pub created_at: DateTime<Utc>,
    pub files: Vec<SnapshotFile>,
    pub total_bytes: u64,
    pub excluded: Vec<Excluded>,
}

/// The `detected.os` label the server expects: `windows`, `linux` or
/// `linux-proton`.
pub fn os_label(os: Os) -> &'static str {
    match os {
        Os::Windows => "windows",
        Os::Linux => "linux",
        Os::Proton => "linux-proton",
    }
}

/// Turns a completed scan into the wire document. Every excluded entry
/// travels; the server already knows the closed vocabulary of reasons.
pub fn build_snapshot(
    key: &str,
    title: &str,
    manifest_rev: &str,
    detected: Detected,
    scan: &Scan,
    now: DateTime<Utc>,
) -> SnapshotDoc {
    let mut files: Vec<SnapshotFile> = scan
        .files
        .iter()
        .map(|f| SnapshotFile {
            path: f.stored.clone(),
            hash: f.hash.clone(),
            size: f.size,
            mtime: Some(f.mtime),
            save_id: None,
            version_id: None,
        })
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let total_bytes = files.iter().map(|f| f.size).sum();
    SnapshotDoc {
        v: 1,
        key: key.to_string(),
        // The server's game-key column caps the key, not the title; still
        // keep the title well under the 4 KiB `detected` budget's cousin
        // limits by not letting a runaway title dominate the document.
        title: title.chars().take(200).collect(),
        manifest_rev: manifest_rev.to_string(),
        detected,
        created_at: now,
        total_bytes,
        files,
        excluded: scan.excluded.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{FileRule, ManifestEntry, When};
    use crate::placeholders::{Os, Roots};
    use std::collections::BTreeMap;
    use std::fs;
    use tempfile::TempDir;

    fn roots(d: &TempDir) -> Roots {
        let mut r =
            Roots::windows_native(d.path().join("game"), Some("1".into()), Some("7656".into()));
        r.win_documents = d.path().join("Documents");
        r.win_app_data = d.path().join("Roaming");
        r.os = Os::Windows;
        r
    }

    fn rule(tags: &[&str]) -> FileRule {
        FileRule {
            tags: tags.iter().map(|s| s.to_string()).collect(),
            when: vec![When {
                os: Some("windows".into()),
                store: None,
            }],
        }
    }

    fn entry(d: &TempDir) -> ManifestEntry {
        let mut files = BTreeMap::new();
        files.insert("<winDocuments>/Studio/Game".into(), rule(&["save"]));
        files.insert(
            "<winAppData>/Studio/Game/settings.ini".into(),
            rule(&["config"]),
        );
        files.insert(
            "<winDocuments>/Studio/Game/<storeUserId>/cloud".into(),
            rule(&["save"]),
        );
        fs::create_dir_all(d.path().join("Documents/Studio/Game/slots")).unwrap();
        fs::write(d.path().join("Documents/Studio/Game/slots/a.sav"), b"aaaa").unwrap();
        fs::write(d.path().join("Documents/Studio/Game/b.sav"), b"bb").unwrap();
        fs::write(d.path().join("Documents/Studio/Game/game.exe"), b"MZ").unwrap();
        fs::create_dir_all(d.path().join("Documents/Studio/Game/7656/cloud")).unwrap();
        fs::write(
            d.path().join("Documents/Studio/Game/7656/cloud/c.sav"),
            b"c",
        )
        .unwrap();
        fs::create_dir_all(d.path().join("Roaming/Studio/Game")).unwrap();
        fs::write(d.path().join("Roaming/Studio/Game/settings.ini"), b"[x]").unwrap();
        ManifestEntry {
            files,
            ..Default::default()
        }
    }

    #[test]
    fn scans_save_templates_only_by_default_and_stores_d95_paths() {
        let d = TempDir::new().unwrap();
        let e = entry(&d);
        let mut cache = HashCache::default();
        let s = scan_game(
            &e,
            &roots(&d),
            &ScanOptions {
                include_config: false,
                set_max_bytes: 1 << 20,
                store: "steam".into(),
            },
            &mut cache,
        )
        .unwrap();
        let mut stored: Vec<&str> = s.files.iter().map(|f| f.stored.as_str()).collect();
        stored.sort();
        assert_eq!(
            stored,
            vec![
                "<winDocuments>/Studio/Game/7656/cloud/c.sav",
                "<winDocuments>/Studio/Game/b.sav",
                "<winDocuments>/Studio/Game/slots/a.sav",
            ]
        );
        assert!(s
            .excluded
            .iter()
            .any(|x| x.path.ends_with("game.exe") && x.reason == "denied_extension"));
        assert_eq!(s.total_bytes, 7);
        assert!(!s.too_large);
        assert!(s.roots_watched.iter().any(|(p, recursive)| *recursive
            && (p.ends_with("Documents/Studio/Game") || p.ends_with("Documents\\Studio\\Game"))));
        // The cloud subfolder is inside the first template's tree: no duplicate.
        assert_eq!(s.files.len(), 3);
    }

    #[test]
    fn config_is_opt_in() {
        let d = TempDir::new().unwrap();
        let e = entry(&d);
        let mut cache = HashCache::default();
        let s = scan_game(
            &e,
            &roots(&d),
            &ScanOptions {
                include_config: true,
                set_max_bytes: 1 << 20,
                store: "steam".into(),
            },
            &mut cache,
        )
        .unwrap();
        assert!(s
            .files
            .iter()
            .any(|f| f.stored == "<winAppData>/Studio/Game/settings.ini"));
    }

    #[test]
    fn hash_cache_skips_unchanged_files_and_notices_changes() {
        let d = TempDir::new().unwrap();
        let e = entry(&d);
        let mut cache = HashCache::default();
        let first = scan_game(
            &e,
            &roots(&d),
            &ScanOptions {
                include_config: false,
                set_max_bytes: 1 << 20,
                store: "steam".into(),
            },
            &mut cache,
        )
        .unwrap();
        let a = first
            .files
            .iter()
            .find(|f| f.stored.ends_with("a.sav"))
            .unwrap()
            .clone();
        assert_eq!(a.hash, hash_file(&a.local).unwrap());
        // Poison the cache entry; an unchanged (size, mtime) must reuse it.
        cache.0.get_mut(&a.stored).unwrap().2 = "cached".into();
        let second = scan_game(
            &e,
            &roots(&d),
            &ScanOptions {
                include_config: false,
                set_max_bytes: 1 << 20,
                store: "steam".into(),
            },
            &mut cache,
        )
        .unwrap();
        assert_eq!(
            second
                .files
                .iter()
                .find(|f| f.stored.ends_with("a.sav"))
                .unwrap()
                .hash,
            "cached"
        );
        // A changed file (different size) is rehashed.
        fs::write(&a.local, b"aaaaaaaa").unwrap();
        let third = scan_game(
            &e,
            &roots(&d),
            &ScanOptions {
                include_config: false,
                set_max_bytes: 1 << 20,
                store: "steam".into(),
            },
            &mut cache,
        )
        .unwrap();
        assert_eq!(
            third
                .files
                .iter()
                .find(|f| f.stored.ends_with("a.sav"))
                .unwrap()
                .hash,
            hash_file(&a.local).unwrap()
        );
    }

    #[test]
    fn the_set_ceiling_marks_the_game_too_large_and_lists_the_biggest_files() {
        let d = TempDir::new().unwrap();
        let e = entry(&d);
        let mut cache = HashCache::default();
        let s = scan_game(
            &e,
            &roots(&d),
            &ScanOptions {
                include_config: false,
                set_max_bytes: 5,
                store: "steam".into(),
            },
            &mut cache,
        )
        .unwrap();
        assert!(s.too_large);
        assert_eq!(
            s.excluded
                .iter()
                .filter(|x| x.reason == "too_large")
                .count(),
            3,
            "every file is listed as excluded when the set is over the ceiling"
        );
        assert!(
            s.files.is_empty(),
            "nothing is offered for upload from a set over the ceiling"
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_skipped_on_scan() {
        let d = TempDir::new().unwrap();
        let e = entry(&d);
        let outside = d.path().join("outside.sav");
        fs::write(&outside, b"secret").unwrap();
        std::os::unix::fs::symlink(&outside, d.path().join("Documents/Studio/Game/link.sav"))
            .unwrap();
        let mut cache = HashCache::default();
        let s = scan_game(
            &e,
            &roots(&d),
            &ScanOptions {
                include_config: false,
                set_max_bytes: 1 << 20,
                store: "steam".into(),
            },
            &mut cache,
        )
        .unwrap();
        assert!(s.files.iter().all(|f| !f.stored.ends_with("link.sav")));
        assert!(s
            .excluded
            .iter()
            .any(|x| x.path.ends_with("link.sav") && x.reason == "symlink"));
    }

    #[test]
    fn a_template_for_another_os_is_ignored() {
        let d = TempDir::new().unwrap();
        let mut e = entry(&d);
        e.files.insert(
            "<xdgConfig>/Studio/Game".into(),
            FileRule {
                tags: vec!["save".into()],
                when: vec![When {
                    os: Some("linux".into()),
                    store: None,
                }],
            },
        );
        let mut cache = HashCache::default();
        let s = scan_game(
            &e,
            &roots(&d),
            &ScanOptions {
                include_config: false,
                set_max_bytes: 1 << 20,
                store: "steam".into(),
            },
            &mut cache,
        )
        .unwrap();
        assert_eq!(s.files.len(), 3);
    }

    #[test]
    fn build_snapshot_mirrors_the_scan_and_sums_sizes() {
        let d = TempDir::new().unwrap();
        let e = entry(&d);
        let mut cache = HashCache::default();
        let s = scan_game(
            &e,
            &roots(&d),
            &ScanOptions {
                include_config: false,
                set_max_bytes: 1 << 20,
                store: "steam".into(),
            },
            &mut cache,
        )
        .unwrap();
        let now = chrono::Utc::now();
        let doc = build_snapshot(
            "steam:1",
            "Game",
            "rev1",
            Detected {
                store: "steam".into(),
                os: "windows".into(),
                device_label: "Golem".into(),
            },
            &s,
            now,
        );
        assert_eq!(doc.v, 1);
        assert_eq!(doc.files.len(), 3);
        assert_eq!(doc.total_bytes, 7);
        assert!(doc
            .files
            .iter()
            .all(|f| f.hash.len() == 64 && f.save_id.is_none()));
        assert_eq!(doc.excluded.len(), 1);
        let json = serde_json::to_string(&doc).unwrap();
        assert!(
            !json.contains("save_id"),
            "unset ids are omitted on the wire"
        );
    }

    #[test]
    fn more_than_five_thousand_files_is_too_large() {
        let d = TempDir::new().unwrap();
        let dir = d.path().join("Documents/Studio/Game");
        fs::create_dir_all(&dir).unwrap();
        for i in 0..(MAX_FILES + 1) {
            fs::write(dir.join(format!("s{i}.sav")), b"x").unwrap();
        }
        let mut files = BTreeMap::new();
        files.insert("<winDocuments>/Studio/Game".into(), rule(&["save"]));
        let e = ManifestEntry {
            files,
            ..Default::default()
        };
        let mut cache = HashCache::default();
        let s = scan_game(
            &e,
            &roots(&d),
            &ScanOptions {
                include_config: false,
                // Large enough that only the file-count ceiling, not the
                // byte ceiling, can be what trips too_large here.
                set_max_bytes: u64::MAX,
                store: "steam".into(),
            },
            &mut cache,
        )
        .unwrap();
        assert!(s.too_large);
        assert!(
            s.files.is_empty(),
            "nothing is offered for upload once the file count is over the ceiling"
        );
        assert!(s.excluded.len() <= MAX_EXCLUDED);
    }

    /// RAII: always lifts the deny ACE set up below, even if an assertion
    /// panics, so the TempDir's own cleanup can still delete the directory.
    #[cfg(windows)]
    struct AclGuard(std::path::PathBuf);

    #[cfg(windows)]
    impl Drop for AclGuard {
        fn drop(&mut self) {
            let _ = std::process::Command::new("icacls")
                .arg(&self.0)
                .arg("/reset")
                .status();
        }
    }

    /// There is no portable, dependency-free way to make a directory vanish
    /// mid-walk on Windows, so this denies "list folder" (the RD right) to
    /// Everyone (SID `*S-1-1-0`, so the test does not depend on the runner's
    /// account name) on a real subdirectory. `icacls` is a stock Windows
    /// tool; the deny ACE makes `walkdir`'s own `read_dir` on that
    /// subdirectory fail deterministically with access-denied, which is
    /// exactly the "walkdir yields an error entry" case being pinned here.
    #[cfg(windows)]
    #[test]
    fn a_walk_error_is_recorded_as_unreadable() {
        let d = TempDir::new().unwrap();
        let e = entry(&d);
        let locked = d.path().join("Documents/Studio/Game/locked");
        fs::create_dir_all(&locked).unwrap();
        fs::write(locked.join("x.sav"), b"x").unwrap();
        let status = std::process::Command::new("icacls")
            .arg(&locked)
            .arg("/deny")
            .arg("*S-1-1-0:(RD)")
            .status()
            .unwrap();
        assert!(status.success(), "icacls must succeed to set up this test");
        let _guard = AclGuard(locked.clone());
        let mut cache = HashCache::default();
        let s = scan_game(
            &e,
            &roots(&d),
            &ScanOptions {
                include_config: false,
                set_max_bytes: 1 << 20,
                store: "steam".into(),
            },
            &mut cache,
        )
        .unwrap();
        assert!(
            s.excluded.iter().any(|x| x.reason == "unreadable"),
            "a directory walkdir cannot read must be recorded, not silently dropped: {:?}",
            s.excluded
        );
    }

    /// Excluded entries travel in the snapshot document the server stores and
    /// the site lists, so they carry the stored form, never a local absolute
    /// path with the machine's user name in it.
    #[test]
    fn excluded_paths_are_stored_paths_not_local_paths() {
        let d = TempDir::new().unwrap();
        let e = entry(&d);
        let mut cache = HashCache::default();
        let s = scan_game(
            &e,
            &roots(&d),
            &ScanOptions {
                include_config: false,
                set_max_bytes: 1 << 20,
                store: "steam".into(),
            },
            &mut cache,
        )
        .unwrap();
        assert!(
            s.excluded
                .iter()
                .any(|x| x.path == "<winDocuments>/Studio/Game/game.exe"
                    && x.reason == "denied_extension"),
            "the denied executable is listed by its stored path: {:?}",
            s.excluded
        );
        for x in &s.excluded {
            assert!(
                !x.path.contains('\\') && !x.path.contains(':') && x.path.starts_with('<'),
                "excluded path leaks a local path: {}",
                x.path
            );
        }
    }

    /// Ruling R-C33: a directory template is watched recursively, a
    /// single-file template only through its parent, not recursively.
    #[test]
    fn a_file_template_watches_its_parent_without_recursion() {
        let d = TempDir::new().unwrap();
        let e = entry(&d);
        let mut cache = HashCache::default();
        let s = scan_game(
            &e,
            &roots(&d),
            &ScanOptions {
                include_config: true,
                set_max_bytes: 1 << 20,
                store: "steam".into(),
            },
            &mut cache,
        )
        .unwrap();
        let watched: BTreeMap<PathBuf, bool> = s.roots_watched.iter().cloned().collect();
        assert_eq!(
            watched.get(&d.path().join("Documents/Studio/Game")),
            Some(&true),
            "the directory template: {watched:?}"
        );
        assert_eq!(
            watched.get(&d.path().join("Roaming/Studio/Game")),
            Some(&false),
            "the settings.ini template names one file: {watched:?}"
        );
    }

    /// A restore interrupted between its tmp write and its rename leaves an
    /// `.alvtmp` sibling behind; it is never a save.
    #[test]
    fn alvtmp_leftovers_are_not_scanned() {
        let d = TempDir::new().unwrap();
        let e = entry(&d);
        fs::write(d.path().join("Documents/Studio/Game/b.sav.alvtmp"), b"half").unwrap();
        fs::write(
            d.path().join("Documents/Studio/Game/slots/x.ALVTMP"),
            b"half",
        )
        .unwrap();
        let mut cache = HashCache::default();
        let s = scan_game(
            &e,
            &roots(&d),
            &ScanOptions {
                include_config: false,
                set_max_bytes: 1 << 20,
                store: "steam".into(),
            },
            &mut cache,
        )
        .unwrap();
        assert!(
            s.files
                .iter()
                .all(|f| !f.stored.to_ascii_lowercase().ends_with(".alvtmp")),
            "{:?}",
            s.files.iter().map(|f| &f.stored).collect::<Vec<_>>()
        );
        assert_eq!(s.files.len(), 3);
    }

    /// What the restorer parks aside must never come back as a save.
    #[test]
    fn aside_folders_are_never_scanned() {
        let d = TempDir::new().unwrap();
        let e = entry(&d);
        fs::create_dir_all(
            d.path()
                .join("Documents/Studio/Game/.alvanista-trash/slots"),
        )
        .unwrap();
        fs::write(
            d.path()
                .join("Documents/Studio/Game/.alvanista-trash/slots/old.sav"),
            b"old",
        )
        .unwrap();
        fs::create_dir_all(
            d.path()
                .join("Documents/Studio/Game/.alvanista-conflict-20260929-0100"),
        )
        .unwrap();
        fs::write(
            d.path()
                .join("Documents/Studio/Game/.alvanista-conflict-20260929-0100/b.sav"),
            b"mine",
        )
        .unwrap();
        let mut cache = HashCache::default();
        let s = scan_game(
            &e,
            &roots(&d),
            &ScanOptions {
                include_config: false,
                set_max_bytes: 1 << 20,
                store: "steam".into(),
            },
            &mut cache,
        )
        .unwrap();
        assert!(
            s.files.iter().all(|f| !f.stored.contains(".alvanista-")),
            "aside folders leaked into the scan: {:?}",
            s.files.iter().map(|f| &f.stored).collect::<Vec<_>>()
        );
        assert_eq!(s.files.len(), 3, "the three real saves are still found");
    }
}
