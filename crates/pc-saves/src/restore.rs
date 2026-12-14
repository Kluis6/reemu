//! Restore of a cloud snapshot onto the local filesystem (spec D102, NFR-1).
//!
//! `fetch_snapshot_files` pulls every blob the snapshot names and checks it
//! against the hash and size the snapshot carries; `apply` then lands the
//! verified bytes on disk. Every write goes tmp file, fsync, rename over the
//! target, in the same directory as the target so the rename stays on one
//! volume; a target that is already read-only has that flag cleared first,
//! since a bare rename over a read-only file fails on Windows (R-C17 #2).
//! Nothing is ever deleted and nothing unsynced is ever overwritten: a file
//! the snapshot no longer wants moves to a `.alvanista-trash/<stamp>/` folder
//! stamped per apply (R-C29); in `ApplyMode::ConflictKeepCloud` every file
//! `current_local` names is backed up to a `.alvanista-conflict-<stamp>/`
//! folder before the cloud bytes land; and in both modes a target whose bytes
//! on disk are not the ones the caller expected (`expected`, the base) is
//! moved into that same conflict folder before it is replaced (R-C25), each
//! file keeping its path relative to one root (R-C17 #1). That root is
//! computed separately per placeholder a snapshot's files use
//! (`<winDocuments>`, `<winAppData>`, ...), clamped so
//! it never climbs above that placeholder's own resolved root and is never
//! an empty (CWD-relative) path (R-C20): a game spanning two placeholders
//! gets two independent aside trees, not one shared ancestor. Two applies
//! inside the same minute get distinct folders (`<stamp>`, `<stamp>-2`,
//! ..., capped at `<stamp>-999`) rather than one clobbering the other
//! (R-C17 #3). A failure partway through the write phase restores
//! every file it had already replaced (and any conflict backup already
//! made) before returning the error, so the caller's base never advances on
//! a failed restore; a failure to move an already-superseded extraneous
//! file aside, after the restore itself has succeeded, never fails the call
//! (R-C17 #4) - it is logged and listed in `ApplyReport.left_in_place`.
//!
//! Ruling R-C26: a snapshot comes from the server, and a stolen device token
//! could plant one. Before anything is downloaded or written, every path it
//! names must lie under one of the game's own templates
//! (`placeholders::template_matches`) and must not carry an extension the
//! scanner refuses to upload (`scan::DENIED_EXTENSIONS`); one path that does
//! not refuses the whole snapshot, so a Startup-folder script or a shell
//! profile can never arrive through a restore.
//!
//! Plan Review Focus 2: `apply` refuses to write through a symlinked
//! directory. Every path component between the placeholder's own root (e.g.
//! `<winDocuments>` resolved on this machine) and the resolved target is
//! checked with `symlink_metadata` before any file in the batch is touched;
//! a Windows junction reports as a symlink through the same check
//! (`file_type().is_symlink()`), so the guard holds on both platforms even
//! though the accompanying test is `cfg(unix)` only.

use crate::api::SaveApi;
use crate::manifest::{ManifestEntry, When};
use crate::placeholders::{local_path, rule_applies, template_matches, Os, Roots};
use crate::scan::{SnapshotDoc, SnapshotFile, DENIED_EXTENSIONS};
use crate::Error;
use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

/// One file the API handed back, verified or not yet verified against the
/// snapshot depending on which function produced it.
pub struct Fetched {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// True when `bytes` matches both the size and the sha256 hash a
/// `SnapshotFile` records. Shared by `fetch_snapshot_files` (checking what
/// came off the wire) and `apply` (re-checking what it was handed, so a
/// caller cannot skip `fetch_snapshot_files` and feed `apply` unverified
/// bytes).
fn matches_snapshot(bytes: &[u8], f: &SnapshotFile) -> bool {
    bytes.len() as u64 == f.size && hex::encode(Sha256::digest(bytes)) == f.hash
}

/// The templates a snapshot of this game may write under (ruling R-C26):
/// every `files` key of the matched manifest entry (for a "No match" resolved
/// by hand, the picked entry) whose rule applies to this OS, whatever its
/// tags. A rule's store constraint is ignored on purpose: the same game key
/// covers every store's install (spec D94), so a snapshot from a Steam
/// install legitimately carries the Steam-only paths onto a GOG install of
/// the same game, and those paths are still the game's own.
pub fn applicable_templates(entry: &ManifestEntry, os: Os) -> Vec<String> {
    entry
        .files
        .iter()
        .filter(|(_, rule)| {
            rule.when.is_empty()
                || rule.when.iter().any(|w| {
                    let os_only = When {
                        os: w.os.clone(),
                        store: None,
                    };
                    rule_applies(std::slice::from_ref(&os_only), os, "")
                })
        })
        .map(|(template, _)| template.clone())
        .collect()
}

/// True when the last segment of `path` carries a denied extension. Trailing
/// dots and spaces are trimmed first (ruling R-C44): Win32 drops them when it
/// creates the file, so `evil.exe.` and `evil.exe ` land as `evil.exe`. The
/// trim applies on every OS; no save name ludusavi knows needs them.
fn has_denied_extension(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let name = name.trim_end_matches(['.', ' ']).to_ascii_lowercase();
    DENIED_EXTENSIONS.iter().any(|ext| name.ends_with(ext))
}

/// Refuses the whole snapshot when any path it names is outside `templates`
/// or carries a denied extension (ruling R-C26). Nothing has been downloaded
/// or written when this fails.
pub fn check_snapshot_paths(doc: &SnapshotDoc, templates: &[String]) -> Result<(), Error> {
    for f in &doc.files {
        if has_denied_extension(&f.path) {
            return Err(Error::State(format!(
                "snapshot path has a denied extension: {}",
                f.path
            )));
        }
        if !templates.iter().any(|t| template_matches(t, &f.path)) {
            return Err(Error::State(format!(
                "snapshot path outside the game's templates: {}",
                f.path
            )));
        }
    }
    Ok(())
}

/// Downloads every file a snapshot names and checks each one's sha256 and
/// size against the snapshot's own record. The snapshot's paths are checked
/// against the game's `templates` first (`check_snapshot_paths`), so a
/// hostile snapshot costs no download at all. The first mismatch fails the
/// whole restore; nothing downloaded so far reaches disk, since this
/// function never writes anything itself.
pub async fn fetch_snapshot_files(
    api: &dyn SaveApi,
    doc: &SnapshotDoc,
    templates: &[String],
) -> Result<Vec<Fetched>, Error> {
    check_snapshot_paths(doc, templates)?;
    let mut out = Vec::with_capacity(doc.files.len());
    for f in &doc.files {
        let (Some(save_id), Some(version_id)) = (&f.save_id, &f.version_id) else {
            return Err(Error::State(format!(
                "snapshot entry without ids: {}",
                f.path
            )));
        };
        let bytes = api.download_version(save_id, version_id).await?;
        if !matches_snapshot(&bytes, f) {
            return Err(Error::State(format!(
                "downloaded bytes do not match the snapshot for {}",
                f.path
            )));
        }
        out.push(Fetched {
            path: f.path.clone(),
            bytes,
        });
    }
    Ok(out)
}

#[derive(Debug, Default)]
pub struct ApplyReport {
    pub written: Vec<PathBuf>,
    pub moved_to_trash: Vec<PathBuf>,
    /// The conflict folder this apply backed files up into, when it did (the
    /// first one, for a game spanning two placeholders).
    pub backed_up_to: Option<PathBuf>,
    /// Targets whose bytes on disk were not the ones `expected` named (a save
    /// made offline, during a pause or inside the debounce), each listed
    /// where it now lies inside the conflict folder (ruling R-C25). They were
    /// moved there before the snapshot's bytes replaced them.
    pub backed_up_unexpected: Vec<PathBuf>,
    /// Files the snapshot no longer wants that could not be moved aside
    /// (e.g. still open, or access denied). The restore itself has already
    /// succeeded by the time this can happen - every wanted file already
    /// holds the right bytes - so leaving one of these where it was is safe,
    /// just untidy; each one is also logged via `tracing::warn!` (R-C17 #4).
    pub left_in_place: Vec<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyMode {
    Plain,
    /// Everything `current_local` names is backed up before the cloud bytes
    /// land, so a user who chooses "keep the cloud" never loses local state.
    ConflictKeepCloud,
}

/// No path component between the placeholder's own root and the resolved
/// target may be a symlink (this also covers the leaf itself, if it already
/// exists): a link planted inside a save folder would otherwise turn a
/// restore into a write anywhere on the machine (Plan Review Focus 2).
fn refuse_symlinks_between(root: &Path, target: &Path) -> Result<(), Error> {
    let rel = target
        .strip_prefix(root)
        .map_err(|_| Error::Path(format!("{} escapes {}", target.display(), root.display())))?;
    let mut cur = root.to_path_buf();
    for c in rel.components() {
        cur.push(c);
        if let Ok(md) = std::fs::symlink_metadata(&cur) {
            if md.file_type().is_symlink() {
                return Err(Error::Path(format!(
                    "{} is a symlink; refusing to write through it",
                    cur.display()
                )));
            }
        }
    }
    Ok(())
}

/// The directory a stored path's leading placeholder resolves to on this
/// machine (e.g. `<winDocuments>` becomes the user's Documents folder). Used
/// to anchor the symlink walk above, and as the clamp ceiling and fallback
/// for `aside_roots_by_placeholder` below. `stored` only needs to start with
/// the placeholder; callers may also pass a bare placeholder like
/// `<winDocuments>` directly.
fn placeholder_root_of(stored: &str, roots: &Roots) -> Result<PathBuf, Error> {
    let head = stored.split('/').next().unwrap_or("");
    // `local_path` already knows how to resolve a literal placeholder into a
    // concrete directory; reuse it on a synthetic one-segment path and take
    // the parent back off, rather than duplicating that resolution here.
    let probe = local_path(&format!("{head}/probe"), roots)?;
    Ok(probe.parent().map(Path::to_path_buf).unwrap_or(probe))
}

/// The longest common ancestor directory of every path's own parent
/// directory - for a single path, simply its parent. Used so a game whose
/// files spread across subfolders still gets exactly one `.alvanista-trash/`
/// and one `.alvanista-conflict-<stamp>/` folder rather than one per
/// subfolder (R-C17 #1).
fn common_aside_root<'a>(paths: impl Iterator<Item = &'a Path>) -> Option<PathBuf> {
    let mut common: Option<Vec<Component<'a>>> = None;
    for p in paths {
        let comps: Vec<Component<'a>> = p.parent()?.components().collect();
        common = Some(match common {
            None => comps,
            Some(prev) => prev
                .into_iter()
                .zip(comps)
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| a)
                .collect(),
        });
    }
    common.map(|c| c.into_iter().collect())
}

