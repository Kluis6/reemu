//! Peça 2 da parceria com o Alvanista (`friends:read` e `achievements:read`):
//!
//! - `GET /api/partner/v1/friends` lista os Gamers conectados da conta;
//! - `GET /api/partner/v1/achievements` traz o resumo multiplataforma e as
//!   últimas conquistas e badges desbloqueadas.

use crate::alvanista::client::{partner_error_code, ClientError};
use crate::alvanista::Alvanista;
use crate::app_error::AppError;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tauri::{AppHandle, Manager};

pub const RANKINGS_PREFS_EVENT: &str = "alvanista-rankings-prefs";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerFriendPlayingDto {
    pub game_id: Option<String>,
    pub title: Option<String>,
    pub platform: Option<String>,
    pub custom_message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerFriendDto {
    pub id: String,
    pub username: String,
    pub avatar_url: Option<String>,
    pub profile_url: String,
    pub online: bool,
    pub playing_now: Option<PartnerFriendPlayingDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerPlatformStatDto {
    pub platform: String,
    pub total: i64,
    pub unlocked: i64,
    pub completion_percentage: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerAchievementStatsDto {
    pub total: i64,
    pub unlocked: i64,
    pub total_points: i64,
    pub completion_percentage: f64,
    pub by_platform: Vec<PartnerPlatformStatDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerPlatformSummaryDto {
    pub platform: String,
    pub status: String,
    pub last_synced: Option<String>,
    pub total_games: i64,
    pub total_achievements: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerAchievementItemDto {
    pub source: String,
    pub name: String,
    pub description: Option<String>,
    pub icon_url: Option<String>,
    pub game_or_app: Option<String>,
    pub game_id: Option<String>,
    pub unlocked_at: Option<String>,
    pub points: i64,
    pub names: HashMap<String, String>,
    pub descriptions: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerAchievementsDto {
    pub stats: PartnerAchievementStatsDto,
    pub platforms: Vec<PartnerPlatformSummaryDto>,
    pub recent: Vec<PartnerAchievementItemDto>,
}

#[derive(Deserialize)]
struct FriendsWire {
    #[serde(default)]
    friends: Vec<FriendWire>,
}

#[derive(Deserialize)]
struct FriendWire {
    id: String,
    username: String,
    #[serde(default)]
    avatar_url: Option<String>,
    profile_url: String,
    #[serde(default)]
    online: bool,
    #[serde(default)]
    playing_now: Option<FriendPlayingWire>,
}

#[derive(Deserialize)]
struct FriendPlayingWire {
    #[serde(default)]
    game_id: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    platform: Option<String>,
    #[serde(default)]
    custom_message: Option<String>,
}

#[derive(Deserialize)]
struct AchievementsWire {
    #[serde(default)]
    stats: StatsWire,
    #[serde(default)]
    platforms: Vec<PlatformSummaryWire>,
    #[serde(default)]
    recent: Vec<AchievementItemWire>,
}

#[derive(Default, Deserialize)]
struct StatsWire {
    #[serde(default)]
    total: i64,
    #[serde(default)]
    unlocked: i64,
    #[serde(default)]
    total_points: i64,
    #[serde(default)]
    completion_percentage: f64,
    #[serde(default)]
    by_platform: Vec<PlatformStatWire>,
}

#[derive(Deserialize)]
struct PlatformStatWire {
    platform: String,
    #[serde(default)]
    total: i64,
    #[serde(default)]
    unlocked: i64,
    #[serde(default)]
    completion_percentage: f64,
}

#[derive(Deserialize)]
struct PlatformSummaryWire {
    platform: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    last_synced: Option<String>,
    #[serde(default)]
    total_games: i64,
    #[serde(default)]
    total_achievements: i64,
}

#[derive(Deserialize)]
struct AchievementItemWire {
    source: String,
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default)]
    game_or_app: Option<String>,
    #[serde(default)]
    game_id: Option<String>,
    #[serde(default)]
    unlocked_at: Option<String>,
    #[serde(default)]
    points: i64,
    #[serde(default)]
    names: HashMap<String, String>,
    #[serde(default)]
    descriptions: HashMap<String, String>,
}

fn map_client_error(err: ClientError) -> String {
    match err {
        ClientError::AuthEnded => "no_account".to_owned(),
        ClientError::Transient(_) => "offline".to_owned(),
        ClientError::Rejected(code) => match code.as_str() {
            "insufficient_scope" => "needs_consent".to_owned(),
            "rankings_disabled" => "rankings_disabled".to_owned(),
            "invalid_request" => "invalid_request".to_owned(),
            _ => "failed".to_owned(),
        },
    }
}

fn map_non_success(status: u16, body: &serde_json::Value) -> String {
    match partner_error_code(body) {
        Some("insufficient_scope") => "needs_consent".to_owned(),
        Some("rankings_disabled") => "rankings_disabled".to_owned(),
        Some("invalid_request") => "invalid_request".to_owned(),
        _ if status == 403 => "needs_consent".to_owned(),
        _ => "failed".to_owned(),
    }
}

pub async fn fetch_friends(alva: &Alvanista) -> Result<Vec<PartnerFriendDto>, String> {
    let (status, val) = alva
        .partner_json(reqwest::Method::GET, "/api/partner/v1/friends", None)
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    let parsed: FriendsWire = serde_json::from_value(val).map_err(|_| "failed".to_owned())?;
    Ok(parsed
        .friends
        .into_iter()
        .map(|f| PartnerFriendDto {
            id: f.id,
            username: f.username,
            avatar_url: f.avatar_url,
            profile_url: f.profile_url,
            online: f.online,
            playing_now: f.playing_now.map(|p| PartnerFriendPlayingDto {
                game_id: p.game_id,
                title: p.title,
                platform: p.platform,
                custom_message: p.custom_message,
            }),
        })
        .collect())
}

pub async fn fetch_achievements(alva: &Alvanista) -> Result<PartnerAchievementsDto, String> {
    let (status, val) = alva
        .partner_json(reqwest::Method::GET, "/api/partner/v1/achievements", None)
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    let parsed: AchievementsWire = serde_json::from_value(val).map_err(|_| "failed".to_owned())?;
    Ok(PartnerAchievementsDto {
        stats: PartnerAchievementStatsDto {
            total: parsed.stats.total,
            unlocked: parsed.stats.unlocked,
            total_points: parsed.stats.total_points,
            completion_percentage: parsed.stats.completion_percentage,
            by_platform: parsed
                .stats
                .by_platform
                .into_iter()
                .map(|p| PartnerPlatformStatDto {
                    platform: p.platform,
                    total: p.total,
                    unlocked: p.unlocked,
                    completion_percentage: p.completion_percentage,
                })
                .collect(),
        },
        platforms: parsed
            .platforms
            .into_iter()
            .map(|p| PartnerPlatformSummaryDto {
                platform: p.platform,
                status: p.status,
                last_synced: p.last_synced,
                total_games: p.total_games,
                total_achievements: p.total_achievements,
            })
            .collect(),
        recent: parsed
            .recent
            .into_iter()
            .map(|r| PartnerAchievementItemDto {
                source: r.source,
                name: r.name,
                description: r.description,
                icon_url: r.icon_url,
                game_or_app: r.game_or_app,
                game_id: r.game_id,
                unlocked_at: r.unlocked_at,
                points: r.points,
                names: r.names,
                descriptions: r.descriptions,
            })
            .collect(),
    })
}

fn alva_state(app: &AppHandle) -> Result<tauri::State<'_, Alvanista>, String> {
    app.try_state::<Alvanista>()
        .ok_or_else(|| "failed".to_owned())
}

#[tauri::command]
pub async fn alvanista_friends(app: AppHandle) -> Result<Vec<PartnerFriendDto>, String> {
    let alva = alva_state(&app)?;
    fetch_friends(&alva).await
}

#[tauri::command]
pub async fn alvanista_achievements(app: AppHandle) -> Result<PartnerAchievementsDto, String> {
    let alva = alva_state(&app)?;
    fetch_achievements(&alva).await
}

#[derive(Deserialize)]
struct CheckinsWire {
    items: Vec<CheckinWire>,
    page: u32,
    page_size: u32,
    total: u64,
}

#[derive(Deserialize)]
struct CheckinWire {
    id: String,
    actor_id: String,
    game_id: Option<String>,
    game_title: Option<String>,
    game_cover_url: Option<String>,
    checkin_status: Option<String>,
    created_at: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileCheckin {
    id: String,
    game_id: Option<String>,
    title: Option<String>,
    cover_url: Option<String>,
    status: Option<String>,
    created_at: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileCheckinsPage {
    items: Vec<ProfileCheckin>,
    next_page: Option<u32>,
}

fn profile_checkins_page(
    author_id: &str,
    requested_page: u32,
    payload: serde_json::Value,
) -> Result<ProfileCheckinsPage, String> {
    let data: CheckinsWire = serde_json::from_value(payload).map_err(|_| "failed")?;
    if data.page != requested_page || data.page_size == 0 {
        return Err("failed".into());
    }
    let next_page = (!data.items.is_empty()
        && u64::from(data.page) * u64::from(data.page_size) < data.total)
        .then(|| data.page.checked_add(1))
        .flatten();
    Ok(ProfileCheckinsPage {
        items: data
            .items
            .into_iter()
            .filter(|item| item.actor_id == author_id)
            .map(|item| ProfileCheckin {
                id: item.id,
                game_id: item.game_id,
                title: item.game_title,
                cover_url: item.game_cover_url,
                status: item.checkin_status,
                created_at: item.created_at,
            })
            .collect(),
        next_page,
    })
}

#[tauri::command]
pub async fn alvanista_profile_checkins(
    app: AppHandle,
    page: u32,
) -> Result<ProfileCheckinsPage, String> {
    if page == 0 {
        return Err("invalid_request".into());
    }
    let alva = alva_state(&app)?;
    let (author_id, payload) = alva.profile_checkins(page).await?;
    profile_checkins_page(&author_id, page, payload)
}

#[tauri::command]
pub async fn alvanista_contact_checkins(
    app: AppHandle,
    author_id: String,
    page: u32,
) -> Result<ProfileCheckinsPage, String> {
    if page == 0 {
        return Err("invalid_request".into());
    }
    let clean = author_id.trim();
    if clean.is_empty() || clean.len() > 96 {
        return Err("invalid_request".into());
    }
    let alva = alva_state(&app)?;
    let payload = alva.contact_checkins(clean, page).await?;
    profile_checkins_page(clean, page, payload)
}

#[tauri::command]
pub async fn alvanista_contact_profile(
    app: AppHandle,
    username: String,
) -> Result<Option<serde_json::Value>, String> {
    let alva = alva_state(&app)?;
    alva.contact_profile(&username).await
}

// --- Competitividade e Rankings (/api/partner/v1/rankings) -----------------

const ALLOWED_RANKING_PLATFORMS: &[&str] =
    &["psn", "xbox", "steam", "gog", "retroachievements", "epic"];

fn normalize_ranking_platform(raw: Option<&str>) -> Result<Option<&'static str>, String> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let lower = trimmed.to_ascii_lowercase();
    ALLOWED_RANKING_PLATFORMS
        .iter()
        .copied()
        .find(|p| *p == lower)
        .map(Some)
        .ok_or_else(|| "invalid_request".to_owned())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "PartnerRankingEntry"))]
pub struct PartnerRankingEntryDto {
    pub rank: u32,
    pub id: String,
    pub username: String,
    pub avatar_url: Option<String>,
    pub profile_url: String,
    pub level: u32,
    pub score: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, rename = "PartnerRankingYourPosition")
)]
pub struct PartnerRankingYourPositionDto {
    pub rank: Option<u32>,
    pub rank_approximate: bool,
    pub score: Option<i64>,
    pub level: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "PartnerRankingsPage"))]
