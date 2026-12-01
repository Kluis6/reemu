//! Radar de Criadores do Alvanista (`roster`): lives, videos, player de
//! podcasts com continuidade ("de onde parou continua"), execucao em segundo
//! plano integrada ao `BackgroundRuntime` (System Tray), telemetria estatistica
//! (`roster_events` + Creator Media Stats `/roster/listen`) e notificacoes
//! adaptativas.

use crate::alvanista::client::{partner_error_code, ClientError};
use crate::alvanista::{config, home, is_site_url_against, store, Alvanista};
use crate::background::{BackgroundRuntime, ResourceCaps, WorkloadGuard, WorkloadSpec};
use crate::presence::ActivityCoordinator;
use db::AlvanistaRepo;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;
use tokio::time::Instant;

pub const RADAR_FEED_EVENT: &str = "creator-radar-feed";
pub const RADAR_NOTIFICATION_EVENT: &str = "creator-radar-notification";
pub const PODCAST_TRAY_EVENT: &str = "podcast-tray-command";

pub const TRAY_ACTION_PODCAST_TOGGLE: &str = "podcast.toggle";
pub const TRAY_ACTION_PODCAST_FORWARD: &str = "podcast.forward";
pub const TRAY_ACTION_PODCAST_STOP: &str = "podcast.stop";

/// Cadencia de verificacao de lives, novos videos e episodios:
/// - Primeiro plano: a cada `2 min`;
/// - Segundo plano / System Tray: recuo gradual `5m -> 10m -> 20m -> 30m`.
pub const RADAR_FG_EVERY: Duration = Duration::from_secs(2 * 60);
pub const RADAR_BG_STEPS: [Duration; 4] = [
    Duration::from_secs(5 * 60),
    Duration::from_secs(10 * 60),
    Duration::from_secs(20 * 60),
    Duration::from_secs(30 * 60),
];

const MAX_LOCAL_PROGRESS_ITEMS: usize = 200;
const MAX_NOTIFIED_IDS: usize = 160;
const MAX_QUEUED_REPORTS: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "RadarCommunity"))]
pub struct RadarCommunityDto {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub url: Option<String>,
    /// Logo da comunidade, já no tamanho de cartão. É a cara de todo item do
    /// Radar: uma live, um episódio ou um vídeo é da comunidade, não do admin
    /// que ligou o canal. `None` quando a comunidade nunca subiu um.
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "RadarPublisher"))]
pub struct RadarPublisherDto {
    pub id: String,
    pub handle: String,
    pub avatar_url: Option<String>,
    pub creator_flairs: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "RadarMedia"))]
pub struct RadarMediaDto {
    pub platform: Option<String>,
    pub channel_or_video_id: Option<String>,
    pub external_url: Option<String>,
    pub started_at: Option<String>,
    pub expires_at: Option<String>,
    pub audio_url: Option<String>,
    pub artwork_url: Option<String>,
    pub video_url: Option<String>,
    pub thumbnail_url: Option<String>,
    pub post_url: Option<String>,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub duration_s: Option<i64>,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub resume_position_s: Option<i64>,
    pub completed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "RadarItem"))]
pub struct RadarItemDto {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub community: RadarCommunityDto,
    pub publisher: RadarPublisherDto,
    pub published_at: String,
    pub unseen: bool,
    pub media: RadarMediaDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "RadarFeed"))]
pub struct RadarFeedDto {
    pub generated_at: String,
    pub last_seen_at: Option<String>,
    pub offline: bool,
    pub items: Vec<RadarItemDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "RadarPodcastSummary"))]
pub struct RadarPodcastSummaryDto {
    pub title: String,
    pub author: String,
    pub image_url: Option<String>,
    pub gallery_public: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "RadarEpisode"))]
pub struct RadarEpisodeDto {
    pub id: String,
    pub guid: String,
    pub title: String,
    pub image_url: Option<String>,
    pub audio_url: String,
    pub audio_r2_url: Option<String>,
    pub published_at: Option<String>,
    #[cfg_attr(test, ts(type = "number"))]
    pub duration_seconds: i64,
    pub post_id: Option<String>,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub resume_position_s: Option<i64>,
    pub completed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "RadarEpisodesPage"))]
pub struct RadarEpisodesPageDto {
    pub items: Vec<RadarEpisodeDto>,
    #[cfg_attr(test, ts(type = "number"))]
    pub total: i64,
    #[cfg_attr(test, ts(type = "number"))]
    pub page: i64,
    #[cfg_attr(test, ts(type = "number"))]
    pub page_size: i64,
    pub gallery_public: bool,
    pub linked: bool,
    pub podcast: Option<RadarPodcastSummaryDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "RadarNotification"))]
pub struct RadarNotificationDto {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub community_name: String,
    pub community_slug: String,
    pub publisher_handle: String,
    pub published_at: String,
    pub artwork_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "RadarEventInput"))]
pub struct RadarEventInput {
    pub kind: String,
    pub item_id: Option<String>,
    pub item_type: Option<String>,
    pub community_id: Option<String>,
    pub position: Option<i32>,
    pub pct: Option<i32>,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub ms_played: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "RadarListenReportInput"))]
