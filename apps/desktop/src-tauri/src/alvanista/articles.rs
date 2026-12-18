//! Catálogo público de artigos e análises do Alvanista para a tela `/artigos`
//! do ReEmu (`GET /api/partner/v1/articles`, com fallback para
//! `GET /api/v1/articles` quando o servidor ainda não expõe a rota de parceiro).
//!
//! Regras de segurança e desempenho:
//! - Toda busca de rede acontece aqui no Rust, nunca no webview e nunca
//!   durante um jogo aberto ou carregando.
//! - Na lista, o HTML (`content`) de terceiros nunca vai à interface: apenas
//!   título e resumo em texto puro (truncado em 220 caracteres). Só a leitura
//!   de um artigo (`alvanista_article_detail`) entrega o HTML, e a interface
//!   o lê com o `DOMParser` (scripts não executam; ver `lib/articleContent.ts`)
//!   e monta só as tags e os atributos de uma lista permitida, sem
//!   `innerHTML`.
//! - Links de dentro do artigo só abrem no navegador se estiverem no texto
//!   guardado daquele artigo (`alvanista_open_article_link`), como no Radar.
//! - A interface não recebe URLs cruas para abrir no navegador: pede a abertura
//!   por `id` (`alvanista_open_article`), que revalida o destino contra
//!   `is_site_url_against` antes de chamar `open_in_browser`.
//! - No fallback legado (`/api/v1/articles`), itens com `is_draft`, `is_nsfw`
//!   ou `visibility != "public"` são descartados imediatamente.

use super::client::{
    ClientError, LegacyArticleRecordWire, LegacyArticlesResponseWire, PartnerArticleItemWire,
    PartnerArticlesResponseWire,
};
use super::home::{is_game_running, normalize_lang};
use super::{config, is_site_url_against, open_in_browser, store, Alvanista};
use crate::app_error::{AppError, ErrorCode};
use db::AlvanistaRepo;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tauri::{AppHandle, Manager};

/// Validade da cópia local por `(escopo, idioma, página)`: 4 horas.
pub const ARTICLES_CACHE_TTL_SECS: i64 = 4 * 60 * 60;
const DEFAULT_PAGE_SIZE: u32 = 20;
const MAX_CACHED_PAGE: u32 = 5;
const MAX_SUMMARY_CHARS: usize = 220;
const MAX_URL_INDEX_ENTRIES: usize = 240;
const URL_INDEX_KEY: &str = "articles.urls.v1";
/// Texto completo dos últimos artigos lidos, para reler sem rede.
const DETAILS_KEY: &str = "articles.details.v1";
const MAX_CACHED_DETAILS: usize = 20;
/// Teto do HTML de um artigo (os de 2026-12 têm de 3 a 5 KB).
const MAX_CONTENT_BYTES: usize = 256 * 1024;
const MAX_LINK_CHARS: usize = 2048;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlvanistaArticleDto {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub summary: String,
    pub image_url: Option<String>,
    pub author_username: Option<String>,
    pub author_avatar_url: Option<String>,
    pub tags: Vec<String>,
    pub featured: bool,
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlvanistaArticlesPageDto {
    pub items: Vec<AlvanistaArticleDto>,
    pub total: u64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
    pub offline: bool,
}

/// Um artigo para ler dentro do ReEmu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlvanistaArticleDetailDto {
    pub article: AlvanistaArticleDto,
    /// HTML do Alvanista como veio. A interface só o lê pela lista permitida
    /// de `lib/articleContent.ts`; nunca vai para `innerHTML`.
    pub content_html: String,
    pub spoiler: bool,
    pub offline: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedArticleDetail {
    fetched_at: i64,
    entry: CachedArticleEntry,
    content_html: String,
    spoiler: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct StoredDetails {
    items: Vec<CachedArticleDetail>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedArticlesEnvelope {
    fetched_at: i64,
    items: Vec<CachedArticleEntry>,
    total: u64,
    page: u32,
    page_size: u32,
    has_more: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedArticleEntry {
    dto: AlvanistaArticleDto,
    url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct StoredUrlIndex {
    entries: Vec<(String, String)>,
}

pub fn normalize_scope(raw: Option<&str>) -> &'static str {
    match raw.unwrap_or("all").trim().to_ascii_lowercase().as_str() {
        "featured" => "featured",
        "reemu" => "reemu",
        _ => "all",
    }
}

fn cache_key(scope: &str, lang: &str, page: u32) -> String {
    format!("articles.cache.v1.{scope}.{lang}.p{page}")
}

fn clean_image_url(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    if !parsed.username().is_empty() || parsed.password().is_some() || parsed.host_str().is_none() {
        return None;
    }
    let allowed = if cfg!(any(debug_assertions, test)) {
        matches!(parsed.scheme(), "https" | "http")
    } else {
        parsed.scheme() == "https"
    };
    allowed.then(|| trimmed.to_owned())
}

/// Remove tags HTML simples, decodifica entidades comuns e colapsa espaços em
/// branco para produzir um resumo seguro em texto puro.
pub(crate) fn strip_html_to_excerpt(raw: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_chars * 2));
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' => {
                in_tag = false;
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">");
    let collapsed = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        return collapsed;
    }
    if max_chars <= 1 {
        return "…".to_owned();
    }
    let truncated: String = collapsed.chars().take(max_chars - 1).collect();
    format!("{}…", truncated.trim_end())
}