pub struct PartnerRankingsPageDto {
    #[cfg_attr(test, ts(type = "'global' | 'friends' | 'platform'"))]
    pub scope: String,
    #[cfg_attr(test, ts(type = "'alltime' | 'monthly'"))]
    pub window: String,
    pub platform: Option<String>,
    pub page: u32,
    pub per_page: u32,
    pub entries: Vec<PartnerRankingEntryDto>,
    pub has_more: bool,
    pub your_position: Option<PartnerRankingYourPositionDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, rename = "PartnerGameRankingEntry")
)]
pub struct PartnerGameRankingEntryDto {
    pub rank: u32,
    pub id: String,
    pub username: String,
    pub avatar_url: Option<String>,
    pub profile_url: String,
    pub score: i64,
    pub earned: u32,
    pub total: u32,
    pub completion_percentage: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, rename = "PartnerGameRankingYourPosition")
)]
pub struct PartnerGameRankingYourPositionDto {
    pub rank: u32,
    pub score: i64,
    pub earned: u32,
    pub total: u32,
    pub completion_percentage: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "PartnerGameRankings"))]
pub struct PartnerGameRankingsDto {
    pub game_id: String,
    #[cfg_attr(test, ts(type = "'global' | 'friends'"))]
    pub scope: String,
    pub platform: Option<String>,
    pub available_platforms: Vec<String>,
    pub total_players: u32,
    pub entries: Vec<PartnerGameRankingEntryDto>,
    pub your_position: Option<PartnerGameRankingYourPositionDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, rename = "PartnerGameAchievementItem")
)]
pub struct PartnerGameAchievementItemDto {
    pub id: String,
    pub platform_achievement_id: String,
    pub platform: String,
    pub name: String,
    pub description: Option<String>,
    pub icon_url: Option<String>,
    pub points: i64,
    pub rarity: Option<String>,
    pub rarity_percentage: Option<f64>,
    pub unlocked: bool,
    pub unlocked_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, rename = "PartnerGameAchievements")
)]
pub struct PartnerGameAchievementsDto {
    pub game_id: String,
    pub game_title: Option<String>,
    pub platform: Option<String>,
    pub available_platforms: Vec<String>,
    pub has_user_progress: bool,
    pub total: u32,
    pub earned: u32,
    pub total_points: i64,
    pub earned_points: i64,
    pub completion_percentage: f64,
    pub achievements: Vec<PartnerGameAchievementItemDto>,
}

