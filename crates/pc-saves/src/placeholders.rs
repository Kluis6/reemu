//! Placeholder path resolution (e.g. `<winDocuments>`, `<winLocalAppData>`).
//! Turns a ludusavi manifest template into a concrete glob on this machine
//! (`expand`), and turns a matched file into the portable D95 stored path and
//! back (`stored_path`, `local_path`). Also `rule_applies`, which decides
//! whether a file rule's `when` constraints match this OS and store.
//!
//! Official placeholder and glob evaluation specification:
//! <https://github.com/mtkennerly/ludusavi-manifest#format-specification>.

use crate::manifest::When;
use crate::Error;
use std::path::{Component, Path, PathBuf};

/// Placeholders that may sit inside a segment, glued to other text
/// (`<storeUserId>_backup`); `expand` substitutes them and `template_matches`
/// treats each as a wildcard for its one segment.
const INLINE: &[&str] = &["<game>", "<osUserName>", "<storeGameId>", "<storeUserId>"];

/// Placeholders that stay literal in a stored path (spec D95).
pub const LITERAL: &[&str] = &[
    "<root>",
    "<game>",
    "<base>",
    "<home>",
    "<storeGameId>",
    "<osUserName>",
    "<winAppData>",
    "<winLocalAppData>",
    "<winLocalAppDataLow>",
    "<winDocuments>",
    "<winPublic>",
    "<winProgramData>",
    "<winDir>",
    "<xdgData>",
    "<xdgConfig>",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Os {
    Windows,
    Linux,
    /// A Windows game running under Proton on Linux: `<win*>` placeholders
    /// resolve inside the compatdata prefix, `<xdg*>` and `<home>` outside it.
    Proton,
}

#[derive(Clone, Debug)]
pub struct Roots {
    pub os: Os,
    pub install_dir: PathBuf,
    pub game_dir_name: String,
    pub library_root: PathBuf,
    pub home: PathBuf,
    pub win_app_data: PathBuf,
    pub win_local_app_data: PathBuf,
    pub win_local_app_data_low: PathBuf,
    pub win_documents: PathBuf,
    pub win_public: PathBuf,
    pub win_program_data: PathBuf,
    pub win_dir: PathBuf,
    pub xdg_data: PathBuf,
    pub xdg_config: PathBuf,
    pub os_user_name: String,
    pub store_game_id: Option<String>,
    pub store_user_id: Option<String>,
}

fn env_path(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(PathBuf::from)
}

impl Roots {
    fn base(install_dir: PathBuf, home: PathBuf, os: Os) -> Roots {
        let game_dir_name = install_dir
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let library_root = install_dir
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| install_dir.clone());
        Roots {
            os,
            install_dir,
            game_dir_name,
            library_root,
            xdg_data: home.join(".local/share"),
            xdg_config: home.join(".config"),
            home,
            win_app_data: PathBuf::new(),
            win_local_app_data: PathBuf::new(),
            win_local_app_data_low: PathBuf::new(),
            win_documents: PathBuf::new(),
            win_public: PathBuf::new(),
            win_program_data: PathBuf::new(),
            win_dir: PathBuf::new(),
            os_user_name: String::new(),
            store_game_id: None,
            store_user_id: None,
        }
    }

    /// Native Windows: the folders come from the environment.
    pub fn windows_native(
        install_dir: PathBuf,
        store_game_id: Option<String>,
        store_user_id: Option<String>,
    ) -> Roots {
        let home = env_path("USERPROFILE").unwrap_or_else(|| PathBuf::from(r"C:\Users\Default"));
        let mut r = Roots::base(install_dir, home.clone(), Os::Windows);
        r.win_app_data = env_path("APPDATA").unwrap_or_else(|| home.join("AppData\\Roaming"));
        r.win_local_app_data =
            env_path("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData\\Local"));
        r.win_local_app_data_low = home.join("AppData\\LocalLow");
        r.win_documents = known_documents().unwrap_or_else(|| home.join("Documents"));
        r.win_public = env_path("PUBLIC").unwrap_or_else(|| PathBuf::from(r"C:\Users\Public"));
        r.win_program_data =
            env_path("ProgramData").unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
        r.win_dir = env_path("WINDIR").unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        r.os_user_name = std::env::var("USERNAME").unwrap_or_default();
        r.xdg_data = PathBuf::new();
        r.xdg_config = PathBuf::new();
        r.store_game_id = store_game_id;
        r.store_user_id = store_user_id;
        r
    }

    /// A Windows game under Proton or Wine: every `<win*>` root lives in the
    /// prefix. `compatdata_pfx` is Steam's `compatdata/<appid>/pfx` or
    /// Heroic's Wine prefix; `prefix_layout` finds its `drive_c` and user
    /// folder (R-C30 b).
    pub fn proton(
        install_dir: PathBuf,
        compatdata_pfx: PathBuf,
        home: PathBuf,
        store_game_id: Option<String>,
        store_user_id: Option<String>,
    ) -> Roots {
        let mut r = Roots::base(install_dir, home, Os::Proton);
        let linux_user = std::env::var("USER").unwrap_or_default();
        let (drive_c, user_name) = prefix_layout(&compatdata_pfx, &linux_user);
        let user = drive_c.join("users").join(&user_name);
        r.win_app_data = user.join("AppData/Roaming");
        r.win_local_app_data = user.join("AppData/Local");
        r.win_local_app_data_low = user.join("AppData/LocalLow");
        r.win_documents = user.join("Documents");
        r.win_public = drive_c.join("users/Public");
        r.win_program_data = drive_c.join("ProgramData");
        r.win_dir = drive_c.join("windows");
        r.os_user_name = user_name;
        r.store_game_id = store_game_id;
        r.store_user_id = store_user_id;
        r
    }

    /// A native Linux build: no Windows roots at all.
    pub fn linux_native(
        install_dir: PathBuf,
        home: PathBuf,
        store_game_id: Option<String>,
        store_user_id: Option<String>,
    ) -> Roots {
        let mut r = Roots::base(install_dir, home, Os::Linux);
        r.os_user_name = std::env::var("USER").unwrap_or_default();
        r.store_game_id = store_game_id;
        r.store_user_id = store_user_id;
        r
    }

    /// The directory a literal placeholder names on this machine, or None when
    /// it does not exist on this OS (a `<winDir>` on native Linux).
    fn root_of(&self, placeholder: &str) -> Option<PathBuf> {
        let p = match placeholder {
            "<root>" => self.library_root.clone(),
            "<base>" => self.install_dir.clone(),
            "<home>" => self.home.clone(),
            "<winAppData>" => self.win_app_data.clone(),
            "<winLocalAppData>" => self.win_local_app_data.clone(),
            "<winLocalAppDataLow>" => self.win_local_app_data_low.clone(),
            "<winDocuments>" => self.win_documents.clone(),
            "<winPublic>" => self.win_public.clone(),
            "<winProgramData>" => self.win_program_data.clone(),
            "<winDir>" => self.win_dir.clone(),
            "<xdgData>" => self.xdg_data.clone(),
            "<xdgConfig>" => self.xdg_config.clone(),
            _ => return None,
        };
        if p.as_os_str().is_empty() {
            None
        } else {
            Some(p)
        }
    }

    /// Inline replacements for the placeholders that are not roots.
    fn inline(&self, placeholder: &str) -> Option<String> {
        match placeholder {
            "<game>" => Some(self.game_dir_name.clone()),
            "<osUserName>" if !self.os_user_name.is_empty() => Some(self.os_user_name.clone()),
            "<storeGameId>" => self.store_game_id.clone(),
            // Unknown store user id: a wildcard, matched on disk and stored
            // concretely (spec D95).
            "<storeUserId>" => Some(
                self.store_user_id
                    .clone()
                    .unwrap_or_else(|| "*".to_string()),
            ),
            _ => None,
        }
    }
}