pub struct RadarListenReportInput {
    pub post_id: String,
    pub surface: Option<String>,
    pub session_id: String,
    #[cfg_attr(test, ts(type = "number"))]
    pub duration_ms: i64,
    #[cfg_attr(test, ts(type = "number"))]
    pub position_ms: i64,
    #[cfg_attr(test, ts(type = "number"))]
    pub ms_played: i64,
    pub buckets: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalProgressEntry {
    pub position_ms: i64,
    pub duration_ms: i64,
    pub completed: bool,
    pub updated_at: i64,
}

#[derive(Deserialize)]
struct RosterResponseWire {
    generated_at: String,
    #[serde(default)]
    last_seen_at: Option<String>,
    #[serde(default)]
    items: Vec<RosterItemWire>,
}

#[derive(Deserialize)]
struct RosterItemWire {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    title: String,
    community: RosterCommunityWire,
    publisher: RosterPublisherWire,
    published_at: String,
    #[serde(default)]
    media: RosterMediaWire,
}

#[derive(Deserialize)]
struct RosterCommunityWire {
    id: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    icon_url: Option<String>,
}

#[derive(Deserialize)]
struct RosterPublisherWire {
    #[serde(default)]
    id: String,
    #[serde(default)]
    handle: String,
    #[serde(default)]
    avatar_url: Option<String>,
    #[serde(default)]
    creator_flairs: Vec<String>,
}

#[derive(Default, Deserialize)]
struct RosterMediaWire {
    #[serde(default)]
    platform: Option<String>,
    #[serde(default)]
    channel_or_video_id: Option<String>,
    #[serde(default)]
    external_url: Option<String>,
    #[serde(default)]
    started_at: Option<String>,
    #[serde(default)]
    expires_at: Option<String>,
    #[serde(default)]
    audio_url: Option<String>,
    #[serde(default)]
    artwork_url: Option<String>,
    #[serde(default)]
    video_url: Option<String>,
    #[serde(default)]
    thumbnail_url: Option<String>,
    #[serde(default)]
    post_url: Option<String>,
    #[serde(default)]
    duration_s: Option<i64>,
    #[serde(default)]
    resume_position_s: Option<i64>,
    #[serde(default)]
    completed: bool,
}

#[derive(Deserialize)]
struct EpisodesPageWire {
    #[serde(default)]
    items: Vec<EpisodeWire>,
    #[serde(default)]
    total: i64,
    #[serde(default)]
    page: i64,
    #[serde(default)]
    page_size: i64,
    #[serde(default)]
    gallery_public: bool,
    #[serde(default)]
    linked: bool,
    #[serde(default)]
    podcast: Option<PodcastSummaryWire>,
}

#[derive(Deserialize)]
struct PodcastSummaryWire {
    #[serde(default)]
    title: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    image_url: Option<String>,
    #[serde(default)]
    gallery_public: bool,
}

#[derive(Deserialize)]
struct EpisodeWire {
    id: String,
    #[serde(default)]
    guid: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    image_url: Option<String>,
    #[serde(default)]
    audio_url: String,
    #[serde(default)]
    audio_r2_url: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    duration_seconds: i64,
    #[serde(default)]
    post_id: Option<String>,
    #[serde(default)]
    resume_position_s: Option<i64>,
    #[serde(default)]
    completed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ListenReportWire {
    post_id: String,
    surface: String,
    session_id: String,
    duration_ms: i64,
    position_ms: i64,
    ms_played: i64,
    buckets: Vec<i32>,
}

#[derive(Default)]
struct PodcastRuntimeSlot {
    audio_lease: Option<WorkloadGuard>,
    actions_registered: bool,
}

pub struct RadarState {
    podcast: Mutex<PodcastRuntimeSlot>,
    poller_started: AtomicBool,
    wake: Arc<Notify>,
}

impl Default for RadarState {
    fn default() -> Self {
        Self {
            podcast: Mutex::new(PodcastRuntimeSlot::default()),
            poller_started: AtomicBool::new(false),
            wake: Arc::new(Notify::new()),
        }
    }
}

pub type PodcastTrayEmitter = Arc<dyn Fn(&AppHandle, &'static str) + Send + Sync>;

impl RadarState {
    #[allow(clippy::too_many_arguments)]
    pub fn apply_podcast_runtime(
        &self,
        bg: &BackgroundRuntime,
        loaded: bool,
        playing: bool,
        title: Option<&str>,
        progress_pct: Option<u8>,
        toggle_label: &str,
        forward_label: &str,
        stop_label: &str,
    ) {
        self.apply_podcast_runtime_with(
            bg,
            loaded,
            playing,
            title,
            progress_pct,
            toggle_label,
            forward_label,
            stop_label,
            Arc::new(|app, cmd| {
                let _ = app.emit(PODCAST_TRAY_EVENT, cmd);
            }),
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_podcast_runtime_with(
        &self,
        bg: &BackgroundRuntime,
        loaded: bool,
        playing: bool,
        title: Option<&str>,
        progress_pct: Option<u8>,
        toggle_label: &str,
        forward_label: &str,
        stop_label: &str,
        emit_cmd: PodcastTrayEmitter,
    ) {
        let mut slot = self.podcast.lock().unwrap_or_else(|p| p.into_inner());
        if !loaded {
            slot.audio_lease = None;
            if slot.actions_registered {
                bg.remove_tray_action(TRAY_ACTION_PODCAST_TOGGLE);
                bg.remove_tray_action(TRAY_ACTION_PODCAST_FORWARD);
                bg.remove_tray_action(TRAY_ACTION_PODCAST_STOP);
                slot.actions_registered = false;
            }
            return;
        }

        let display_title = title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Podcast");

        if playing {
            match slot.audio_lease.as_ref() {
                Some(guard) => {
                    guard.set_title(display_title.to_owned());
                    guard.set_progress(progress_pct);
                }
                None => {
                    let mut spec = WorkloadSpec::new(
                        "podcast_player",
                        display_title.to_owned(),
                        ResourceCaps::AUDIO_OUTPUT,
                    );
                    if let Some(pct) = progress_pct {
                        spec = spec.with_progress(pct);
                    }
                    slot.audio_lease = Some(bg.acquire(spec));
                }
            }
        } else {
            slot.audio_lease = None;
        }

        let emit_toggle = emit_cmd.clone();
        bg.register_tray_action(
            TRAY_ACTION_PODCAST_TOGGLE,
            toggle_label.to_owned(),
            20,
            true,
            Arc::new(move |app| {
                emit_toggle(app, "toggle");
            }),
        );
        let emit_forward = emit_cmd.clone();
        bg.register_tray_action(
            TRAY_ACTION_PODCAST_FORWARD,
            forward_label.to_owned(),
            21,
            true,
            Arc::new(move |app| {
                emit_forward(app, "forward");
            }),
        );
        bg.register_tray_action(
            TRAY_ACTION_PODCAST_STOP,
            stop_label.to_owned(),
            22,
            true,
            Arc::new(move |app| {
                emit_cmd(app, "stop");
            }),
        );
        slot.actions_registered = true;
    }
}

fn map_client_error(err: ClientError) -> String {
    match err {
        ClientError::AuthEnded => "no_account".to_owned(),
        ClientError::Transient(_) => "offline".to_owned(),
        ClientError::Rejected(code) => {
            if code == "insufficient_scope" {
                "needs_consent".to_owned()
            } else {
                "failed".to_owned()
            }
        }
    }
}

fn map_non_success(status: u16, body: &serde_json::Value) -> String {
    match partner_error_code(body) {
        Some("insufficient_scope") => "needs_consent".to_owned(),
        Some("roster_unavailable" | "temporarily_unavailable" | "media_stats_unavailable") => {
            "offline".to_owned()
        }
        _ if status == 403 => "needs_consent".to_owned(),
        _ if status == 503 => "offline".to_owned(),
        _ => "failed".to_owned(),
    }
}

fn parse_rfc3339_secs(raw: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(raw.trim())
        .ok()
        .map(|dt| dt.timestamp())
}

pub fn is_item_unseen(published_at: &str, last_seen_at: Option<&str>) -> bool {
    let Some(seen_raw) = last_seen_at.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let (Some(pub_ts), Some(seen_ts)) = (
        parse_rfc3339_secs(published_at),
        parse_rfc3339_secs(seen_raw),
    ) else {
        return false;
    };
    pub_ts > seen_ts
}

fn feed_cache_key(alva_id: &str) -> String {
    format!("radar.feed.{alva_id}")
}

fn progress_key(alva_id: &str) -> String {
    format!("radar.progress.{alva_id}")
}

fn notified_key(alva_id: &str) -> String {
    format!("radar.notified.{alva_id}")
}

fn listen_queue_key(alva_id: &str) -> String {
    format!("radar.listen_queue.{alva_id}")
}

async fn load_local_progress(
    repo: &AlvanistaRepo,
    alva_id: &str,
) -> BTreeMap<String, LocalProgressEntry> {
    repo.state_get(&progress_key(alva_id))
        .await
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<BTreeMap<String, LocalProgressEntry>>(&raw).ok())
        .unwrap_or_default()
}

async fn save_local_progress_entry(
    repo: &AlvanistaRepo,
    alva_id: &str,
    post_id: &str,
    entry: LocalProgressEntry,
) {
    let mut map = load_local_progress(repo, alva_id).await;
    map.insert(post_id.to_owned(), entry);
    if map.len() > MAX_LOCAL_PROGRESS_ITEMS {
        let mut by_age: Vec<(String, i64)> =
            map.iter().map(|(k, v)| (k.clone(), v.updated_at)).collect();
        by_age.sort_by_key(|(_, ts)| *ts);
        let drop_count = map.len() - MAX_LOCAL_PROGRESS_ITEMS;
        for (k, _) in by_age.into_iter().take(drop_count) {
            map.remove(&k);
        }
    }
    if let Ok(json) = serde_json::to_string(&map) {
        let _ = repo.state_set(&progress_key(alva_id), &json).await;
    }
}

/// Combina o progresso local imediato com o ponto salvo na conta do Alvanista.
pub fn merge_resume_state(
    server_resume_s: Option<i64>,
    server_completed: bool,
    local: Option<&LocalProgressEntry>,
) -> (Option<i64>, bool) {
    let completed = server_completed || local.is_some_and(|l| l.completed);
    let pos_s = match local {
        Some(loc) => {
            if loc.completed && loc.position_ms <= 0 {
                None
            } else if loc.position_ms > 0 {
                Some(loc.position_ms / 1000)
            } else {
                None
            }
        }
        None => server_resume_s.filter(|&s| s > 0),
    };
    (pos_s, completed)
}

fn map_wire_feed(
    wire: RosterResponseWire,
    local_progress: &BTreeMap<String, LocalProgressEntry>,
) -> RadarFeedDto {
    let last_seen = wire.last_seen_at.clone();
    let items = wire
        .items
        .into_iter()
        .map(|it| {
            let unseen = is_item_unseen(&it.published_at, last_seen.as_deref());
            let (resume_position_s, completed) = merge_resume_state(
                it.media.resume_position_s,
                it.media.completed,
                local_progress.get(&it.id),
            );
            RadarItemDto {
                id: it.id,
                kind: it.kind,
                title: it.title,
                community: RadarCommunityDto {
                    id: it.community.id,
                    slug: it.community.slug,
                    name: it.community.name,
                    url: it.community.url.filter(|s| !s.trim().is_empty()),
                    icon_url: it.community.icon_url.filter(|s| !s.trim().is_empty()),
                },
                publisher: RadarPublisherDto {
                    id: it.publisher.id,
                    handle: it.publisher.handle,
                    avatar_url: it.publisher.avatar_url.filter(|s| !s.trim().is_empty()),
                    creator_flairs: it.publisher.creator_flairs,
                },
                published_at: it.published_at,
                unseen,
                media: RadarMediaDto {
                    platform: it.media.platform.filter(|s| !s.trim().is_empty()),
                    channel_or_video_id: it
                        .media
                        .channel_or_video_id
                        .filter(|s| !s.trim().is_empty()),
                    external_url: it.media.external_url.filter(|s| !s.trim().is_empty()),
                    started_at: it.media.started_at.filter(|s| !s.trim().is_empty()),
                    expires_at: it.media.expires_at.filter(|s| !s.trim().is_empty()),
                    audio_url: it.media.audio_url.filter(|s| !s.trim().is_empty()),
                    artwork_url: it.media.artwork_url.filter(|s| !s.trim().is_empty()),
                    video_url: it.media.video_url.filter(|s| !s.trim().is_empty()),
                    thumbnail_url: it.media.thumbnail_url.filter(|s| !s.trim().is_empty()),
                    post_url: it.media.post_url.filter(|s| !s.trim().is_empty()),
                    duration_s: it.media.duration_s.filter(|&d| d > 0),
                    resume_position_s,
                    completed,
                },
            }
        })
        .collect();

    RadarFeedDto {
        generated_at: wire.generated_at,
        last_seen_at: last_seen,
        offline: false,
        items,
    }
}

/// Calcula quais itens devem gerar notificacao de criador e atualiza a lista
/// de IDs ja anunciados. Na primeira sincronizacao de base (`had_baseline == false`),
/// registra silenciosamente videos e episodios antigos e notifica apenas lives
/// ativas no momento.
pub fn compute_new_notifications(
    items: &[RadarItemDto],
    known_ids: Option<&[String]>,
) -> (Vec<RadarNotificationDto>, Vec<String>) {
    let had_baseline = known_ids.is_some();
    let mut seen: HashSet<String> = known_ids.unwrap_or(&[]).iter().cloned().collect();
    let mut ordered_ids: Vec<String> = known_ids.unwrap_or(&[]).to_vec();
    let mut out = Vec::new();

    for item in items {
        if item.id.trim().is_empty() {
            continue;
        }
        let is_new = seen.insert(item.id.clone());
        if is_new {
            ordered_ids.push(item.id.clone());
            if had_baseline || item.kind == "live_stream" {
                out.push(RadarNotificationDto {
                    id: item.id.clone(),
                    kind: item.kind.clone(),
                    title: item.title.clone(),
                    community_name: item.community.name.clone(),
                    community_slug: item.community.slug.clone(),
                    publisher_handle: item.publisher.handle.clone(),
                    published_at: item.published_at.clone(),
                    // Uma live não tem arte própria: o aviso sai com o logo da
                    // comunidade. O avatar de quem publicou nunca entra aqui.
                    artwork_url: item
                        .media
                        .artwork_url
                        .clone()
                        .or_else(|| item.media.thumbnail_url.clone())
                        .or_else(|| item.community.icon_url.clone()),
                });
            }
        }
    }

    if ordered_ids.len() > MAX_NOTIFIED_IDS {
        let trim_from = ordered_ids.len() - MAX_NOTIFIED_IDS;
        ordered_ids.drain(0..trim_from);
    }
    (out, ordered_ids)
}

pub fn is_allowed_creator_url(raw: &str, site_base: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    if is_site_url_against(trimmed, site_base) {
        return true;
    }
    let Ok(parsed) = url::Url::parse(trimmed) else {
        return false;
    };
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    matches!(
        parsed.host_str(),
        Some(
            "www.youtube.com"
                | "youtube.com"
                | "m.youtube.com"
                | "youtu.be"
                | "www.twitch.tv"
                | "twitch.tv"
                | "clips.twitch.tv"
        )
    )
}

async fn resolve_account_key(alva: &Alvanista) -> String {
    alva.account_id()
        .await
        .unwrap_or_else(|| "default".to_owned())
}

pub async fn flush_queued_listen_reports(alva: &Alvanista, repo: &AlvanistaRepo, acct: &str) {
    let key = listen_queue_key(acct);
    let Some(raw) = repo.state_get(&key).await.ok().flatten() else {
        return;
    };
    let Ok(queue) = serde_json::from_str::<Vec<ListenReportWire>>(&raw) else {
        let _ = repo.state_delete(&key).await;
        return;
    };
    if queue.is_empty() {
        let _ = repo.state_delete(&key).await;
        return;
    }

    let mut remaining = Vec::new();
    for (idx, rep) in queue.iter().enumerate() {
        let Ok(body) = serde_json::to_value(rep) else {
            continue;
        };
        match alva
            .partner_json(
                reqwest::Method::POST,
                "/api/partner/v1/roster/listen",
                Some(&body),
            )
            .await
        {
            Ok((status, _)) if (200..300).contains(&status) || (400..500).contains(&status) => {}
            _ => {
                remaining.extend_from_slice(&queue[idx..]);
                break;
            }
        }
    }

    if remaining.is_empty() {
        let _ = repo.state_delete(&key).await;
    } else if let Ok(json) = serde_json::to_string(&remaining) {
        let _ = repo.state_set(&key, &json).await;
    }
}

async fn enqueue_listen_report(repo: &AlvanistaRepo, acct: &str, report: ListenReportWire) {
    let key = listen_queue_key(acct);
    let mut queue = repo
        .state_get(&key)
        .await
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<ListenReportWire>>(&raw).ok())
        .unwrap_or_default();
    queue.push(report);
    if queue.len() > MAX_QUEUED_REPORTS {
        let drop_n = queue.len() - MAX_QUEUED_REPORTS;
        queue.drain(0..drop_n);
    }
    if let Ok(json) = serde_json::to_string(&queue) {
        let _ = repo.state_set(&key, &json).await;
    }
}

pub async fn fetch_radar_feed_with_notifications(
    alva: &Alvanista,
    repo: &AlvanistaRepo,
) -> Result<(RadarFeedDto, Vec<RadarNotificationDto>), String> {
    let acct = resolve_account_key(alva).await;
    let local_progress = load_local_progress(repo, &acct).await;

    let net_res = alva
        .partner_json(reqwest::Method::GET, "/api/partner/v1/roster", None)
        .await;

    match net_res {
        Ok((status, val)) if (200..300).contains(&status) => {
            let wire: RosterResponseWire =
                serde_json::from_value(val).map_err(|_| "failed".to_owned())?;
            let feed = map_wire_feed(wire, &local_progress);

            if let Ok(json) = serde_json::to_string(&feed) {
                let _ = repo.state_set(&feed_cache_key(&acct), &json).await;
            }

            let known_ids: Option<Vec<String>> = repo
                .state_get(&notified_key(&acct))
                .await
                .ok()
                .flatten()
                .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok());

            let (notifications, next_ids) =
                compute_new_notifications(&feed.items, known_ids.as_deref());
            if let Ok(json) = serde_json::to_string(&next_ids) {
                let _ = repo.state_set(&notified_key(&acct), &json).await;
            }

            flush_queued_listen_reports(alva, repo, &acct).await;
            Ok((feed, notifications))
        }
        Ok((status, val)) => {
            let code = map_non_success(status, &val);
            if code == "offline" {
                if let Some(mut cached) = load_cached_feed(repo, &acct, &local_progress).await {
                    cached.offline = true;
                    return Ok((cached, Vec::new()));
                }
            }
            Err(code)
        }
        Err(err) => {
            let code = map_client_error(err);
            if code == "offline" {
                if let Some(mut cached) = load_cached_feed(repo, &acct, &local_progress).await {
                    cached.offline = true;
                    return Ok((cached, Vec::new()));
                }
            }
            Err(code)
        }
    }
}

async fn load_cached_feed(
    repo: &AlvanistaRepo,
    acct: &str,
    local_progress: &BTreeMap<String, LocalProgressEntry>,
) -> Option<RadarFeedDto> {
    let raw = repo.state_get(&feed_cache_key(acct)).await.ok().flatten()?;
    let mut feed: RadarFeedDto = serde_json::from_str(&raw).ok()?;
    for item in &mut feed.items {
        let (pos, done) = merge_resume_state(
            item.media.resume_position_s,
            item.media.completed,
            local_progress.get(&item.id),
        );
        item.media.resume_position_s = pos;
        item.media.completed = done;
    }
    Some(feed)
}

pub async fn fetch_community_episodes(
    alva: &Alvanista,
    repo: &AlvanistaRepo,
    community_id: &str,
    page: u32,
) -> Result<RadarEpisodesPageDto, String> {
    let clean_comm = community_id.trim();
    if clean_comm.is_empty()
        || clean_comm.len() > 128
        || !clean_comm
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err("invalid_request".to_owned());
    }
    let page_num = page.max(1);
    let path = format!(
        "/api/partner/v1/roster/communities/{clean_comm}/episodes?page={page_num}&page_size=20"
    );
    let (status, val) = alva
        .partner_json(reqwest::Method::GET, &path, None)
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }

