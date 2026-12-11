//! Tipos que cruzam para o frontend e leitores do JSON do parceiro Alvanista.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::netplay::dto::NetplayPeerDto;

/// Jogo da partida. `rom_md5` e `ra_game_id` chegam nulos para quem não é
/// host, convidado ou confirmado.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "PartyGameDto"))]
pub struct PartyGameDto {
    pub game_id: String,
    pub title: String,
    pub cover_url: Option<String>,
    pub system: String,
    pub platform_id: u32,
    pub rom_md5: Option<String>,
    pub ra_game_id: Option<u32>,
}

/// Participante de uma partida.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "PartyMemberDto"))]
pub struct PartyMemberDto {
    pub alva_id: String,
    pub username: Option<String>,
    pub avatar_url: Option<String>,
    pub role: String,
    pub status: String,
    pub present_at: Option<String>,
}

/// Uma partida marcada, como a tela mostra. `rom_id` é preenchido pelo pai;
/// o servidor não o manda.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "PartyDto"))]
pub struct PartyDto {
    pub id: String,
    pub post_id: String,
    pub status: String,
    pub starts_at: String,
    pub started_at: Option<String>,
    pub closed_at: Option<String>,
    pub note: Option<String>,
    pub host_alva_id: String,
    pub max_players: u32,
    pub confirmed_count: u32,
    pub pending_requests: u32,
    pub venue: String,
    pub viewer_role: Option<String>,
    pub viewer_status: Option<String>,
    pub can_play: bool,
    pub rate_until: Option<String>,
    pub game: PartyGameDto,
    pub members: Vec<PartyMemberDto>,
    pub rom_id: Option<String>,
}

/// Resposta de `GET /parties`, separada nos cinco grupos.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "PartyListDto"))]
pub struct PartyListDto {
    pub hosting: Vec<PartyDto>,
    pub member: Vec<PartyDto>,
    pub invites: Vec<PartyDto>,
    pub requests: Vec<PartyDto>,
    pub closed: Vec<PartyDto>,
}

/// Convite para uma partida. `has_content` e `rom_id` são decididos no pai.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "PartyInviteEventDto"))]
pub struct PartyInviteEventDto {
    pub party_id: String,
    pub host: NetplayPeerDto,
    pub game: PartyGameDto,
    pub starts_at: String,
    pub has_content: bool,
    pub rom_id: Option<String>,
}

/// Pedido de entrada recebido pelo host.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "PartyRequestEventDto"))]
pub struct PartyRequestEventDto {
    pub party_id: String,
    pub requester: NetplayPeerDto,
}

/// Mudança numa partida (status, horário ou participantes).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "PartyUpdatedEventDto"))]
pub struct PartyUpdatedEventDto {
    pub party_id: String,
    pub status: String,
    pub starts_at: String,
    pub members: Vec<PartyMemberDto>,
    pub reason: String,
    /// De quem é a mudança de membro (`confirmed`, `declined`, `left`,
    /// `removed`). O servidor só manda a quem veria a linha dessa pessoa na
    /// lista: o host, a própria pessoa e, numa confirmação, um confirmado.
    /// `None` nas mudanças da partida e em servidor que ainda não manda.
    pub member: Option<NetplayPeerDto>,
    /// Se foi o host quem fez a mudança de membro. `None` nas mudanças da
    /// partida (o fechamento e o cancelamento não sabem quem agiu de fato) e
    /// em servidor que ainda não manda.
    pub by_host: Option<bool>,
}

fn non_empty_str(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn opt_num(v: &Value, key: &str) -> Option<u32> {
    v.get(key)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
}

fn num(v: &Value, key: &str) -> u32 {
    opt_num(v, key).unwrap_or(0)
}

/// Lê o bloco `game` de uma partida ou do quadro `party_invite`. `None` sem
/// `game_id`.
pub fn game_from_json(v: &Value) -> Option<PartyGameDto> {
    Some(PartyGameDto {
        game_id: non_empty_str(v, "game_id")?,
        title: non_empty_str(v, "title").unwrap_or_default(),
        cover_url: non_empty_str(v, "cover_url"),
        system: non_empty_str(v, "system").unwrap_or_default(),
        platform_id: num(v, "platform_id"),
        rom_md5: non_empty_str(v, "rom_md5"),
        ra_game_id: opt_num(v, "ra_game_id"),
    })
}

fn member_from_json(v: &Value) -> Option<PartyMemberDto> {
    Some(PartyMemberDto {
        alva_id: non_empty_str(v, "alva_id")?,
        username: non_empty_str(v, "username"),
        avatar_url: non_empty_str(v, "avatar_url"),
        role: non_empty_str(v, "role").unwrap_or_default(),
        status: non_empty_str(v, "status").unwrap_or_default(),
        present_at: non_empty_str(v, "present_at"),
    })
}

/// Lê a lista `members` de uma partida ou de um quadro; entradas sem `alva_id`
/// são ignoradas.
pub fn members_from_json(v: Option<&Value>) -> Vec<PartyMemberDto> {
    v.and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(member_from_json).collect())
        .unwrap_or_default()
}