/// Calcula a URL canônica `/articles/<8 primeiros hex de post_id>` usada pelo
/// site do Alvanista quando consumimos o fallback `/api/v1/articles`.
pub(crate) fn build_legacy_article_url(site_base: &str, post_id: &str) -> Option<String> {
    let trimmed = post_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    let base = site_base.trim_end_matches('/');
    let hex_only: String = trimmed
        .chars()
        .filter(|c| *c != '-')
        .collect::<String>()
        .to_ascii_lowercase();
    let slug = if hex_only.len() >= 8 && hex_only[..8].bytes().all(|b| b.is_ascii_hexdigit()) {
        &hex_only[..8]
    } else if trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        trimmed
    } else {
        return None;
    };
    Some(format!("{base}/articles/{slug}"))
}

pub(crate) fn convert_legacy_articles_page(
    legacy: LegacyArticlesResponseWire,
    query: Option<&str>,
    site_base: &str,
) -> PartnerArticlesResponseWire {
    let needle = query
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let mut items = Vec::new();
    for rec in legacy.items {
        if let Some(conv) = convert_legacy_record(rec, site_base) {
            if let Some(ref q) = needle {
                let hay_title = conv.title.to_lowercase();
                let hay_sum = conv.summary.to_lowercase();
                let tag_hit = conv.tags.iter().any(|t| t.to_lowercase().contains(q));
                if !hay_title.contains(q) && !hay_sum.contains(q) && !tag_hit {
                    continue;
                }
            }
            items.push(conv);
        }
    }
    let filtered = needle.is_some();
    let total = if filtered {
        items.len() as u64
    } else {
        legacy.total.max(items.len() as u64)
    };
    PartnerArticlesResponseWire {
        items,
        total,
        page: legacy.page.max(1),
        page_size: legacy.page_size.max(DEFAULT_PAGE_SIZE),
        has_more: if filtered { false } else { legacy.has_more },
    }
}

fn convert_legacy_record(
    rec: LegacyArticleRecordWire,
    site_base: &str,
) -> Option<PartnerArticleItemWire> {
    if rec.is_draft || rec.is_nsfw || rec.visibility.trim() != "public" {
        return None;
    }
    let id = rec.post_id.trim().to_owned();
    let title = strip_html_to_excerpt(rec.title.as_deref().unwrap_or(""), 180);
    if id.is_empty() || title.is_empty() {
        return None;
    }
    let url = build_legacy_article_url(site_base, &id)?;
    let raw_summary = rec
        .summary
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or(rec.content.as_deref())
        .unwrap_or("");
    let summary = strip_html_to_excerpt(raw_summary, MAX_SUMMARY_CHARS);
    let kind = match rec
        .post_type
        .as_deref()
        .unwrap_or("article")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "review" => "review".to_owned(),
        _ => "article".to_owned(),
    };
    Some(PartnerArticleItemWire {
        id,
        kind,
        title,
        summary,
        image_url: rec.featured_image,
        url,
        author_username: rec
            .author_username
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty()),
        author_avatar_url: rec.author_avatar_url,
        tags: rec
            .tags
            .into_iter()
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .take(8)
            .collect(),
        featured: rec.is_featured,
        published_at: rec
            .created_at
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty()),
    })
}

fn sanitize_partner_items(
    items: Vec<PartnerArticleItemWire>,
    site_base: &str,
) -> Vec<CachedArticleEntry> {
    let mut out = Vec::with_capacity(items.len());
    let mut seen = std::collections::HashSet::new();
    for item in items {
        let id = item.id.trim().to_owned();
        let title = strip_html_to_excerpt(&item.title, 180);
        let url = item.url.trim().to_owned();
        if id.is_empty() || title.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        if !is_site_url_against(&url, site_base) {
            continue;
        }
        let kind = match item.kind.trim().to_ascii_lowercase().as_str() {
            "review" => "review".to_owned(),
            _ => "article".to_owned(),
        };
        let summary = strip_html_to_excerpt(&item.summary, MAX_SUMMARY_CHARS);
        let dto = AlvanistaArticleDto {
            id,
            kind,
            title,
            summary,
            image_url: clean_image_url(item.image_url.as_deref()),
            author_username: item
                .author_username
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            author_avatar_url: clean_image_url(item.author_avatar_url.as_deref()),
            tags: item
                .tags
                .into_iter()
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty())
                .take(8)
                .collect(),
            featured: item.featured,
            published_at: item
                .published_at
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
        };
        out.push(CachedArticleEntry { dto, url });
    }
    out
}