    let wire: EpisodesPageWire = serde_json::from_value(val).map_err(|_| "failed".to_owned())?;
    let acct = resolve_account_key(alva).await;
    let local_progress = load_local_progress(repo, &acct).await;

    let items = wire
        .items
        .into_iter()
        .map(|ep| {
            let local_entry = ep
                .post_id
                .as_ref()
                .and_then(|pid| local_progress.get(pid))
                .or_else(|| local_progress.get(&ep.id));
            let (resume_position_s, completed) =
                merge_resume_state(ep.resume_position_s, ep.completed, local_entry);
            RadarEpisodeDto {
                id: ep.id,
                guid: ep.guid,
                title: ep.title,
                image_url: ep.image_url.filter(|s| !s.trim().is_empty()),
                audio_url: ep.audio_url,
                audio_r2_url: ep.audio_r2_url.filter(|s| !s.trim().is_empty()),
                published_at: ep.published_at.filter(|s| !s.trim().is_empty()),
                duration_seconds: ep.duration_seconds,
                post_id: ep.post_id.filter(|s| !s.trim().is_empty()),
                resume_position_s,
                completed,
            }
        })
        .collect();

    Ok(RadarEpisodesPageDto {
        items,
        total: wire.total,
        page: wire.page,
        page_size: wire.page_size,
        gallery_public: wire.gallery_public,
        linked: wire.linked,
        podcast: wire.podcast.map(|p| RadarPodcastSummaryDto {
            title: p.title,
            author: p.author,
            image_url: p.image_url.filter(|s| !s.trim().is_empty()),
            gallery_public: p.gallery_public,
        }),
    })
}

