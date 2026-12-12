//! Tipos da voz que chegam ao front (gerados para TypeScript pelo ts-rs nos
//! testes) e os conversores puros dos payloads do servidor Alvanista
//! (`/api/partner/v1/voice/*` e quadros `voice_call_*` do SSE).
//!
//! A entrada na sala (`VoiceJoinDto`) carrega a credencial do LiveKit: nunca
//! vai para a interface, nunca e escrita em log (o `Debug` a esconde).

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A outra pessoa (ou quem liga), como a tela mostra.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "VoicePersonDto"))]
pub struct VoicePersonDto {
    pub alva_id: String,
    pub username: String,
    pub avatar_url: Option<String>,
}

/// Uma ligacao. `callee` e `None` no quadro de toque (so traz quem liga).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "VoiceCallDto"))]
pub struct VoiceCallDto {
    pub id: String,
    pub caller: VoicePersonDto,
    pub callee: Option<VoicePersonDto>,
    /// `ringing`, `active`, `ended`, `missed`, `declined`, `busy` ou `failed`.
    pub state: String,
    /// `manual` ou `netplay_auto`.
    pub origin: String,
    pub created_at: String,
    /// So enquanto toca: quando o toque acaba, RFC 3339 do servidor.
    pub expires_at: Option<String>,
    pub answered_at: Option<String>,
    pub ended_at: Option<String>,
    pub ended_reason: Option<String>,
}

/// Entrada na sala: URL do LiveKit e a credencial. So o Rust a ve.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct VoiceJoinDto {
    pub url: String,
    pub token: String,
    pub room: String,
    pub can_publish: bool,
}

impl std::fmt::Debug for VoiceJoinDto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoiceJoinDto")
            .field("can_publish", &self.can_publish)
            .finish_non_exhaustive()
    }
}

/// O estado inteiro da voz para a tela (evento `voice-status` e comando
/// `voice_state`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "VoiceStatusDto"))]
pub struct VoiceStatusDto {
    /// `disabled`, `idle`, `outgoing`, `incoming`, `connecting`, `active` ou
    /// `ended`.
    pub phase: String,
    pub call: Option<VoiceCallDto>,
    pub mic_on: bool,
    /// AlvaIDs falando agora, a propria pessoa inclusa.
    pub speaking: Vec<String>,
    /// Codigo curto da ultima falha (`busy`, `not_friends`, `connect_failed`,
    /// `connection_lost`, ...).
    pub error: Option<String>,
    /// A voz precisa do escopo `voice`: a tela pede o consentimento.
    pub needs_scope: bool,
    /// Com `phase = "ended"`, por que acabou: o motivo do servidor
    /// (`hangup`, `declined`, `timeout`, `muted`, ...), `room_closed` quando a
    /// sala caiu antes do quadro de fim, ou `moved_elsewhere` quando a mesma
    /// conta entrou na ligacao em outro aparelho (a ligacao segue la).
    pub ended_reason: Option<String>,
}

/// Dispositivos de audio: o que existe e o que esta escolhido (pelo nome que
/// o sistema mostra; `None` e o padrao).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "VoiceDevicesDto"))]
pub struct VoiceDevicesDto {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub input: Option<String>,
    pub output: Option<String>,
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|s| !s.is_empty())
}

fn person(v: &Value) -> Option<VoicePersonDto> {
    let alva_id = text(v, "alva_id")?;
    Some(VoicePersonDto {
        alva_id,
        username: text(v, "username").unwrap_or_default(),
        avatar_url: text(v, "avatar_url"),
    })
}

impl VoiceCallDto {
    /// A ligacao como `POST /calls` e `GET /calls/active` a devolvem.
    pub fn from_json(v: &Value) -> Option<Self> {
        Some(Self {
            id: text(v, "id")?,
            caller: person(v.get("caller")?)?,
            callee: v.get("callee").and_then(person),
            state: text(v, "state").unwrap_or_default(),
            origin: text(v, "origin").unwrap_or_default(),
            created_at: text(v, "created_at").unwrap_or_default(),
            expires_at: text(v, "expires_at"),
            answered_at: text(v, "answered_at"),
            ended_at: text(v, "ended_at"),
            ended_reason: text(v, "ended_reason"),
        })
    }

    /// A ligacao como o quadro `voice_call_ringing` a traz: so quem liga.
    pub fn from_ringing_frame(v: &Value) -> Option<Self> {
        Some(Self {
            id: text(v, "call_id")?,
            caller: person(v.get("caller")?)?,
            callee: None,
            state: "ringing".into(),
            origin: text(v, "origin").unwrap_or_else(|| "manual".into()),
            created_at: text(v, "created_at").unwrap_or_default(),
            expires_at: text(v, "expires_at"),
            answered_at: None,
            ended_at: None,
            ended_reason: None,
        })
    }
}

impl VoiceJoinDto {
    pub fn from_json(v: &Value) -> Option<Self> {
        Some(Self {
            url: text(v, "url")?,
            token: text(v, "token")?,
            room: text(v, "room").unwrap_or_default(),
            can_publish: v
                .get("can_publish")
                .and_then(Value::as_bool)
                .unwrap_or(true),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_join_never_shows_its_credential_in_debug() {
        let join = VoiceJoinDto {
            url: "wss://voz.exemplo.test".into(),
            token: "segredo-do-token".into(),
            room: "call:1".into(),
            can_publish: true,
        };
        let shown = format!("{join:?}");
        assert!(!shown.contains("segredo"));
        assert!(!shown.contains("voz.exemplo"));
    }

    #[test]
    fn a_call_is_read_from_the_server_shape() {
        let call = VoiceCallDto::from_json(&json!({
            "id": "c1",
            "caller": { "alva_id": "alva_a", "username": "ana", "avatar_url": "" },
            "callee": { "alva_id": "alva_b", "username": "beto", "avatar_url": "https://x/b.png" },
            "state": "ringing",
            "origin": "manual",
            "created_at": "2026-12-12T10:00:00Z",
            "answered_at": null,
            "ended_at": null,
            "ended_reason": null,
            "expires_at": "2026-12-12T10:00:30Z"
        }))
        .unwrap();
        assert_eq!(call.id, "c1");
        assert_eq!(call.caller.avatar_url, None);
        assert_eq!(call.callee.unwrap().username, "beto");
        assert_eq!(call.expires_at.as_deref(), Some("2026-12-12T10:00:30Z"));
    }

    #[test]
    fn a_ringing_frame_carries_only_the_caller() {
        let call = VoiceCallDto::from_ringing_frame(&json!({
            "call_id": "c1",
            "caller": { "alva_id": "alva_a", "username": "ana", "avatar_url": "https://x/a.png" },
            "created_at": "2026-12-12T10:00:00Z",
            "expires_at": "2026-12-12T10:00:30Z",
            "origin": "manual"
        }))
        .unwrap();
        assert_eq!(call.id, "c1");
        assert_eq!(call.state, "ringing");
        assert!(call.callee.is_none());
        assert!(VoiceCallDto::from_ringing_frame(&json!({ "call_id": "c1" })).is_none());
    }
}