async fn read_cached_envelope(repo: &AlvanistaRepo, key: &str) -> Option<CachedArticlesEnvelope> {
    let raw = repo.state_get(key).await.ok().flatten()?;
    serde_json::from_str::<CachedArticlesEnvelope>(&raw).ok()
}

async fn record_verified_urls(repo: &AlvanistaRepo, entries: &[CachedArticleEntry]) {
    if entries.is_empty() {
        return;
    }
    let mut index = repo
        .state_get(URL_INDEX_KEY)
        .await
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<StoredUrlIndex>(&s).ok())
        .unwrap_or_default();
    let mut map: HashMap<String, usize> = index
        .entries
        .iter()
        .enumerate()
        .map(|(i, (k, _))| (k.clone(), i))
        .collect();
    for entry in entries {
        if let Some(&pos) = map.get(&entry.dto.id) {
            index.entries[pos].1 = entry.url.clone();
        } else {
            map.insert(entry.dto.id.clone(), index.entries.len());
            index
                .entries
                .push((entry.dto.id.clone(), entry.url.clone()));
        }
    }
    if index.entries.len() > MAX_URL_INDEX_ENTRIES {
        let drop_count = index.entries.len() - MAX_URL_INDEX_ENTRIES;
        index.entries.drain(0..drop_count);
    }
    if let Ok(json) = serde_json::to_string(&index) {
        let _ = repo.state_set(URL_INDEX_KEY, &json).await;
    }
}

async fn lookup_verified_url(repo: &AlvanistaRepo, id: &str) -> Option<String> {
    let raw = repo.state_get(URL_INDEX_KEY).await.ok().flatten()?;
    let index: StoredUrlIndex = serde_json::from_str(&raw).ok()?;
    index
        .entries
        .into_iter()
        .rev()
        .find(|(k, _)| k == id)
        .map(|(_, url)| url)
}

fn filter_cached_by_query(
    entries: &[CachedArticleEntry],
    query: Option<&str>,
) -> Vec<AlvanistaArticleDto> {
    let Some(q) = query
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
    else {
        return entries.iter().map(|e| e.dto.clone()).collect();
    };
    entries
        .iter()
        .filter(|e| {
            e.dto.title.to_lowercase().contains(&q)
                || e.dto.summary.to_lowercase().contains(&q)
                || e.dto
                    .author_username
                    .as_deref()
                    .map(|u| u.to_lowercase().contains(&q))
                    .unwrap_or(false)
                || e.dto.tags.iter().any(|t| t.to_lowercase().contains(&q))
        })
        .map(|e| e.dto.clone())
        .collect()
}