pub async fn report_listen_with_retry(
    alva: &Alvanista,
    repo: &AlvanistaRepo,
    input: RadarListenReportInput,
) -> Result<(), String> {
    if uuid::Uuid::parse_str(input.post_id.trim()).is_err()
        || input.session_id.trim().is_empty()
        || input.duration_ms <= 0
    {
        return Err("invalid_request".to_owned());
    }
    let acct = resolve_account_key(alva).await;
    let completed = input.duration_ms > 0 && (input.position_ms * 100 / input.duration_ms) >= 95;
    save_local_progress_entry(
        repo,
        &acct,
        input.post_id.trim(),
        LocalProgressEntry {
            position_ms: input.position_ms.max(0),
            duration_ms: input.duration_ms.max(0),
            completed,
            updated_at: store::now_secs(),
        },
    )
    .await;

    let wire = ListenReportWire {
        post_id: input.post_id.trim().to_owned(),
        surface: input
            .surface
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("roster")
            .to_owned(),
        session_id: input.session_id.trim().to_owned(),
        duration_ms: input.duration_ms,
        position_ms: input.position_ms.max(0),
        ms_played: input.ms_played.max(0),
        buckets: input.buckets,
    };
    let body = serde_json::to_value(&wire).map_err(|_| "failed".to_owned())?;
    match alva
        .partner_json(
            reqwest::Method::POST,
            "/api/partner/v1/roster/listen",
            Some(&body),
        )
        .await
    {
        Ok((status, _)) if (200..300).contains(&status) => {
            flush_queued_listen_reports(alva, repo, &acct).await;
            Ok(())
        }
        Ok((status, val)) if status == 503 => {
            enqueue_listen_report(repo, &acct, wire).await;
            Err(map_non_success(status, &val))
        }
        Ok((status, val)) => Err(map_non_success(status, &val)),
        Err(ClientError::Transient(_)) => {
            enqueue_listen_report(repo, &acct, wire).await;
            Ok(())
        }
        Err(e) => Err(map_client_error(e)),
    }
}