/// One aside root per placeholder used by `plan`'s targets (R-C20): the
/// snapshot's files are grouped by the leading placeholder of their stored
/// path (`<winDocuments>`, `<winAppData>`, ...), and each group's root is
/// `common_aside_root` over just that group's targets, clamped so it can
/// never climb above the placeholder's own resolved root and is never an
/// empty path. A snapshot spanning two placeholders therefore gets two
/// independent aside trees instead of one shared ancestor that could sit
/// above either of them (a real risk: `<winDocuments>` and `<winAppData>`
/// commonly live under the same user profile directory shared by every
/// game, and on separate drives they may share no prefix at all, which an
/// unclamped intersection would turn into an empty, CWD-relative path).
/// Every target was already resolved through `local_path`, so it is always
/// at or below its own placeholder's root by construction; the clamp is
/// belt and braces for a group's common ancestor never landing above that,
/// not a case expected to fire in practice.
fn aside_roots_by_placeholder(
    plan: &[(PathBuf, &Fetched, Option<DateTime<Utc>>)],
    roots: &Roots,
) -> Result<BTreeMap<String, PathBuf>, Error> {
    let mut groups: BTreeMap<&str, Vec<&Path>> = BTreeMap::new();
    for (target, blob, _) in plan {
        let placeholder = blob.path.split('/').next().unwrap_or("");
        groups
            .entry(placeholder)
            .or_default()
            .push(target.as_path());
    }
    let mut out = BTreeMap::new();
    for (placeholder, targets) in groups {
        let placeholder_root = placeholder_root_of(placeholder, roots)?;
        let common = common_aside_root(targets.into_iter());
        let clamped = match common {
            Some(c) if !c.as_os_str().is_empty() && c.starts_with(&placeholder_root) => c,
            _ => placeholder_root,
        };
        out.insert(placeholder.to_string(), clamped);
    }
    Ok(out)
}

/// The aside root for one `current_local` entry: the pre-computed root for
/// its placeholder if the snapshot touched that placeholder at all, else the
/// placeholder's own resolved root computed fresh (e.g. an extraneous file
/// sitting under a placeholder the incoming snapshot does not mention).
fn aside_root_for(
    stored: &str,
    roots: &Roots,
    aside_roots: &BTreeMap<String, PathBuf>,
) -> Result<PathBuf, Error> {
    let placeholder = stored.split('/').next().unwrap_or("");
    if let Some(root) = aside_roots.get(placeholder) {
        return Ok(root.clone());
    }
    placeholder_root_of(placeholder, roots)
}

/// The temporary sibling `write_atomic` writes to before renaming over
/// `target`. Kept in the same directory as the target so the rename never
/// crosses a volume boundary.
fn tmp_path_for(target: &Path) -> PathBuf {
    match target.extension().and_then(|e| e.to_str()) {
        Some(ext) => target.with_extension(format!("{ext}.alvtmp")),
        None => target.with_extension("alvtmp"),
    }
}