#[derive(Deserialize)]
struct GameAchievementItemWire {
    id: String,
    #[serde(default)]
    platform_achievement_id: String,
    platform: String,
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default)]
    points: i64,
    #[serde(default)]
    rarity: Option<String>,
    #[serde(default)]
    rarity_percentage: Option<f64>,
    #[serde(default)]
    unlocked: bool,
    #[serde(default)]
    unlocked_at: Option<String>,
}

#[derive(Deserialize)]
struct GameAchievementsWire {
    game_id: String,
    #[serde(default)]
    game_title: Option<String>,
    #[serde(default)]
    platform: Option<String>,
    #[serde(default)]
    available_platforms: Vec<String>,
    #[serde(default)]
    has_user_progress: bool,
    #[serde(default)]
    total: u32,
    #[serde(default)]
    earned: u32,
    #[serde(default)]
    total_points: i64,
    #[serde(default)]
    earned_points: i64,
    #[serde(default)]
    completion_percentage: f64,
    #[serde(default)]
    achievements: Vec<GameAchievementItemWire>,
}

fn normalize_game_achievement_platform(raw: Option<&str>) -> Result<Option<&'static str>, String> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    match s.to_ascii_lowercase().as_str() {
        "psn" => Ok(Some("psn")),
        "xbox" => Ok(Some("xbox")),
        "steam" => Ok(Some("steam")),
        "retroachievements" => Ok(Some("retroachievements")),
        "gog" => Ok(Some("gog")),
        "epic" => Ok(Some("epic")),
        "rawg" => Ok(Some("rawg")),
        _ => Err("invalid_request".to_owned()),
    }
}

