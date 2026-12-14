//! Esquema e índice de busca do manifesto Ludusavi (`schema.yaml` /
//! `schema.strict.yaml`), conforme especificação oficial upstream:
//! <https://github.com/mtkennerly/ludusavi-manifest>.

use crate::Error;
use serde::{Deserialize, Serialize};
use sha2::Digest;
use std::collections::BTreeMap;
use std::io::Read;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct When {
    #[serde(default)]
    pub os: Option<String>,
    #[serde(default)]
    pub store: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct FileRule {
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub when: Vec<When>,
}

/// Whether the game's own store already syncs its saves. Serialised as is
/// into the engine's `GameView.cloud_flags` for the window.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
pub struct Cloud {
    #[serde(default)]
    pub steam: bool,
    #[serde(default)]
    pub gog: bool,
    #[serde(default)]
    pub epic: bool,
}

/// Ids may arrive as JSON integers or, after a float round trip somewhere in
/// the mirror pipeline, as floats such as `1091500.0`. Accept both forms, but
/// only when the value is a whole, non-negative number that fits in a
/// `u64`: a negative number, a fraction, an overflow, or anything that is
/// not a number at all is a parse error naming the offending field.
fn id_from_value(field: &str, v: &serde_json::Value) -> Result<u64, String> {
    match v {
        serde_json::Value::Number(n) => {
            if let Some(u) = n.as_u64() {
                return Ok(u);
            }
            if let Some(f) = n.as_f64() {
                // `u64::MAX as f64` rounds up to 2^64, so a `<=` bound would let
                // 2^64 itself through and saturate on the cast; the strict bound
                // against 2^64 keeps every accepted value inside u64.
                const TWO_POW_64: f64 = 18446744073709551616.0;
                if f.is_finite() && f >= 0.0 && f.fract() == 0.0 && f < TWO_POW_64 {
                    return Ok(f as u64);
                }
            }
            Err(format!(
                "{field}: id must be a whole non-negative number that fits in 64 bits, got {n}"
            ))
        }
        other => Err(format!("{field}: expected a number for id, got {other}")),
    }
}

fn de_opt_id<'de, D>(deserializer: D, field: &'static str) -> Result<Option<u64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value: Option<serde_json::Value> = Option::deserialize(deserializer)?;
    match value {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(v) => id_from_value(field, &v)
            .map(Some)
            .map_err(serde::de::Error::custom),
    }
}

fn de_id_vec<'de, D>(deserializer: D, field: &'static str) -> Result<Vec<u64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let values: Vec<serde_json::Value> = Vec::deserialize(deserializer)?;
    values
        .iter()
        .map(|v| id_from_value(field, v))
        .collect::<Result<Vec<_>, _>>()
        .map_err(serde::de::Error::custom)
}

fn de_steam_id<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    de_opt_id(deserializer, "steam.id")
}

fn de_gog_id<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    de_opt_id(deserializer, "gog.id")
}

fn de_steam_extra<'de, D>(deserializer: D) -> Result<Vec<u64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    de_id_vec(deserializer, "id.steamExtra")
}

fn de_gog_extra<'de, D>(deserializer: D) -> Result<Vec<u64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    de_id_vec(deserializer, "id.gogExtra")
}

/// Upstream shape of one entry; `RawEntry` is what the JSON holds, `ManifestEntry`
/// is the flattened form the engine works with.
#[derive(Debug, Deserialize, Default)]
struct RawId {
    #[serde(rename = "steamExtra", default, deserialize_with = "de_steam_extra")]
    steam_extra: Vec<u64>,
    #[serde(rename = "gogExtra", default, deserialize_with = "de_gog_extra")]
    gog_extra: Vec<u64>,
}

#[derive(Debug, Deserialize, Default)]
struct RawSteamStore {
    #[serde(default, deserialize_with = "de_steam_id")]
    id: Option<u64>,
}

#[derive(Debug, Deserialize, Default)]
struct RawGogStore {
    #[serde(default, deserialize_with = "de_gog_id")]
    id: Option<u64>,
}