impl Alvanista {
    pub async fn articles_page(
        &self,
        scope: Option<&str>,
        page: u32,
        query: Option<&str>,
        lang: Option<&str>,
        force_refresh: bool,
        is_playing: bool,
    ) -> Result<AlvanistaArticlesPageDto, AppError> {
        self.articles_page_at(
            scope,
            page,
            query,
            lang,
            force_refresh,
            is_playing,
            store::now_secs(),
            &config::base_urls().0,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn articles_page_at(
        &self,
        scope: Option<&str>,
        page: u32,
        query: Option<&str>,
        lang: Option<&str>,
        force_refresh: bool,
        is_playing: bool,
        now_secs: i64,
        site_base: &str,
    ) -> Result<AlvanistaArticlesPageDto, AppError> {
        let scope = normalize_scope(scope);
        let lang = normalize_lang(lang);
        let page = page.max(1);
        let clean_query: Option<String> = query
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(80).collect());
        let repo = self.repo();
        let can_cache_page = clean_query.is_none() && page <= MAX_CACHED_PAGE;
        let key = cache_key(scope, lang, page);
        let cached = if can_cache_page {
            read_cached_envelope(&repo, &key).await
        } else {
            read_cached_envelope(&repo, &cache_key(scope, lang, 1)).await
        };

        let cache_fresh = can_cache_page
            && !force_refresh
            && cached
                .as_ref()
                .map(|c| now_secs.saturating_sub(c.fetched_at) < ARTICLES_CACHE_TTL_SECS)
                .unwrap_or(false);

        if is_playing || cache_fresh {
            if let Some(env) = cached {
                record_verified_urls(&repo, &env.items).await;
                let items = filter_cached_by_query(&env.items, clean_query.as_deref());
                let filtered = clean_query.is_some();
                return Ok(AlvanistaArticlesPageDto {
                    total: if filtered {
                        items.len() as u64
                    } else {
                        env.total
                    },
                    items,
                    page: env.page,
                    page_size: env.page_size,
                    has_more: if filtered { false } else { env.has_more },
                    offline: is_playing && !cache_fresh,
                });
            }
            if is_playing {
                return Ok(AlvanistaArticlesPageDto {
                    items: Vec::new(),
                    total: 0,
                    page,
                    page_size: DEFAULT_PAGE_SIZE,
                    has_more: false,
                    offline: true,
                });
            }
        }

        match self
            .client
            .get_articles_page(
                scope,
                page,
                DEFAULT_PAGE_SIZE,
                clean_query.as_deref(),
                lang,
                site_base,
            )
            .await
        {
            Ok(wire) => {
                let entries = sanitize_partner_items(wire.items, site_base);
                record_verified_urls(&repo, &entries).await;
                let env = CachedArticlesEnvelope {
                    fetched_at: now_secs,
                    total: wire.total.max(entries.len() as u64),
                    page: wire.page.max(page),
                    page_size: wire.page_size.max(DEFAULT_PAGE_SIZE),
                    has_more: wire.has_more,
                    items: entries,
                };
                if can_cache_page {
                    if let Ok(json) = serde_json::to_string(&env) {
                        let _ = repo.state_set(&key, &json).await;
                    }
                }
                Ok(AlvanistaArticlesPageDto {
                    items: env.items.into_iter().map(|e| e.dto).collect(),
                    total: env.total,
                    page: env.page,
                    page_size: env.page_size,
                    has_more: env.has_more,
                    offline: false,
                })
            }
            Err(e) => {
                log::info!(
                    "alvanista: sem resposta em /articles ({scope}, p={page}), tentando cache: {e}"
                );
                if let Some(env) = cached {
                    record_verified_urls(&repo, &env.items).await;
                    let items = filter_cached_by_query(&env.items, clean_query.as_deref());
                    let filtered = clean_query.is_some();
                    return Ok(AlvanistaArticlesPageDto {
                        total: if filtered {
                            items.len() as u64
                        } else {
                            env.total
                        },
                        items,
                        page: env.page,
                        page_size: env.page_size,
                        has_more: if filtered { false } else { env.has_more },
                        offline: true,
                    });
                }
                Err(AppError::new(
                    ErrorCode::Offline,
                    "não foi possível carregar os artigos do Alvanista",
                ))
            }
        }
    }

    pub async fn open_article(&self, id: &str) -> Result<(), AppError> {
        self.open_article_with(id, &config::base_urls().0, open_in_browser)
            .await
    }

    pub(crate) async fn open_article_with<F>(
        &self,
        id: &str,
        site_base: &str,
        open: F,
    ) -> Result<(), AppError>
    where
        F: FnOnce(&str) -> Result<(), String>,
    {
        let clean_id = id.trim();
        if clean_id.is_empty() {
            return Err(AppError::new(ErrorCode::NotFound, "artigo inválido"));
        }
        let repo = self.repo();
        let url = lookup_verified_url(&repo, clean_id)
            .await
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "artigo não encontrado no cache"))?;
        let trimmed_url = url.trim();
        if !is_site_url_against(trimmed_url, site_base) {
            return Err(AppError::from("URL fora do site do Alvanista"));
        }
        open(trimmed_url).map_err(|e| {
            log::warn!("alvanista: não abriu o artigo {clean_id}: {e}");
            AppError::from(e)
        })
    }
}

/// Id de artigo aceito na rota `/api/v1/articles/{id}`: o `post_id` (UUID)
/// ou o número, sem nada que mude o caminho da URL.
pub(crate) fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn truncate_utf8(mut text: String, max_bytes: usize) -> String {
    if text.len() > max_bytes {
        let mut cut = max_bytes;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
    }
    text
}

fn is_https_link(url: &str) -> bool {
    url.len() <= MAX_LINK_CHARS
        && url::Url::parse(url).is_ok_and(|u| {
            u.scheme() == "https"
                && u.host_str().is_some()
                && u.username().is_empty()
                && u.password().is_none()
        })
}

/// O link aparece como valor de atributo no HTML guardado do artigo (com o
/// `&` cru ou como `&amp;`, como o `DOMParser` o devolve).
fn content_links_to(html: &str, url: &str) -> bool {
    let escaped = url.replace('&', "&amp;");
    [url, escaped.as_str()]
        .iter()
        .any(|u| html.contains(&format!("\"{u}\"")) || html.contains(&format!("'{u}'")))
}

async fn read_details(repo: &AlvanistaRepo) -> StoredDetails {
    repo.state_get(DETAILS_KEY)
        .await
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<StoredDetails>(&raw).ok())
        .unwrap_or_default()
}

async fn cached_detail(repo: &AlvanistaRepo, id: &str) -> Option<CachedArticleDetail> {
    read_details(repo)
        .await
        .items
        .into_iter()
        .find(|d| d.entry.dto.id == id)
}