#[derive(Deserialize)]
struct RankingsPageWire {
    scope: String,
    window: String,
    #[serde(default)]
    platform: Option<String>,
    #[serde(default = "default_one")]
    page: u32,
    #[serde(default = "default_fifty")]
    per_page: u32,
    #[serde(default)]
    entries: Vec<RankingEntryWire>,
    #[serde(default)]
    has_more: bool,
    #[serde(default)]
    your_position: Option<RankingYourPositionWire>,
}

fn default_one() -> u32 {
    1
}

fn default_fifty() -> u32 {
    50
}

#[derive(Deserialize)]
struct RankingEntryWire {
    rank: u32,
    id: String,
    username: String,
    #[serde(default)]
    avatar_url: Option<String>,
    profile_url: String,
    #[serde(default)]
    level: u32,
    #[serde(default)]
    score: i64,
}

#[derive(Deserialize)]
struct RankingYourPositionWire {
    #[serde(default)]
    rank: Option<u32>,
    #[serde(default)]
    rank_approximate: bool,
    #[serde(default)]
    score: Option<i64>,
    #[serde(default)]
    level: Option<u32>,
}

#[derive(Deserialize)]
struct GameRankingsWire {
    game_id: String,
    scope: String,
    #[serde(default)]
    platform: Option<String>,
    #[serde(default)]
    available_platforms: Vec<String>,
    #[serde(default)]
    total_players: u32,
    #[serde(default)]
    entries: Vec<GameRankingEntryWire>,
    #[serde(default)]
    your_position: Option<GameRankingYourPositionWire>,
}

#[derive(Deserialize)]
struct GameRankingEntryWire {
    rank: u32,
    id: String,
    username: String,
    #[serde(default)]
    avatar_url: Option<String>,
    profile_url: String,
    #[serde(default)]
    score: i64,
    #[serde(default)]
    earned: u32,
    #[serde(default)]
    total: u32,
    #[serde(default)]
    completion_percentage: f64,
}

#[derive(Deserialize)]
struct GameRankingYourPositionWire {
    rank: u32,
    #[serde(default)]
    score: i64,
    #[serde(default)]
    earned: u32,
    #[serde(default)]
    total: u32,
    #[serde(default)]
    completion_percentage: f64,
}

impl Alvanista {
    pub async fn rankings_enabled(&self) -> Result<bool, AppError> {
        self.repo().rankings_enabled().await.map_err(AppError::from)
    }

    pub async fn set_rankings_enabled(&self, enabled: bool) -> Result<bool, AppError> {
        self.repo()
            .set_rankings_enabled(enabled)
            .await
            .map_err(AppError::from)?;
        Ok(enabled)
    }
}