/// Writes `bytes` to a tmp sibling of `target`, fsyncs it, then renames it
/// over `target`. A reader of `target` only ever sees the old content or the
/// whole new content, never a partial write (spec D102). If `target`
/// already exists and is read-only, its read-only flag is cleared first
/// (Windows only - see `clear_readonly_if_set`), so the rename does not fail
/// with access denied (R-C17 #2); a failure to clear it fails the write the
/// same way any other I/O error here does.
fn write_atomic(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = tmp_path_for(target);
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    if target.is_file() {
        if let Err(e) = clear_readonly_if_set(target) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
    }
    if let Err(e) = std::fs::rename(&tmp, target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Clears the target's read-only flag if it is set, on Windows only
/// (R-C17 #2): `rename` there refuses to overwrite a read-only file, so a
/// game that marks its own save read-only would otherwise make every
/// restore fail. Unix `rename` consults only the containing directory's
/// permissions, never the target file's own bits, so there is nothing to
/// clear there - and clearing it the way `Permissions::set_readonly(false)`
/// does on Unix would make the file world-writable, which is worse than the
/// problem it would be solving. `clippy::permissions_set_readonly_false`
/// flags exactly that Unix risk; it does not apply here since this function
/// only exists under `#[cfg(windows)]` and can never run on Unix.
#[cfg(windows)]
#[allow(clippy::permissions_set_readonly_false)]
fn clear_readonly_if_set(target: &Path) -> std::io::Result<()> {
    let perms = std::fs::metadata(target)?.permissions();
    if !perms.readonly() {
        return Ok(());
    }
    let mut perms = perms;
    perms.set_readonly(false);
    std::fs::set_permissions(target, perms)
}

#[cfg(not(windows))]
fn clear_readonly_if_set(_target: &Path) -> std::io::Result<()> {
    Ok(())
}

/// Restamps the file's modified time from the snapshot. Best-effort: a
/// restore that wrote the right bytes should not fail just because the
/// mtime could not be set, so this swallows its own error.
fn set_mtime(target: &Path, mtime: DateTime<Utc>) {
    if let Ok(file) = std::fs::OpenOptions::new().write(true).open(target) {
        let _ = file.set_modified(std::time::SystemTime::from(mtime));
    }
}

/// The first `<base>[-N]` folder name that `taken` says does not already
/// exist, `N` capped at 999 (R-C20 #2): beyond that, something is very wrong
/// (or a caller is looping), and probing forever is worse than failing
/// loudly. Two applies landing in the same minute (R-C17 #3, R-C29) must not
/// collide: a bare rename onto an existing folder would silently fold the
/// earlier files into the later ones, or replace them. `taken` is injected
/// (rather than this function checking the filesystem itself) so the cap can
/// be exercised in a test without creating hundreds of real directories;
/// `apply` calls it with a closure that checks `root.join(..)`.
fn first_free_label(base: &str, mut taken: impl FnMut(&str) -> bool) -> Result<String, Error> {
    if !taken(base) {
        return Ok(base.to_string());
    }
    for n in 2..=999 {
        let candidate = format!("{base}-{n}");
        if !taken(&candidate) {
            return Ok(candidate);
        }
    }
    Err(Error::State(format!(
        "more than 999 folders named {base} already exist"
    )))
}

/// `.alvanista-conflict-<stamp>[-N]`: where the conflict backup and any
/// unexpected bytes of one apply go.
fn first_free_conflict_label(
    stamp: &str,
    taken: impl FnMut(&str) -> bool,
) -> Result<String, Error> {
    first_free_label(&format!(".alvanista-conflict-{stamp}"), taken)
}

/// `.alvanista-trash/<stamp>[-N]`: where the files one apply no longer wants
/// go (R-C29), so a later apply trashing the same relative path never
/// replaces the earlier copy.
fn first_free_trash_label(stamp: &str, taken: impl FnMut(&str) -> bool) -> Result<String, Error> {
    first_free_label(&format!(".alvanista-trash/{stamp}"), taken)
}

/// The conflict folder label for `root`, decided once per aside root per
/// apply so every file backed up under the same root lands in one folder,
/// whether it went there because of `ApplyMode::ConflictKeepCloud` or
/// because its bytes were not the expected ones.
fn conflict_label_for(
    labels: &mut BTreeMap<PathBuf, String>,
    root: &Path,
    stamp: &str,
) -> Result<String, Error> {
    if let Some(l) = labels.get(root) {
        return Ok(l.clone());
    }
    let l = first_free_conflict_label(stamp, |c| root.join(c).exists())?;
    labels.insert(root.to_path_buf(), l.clone());
    Ok(l)
}

/// Removes `dir` and every directory below it that holds no file, best
/// effort: after a rollback has put every backed-up file back, the conflict
/// folder it made is empty and would otherwise stay behind.
fn prune_empty_dirs(dir: &Path) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                prune_empty_dirs(&e.path());
            }
        }
    }
    let _ = std::fs::remove_dir(dir);
}

/// Moves `from` aside under `root`, into a `label` folder created directly
/// under `root`, preserving `from`'s path relative to `root` (R-C17 #1): a
/// game's trash or conflict backup is one tree, not one folder per
/// subdirectory. Always a rename, never a delete (spec D102); same volume
/// by construction (both paths live under the same placeholder root), so
/// the rename is atomic. If `from` is not under `root` at all (no snapshot
/// file to anchor the common root on, for instance), it falls back to just
/// the file's own name so it can still be moved aside.
fn move_aside(from: &Path, root: &Path, label: &str) -> std::io::Result<PathBuf> {
    let rel: PathBuf = match from.strip_prefix(root) {
        Ok(r) => r.to_path_buf(),
        Err(_) => from
            .file_name()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("file")),
    };
    let to = root.join(label).join(&rel);
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::rename(from, &to)?;
    Ok(to)
}