async fn save_detail(repo: &AlvanistaRepo, detail: &CachedArticleDetail) {
    let mut stored = read_details(repo).await;
    stored
        .items
        .retain(|d| d.entry.dto.id != detail.entry.dto.id);
    stored.items.push(detail.clone());
    if stored.items.len() > MAX_CACHED_DETAILS {
        let drop_count = stored.items.len() - MAX_CACHED_DETAILS;
        stored.items.drain(0..drop_count);
    }
    if let Ok(json) = serde_json::to_string(&stored) {
        let _ = repo.state_set(DETAILS_KEY, &json).await;
    }
}

async fn forget_detail(repo: &AlvanistaRepo, id: &str) {
    let mut stored = read_details(repo).await;
    let before = stored.items.len();
    stored.items.retain(|d| d.entry.dto.id != id);
    if stored.items.len() != before {
        if let Ok(json) = serde_json::to_string(&stored) {
            let _ = repo.state_set(DETAILS_KEY, &json).await;
        }
    }
}

fn detail_dto(detail: CachedArticleDetail, offline: bool) -> AlvanistaArticleDetailDto {
    AlvanistaArticleDetailDto {
        article: detail.entry.dto,
        content_html: detail.content_html,
        spoiler: detail.spoiler,
        offline,
    }
}

impl Alvanista {
    pub async fn article_detail(
        &self,
        id: &str,
        is_playing: bool,
    ) -> Result<AlvanistaArticleDetailDto, AppError> {
        self.article_detail_at(id, is_playing, store::now_secs(), &config::base_urls().0)
            .await
    }

    /// Mesmas regras da lista: cópia local por 4 horas, nada de rede com
    /// jogo aberto e descarte de rascunho, +18 e não público.
    pub(crate) async fn article_detail_at(
        &self,
        id: &str,
        is_playing: bool,
        now_secs: i64,
        site_base: &str,
    ) -> Result<AlvanistaArticleDetailDto, AppError> {
        let id = id.trim();
        if !is_valid_id(id) {
            return Err(AppError::new(ErrorCode::NotFound, "artigo inválido"));
        }
        let repo = self.repo();
        let cached = cached_detail(&repo, id).await;
        let fresh = cached
            .as_ref()
            .is_some_and(|d| now_secs.saturating_sub(d.fetched_at) < ARTICLES_CACHE_TTL_SECS);
        if is_playing || fresh {
            if let Some(detail) = cached {
                record_verified_urls(&repo, std::slice::from_ref(&detail.entry)).await;
                return Ok(detail_dto(detail, is_playing && !fresh));
            }
            if is_playing {
                return Err(AppError::new(
                    ErrorCode::Offline,
                    "artigo do Alvanista indisponível com o jogo aberto",
                ));
            }
        }

        match self.client.get_article(id).await {
            Ok(record) => {
                let content = truncate_utf8(
                    record.content.clone().unwrap_or_default(),
                    MAX_CONTENT_BYTES,
                );
                let spoiler = record.is_spoiler;
                let entry = convert_legacy_record(record, site_base)
                    .and_then(|item| sanitize_partner_items(vec![item], site_base).pop())
                    .filter(|entry| entry.dto.id == id);
                let Some(entry) = entry else {
                    forget_detail(&repo, id).await;
                    return Err(AppError::new(ErrorCode::NotFound, "artigo não público"));
                };
                record_verified_urls(&repo, std::slice::from_ref(&entry)).await;
                let detail = CachedArticleDetail {
                    fetched_at: now_secs,
                    entry,
                    content_html: content,
                    spoiler,
                };
                save_detail(&repo, &detail).await;
                Ok(detail_dto(detail, false))
            }
            Err(ClientError::Rejected(_)) => {
                forget_detail(&repo, id).await;
                Err(AppError::new(ErrorCode::NotFound, "artigo não encontrado"))
            }
            Err(e) => {
                log::info!("alvanista: sem resposta em /articles/{id}, tentando cache: {e}");
                match cached {
                    Some(detail) => {
                        record_verified_urls(&repo, std::slice::from_ref(&detail.entry)).await;
                        Ok(detail_dto(detail, true))
                    }
                    None => Err(AppError::new(
                        ErrorCode::Offline,
                        "não foi possível carregar o artigo do Alvanista",
                    )),
                }
            }
        }
    }

    pub async fn open_article_link(&self, id: &str, url: &str) -> Result<(), AppError> {
        self.open_article_link_with(id, url, |u| {
            open::that_detached(u).map_err(|e| e.to_string())
        })
        .await
    }

    /// Abre no navegador um link do texto de um artigo já lido: só `https`
    /// e só se o link estiver no HTML guardado daquele artigo.
    pub(crate) async fn open_article_link_with<F>(
        &self,
        id: &str,
        url: &str,
        open: F,
    ) -> Result<(), AppError>
    where
        F: FnOnce(&str) -> Result<(), String>,
    {
        let id = id.trim();
        let url = url.trim();
        if !is_valid_id(id) || !is_https_link(url) {
            return Err(AppError::from("link inválido"));
        }
        let detail = cached_detail(&self.repo(), id)
            .await
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "artigo não encontrado no cache"))?;
        if !content_links_to(&detail.content_html, url) {
            return Err(AppError::from("link fora do artigo"));
        }
        open(url).map_err(|e| {
            log::warn!("alvanista: não abriu um link do artigo {id}: {e}");
            AppError::from(e)
        })
    }
}