pub async fn fetch_rankings(
    alva: &Alvanista,
    scope: &str,
    window: &str,
    platform: Option<&str>,
    page: u32,
    per_page: u32,
) -> Result<PartnerRankingsPageDto, String> {
    let clean_scope = match scope.trim() {
        "global" => "global",
        "friends" => "friends",
        "platform" => "platform",
        _ => return Err("invalid_request".to_owned()),
    };
    let clean_window = match window.trim() {
        "alltime" => "alltime",
        "monthly" => "monthly",
        _ => return Err("invalid_request".to_owned()),
    };
    let clean_platform = normalize_ranking_platform(platform)?;
    if clean_scope == "platform" && clean_platform.is_none() {
        return Err("invalid_request".to_owned());
    }
    let clean_page = page.max(1);
    let clean_per_page = per_page.clamp(1, 100);

    let query = {
        let mut qs = url::form_urlencoded::Serializer::new(String::new());
        qs.append_pair("scope", clean_scope);
        qs.append_pair("window", clean_window);
        if clean_scope == "platform" {
            if let Some(p) = clean_platform {
                qs.append_pair("platform", p);
            }
        }
        qs.append_pair("page", &clean_page.to_string());
        qs.append_pair("per_page", &clean_per_page.to_string());
        qs.finish()
    };

    let path = format!("/api/partner/v1/rankings?{query}");
    let (status, val) = alva
        .partner_json(reqwest::Method::GET, &path, None)
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    let parsed: RankingsPageWire = serde_json::from_value(val).map_err(|_| "failed".to_owned())?;
    Ok(PartnerRankingsPageDto {
        scope: parsed.scope,
        window: parsed.window,
        platform: parsed.platform,
        page: parsed.page,
        per_page: parsed.per_page,
        entries: parsed
            .entries
            .into_iter()
            .map(|e| PartnerRankingEntryDto {
                rank: e.rank,
                id: e.id,
                username: e.username,
                avatar_url: e.avatar_url,
                profile_url: e.profile_url,
                level: e.level,
                score: e.score,
            })
            .collect(),
        has_more: parsed.has_more,
        your_position: parsed
            .your_position
            .map(|yp| PartnerRankingYourPositionDto {
                rank: yp.rank,
                rank_approximate: yp.rank_approximate,
                score: yp.score,
                level: yp.level,
            }),
    })
}

pub async fn fetch_game_rankings(
    alva: &Alvanista,
    game_id: &str,
    scope: &str,
    platform: Option<&str>,
    limit: u32,
) -> Result<PartnerGameRankingsDto, String> {
    let parsed_uuid =
        uuid::Uuid::parse_str(game_id.trim()).map_err(|_| "invalid_request".to_owned())?;
    let clean_scope = match scope.trim() {
        "global" => "global",
        "friends" => "friends",
        _ => return Err("invalid_request".to_owned()),
    };
    let clean_platform = normalize_ranking_platform(platform)?;
    let clean_limit = limit.clamp(1, 200);

    let query = {
        let mut qs = url::form_urlencoded::Serializer::new(String::new());
        qs.append_pair("scope", clean_scope);
        if let Some(p) = clean_platform {
            qs.append_pair("platform", p);
        }
        qs.append_pair("limit", &clean_limit.to_string());
        qs.finish()
    };

    let path = format!("/api/partner/v1/games/{parsed_uuid}/rankings?{query}");
    let (status, val) = alva
        .partner_json(reqwest::Method::GET, &path, None)
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    let parsed: GameRankingsWire = serde_json::from_value(val).map_err(|_| "failed".to_owned())?;
    Ok(PartnerGameRankingsDto {
        game_id: parsed.game_id,
        scope: parsed.scope,
        platform: parsed.platform,
        available_platforms: parsed.available_platforms,
        total_players: parsed.total_players,
        entries: parsed
            .entries
            .into_iter()
            .map(|e| PartnerGameRankingEntryDto {
                rank: e.rank,
                id: e.id,
                username: e.username,
                avatar_url: e.avatar_url,
                profile_url: e.profile_url,
                score: e.score,
                earned: e.earned,
                total: e.total,
                completion_percentage: e.completion_percentage,
            })
            .collect(),
        your_position: parsed
            .your_position
            .map(|yp| PartnerGameRankingYourPositionDto {
                rank: yp.rank,
                score: yp.score,
                earned: yp.earned,
                total: yp.total,
                completion_percentage: yp.completion_percentage,
            }),
    })
}

#[tauri::command]
pub async fn alvanista_rankings_enabled(app: AppHandle) -> Result<bool, AppError> {
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| AppError::from("integração do Alvanista indisponível"))?;
    alva.rankings_enabled().await
}