/// Where a Wine or Proton prefix keeps its Windows drive and which user
/// folder the game writes to (R-C30 b). Heroic hands over the prefix root, in
/// which a Proton-made prefix nests the real one under `pfx/`; Steam hands
/// over `compatdata/<appid>/pfx`, which is already that inner folder. So
/// `<prefix>/pfx/drive_c` wins when it exists, `<prefix>/drive_c` otherwise.
/// Proton names the user `steamuser`; plain Wine names it after the Linux
/// user, so `steamuser` wins when its folder exists, then the Linux user's
/// folder, and `steamuser` is assumed when neither exists yet (a prefix not
/// yet run, which in practice is a Proton one).
pub fn prefix_layout(prefix: &Path, linux_user: &str) -> (PathBuf, String) {
    let nested = prefix.join("pfx").join("drive_c");
    let drive_c = if nested.is_dir() {
        nested
    } else {
        prefix.join("drive_c")
    };
    let users = drive_c.join("users");
    let user = if users.join("steamuser").is_dir() {
        "steamuser".to_string()
    } else if !linux_user.is_empty() && users.join(linux_user).is_dir() {
        linux_user.to_string()
    } else {
        "steamuser".to_string()
    };
    (drive_c, user)
}

/// Expands `%NAME%` references in a raw `REG_EXPAND_SZ` value through
/// `lookup` (R-C30 a). `None` when the value is empty or names a variable
/// `lookup` does not know, so the caller falls back to its default rather
/// than use a half-expanded path. A lone `%` with no closing partner is kept
/// as it is.
pub fn expand_known_folder(raw: &str, lookup: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => {
                out.push_str(&lookup(&after[..end])?);
                rest = &after[end + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    Some(PathBuf::from(out))
}

/// The Documents known folder (`HKCU\Software\Microsoft\Windows\
/// CurrentVersion\Explorer\User Shell Folders`, value `Personal`), which the
/// user may have moved to another drive or into OneDrive (R-C30 a). `None`
/// when the value is absent or cannot be expanded; `windows_native` then
/// falls back to `%USERPROFILE%\Documents`.
#[cfg(windows)]
fn known_documents() -> Option<PathBuf> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders")
        .ok()?;
    let raw: String = key.get_value("Personal").ok()?;
    expand_known_folder(&raw, |name| std::env::var(name).ok())
}

#[cfg(not(windows))]
fn known_documents() -> Option<PathBuf> {
    None
}

/// True when the stored path `stored` lies under `template` (ruling R-C26):
/// the heads are the same literal placeholder, then segment by segment each
/// template segment matches the path's. A template segment that is a whole
/// literal placeholder (`<game>`, `<osUserName>`, `<storeGameId>`) stays
/// literal in a stored path and must be equal; `<storeUserId>` and a
/// placeholder glued to text are stored by what they matched, so each counts
/// as a `*` for its one segment (the same `INLINE` set `expand` substitutes);
/// a glob segment (`*`, `?`, `[...]`, the characters `scan` expands) must
/// match the path segment; any other segment must be equal, ignoring ASCII
/// case (a Windows folder may be spelt either way). A path that goes on below
/// the last template segment matches too: the template named a directory.
/// Nothing else does: a path shorter than the template, another placeholder
/// at the head, or an unknown placeholder anywhere in the template.
pub fn template_matches(template: &str, stored: &str) -> bool {
    let tsegs: Vec<&str> = template.split('/').filter(|s| !s.is_empty()).collect();
    let psegs: Vec<&str> = stored.split('/').collect();
    let (Some(thead), Some(phead)) = (tsegs.first(), psegs.first()) else {
        return false;
    };
    if thead != phead || !LITERAL.contains(thead) || psegs.len() < tsegs.len() {
        return false;
    }
    tsegs[1..]
        .iter()
        .zip(&psegs[1..])
        .all(|(t, p)| segment_matches(t, p))
}

/// One template segment against one stored-path segment; see
/// `template_matches`.
fn segment_matches(t: &str, p: &str) -> bool {
    let whole = t.starts_with('<') && t.ends_with('>') && t.matches('<').count() == 1;
    if whole && LITERAL.contains(&t) {
        return t == p;
    }
    let pattern = if t.contains('<') {
        let mut s = t.to_string();
        for ph in INLINE {
            s = s.replace(ph, "*");
        }
        if s.contains('<') {
            return false;
        }
        s
    } else {
        t.to_string()
    };
    if !pattern.contains(['*', '?', '[']) {
        return pattern.eq_ignore_ascii_case(p);
    }
    compile_segment_glob(&pattern, true)
        .map(|re| re.is_match(p))
        .unwrap_or(false)
}

fn push_regex_class_char(out: &mut String, ch: char) {
    if matches!(ch, '\\' | '[' | ']' | '&' | '~' | '^' | '-') {
        out.push('\\');
    }
    out.push(ch);
}

/// Compila um glob de segmento unico (`*`, `?`, `[...]`, `[!...]`) para regex
/// sem atravessar separadores de caminho (`/` ou `\`).
pub(crate) fn compile_segment_glob(pattern: &str, case_insensitive: bool) -> Option<regex::Regex> {
    let mut re = String::with_capacity(pattern.len() * 2 + 4);
    re.push('^');
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' => {
                while chars.peek() == Some(&'*') {
                    chars.next();
                }
                re.push_str(r"[^/\\]*");
            }
            '?' => re.push_str(r"[^/\\]"),
            '[' => {
                let negated = matches!(chars.peek(), Some('!' | '^'));
                if negated {
                    chars.next();
                }
                let mut items = Vec::new();
                let mut closed = false;
                while let Some(ch) = chars.next() {
                    if ch == ']' && !items.is_empty() {
                        closed = true;
                        break;
                    }
                    if ch == '\\' {
                        if let Some(esc) = chars.next() {
                            items.push(esc);
                        } else {
                            items.push('\\');
                        }
                    } else {
                        items.push(ch);
                    }
                }
                if !closed {
                    return None;
                }
                let mut class = String::with_capacity(items.len() * 2);
                let mut idx = 0;
                while idx < items.len() {
                    if idx + 2 < items.len() && items[idx + 1] == '-' {
                        if items[idx] != '-' && items[idx + 2] == '-' {
                            // `a--b` dentro de `[...]` no glob sao hifens literais,
                            // nao o operador de subtracao de conjunto do `regex`.
                            push_regex_class_char(&mut class, items[idx]);
                            push_regex_class_char(&mut class, '-');
                            push_regex_class_char(&mut class, '-');
                            idx += 3;
                        } else if items[idx] <= items[idx + 2] {
                            push_regex_class_char(&mut class, items[idx]);
                            class.push('-');
                            push_regex_class_char(&mut class, items[idx + 2]);
                            idx += 3;
                        } else {
                            return None;
                        }
                    } else {
                        push_regex_class_char(&mut class, items[idx]);
                        idx += 1;
                    }
                }
                re.push_str("[[");
                if negated {
                    re.push('^');
                }
                re.push_str(&class);
                re.push_str(r"]&&[^/\\]]");
            }
            '\\' => {
                if let Some(esc) = chars.next() {
                    re.push_str(&regex::escape(&esc.to_string()));
                } else {
                    re.push_str(r"\\");
                }
            }
            other => re.push_str(&regex::escape(&other.to_string())),
        }
    }
    re.push('$');
    regex::RegexBuilder::new(&re)
        .case_insensitive(case_insensitive)
        .dot_matches_new_line(true)
        .build()
        .ok()
}