/// Lê `{alva_id, username, avatar_url}` como par de netplay; `username` cai
/// para o `alva_id` quando falta.
pub fn peer_from_json(v: &Value) -> Option<NetplayPeerDto> {
    let alva_id = non_empty_str(v, "alva_id")?;
    Some(NetplayPeerDto {
        username: non_empty_str(v, "username").unwrap_or_else(|| alva_id.clone()),
        avatar_url: non_empty_str(v, "avatar_url"),
        alva_id,
    })
}

/// Lê um item de partida do parceiro. `None` sem `id`, `status`, `starts_at`,
/// `host_alva_id` ou `game.game_id`. `rom_id` fica `None`.
pub fn party_from_json(v: &Value) -> Option<PartyDto> {
    let membership = v.get("viewer_membership").filter(|m| m.is_object());
    Some(PartyDto {
        id: non_empty_str(v, "id")?,
        post_id: non_empty_str(v, "post_id").unwrap_or_default(),
        status: non_empty_str(v, "status")?,
        starts_at: non_empty_str(v, "starts_at")?,
        started_at: non_empty_str(v, "started_at"),
        closed_at: non_empty_str(v, "closed_at"),
        note: non_empty_str(v, "note"),
        host_alva_id: non_empty_str(v, "host_alva_id")?,
        max_players: num(v, "max_players"),
        confirmed_count: num(v, "confirmed_count"),
        pending_requests: num(v, "pending_requests"),
        venue: non_empty_str(v, "venue").unwrap_or_default(),
        viewer_role: membership.and_then(|m| non_empty_str(m, "role")),
        viewer_status: membership.and_then(|m| non_empty_str(m, "status")),
        can_play: v.get("can_play").and_then(Value::as_bool).unwrap_or(false),
        rate_until: non_empty_str(v, "rate_until"),
        game: game_from_json(v.get("game")?)?,
        members: members_from_json(v.get("members")),
        rom_id: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item() -> Value {
        json!({
            "id": "p1",
            "post_id": "post1",
            "status": "open",
            "starts_at": "2026-12-20T20:00:00Z",
            "host_alva_id": "alva_h",
            "max_players": 2,
            "confirmed_count": 1,
            "venue": "reemu",
            "viewer_membership": null,
            "can_play": false,
            "game": {"game_id": "g1", "title": "Super Metroid", "system": "snes", "platform_id": 19},
            "members": [{"alva_id": "alva_h", "role": "host", "status": "confirmed"}, {"role": "guest"}]
        })
    }

    #[test]
    fn party_from_json_requires_the_identity_fields() {
        assert!(party_from_json(&item()).is_some());
        for key in ["id", "status", "starts_at", "host_alva_id"] {
            let mut v = item();
            v.as_object_mut().unwrap().remove(key);
            assert!(party_from_json(&v).is_none(), "sem {key}");
        }
        let mut v = item();
        v["game"].as_object_mut().unwrap().remove("game_id");
        assert!(party_from_json(&v).is_none());
    }

    #[test]
    fn party_from_json_defaults_the_optional_fields() {
        let p = party_from_json(&item()).unwrap();
        assert_eq!(p.pending_requests, 0);
        assert_eq!(p.viewer_role, None);
        assert_eq!(p.game.rom_md5, None);
        assert_eq!(p.game.ra_game_id, None);
        assert_eq!(p.members.len(), 1);
        assert_eq!(p.rom_id, None);
    }

    #[test]
    fn peer_from_json_falls_back_to_the_alva_id() {
        let p = peer_from_json(&json!({"alva_id": "alva_x"})).unwrap();
        assert_eq!(p.username, "alva_x");
        let p = peer_from_json(&json!({"alva_id": "alva_x", "username": "ana"})).unwrap();
        assert_eq!(p.username, "ana");
        assert!(peer_from_json(&json!({"username": "ana"})).is_none());
    }
}