#[derive(Debug, Deserialize, Default)]
struct RawEntry {
    #[serde(default)]
    files: BTreeMap<String, FileRule>,
    #[serde(default)]
    registry: BTreeMap<String, serde_json::Value>,
    #[serde(rename = "installDir", default)]
    install_dir: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    steam: RawSteamStore,
    #[serde(default)]
    gog: RawGogStore,
    #[serde(default)]
    id: RawId,
    #[serde(default)]
    cloud: Cloud,
    #[serde(default)]
    launch: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    unsupported: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ManifestEntry {
    pub files: BTreeMap<String, FileRule>,
    pub registry: BTreeMap<String, serde_json::Value>,
    pub install_dir: Vec<String>,
    /// Primary id first, then id.steamExtra.
    pub steam_ids: Vec<u64>,
    pub gog_ids: Vec<u64>,
    pub cloud: Cloud,
    pub launch: Vec<String>,
    pub unsupported: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawDoc {
    rev: String,
    entries: BTreeMap<String, RawEntry>,
}

#[derive(Debug, Clone, Default)]
pub struct Manifest {
    pub rev: String,
    pub entries: BTreeMap<String, ManifestEntry>,
    steam: BTreeMap<u64, String>,
    gog: BTreeMap<u64, String>,
    install_dirs: BTreeMap<String, String>,
    titles: BTreeMap<String, String>,
}

/// True for a Unicode combining diacritical mark in the Latin/Greek/Cyrillic
/// block (U+0300 to U+036F) that NFKD split off a base letter, e.g. the
/// acute accent that "é" decomposes into. Deliberately narrow: a Japanese
/// dakuten (voiced-sound mark, U+3099/U+309A) sits outside this range, so it
/// survives here and gets recomposed onto its base kana by the later NFC
/// pass instead of being dropped and leaving the kana unvoiced.
fn is_combining_mark(c: char) -> bool {
    ('\u{0300}'..='\u{036F}').contains(&c)
}

/// The ASCII apostrophe and its common Unicode look-alikes (curly quotes,
/// backtick, spacing acute accent used as a quote mark). These vanish from a
/// normalised title entirely rather than becoming a separator.
fn is_apostrophe_like(c: char) -> bool {
    matches!(
        c,
        '\u{0027}' | '\u{2019}' | '\u{2018}' | '\u{0060}' | '\u{00B4}'
    )
}

/// Lowercase, letters and digits from any script, single spaces.
///
/// Apostrophe-like characters are stripped first, before any Unicode
/// normalisation: `´` (U+00B4) has its own NFKD compatibility decomposition
/// into a plain space plus a combining accent, so folding it before removal
/// would leave a space behind; removing it up front avoids that.
///
/// What is left is then NFKD-decomposed, has only the narrow Latin-script
/// combining-mark range (U+0300-U+036F) dropped, and is NFC-recomposed.
/// Diacritics fold onto their base letter rather than dropping the letter
/// entirely, so "Café" becomes "cafe" and "Pokémon" and "Pokemon" normalise
/// the same way. Non-Latin letters survive rather than being treated as
/// punctuation, and critically a Japanese dakuten - which NFKD splits off
/// into a mark outside the dropped range - recomposes back onto its base
/// kana via NFC instead of leaving it stranded as a spurious separator, so
/// "ドラゴンクエスト" normalises to itself.
///
/// Every remaining run of non-alphanumeric characters becomes a single
/// space; "Baldur's Gate 3: Deluxe!" becomes "baldurs gate 3 deluxe" (the
/// apostrophe already gone, the colon and the trailing "!" each collapsing
/// to one space, trimmed at the end).
pub fn normalise_title(s: &str) -> String {
    let stripped: String = s.chars().filter(|c| !is_apostrophe_like(*c)).collect();
    let folded: String = stripped
        .nfkd()
        .filter(|c| !is_combining_mark(*c))
        .nfc()
        .collect();

    let mut out = String::with_capacity(folded.len());
    let mut boundary = true;
    for c in folded.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
            boundary = false;
        } else if !out.is_empty() && !boundary {
            out.push(' ');
            boundary = true;
        }
    }
    out.trim_end().to_string()
}

/// The longest slug the server accepts after `title:` (ruling R-C3: the
/// game-key column is `VARCHAR(64)`).
const SLUG_MAX_BYTES: usize = 58;

/// Below this many characters an ASCII slug says too little to tell two
/// games apart, so the hash form is used instead.
const SLUG_MIN_CHARS: usize = 3;