fn slashes(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

#[derive(Debug, Clone)]
pub struct Expanded {
    pub template: String,
    /// The directory the first placeholder names; every match must stay under it.
    pub root: PathBuf,
    /// An absolute glob pattern with `/` separators.
    pub pattern: String,
}

/// A template's first segment must be a placeholder; the rest may hold more
/// inline placeholders and glob characters. None means "not on this OS".
pub fn expand(template: &str, roots: &Roots) -> Option<Expanded> {
    let (head, tail) = match template.split_once('/') {
        Some((h, t)) => (h, Some(t)),
        None => (template, None),
    };
    let root = roots.root_of(head)?;
    let mut pattern = slashes(&root);
    if let Some(tail) = tail {
        let mut rest = String::new();
        for seg in tail.split('/') {
            let seg = if seg.starts_with('<') && seg.ends_with('>') {
                roots.inline(seg)?
            } else if seg.contains('<') {
                // A placeholder glued to text, e.g. "<storeUserId>_backup".
                let mut s = seg.to_string();
                for ph in INLINE {
                    if s.contains(ph) {
                        s = s.replace(ph, &roots.inline(ph)?);
                    }
                }
                if s.contains('<') {
                    return None;
                }
                s
            } else {
                seg.to_string()
            };
            rest.push('/');
            rest.push_str(&seg);
        }
        pattern.push_str(&rest);
    }
    Some(Expanded {
        template: template.to_string(),
        root,
        pattern,
    })
}

/// The D95 stored path: the template's placeholder segments literal, its
/// wildcard segments replaced by what they matched, and the file's path below
/// the matched directory appended.
pub fn stored_path(
    template: &str,
    matched_dir: &Path,
    file: &Path,
    roots: &Roots,
) -> Result<String, Error> {
    let below = file.strip_prefix(matched_dir).map_err(|_| {
        Error::Path(format!(
            "{} is not under {}",
            file.display(),
            matched_dir.display()
        ))
    })?;
    let mut parts: Vec<String> = Vec::new();
    let tsegs: Vec<&str> = template.split('/').collect();
    let (head, tail) = (tsegs[0], &tsegs[1..]);
    if !LITERAL.contains(&head) {
        return Err(Error::Path(format!(
            "template must start with a literal placeholder: {template}"
        )));
    }
    parts.push(head.to_string());
    // Concrete segments of the matched directory below its root, aligned with
    // the template's tail (globs and inline placeholders expand to exactly one
    // segment each, so the counts agree).
    let root = roots
        .root_of(head)
        .ok_or_else(|| Error::Path(format!("{head} has no root on this machine")))?;
    let concrete = matched_dir.strip_prefix(&root).map_err(|_| {
        Error::Path(format!(
            "{} is not under {}",
            matched_dir.display(),
            root.display()
        ))
    })?;
    let csegs: Vec<String> = concrete
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().to_string()),
            _ => None,
        })
        .collect();
    if csegs.len() != tail.len() {
        return Err(Error::Path(format!(
            "{} does not align with template {template}",
            matched_dir.display()
        )));
    }
    for (t, c) in tail.iter().zip(csegs.iter()) {
        // A literal placeholder (including <game>, <osUserName> and
        // <storeGameId>, which differ per machine or per store and the
        // restoring side knows its own) stays literal; everything else -
        // a wildcard segment, or the concrete <storeUserId> - is stored by
        // what it matched.
        parts.push(if LITERAL.contains(t) {
            t.to_string()
        } else {
            c.clone()
        });
    }
    for c in below.components() {
        match c {
            Component::Normal(s) => parts.push(s.to_string_lossy().to_string()),
            _ => {
                return Err(Error::Path(
                    "file path below the match has a non-normal component".into(),
                ))
            }
        }
    }
    let joined = parts.join("/");
    if joined.chars().count() > 512 {
        return Err(Error::Path("stored path exceeds 512 characters".into()));
    }
    if joined.chars().any(|c| c.is_ascii_control()) || joined.contains('\\') {
        return Err(Error::Path(
            "stored path carries a control character or a backslash".into(),
        ));
    }
    Ok(joined)
}