#[tauri::command]
pub async fn alvanista_set_rankings_enabled(
    app: AppHandle,
    enabled: bool,
) -> Result<bool, AppError> {
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| AppError::from("integração do Alvanista indisponível"))?;
    let next = alva.set_rankings_enabled(enabled).await?;
    let _ = tauri::Emitter::emit(&app, RANKINGS_PREFS_EVENT, next);
    Ok(next)
}

#[tauri::command]
pub async fn alvanista_rankings(
    app: AppHandle,
    scope: String,
    window: String,
    platform: Option<String>,
    page: Option<u32>,
    per_page: Option<u32>,
) -> Result<PartnerRankingsPageDto, String> {
    let alva = alva_state(&app)?;
    fetch_rankings(
        &alva,
        &scope,
        &window,
        platform.as_deref(),
        page.unwrap_or(1),
        per_page.unwrap_or(50),
    )
    .await
}

pub async fn fetch_game_achievements(
    alva: &Alvanista,
    game_id: &str,
    platform: Option<&str>,
    prefer_platform: Option<&str>,
) -> Result<PartnerGameAchievementsDto, String> {
    let parsed_uuid =
        uuid::Uuid::parse_str(game_id.trim()).map_err(|_| "invalid_request".to_owned())?;
    let clean_platform = normalize_game_achievement_platform(platform)?;
    let clean_prefer = normalize_game_achievement_platform(prefer_platform)?;

    let query = {
        let mut qs = url::form_urlencoded::Serializer::new(String::new());
        if let Some(p) = clean_platform {
            qs.append_pair("platform", p);
        }
        if let Some(p) = clean_prefer {
            qs.append_pair("prefer_platform", p);
        }
        qs.finish()
    };

    let path = if query.is_empty() {
        format!("/api/partner/v1/games/{parsed_uuid}/achievements")
    } else {
        format!("/api/partner/v1/games/{parsed_uuid}/achievements?{query}")
    };

    let (status, val) = alva
        .partner_json(reqwest::Method::GET, &path, None)
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    let parsed: GameAchievementsWire =
        serde_json::from_value(val).map_err(|_| "failed".to_owned())?;
    Ok(PartnerGameAchievementsDto {
        game_id: parsed.game_id,
        game_title: parsed.game_title,
        platform: parsed.platform,
        available_platforms: parsed.available_platforms,
        has_user_progress: parsed.has_user_progress,
        total: parsed.total,
        earned: parsed.earned,
        total_points: parsed.total_points,
        earned_points: parsed.earned_points,
        completion_percentage: parsed.completion_percentage,
        achievements: parsed
            .achievements
            .into_iter()
            .map(|a| PartnerGameAchievementItemDto {
                id: a.id,
                platform_achievement_id: a.platform_achievement_id,
                platform: a.platform,
                name: a.name,
                description: a.description,
                icon_url: a.icon_url,
                points: a.points,
                rarity: a.rarity,
                rarity_percentage: a.rarity_percentage,
                unlocked: a.unlocked,
                unlocked_at: a.unlocked_at,
            })
            .collect(),
    })
}

#[tauri::command]
pub async fn alvanista_game_achievements(
    app: AppHandle,
    game_id: String,
    platform: Option<String>,
    prefer_platform: Option<String>,
) -> Result<PartnerGameAchievementsDto, String> {
    let alva = alva_state(&app)?;
    fetch_game_achievements(
        &alva,
        &game_id,
        platform.as_deref(),
        prefer_platform.as_deref(),
    )
    .await
}