fn alva_for_cmd(app: &AppHandle) -> Result<tauri::State<'_, Alvanista>, AppError> {
    app.try_state::<Alvanista>()
        .ok_or_else(|| AppError::from("integração do Alvanista indisponível"))
}

#[tauri::command]
pub async fn alvanista_articles_list(
    app: AppHandle,
    scope: Option<String>,
    page: Option<u32>,
    query: Option<String>,
    lang: Option<String>,
    force_refresh: Option<bool>,
) -> Result<AlvanistaArticlesPageDto, AppError> {
    let alva = alva_for_cmd(&app)?;
    alva.articles_page(
        scope.as_deref(),
        page.unwrap_or(1),
        query.as_deref(),
        lang.as_deref(),
        force_refresh.unwrap_or(false),
        is_game_running(&app),
    )
    .await
}

#[tauri::command]
pub async fn alvanista_open_article(app: AppHandle, id: String) -> Result<(), AppError> {
    let alva = alva_for_cmd(&app)?;
    alva.open_article(&id).await
}

#[tauri::command]
pub async fn alvanista_article_detail(
    app: AppHandle,
    id: String,
) -> Result<AlvanistaArticleDetailDto, AppError> {
    let alva = alva_for_cmd(&app)?;
    alva.article_detail(&id, is_game_running(&app)).await
}