/// The reverse of `stored_path` on this machine. Refuses anything that could
/// leave the placeholder's root (spec NFR-1).
pub fn local_path(stored: &str, roots: &Roots) -> Result<PathBuf, Error> {
    if stored.contains('\\') || stored.chars().any(|c| c.is_ascii_control()) {
        return Err(Error::Path(
            "stored path carries a control character or a backslash".into(),
        ));
    }
    let mut segs = stored.split('/');
    let head = segs.next().unwrap_or("");
    if !LITERAL.contains(&head) {
        return Err(Error::Path(format!(
            "stored path must start with a literal placeholder: {stored}"
        )));
    }
    let root = roots
        .root_of(head)
        .ok_or_else(|| Error::Path(format!("{head} has no root on this machine")))?;
    let mut out = root.clone();
    let mut depth = 0usize;
    for seg in segs {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(Error::Path(format!(
                "stored path has an empty or dot segment: {stored}"
            )));
        }
        let seg = if seg.starts_with('<') && seg.ends_with('>') {
            roots
                .inline(seg)
                .ok_or_else(|| Error::Path(format!("{seg} cannot resolve here")))?
        } else {
            seg.to_string()
        };
        if seg == "*" {
            return Err(Error::Path("a stored path cannot carry a wildcard".into()));
        }
        out.push(&seg);
        depth += 1;
    }
    if depth == 0 {
        return Err(Error::Path("stored path names no file".into()));
    }
    // Belt and braces: after joining, the result must still start with the root.
    if !out.starts_with(&root) {
        return Err(Error::Path("resolved path escaped its root".into()));
    }
    Ok(out)
}