/// The server accepts only `[a-z0-9-]` after `title:`, at most 58 bytes, with
/// no hyphen at either end (ruling R-C27). The normalised title is folded to
/// ASCII: NFKD splits accented letters off their marks, full case folding
/// turns `ß` into `ss`, every ASCII letter or digit is kept and every run of
/// anything else becomes one `-`. When fewer than three characters survive
/// (a title in kana, or "Ørn", whose stroked O has no decomposition), the
/// slug is `h-` plus the first 16 hex digits of the sha256 of the normalised
/// title, which every device computes the same way. The result is cut at 58
/// bytes (every byte is ASCII by then) and loses a trailing `-` the cut may
/// have left.
fn slug(s: &str) -> String {
    let normalised = normalise_title(s);
    let mut out = String::with_capacity(normalised.len());
    let mut pending_dash = false;
    for c in normalised.nfkd() {
        // `to_uppercase` then `to_lowercase` is full case folding for the
        // letters that matter here: `ß` becomes "SS" and then "ss".
        for f in c.to_uppercase().flat_map(char::to_lowercase) {
            if f.is_ascii_lowercase() || f.is_ascii_digit() {
                if pending_dash && !out.is_empty() {
                    out.push('-');
                }
                pending_dash = false;
                out.push(f);
            } else if !is_combining_mark(f) {
                pending_dash = true;
            }
        }
    }
    if out.chars().count() < SLUG_MIN_CHARS {
        let digest = hex::encode(sha2::Sha256::digest(normalised.as_bytes()));
        return format!("h-{}", &digest[..16]);
    }
    out.truncate(SLUG_MAX_BYTES);
    out.trim_end_matches('-').to_string()
}

impl ManifestEntry {
    /// Why the engine cannot carry this game's saves, if it cannot: the
    /// manifest's own `unsupported` marker, or `registry_only` for an entry
    /// that names registry keys and no files (spec D96).
    pub fn unsupported_reason(&self) -> Option<String> {
        if let Some(r) = &self.unsupported {
            return Some(r.clone());
        }
        if self.files.is_empty() && !self.registry.is_empty() {
            return Some("registry_only".into());
        }
        None
    }
}

/// Spec D94: the key is a property of the manifest entry, not of the store the
/// game was found in.
pub fn game_key(name: &str, entry: &ManifestEntry) -> String {
    if let Some(id) = entry.steam_ids.first() {
        return format!("steam:{id}");
    }
    if let Some(id) = entry.gog_ids.first() {
        return format!("gog:{id}");
    }
    format!("title:{}", slug(name))
}

impl Manifest {
    pub fn parse_gzip(bytes: &[u8]) -> Result<Manifest, Error> {
        let mut dec = flate2::read::GzDecoder::new(bytes);
        let mut raw = Vec::new();
        dec.read_to_end(&mut raw)
            .map_err(|e| Error::Manifest(format!("gunzip: {e}")))?;
        Self::parse_json(&raw)
    }

    pub fn parse_json(bytes: &[u8]) -> Result<Manifest, Error> {
        let doc: RawDoc =
            serde_json::from_slice(bytes).map_err(|e| Error::Manifest(format!("json: {e}")))?;
        let mut m = Manifest {
            rev: doc.rev,
            ..Default::default()
        };
        for (name, raw) in doc.entries {
            let mut steam_ids = Vec::new();
            if let Some(id) = raw.steam.id {
                steam_ids.push(id);
            }
            steam_ids.extend(raw.id.steam_extra);
            let mut gog_ids = Vec::new();
            if let Some(id) = raw.gog.id {
                gog_ids.push(id);
            }
            gog_ids.extend(raw.id.gog_extra);
            let entry = ManifestEntry {
                files: raw.files,
                registry: raw.registry,
                install_dir: raw.install_dir.keys().cloned().collect(),
                steam_ids,
                gog_ids,
                cloud: raw.cloud,
                launch: raw.launch.keys().cloned().collect(),
                unsupported: raw.unsupported,
            };
            for id in &entry.steam_ids {
                m.steam.entry(*id).or_insert_with(|| name.clone());
            }
            for id in &entry.gog_ids {
                m.gog.entry(*id).or_insert_with(|| name.clone());
            }
            for d in &entry.install_dir {
                m.install_dirs
                    .entry(normalise_title(d))
                    .or_insert_with(|| name.clone());
            }
            m.titles
                .entry(normalise_title(&name))
                .or_insert_with(|| name.clone());
            m.entries.insert(name, entry);
        }
        Ok(m)
    }