#[tauri::command]
pub async fn alvanista_game_rankings(
    app: AppHandle,
    game_id: String,
    scope: String,
    platform: Option<String>,
    limit: Option<u32>,
) -> Result<PartnerGameRankingsDto, String> {
    let alva = alva_state(&app)?;
    fetch_game_rankings(
        &alva,
        &game_id,
        &scope,
        platform.as_deref(),
        limit.unwrap_or(50),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alvanista::client::Client;
    use crate::alvanista::store::test_support::{store_with, tokens, MemSecrets, SERIAL};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    #[test]
    fn profile_checkins_only_return_the_linked_author_and_keep_pagination() {
        let payload = serde_json::json!({
            "items": [
                { "id": "1", "actor_id": "alva_1", "game_title": "A", "checkin_status": "finished" },
                { "id": "2", "actor_id": "alva_2", "game_title": "B" }
            ],
            "page": 2, "page_size": 2, "total": 5
        });
        assert!(profile_checkins_page("alva_1", 1, payload.clone()).is_err());
        let page = profile_checkins_page("alva_1", 2, payload).unwrap();
        assert_eq!(page.next_page, Some(3));
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].status.as_deref(), Some("finished"));
        assert_eq!(page.items[0].title.as_deref(), Some("A"));
    }

    fn spawn_fake_partner(reply: impl Fn(&str) -> (u16, String) + Send + 'static) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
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
                let raw = String::from_utf8_lossy(&buf[..n]).into_owned();
                let first_line = raw.lines().next().unwrap_or_default().to_owned();
                let (code, resp_body) = reply(&first_line);
                let _ = write!(
                    stream,
                    "HTTP/1.1 {code} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                    resp_body.len()
                );
            }
        });
        base
    }

    #[tokio::test]
    async fn fetch_friends_and_achievements_parse_and_handle_insufficient_scope() {
        let _serial = SERIAL.lock().await;
        let api = spawn_fake_partner(|line| {
            if line.starts_with("GET /api/partner/v1/friends ") {
                (
                    200,
                    r#"{"friends":[{"id":"alva_1","username":"kluis","avatar_url":null,"profile_url":"https://www.alvanista.com/users/kluis","online":true,"playing_now":{"game_id":null,"title":"Chrono Trigger","platform":"SNES"}}]}"#.into(),
                )
            } else if line.starts_with("GET /api/partner/v1/achievements ") {
                (
                    200,
                    r#"{"stats":{"total":50,"unlocked":25,"total_points":300,"completion_percentage":50.0,"by_platform":[{"platform":"steam","total":50,"unlocked":25,"completion_percentage":50.0}]},"platforms":[{"platform":"steam","status":"active","total_games":5,"total_achievements":25}],"recent":[{"source":"steam","name":"Hero","points":10}]}"#.into(),
                )
            } else {
                (403, r#"{"error":"insufficient_scope"}"#.into())
            }
        });
        let (store, _) = store_with(MemSecrets::default()).await;
        let alva = Alvanista::new(Client::with_api(api, store));
        alva.store()
            .start_session(
                &tokens("soc1"),
                &["profile:read", "friends:read", "achievements:read"],
            )
            .await
            .unwrap();

        let friends = fetch_friends(&alva).await.unwrap();
        assert_eq!(friends.len(), 1);
        assert_eq!(friends[0].username, "kluis");
        assert!(friends[0].online);
        assert_eq!(
            friends[0]
                .playing_now
                .as_ref()
                .and_then(|p| p.title.as_deref()),
            Some("Chrono Trigger")
        );

        let ach = fetch_achievements(&alva).await.unwrap();
        assert_eq!(ach.stats.unlocked, 25);
        assert_eq!(ach.platforms.len(), 1);
        assert_eq!(ach.recent.len(), 1);
        assert_eq!(ach.recent[0].name, "Hero");
    }

    #[tokio::test]
    async fn fetch_rankings_and_game_rankings_parse_filters_and_handle_opt_out() {
        let _serial = SERIAL.lock().await;
        let game_uuid = "11111111-2222-3333-4444-555555555555";
        let api = spawn_fake_partner(move |line| {
            if line.starts_with(
                "GET /api/partner/v1/rankings?scope=platform&window=monthly&platform=retroachievements&page=1&per_page=25 ",
            ) {
                (
                    200,
                    r#"{"scope":"platform","window":"monthly","platform":"retroachievements","page":1,"per_page":25,"entries":[{"rank":1,"id":"alva_1","username":"toymak3r","avatar_url":null,"profile_url":"https://www.alvanista.com/users/toymak3r","level":14,"score":9800}],"has_more":false,"your_position":{"rank":1,"rank_approximate":false,"score":9800,"level":14}}"#.into(),
                )
            } else if line.starts_with("GET /api/partner/v1/rankings?scope=friends&") {
                (403, r#"{"error":"insufficient_scope"}"#.into())
            } else if line.starts_with("GET /api/partner/v1/rankings?scope=global&") {
                (403, r#"{"error":"rankings_disabled"}"#.into())
            } else if line.starts_with(
                "GET /api/partner/v1/games/11111111-2222-3333-4444-555555555555/rankings?scope=global&platform=retroachievements&limit=50 ",
            ) {
                (
                    200,
                    r#"{"game_id":"11111111-2222-3333-4444-555555555555","scope":"global","platform":"retroachievements","available_platforms":["retroachievements","steam"],"total_players":12,"entries":[{"rank":1,"id":"alva_1","username":"toymak3r","avatar_url":null,"profile_url":"https://www.alvanista.com/users/toymak3r","score":420,"earned":18,"total":20,"completion_percentage":90.0}],"your_position":{"rank":1,"score":420,"earned":18,"total":20,"completion_percentage":90.0}}"#.into(),
                )
            } else {
                (400, r#"{"error":"invalid_request"}"#.into())
            }
        });
        let (store, _) = store_with(MemSecrets::default()).await;
        let alva = Alvanista::new(Client::with_api(api, store));
        alva.store()
            .start_session(&tokens("soc_rank"), &["profile:read"])
            .await
            .unwrap();

        assert!(alva.rankings_enabled().await.unwrap());
        assert!(!alva.set_rankings_enabled(false).await.unwrap());
        assert!(!alva.rankings_enabled().await.unwrap());
        assert!(alva.set_rankings_enabled(true).await.unwrap());

        let page = fetch_rankings(
            &alva,
            "platform",
            "monthly",
            Some("retroachievements"),
            1,
            25,
        )
        .await
        .unwrap();
        assert_eq!(page.platform.as_deref(), Some("retroachievements"));
        assert_eq!(page.entries.len(), 1);
        assert_eq!(page.entries[0].username, "toymak3r");
        assert_eq!(page.your_position.as_ref().and_then(|y| y.rank), Some(1));

        assert_eq!(
            fetch_rankings(&alva, "friends", "alltime", None, 1, 50).await,
            Err("needs_consent".into())
        );
        assert_eq!(
            fetch_rankings(&alva, "global", "alltime", None, 1, 50).await,
            Err("rankings_disabled".into())
        );
        assert_eq!(
            fetch_rankings(&alva, "platform", "alltime", None, 1, 50).await,
            Err("invalid_request".into())
        );

        let game_board =
            fetch_game_rankings(&alva, game_uuid, "global", Some("retroachievements"), 50)
                .await
                .unwrap();
        assert_eq!(
            game_board.available_platforms,
            vec!["retroachievements".to_owned(), "steam".to_owned()]
        );
        assert_eq!(game_board.entries.len(), 1);
        assert_eq!(game_board.entries[0].earned, 18);
        assert_eq!(
            fetch_game_rankings(&alva, "not-a-uuid", "global", None, 50).await,
            Err("invalid_request".into())
        );
    }

    #[tokio::test]
    async fn fetch_game_achievements_reads_partner_endpoint_and_validates_inputs() {
        let _guard = SERIAL.lock().await;
        let game_uuid = "11111111-2222-3333-4444-555555555555";
        let api = spawn_fake_partner(move |line| {
            if line.starts_with(
                "GET /api/partner/v1/games/11111111-2222-3333-4444-555555555555/achievements?prefer_platform=psn ",
            ) {
                (
                    200,
                    r#"{"game_id":"11111111-2222-3333-4444-555555555555","game_title":"God of War III","platform":"psn","available_platforms":["psn","steam"],"has_user_progress":true,"total":2,"earned":1,"total_points":315,"earned_points":300,"completion_percentage":50.0,"achievements":[{"id":"def-1","platform_achievement_id":"0","platform":"psn","name":"King of the Hill","description":"Unlock all trophies","icon_url":"https://cdn.gamekave.net/trophies/plat.png","points":300,"rarity":"platinum","unlocked":true,"unlocked_at":"2026-11-20T15:30:00Z"}]}"#.into(),
                )
            } else if line.starts_with(
                "GET /api/partner/v1/games/11111111-2222-3333-4444-555555555555/achievements?platform=steam ",
            ) {
                (403, r#"{"error":"insufficient_scope"}"#.into())
            } else {
                (400, r#"{"error":"invalid_request"}"#.into())
            }
        });
        let (store, _) = store_with(MemSecrets::default()).await;
        let alva = Alvanista::new(Client::with_api(api, store));
        alva.store()
            .start_session(&tokens("soc_gach"), &["achievements:read"])
            .await
            .unwrap();

        let psn = fetch_game_achievements(&alva, game_uuid, None, Some("psn"))
            .await
            .unwrap();
        assert_eq!(psn.platform.as_deref(), Some("psn"));
        assert_eq!(psn.available_platforms, vec!["psn", "steam"]);
        assert!(psn.has_user_progress);
        assert_eq!(psn.earned, 1);
        assert_eq!(psn.total, 2);
        assert_eq!(psn.achievements.len(), 1);
        assert_eq!(psn.achievements[0].name, "King of the Hill");
        assert_eq!(psn.achievements[0].rarity.as_deref(), Some("platinum"));

        assert_eq!(
            fetch_game_achievements(&alva, game_uuid, Some("steam"), None).await,
            Err("needs_consent".into())
        );
        assert_eq!(
            fetch_game_achievements(&alva, "not-a-uuid", None, None).await,
            Err("invalid_request".into())
        );
        assert_eq!(
            fetch_game_achievements(&alva, game_uuid, Some("bogus"), None).await,
            Err("invalid_request".into())
        );
    }
}