/// A rule applies when any of its `when` entries matches, or when it has none.
/// Proton counts as Windows: the game is a Windows build (spec Task 3.5).
pub fn rule_applies(when: &[When], os: Os, store: &str) -> bool {
    if when.is_empty() {
        return true;
    }
    when.iter().any(|w| {
        let os_ok = match w.os.as_deref() {
            None => true,
            Some("windows") => matches!(os, Os::Windows | Os::Proton),
            Some("linux") => os == Os::Linux,
            Some(_) => false,
        };
        let store_ok = w.store.as_deref().is_none_or(|s| s == store);
        os_ok && store_ok
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn win() -> Roots {
        let mut r = Roots::windows_native(
            PathBuf::from(r"D:\Steam\steamapps\common\Cyberpunk 2077"),
            Some("1091500".into()),
            Some("76561198012345".into()),
        );
        r.home = PathBuf::from(r"C:\Users\ed");
        r.win_app_data = PathBuf::from(r"C:\Users\ed\AppData\Roaming");
        r.win_local_app_data = PathBuf::from(r"C:\Users\ed\AppData\Local");
        r.win_local_app_data_low = PathBuf::from(r"C:\Users\ed\AppData\LocalLow");
        r.win_documents = PathBuf::from(r"C:\Users\ed\Documents");
        r.os_user_name = "ed".into();
        r
    }

    fn deck() -> Roots {
        Roots::proton(
            PathBuf::from("/home/deck/.local/share/Steam/steamapps/common/Cyberpunk 2077"),
            PathBuf::from("/home/deck/.local/share/Steam/steamapps/compatdata/1091500/pfx"),
            PathBuf::from("/home/deck"),
            Some("1091500".into()),
            Some("76561198012345".into()),
        )
    }

    #[test]
    fn expands_windows_placeholders_from_the_roots() {
        let e = expand("<winDocuments>/CD Projekt Red/Cyberpunk 2077", &win()).unwrap();
        assert_eq!(e.root, PathBuf::from(r"C:\Users\ed\Documents"));
        assert_eq!(
            e.pattern,
            "C:/Users/ed/Documents/CD Projekt Red/Cyberpunk 2077"
        );
        let e = expand("<base>/saves/*.sav", &win()).unwrap();
        assert_eq!(
            e.pattern,
            "D:/Steam/steamapps/common/Cyberpunk 2077/saves/*.sav"
        );
        let e = expand("<winAppData>/Game/<storeUserId>/slot?.sav", &win()).unwrap();
        assert_eq!(
            e.pattern,
            "C:/Users/ed/AppData/Roaming/Game/76561198012345/slot?.sav"
        );
    }

    #[test]
    fn proton_maps_windows_placeholders_into_the_prefix_and_linux_ones_into_home() {
        let d = deck();
        assert_eq!(expand("<winDocuments>/X", &d).unwrap().pattern, "/home/deck/.local/share/Steam/steamapps/compatdata/1091500/pfx/drive_c/users/steamuser/Documents/X");
        assert_eq!(expand("<winAppData>/X", &d).unwrap().pattern, "/home/deck/.local/share/Steam/steamapps/compatdata/1091500/pfx/drive_c/users/steamuser/AppData/Roaming/X");
        assert_eq!(
            expand("<xdgConfig>/X", &d).unwrap().pattern,
            "/home/deck/.config/X"
        );
        assert_eq!(
            expand("<base>/X", &d).unwrap().pattern,
            "/home/deck/.local/share/Steam/steamapps/common/Cyberpunk 2077/X"
        );
    }

    #[test]
    fn unresolvable_placeholders_skip_the_template() {
        let mut w = win();
        w.store_user_id = None;
        // A store user id we do not know becomes a wildcard, never a skip.
        assert_eq!(
            expand("<winAppData>/G/<storeUserId>/s.sav", &w)
                .unwrap()
                .pattern,
            "C:/Users/ed/AppData/Roaming/G/*/s.sav"
        );
        assert!(expand(
            "<winDir>/x",
            &Roots::linux_native(PathBuf::from("/g"), PathBuf::from("/home/deck"), None, None)
        )
        .is_none());
        assert!(expand("<bogus>/x", &win()).is_none());
    }

    #[test]
    fn stored_path_keeps_placeholders_literal_and_store_user_id_concrete() {
        let d = deck();
        let s = stored_path(
            "<winAppData>/Game/<storeUserId>/saves",
            Path::new("/home/deck/.local/share/Steam/steamapps/compatdata/1091500/pfx/drive_c/users/steamuser/AppData/Roaming/Game/76561198012345/saves"),
            Path::new("/home/deck/.local/share/Steam/steamapps/compatdata/1091500/pfx/drive_c/users/steamuser/AppData/Roaming/Game/76561198012345/saves/slot2.sav"),
            &d,
        )
        .unwrap();
        assert_eq!(s, "<winAppData>/Game/76561198012345/saves/slot2.sav");
        let s = stored_path(
            "<base>/profiles/*/saves",
            Path::new("/home/deck/.local/share/Steam/steamapps/common/Cyberpunk 2077/profiles/default/saves"),
            Path::new("/home/deck/.local/share/Steam/steamapps/common/Cyberpunk 2077/profiles/default/saves/a.sav"),
            &d,
        )
        .unwrap();
        assert_eq!(s, "<base>/profiles/default/saves/a.sav");

        #[cfg(windows)]
        {
            let w = win();
            let s = stored_path(
                "<winAppData>/Game/<storeUserId>/saves",
                Path::new(r"C:\Users\ed\AppData\Roaming\Game\76561198012345\saves"),
                Path::new(r"C:\Users\ed\AppData\Roaming\Game\76561198012345\saves\slot2.sav"),
                &w,
            )
            .unwrap();
            assert_eq!(s, "<winAppData>/Game/76561198012345/saves/slot2.sav");
            let s = stored_path(
                "<winDocuments>/CD Projekt Red/Cyberpunk 2077",
                Path::new(r"C:\Users\ed\Documents\CD Projekt Red\Cyberpunk 2077"),
                Path::new(
                    r"C:\Users\ed\Documents\CD Projekt Red\Cyberpunk 2077\ManualSave-0\sav.dat",
                ),
                &w,
            )
            .unwrap();
            assert_eq!(
                s,
                "<winDocuments>/CD Projekt Red/Cyberpunk 2077/ManualSave-0/sav.dat"
            );
            // A wildcard directory is stored by its concrete match.
            let s = stored_path(
                "<base>/profiles/*/saves",
                Path::new(r"D:\Steam\steamapps\common\Cyberpunk 2077\profiles\default\saves"),
                Path::new(r"D:\Steam\steamapps\common\Cyberpunk 2077\profiles\default\saves\a.sav"),
                &w,
            )
            .unwrap();
            assert_eq!(s, "<base>/profiles/default/saves/a.sav");
        }
    }

    #[test]
    fn round_trips_a_windows_path_into_a_proton_prefix() {
        let stored = "<winDocuments>/CD Projekt Red/Cyberpunk 2077/ManualSave-0/sav.dat";
        assert_eq!(local_path(stored, &deck()).unwrap(), PathBuf::from("/home/deck/.local/share/Steam/steamapps/compatdata/1091500/pfx/drive_c/users/steamuser/Documents/CD Projekt Red/Cyberpunk 2077/ManualSave-0/sav.dat"));
        #[cfg(windows)]
        assert_eq!(
            local_path(stored, &win()).unwrap(),
            PathBuf::from(
                r"C:\Users\ed\Documents\CD Projekt Red\Cyberpunk 2077\ManualSave-0\sav.dat"
            )
        );
    }

    #[test]
    fn local_path_refuses_traversal_and_unknown_roots() {
        for bad in [
            "<winDocuments>/../Windows/x",
            "<winDocuments>/a/../../x",
            "C:/abs/x",
            "/abs/x",
            "<storeUserId>/x",
            "<bogus>/x",
            "<winDocuments>",
            "<winDocuments>/a\\b",
        ] {
            assert!(local_path(bad, &win()).is_err(), "{bad} must be refused");
        }
    }

    #[test]
    fn template_matching_keeps_snapshot_paths_inside_the_game() {
        let t = "<winDocuments>/Studio/Game";
        assert!(template_matches(t, "<winDocuments>/Studio/Game/a.sav"));
        assert!(template_matches(t, "<winDocuments>/studio/GAME/sub/b.sav"));
        assert!(!template_matches(
            t,
            "<winAppData>/Microsoft/Windows/Start Menu/Programs/Startup/x.vbs"
        ));
        assert!(!template_matches(t, "<winDocuments>/Studio/Other/a.sav"));
        assert!(!template_matches(t, "<winDocuments>/Studio"));
        // Globs and stored-by-match placeholders.
        let g = "<winAppData>/Game/<storeUserId>/slot?.sav";
        assert!(template_matches(
            g,
            "<winAppData>/Game/76561198012345/slot2.sav"
        ));
        assert!(!template_matches(g, "<winAppData>/Game/7656/save.sav"));
        let w = "<base>/profiles/*/saves";
        assert!(template_matches(w, "<base>/profiles/default/saves/a.sav"));
        assert!(!template_matches(w, "<base>/profiles/default/cfg/a.sav"));
        // Literal placeholders stay literal in the stored path.
        let l = "<home>/.local/share/<game>";
        assert!(template_matches(l, "<home>/.local/share/<game>/s.dat"));
        assert!(!template_matches(l, "<home>/.local/share/other/s.dat"));
        assert!(!template_matches(
            "<xdgConfig>/<bogus>",
            "<xdgConfig>/autostart/x.desktop"
        ));
        assert!(template_matches(
            "<winDocuments>/My Games/<storeUserId>_backup",
            "<winDocuments>/My Games/42_backup/s.sav"
        ));
    }

    #[test]
    fn compile_segment_glob_escapes_nested_regex_class_operators() {
        let open_bracket = compile_segment_glob("slot[[]1", false).expect("[[] must compile");
        assert!(open_bracket.is_match("slot[1"));
        assert!(!open_bracket.is_match("slota1"));

        let close_bracket = compile_segment_glob("slot[]a]1", false).expect("[]a] must compile");
        assert!(close_bracket.is_match("slot]1"));
        assert!(close_bracket.is_match("slota1"));

        let double_amp = compile_segment_glob("a[x&&y]b", false).expect("[x&&y] must compile");
        assert!(double_amp.is_match("axb"));
        assert!(double_amp.is_match("a&b"));
        assert!(double_amp.is_match("ayb"));

        let double_dash = compile_segment_glob("a[x--y]b", false).expect("[x--y] must compile");
        assert!(double_dash.is_match("axb"));
        assert!(double_dash.is_match("a-b"));
        assert!(double_dash.is_match("ayb"));
        assert!(!double_dash.is_match("a0b"));

        let double_tilde = compile_segment_glob("a[x~~y]b", false).expect("[x~~y] must compile");
        assert!(double_tilde.is_match("axb"));
        assert!(double_tilde.is_match("a~b"));
        assert!(double_tilde.is_match("ayb"));

        let ascii_span = compile_segment_glob("[--0]", false).expect("[--0] must compile");
        assert!(ascii_span.is_match("-"));
        assert!(ascii_span.is_match("0"));
        assert!(!ascii_span.is_match("/"), "never crosses path separator");

        let negated = compile_segment_glob("[![a]", false).expect("[![a] must compile");
        assert!(negated.is_match("b"));
        assert!(!negated.is_match("["));
        assert!(!negated.is_match("a"));
        assert!(!negated.is_match("/"));

        assert!(compile_segment_glob("unclosed[abc", false).is_none());
    }

    #[test]
    fn known_folder_values_expand_their_variables() {
        let lookup = |name: &str| match name {
            "USERPROFILE" => Some(r"C:\Users\ed".to_string()),
            "OneDrive" => Some(r"C:\Users\ed\OneDrive".to_string()),
            _ => None,
        };
        assert_eq!(
            expand_known_folder(r"%USERPROFILE%\Documents", lookup),
            Some(PathBuf::from(r"C:\Users\ed\Documents"))
        );
        assert_eq!(
            expand_known_folder(r"%OneDrive%\Documentos", lookup),
            Some(PathBuf::from(r"C:\Users\ed\OneDrive\Documentos"))
        );
        // A folder moved to another drive is stored without variables.
        assert_eq!(
            expand_known_folder(r"D:\Docs", lookup),
            Some(PathBuf::from(r"D:\Docs"))
        );
        // An unknown variable or an empty value: the caller falls back.
        assert_eq!(expand_known_folder(r"%NOPE%\Documents", lookup), None);
        assert_eq!(expand_known_folder("  ", lookup), None);
    }

    #[test]
    fn prefix_layout_finds_nested_proton_prefixes_and_wine_users() {
        let d = tempfile::TempDir::new().unwrap();
        // Heroic with Proton: <prefix>/pfx/drive_c, user steamuser.
        let heroic = d.path().join("heroic");
        std::fs::create_dir_all(heroic.join("pfx/drive_c/users/steamuser")).unwrap();
        assert_eq!(
            prefix_layout(&heroic, "deck"),
            (heroic.join("pfx").join("drive_c"), "steamuser".to_string())
        );
        // Plain Wine: <prefix>/drive_c, user named after the Linux user.
        let wine = d.path().join("wine");
        std::fs::create_dir_all(wine.join("drive_c/users/deck")).unwrap();
        assert_eq!(
            prefix_layout(&wine, "deck"),
            (wine.join("drive_c"), "deck".to_string())
        );
        // Steam's compatdata/<id>/pfx is already the inner folder.
        let steam = d.path().join("compatdata/1/pfx");
        std::fs::create_dir_all(steam.join("drive_c/users/steamuser")).unwrap();
        assert_eq!(
            prefix_layout(&steam, "deck"),
            (steam.join("drive_c"), "steamuser".to_string())
        );
        // Roots::proton uses the layout: Heroic's nested prefix.
        let r = Roots::proton(
            PathBuf::from("/g"),
            heroic.clone(),
            PathBuf::from("/home/deck"),
            None,
            None,
        );
        assert_eq!(
            r.win_documents,
            heroic.join("pfx/drive_c/users/steamuser").join("Documents")
        );
    }

    #[test]
    fn when_rules_treat_proton_as_windows_and_compare_the_store() {
        let w = |os: &str, store: Option<&str>| When {
            os: Some(os.into()),
            store: store.map(String::from),
        };
        assert!(rule_applies(&[w("windows", None)], Os::Proton, "steam"));
        assert!(rule_applies(&[w("windows", None)], Os::Windows, "gog"));
        assert!(!rule_applies(&[w("linux", None)], Os::Proton, "steam"));
        assert!(rule_applies(&[w("linux", None)], Os::Linux, "steam"));
        assert!(rule_applies(
            &[w("windows", Some("steam"))],
            Os::Windows,
            "steam"
        ));
        assert!(!rule_applies(
            &[w("windows", Some("gog"))],
            Os::Windows,
            "steam"
        ));
        assert!(
            rule_applies(&[], Os::Linux, "gog"),
            "no constraint means everywhere"
        );
        assert!(
            rule_applies(&[w("mac", None), w("windows", None)], Os::Windows, "epic"),
            "any matching constraint suffices"
        );
    }
}
