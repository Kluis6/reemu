//! Conteúdo da comunidade (papéis de parede estáticos e fundos animados) do
//! repositório oficial `Kluis6/reemu-community` (doc 35).
//!
//! O app consulta `index.json` (com cache de 6 h e checagem leve via `ls-refs`
//! do protocolo Git v2), valida esquema, licença (`CC0-1.0` ou `CC-BY-4.0`),
//! domínio HTTPS do GitHub, limite de tamanho (15 MiB para imagem, 40 MiB para
//! vídeo WebM e 2 MiB para miniatura/pôster), assinatura real por magic bytes e
//! hash SHA-256 antes de gravar de forma atômica em
//! `<dados>/appearance/community/<id>/`.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use net::repo_version::{now_secs, parse_ls_refs, remote_head};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::State;

use crate::app_error::{AppError, ErrorCode};
use crate::commands::AppState;

pub const REPO_FULL: &str = "Kluis6/reemu-community";
pub const RAW_INDEX_URL: &str =
    "https://raw.githubusercontent.com/Kluis6/reemu-community/main/index.json";
pub const RELEASE_INDEX_URL: &str =
    "https://github.com/Kluis6/reemu-community/releases/latest/download/index.json";

/// Arquivo em `<dados>/appearance/` com o `<id>` do item da comunidade ativo.
pub(crate) const ACTIVE_FILE: &str = "wallpaper.community";
const COMMUNITY_DIR: &str = "community";
const CACHE_FILE: &str = ".index-cache.json";
const INSTALLED_FILE: &str = "installed.json";

/// Janela de 6 horas entre consultas automáticas ao repositório remoto.
const CHECK_EVERY_SECS: u64 = 6 * 60 * 60;

/// Limites máximos de tamanho (em bytes) aceitos pelo cliente.
pub const MAX_IMAGE_BYTES: u64 = 15 * 1024 * 1024;
pub const MAX_VIDEO_BYTES: u64 = 40 * 1024 * 1024;
pub const MAX_PREVIEW_BYTES: u64 = 2 * 1024 * 1024;
const MAX_INDEX_BYTES: usize = 4 * 1024 * 1024;
const HEADER_SNIFF_BYTES: usize = 512;

const ALLOWED_DOWNLOAD_HOSTS: &[&str] = &[
    "github.com",
    "raw.githubusercontent.com",
    "objects.githubusercontent.com",
];

const ALLOWED_REDIRECT_HOSTS: &[&str] = &[
    "github.com",
    "raw.githubusercontent.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

static DOWNLOAD_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Debug, Clone)]
pub struct CatalogSource {
    pub index_urls: Vec<String>,
    pub git_repo: Option<String>,
}

impl CatalogSource {
    pub fn default_source() -> Self {
        #[cfg(any(debug_assertions, test))]
        if let Ok(raw) = std::env::var("REEMU_COMMUNITY_INDEX_URL") {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                return Self {
                    index_urls: vec![trimmed.to_owned()],
                    git_repo: None,
                };
            }
        }
        Self {
            index_urls: vec![RAW_INDEX_URL.to_owned(), RELEASE_INDEX_URL.to_owned()],
            git_repo: Some(REPO_FULL.to_owned()),
        }
    }

    #[cfg(test)]
    pub fn for_test(index_url: impl Into<String>) -> Self {
        Self {
            index_urls: vec![index_url.into()],
            git_repo: None,
        }
    }
}

/// Texto localizado nos três idiomas suportados pela interface.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "CommunityLocalizedText"))]
pub struct LocalizedTextDto {
    #[serde(rename = "pt-BR")]
    pub pt_br: String,
    #[serde(default)]
    pub en: String,
    #[serde(default)]
    pub es: String,
}

impl LocalizedTextDto {
    fn trimmed(&self) -> Self {
        Self {
            pt_br: self.pt_br.trim().to_owned(),
            en: self.en.trim().to_owned(),
            es: self.es.trim().to_owned(),
        }
    }

    fn has_all_locales(&self) -> bool {
        !self.pt_br.trim().is_empty() && !self.en.trim().is_empty() && !self.es.trim().is_empty()
    }
}

/// Item mesclado do catálogo da comunidade para exibição na interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "CommunityWallpaper"))]
pub struct CommunityWallpaperDto {
    pub id: String,
    pub version: u32,
    #[cfg_attr(test, ts(type = "'image' | 'video'"))]
    pub media_type: String,
    pub name: LocalizedTextDto,
    pub description: LocalizedTextDto,
    pub author_name: String,
    pub author_url: Option<String>,
    #[cfg_attr(test, ts(type = "'CC0-1.0' | 'CC-BY-4.0'"))]
    pub license: String,
    pub size_bytes: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_secs: Option<u32>,
    /// URL HTTPS validada no GitHub quando o item ainda não está instalado.
    pub preview_url: Option<String>,
    pub media_mime: Option<String>,
    pub preview_mime: Option<String>,
    pub installed_version: Option<u32>,
    pub update_available: bool,
    pub active: bool,
    pub removed_from_index: bool,
}

/// Resposta completa da listagem da galeria da comunidade.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "CommunityCatalog"))]
pub struct CommunityCatalogDto {
    pub items: Vec<CommunityWallpaperDto>,
    pub active_id: Option<String>,
    pub repo_ready: bool,
}

/// Metadados locais do papel de parede da comunidade ativo (`AnimatedBackground`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, rename = "ActiveCommunityWallpaper")
)]
pub struct ActiveCommunityWallpaperDto {
    pub id: String,
    pub version: u32,
    #[cfg_attr(test, ts(type = "'image' | 'video'"))]
    pub media_type: String,
    pub media_mime: String,
    pub preview_mime: String,
}