/// Writes a verified snapshot onto this machine.
///
/// - `doc`, `fetched`: the snapshot and its verified bytes
///   (`fetch_snapshot_files`); the bytes are checked against `doc` again.
/// - `current_local`: stored path to local path of what the last scan found
///   (the candidates for the trash, and the conflict backup's contents).
/// - `expected`: stored path to hash of what the caller believes is on disk,
///   i.e. the game's base (ruling R-C25). Pass an empty map to treat every
///   existing target as unexpected.
/// - `templates`: the game's applicable templates (`applicable_templates`);
///   every snapshot path must lie under one (ruling R-C26).
/// - `roots`, `mode`, `now`: this machine's placeholder roots, the apply
///   mode, and the clock the folder stamps come from.
///
/// Every path is first checked against `templates` and the denied
/// extensions, every target is resolved through `local_path` (which refuses
/// traversal) and checked for a symlink between its placeholder root and
/// itself, all before any file in the batch is touched. Each file then goes
/// through `write_atomic` (skipped when the on-disk bytes already match,
/// since there is nothing to rewrite) and has its mtime restamped from the
/// snapshot when one is recorded, whether or not the bytes needed
/// rewriting. In both modes, a target that exists with bytes whose hash is
/// not the one `expected` names (or whose path `expected` does not name at
/// all) is first moved into this apply's `.alvanista-conflict-<stamp>/`
/// folder and listed in `ApplyReport.backed_up_unexpected`: bytes that exist
/// nowhere else are never overwritten in place. Files `current_local` names
/// that the snapshot no longer wants move to this apply's
/// `.alvanista-trash/<stamp>/` folder (`ApplyMode::Plain` only) once the
/// restore itself has succeeded, and a failure to move one of them aside is
/// logged and recorded in `ApplyReport.left_in_place` rather than failing
/// the call. In `ApplyMode::ConflictKeepCloud`, every file `current_local`
/// names is moved to the conflict folder first, before any cloud bytes land.
/// Two applies in the same minute get distinct, non-colliding folders. A
/// failure partway through the write phase restores every file this call had
/// already replaced, and puts back every file it had moved aside, before
/// returning the error: the base is never left advanced on a failed restore.
#[allow(clippy::too_many_arguments)]
pub fn apply(
    doc: &SnapshotDoc,
    fetched: &[Fetched],
    current_local: &BTreeMap<String, PathBuf>,
    expected: &BTreeMap<String, String>,
    templates: &[String],
    roots: &Roots,
    mode: ApplyMode,
    now: DateTime<Utc>,
) -> Result<ApplyReport, Error> {
    // 0. The snapshot may only name the game's own files (R-C26).
    check_snapshot_paths(doc, templates)?;

    // 1. Resolve and verify every target before touching anything on disk.
    let by_path: BTreeMap<&str, &Fetched> = fetched.iter().map(|f| (f.path.as_str(), f)).collect();
    let mut plan: Vec<(PathBuf, &Fetched, Option<DateTime<Utc>>)> =
        Vec::with_capacity(doc.files.len());
    for f in &doc.files {
        let blob = *by_path.get(f.path.as_str()).ok_or_else(|| {
            Error::State(format!("snapshot names {} but it was not fetched", f.path))
        })?;
        if !matches_snapshot(&blob.bytes, f) {
            return Err(Error::State(format!(
                "bytes for {} do not match the snapshot",
                f.path
            )));
        }
        let target = local_path(&f.path, roots)?;
        let root = placeholder_root_of(&f.path, roots)?;
        refuse_symlinks_between(&root, &target)?;
        plan.push((target, blob, f.mtime));
    }

    // One aside root per placeholder the snapshot's files use (R-C20),
    // derived from those files' own resolved paths; current_local's
    // extraneous or conflicting files are expected to live under the same
    // trees, matched by their own stored path's placeholder
    // (`aside_root_for`).
    let aside_roots = aside_roots_by_placeholder(&plan, roots)?;

    let mut report = ApplyReport::default();
    let stamp = now.format("%Y%m%d-%H%M").to_string();

    // 2. Conflict mode: everything current moves aside first, so the cloud
    // bytes never overwrite anything the user has not explicitly kept. The
    // conflict label is decided once per aside root (not once per file), so
    // every file backed up under the same root this call lands in the same
    // folder.
    let mut backups: Vec<(PathBuf, PathBuf)> = Vec::new(); // (original local, where it went)
    let mut labels: BTreeMap<PathBuf, String> = BTreeMap::new();
    let result: Result<(), Error> = (|| {
        if mode == ApplyMode::ConflictKeepCloud {
            for (stored, local) in current_local {
                if !local.is_file() {
                    continue;
                }
                let root = aside_root_for(stored, roots, &aside_roots)?;
                let label = conflict_label_for(&mut labels, &root, &stamp)?;
                let to = move_aside(local, &root, &label)?;
                report.backed_up_to.get_or_insert_with(|| root.join(&label));
                backups.push((local.clone(), to));
            }
        }
        Ok(())
    })();

    // 3. Write every file, remembering enough of what was there to undo it.
    // A target holding bytes the caller did not expect is moved aside first
    // (R-C25); its undo entry then says "nothing was here", and putting the
    // backups back restores it.
    let mut undo: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
    let result: Result<(), Error> = result.and_then(|()| {
        for (target, blob, mtime) in &plan {
            let mut previous = if target.is_file() {
                Some(std::fs::read(target)?)
            } else {
                None
            };
            let already_correct = previous.as_deref() == Some(blob.bytes.as_slice());
            if !already_correct {
                let unexpected = previous.as_deref().is_some_and(|bytes| {
                    expected.get(&blob.path).map(String::as_str)
                        != Some(hex::encode(Sha256::digest(bytes)).as_str())
                });
                if unexpected {
                    let root = aside_root_for(&blob.path, roots, &aside_roots)?;
                    let label = conflict_label_for(&mut labels, &root, &stamp)?;
                    let to = move_aside(target, &root, &label)?;
                    report.backed_up_to.get_or_insert_with(|| root.join(&label));
                    report.backed_up_unexpected.push(to.clone());
                    backups.push((target.clone(), to));
                    previous = None;
                }
                write_atomic(target, &blob.bytes)?;
            }
            if let Some(mtime) = mtime {
                set_mtime(target, *mtime);
            }
            undo.push((target.clone(), previous));
            report.written.push(target.clone());
        }
        Ok(())
    });

    if let Err(e) = result {
        // Put back exactly what this call touched, in reverse order, then
        // undo the conflict backup too: the base must not move on a failure.
        for (target, previous) in undo.into_iter().rev() {
            match previous {
                Some(bytes) => {
                    let _ = write_atomic(&target, &bytes);
                }
                None => {
                    let _ = std::fs::remove_file(&target);
                }
            }
        }
        for (original, moved) in backups.into_iter().rev() {
            if let Some(parent) = original.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::rename(&moved, &original);
        }
        for (root, label) in &labels {
            prune_empty_dirs(&root.join(label));
        }
        return Err(e);
    }

    // 4. Extraneous local files (Plain mode only) move aside, never
    // deleted. The restore has already succeeded at this point - every
    // wanted file holds the right bytes - so a failure here (still open,
    // access denied, ...) is logged and recorded rather than failing the
    // whole call (R-C17 #4).
    if mode == ApplyMode::Plain {
        let mut trash_labels: BTreeMap<PathBuf, String> = BTreeMap::new();
        let wanted: BTreeSet<&str> = doc.files.iter().map(|f| f.path.as_str()).collect();
        for (stored, local) in current_local {
            if wanted.contains(stored.as_str()) || !local.is_file() {
                continue;
            }
            let root = match aside_root_for(stored, roots, &aside_roots) {
                Ok(root) => root,
                Err(e) => {
                    tracing::warn!(
                        path = %local.display(),
                        stored = %stored,
                        error = %e,
                        "companion.saves.restore.trash_move_failed"
                    );
                    report.left_in_place.push(local.clone());
                    continue;
                }
            };
            let label = match trash_labels.get(&root) {
                Some(l) => Ok(l.clone()),
                None => first_free_trash_label(&stamp, |c| root.join(c).exists()).inspect(|l| {
                    trash_labels.insert(root.clone(), l.clone());
                }),
            };
            let moved =
                label.and_then(|label| move_aside(local, &root, &label).map_err(Error::from));
            match moved {
                Ok(to) => report.moved_to_trash.push(to),
                Err(e) => {
                    tracing::warn!(
                        path = %local.display(),
                        stored = %stored,
                        error = %e,
                        "companion.saves.restore.trash_move_failed"
                    );
                    report.left_in_place.push(local.clone());
                }
            }
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placeholders::Roots;
    use crate::scan::{Detected, SnapshotDoc, SnapshotFile};
    use std::collections::BTreeMap;
    use std::fs;
    use tempfile::TempDir;

    fn roots(d: &TempDir) -> Roots {
        let mut r = Roots::windows_native(d.path().join("game"), None, None);
        r.win_documents = d.path().join("Documents");
        r
    }

    /// The templates every test game uses.
    fn tpl() -> Vec<String> {
        vec![
            "<winDocuments>/Studio/Game".to_string(),
            "<winAppData>/Studio/Game".to_string(),
        ]
    }

    fn sha(b: &[u8]) -> String {
        use sha2::Digest;
        hex::encode(sha2::Sha256::digest(b))
    }

    fn doc(files: &[(&str, &[u8])]) -> SnapshotDoc {
        SnapshotDoc {
            v: 1,
            key: "steam:1".into(),
            title: "G".into(),
            manifest_rev: "r".into(),
            detected: Detected {
                store: "steam".into(),
                os: "windows".into(),
                device_label: "A".into(),
            },
            created_at: chrono::Utc::now(),
            files: files
                .iter()
                .map(|(p, b)| SnapshotFile {
                    path: p.to_string(),
                    hash: sha(b),
                    size: b.len() as u64,
                    mtime: None,
                    save_id: Some("s".into()),
                    version_id: Some("v".into()),
                })
                .collect(),
            total_bytes: files.iter().map(|(_, b)| b.len() as u64).sum(),
            excluded: vec![],
        }
    }

    fn fetched(files: &[(&str, &[u8])]) -> Vec<Fetched> {
        files
            .iter()
            .map(|(p, b)| Fetched {
                path: p.to_string(),
                bytes: b.to_vec(),
            })
            .collect()
    }

    #[test]
    fn apply_writes_files_atomically_and_moves_extraneous_to_trash() {
        let d = TempDir::new().unwrap();
        let r = roots(&d);
        let dir = d.path().join("Documents/Studio/Game");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("old.sav"), b"old").unwrap();
        // A second extraneous file, nested under a subfolder: it must land
        // in the *same* single trash root as `old.sav`, at its own relative
        // path, not under a trash folder of its own (R-C17 #1).
        fs::create_dir_all(dir.join("slots")).unwrap();
        fs::write(dir.join("slots/legacy.sav"), b"legacy").unwrap();
        let files: &[(&str, &[u8])] = &[
            ("<winDocuments>/Studio/Game/a.sav", b"AAA"),
            ("<winDocuments>/Studio/Game/sub/b.sav", b"B"),
        ];
        let mut current = BTreeMap::new();
        current.insert(
            "<winDocuments>/Studio/Game/old.sav".to_string(),
            dir.join("old.sav"),
        );
        current.insert(
            "<winDocuments>/Studio/Game/slots/legacy.sav".to_string(),
            dir.join("slots/legacy.sav"),
        );
        let rep = apply(
            &doc(files),
            &fetched(files),
            &current,
            &BTreeMap::new(),
            &tpl(),
            &r,
            ApplyMode::Plain,
            at_1402(),
        )
        .unwrap();
        assert_eq!(fs::read(dir.join("a.sav")).unwrap(), b"AAA");
        assert_eq!(fs::read(dir.join("sub/b.sav")).unwrap(), b"B");
        assert!(!dir.join("old.sav").exists());
        assert!(!dir.join("slots/legacy.sav").exists());
        assert_eq!(rep.moved_to_trash.len(), 2);
        assert!(rep.left_in_place.is_empty());
        assert!(
            dir.join(".alvanista-trash/20260928-1402/old.sav").exists(),
            "never deleted, moved aside (spec D102)"
        );
        assert!(
            dir.join(".alvanista-trash/20260928-1402/slots/legacy.sav")
                .exists(),
            "nested extraneous file keeps its relative path under the one trash root (R-C17 #1)"
        );
        assert!(
            !dir.join("slots/.alvanista-trash").exists(),
            "there is exactly one trash root for the game, not one per subfolder"
        );
        assert!(fs::read_dir(&dir).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".alvtmp")));
    }

    fn at_1402() -> DateTime<Utc> {
        chrono::DateTime::parse_from_rfc3339("2026-09-28T14:02:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc)
    }

    /// Ruling R-C25: a target whose bytes are not the base's (saved offline,
    /// during a pause, inside the debounce) is moved aside, never overwritten
    /// in place, in Plain mode too. A target that still holds the base's
    /// bytes is simply replaced.
    #[test]
    fn apply_moves_aside_a_target_whose_bytes_differ_from_expected() {
        let d = TempDir::new().unwrap();
        let r = roots(&d);
        let dir = d.path().join("Documents/Studio/Game");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.sav"), b"unsynced").unwrap();
        fs::write(dir.join("b.sav"), b"base-b").unwrap();
        let mut expected = BTreeMap::new();
        expected.insert(
            "<winDocuments>/Studio/Game/a.sav".to_string(),
            sha(b"base-a"),
        );
        expected.insert(
            "<winDocuments>/Studio/Game/b.sav".to_string(),
            sha(b"base-b"),
        );
        let files: &[(&str, &[u8])] = &[
            ("<winDocuments>/Studio/Game/a.sav", b"cloud-a"),
            ("<winDocuments>/Studio/Game/b.sav", b"cloud-b"),
        ];
        let rep = apply(
            &doc(files),
            &fetched(files),
            &BTreeMap::new(),
            &expected,
            &tpl(),
            &r,
            ApplyMode::Plain,
            at_1402(),
        )
        .unwrap();
        assert_eq!(fs::read(dir.join("a.sav")).unwrap(), b"cloud-a");
        assert_eq!(fs::read(dir.join("b.sav")).unwrap(), b"cloud-b");
        let kept = dir.join(".alvanista-conflict-20260928-1402/a.sav");
        assert_eq!(
            fs::read(&kept).unwrap(),
            b"unsynced",
            "the bytes that existed nowhere else survive"
        );
        assert_eq!(rep.backed_up_unexpected, vec![kept]);
        assert_eq!(
            rep.backed_up_to,
            Some(dir.join(".alvanista-conflict-20260928-1402"))
        );
        assert!(
            !dir.join(".alvanista-conflict-20260928-1402/b.sav").exists(),
            "b held the base's bytes: replaced, not backed up"
        );
    }

    /// A rollback puts a moved-aside unexpected file back where it was.
    #[test]
    fn a_rollback_puts_unexpected_bytes_back() {
        let d = TempDir::new().unwrap();
        let r = roots(&d);
        let dir = d.path().join("Documents/Studio/Game");
        fs::create_dir_all(dir.join("b.sav")).unwrap();
        fs::write(dir.join("b.sav/child"), b"x").unwrap();
        fs::write(dir.join("a.sav"), b"unsynced").unwrap();
        let files: &[(&str, &[u8])] = &[
            ("<winDocuments>/Studio/Game/a.sav", b"after"),
            ("<winDocuments>/Studio/Game/b.sav", b"B"),
        ];
        assert!(apply(
            &doc(files),
            &fetched(files),
            &BTreeMap::new(),
            &BTreeMap::new(),
            &tpl(),
            &r,
            ApplyMode::Plain,
            at_1402(),
        )
        .is_err());
        assert_eq!(fs::read(dir.join("a.sav")).unwrap(), b"unsynced");
        assert!(
            !dir.join(".alvanista-conflict-20260928-1402").exists(),
            "the emptied conflict folder does not stay behind"
        );
    }

    /// Ruling R-C26: a snapshot naming a path outside the game's templates
    /// (a Startup-folder script, a shell profile) is refused whole.
    #[test]
    fn apply_refuses_a_path_outside_the_templates() {
        let d = TempDir::new().unwrap();
        let mut r = roots(&d);
        r.win_app_data = d.path().join("Roaming");
        let evil = "<winAppData>/Microsoft/Windows/Start Menu/Programs/Startup/x.vbs";
        let files: &[(&str, &[u8])] = &[
            ("<winDocuments>/Studio/Game/a.sav", b"AAA"),
            (evil, b"MsgBox 1"),
        ];
        let err = apply(
            &doc(files),
            &fetched(files),
            &BTreeMap::new(),
            &BTreeMap::new(),
            &["<winDocuments>/Studio/Game".to_string()],
            &r,
            ApplyMode::Plain,
            at_1402(),
        )
        .unwrap_err();
        assert!(
            err.to_string()
                .contains("snapshot path outside the game's templates"),
            "{err}"
        );
        assert!(!d.path().join("Documents/Studio/Game/a.sav").exists());
        assert!(!d
            .path()
            .join("Roaming/Microsoft/Windows/Start Menu/Programs/Startup/x.vbs")
            .exists());
    }

    #[test]
    fn apply_refuses_a_denied_extension() {
        let d = TempDir::new().unwrap();
        let r = roots(&d);
        let files: &[(&str, &[u8])] = &[("<winDocuments>/Studio/Game/evil.EXE", b"MZ")];
        let err = apply(
            &doc(files),
            &fetched(files),
            &BTreeMap::new(),
            &BTreeMap::new(),
            &tpl(),
            &r,
            ApplyMode::Plain,
            at_1402(),
        )
        .unwrap_err();
        assert!(err.to_string().contains("denied extension"), "{err}");
        assert!(!d.path().join("Documents/Studio/Game/evil.EXE").exists());
    }

    /// Ruling R-C44: Win32 drops trailing dots and spaces from a file name,
    /// so `evil.exe.` lands as `evil.exe`; the deny-list sees it that way too.
    #[test]
    fn a_trailing_dot_or_space_does_not_dodge_the_deny_list() {
        for name in [
            "evil.exe.",
            "evil.exe ",
            "evil.EXE.",
            "evil.dll. .",
            "evil.exe",
        ] {
            let path = format!("<winDocuments>/Studio/Game/{name}");
            let files: &[(&str, &[u8])] = &[(path.as_str(), b"MZ")];
            let err = check_snapshot_paths(&doc(files), &tpl())
                .expect_err(&format!("{name:?} must be refused"));
            assert!(err.to_string().contains("denied extension"), "{err}");
        }
        for name in ["save.exe.sav", "save.sav.", "profile"] {
            let path = format!("<winDocuments>/Studio/Game/{name}");
            let files: &[(&str, &[u8])] = &[(path.as_str(), b"ok")];
            assert!(
                check_snapshot_paths(&doc(files), &tpl()).is_ok(),
                "{name:?} is a save"
            );
        }
    }

    #[test]
    fn apply_accepts_a_path_under_a_glob_template() {
        let d = TempDir::new().unwrap();
        let r = roots(&d);
        let files: &[(&str, &[u8])] = &[("<winDocuments>/Studio/Game/slot1.sav", b"S")];
        apply(
            &doc(files),
            &fetched(files),
            &BTreeMap::new(),
            &BTreeMap::new(),
            &["<winDocuments>/Studio/*/slot?.sav".to_string()],
            &r,
            ApplyMode::Plain,
            at_1402(),
        )
        .unwrap();
        assert_eq!(
            fs::read(d.path().join("Documents/Studio/Game/slot1.sav")).unwrap(),
            b"S"
        );
    }

    #[test]
    fn applicable_templates_follow_the_os_not_the_store() {
        use crate::manifest::{FileRule, ManifestEntry, When};
        let mut e = ManifestEntry::default();
        let rule = |os: &str, store: Option<&str>, tag: &str| FileRule {
            tags: vec![tag.into()],
            when: vec![When {
                os: Some(os.into()),
                store: store.map(String::from),
            }],
        };
        e.files
            .insert("<winDocuments>/A".into(), rule("windows", None, "save"));
        e.files.insert(
            "<winAppData>/B".into(),
            rule("windows", Some("gog"), "config"),
        );
        e.files
            .insert("<xdgData>/C".into(), rule("linux", None, "save"));
        e.files.insert("<base>/D".into(), FileRule::default());
        let t = applicable_templates(&e, Os::Windows);
        assert_eq!(t, vec!["<base>/D", "<winAppData>/B", "<winDocuments>/A"]);
        assert_eq!(
            applicable_templates(&e, Os::Linux),
            vec!["<base>/D", "<xdgData>/C"]
        );
    }

    /// Ruling R-C29: the trash is stamped per apply, so two applies that
    /// trash the same relative path keep both copies.
    #[test]
    fn two_applies_trashing_the_same_path_keep_both_copies() {
        let d = TempDir::new().unwrap();
        let r = roots(&d);
        let dir = d.path().join("Documents/Studio/Game");
        fs::create_dir_all(&dir).unwrap();
        let now = chrono::DateTime::parse_from_rfc3339("2026-09-28T14:02:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let files: &[(&str, &[u8])] = &[("<winDocuments>/Studio/Game/a.sav", b"AAA")];
        let mut current = BTreeMap::new();
        current.insert(
            "<winDocuments>/Studio/Game/old.sav".to_string(),
            dir.join("old.sav"),
        );
        for bytes in [b"first".as_slice(), b"second".as_slice()] {
            fs::write(dir.join("old.sav"), bytes).unwrap();
            let rep = apply(
                &doc(files),
                &fetched(files),
                &current,
                &BTreeMap::new(),
                &tpl(),
                &r,
                ApplyMode::Plain,
                now,
            )
            .unwrap();
            assert_eq!(rep.moved_to_trash.len(), 1);
        }
        assert_eq!(
            fs::read(dir.join(".alvanista-trash/20260928-1402/old.sav")).unwrap(),
            b"first"
        );
        assert_eq!(
            fs::read(dir.join(".alvanista-trash/20260928-1402-2/old.sav")).unwrap(),
            b"second"
        );
    }

    #[test]
    fn aside_roots_never_climb_above_a_placeholder() {
        let d = TempDir::new().unwrap();
        let mut r = roots(&d);
        // `roots()` leaves `win_app_data` pointing at whatever
        // `Roots::windows_native` picked up from the real environment;
        // anchor it inside the TempDir too so this test never touches the
        // real machine's AppData folder.
        r.win_app_data = d.path().join("Roaming");
        let docs_dir = d.path().join("Documents/Studio/Game");
        let appdata_dir = d.path().join("Roaming/Studio/Game");
        fs::create_dir_all(&docs_dir).unwrap();
        fs::create_dir_all(&appdata_dir).unwrap();
        fs::write(docs_dir.join("old.sav"), b"old").unwrap();
        fs::write(appdata_dir.join("old.cfg"), b"oldcfg").unwrap();

        // A snapshot spanning two placeholders: this is the real manifest
        // shape that used to make the unclamped, unified common-ancestor
        // climb to the shared user-profile directory (R-C20).
        let files: &[(&str, &[u8])] = &[
            ("<winDocuments>/Studio/Game/a.sav", b"AAA"),
            ("<winDocuments>/Studio/Game/sub/b.sav", b"B"),
            ("<winAppData>/Studio/Game/settings.ini", b"[x]"),
        ];
        let mut current = BTreeMap::new();
        current.insert(
            "<winDocuments>/Studio/Game/old.sav".to_string(),
            docs_dir.join("old.sav"),
        );
        current.insert(
            "<winAppData>/Studio/Game/old.cfg".to_string(),
            appdata_dir.join("old.cfg"),
        );

        let rep = apply(
            &doc(files),
            &fetched(files),
            &current,
            &BTreeMap::new(),
            &tpl(),
            &r,
            ApplyMode::Plain,
            at_1402(),
        )
        .unwrap();

        assert_eq!(rep.moved_to_trash.len(), 2);
        assert!(rep.left_in_place.is_empty());
        assert!(
            docs_dir
                .join(".alvanista-trash/20260928-1402/old.sav")
                .exists(),
            "the winDocuments extraneous file moved under its own subtree"
        );
        assert!(
            appdata_dir
                .join(".alvanista-trash/20260928-1402/old.cfg")
                .exists(),
            "the winAppData extraneous file moved under its own subtree"
        );
        // Neither the TempDir root nor either placeholder's own bare root
        // (Documents, Roaming) gained a trash folder: the unclamped bug
        // would have climbed to their shared ancestor instead of staying in
        // each game subtree.
        assert!(!d.path().join(".alvanista-trash").exists());
        assert!(!d.path().join("Documents/.alvanista-trash").exists());
        assert!(!d.path().join("Roaming/.alvanista-trash").exists());
    }

    #[test]
    fn aside_root_is_never_empty() {
        // Two placeholders resolved to genuinely unrelated absolute
        // directories (separate TempDirs), not just separate subfolders of
        // one shared parent: this is the shape that could make an unclamped
        // common-ancestor intersection collapse to an empty path, which
        // `PathBuf::join` would then resolve against the process's current
        // directory instead of anywhere under either placeholder (R-C20).
        let d1 = TempDir::new().unwrap();
        let d2 = TempDir::new().unwrap();
        let mut r = Roots::windows_native(d1.path().join("game"), None, None);
        r.win_documents = d1.path().join("Documents");
        r.win_app_data = d2.path().join("Roaming");
        let docs_dir = r.win_documents.join("Studio/Game");
        let appdata_dir = r.win_app_data.join("Studio/Game");
        fs::create_dir_all(&docs_dir).unwrap();
        fs::create_dir_all(&appdata_dir).unwrap();
        fs::write(docs_dir.join("old.sav"), b"old").unwrap();
        fs::write(appdata_dir.join("old.cfg"), b"oldcfg").unwrap();

        let files: &[(&str, &[u8])] = &[
            ("<winDocuments>/Studio/Game/a.sav", b"AAA"),
            ("<winAppData>/Studio/Game/settings.ini", b"[x]"),
        ];
        let mut current = BTreeMap::new();
        current.insert(
            "<winDocuments>/Studio/Game/old.sav".to_string(),
            docs_dir.join("old.sav"),
        );
        current.insert(
            "<winAppData>/Studio/Game/old.cfg".to_string(),
            appdata_dir.join("old.cfg"),
        );

        let rep = apply(
            &doc(files),
            &fetched(files),
            &current,
            &BTreeMap::new(),
            &tpl(),
            &r,
            ApplyMode::Plain,
            at_1402(),
        )
        .unwrap();

        assert_eq!(rep.moved_to_trash.len(), 2);
        for to in &rep.moved_to_trash {
            assert!(
                to.is_absolute(),
                "{to:?} must be an absolute path, never resolved against the process's CWD"
            );
            assert!(
                to.starts_with(&docs_dir) || to.starts_with(&appdata_dir),
                "{to:?} must stay inside one of the two placeholder roots"
            );
        }
        assert!(docs_dir
            .join(".alvanista-trash/20260928-1402/old.sav")
            .exists());
        assert!(appdata_dir
            .join(".alvanista-trash/20260928-1402/old.cfg")
            .exists());
    }

    #[test]
    fn first_free_conflict_label_caps_the_suffix_search() {
        // Every suffix up to -999 is "taken": the search must give up and
        // error rather than loop forever (R-C20 #2). A fake predicate makes
        // this instant instead of creating hundreds of real directories.
        assert!(first_free_conflict_label("stamp", |_| true).is_err());

        // A handful of real collisions still finds the first free slot.
        let taken: BTreeSet<&str> = [
            ".alvanista-conflict-stamp",
            ".alvanista-conflict-stamp-2",
            ".alvanista-conflict-stamp-3",
        ]
        .into_iter()
        .collect();
        let label = first_free_conflict_label("stamp", |c| taken.contains(c)).unwrap();
        assert_eq!(label, ".alvanista-conflict-stamp-4");

        // No collision at all: the bare stamp, no suffix.
        assert_eq!(
            first_free_conflict_label("stamp", |_| false).unwrap(),
            ".alvanista-conflict-stamp"
        );
    }

    #[test]
    fn apply_replaces_a_read_only_target() {
        let d = TempDir::new().unwrap();
        let r = roots(&d);
        let dir = d.path().join("Documents/Studio/Game");
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("a.sav");
        fs::write(&target, b"old").unwrap();
        let mut perms = fs::metadata(&target).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&target, perms).unwrap();

        let files: &[(&str, &[u8])] = &[("<winDocuments>/Studio/Game/a.sav", b"new")];
        // The read-only file holds the base's bytes: it is replaced in place.
        let mut expected = BTreeMap::new();
        expected.insert("<winDocuments>/Studio/Game/a.sav".to_string(), sha(b"old"));
        let rep = apply(
            &doc(files),
            &fetched(files),
            &BTreeMap::new(),
            &expected,
            &tpl(),
            &r,
            ApplyMode::Plain,
            chrono::Utc::now(),
        )
        .unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(rep.written, vec![target]);
        assert!(rep.backed_up_unexpected.is_empty());
    }

    #[test]
    fn a_second_conflict_in_the_same_minute_keeps_both_backups() {
        let d = TempDir::new().unwrap();
        let r = roots(&d);
        let dir = d.path().join("Documents/Studio/Game");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.sav"), b"mine1").unwrap();
        let mut current = BTreeMap::new();
        current.insert(
            "<winDocuments>/Studio/Game/a.sav".to_string(),
            dir.join("a.sav"),
        );
        let now = chrono::DateTime::parse_from_rfc3339("2026-09-28T14:02:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);

        let files1: &[(&str, &[u8])] = &[("<winDocuments>/Studio/Game/a.sav", b"cloud1")];
        let rep1 = apply(
            &doc(files1),
            &fetched(files1),
            &current,
            &BTreeMap::new(),
            &tpl(),
            &r,
            ApplyMode::ConflictKeepCloud,
            now,
        )
        .unwrap();
        let backup1 = rep1.backed_up_to.unwrap();
        assert!(backup1.ends_with(".alvanista-conflict-20260928-1402"));
        assert_eq!(fs::read(backup1.join("a.sav")).unwrap(), b"mine1");

        // A second conflict in the same minute: it must not clobber the
        // first backup (R-C17 #3).
        let files2: &[(&str, &[u8])] = &[("<winDocuments>/Studio/Game/a.sav", b"cloud2")];
        let rep2 = apply(
            &doc(files2),
            &fetched(files2),
            &current,
            &BTreeMap::new(),
            &tpl(),
            &r,
            ApplyMode::ConflictKeepCloud,
            now,
        )
        .unwrap();
        let backup2 = rep2.backed_up_to.unwrap();
        assert!(backup2.ends_with(".alvanista-conflict-20260928-1402-2"));
        assert_eq!(fs::read(backup2.join("a.sav")).unwrap(), b"cloud1");
        assert_eq!(fs::read(dir.join("a.sav")).unwrap(), b"cloud2");
        assert_eq!(
            fs::read(backup1.join("a.sav")).unwrap(),
            b"mine1",
            "the first backup still stands"
        );
    }

    #[test]
    fn keep_cloud_backs_up_everything_first() {
        let d = TempDir::new().unwrap();
        let r = roots(&d);
        let dir = d.path().join("Documents/Studio/Game");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.sav"), b"mine").unwrap();
        let files: &[(&str, &[u8])] = &[("<winDocuments>/Studio/Game/a.sav", b"cloud")];
        let mut current = BTreeMap::new();
        current.insert(
            "<winDocuments>/Studio/Game/a.sav".to_string(),
            dir.join("a.sav"),
        );
        let now = chrono::DateTime::parse_from_rfc3339("2026-09-28T14:02:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let rep = apply(
            &doc(files),
            &fetched(files),
            &current,
            &BTreeMap::new(),
            &tpl(),
            &r,
            ApplyMode::ConflictKeepCloud,
            now,
        )
        .unwrap();
        assert_eq!(fs::read(dir.join("a.sav")).unwrap(), b"cloud");
        let backup = rep.backed_up_to.unwrap();
        assert!(backup.ends_with(".alvanista-conflict-20260928-1402"));
        assert_eq!(fs::read(backup.join("a.sav")).unwrap(), b"mine");
    }

    #[cfg(windows)]
    #[test]
    fn a_trash_move_failure_is_recorded_but_does_not_fail_the_restore() {
        use std::os::windows::fs::OpenOptionsExt;

        let d = TempDir::new().unwrap();
        let r = roots(&d);
        let dir = d.path().join("Documents/Studio/Game");
        fs::create_dir_all(&dir).unwrap();
        let extraneous = dir.join("old.sav");
        fs::write(&extraneous, b"old").unwrap();
        // share_mode(0): no other handle - including the rename `move_aside`
        // performs - may touch this file while this one stays open, the
        // real shape of "the file is still open elsewhere" (R-C20 #3).
        let _locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&extraneous)
            .unwrap();

        let files: &[(&str, &[u8])] = &[("<winDocuments>/Studio/Game/a.sav", b"AAA")];
        let mut current = BTreeMap::new();
        current.insert(
            "<winDocuments>/Studio/Game/old.sav".to_string(),
            extraneous.clone(),
        );
        let rep = apply(
            &doc(files),
            &fetched(files),
            &current,
            &BTreeMap::new(),
            &tpl(),
            &r,
            ApplyMode::Plain,
            chrono::Utc::now(),
        )
        .unwrap();

        assert_eq!(
            fs::read(dir.join("a.sav")).unwrap(),
            b"AAA",
            "the restore itself still succeeded"
        );
        assert_eq!(rep.left_in_place, vec![extraneous.clone()]);
        assert!(rep.moved_to_trash.is_empty());
        assert!(
            extraneous.exists(),
            "it could not be moved, so it is still exactly where it was"
        );
        drop(_locked);
    }

    #[test]
    fn a_hash_mismatch_or_traversal_writes_nothing() {
        let d = TempDir::new().unwrap();
        let r = roots(&d);
        let files: &[(&str, &[u8])] = &[("<winDocuments>/Studio/Game/a.sav", b"AAA")];
        let mut bad = fetched(files);
        bad[0].bytes = b"tampered".to_vec();
        assert!(apply(
            &doc(files),
            &bad,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &tpl(),
            &r,
            ApplyMode::Plain,
            chrono::Utc::now()
        )
        .is_err());
        assert!(!d.path().join("Documents/Studio/Game/a.sav").exists());
        let evil: &[(&str, &[u8])] = &[("<winDocuments>/../escape.sav", b"x")];
        assert!(apply(
            &doc(evil),
            &fetched(evil),
            &BTreeMap::new(),
            &BTreeMap::new(),
            &tpl(),
            &r,
            ApplyMode::Plain,
            chrono::Utc::now()
        )
        .is_err());
        assert!(!d.path().join("escape.sav").exists());
    }

    #[test]
    fn a_failure_midway_rolls_back_what_was_written() {
        let d = TempDir::new().unwrap();
        let r = roots(&d);
        let dir = d.path().join("Documents/Studio/Game");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.sav"), b"before").unwrap();
        // Second file targets a path that is a directory: the rename fails.
        fs::create_dir_all(dir.join("b.sav")).unwrap();
        fs::write(dir.join("b.sav/child"), b"x").unwrap();
        let files: &[(&str, &[u8])] = &[
            ("<winDocuments>/Studio/Game/a.sav", b"after"),
            ("<winDocuments>/Studio/Game/b.sav", b"B"),
        ];
        let mut current = BTreeMap::new();
        current.insert(
            "<winDocuments>/Studio/Game/a.sav".to_string(),
            dir.join("a.sav"),
        );
        assert!(apply(
            &doc(files),
            &fetched(files),
            &current,
            &BTreeMap::new(),
            &tpl(),
            &r,
            ApplyMode::Plain,
            chrono::Utc::now()
        )
        .is_err());
        assert_eq!(
            fs::read(dir.join("a.sav")).unwrap(),
            b"before",
            "the first write was rolled back"
        );
    }

    #[cfg(unix)]
    #[test]
    fn apply_refuses_to_write_through_a_symlinked_directory() {
        let d = TempDir::new().unwrap();
        let r = roots(&d);
        let dir = d.path().join("Documents/Studio/Game");
        fs::create_dir_all(&dir).unwrap();
        let outside = d.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("sub")).unwrap();
        let files: &[(&str, &[u8])] = &[("<winDocuments>/Studio/Game/sub/b.sav", b"B")];
        assert!(apply(
            &doc(files),
            &fetched(files),
            &BTreeMap::new(),
            &BTreeMap::new(),
            &tpl(),
            &r,
            ApplyMode::Plain,
            chrono::Utc::now()
        )
        .is_err());
        assert!(!outside.join("b.sav").exists());
    }

    #[tokio::test]
    async fn fetch_verifies_every_blob_against_the_snapshot() {
        struct Fake;
        #[async_trait::async_trait]
        impl crate::api::SaveApi for Fake {
            async fn list_pc_snapshots(&self) -> Result<Vec<crate::api::CloudSnapshotRow>, Error> {
                Ok(vec![])
            }
            async fn download_version(&self, _s: &str, _v: &str) -> Result<Vec<u8>, Error> {
                Ok(b"AAA".to_vec())
            }
            async fn upload_batch(
                &self,
                _j: &[u8],
                _p: Vec<crate::api::BatchPart>,
                _bv: Option<&str>,
            ) -> Result<crate::api::BatchOutcome, Error> {
                unreachable!()
            }
            async fn quota(&self) -> Result<crate::api::Quota, Error> {
                unreachable!()
            }
            async fn probe_write(&self) -> Result<(), Error> {
                unreachable!()
            }
        }
        let ok: &[(&str, &[u8])] = &[("<base>/a.sav", b"AAA")];
        assert_eq!(
            fetch_snapshot_files(&Fake, &doc(ok), &["<base>".to_string()])
                .await
                .unwrap()[0]
                .bytes,
            b"AAA"
        );
        let bad: &[(&str, &[u8])] = &[("<base>/a.sav", b"ZZZ")];
        assert!(
            fetch_snapshot_files(&Fake, &doc(bad), &["<base>".to_string()])
                .await
                .is_err()
        );
    }
}