#[tauri::command]
pub async fn alvanista_open_article_link(
    app: AppHandle,
    id: String,
    url: String,
) -> Result<(), AppError> {
    let alva = alva_for_cmd(&app)?;
    alva.open_article_link(&id, &url).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alvanista::client::Client;
    use crate::alvanista::store::test_support::{store_with, MemSecrets};
    use std::cell::RefCell;
    use std::sync::atomic::Ordering;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn test_alva(api_url: &str) -> (Alvanista, std::sync::Arc<MemSecrets>) {
        let (store, secrets) = store_with(MemSecrets::default()).await;
        let client = Client::with_api(api_url.to_owned(), store);
        (Alvanista::new(client), secrets)
    }

    #[test]
    fn strip_html_and_legacy_url_helpers_sanitize_cleanly() {
        let plain = strip_html_to_excerpt(
            "<p>Análise de <strong>Chrono&nbsp;Trigger</strong> &amp; dicas!</p>",
            220,
        );
        assert_eq!(plain, "Análise de Chrono Trigger & dicas!");
        assert_eq!(
            build_legacy_article_url(
                "https://www.alvanista.com",
                "550e8400-e29b-41d4-a716-446655440000"
            ),
            Some("https://www.alvanista.com/articles/550e8400".to_owned())
        );
    }

    #[tokio::test]
    async fn partner_articles_caches_validates_site_url_and_opens_by_id() {
        let server = MockServer::start().await;
        let site_base = "https://www.alvanista.com";
        Mock::given(method("GET"))
            .and(path("/api/partner/v1/articles"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "items": [
                    {
                        "id": "art-1",
                        "kind": "article",
                        "title": "Shaders CRT no ReEmu",
                        "summary": "<p>Guia prático de shaders.</p>",
                        "image_url": "https://cdn.alvanista.com/crt.webp",
                        "url": "https://www.alvanista.com/articles/550e8400",
                        "author_username": "edward",
                        "tags": ["ReEmu", "CRT"],
                        "featured": true,
                        "published_at": "2026-12-15T18:00:00Z"
                    },
                    {
                        "id": "evil-1",
                        "kind": "article",
                        "title": "Link externo malicioso",
                        "summary": "deve ser descartado",
                        "url": "https://evil.example/phish"
                    }
                ],
                "total": 2,
                "page": 1,
                "page_size": 20,
                "has_more": false
            })))
            .expect(1)
            .mount(&server)
            .await;

        let (alva, secrets) = test_alva(&server.uri()).await;
        let first = alva
            .articles_page_at(
                Some("all"),
                1,
                None,
                Some("pt-BR"),
                false,
                false,
                1000,
                site_base,
            )
            .await
            .unwrap();
        assert_eq!(first.items.len(), 1);
        assert_eq!(first.items[0].id, "art-1");
        assert_eq!(first.items[0].summary, "Guia prático de shaders.");
        assert!(!first.offline);
        assert_eq!(secrets.calls.load(Ordering::SeqCst), 0);

        // Segunda chamada dentro do TTL de 4h não bate na rede (expect(1) no mock).
        let cached = alva
            .articles_page_at(
                Some("all"),
                1,
                None,
                Some("pt-BR"),
                false,
                true,
                1200,
                site_base,
            )
            .await
            .unwrap();
        assert_eq!(cached.items.len(), 1);
        assert!(!cached.offline);

        let opened = RefCell::new(Vec::new());
        alva.open_article_with("art-1", site_base, |u| {
            opened.borrow_mut().push(u.to_owned());
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(
            opened.into_inner(),
            vec!["https://www.alvanista.com/articles/550e8400".to_owned()]
        );

        assert!(alva
            .open_article_with("evil-1", site_base, |_| Ok(()))
            .await
            .is_err());
    }

    #[tokio::test]
    async fn falls_back_to_v1_articles_on_404_and_discards_draft_nsfw_or_private() {
        let server = MockServer::start().await;
        let site_base = "https://www.alvanista.com";
        Mock::given(method("GET"))
            .and(path("/api/partner/v1/articles"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/v1/articles"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "items": [
                    {
                        "post_id": "a1b2c3d4-e29b-41d4-a716-446655440000",
                        "title": "Artigo Público",
                        "content": "<p>Texto <b>limpo</b> sem HTML.</p>",
                        "post_type": "article",
                        "is_draft": false,
                        "is_nsfw": false,
                        "is_featured": true,
                        "visibility": "public",
                        "tags": ["ReEmu"],
                        "author_username": "toymak3r",
                        "created_at": "2026-12-14T10:00:00Z"
                    },
                    {
                        "post_id": "bbbbbbbb-e29b-41d4-a716-446655440000",
                        "title": "Rascunho",
                        "is_draft": true,
                        "is_nsfw": false,
                        "visibility": "public"
                    },
                    {
                        "post_id": "cccccccc-e29b-41d4-a716-446655440000",
                        "title": "NSFW",
                        "is_draft": false,
                        "is_nsfw": true,
                        "visibility": "public"
                    },
                    {
                        "post_id": "dddddddd-e29b-41d4-a716-446655440000",
                        "title": "Somente Gamers",
                        "is_draft": false,
                        "is_nsfw": false,
                        "visibility": "friends"
                    }
                ],
                "total": 4,
                "page": 1,
                "page_size": 20,
                "has_more": false
            })))
            .mount(&server)
            .await;

        let (alva, secrets) = test_alva(&server.uri()).await;
        let page = alva
            .articles_page_at(
                Some("reemu"),
                1,
                None,
                Some("pt-BR"),
                true,
                false,
                2000,
                site_base,
            )
            .await
            .unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].title, "Artigo Público");
        assert_eq!(page.items[0].summary, "Texto limpo sem HTML.");
        assert_eq!(secrets.calls.load(Ordering::SeqCst), 0);

        let opened = RefCell::new(String::new());
        alva.open_article_with("a1b2c3d4-e29b-41d4-a716-446655440000", site_base, |u| {
            *opened.borrow_mut() = u.to_owned();
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(
            opened.into_inner(),
            "https://www.alvanista.com/articles/a1b2c3d4"
        );
    }

    #[tokio::test]
    async fn fallback_search_looks_past_the_first_page() {
        use wiremock::matchers::query_param;
        let server = MockServer::start().await;
        let site_base = "https://www.alvanista.com";
        Mock::given(method("GET"))
            .and(path("/api/partner/v1/articles"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        let record = |id: &str, title: &str| {
            serde_json::json!({
                "post_id": id,
                "title": title,
                "is_draft": false,
                "is_nsfw": false,
                "visibility": "public"
            })
        };
        Mock::given(method("GET"))
            .and(path("/api/v1/articles"))
            .and(query_param("page", "1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "items": [record("a1a1a1a1-0000", "Notícias da semana")],
                "total": 2, "page": 1, "page_size": 40, "has_more": true
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/v1/articles"))
            .and(query_param("page", "2"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "items": [record("b2b2b2b2-0000", "Análise de Chrono Trigger")],
                "total": 2, "page": 2, "page_size": 40, "has_more": false
            })))
            .mount(&server)
            .await;

        let (alva, _secrets) = test_alva(&server.uri()).await;
        let page = alva
            .articles_page_at(
                Some("all"),
                1,
                Some("chrono"),
                Some("pt-BR"),
                true,
                false,
                2000,
                site_base,
            )
            .await
            .unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].title, "Análise de Chrono Trigger");
        assert!(!page.has_more);
    }

    const DETAIL_ID: &str = "5488f64e-1285-4938-bc74-34162603f734";

    fn detail_body(extra: serde_json::Value) -> serde_json::Value {
        let mut body = serde_json::json!({
            "post_id": DETAIL_ID,
            "title": "CORDURA chega ao Steam",
            "content": "<p>Veja na <a href=\"https://store.steampowered.com/app/1?a=1&amp;b=2\">loja</a>.</p><script>alert(1)</script>",
            "post_type": "article",
            "featured_image": "https://cdn.alvanista.com/cordura.webp",
            "is_draft": false,
            "is_nsfw": false,
            "is_spoiler": true,
            "visibility": "public",
            "tags": ["Indie"],
            "created_at": "2026-12-17T10:00:00Z",
            "author_username": "edward"
        });
        if let (Some(map), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
            for (k, v) in extra {
                map.insert(k.clone(), v.clone());
            }
        }
        body
    }

    #[tokio::test]
    async fn article_detail_caches_text_and_opens_only_links_from_the_article() {
        let server = MockServer::start().await;
        let site_base = "https://www.alvanista.com";
        Mock::given(method("GET"))
            .and(path(format!("/api/v1/articles/{DETAIL_ID}")))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(detail_body(serde_json::json!({}))),
            )
            .expect(1)
            .mount(&server)
            .await;
        let (alva, _) = test_alva(&server.uri()).await;

        let first = alva
            .article_detail_at(DETAIL_ID, false, 1_000, site_base)
            .await
            .unwrap();
        assert_eq!(first.article.id, DETAIL_ID);
        assert_eq!(first.article.title, "CORDURA chega ao Steam");
        assert!(first.content_html.contains("store.steampowered.com"));
        assert!(first.spoiler);
        assert!(!first.offline);

        // Dentro das 4 horas, a cópia local responde sem rede (`expect(1)`).
        let again = alva
            .article_detail_at(DETAIL_ID, false, 1_000 + 60, site_base)
            .await
            .unwrap();
        assert_eq!(again.content_html, first.content_html);

        let opened = RefCell::new(Vec::<String>::new());
        let steam = "https://store.steampowered.com/app/1?a=1&b=2";
        alva.open_article_link_with(DETAIL_ID, steam, |u| {
            opened.borrow_mut().push(u.to_owned());
            Ok(())
        })
        .await
        .unwrap();
        for bad in [
            "https://evil.example/",
            "javascript:alert(1)",
            "http://store.steampowered.com/app/1?a=1&b=2",
        ] {
            assert!(alva
                .open_article_link_with(DETAIL_ID, bad, |u| {
                    opened.borrow_mut().push(u.to_owned());
                    Ok(())
                })
                .await
                .is_err());
        }
        assert_eq!(opened.borrow().as_slice(), [steam.to_owned()]);

        // "Ver no Alvanista" abre o endereço validado do artigo lido.
        alva.open_article_with(DETAIL_ID, site_base, |u| {
            opened.borrow_mut().push(u.to_owned());
            Ok(())
        })
        .await
        .unwrap();
        assert!(opened.borrow()[1].starts_with("https://www.alvanista.com/"));
    }

    #[tokio::test]
    async fn article_detail_rejects_invalid_ids_and_non_public_posts() {
        let server = MockServer::start().await;
        let site_base = "https://www.alvanista.com";
        Mock::given(method("GET"))
            .and(path(format!("/api/v1/articles/{DETAIL_ID}")))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(detail_body(serde_json::json!({ "is_nsfw": true }))),
            )
            .mount(&server)
            .await;
        let (alva, _) = test_alva(&server.uri()).await;

        let too_long = "a".repeat(65);
        for bad in ["", "../me", "a/b", "id?x=1", too_long.as_str()] {
            assert!(alva
                .article_detail_at(bad, false, 1_000, site_base)
                .await
                .is_err());
        }
        let err = alva
            .article_detail_at(DETAIL_ID, false, 1_000, site_base)
            .await
            .unwrap_err();
        assert_eq!(err.code, Some(ErrorCode::NotFound));
        assert!(alva
            .open_article_link_with(DETAIL_ID, "https://store.steampowered.com/", |_| Ok(()))
            .await
            .is_err());
    }

    #[tokio::test]
    async fn article_detail_uses_the_cache_offline_and_skips_the_network_while_playing() {
        let server = MockServer::start().await;
        let site_base = "https://www.alvanista.com";
        Mock::given(method("GET"))
            .and(path(format!("/api/v1/articles/{DETAIL_ID}")))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(detail_body(serde_json::json!({}))),
            )
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(format!("/api/v1/articles/{DETAIL_ID}")))
            .respond_with(ResponseTemplate::new(503))
            .mount(&server)
            .await;
        let (alva, _) = test_alva(&server.uri()).await;

        // Com jogo aberto e sem cópia local, nada de rede.
        let playing = alva
            .article_detail_at(DETAIL_ID, true, 1_000, site_base)
            .await
            .unwrap_err();
        assert_eq!(playing.code, Some(ErrorCode::Offline));
        assert_eq!(server.received_requests().await.unwrap().len(), 0);

        alva.article_detail_at(DETAIL_ID, false, 1_000, site_base)
            .await
            .unwrap();
        let stale = 1_000 + ARTICLES_CACHE_TTL_SECS + 1;
        let offline = alva
            .article_detail_at(DETAIL_ID, false, stale, site_base)
            .await
            .unwrap();
        assert!(offline.offline);
        assert!(offline.content_html.contains("loja"));
    }
}