#[derive(Debug, Clone, Deserialize)]
struct RawIndexFile {
    #[serde(default)]
    items: Vec<RawIndexItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RawIndexItem {
    id: String,
    version: u32,
    #[serde(rename = "type", alias = "media_type", alias = "mediaType")]
    media_type: String,
    name: LocalizedTextDto,
    #[serde(default)]
    description: LocalizedTextDto,
    author: RawAuthor,
    license: String,
    file: RawAsset,
    #[serde(default)]
    preview: Option<RawAsset>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RawAuthor {
    name: String,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RawAsset {
    url: String,
    #[serde(alias = "size_bytes", alias = "sizeBytes")]
    size: u64,
    sha256: String,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(
        default,
        alias = "duration_secs",
        alias = "durationSecs",
        alias = "duration"
    )]
    duration_secs: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ValidatedAsset {
    url: String,
    size: u64,
    sha256: String,
    width: Option<u32>,
    height: Option<u32>,
    duration_secs: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ValidatedItem {
    id: String,
    version: u32,
    media_type: String,
    name: LocalizedTextDto,
    description: LocalizedTextDto,
    author_name: String,
    author_url: Option<String>,
    license: String,
    file: ValidatedAsset,
    preview: Option<ValidatedAsset>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IndexCache {
    #[serde(default)]
    checked_at: u64,
    #[serde(default)]
    head_sha: Option<String>,
    #[serde(default)]
    repo_ready: bool,
    #[serde(default)]
    has_fetched: bool,
    #[serde(default)]
    items: Vec<ValidatedItem>,
    /// Mantém os itens brutos do último `index.json` para devolver erro claro
    /// se alguém tentar baixar um `id` rejeitado pela validação.
    #[serde(default)]
    raw_items: Vec<RawIndexItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InstalledManifest {
    pub id: String,
    pub version: u32,
    pub media_type: String,
    pub media_file: String,
    pub media_mime: String,
    pub media_sha256: String,
    pub size_bytes: u64,
    pub preview_file: String,
    pub preview_mime: String,
    pub preview_sha256: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_secs: Option<u32>,
    pub name: LocalizedTextDto,
    pub description: LocalizedTextDto,
    pub author_name: String,
    pub author_url: Option<String>,
    pub license: String,
    #[serde(default)]
    pub removed_from_index: bool,
    pub installed_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MediaFormat {
    Png,
    Webp,
    Avif,
    Jpeg,
    Webm,
}

impl MediaFormat {
    fn ext(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Webp => "webp",
            Self::Avif => "avif",
            Self::Jpeg => "jpg",
            Self::Webm => "webm",
        }
    }

    fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Webp => "image/webp",
            Self::Avif => "image/avif",
            Self::Jpeg => "image/jpeg",
            Self::Webm => "video/webm",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AssetRole {
    ImageMain,
    VideoMain,
    Preview,
}

/// `<dados>/appearance/community`.
pub fn community_root(appearance_dir: &Path) -> PathBuf {
    appearance_dir.join(COMMUNITY_DIR)
}

/// Valida estritamente `^[a-z0-9][a-z0-9_-]{0,63}$` (sem `..`, `/` ou `\`).
pub fn is_valid_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return false;
    }
    let first = bytes[0];
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_' || *b == b'-')
}

/// Normaliza licenças da lista permitida para o identificador SPDX canônico.
pub fn normalize_license(raw: &str) -> Option<&'static str> {
    let cleaned = raw.trim().to_ascii_uppercase();
    match cleaned.as_str() {
        "CC0-1.0" | "CC0" | "CC0 1.0" => Some("CC0-1.0"),
        "CC-BY-4.0" | "CC BY 4.0" | "CC-BY 4.0" => Some("CC-BY-4.0"),
        _ => None,
    }
}

fn normalize_sha256(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    (trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit())).then_some(trimmed)
}

fn digest_to_hex(digest: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(digest.len() * 2);
    for &b in digest {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn is_allowed_url_with_hosts(raw: &str, allowed_hosts: &[&str]) -> bool {
    let trimmed = raw.trim();
    let Ok(parsed) = url::Url::parse(trimmed) else {
        return false;
    };
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if parsed.scheme() == "https" && parsed.port().is_none() {
        return allowed_hosts
            .iter()
            .any(|allowed| host.eq_ignore_ascii_case(allowed));
    }
    #[cfg(any(debug_assertions, test))]
    if parsed.scheme() == "http" && (host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost"))
    {
        return true;
    }
    false
}

/// `github.com` e `raw.githubusercontent.com` servem qualquer repositório:
/// nesses dois hosts o caminho precisa ser o do repositório da comunidade.
/// `objects.githubusercontent.com` (asset de release) não tem o repositório
/// no caminho e segue liberado só pelo host.
fn is_community_repo_path(raw: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw) else {
        return false;
    };
    match parsed.host_str() {
        Some(h)
            if h.eq_ignore_ascii_case("github.com")
                || h.eq_ignore_ascii_case("raw.githubusercontent.com") =>
        {
            let prefix = format!("/{REPO_FULL}/");
            parsed
                .path()
                .to_ascii_lowercase()
                .starts_with(&prefix.to_ascii_lowercase())
        }
        _ => true,
    }
}

pub fn validate_download_url(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if is_allowed_url_with_hosts(trimmed, ALLOWED_DOWNLOAD_HOSTS) && is_community_repo_path(trimmed)
    {
        Ok(trimmed.to_owned())
    } else {
        Err(AppError::new(
            ErrorCode::Corrupt,
            format!("URL de download fora dos domínios permitidos do GitHub: {trimmed}"),
        ))
    }
}

fn validate_redirect_target(url: &reqwest::Url) -> Result<(), AppError> {
    if is_allowed_url_with_hosts(url.as_str(), ALLOWED_REDIRECT_HOSTS) {
        Ok(())
    } else {
        Err(AppError::new(
            ErrorCode::Corrupt,
            format!("redirecionamento para domínio não permitido: {url}"),
        ))
    }
}

fn validate_author_https_url(raw: &str) -> Option<String> {
    let clean = net::http::https_url(raw)?;
    let parsed = url::Url::parse(&clean).ok()?;
    let host = parsed.host_str()?;
    if host.eq_ignore_ascii_case("localhost")
        || host == "127.0.0.1"
        || host == "::1"
        || clean.chars().any(char::is_control)
    {
        return None;
    }
    Some(clean)
}

/// Decodifica um tamanho VINT do EBML (RFC 8794 seção 4, 1..=8 octetos).
fn decode_ebml_vint_size(data: &[u8]) -> Option<(u64, usize)> {
    let first = *data.first()?;
    if first == 0 {
        return None;
    }
    let len = (first.leading_zeros() as usize) + 1;
    if len > 8 || data.len() < len {
        return None;
    }
    let mask = if len == 8 { 0 } else { 0xFFu8 >> len };
    let mut val = u64::from(first & mask);
    for &b in &data[1..len] {
        val = (val << 8) | u64::from(b);
    }
    let all_ones = if len == 8 {
        u64::MAX >> 8
    } else {
        (1u64 << (7 * len)) - 1
    };
    if val == all_ones {
        return None;
    }
    Some((val, len))
}

/// Decodifica um identificador de elemento EBML (RFC 8794 seção 5, 1..=4 octetos).
fn decode_ebml_element_id(data: &[u8]) -> Option<(u32, usize)> {
    let first = *data.first()?;
    if first == 0 {
        return None;
    }
    let len = (first.leading_zeros() as usize) + 1;
    if len > 4 || data.len() < len {
        return None;
    }
    let mut id = u32::from(first);
    for &b in &data[1..len] {
        id = (id << 8) | u32::from(b);
    }
    Some((id, len))
}

/// Confere o cabeçalho EBML (`0x1A45DFA3`, RFC 8794) e exige `DocType` (`0x4282`)
/// igual a `"webm"`, suportando tanto VINTs compactos (1 byte, cabeçalho < 64 bytes)
/// quanto VINTs de 8 bytes gerados pelo muxer padrão do FFmpeg (~92 bytes).
fn is_webm_header(bytes: &[u8]) -> bool {
    if bytes.len() < 12 || &bytes[0..4] != b"\x1A\x45\xDF\xA3" {
        return false;
    }
    let Some((header_size, size_len)) = decode_ebml_vint_size(&bytes[4..]) else {
        return false;
    };
    if header_size == 0 || header_size > 256 {
        return false;
    }
    let body_start = 4 + size_len;
    let body_end = body_start.saturating_add(header_size as usize);
    if bytes.len() < body_end {
        return false;
    }
    let body = &bytes[body_start..body_end];
    let mut pos = 0usize;
    while pos < body.len() {
        let Some((elem_id, id_len)) = decode_ebml_element_id(&body[pos..]) else {
            return false;
        };
        pos += id_len;
        let Some((elem_size, elem_size_len)) = decode_ebml_vint_size(&body[pos..]) else {
            return false;
        };
        pos += elem_size_len;
        let elem_end = pos.saturating_add(elem_size as usize);
        if elem_end > body.len() {
            return false;
        }
        if elem_id == 0x4282 {
            let mut doctype = &body[pos..elem_end];
            while let Some(&0) = doctype.last() {
                doctype = &doctype[..doctype.len() - 1];
            }
            return doctype == b"webm";
        }
        pos = elem_end;
    }
    false
}

/// Detecta o formato real do arquivo pelos bytes iniciais (magic bytes).
fn detect_magic_format(bytes: &[u8]) -> Option<MediaFormat> {
    if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        return Some(MediaFormat::Png);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(MediaFormat::Webp);
    }
    if bytes.len() >= 12 && (&bytes[4..12] == b"ftypavif" || &bytes[4..12] == b"ftypavis") {
        return Some(MediaFormat::Avif);
    }
    if bytes.len() >= 3 && &bytes[0..3] == b"\xFF\xD8\xFF" {
        return Some(MediaFormat::Jpeg);
    }
    if is_webm_header(bytes) {
        return Some(MediaFormat::Webm);
    }
    None
}

fn verify_format_for_role(bytes: &[u8], role: AssetRole) -> Result<MediaFormat, AppError> {
    let detected = detect_magic_format(bytes).ok_or_else(|| {
        AppError::new(
            ErrorCode::Corrupt,
            "formato de arquivo não reconhecido pela assinatura binária",
        )
    })?;
    let allowed = match role {
        AssetRole::ImageMain => matches!(
            detected,
            MediaFormat::Png | MediaFormat::Webp | MediaFormat::Avif
        ),
        AssetRole::VideoMain => matches!(detected, MediaFormat::Webm),
        AssetRole::Preview => matches!(
            detected,
            MediaFormat::Png | MediaFormat::Webp | MediaFormat::Avif | MediaFormat::Jpeg
        ),
    };
    if allowed {
        Ok(detected)
    } else {
        Err(AppError::new(
            ErrorCode::Corrupt,
            format!(
                "assinatura binária `{}` incompatível com o tipo esperado",
                detected.mime()
            ),
        ))
    }
}

fn validate_asset(raw: &RawAsset, max_bytes: u64, label: &str) -> Result<ValidatedAsset, AppError> {
    if raw.size == 0 {
        return Err(AppError::new(
            ErrorCode::Corrupt,
            format!("{label}: tamanho zero inválido"),
        ));
    }
    if raw.size > max_bytes {
        return Err(AppError::new(
            ErrorCode::Corrupt,
            format!(
                "{label}: tamanho {} excede o limite de {} bytes",
                raw.size, max_bytes
            ),
        ));
    }
    let url = validate_download_url(&raw.url)?;
    let sha256 = normalize_sha256(&raw.sha256).ok_or_else(|| {
        AppError::new(
            ErrorCode::Corrupt,
            format!("{label}: hash SHA-256 inválido"),
        )
    })?;
    Ok(ValidatedAsset {
        url,
        size: raw.size,
        sha256,
        width: raw.width.filter(|&w| w > 0),
        height: raw.height.filter(|&h| h > 0),
        duration_secs: raw.duration_secs.filter(|&d| d > 0),
    })
}

fn validate_raw_item(raw: &RawIndexItem) -> Result<ValidatedItem, AppError> {
    let id = raw.id.trim();
    if !is_valid_id(id) {
        return Err(AppError::new(
            ErrorCode::Corrupt,
            format!("id de item da comunidade inválido: `{id}`"),
        ));
    }
    if raw.version == 0 {
        return Err(AppError::new(
            ErrorCode::Corrupt,
            format!("item `{id}` com versão zero"),
        ));
    }
    let media_type = match raw.media_type.trim() {
        "image" => "image",
        "video" => "video",
        other => {
            return Err(AppError::new(
                ErrorCode::Corrupt,
                format!("item `{id}` com tipo não suportado: `{other}`"),
            ))
        }
    };
    if !raw.name.has_all_locales() {
        return Err(AppError::new(
            ErrorCode::Corrupt,
            format!("item `{id}` sem nome nos três idiomas (pt-BR, en, es)"),
        ));
    }
    let author_name = raw.author.name.trim();
    if author_name.is_empty() {
        return Err(AppError::new(
            ErrorCode::Corrupt,
            format!("item `{id}` sem nome de autor"),
        ));
    }
    let author_url = match raw.author.url.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(u) => Some(validate_author_https_url(u).ok_or_else(|| {
            AppError::new(
                ErrorCode::Corrupt,
                format!("item `{id}` com URL de autor inválida: `{u}`"),
            )
        })?),
    };
    let license = normalize_license(&raw.license).ok_or_else(|| {
        AppError::new(
            ErrorCode::Corrupt,
            format!("item `{id}` com licença não permitida: `{}`", raw.license),
        )
    })?;
    let max_main = if media_type == "video" {
        MAX_VIDEO_BYTES
    } else {
        MAX_IMAGE_BYTES
    };
    let file = validate_asset(&raw.file, max_main, &format!("item `{id}` (mídia)"))?;
    let preview = match &raw.preview {
        Some(p) => Some(validate_asset(
            p,
            MAX_PREVIEW_BYTES,
            &format!("item `{id}` (miniatura)"),
        )?),
        None if media_type == "video" => {
            return Err(AppError::new(
                ErrorCode::Corrupt,
                format!("vídeo `{id}` exige imagem de pôster/miniatura"),
            ))
        }
        None => None,
    };
    Ok(ValidatedItem {
        id: id.to_owned(),
        version: raw.version,
        media_type: media_type.to_owned(),
        name: raw.name.trimmed(),
        description: raw.description.trimmed(),
        author_name: author_name.to_owned(),
        author_url,
        license: license.to_owned(),
        file,
        preview,
    })
}

impl IndexCache {
    fn path(root: &Path) -> PathBuf {
        root.join(CACHE_FILE)
    }

    fn load(root: &Path) -> Self {
        std::fs::read(Self::path(root))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn save(&self, root: &Path) {
        if std::fs::create_dir_all(root).is_err() {
            return;
        }
        let Ok(bytes) = serde_json::to_vec_pretty(self) else {
            return;
        };
        let tmp = root.join(format!("{CACHE_FILE}.tmp"));
        if std::fs::write(&tmp, bytes).is_ok() {
            let dest = Self::path(root);
            let _ = std::fs::remove_file(&dest);
            let _ = std::fs::rename(&tmp, dest);
        }
    }
}

fn load_installed_manifest(item_dir: &Path) -> Option<InstalledManifest> {
    let bytes = std::fs::read(item_dir.join(INSTALLED_FILE)).ok()?;
    let manifest: InstalledManifest = serde_json::from_slice(&bytes).ok()?;
    if !is_valid_id(&manifest.id) {
        return None;
    }
    if manifest.media_file.contains('/')
        || manifest.media_file.contains('\\')
        || manifest.media_file.contains("..")
        || manifest.preview_file.contains('/')
        || manifest.preview_file.contains('\\')
        || manifest.preview_file.contains("..")
    {
        return None;
    }
    if !item_dir.join(&manifest.media_file).is_file() {
        return None;
    }
    Some(manifest)
}

fn save_installed_manifest(item_dir: &Path, manifest: &InstalledManifest) -> Result<(), AppError> {
    let bytes = serde_json::to_vec_pretty(manifest)?;
    let tmp = item_dir.join(format!("{INSTALLED_FILE}.tmp"));
    std::fs::write(&tmp, bytes)?;
    let dest = item_dir.join(INSTALLED_FILE);
    let _ = std::fs::remove_file(&dest);
    std::fs::rename(&tmp, dest)?;
    Ok(())
}

fn list_installed_manifests(root: &Path) -> Vec<InstalledManifest> {
    let Ok(rd) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut list = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(dir_name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !is_valid_id(dir_name) {
            continue;
        }
        if let Some(m) = load_installed_manifest(&path) {
            if m.id == dir_name {
                list.push(m);
            }
        }
    }
    list.sort_by(|a, b| a.id.cmp(&b.id));
    list
}

/// Lê o `<id>` ativo em `<dados>/appearance/wallpaper.community`, somente se a
/// pasta e o arquivo de mídia correspondente continuarem instalados no disco.
pub fn read_active_id(appearance_dir: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(appearance_dir.join(ACTIVE_FILE)).ok()?;
    let id = raw.trim();
    if !is_valid_id(id) {
        return None;
    }
    let item_dir = community_root(appearance_dir).join(id);
    load_installed_manifest(&item_dir).map(|_| id.to_owned())
}

/// Remove `wallpaper.community` e varre itens órfãos marcados com
/// `removed_from_index: true`. Chamado ao trocar para preset embutido, imagem
/// própria do disco ou `clear_wallpaper`.
pub(crate) fn clear_active_and_sweep(appearance_dir: &Path) {
    let _ = std::fs::remove_file(appearance_dir.join(ACTIVE_FILE));
    sweep_removed_inactive(appearance_dir);
}

/// Apaga qualquer item instalado que tenha saído do índice remoto e já não seja
/// o papel de parede ativo no momento.
pub fn sweep_removed_inactive(appearance_dir: &Path) {
    let active = read_active_id(appearance_dir);
    let root = community_root(appearance_dir);
    for manifest in list_installed_manifests(&root) {
        if manifest.removed_from_index && active.as_deref() != Some(manifest.id.as_str()) {
            let dir = root.join(&manifest.id);
            log::info!(
                "comunidade: removendo item fora do índice após troca de fundo: {}",
                manifest.id
            );
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Aplica a política de itens removidos do `index.json` após um HTTP 200 válido:
/// - item não ativo ausente do índice: removido do disco imediatamente;
/// - item ativo ausente do índice: mantido no disco com `removed_from_index = true`
///   até que o usuário troque ou limpe o papel de parede.
///
/// "Ausente" é pelo id cru do índice, válido ou não nesta versão: um item que
/// continua publicado mas que esta versão recusa (formato ou campo novo) não
/// saiu do índice e não é apagado do disco.
fn reconcile_removed_items(appearance_dir: &Path, raw_items: &[RawIndexItem]) {
    let remote_ids: HashSet<&str> = raw_items.iter().map(|i| i.id.trim()).collect();
    let active = read_active_id(appearance_dir);
    let root = community_root(appearance_dir);

    for mut manifest in list_installed_manifests(&root) {
        let item_dir = root.join(&manifest.id);
        if remote_ids.contains(manifest.id.as_str()) {
            if manifest.removed_from_index {
                manifest.removed_from_index = false;
                let _ = save_installed_manifest(&item_dir, &manifest);
            }
            continue;
        }
        if active.as_deref() == Some(manifest.id.as_str()) {
            if !manifest.removed_from_index {
                log::info!(
                    "comunidade: item ativo `{}` saiu do índice; limpeza adiada até trocar de fundo",
                    manifest.id
                );
                manifest.removed_from_index = true;
                let _ = save_installed_manifest(&item_dir, &manifest);
            }
        } else {
            log::info!(
                "comunidade: removendo item `{}` que saiu do índice",
                manifest.id
            );
            let _ = std::fs::remove_dir_all(&item_dir);
        }
    }
}

enum RemoteIndexOutcome {
    Ok {
        raw_items: Vec<RawIndexItem>,
        valid_items: Vec<ValidatedItem>,
    },
    NotPublishedYet,
}

async fn fetch_remote_index(urls: &[String]) -> Result<RemoteIndexOutcome, AppError> {
    let mut last_err: Option<AppError> = None;
    let mut saw_not_found = false;

    for url in urls {
        validate_download_url(url)?;
        let resp = match net::http::client().get(url).send().await {
            Ok(r) => r,
            Err(e) => {
                last_err = Some(AppError::from_http("catálogo da comunidade", e));
                continue;
            }
        };
        validate_redirect_target(resp.url())?;
        let status = resp.status();
        if status.as_u16() == 404 {
            saw_not_found = true;
            continue;
        }
        let mut resp = match resp.error_for_status() {
            Ok(r) => r,
            Err(e) => {
                last_err = Some(AppError::from_http("catálogo da comunidade", e));
                continue;
            }
        };
        if let Some(cl) = resp.content_length() {
            if cl > MAX_INDEX_BYTES as u64 {
                return Err(AppError::new(
                    ErrorCode::Corrupt,
                    "index.json da comunidade excede o limite permitido",
                ));
            }
        }
        let mut body = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| AppError::from_http("catálogo da comunidade", e))?
        {
            if body.len().saturating_add(chunk.len()) > MAX_INDEX_BYTES {
                return Err(AppError::new(
                    ErrorCode::Corrupt,
                    "index.json da comunidade excede o limite permitido",
                ));
            }
            body.extend_from_slice(&chunk);
        }
        let parsed: RawIndexFile = serde_json::from_slice(&body).map_err(|e| {
            AppError::new(
                ErrorCode::Corrupt,
                format!("index.json da comunidade inválido: {e}"),
            )
        })?;
        let mut seen = HashSet::new();
        let mut valid_items = Vec::new();
        for raw in &parsed.items {
            match validate_raw_item(raw) {
                Ok(item) => {
                    if seen.insert(item.id.clone()) {
                        valid_items.push(item);
                    } else {
                        log::warn!(
                            "comunidade: id duplicado ignorado no index.json: {}",
                            item.id
                        );
                    }
                }
                Err(e) => {
                    log::warn!("comunidade: item ignorado no index.json: {}", e.message);
                }
            }
        }
        return Ok(RemoteIndexOutcome::Ok {
            raw_items: parsed.items,
            valid_items,
        });
    }

    if saw_not_found && last_err.is_none() {
        return Ok(RemoteIndexOutcome::NotPublishedYet);
    }
    Err(last_err.unwrap_or_else(|| AppError::from("nenhuma URL de catálogo configurada")))
}

/// Consulta `ls-refs` em URL customizada (para testes) ou no GitHub.
pub async fn check_git_head(repo_or_url: &str) -> Option<String> {
    if repo_or_url.starts_with("http://") || repo_or_url.starts_with("https://") {
        let endpoint = format!("{}/git-upload-pack", repo_or_url.trim_end_matches('/'));
        let body = net::http::client()
            .post(endpoint)
            .header("Content-Type", "application/x-git-upload-pack-request")
            .header("Git-Protocol", "version=2")
            .body("0014command=ls-refs\n00010014ref-prefix HEAD\n0000")
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?
            .text()
            .await
            .ok()?;
        return parse_ls_refs(&body);
    }
    remote_head(repo_or_url).await
}

async fn refresh_cache_if_needed(
    appearance_dir: &Path,
    source: &CatalogSource,
    force: bool,
) -> Result<IndexCache, AppError> {
    let root = community_root(appearance_dir);
    let mut cache = IndexCache::load(&root);
    let expired =
        !cache.has_fetched || now_secs().saturating_sub(cache.checked_at) >= CHECK_EVERY_SECS;

    if !force && !expired {
        return Ok(cache);
    }

    let latest_head = match source.git_repo.as_deref() {
        Some(repo) => check_git_head(repo).await,
        None => None,
    };

    if !force
        && cache.has_fetched
        && cache.repo_ready
        && latest_head.is_some()
        && latest_head == cache.head_sha
    {
        cache.checked_at = now_secs();
        cache.save(&root);
        return Ok(cache);
    }

    match fetch_remote_index(&source.index_urls).await {
        Ok(RemoteIndexOutcome::Ok {
            raw_items,
            valid_items,
        }) => {
            reconcile_removed_items(appearance_dir, &raw_items);
            cache.checked_at = now_secs();
            cache.head_sha = latest_head;
            cache.repo_ready = true;
            cache.has_fetched = true;
            cache.items = valid_items;
            cache.raw_items = raw_items;
            cache.save(&root);
            Ok(cache)
        }
        Ok(RemoteIndexOutcome::NotPublishedYet) => {
            // 404 do repositório ou do primeiro release: nunca apaga itens já
            // instalados; apenas sinaliza `repo_ready = false`.
            cache.checked_at = now_secs();
            cache.head_sha = latest_head;
            cache.repo_ready = false;
            cache.has_fetched = true;
            cache.items.clear();
            cache.raw_items.clear();
            cache.save(&root);
            Ok(cache)
        }
        Err(err) => {
            if cache.has_fetched {
                log::warn!(
                    "comunidade: falha ao atualizar index.json, mantendo cache local: {}",
                    err.message
                );
                Ok(cache)
            } else {
                let installed = list_installed_manifests(&root);
                if !installed.is_empty() {
                    log::warn!(
                        "comunidade: sem rede e sem cache do índice; listando itens instalados"
                    );
                    Ok(cache)
                } else {
                    Err(err)
                }
            }
        }
    }
}

fn build_catalog_dto(appearance_dir: &Path, cache: &IndexCache) -> CommunityCatalogDto {
    let root = community_root(appearance_dir);
    let active_id = read_active_id(appearance_dir);
    let installed_list = list_installed_manifests(&root);
    let installed_by_id: std::collections::HashMap<&str, &InstalledManifest> =
        installed_list.iter().map(|m| (m.id.as_str(), m)).collect();

    let mut items = Vec::new();
    let mut included = HashSet::new();

    for remote in &cache.items {
        included.insert(remote.id.as_str());
        let inst = installed_by_id.get(remote.id.as_str()).copied();
        let installed_version = inst.map(|m| m.version);
        let update_available = inst.is_some_and(|m| remote.version > m.version);
        let is_active = active_id.as_deref() == Some(remote.id.as_str());
        items.push(CommunityWallpaperDto {
            id: remote.id.clone(),
            version: remote.version,
            media_type: remote.media_type.clone(),
            name: remote.name.clone(),
            description: remote.description.clone(),
            author_name: remote.author_name.clone(),
            author_url: remote.author_url.clone(),
            license: remote.license.clone(),
            size_bytes: remote.file.size,
            width: remote.file.width,
            height: remote.file.height,
            duration_secs: remote.file.duration_secs,
            preview_url: if inst.is_some() {
                None
            } else {
                remote
                    .preview
                    .as_ref()
                    .map(|p| p.url.clone())
                    .or_else(|| (remote.media_type == "image").then(|| remote.file.url.clone()))
            },
            media_mime: inst.map(|m| m.media_mime.clone()),
            preview_mime: inst.map(|m| m.preview_mime.clone()),
            installed_version,
            update_available,
            active: is_active,
            removed_from_index: inst.is_some_and(|m| m.removed_from_index),
        });
    }

    // Inclui itens instalados que não constam no índice atual (ex.: item ativo
    // removido do índice com limpeza adiada, ou modo offline / catálogo 404).
    for inst in &installed_list {
        if included.contains(inst.id.as_str()) {
            continue;
        }
        let is_active = active_id.as_deref() == Some(inst.id.as_str());
        items.push(CommunityWallpaperDto {
            id: inst.id.clone(),
            version: inst.version,
            media_type: inst.media_type.clone(),
            name: inst.name.clone(),
            description: inst.description.clone(),
            author_name: inst.author_name.clone(),
            author_url: inst.author_url.clone(),
            license: inst.license.clone(),
            size_bytes: inst.size_bytes,
            width: inst.width,
            height: inst.height,
            duration_secs: inst.duration_secs,
            preview_url: None,
            media_mime: Some(inst.media_mime.clone()),
            preview_mime: Some(inst.preview_mime.clone()),
            installed_version: Some(inst.version),
            update_available: false,
            active: is_active,
            removed_from_index: inst.removed_from_index,
        });
    }

    CommunityCatalogDto {
        items,
        active_id,
        repo_ready: cache.repo_ready,
    }
}

pub async fn list_with_source(
    appearance_dir: &Path,
    source: &CatalogSource,
    force_refresh: bool,
) -> Result<CommunityCatalogDto, AppError> {
    let cache = refresh_cache_if_needed(appearance_dir, source, force_refresh).await?;
    Ok(build_catalog_dto(appearance_dir, &cache))
}

async fn download_verified_asset(
    asset: &ValidatedAsset,
    max_bytes: u64,
    role: AssetRole,
    tmp_dir: &Path,
    stem: &str,
) -> Result<(String, MediaFormat), AppError> {
    if asset.size == 0 || asset.size > max_bytes {
        return Err(AppError::new(
            ErrorCode::Corrupt,
            format!("arquivo `{stem}` excede o limite de {max_bytes} bytes"),
        ));
    }
    let url = validate_download_url(&asset.url)?;
    let resp = net::http::client()
        .get(&url)
        .send()
        .await
        .map_err(|e| AppError::from_http("download da comunidade", e))?;
    validate_redirect_target(resp.url())?;
    let mut resp = resp
        .error_for_status()
        .map_err(|e| AppError::from_http("download da comunidade", e))?;

    if let Some(cl) = resp.content_length() {
        if cl > max_bytes || cl != asset.size {
            return Err(AppError::new(
                ErrorCode::Corrupt,
                format!(
                    "Content-Length ({cl}) difere do tamanho declarado ({}) em `{stem}`",
                    asset.size
                ),
            ));
        }
    }

    let part_path = tmp_dir.join(format!("{stem}.part"));
    let mut out = std::fs::File::create(&part_path)?;
    let mut hasher = Sha256::new();
    let mut received = 0u64;
    let mut header = Vec::with_capacity(HEADER_SNIFF_BYTES);

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| AppError::from_http("download da comunidade", e))?
    {
        received = received.saturating_add(chunk.len() as u64);
        if received > max_bytes || received > asset.size {
            drop(out);
            let _ = std::fs::remove_file(&part_path);
            return Err(AppError::new(
                ErrorCode::Corrupt,
                format!("download de `{stem}` excedeu o tamanho declarado"),
            ));
        }
        if header.len() < HEADER_SNIFF_BYTES {
            let take = (HEADER_SNIFF_BYTES - header.len()).min(chunk.len());
            header.extend_from_slice(&chunk[..take]);
        }
        hasher.update(&chunk);
        if let Err(e) = out.write_all(&chunk) {
            drop(out);
            let _ = std::fs::remove_file(&part_path);
            return Err(AppError::from(e));
        }
    }
    out.flush()?;
    drop(out);

    if received != asset.size {
        let _ = std::fs::remove_file(&part_path);
        return Err(AppError::new(
            ErrorCode::Corrupt,
            format!(
                "tamanho recebido ({received}) difere do esperado ({}) em `{stem}`",
                asset.size
            ),
        ));
    }

    let actual_sha = digest_to_hex(&hasher.finalize());
    if actual_sha != asset.sha256 {
        let _ = std::fs::remove_file(&part_path);
        return Err(AppError::new(
            ErrorCode::Corrupt,
            format!(
                "hash SHA-256 inválido em `{stem}` (esperado {}, recebido {actual_sha})",
                asset.sha256
            ),
        ));
    }

    let format = match verify_format_for_role(&header, role) {
        Ok(fmt) => fmt,
        Err(err) => {
            let _ = std::fs::remove_file(&part_path);
            return Err(err);
        }
    };

    let filename = format!("{stem}.{}", format.ext());
    let final_path = tmp_dir.join(&filename);
    std::fs::rename(&part_path, &final_path)?;
    Ok((filename, format))
}

fn swap_directory_atomic(tmp_dir: &Path, dest_dir: &Path) -> Result<(), AppError> {
    let backup_dir = dest_dir.with_file_name(format!(
        ".old-{}",
        dest_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("item")
    ));
    let _ = std::fs::remove_dir_all(&backup_dir);
    let had_existing = dest_dir.exists();
    if had_existing {
        std::fs::rename(dest_dir, &backup_dir)?;
    }
    match std::fs::rename(tmp_dir, dest_dir) {
        Ok(()) => {
            if had_existing {
                let _ = std::fs::remove_dir_all(&backup_dir);
            }
            Ok(())
        }
        Err(err) => {
            if had_existing {
                let _ = std::fs::rename(&backup_dir, dest_dir);
            }
            let _ = std::fs::remove_dir_all(tmp_dir);
            Err(AppError::from(err))
        }
    }
}

pub async fn download_with_source(
    appearance_dir: &Path,
    source: &CatalogSource,
    id: &str,
) -> Result<CommunityWallpaperDto, AppError> {
    let clean_id = id.trim();
    if !is_valid_id(clean_id) {
        return Err(AppError::new(
            ErrorCode::NotFound,
            format!("identificador de papel de parede inválido: `{clean_id}`"),
        ));
    }

    let _guard = DOWNLOAD_LOCK.lock().await;
    let root = community_root(appearance_dir);
    std::fs::create_dir_all(&root)?;

    let mut cache = refresh_cache_if_needed(appearance_dir, source, false).await?;
    if !cache.items.iter().any(|i| i.id == clean_id)
        && !cache.raw_items.iter().any(|r| r.id.trim() == clean_id)
    {
        cache = refresh_cache_if_needed(appearance_dir, source, true).await?;
    }

    let item = match cache.items.iter().find(|i| i.id == clean_id) {
        Some(valid) => valid.clone(),
        None => {
            if let Some(raw) = cache.raw_items.iter().find(|r| r.id.trim() == clean_id) {
                validate_raw_item(raw)?
            } else {
                return Err(AppError::new(
                    ErrorCode::NotFound,
                    format!("item `{clean_id}` não encontrado no catálogo da comunidade"),
                ));
            }
        }
    };

    let tmp_dir = root.join(format!(".tmp-{clean_id}"));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir)?;

    let dl_result: Result<InstalledManifest, AppError> = async {
        let (main_role, max_main) = if item.media_type == "video" {
            (AssetRole::VideoMain, MAX_VIDEO_BYTES)
        } else {
            (AssetRole::ImageMain, MAX_IMAGE_BYTES)
        };
        let (media_file, media_fmt) =
            download_verified_asset(&item.file, max_main, main_role, &tmp_dir, "media").await?;

        let (preview_file, preview_fmt, preview_sha256) = match &item.preview {
            Some(preview_asset) => {
                let (pf, pfmt) = download_verified_asset(
                    preview_asset,
                    MAX_PREVIEW_BYTES,
                    AssetRole::Preview,
                    &tmp_dir,
                    "preview",
                )
                .await?;
                (pf, pfmt, preview_asset.sha256.clone())
            }
            None => {
                // Só `image` pode omitir `preview` separado: reutiliza a própria imagem.
                let pf = format!("preview.{}", media_fmt.ext());
                std::fs::copy(tmp_dir.join(&media_file), tmp_dir.join(&pf))?;
                (pf, media_fmt, item.file.sha256.clone())
            }
        };

        let manifest = InstalledManifest {
            id: item.id.clone(),
            version: item.version,
            media_type: item.media_type.clone(),
            media_file,
            media_mime: media_fmt.mime().to_owned(),
            media_sha256: item.file.sha256.clone(),
            size_bytes: item.file.size,
            preview_file,
            preview_mime: preview_fmt.mime().to_owned(),
            preview_sha256,
            width: item.file.width,
            height: item.file.height,
            duration_secs: item.file.duration_secs,
            name: item.name.clone(),
            description: item.description.clone(),
            author_name: item.author_name.clone(),
            author_url: item.author_url.clone(),
            license: item.license.clone(),
            removed_from_index: false,
            installed_at: now_secs(),
        };
        save_installed_manifest(&tmp_dir, &manifest)?;
        Ok(manifest)
    }
    .await;

    let manifest = match dl_result {
        Ok(m) => m,
        Err(err) => {
            let _ = std::fs::remove_dir_all(&tmp_dir);
            return Err(err);
        }
    };

    let dest_dir = root.join(clean_id);
    swap_directory_atomic(&tmp_dir, &dest_dir)?;
    log::info!(
        "comunidade: `{}` v{} instalado em {}",
        manifest.id,
        manifest.version,
        dest_dir.display()
    );

    let catalog = build_catalog_dto(appearance_dir, &cache);
    catalog
        .items
        .into_iter()
        .find(|i| i.id == clean_id)
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "item instalado não encontrado"))
}

pub fn apply_installed(appearance_dir: &Path, id: &str) -> Result<(), AppError> {
    let clean_id = id.trim();
    if !is_valid_id(clean_id) {
        return Err(AppError::new(
            ErrorCode::NotFound,
            format!("identificador de papel de parede inválido: `{clean_id}`"),
        ));
    }
    let item_dir = community_root(appearance_dir).join(clean_id);
    if load_installed_manifest(&item_dir).is_none() {
        return Err(AppError::new(
            ErrorCode::NotFound,
            format!("papel de parede `{clean_id}` não está baixado"),
        ));
    }
    std::fs::create_dir_all(appearance_dir)?;
    crate::appearance::clear_non_community(appearance_dir);
    let tmp = appearance_dir.join(format!("{ACTIVE_FILE}.tmp"));
    std::fs::write(&tmp, clean_id)?;
    let dest = appearance_dir.join(ACTIVE_FILE);
    let _ = std::fs::remove_file(&dest);
    std::fs::rename(&tmp, dest)?;
    sweep_removed_inactive(appearance_dir);
    log::info!("comunidade: papel de parede aplicado: {clean_id}");
    Ok(())
}

pub fn remove_installed(appearance_dir: &Path, id: &str) -> Result<(), AppError> {
    let clean_id = id.trim();
    if !is_valid_id(clean_id) {
        return Err(AppError::new(
            ErrorCode::NotFound,
            format!("identificador de papel de parede inválido: `{clean_id}`"),
        ));
    }
    let active = read_active_id(appearance_dir);
    if active.as_deref() == Some(clean_id) {
        let _ = std::fs::remove_file(appearance_dir.join(ACTIVE_FILE));
    }
    let item_dir = community_root(appearance_dir).join(clean_id);
    if item_dir.exists() {
        std::fs::remove_dir_all(&item_dir)?;
    }
    sweep_removed_inactive(appearance_dir);
    log::info!("comunidade: papel de parede removido: {clean_id}");
    Ok(())
}

pub fn active_metadata(appearance_dir: &Path) -> Option<ActiveCommunityWallpaperDto> {
    let id = read_active_id(appearance_dir)?;
    let item_dir = community_root(appearance_dir).join(&id);
    let manifest = load_installed_manifest(&item_dir)?;
    Some(ActiveCommunityWallpaperDto {
        id: manifest.id,
        version: manifest.version,
        media_type: manifest.media_type,
        media_mime: manifest.media_mime,
        preview_mime: manifest.preview_mime,
    })
}

pub fn read_media_bytes(appearance_dir: &Path, id: Option<&str>) -> Result<Vec<u8>, AppError> {
    let target_id = match id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(explicit) => {
            if !is_valid_id(explicit) {
                return Err(AppError::new(
                    ErrorCode::NotFound,
                    "identificador de papel de parede inválido",
                ));
            }
            explicit.to_owned()
        }
        None => match read_active_id(appearance_dir) {
            Some(active) => active,
            None => return Ok(Vec::new()),
        },
    };
    let item_dir = community_root(appearance_dir).join(&target_id);
    let Some(manifest) = load_installed_manifest(&item_dir) else {
        return Ok(Vec::new());
    };
    let bytes = std::fs::read(item_dir.join(&manifest.media_file)).unwrap_or_default();
    Ok(bytes)
}

pub fn read_preview_bytes(appearance_dir: &Path, id: &str) -> Result<Vec<u8>, AppError> {
    let clean_id = id.trim();
    if !is_valid_id(clean_id) {
        return Err(AppError::new(
            ErrorCode::NotFound,
            "identificador de papel de parede inválido",
        ));
    }
    let item_dir = community_root(appearance_dir).join(clean_id);
    let Some(manifest) = load_installed_manifest(&item_dir) else {
        return Ok(Vec::new());
    };
    let preview_path = item_dir.join(&manifest.preview_file);
    if preview_path.is_file() {
        return Ok(std::fs::read(preview_path).unwrap_or_default());
    }
    if manifest.media_type == "image" {
        return Ok(std::fs::read(item_dir.join(&manifest.media_file)).unwrap_or_default());
    }
    Ok(Vec::new())
}

pub async fn updates_with_source(
    appearance_dir: &Path,
    source: &CatalogSource,
    force: bool,
    game_running: bool,
) -> Vec<String> {
    let root = community_root(appearance_dir);
    let installed = list_installed_manifests(&root);
    if installed.is_empty() {
        return Vec::new();
    }
    let cache = if game_running {
        IndexCache::load(&root)
    } else {
        match refresh_cache_if_needed(appearance_dir, source, force).await {
            Ok(c) => c,
            Err(_) => IndexCache::load(&root),
        }
    };
    let remote_by_id: std::collections::HashMap<&str, u32> = cache
        .items
        .iter()
        .map(|i| (i.id.as_str(), i.version))
        .collect();

    // Recarrega a lista instalada caso a reconciliação tenha limpado itens órfãos.
    list_installed_manifests(&root)
        .into_iter()
        .filter(|m| {
            remote_by_id
                .get(m.id.as_str())
                .is_some_and(|&rv| rv > m.version)
        })
        .map(|m| m.id)
        .collect()
}

pub fn resolve_validated_author_url(appearance_dir: &Path, id: &str) -> Result<String, AppError> {
    let clean_id = id.trim();
    if !is_valid_id(clean_id) {
        return Err(AppError::new(
            ErrorCode::NotFound,
            "identificador de papel de parede inválido",
        ));
    }
    let root = community_root(appearance_dir);
    let candidate = load_installed_manifest(&root.join(clean_id))
        .and_then(|m| m.author_url)
        .or_else(|| {
            IndexCache::load(&root)
                .items
                .into_iter()
                .find(|i| i.id == clean_id)
                .and_then(|i| i.author_url)
        });
    let raw = candidate.ok_or_else(|| {
        AppError::new(
            ErrorCode::NotFound,
            "este item não possui link de autor cadastrado",
        )
    })?;
    validate_author_https_url(&raw).ok_or_else(|| {
        AppError::new(
            ErrorCode::Corrupt,
            "URL do autor recusada (exige HTTPS válido)",
        )
    })
}

// --- Comandos Tauri -----------------------------------------------------

#[tauri::command]
pub async fn community_wallpapers_list(
    state: State<'_, AppState>,
    force_refresh: Option<bool>,
) -> Result<CommunityCatalogDto, AppError> {
    let dir = state.appearance_dir.clone();
    let source = CatalogSource::default_source();
    list_with_source(&dir, &source, force_refresh.unwrap_or(false)).await
}

#[tauri::command]
pub async fn community_wallpaper_download(
    state: State<'_, AppState>,
    id: String,
) -> Result<CommunityWallpaperDto, AppError> {
    let dir = state.appearance_dir.clone();
    let source = CatalogSource::default_source();
    download_with_source(&dir, &source, &id).await
}

#[tauri::command]
pub async fn community_wallpaper_apply(
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AppError> {
    apply_installed(&state.appearance_dir, &id)
}

#[tauri::command]
pub async fn community_wallpaper_remove(
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AppError> {
    remove_installed(&state.appearance_dir, &id)
}

#[tauri::command]
pub fn get_active_community_wallpaper(
    state: State<'_, AppState>,
) -> Option<ActiveCommunityWallpaperDto> {
    active_metadata(&state.appearance_dir)
}

#[tauri::command]
pub async fn read_community_wallpaper_media(
    state: State<'_, AppState>,
    id: Option<String>,
) -> Result<tauri::ipc::Response, AppError> {
    let bytes = read_media_bytes(&state.appearance_dir, id.as_deref())?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
pub async fn read_community_wallpaper_preview(
    state: State<'_, AppState>,
    id: String,
) -> Result<tauri::ipc::Response, AppError> {
    let bytes = read_preview_bytes(&state.appearance_dir, &id)?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
pub async fn community_wallpaper_updates(
    state: State<'_, AppState>,
    force: Option<bool>,
) -> Result<Vec<String>, AppError> {
    let dir = state.appearance_dir.clone();
    let game_running = state.session.loaded_core().is_some()
        || state
            .loading_game
            .load(std::sync::atomic::Ordering::Relaxed);
    let source = CatalogSource::default_source();
    Ok(updates_with_source(&dir, &source, force.unwrap_or(false), game_running).await)
}

#[tauri::command]
pub async fn community_wallpaper_open_author(
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AppError> {
    let url = resolve_validated_author_url(&state.appearance_dir, &id)?;
    open::that_detached(&url).map_err(|e| AppError::from(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn sample_png() -> Vec<u8> {
        let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
        v.extend_from_slice(&[0u8; 32]);
        v
    }

    fn sample_webp() -> Vec<u8> {
        let mut v = b"RIFF\x24\x00\x00\x00WEBP".to_vec();
        v.extend_from_slice(&[0u8; 28]);
        v
    }

    fn sample_avif() -> Vec<u8> {
        let mut v = b"\x00\x00\x00\x1cftypavif\x00\x00\x00\x00mif1avif".to_vec();
        v.extend_from_slice(&[0u8; 16]);
        v
    }

    fn sample_jpeg() -> Vec<u8> {
        let mut v = b"\xFF\xD8\xFF\xE0\x00\x10JFIF\x00".to_vec();
        v.extend_from_slice(&[0u8; 24]);
        v
    }

    /// Cabeçalho EBML compacto (< 64 bytes) com `DocType` = `webm`.
    fn sample_webm_compact() -> Vec<u8> {
        let mut v = vec![
            0x1A, 0x45, 0xDF, 0xA3, // EBML Header ID
            0x8B, // VINT size = 11
            0x42, 0x82, 0x84, b'w', b'e', b'b', b'm', // DocType = "webm"
            0x42, 0x87, 0x81, 0x02, // DocTypeVersion = 2
            0x18, 0x53, 0x80, 0x67, 0x84, 0x00, 0x00, 0x00, 0x00, // Segment
        ];
        v.extend_from_slice(&[0u8; 32]);
        v
    }

    /// Cabeçalho EBML com VINTs de 8 bytes como o muxer padrão do FFmpeg grava.
    fn sample_webm_ffmpeg_vint8() -> Vec<u8> {
        let mut body = Vec::new();
        // EBMLVersion = 1
        body.extend_from_slice(&[0x42, 0x86, 0x01, 0, 0, 0, 0, 0, 0, 0x01, 0x01]);
        // EBMLReadVersion = 1
        body.extend_from_slice(&[0x42, 0xF7, 0x01, 0, 0, 0, 0, 0, 0, 0x01, 0x01]);
        // EBMLMaxIDLength = 4
        body.extend_from_slice(&[0x42, 0xF2, 0x01, 0, 0, 0, 0, 0, 0, 0x01, 0x04]);
        // EBMLMaxSizeLength = 8
        body.extend_from_slice(&[0x42, 0xF3, 0x01, 0, 0, 0, 0, 0, 0, 0x01, 0x08]);
        // DocType = "webm"
        body.extend_from_slice(&[
            0x42, 0x82, 0x01, 0, 0, 0, 0, 0, 0, 0x04, b'w', b'e', b'b', b'm',
        ]);
        // DocTypeVersion = 4, DocTypeReadVersion = 2
        body.extend_from_slice(&[0x42, 0x87, 0x01, 0, 0, 0, 0, 0, 0, 0x01, 0x04]);
        body.extend_from_slice(&[0x42, 0x85, 0x01, 0, 0, 0, 0, 0, 0, 0x01, 0x02]);

        let mut v = vec![
            0x1A,
            0x45,
            0xDF,
            0xA3,
            0x01,
            0,
            0,
            0,
            0,
            0,
            0,
            body.len() as u8,
        ];
        v.extend_from_slice(&body);
        v.extend_from_slice(&[0x18, 0x53, 0x80, 0x67, 0x84, 0, 0, 0, 0]);
        v
    }

    fn sample_matroska() -> Vec<u8> {
        vec![
            0x1A, 0x45, 0xDF, 0xA3, 0x8B, 0x42, 0x82, 0x88, b'm', b'a', b't', b'r', b'o', b's',
            b'k', b'a',
        ]
    }

    fn sha256_of(bytes: &[u8]) -> String {
        digest_to_hex(&Sha256::digest(bytes))
    }

    fn localized(label: &str) -> LocalizedTextDto {
        LocalizedTextDto {
            pt_br: format!("{label} PT"),
            en: format!("{label} EN"),
            es: format!("{label} ES"),
        }
    }

    #[test]
    fn validates_ids_and_rejects_path_traversal() {
        assert!(is_valid_id("neon-arcade"));
        assert!(is_valid_id("pixel_forest_01"));
        assert!(is_valid_id("a"));
        assert!(is_valid_id("9"));
        assert!(is_valid_id(&"a".repeat(64)));

        assert!(!is_valid_id(""));
        assert!(!is_valid_id(&"a".repeat(65)));
        assert!(!is_valid_id("../escape"));
        assert!(!is_valid_id(".."));
        assert!(!is_valid_id("a..b"));
        assert!(!is_valid_id("foo/bar"));
        assert!(!is_valid_id("foo\\bar"));
        assert!(!is_valid_id("-leading"));
        assert!(!is_valid_id("_leading"));
        assert!(!is_valid_id("UpperCase"));
        assert!(!is_valid_id("with space"));
    }

    #[test]
    fn normalizes_allowed_licenses_and_rejects_others() {
        assert_eq!(normalize_license("CC0-1.0"), Some("CC0-1.0"));
        assert_eq!(normalize_license("CC0"), Some("CC0-1.0"));
        assert_eq!(normalize_license(" cc0 "), Some("CC0-1.0"));
        assert_eq!(normalize_license("CC-BY-4.0"), Some("CC-BY-4.0"));
        assert_eq!(normalize_license("CC BY 4.0"), Some("CC-BY-4.0"));

        assert_eq!(normalize_license("MIT"), None);
        assert_eq!(normalize_license("GPL-3.0"), None);
        assert_eq!(normalize_license("CC-BY-NC-4.0"), None);
        assert_eq!(normalize_license("All Rights Reserved"), None);
        assert_eq!(normalize_license(""), None);
    }

    #[test]
    fn verifies_magic_bytes_by_role() {
        assert_eq!(
            verify_format_for_role(&sample_png(), AssetRole::ImageMain).unwrap(),
            MediaFormat::Png
        );
        assert_eq!(
            verify_format_for_role(&sample_webp(), AssetRole::ImageMain).unwrap(),
            MediaFormat::Webp
        );
        assert_eq!(
            verify_format_for_role(&sample_avif(), AssetRole::ImageMain).unwrap(),
            MediaFormat::Avif
        );
        // JPEG vale apenas como pôster/miniatura, não como imagem principal.
        assert!(verify_format_for_role(&sample_jpeg(), AssetRole::ImageMain).is_err());
        assert_eq!(
            verify_format_for_role(&sample_jpeg(), AssetRole::Preview).unwrap(),
            MediaFormat::Jpeg
        );

        assert_eq!(
            verify_format_for_role(&sample_webm_compact(), AssetRole::VideoMain).unwrap(),
            MediaFormat::Webm
        );
        assert_eq!(
            verify_format_for_role(&sample_webm_ffmpeg_vint8(), AssetRole::VideoMain).unwrap(),
            MediaFormat::Webm
        );
        assert!(verify_format_for_role(&sample_matroska(), AssetRole::VideoMain).is_err());
        assert!(verify_format_for_role(b"<!doctype html>", AssetRole::ImageMain).is_err());
        assert!(verify_format_for_role(&sample_png(), AssetRole::VideoMain).is_err());
    }

    #[test]
    fn enforces_github_https_urls_and_local_test_urls() {
        assert!(validate_download_url(
            "https://github.com/Kluis6/reemu-community/releases/download/v1/item.webm"
        )
        .is_ok());
        assert!(validate_download_url(
            "https://raw.githubusercontent.com/Kluis6/reemu-community/main/index.json"
        )
        .is_ok());
        assert!(validate_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset/item.webp"
        )
        .is_ok());
        assert!(validate_download_url("http://127.0.0.1:8123/item.png").is_ok());

        assert!(validate_download_url("https://evil.example.com/item.png").is_err());
        assert!(validate_download_url("http://github.com/Kluis6/reemu-community/x.png").is_err());
        assert!(validate_download_url("https://user:pass@github.com/x.png").is_err());
        assert!(validate_download_url("https://github.com:8443/x.png").is_err());
        assert!(validate_download_url(
            "https://github.com/outra-pessoa/outro-repo/releases/download/v1/item.webm"
        )
        .is_err());
        assert!(validate_download_url(
            "https://raw.githubusercontent.com/outra-pessoa/reemu-community/main/item.png"
        )
        .is_err());
    }

    #[tokio::test]
    async fn downloads_valid_image_and_webm_applies_and_serves_bytes() {
        let server = MockServer::start().await;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();

        let img_bytes = sample_webp();
        let img_preview = sample_png();
        let vid_bytes = sample_webm_ffmpeg_vint8();
        let vid_poster = sample_jpeg();

        Mock::given(method("GET"))
            .and(path("/media/synth-city.webp"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(img_bytes.clone()))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/media/synth-city-thumb.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(img_preview.clone()))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/media/crt-loop.webm"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(vid_bytes.clone()))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/media/crt-loop-poster.jpg"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(vid_poster.clone()))
            .mount(&server)
            .await;

        let index_json = serde_json::json!({
            "version": 1,
            "items": [
                {
                    "id": "synth-city",
                    "version": 1,
                    "type": "image",
                    "name": { "pt-BR": "Cidade Synth", "en": "Synth City", "es": "Ciudad Synth" },
                    "description": { "pt-BR": "Horizonte neon.", "en": "Neon skyline.", "es": "Horizonte neon." },
                    "author": { "name": "Artista", "url": "https://github.com/Kluis6" },
                    "license": "CC0",
                    "file": {
                        "url": format!("{}/media/synth-city.webp", server.uri()),
                        "size": img_bytes.len(),
                        "sha256": sha256_of(&img_bytes),
                        "width": 1920,
                        "height": 1080
                    },
                    "preview": {
                        "url": format!("{}/media/synth-city-thumb.png", server.uri()),
                        "size": img_preview.len(),
                        "sha256": sha256_of(&img_preview),
                        "width": 640,
                        "height": 360
                    }
                },
                {
                    "id": "crt-loop",
                    "version": 2,
                    "type": "video",
                    "name": { "pt-BR": "Loop CRT", "en": "CRT Loop", "es": "Bucle CRT" },
                    "description": { "pt-BR": "Fundo animado.", "en": "Animated loop.", "es": "Fondo animado." },
                    "author": { "name": "Kluis6" },
                    "license": "CC BY 4.0",
                    "file": {
                        "url": format!("{}/media/crt-loop.webm", server.uri()),
                        "size": vid_bytes.len(),
                        "sha256": sha256_of(&vid_bytes),
                        "width": 1600,
                        "height": 900,
                        "durationSecs": 20
                    },
                    "preview": {
                        "url": format!("{}/media/crt-loop-poster.jpg", server.uri()),
                        "size": vid_poster.len(),
                        "sha256": sha256_of(&vid_poster),
                        "width": 640,
                        "height": 360
                    }
                }
            ]
        });
        Mock::given(method("GET"))
            .and(path("/index.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&index_json))
            .mount(&server)
            .await;

        let source = CatalogSource::for_test(format!("{}/index.json", server.uri()));
        let listed = list_with_source(dir, &source, false).await.unwrap();
        assert!(listed.repo_ready);
        assert_eq!(listed.items.len(), 2);
        assert_eq!(listed.items[0].license, "CC0-1.0");
        assert_eq!(listed.items[1].license, "CC-BY-4.0");
        assert!(listed.items[0].preview_url.is_some());

        let dl_img = download_with_source(dir, &source, "synth-city")
            .await
            .unwrap();
        assert_eq!(dl_img.installed_version, Some(1));
        assert_eq!(dl_img.media_mime.as_deref(), Some("image/webp"));
        assert_eq!(dl_img.preview_mime.as_deref(), Some("image/png"));
        assert!(dl_img.preview_url.is_none());

        let dl_vid = download_with_source(dir, &source, "crt-loop")
            .await
            .unwrap();
        assert_eq!(dl_vid.installed_version, Some(2));
        assert_eq!(dl_vid.media_mime.as_deref(), Some("video/webm"));
        assert_eq!(dl_vid.preview_mime.as_deref(), Some("image/jpeg"));

        apply_installed(dir, "crt-loop").unwrap();
        let active = active_metadata(dir).expect("item ativo");
        assert_eq!(active.id, "crt-loop");
        assert_eq!(active.media_type, "video");
        assert_eq!(read_media_bytes(dir, None).unwrap(), vid_bytes);
        assert_eq!(read_preview_bytes(dir, "crt-loop").unwrap(), vid_poster);
        assert_eq!(
            resolve_validated_author_url(dir, "synth-city").unwrap(),
            "https://github.com/Kluis6"
        );

        remove_installed(dir, "crt-loop").unwrap();
        assert!(active_metadata(dir).is_none());
        assert!(!community_root(dir).join("crt-loop").exists());
    }

    #[tokio::test]
    async fn rejects_bad_sha256_bad_magic_size_limit_bad_license_and_traversal() {
        let server = MockServer::start().await;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();

        let png = sample_png();
        let fake_html = b"<html>not an image at all</html>".to_vec();
        let oversized_stream = vec![0x89u8; 128];

        Mock::given(method("GET"))
            .and(path("/bad-sha.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png.clone()))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/bad-magic.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(fake_html.clone()))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/oversized-stream.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(oversized_stream))
            .mount(&server)
            .await;

        let index_json = serde_json::json!({
            "version": 1,
            "items": [
                {
                    "id": "bad-sha",
                    "version": 1,
                    "type": "image",
                    "name": localized("Hash"),
                    "author": { "name": "A" },
                    "license": "CC0-1.0",
                    "file": {
                        "url": format!("{}/bad-sha.png", server.uri()),
                        "size": png.len(),
                        "sha256": "0".repeat(64)
                    }
                },
                {
                    "id": "bad-magic",
                    "version": 1,
                    "type": "image",
                    "name": localized("Magic"),
                    "author": { "name": "A" },
                    "license": "CC0-1.0",
                    "file": {
                        "url": format!("{}/bad-magic.png", server.uri()),
                        "size": fake_html.len(),
                        "sha256": sha256_of(&fake_html)
                    }
                },
                {
                    "id": "bad-stream-len",
                    "version": 1,
                    "type": "image",
                    "name": localized("Stream"),
                    "author": { "name": "A" },
                    "license": "CC0-1.0",
                    "file": {
                        "url": format!("{}/oversized-stream.png", server.uri()),
                        "size": 16,
                        "sha256": "a".repeat(64)
                    }
                },
                {
                    "id": "too-big-image",
                    "version": 1,
                    "type": "image",
                    "name": localized("BigImg"),
                    "author": { "name": "A" },
                    "license": "CC0-1.0",
                    "file": {
                        "url": format!("{}/bad-sha.png", server.uri()),
                        "size": MAX_IMAGE_BYTES + 1,
                        "sha256": "b".repeat(64)
                    }
                },
                {
                    "id": "too-big-video",
                    "version": 1,
                    "type": "video",
                    "name": localized("BigVid"),
                    "author": { "name": "A" },
                    "license": "CC-BY-4.0",
                    "file": {
                        "url": format!("{}/bad-sha.png", server.uri()),
                        "size": MAX_VIDEO_BYTES + 1,
                        "sha256": "c".repeat(64)
                    },
                    "preview": {
                        "url": format!("{}/bad-sha.png", server.uri()),
                        "size": png.len(),
                        "sha256": sha256_of(&png)
                    }
                },
                {
                    "id": "bad-license",
                    "version": 1,
                    "type": "image",
                    "name": localized("BadLic"),
                    "author": { "name": "A" },
                    "license": "CC-BY-NC-4.0",
                    "file": {
                        "url": format!("{}/bad-sha.png", server.uri()),
                        "size": png.len(),
                        "sha256": sha256_of(&png)
                    }
                },
                {
                    "id": "video-no-poster",
                    "version": 1,
                    "type": "video",
                    "name": localized("NoPoster"),
                    "author": { "name": "A" },
                    "license": "CC0-1.0",
                    "file": {
                        "url": format!("{}/bad-sha.png", server.uri()),
                        "size": 128,
                        "sha256": "d".repeat(64)
                    }
                }
            ]
        });

        Mock::given(method("GET"))
            .and(path("/index.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&index_json))
            .mount(&server)
            .await;

        let source = CatalogSource::for_test(format!("{}/index.json", server.uri()));
        let listed = list_with_source(dir, &source, true).await.unwrap();
        // Apenas os 3 primeiros passam na validação estática do manifesto; os
        // outros 4 são filtrados imediatamente da listagem.
        assert_eq!(listed.items.len(), 3);

        // SHA-256 divergente rejeitado antes da gravação atômica
        assert_eq!(
            download_with_source(dir, &source, "bad-sha")
                .await
                .unwrap_err()
                .code,
            Some(ErrorCode::Corrupt)
        );
        assert!(!community_root(dir).join("bad-sha").exists());

        // Magic byte inválido (HTML com hash certo) rejeitado
        assert_eq!(
            download_with_source(dir, &source, "bad-magic")
                .await
                .unwrap_err()
                .code,
            Some(ErrorCode::Corrupt)
        );
        assert!(!community_root(dir).join("bad-magic").exists());

        // Stream maior que o declarado abortado
        assert_eq!(
            download_with_source(dir, &source, "bad-stream-len")
                .await
                .unwrap_err()
                .code,
            Some(ErrorCode::Corrupt)
        );

        // Limites de tamanho, licença proibida e vídeo sem pôster rejeitados
        for rejected in [
            "too-big-image",
            "too-big-video",
            "bad-license",
            "video-no-poster",
        ] {
            assert_eq!(
                download_with_source(dir, &source, rejected)
                    .await
                    .unwrap_err()
                    .code,
                Some(ErrorCode::Corrupt)
            );
        }

        // Path traversal recusado em todas as operações
        for bad_id in ["../evil", "foo/bar", "foo\\bar", ".."] {
            assert!(download_with_source(dir, &source, bad_id).await.is_err());
            assert!(apply_installed(dir, bad_id).is_err());
            assert!(remove_installed(dir, bad_id).is_err());
            assert!(read_media_bytes(dir, Some(bad_id)).is_err());
            assert!(read_preview_bytes(dir, bad_id).is_err());
        }
    }

    #[tokio::test]
    async fn handles_404_as_empty_catalog_and_detects_updates_when_idle() {
        let server = MockServer::start().await;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let source = CatalogSource::for_test(format!("{}/index.json", server.uri()));

        // Antes do primeiro release do repositório: HTTP 404 => repo_ready = false
        Mock::given(method("GET"))
            .and(path("/index.json"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;

        let pre_release = list_with_source(dir, &source, true).await.unwrap();
        assert!(!pre_release.repo_ready);
        assert!(pre_release.items.is_empty());

        // Publica v1
        server.reset().await;
        let png_v1 = sample_png();
        Mock::given(method("GET"))
            .and(path("/bg.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png_v1.clone()))
            .mount(&server)
            .await;
        let idx_v1 = serde_json::json!({
            "items": [{
                "id": "retro-grid",
                "version": 1,
                "type": "image",
                "name": localized("Grade"),
                "author": { "name": "Kluis6" },
                "license": "CC0-1.0",
                "file": {
                    "url": format!("{}/bg.png", server.uri()),
                    "size": png_v1.len(),
                    "sha256": sha256_of(&png_v1)
                }
            }]
        });
        Mock::given(method("GET"))
            .and(path("/index.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&idx_v1))
            .mount(&server)
            .await;

        download_with_source(dir, &source, "retro-grid")
            .await
            .unwrap();
        assert!(updates_with_source(dir, &source, false, false)
            .await
            .is_empty());

        // Publica v2 no servidor
        server.reset().await;
        let png_v2 = sample_webp();
        Mock::given(method("GET"))
            .and(path("/bg2.webp"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png_v2.clone()))
            .mount(&server)
            .await;
        let idx_v2 = serde_json::json!({
            "items": [{
                "id": "retro-grid",
                "version": 2,
                "type": "image",
                "name": localized("Grade"),
                "author": { "name": "Kluis6" },
                "license": "CC0-1.0",
                "file": {
                    "url": format!("{}/bg2.webp", server.uri()),
                    "size": png_v2.len(),
                    "sha256": sha256_of(&png_v2)
                }
            }]
        });
        Mock::given(method("GET"))
            .and(path("/index.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&idx_v2))
            .mount(&server)
            .await;

        // Com jogo em execução, não consulta a rede mesmo com force = true.
        assert!(updates_with_source(dir, &source, true, true)
            .await
            .is_empty());

        // Em repouso e com force = true, detecta a versão 2.
        let outdated = updates_with_source(dir, &source, true, false).await;
        assert_eq!(outdated, vec!["retro-grid".to_owned()]);
    }

    #[tokio::test]
    async fn an_item_still_in_the_index_but_rejected_by_this_version_is_kept() {
        let server = MockServer::start().await;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let source = CatalogSource::for_test(format!("{}/index.json", server.uri()));

        let png = sample_png();
        Mock::given(method("GET"))
            .and(path("/img.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png.clone()))
            .mount(&server)
            .await;
        let item = |license: &str| {
            serde_json::json!({
                "id": "keep-wall",
                "version": 1,
                "type": "image",
                "name": localized("Fica"),
                "author": { "name": "Kluis6" },
                "license": license,
                "file": {
                    "url": format!("{}/img.png", server.uri()),
                    "size": png.len(),
                    "sha256": sha256_of(&png)
                }
            })
        };
        Mock::given(method("GET"))
            .and(path("/index.json"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({ "items": [item("CC0-1.0")] })),
            )
            .mount(&server)
            .await;
        download_with_source(dir, &source, "keep-wall")
            .await
            .unwrap();

        // O índice continua com o item, mas num formato que esta versão recusa
        // (licença fora da lista): ele não saiu do índice, então fica no disco.
        server.reset().await;
        Mock::given(method("GET"))
            .and(path("/index.json"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({ "items": [item("GPL-3.0")] })),
            )
            .mount(&server)
            .await;
        list_with_source(dir, &source, true).await.unwrap();
        assert!(community_root(dir).join("keep-wall").exists());
        let manifest = load_installed_manifest(&community_root(dir).join("keep-wall")).unwrap();
        assert!(!manifest.removed_from_index);
    }

    #[tokio::test]
    async fn removed_from_index_deletes_inactive_immediately_and_defers_active() {
        let server = MockServer::start().await;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let source = CatalogSource::for_test(format!("{}/index.json", server.uri()));

        let png = sample_png();
        Mock::given(method("GET"))
            .and(path("/img.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png.clone()))
            .mount(&server)
            .await;

        let idx_two = serde_json::json!({
            "items": [
                {
                    "id": "active-wall",
                    "version": 1,
                    "type": "image",
                    "name": localized("Ativo"),
                    "author": { "name": "Kluis6" },
                    "license": "CC0-1.0",
                    "file": {
                        "url": format!("{}/img.png", server.uri()),
                        "size": png.len(),
                        "sha256": sha256_of(&png)
                    }
                },
                {
                    "id": "inactive-wall",
                    "version": 1,
                    "type": "image",
                    "name": localized("Inativo"),
                    "author": { "name": "Kluis6" },
                    "license": "CC0-1.0",
                    "file": {
                        "url": format!("{}/img.png", server.uri()),
                        "size": png.len(),
                        "sha256": sha256_of(&png)
                    }
                },
                {
                    "id": "replacement-wall",
                    "version": 1,
                    "type": "image",
                    "name": localized("Novo"),
                    "author": { "name": "Kluis6" },
                    "license": "CC0-1.0",
                    "file": {
                        "url": format!("{}/img.png", server.uri()),
                        "size": png.len(),
                        "sha256": sha256_of(&png)
                    }
                }
            ]
        });
        Mock::given(method("GET"))
            .and(path("/index.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&idx_two))
            .mount(&server)
            .await;

        download_with_source(dir, &source, "active-wall")
            .await
            .unwrap();
        download_with_source(dir, &source, "inactive-wall")
            .await
            .unwrap();
        download_with_source(dir, &source, "replacement-wall")
            .await
            .unwrap();
        apply_installed(dir, "active-wall").unwrap();

        // Se o servidor responder 404, NADA instalado deve ser apagado.
        server.reset().await;
        Mock::given(method("GET"))
            .and(path("/index.json"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        list_with_source(dir, &source, true).await.unwrap();
        assert!(community_root(dir).join("active-wall").exists());
        assert!(community_root(dir).join("inactive-wall").exists());

        // Agora o índice responde HTTP 200 mantendo apenas `replacement-wall`.
        server.reset().await;
        let idx_after_removal = serde_json::json!({
            "items": [
                {
                    "id": "replacement-wall",
                    "version": 1,
                    "type": "image",
                    "name": localized("Novo"),
                    "author": { "name": "Kluis6" },
                    "license": "CC0-1.0",
                    "file": {
                        "url": format!("{}/img.png", server.uri()),
                        "size": png.len(),
                        "sha256": sha256_of(&png)
                    }
                }
            ]
        });
        Mock::given(method("GET"))
            .and(path("/index.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&idx_after_removal))
            .mount(&server)
            .await;

        let after = list_with_source(dir, &source, true).await.unwrap();
        // O item não ativo foi removido imediatamente.
        assert!(!community_root(dir).join("inactive-wall").exists());
        // O item ativo permanece no disco enquanto estiver em uso, marcado com removed_from_index.
        assert!(community_root(dir).join("active-wall").exists());
        let active_entry = after
            .items
            .iter()
            .find(|i| i.id == "active-wall")
            .expect("item ativo continua listado");
        assert!(active_entry.removed_from_index);
        assert!(active_entry.active);
        assert_eq!(read_media_bytes(dir, None).unwrap(), png);

        // Assim que o usuário aplica outro item, a pasta órfã `active-wall` é apagada!
        apply_installed(dir, "replacement-wall").unwrap();
        assert!(!community_root(dir).join("active-wall").exists());
        assert_eq!(read_active_id(dir).as_deref(), Some("replacement-wall"));
    }
}