fn alva_and_repo(app: &AppHandle) -> Result<(tauri::State<'_, Alvanista>, AlvanistaRepo), String> {
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| "failed".to_owned())?;
    let pool = app
        .try_state::<crate::commands::AppState>()
        .and_then(|st| st.db.clone())
        .ok_or_else(|| "failed".to_owned())?;
    Ok((alva, AlvanistaRepo::new(pool)))
}

pub fn notify_connected(app: &AppHandle) {
    if let Some(st) = app.try_state::<RadarState>() {
        st.wake.notify_waiters();
    }
}

pub fn spawn_on_start(app: AppHandle) {
    let Some(radar_state) = app.try_state::<RadarState>() else {
        return;
    };
    if radar_state.poller_started.swap(true, Ordering::SeqCst) {
        return;
    }
    let wake = radar_state.wake.clone();
    tauri::async_runtime::spawn(async move {
        let mut bg_step: u32 = 0;
        while let Some(coordinator) = app.try_state::<ActivityCoordinator>() {
            if coordinator.is_shutting_down() {
                break;
            }

            let has_roster_scope = match app.try_state::<Alvanista>() {
                Some(alva) => {
                    let st = alva.cached_status().await;
                    st.connected && !st.ended && st.scopes.iter().any(|s| s == config::SCOPE_ROSTER)
                }
                None => false,
            };

            if !has_roster_scope {
                tokio::select! {
                    () = wake.notified() => {}
                    () = tokio::time::sleep(Duration::from_secs(60)) => {}
                }
                continue;
            }

            if !home::is_game_running(&app) {
                if let Ok((alva, repo)) = alva_and_repo(&app) {
                    let run = async { fetch_radar_feed_with_notifications(&alva, &repo).await };
                    let outcome = match app.try_state::<BackgroundRuntime>() {
                        Some(bg) => {
                            bg.with_workload(
                                WorkloadSpec::new(
                                    "creator_radar",
                                    "Radar de Criadores",
                                    ResourceCaps::NETWORK_IO,
                                ),
                                run,
                            )
                            .await
                        }
                        None => run.await,
                    };

                    if let Ok((feed, notifications)) = outcome {
                        let _ = app.emit(RADAR_FEED_EVENT, &feed);
                        for notif in notifications {
                            let _ = app.emit(RADAR_NOTIFICATION_EVENT, &notif);
                        }
                    }
                }
            }

            let last_run = Instant::now();
            tokio::select! {
                () = wake.notified() => {
                    bg_step = 0;
                }
                () = coordinator.wait_next_cycle(RADAR_FG_EVERY, &RADAR_BG_STEPS, &mut bg_step, last_run) => {}
            }
        }
    });
}