    fn get<'a>(&'a self, name: &'a str) -> Option<(&'a str, &'a ManifestEntry)> {
        self.entries
            .get_key_value(name)
            .map(|(k, v)| (k.as_str(), v))
    }

    pub fn by_steam(&self, appid: u64) -> Option<(&str, &ManifestEntry)> {
        self.steam.get(&appid).and_then(|n| self.get(n))
    }

    pub fn by_gog(&self, id: u64) -> Option<(&str, &ManifestEntry)> {
        self.gog.get(&id).and_then(|n| self.get(n))
    }

    pub fn by_install_dir(&self, dir_name: &str) -> Option<(&str, &ManifestEntry)> {
        self.install_dirs
            .get(&normalise_title(dir_name))
            .and_then(|n| self.get(n))
    }

    pub fn by_title(&self, title: &str) -> Option<(&str, &ManifestEntry)> {
        self.titles
            .get(&normalise_title(title))
            .and_then(|n| self.get(n))
    }

    /// For the "No match" picker: prefix matches first, then substring, by name.
    pub fn search(&self, query: &str, limit: usize) -> Vec<&str> {
        let q = normalise_title(query);
        if q.is_empty() {
            return Vec::new();
        }
        let mut prefix: Vec<&str> = Vec::new();
        let mut inner: Vec<&str> = Vec::new();
        for (norm, name) in &self.titles {
            if norm.starts_with(&q) {
                prefix.push(name);
            } else if norm.contains(&q) {
                inner.push(name);
            }
        }
        prefix.extend(inner);
        prefix.truncate(limit);
        prefix
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/manifest_small.json");

    #[test]
    fn parses_the_mirror_document_and_indexes_by_store_ids() {
        let m = Manifest::parse_json(FIXTURE).unwrap();
        assert_eq!(m.rev, "abc123def456");
        let (name, e) = m.by_steam(1091500).unwrap();
        assert_eq!(name, "Cyberpunk 2077");
        assert_eq!(
            e.steam_ids,
            vec![1091500, 1091501],
            "id.steamExtra joins the primary id"
        );
        assert_eq!(m.by_steam(1091501).unwrap().0, "Cyberpunk 2077");
        assert_eq!(m.by_gog(1423049312).unwrap().0, "Cyberpunk 2077");
        assert!(e.cloud.steam && e.cloud.gog && !e.cloud.epic);
        assert_eq!(e.launch, vec!["<base>/bin/x64/Cyberpunk2077.exe"]);
        assert_eq!(
            m.by_steam(22380).unwrap().1.unsupported.as_deref(),
            Some("registry_only")
        );
    }

    #[test]
    fn install_dir_and_title_matching_are_case_and_punctuation_insensitive() {
        let m = Manifest::parse_json(FIXTURE).unwrap();
        assert_eq!(
            m.by_install_dir("kena").unwrap().0,
            "Kena: Bridge of Spirits"
        );
        assert_eq!(
            m.by_install_dir("CYBERPUNK 2077").unwrap().0,
            "Cyberpunk 2077"
        );
        assert_eq!(
            m.by_title("kena bridge of spirits").unwrap().0,
            "Kena: Bridge of Spirits"
        );
        // Fix round 2, item 1: apostrophes vanish without a separator;
        // other punctuation (the colon, the trailing "!") still collapses
        // to a single space.
        assert_eq!(
            normalise_title("Baldur's Gate 3: Deluxe!"),
            "baldurs gate 3 deluxe"
        );
        assert!(m.by_title("nothing like this").is_none());
    }

    #[test]
    fn game_key_prefers_steam_then_gog_then_title() {
        let m = Manifest::parse_json(FIXTURE).unwrap();
        assert_eq!(
            game_key("Cyberpunk 2077", m.entries.get("Cyberpunk 2077").unwrap()),
            "steam:1091500"
        );
        assert_eq!(
            game_key(
                "Kena: Bridge of Spirits",
                m.entries.get("Kena: Bridge of Spirits").unwrap()
            ),
            "title:kena-bridge-of-spirits"
        );
        let mut e = m.entries.get("Cyberpunk 2077").unwrap().clone();
        e.steam_ids.clear();
        assert_eq!(game_key("Cyberpunk 2077", &e), "gog:1423049311");
    }

    #[test]
    fn search_ranks_prefix_matches_first_and_caps_the_list() {
        let m = Manifest::parse_json(FIXTURE).unwrap();
        let hits = m.search("st", 5);
        assert_eq!(hits.first().copied(), Some("Stardew Valley"));
        assert!(m.search("", 5).is_empty());
        assert!(m.search("valley", 1).len() <= 1);
    }

    #[test]
    fn unsupported_reason_names_the_marker_or_registry_only() {
        let m = Manifest::parse_json(FIXTURE).unwrap();
        assert_eq!(
            m.by_steam(22380).unwrap().1.unsupported_reason().as_deref(),
            Some("registry_only")
        );
        assert_eq!(m.by_steam(1091500).unwrap().1.unsupported_reason(), None);
        let mut e = ManifestEntry::default();
        e.registry
            .insert("HKEY_CURRENT_USER/Software/X".into(), serde_json::json!({}));
        assert_eq!(e.unsupported_reason().as_deref(), Some("registry_only"));
        e.files.insert("<base>/save".into(), FileRule::default());
        assert_eq!(e.unsupported_reason(), None);
        assert_eq!(
            serde_json::to_value(&m.by_steam(1091500).unwrap().1.cloud).unwrap(),
            serde_json::json!({ "steam": true, "gog": true, "epic": false })
        );
    }

    #[test]
    fn gzip_round_trip() {
        use flate2::{write::GzEncoder, Compression};
        use std::io::Write;
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(FIXTURE).unwrap();
        let gz = enc.finish().unwrap();
        assert_eq!(Manifest::parse_gzip(&gz).unwrap().entries.len(), 4);
    }

    /// Ruling R-C3: the server stores the game key in a 64-character column
    /// (`title:` plus a slug capped at 58 characters). A 120-character title
    /// must still produce a key that fits.
    #[test]
    fn title_key_is_at_most_64_chars() {
        let long_title: String = "A".repeat(120);
        assert_eq!(long_title.chars().count(), 120);
        let entry = ManifestEntry::default();
        let key = game_key(&long_title, &entry);
        assert!(key.starts_with("title:"));
        assert!(
            key.chars().count() <= 64,
            "key {key:?} is {} chars, expected at most 64",
            key.chars().count()
        );
    }

    /// The server's key rule (ruling R-C27): after `title:`, only
    /// `[a-z0-9-]`, at most 58 bytes, no leading or trailing `-`.
    fn assert_server_valid(key: &str) {
        let slug = key.strip_prefix("title:").expect("a title key");
        assert!(!slug.is_empty() && slug.len() <= 58, "{key:?}: length");
        assert!(
            slug.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
            "{key:?}: only [a-z0-9-]"
        );
        assert!(
            !slug.starts_with('-') && !slug.ends_with('-'),
            "{key:?}: no edge hyphen"
        );
    }

    #[test]
    fn title_keys_are_ascii_and_fall_back_to_a_hash() {
        let e = ManifestEntry::default();
        // A German sharp s case-folds to "ss".
        assert_eq!(game_key("Straße", &e), "title:strasse");
        // Kana keep nothing ASCII: the key is the hash form, the same on
        // every device.
        let dq = game_key("ドラゴンクエスト", &e);
        assert!(dq.starts_with("title:h-"), "{dq}");
        assert_eq!(dq.len(), "title:h-".len() + 16);
        assert_eq!(dq, game_key("ドラゴンクエスト", &e), "deterministic");
        assert_ne!(dq, game_key("ゼルダの伝説", &e));
        // "Ørn": the stroked O has no decomposition, so two ASCII letters
        // remain, fewer than three: the hash form too.
        let orn = game_key("Ørn", &e);
        assert!(orn.starts_with("title:h-"), "{orn}");
        for k in [
            game_key("Straße", &e),
            dq,
            orn,
            game_key("Pokémon: Édition Spéciale", &e),
            game_key(&"Ab-".repeat(40), &e),
            game_key(&"é".repeat(80), &e),
        ] {
            assert_server_valid(&k);
        }
        assert_eq!(
            game_key("Pokémon: Édition Spéciale", &e),
            "title:pokemon-edition-speciale"
        );
    }

    /// The mirror document round trips through a pipeline that can turn
    /// integer ids into JSON floats (e.g. `1091500.0`); both forms must parse.
    #[test]
    fn accepts_float_ids_after_a_json_round_trip() {
        let json = br#"{
            "rev": "float-ids",
            "entries": {
                "Float Id Game": {
                    "steam": { "id": 1091500.0 },
                    "gog": { "id": 1423049311.0 },
                    "id": { "steamExtra": [1091501.0], "gogExtra": [] }
                }
            }
        }"#;
        let m = Manifest::parse_json(json).unwrap();
        let (name, e) = m.by_steam(1091500).unwrap();
        assert_eq!(name, "Float Id Game");
        assert_eq!(e.steam_ids, vec![1091500, 1091501]);
        assert_eq!(m.by_gog(1423049311).unwrap().0, "Float Id Game");
    }

    /// Fix round 1, item 1: a JSON number is only a valid id when it is a
    /// whole, non-negative value that fits in a `u64`; anything else (a
    /// negative number, a fraction, an overflow, or a non-number) is a parse
    /// error naming the offending field, never a silently saturated value.
    #[test]
    fn rejects_negative_fractional_and_non_numeric_ids() {
        for bad in [
            "-1",
            "1091500.5",
            "1e20",
            "1.8446744073709552e19",
            "18446744073709551616",
            "\"1091500\"",
            "true",
        ] {
            let json =
                format!(r#"{{"rev": "r", "entries": {{"Bad": {{"steam": {{"id": {bad}}}}}}}}}"#);
            let err = Manifest::parse_json(json.as_bytes())
                .expect_err(&format!("id {bad} must be rejected"));
            let msg = err.to_string();
            assert!(
                msg.contains("steam.id"),
                "error for {bad} should name the field: {msg}"
            );
        }
    }

    /// Fix round 1, item 2: diacritics fold away (NFKD + drop combining
    /// marks) rather than dropping the whole letter, and non-Latin letters
    /// (e.g. kana) survive rather than being stripped as "other punctuation".
    /// Punctuation still collapses to a single separator, except
    /// apostrophes (fix round 2, item 1 - see the dedicated test below).
    #[test]
    fn normalise_folds_diacritics_and_keeps_unicode_letters() {
        assert_eq!(
            normalise_title("Pokémon Rojo"),
            normalise_title("Pokemon Rojo")
        );
        assert_eq!(normalise_title("Pokémon Rojo"), "pokemon rojo");
        assert_eq!(normalise_title("Café"), "cafe");
        assert_eq!(normalise_title("テトリス"), "テトリス");
        assert_eq!(
            normalise_title("Baldur's Gate 3: Deluxe!"),
            "baldurs gate 3 deluxe"
        );
    }

    /// Fix round 2, item 1 (ruling R-C11): apostrophe-like characters vanish
    /// without leaving a separator, for all five listed code points -
    /// including U+00B4, which is the tricky one: NFKD gives it its own
    /// compatibility decomposition into a plain space plus a combining
    /// accent, so it has to be stripped before normalisation runs, not
    /// after, or it would turn into a stray separator instead of vanishing.
    #[test]
    fn normalise_drops_apostrophe_like_characters_without_a_space() {
        for apos in ['\u{0027}', '\u{2019}', '\u{2018}', '\u{0060}', '\u{00B4}'] {
            let title = format!("Ba{apos}ldur");
            assert_eq!(
                normalise_title(&title),
                "baldur",
                "apostrophe-like U+{:04X} must vanish without a space",
                apos as u32
            );
        }
        assert_eq!(
            normalise_title("Baldur's Gate 3: Deluxe!"),
            "baldurs gate 3 deluxe"
        );
        assert_eq!(slug("Baldur's Gate 3: Deluxe"), "baldurs-gate-3-deluxe");
    }

    /// Fix round 2, item 2 (ruling R-C11): NFKD splits a voiced kana
    /// (dakuten) into a base kana plus a combining mark outside the
    /// U+0300-U+036F range this crate drops, so the later NFC pass must
    /// recompose it back onto the base kana rather than leaving the mark to
    /// be treated as "other punctuation" and turned into a spurious space.
    #[test]
    fn normalise_recomposes_voiced_kana_after_nfkd_then_nfc() {
        assert_eq!(normalise_title("ドラゴンクエスト"), "ドラゴンクエスト");
        assert_eq!(
            normalise_title("Pokémon"),
            normalise_title("Pokemon"),
            "the kana fix must not regress ordinary Latin diacritic folding"
        );
    }

    /// Fix round 1, item 3: malformed documents are rejected rather than
    /// panicking or silently producing an empty manifest.
    #[test]
    fn parse_json_rejects_malformed_document() {
        assert!(Manifest::parse_json(b"{not valid json").is_err());
        assert!(
            Manifest::parse_json(br#"{"rev": "r"}"#).is_err(),
            "missing entries"
        );
    }

    #[test]
    fn parse_gzip_rejects_a_non_gzip_body() {
        assert!(Manifest::parse_gzip(b"not gzip data at all").is_err());
    }
}
