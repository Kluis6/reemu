//! Local sync state persistence: one JSON file per game key under
//! `app_data/saves/state/`, written tmp-then-rename so a crash mid-write
//! never corrupts a good base (spec D102).

use crate::scan::HashCache;
use crate::Error;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Conflict {
    pub cloud_version: String,
    pub local_snapshot_version: Option<String>,
    pub since: DateTime<Utc>,
    /// When the cloud side of the conflict was written: the listing's
    /// `server_created_at` for `cloud_version`, captured when the conflict
    /// was raised, before the local side went up and moved the head (R-C32).
    #[serde(default)]
    pub cloud_at: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GameState {
    pub key: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub include_config: bool,
    #[serde(default)]
    pub manifest_name: String,
    /// A "no match" resolved by hand: the manifest entry name chosen by the
    /// user when auto-detection could not pick one.
    #[serde(default)]
    pub manual_pick: Option<String>,
    /// Stored path to hash of the last snapshot applied to, or uploaded
    /// from, this device.
    #[serde(default)]
    pub base: BTreeMap<String, String>,
    #[serde(default)]
    pub base_snapshot_version: Option<String>,
    #[serde(default)]
    pub cache: HashCache,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub conflict: Option<Conflict>,
    /// A fingerprint of the local set (stored path and hash of every file)
    /// whose batch the server refused as malformed (400, 413, 422). While the
    /// set still has this fingerprint no upload is attempted; any change to
    /// it lifts the park (ruling R-C27).
    #[serde(default)]
    pub parked_set: Option<String>,
}

impl Default for GameState {
    fn default() -> Self {
        GameState {
            key: String::new(),
            enabled: true,
            include_config: false,
            manifest_name: String::new(),
            manual_pick: None,
            base: BTreeMap::new(),
            base_snapshot_version: None,
            cache: HashCache::default(),
            last_error: None,
            conflict: None,
            parked_set: None,
        }
    }
}

const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";

/// Appends the `_XX` escape for one byte, in uppercase hex.
fn push_byte_escape(out: &mut String, byte: u8) {
    out.push('_');
    out.push(HEX_DIGITS[(byte >> 4) as usize] as char);
    out.push(HEX_DIGITS[(byte & 0x0F) as usize] as char);
}

/// Maps a game key to a filesystem-safe, injective file name. Characters in
/// `[A-Za-z0-9-]` pass through unchanged; every other character (`.`, `_`,
/// `:`, any non-ASCII code point, and so on) is escaped as `_` followed by
/// the uppercase hex of each of its UTF-8 bytes: `:` becomes `_3A`, `_`
/// becomes `_5F`, and an accented `e` becomes `_C3_A9`. The passthrough set
/// excludes `_` itself, so an escape can never be confused with a literal
/// run: `key_from_file_name` reverses this exactly.
pub fn key_file_name(key: &str) -> String {
    let mut out = String::with_capacity(key.len() + 5);
    let mut buf = [0u8; 4];
    for c in key.chars() {
        if c.is_ascii_alphanumeric() || c == '-' {
            out.push(c);
        } else {
            for &b in c.encode_utf8(&mut buf).as_bytes() {
                push_byte_escape(&mut out, b);
            }
        }
    }
    out.push_str(".json");
    out
}

/// Reverses `key_file_name`. Returns `None` for anything that is not a
/// well-formed encoded name: a missing `.json` suffix, a dangling `_`,
/// non-hex digits following one, or decoded bytes that are not valid UTF-8.
pub fn key_from_file_name(name: &str) -> Option<String> {
    let stem = name.strip_suffix(".json")?;
    let mut bytes = Vec::with_capacity(stem.len());
    let mut chars = stem.chars();
    while let Some(c) = chars.next() {
        if c == '_' {
            let hi = chars.next()?.to_digit(16)?;
            let lo = chars.next()?.to_digit(16)?;
            bytes.push(((hi << 4) | lo) as u8);
        } else if c.is_ascii_alphanumeric() || c == '-' {
            bytes.push(c as u8);
        } else {
            return None;
        }
    }
    String::from_utf8(bytes).ok()
}

/// One JSON file per game under `app_data/saves/state/`.
pub struct StateStore {
    dir: PathBuf,
}

impl StateStore {
    pub fn new(dir: PathBuf) -> StateStore {
        StateStore { dir }
    }

    /// Reads the state for `key`. A missing file is `Ok(None)`. A corrupt
    /// one is moved aside to `<name>.corrupt-<unix seconds>` in the same
    /// directory before answering `Ok(None)`, so a later `save` writes a
    /// fresh file instead of silently landing on top of the only copy of
    /// whatever was there, and the moved-aside bytes stay around to
    /// inspect.
    pub fn load(&self, key: &str) -> Result<Option<GameState>, Error> {
        let path = self.dir.join(key_file_name(key));
        match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<GameState>(&bytes) {
                Ok(state) => Ok(Some(state)),
                Err(e) => {
                    let ts = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    // Never land on an earlier aside file from the same
                    // second: pick the first free suffix instead.
                    let mut aside = path.with_extension(format!("json.corrupt-{ts}"));
                    let mut n = 1;
                    while aside.exists() {
                        n += 1;
                        aside = path.with_extension(format!("json.corrupt-{ts}-{n}"));
                    }
                    match std::fs::rename(&path, &aside) {
                        Ok(()) => {
                            tracing::warn!(
                                path = %path.display(),
                                moved_to = %aside.display(),
                                error = %e,
                                "companion.saves.state_corrupt"
                            );
                        }
                        Err(rename_err) => {
                            // Best effort: still answer `None` for this read
                            // even when the aside-move itself could not go
                            // through (permissions, and so on).
                            tracing::warn!(
                                path = %path.display(),
                                error = %e,
                                rename_error = %rename_err,
                                "companion.saves.state_corrupt_rename_failed"
                            );
                        }
                    }
                    Ok(None)
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Writes `s` to a `.tmp` sibling then renames it over the final path,
    /// so readers only ever see a whole file, never a partial one.
    pub fn save(&self, s: &GameState) -> Result<(), Error> {
        std::fs::create_dir_all(&self.dir)?;
        let final_path = self.dir.join(key_file_name(&s.key));
        let tmp_path = final_path.with_extension("json.tmp");
        {
            let mut f = std::fs::File::create(&tmp_path)?;
            serde_json::to_writer_pretty(&mut f, s)?;
            std::io::Write::flush(&mut f)?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp_path, &final_path)?;
        Ok(())
    }

    /// Lists every readable, non-corrupt state file. A corrupt file is
    /// skipped rather than failing the whole listing; unlike `load`, a plain
    /// listing does not move it aside. The key comes from each file's own
    /// JSON body, not from its file name, so `key_from_file_name` is not
    /// needed here.
    pub fn list(&self) -> Result<Vec<GameState>, Error> {
        let mut out = Vec::new();
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(rd) => rd,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
            Err(e) => return Err(e.into()),
        };
        for entry in entries.flatten() {
            if entry.path().extension().and_then(|x| x.to_str()) != Some("json") {
                continue;
            }
            if let Ok(bytes) = std::fs::read(entry.path()) {
                if let Ok(state) = serde_json::from_slice::<GameState>(&bytes) {
                    out.push(state);
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn key_file_names_are_filesystem_safe() {
        assert_eq!(key_file_name("steam:1091500"), "steam_3A1091500.json");
        assert_eq!(
            key_file_name("title:baldurs-gate-3"),
            "title_3Abaldurs-gate-3.json"
        );
    }

    #[test]
    fn key_file_name_is_injective_and_round_trips() {
        let keys = [
            "steam:1",
            "steam_1",
            "title:ドラゴンクエスト",
            "title:ゼルダの伝説",
        ];
        let names: Vec<String> = keys.iter().map(|k| key_file_name(k)).collect();
        for i in 0..names.len() {
            for j in 0..names.len() {
                if i != j {
                    assert_ne!(
                        names[i], names[j],
                        "{:?} and {:?} collided on {:?}",
                        keys[i], keys[j], names[i]
                    );
                }
            }
        }
        for (k, name) in keys.iter().zip(names.iter()) {
            assert_eq!(key_from_file_name(name).as_deref(), Some(*k));
        }
    }

    #[test]
    fn save_then_load_round_trips_and_lists() {
        let d = TempDir::new().unwrap();
        let store = StateStore::new(d.path().join("state"));
        assert!(store.load("steam:1").unwrap().is_none());
        let mut s = GameState {
            key: "steam:1".into(),
            enabled: true,
            manifest_name: "G".into(),
            ..Default::default()
        };
        s.base.insert("<base>/a.sav".into(), "h".into());
        store.save(&s).unwrap();
        assert_eq!(store.load("steam:1").unwrap().unwrap(), s);
        assert_eq!(store.list().unwrap().len(), 1);
        // A half-written file never replaces a good one: the write goes to tmp first.
        assert!(!d.path().join("state/steam_3A1.json.tmp").exists());
    }

    #[test]
    fn a_corrupt_state_file_reads_as_absent_not_as_a_panic() {
        let d = TempDir::new().unwrap();
        let store = StateStore::new(d.path().join("state"));
        std::fs::create_dir_all(d.path().join("state")).unwrap();
        let original = d.path().join("state/steam_3A1.json");
        std::fs::write(&original, b"{ nope").unwrap();
        assert!(store.load("steam:1").unwrap().is_none());
        assert!(
            !original.exists(),
            "the corrupt file must be moved aside, not left for a later save to land on"
        );
        let moved: Vec<_> = std::fs::read_dir(d.path().join("state"))
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("steam_3A1.json.corrupt-"))
            })
            .collect();
        assert_eq!(
            moved.len(),
            1,
            "exactly one aside file, named after the original plus a timestamp"
        );
        assert_eq!(std::fs::read(&moved[0]).unwrap(), b"{ nope");
    }
}