#[tauri::command]
pub async fn alvanista_radar_feed(app: AppHandle) -> Result<RadarFeedDto, String> {
    let (alva, repo) = alva_and_repo(&app)?;
    let (feed, notifications) = fetch_radar_feed_with_notifications(&alva, &repo).await?;
    for notif in notifications {
        let _ = app.emit(RADAR_NOTIFICATION_EVENT, &notif);
    }
    Ok(feed)
}

#[tauri::command]
pub async fn alvanista_radar_community_episodes(
    app: AppHandle,
    community_id: String,
    page: u32,
) -> Result<RadarEpisodesPageDto, String> {
    let (alva, repo) = alva_and_repo(&app)?;
    fetch_community_episodes(&alva, &repo, &community_id, page).await
}

#[tauri::command]
pub async fn alvanista_radar_resolve_media(
    app: AppHandle,
    kind: String,
    community_id: String,
    item_id: String,
) -> Result<String, String> {
    if !matches!(kind.as_str(), "podcast_episode" | "youtube_video")
        || community_id.trim().is_empty()
        || item_id.trim().is_empty()
    {
        return Err("invalid_request".to_owned());
    }
    let (alva, _) = alva_and_repo(&app)?;
    let body = serde_json::json!({
        "kind": kind,
        "community_id": community_id.trim(),
        "item_id": item_id.trim(),
    });
    let (status, val) = alva
        .partner_json(
            reqwest::Method::POST,
            "/api/partner/v1/roster/resolve",
            Some(&body),
        )
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    val.get("post_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "failed".to_owned())
}

#[tauri::command]
pub async fn alvanista_radar_mark_seen(
    app: AppHandle,
    seen_at: Option<String>,
) -> Result<(), String> {
    let (alva, _) = alva_and_repo(&app)?;
    let ts = seen_at
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| chrono::Utc::now().to_rfc3339());
    let body = serde_json::json!({ "seen_at": ts });
    let (status, val) = alva
        .partner_json(
            reqwest::Method::POST,
            "/api/partner/v1/roster/seen",
            Some(&body),
        )
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    Ok(())
}

#[tauri::command]
pub async fn alvanista_radar_save_progress(
    app: AppHandle,
    post_id: String,
    position_ms: i64,
    duration_ms: i64,
    completed: bool,
) -> Result<(), String> {
    let clean_id = post_id.trim();
    if clean_id.is_empty() {
        return Err("invalid_request".to_owned());
    }
    let (alva, repo) = alva_and_repo(&app)?;
    let acct = resolve_account_key(&alva).await;
    save_local_progress_entry(
        &repo,
        &acct,
        clean_id,
        LocalProgressEntry {
            position_ms: position_ms.max(0),
            duration_ms: duration_ms.max(0),
            completed,
            updated_at: store::now_secs(),
        },
    )
    .await;

    if uuid::Uuid::parse_str(clean_id).is_err() {
        return Ok(());
    }
    let body = serde_json::json!({
        "post_id": clean_id,
        "position_ms": position_ms.max(0),
        "duration_ms": duration_ms.max(0),
        "completed": completed,
    });
    match alva
        .partner_json(
            reqwest::Method::PUT,
            "/api/partner/v1/roster/progress",
            Some(&body),
        )
        .await
    {
        Ok((status, _)) if (200..300).contains(&status) || status == 404 || status == 503 => Ok(()),
        Ok((status, val)) => Err(map_non_success(status, &val)),
        Err(ClientError::Transient(_)) => Ok(()),
        Err(e) => Err(map_client_error(e)),
    }
}

