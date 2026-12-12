//! Tipos expostos para a interface do ReEmu e conversores puros dos payloads JSON
//! do servidor Alvanista (`/api/partner/v1/live/*` e quadros `live_seat*` do SSE).

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostSeatEntryDto {
    pub seat_id: Option<String>,
    pub port: u8,
    pub mode: String,
    pub alva_id: String,
    pub username: String,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostSeatRequestDto {
    pub id: String,
    pub alva_id: String,
    pub username: String,
    pub avatar_url: Option<String>,
    pub mode: String,
    pub client: String,
    pub state: String,
    pub port: u8,
    pub seat_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSeatRequestNoticeDto {
    pub id: String,
    pub username: String,
    pub mode: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostSeatBackupDto {
    pub backup_id: String,
    pub rom_id: String,
    pub seat_id: String,
    pub guest_username: String,
    pub created_at_ms: i64,
    pub has_sram: bool,
    pub has_state: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostLiveSeatsStateDto {
    pub available: bool,
    pub live_id: Option<String>,
    pub supported: bool,
    pub requests_open: bool,
    pub ports: u8,
    pub can_coop: bool,
    pub can_takeover: bool,
    pub seats: Vec<HostSeatEntryDto>,
    pub requests: Vec<HostSeatRequestDto>,
    pub backups: Vec<HostSeatBackupDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreBackupReportDto {
    pub restored_sram: bool,
    pub restored_state: bool,
    pub hardcore_blocked_state: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestLivePreviewDto {
    pub live_id: String,
    pub post_id: String,
    pub state: String,
    pub host_alva_id: String,
    pub host_username: String,
    pub game_title: String,
    pub viewers: u32,
    pub supported: bool,
    pub requests_open: bool,
    pub can_coop: bool,
    pub can_takeover: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestLiveSeatStateDto {
    /// `idle` | `joining` | `pending` | `accepted` | `connecting` | `playing` | `closed` | `error`
    pub phase: String,
    pub live_id: Option<String>,
    pub host_username: Option<String>,
    pub game_title: Option<String>,
    pub mode: Option<String>,
    pub port: Option<u8>,
    pub seat_id: Option<String>,
    pub reason: Option<String>,
    pub whep_ready: bool,
}

impl GuestLiveSeatStateDto {
    pub fn idle() -> Self {
        Self {
            phase: "idle".into(),
            ..Default::default()
        }
    }
}

/// Credencial TURN recebida em `POST .../ready` ou `POST .../connect`.
/// Sem `Debug` com senha: nunca gravada em logs.
#[derive(Clone, PartialEq, Eq)]
pub struct TurnCredentials {
    pub urls: Vec<String>,
    pub username: String,
    pub credential: String,
}

impl TurnCredentials {
    pub fn from_json(v: &Value) -> Option<Self> {
        let turn = v.get("turn").unwrap_or(v);
        let urls = turn
            .get("urls")?
            .as_array()?
            .iter()
            .filter_map(|u| u.as_str().map(str::to_owned))
            .collect::<Vec<_>>();
        let username = turn.get("username")?.as_str()?.trim().to_owned();
        let credential = turn.get("credential")?.as_str()?.trim().to_owned();
        if urls.is_empty() || username.is_empty() || credential.is_empty() {
            return None;
        }
        Some(Self {
            urls,
            username,
            credential,
        })
    }

    pub fn to_relay_config(&self) -> live_seat::RelayConfig {
        live_seat::RelayConfig {
            urls: self.urls.clone(),
            username: self.username.clone(),
            credential: self.credential.clone(),
        }
    }
}

#[derive(Clone)]
pub struct ReadyAnswer {
    pub seat_id: String,
    pub port: u8,
    pub mode: String,
    pub turn: TurnCredentials,
}

impl ReadyAnswer {
    pub fn from_json(v: &Value) -> Option<Self> {
        Some(Self {
            seat_id: v.get("seat_id")?.as_str()?.to_owned(),
            port: v.get("port")?.as_u64()?.min(3) as u8,
            mode: v.get("mode")?.as_str()?.to_owned(),
            turn: TurnCredentials::from_json(v)?,
        })
    }
}

#[derive(Clone)]
pub struct WatchJoinInfo {
    pub whep_url: String,
    pub token: String,
    pub heartbeat_seconds: u64,
}

impl WatchJoinInfo {
    pub fn from_json(v: &Value) -> Option<Self> {
        let whep_url = v.get("whep_url")?.as_str()?.trim().to_owned();
        let token = v.get("token")?.as_str()?.trim().to_owned();
        if whep_url.is_empty() || token.is_empty() {
            return None;
        }
        Some(Self {
            whep_url,
            token,
            heartbeat_seconds: v
                .get("heartbeat_seconds")
                .and_then(Value::as_u64)
                .unwrap_or(20)
                .clamp(5, 60),
        })
    }
}

pub fn parse_seat_entry(v: &Value) -> Option<HostSeatEntryDto> {
    Some(HostSeatEntryDto {
        seat_id: v
            .get("seat_id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        port: v.get("port")?.as_u64()?.min(3) as u8,
        mode: v
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("coop")
            .to_owned(),
        alva_id: v
            .get("alva_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        username: v
            .get("username")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        avatar_url: v
            .get("avatar_url")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
    })
}

pub fn parse_request_entry(v: &Value) -> Option<HostSeatRequestDto> {
    Some(HostSeatRequestDto {
        id: v.get("id")?.as_str()?.to_owned(),
        alva_id: v
            .get("alva_id")
            .or_else(|| v.get("guest"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        username: v
            .get("username")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        avatar_url: v
            .get("avatar_url")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        mode: v
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("coop")
            .to_owned(),
        client: v
            .get("client")
            .and_then(Value::as_str)
            .unwrap_or("browser")
            .to_owned(),
        state: v
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("pending")
            .to_owned(),
        port: v.get("port").and_then(Value::as_u64).unwrap_or(0).min(3) as u8,
        seat_id: v
            .get("seat_id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
    })
}

pub fn parse_host_seats_view(v: &Value, backups: Vec<HostSeatBackupDto>) -> HostLiveSeatsStateDto {
    let seats = v
        .get("seats")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(parse_seat_entry).collect())
        .unwrap_or_default();
    let requests = v
        .get("requests")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(parse_request_entry).collect())
        .unwrap_or_default();
    HostLiveSeatsStateDto {
        available: true,
        live_id: v
            .get("live_id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        supported: v.get("supported").and_then(Value::as_bool).unwrap_or(false),
        requests_open: v
            .get("requests_open")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        ports: v.get("ports").and_then(Value::as_u64).unwrap_or(0).min(4) as u8,
        can_coop: v.get("can_coop").and_then(Value::as_bool).unwrap_or(false),
        can_takeover: v
            .get("can_takeover")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        seats,
        requests,
        backups,
    }
}