#[tauri::command]
pub async fn alvanista_radar_track_events(
    app: AppHandle,
    events: Vec<RadarEventInput>,
) -> Result<(), String> {
    if events.is_empty() {
        return Ok(());
    }
    let (alva, _) = alva_and_repo(&app)?;
    let wire_events: Vec<serde_json::Value> = events
        .into_iter()
        .take(50)
        .map(|ev| {
            serde_json::json!({
                "type": ev.kind,
                "item_id": ev.item_id.unwrap_or_default(),
                "item_type": ev.item_type.unwrap_or_default(),
                "community_id": ev.community_id.unwrap_or_default(),
                "position": ev.position.unwrap_or(0),
                "pct": ev.pct.unwrap_or(0),
                "ms_played": ev.ms_played.unwrap_or(0),
            })
        })
        .collect();
    let body = serde_json::json!({ "events": wire_events });
    match alva
        .partner_json(
            reqwest::Method::POST,
            "/api/partner/v1/roster/events",
            Some(&body),
        )
        .await
    {
        Ok(_) | Err(ClientError::Transient(_)) => Ok(()),
        Err(e) => Err(map_client_error(e)),
    }
}

#[tauri::command]
pub async fn alvanista_radar_report_listen(
    app: AppHandle,
    report: RadarListenReportInput,
) -> Result<(), String> {
    let (alva, repo) = alva_and_repo(&app)?;
    report_listen_with_retry(&alva, &repo, report).await
}

#[tauri::command]
pub async fn alvanista_radar_open_external(app: AppHandle, url: String) -> Result<(), String> {
    let site_base = config::base_urls().0;
    let mut allowed = is_allowed_creator_url(&url, &site_base);
    if !allowed {
        if let Ok((alva, repo)) = alva_and_repo(&app) {
            let acct = resolve_account_key(&alva).await;
            let local_progress = BTreeMap::new();
            if let Some(cached) = load_cached_feed(&repo, &acct, &local_progress).await {
                allowed = cached.items.iter().any(|it| {
                    it.media
                        .external_url
                        .as_deref()
                        .is_some_and(|ext| ext == url.trim() && ext.starts_with("https://"))
                });
            }
        }
    }
    if !allowed {
        return Err("invalid_url".to_owned());
    }
    open::that_detached(url.trim()).map_err(|_| "failed".to_owned())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn podcast_set_playback_state(
    state: tauri::State<'_, RadarState>,
    bg: tauri::State<'_, BackgroundRuntime>,
    loaded: bool,
    playing: bool,
    title: Option<String>,
    progress_pct: Option<u8>,
    toggle_label: String,
    forward_label: String,
    stop_label: String,
) {
    state.apply_podcast_runtime(
        &bg,
        loaded,
        playing,
        title.as_deref(),
        progress_pct,
        &toggle_label,
        &forward_label,
        &stop_label,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alvanista::client::Client;
    use crate::alvanista::store::test_support::{store_and_db, tokens, MemSecrets, SERIAL};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn podcast_runtime_acquires_audio_lease_and_registers_tray_actions_without_gpu() {
        let bg = BackgroundRuntime::new();
        bg.set_in_tray(true);
        let radar = RadarState::default();

        let noop_emit: PodcastTrayEmitter = Arc::new(|_, _| {});

        // 1. Tocando em segundo plano: lease AUDIO_OUTPUT ativo + 3 acoes na bandeja, GPU parada.
        radar.apply_podcast_runtime_with(
            &bg,
            true,
            true,
            Some("Retro Cast #42 · SNES Club"),
            Some(38),
            "Pausar podcast",
            "Avancar 15 s",
            "Fechar player",
            noop_emit.clone(),
        );
        let snap = bg.status();
        assert_eq!(snap.active_capabilities, vec!["audio_output".to_owned()]);
        assert_eq!(snap.workloads.len(), 1);
        assert_eq!(snap.workloads[0].title, "Retro Cast #42 · SNES Club");
        assert_eq!(snap.workloads[0].progress, Some(38));
        assert!(!bg.video_pump_gate().is_open());
        assert_eq!(bg.list_tray_actions().len(), 3);

        // 2. Pausado: solta o lease de audio imediatamente, mas mantem os controles da bandeja.
        radar.apply_podcast_runtime_with(
            &bg,
            true,
            false,
            Some("Retro Cast #42 · SNES Club"),
            Some(38),
            "Retomar podcast",
            "Avancar 15 s",
            "Fechar player",
            noop_emit.clone(),
        );
        assert!(bg.status().workloads.is_empty());
        assert!(bg.status().active_capabilities.is_empty());
        assert_eq!(bg.list_tray_actions()[0].label, "Retomar podcast");

        // 3. Fechado: limpa tambem os itens de menu da bandeja.
        radar.apply_podcast_runtime_with(&bg, false, false, None, None, "", "", "", noop_emit);
        assert!(bg.list_tray_actions().is_empty());
    }

    #[test]
    fn merge_resume_and_notification_baseline_follow_continuity_rules() {
        // Sem entrada local: usa o ponto vindo do servidor.
        assert_eq!(
            merge_resume_state(Some(420), false, None),
            (Some(420), false)
        );

        // Entrada local recente sobrescreve ponto antigo.
        let loc = LocalProgressEntry {
            position_ms: 915_000,
            duration_ms: 1_800_000,
            completed: false,
            updated_at: 100,
        };
        assert_eq!(
            merge_resume_state(Some(420), false, Some(&loc)),
            (Some(915), false)
        );

        // Episodio concluido no fim zera posicao de retomada mantendo flag concluido.
        let ended = LocalProgressEntry {
            position_ms: 0,
            duration_ms: 1_800_000,
            completed: true,
            updated_at: 200,
        };
        assert_eq!(
            merge_resume_state(Some(420), false, Some(&ended)),
            (None, true)
        );

        let sample = vec![
            RadarItemDto {
                id: "live-1".into(),
                kind: "live_stream".into(),
                title: "Live Speedrun".into(),
                community: RadarCommunityDto {
                    id: "c1".into(),
                    slug: "speed".into(),
                    name: "Speed".into(),
                    url: None,
                    icon_url: Some("https://cdn.alvanista.com/communities/speed.png".into()),
                },
                publisher: RadarPublisherDto {
                    id: "alva_1".into(),
                    handle: "runner".into(),
                    avatar_url: Some("https://cdn.alvanista.com/avatars/runner.png".into()),
                    creator_flairs: vec![],
                },
                published_at: "2026-11-29T12:00:00Z".into(),
                unseen: true,
                media: RadarMediaDto::default(),
            },
            RadarItemDto {
                id: "pod-1".into(),
                kind: "podcast_episode".into(),
                title: "Ep 1".into(),
                community: RadarCommunityDto {
                    id: "c1".into(),
                    slug: "speed".into(),
                    name: "Speed".into(),
                    url: None,
                    icon_url: None,
                },
                publisher: RadarPublisherDto {
                    id: "alva_1".into(),
                    handle: "runner".into(),
                    avatar_url: None,
                    creator_flairs: vec![],
                },
                published_at: "2026-11-28T12:00:00Z".into(),
                unseen: true,
                media: RadarMediaDto::default(),
            },
        ];

        // Primeira carga (sem baseline): notifica apenas a live ativa, gravando os dois IDs.
        let (first_notifs, baseline_ids) = compute_new_notifications(&sample, None);
        assert_eq!(first_notifs.len(), 1);
        assert_eq!(first_notifs[0].id, "live-1");
        // A live sem arte sai com o logo da comunidade, nunca com o avatar do admin.
        assert_eq!(
            first_notifs[0].artwork_url.as_deref(),
            Some("https://cdn.alvanista.com/communities/speed.png")
        );
        assert_eq!(baseline_ids, vec!["live-1".to_owned(), "pod-1".to_owned()]);

        // Carga seguinte com novo episodio: notifica o novo episodio!
        let mut next = sample.clone();
        next.push(RadarItemDto {
            id: "vid-2".into(),
            kind: "video".into(),
            title: "Review Novo".into(),
            community: sample[0].community.clone(),
            publisher: sample[0].publisher.clone(),
            published_at: "2026-11-29T13:00:00Z".into(),
            unseen: true,
            media: RadarMediaDto::default(),
        });
        let (delta_notifs, _) = compute_new_notifications(&next, Some(&baseline_ids));
        assert_eq!(delta_notifs.len(), 1);
        assert_eq!(delta_notifs[0].id, "vid-2");
    }

    #[test]
    fn external_creator_url_allowlist_blocks_untrusted_origins() {
        let site = "https://www.alvanista.com";
        assert!(is_allowed_creator_url(
            "https://www.alvanista.com/posts/123",
            site
        ));
        assert!(is_allowed_creator_url(
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            site
        ));
        assert!(is_allowed_creator_url("https://www.twitch.tv/reemu", site));
        assert!(!is_allowed_creator_url(
            "http://www.youtube.com/watch?v=1",
            site
        ));
        assert!(!is_allowed_creator_url("https://evil.example/watch", site));
        assert!(!is_allowed_creator_url("javascript:alert(1)", site));
    }

    #[tokio::test]
    async fn offline_listen_reports_queue_locally_and_flush_on_next_pass() {
        let _serial = SERIAL.lock().await;
        let fail_listen = Arc::new(AtomicBool::new(true));
        let received = Arc::new(AtomicUsize::new(0));

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());

        let fail_bg = fail_listen.clone();
        let recv_bg = received.clone();
        std::thread::spawn(move || {
            let until = std::time::Instant::now() + Duration::from_secs(15);
            while std::time::Instant::now() < until {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let _ = stream.set_nonblocking(false);
                let mut buf = vec![0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let raw = String::from_utf8_lossy(&buf[..n]);
                let line = raw.lines().next().unwrap_or_default();
                let (code, body) = if line.starts_with("POST /api/partner/v1/roster/listen ") {
                    if fail_bg.load(Ordering::SeqCst) {
                        (500, r#"{"error":"down"}"#.to_string())
                    } else {
                        recv_bg.fetch_add(1, Ordering::SeqCst);
                        (202, String::new())
                    }
                } else {
                    (
                        200,
                        r#"{"generated_at":"2026-11-29T12:00:00Z","items":[]}"#.to_string(),
                    )
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {code} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });

        let (store, _, pool) = store_and_db(MemSecrets::default()).await;
        let repo = AlvanistaRepo::new(pool);
        let alva = Alvanista::new(Client::with_api(api, store));
        alva.store()
            .start_session(&tokens("rad1"), &["profile:read", "roster"])
            .await
            .unwrap();

        // 1. Servidor indisponivel (500 -> Transient): entra na fila SQLite sem falhar para a UI.
        report_listen_with_retry(
            &alva,
            &repo,
            RadarListenReportInput {
                post_id: "11111111-2222-3333-4444-555555555555".into(),
                surface: Some("roster".into()),
                session_id: "sess-1".into(),
                duration_ms: 600_000,
                position_ms: 45_000,
                ms_played: 30_000,
                buckets: vec![5, 6, 7],
            },
        )
        .await
        .unwrap();
        assert_eq!(received.load(Ordering::SeqCst), 0);

        // 2. Servidor volta ao ar: buscar o feed drena automaticamente o relatorio pendente!
        fail_listen.store(false, Ordering::SeqCst);
        let _ = fetch_radar_feed_with_notifications(&alva, &repo)
            .await
            .unwrap();
        assert_eq!(received.load(Ordering::SeqCst), 1);
    }
}
