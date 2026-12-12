//! Cliente HTTP das rotas de parceiro da voz (`/api/partner/v1/voice/*`).
//! Nunca registra tokens, credenciais do LiveKit nem corpo de resposta.

use std::future::Future;
use std::pin::Pin;

use reqwest::Method;
use serde_json::{json, Value};

use crate::alvanista::client::Client;
use crate::realtime::{map_client_error, map_non_success};

use super::dto::{VoiceCallDto, VoiceJoinDto};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

const BASE: &str = "/api/partner/v1/voice";

fn enc(segment: &str) -> String {
    url::form_urlencoded::byte_serialize(segment.as_bytes()).collect()
}

/// O servidor respondeu 2xx mas num formato que nao e o combinado.
const BAD_SHAPE: &str = "invalid_voice_response";

pub trait VoiceApi: Send + Sync {
    /// Liga para `callee`. A entrada que o servidor devolve a quem liga e a
    /// do toque; o app pega outra, fresca, quando o outro lado atende
    /// (`active`), como o site.
    fn start<'a>(
        &'a self,
        callee: &'a str,
    ) -> BoxFuture<'a, Result<(VoiceCallDto, VoiceJoinDto), String>>;
    fn accept<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<VoiceJoinDto, String>>;
    fn decline<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), String>>;
    fn hangup<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), String>>;
    /// A ligacao em que a conta esta, com uma credencial nova quando ha uma.
    #[allow(clippy::type_complexity)]
    fn active(&self)
        -> BoxFuture<'_, Result<(Option<VoiceCallDto>, Option<VoiceJoinDto>), String>>;
    fn can_call<'a>(&'a self, other: &'a str) -> BoxFuture<'a, Result<bool, String>>;
    /// `auto_netplay`.
    fn prefs(&self) -> BoxFuture<'_, Result<bool, String>>;
    fn set_prefs(&self, auto_netplay: bool) -> BoxFuture<'_, Result<bool, String>>;
    fn report<'a>(
        &'a self,
        call_id: &'a str,
        reason: &'a str,
        description: &'a str,
    ) -> BoxFuture<'a, Result<(), String>>;
}

pub(crate) fn parse_start(v: &Value) -> Result<(VoiceCallDto, VoiceJoinDto), String> {
    let call = v.get("call").and_then(VoiceCallDto::from_json);
    let join = v.get("join").and_then(VoiceJoinDto::from_json);
    match (call, join) {
        (Some(c), Some(j)) => Ok((c, j)),
        _ => Err(BAD_SHAPE.to_owned()),
    }
}

pub(crate) fn parse_accept(v: &Value) -> Result<VoiceJoinDto, String> {
    v.get("join")
        .and_then(VoiceJoinDto::from_json)
        .ok_or_else(|| BAD_SHAPE.to_owned())
}

#[allow(clippy::type_complexity)]
pub(crate) fn parse_active(
    v: &Value,
) -> Result<(Option<VoiceCallDto>, Option<VoiceJoinDto>), String> {
    match v.get("call") {
        None | Some(Value::Null) => Ok((None, None)),
        Some(c) => {
            let call = VoiceCallDto::from_json(c).ok_or_else(|| BAD_SHAPE.to_owned())?;
            let join = v.get("join").and_then(VoiceJoinDto::from_json);
            Ok((Some(call), join))
        }
    }
}

pub(crate) fn parse_flag(v: &Value, key: &str) -> Result<bool, String> {
    v.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| BAD_SHAPE.to_owned())
}

pub struct AlvanistaVoice {
    client: Client,
}

impl AlvanistaVoice {
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, String> {
        let (status, val) = self
            .client
            .authed_json(method, path, body)
            .await
            .map_err(map_client_error)?;
        if !(200..300).contains(&status) {
            return Err(map_non_success(status, &val));
        }
        Ok(val)
    }
}

impl VoiceApi for AlvanistaVoice {
    fn start<'a>(
        &'a self,
        callee: &'a str,
    ) -> BoxFuture<'a, Result<(VoiceCallDto, VoiceJoinDto), String>> {
        Box::pin(async move {
            let body = json!({ "callee_alva_id": callee });
            let val = self
                .send(Method::POST, &format!("{BASE}/calls"), Some(&body))
                .await?;
            parse_start(&val)
        })
    }

    fn accept<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<VoiceJoinDto, String>> {
        Box::pin(async move {
            let val = self
                .send(
                    Method::POST,
                    &format!("{BASE}/calls/{}/accept", enc(id)),
                    None,
                )
                .await?;
            parse_accept(&val)
        })
    }

    fn decline<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.send(
                Method::POST,
                &format!("{BASE}/calls/{}/decline", enc(id)),
                None,
            )
            .await
            .map(|_| ())
        })
    }

    fn hangup<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.send(
                Method::POST,
                &format!("{BASE}/calls/{}/hangup", enc(id)),
                None,
            )
            .await
            .map(|_| ())
        })
    }

    fn active(
        &self,
    ) -> BoxFuture<'_, Result<(Option<VoiceCallDto>, Option<VoiceJoinDto>), String>> {
        Box::pin(async move {
            let val = self
                .send(Method::GET, &format!("{BASE}/calls/active"), None)
                .await?;
            parse_active(&val)
        })
    }

    fn can_call<'a>(&'a self, other: &'a str) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            let val = self
                .send(
                    Method::GET,
                    &format!("{BASE}/calls/eligibility/{}", enc(other)),
                    None,
                )
                .await?;
            parse_flag(&val, "can_call")
        })
    }

    fn prefs(&self) -> BoxFuture<'_, Result<bool, String>> {
        Box::pin(async move {
            let val = self
                .send(Method::GET, &format!("{BASE}/preferences"), None)
                .await?;
            parse_flag(&val, "auto_netplay")
        })
    }

    fn set_prefs(&self, auto_netplay: bool) -> BoxFuture<'_, Result<bool, String>> {
        Box::pin(async move {
            let body = json!({ "auto_netplay": auto_netplay });
            let val = self
                .send(Method::PUT, &format!("{BASE}/preferences"), Some(&body))
                .await?;
            parse_flag(&val, "auto_netplay")
        })
    }

    fn report<'a>(
        &'a self,
        call_id: &'a str,
        reason: &'a str,
        description: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let body = json!({
                "call_id": call_id,
                "reason": reason,
                "description": description,
            });
            self.send(Method::POST, &format!("{BASE}/report"), Some(&body))
                .await
                .map(|_| ())
        })
    }
}

/// Sem conta conectada nenhuma rota responde: tudo vira `no_account`.
pub struct NoAccountVoice;

impl VoiceApi for NoAccountVoice {
    fn start<'a>(
        &'a self,
        _callee: &'a str,
    ) -> BoxFuture<'a, Result<(VoiceCallDto, VoiceJoinDto), String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn accept<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<VoiceJoinDto, String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn decline<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn hangup<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn active(
        &self,
    ) -> BoxFuture<'_, Result<(Option<VoiceCallDto>, Option<VoiceJoinDto>), String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn can_call<'a>(&'a self, _other: &'a str) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn prefs(&self) -> BoxFuture<'_, Result<bool, String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn set_prefs(&self, _auto_netplay: bool) -> BoxFuture<'_, Result<bool, String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn report<'a>(
        &'a self,
        _call_id: &'a str,
        _reason: &'a str,
        _description: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".into()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call_json(state: &str) -> Value {
        json!({
            "id": "c1",
            "caller": { "alva_id": "alva_a", "username": "ana", "avatar_url": "" },
            "callee": { "alva_id": "alva_b", "username": "beto", "avatar_url": "" },
            "state": state,
            "origin": "manual",
            "created_at": "2026-12-12T10:00:00Z",
            "answered_at": null,
            "ended_at": null,
            "ended_reason": null
        })
    }

    fn join_json() -> Value {
        json!({ "url": "wss://lk.test", "token": "t", "room": "call:c1", "can_publish": true })
    }

    #[test]
    fn start_needs_the_call_and_the_join() {
        let ok = json!({ "call": call_json("ringing"), "join": join_json() });
        assert!(parse_start(&ok).is_ok());
        assert_eq!(
            parse_start(&json!({ "call": call_json("ringing") })),
            Err(BAD_SHAPE.to_owned())
        );
    }

    #[test]
    fn accept_reads_the_join() {
        assert!(parse_accept(&json!({ "join": join_json() })).is_ok());
        assert!(parse_accept(&json!({})).is_err());
    }

    #[test]
    fn active_has_three_shapes() {
        assert_eq!(parse_active(&json!({ "call": null })), Ok((None, None)));
        let (c, j) =
            parse_active(&json!({ "call": call_json("active"), "join": join_json() })).unwrap();
        assert_eq!(c.unwrap().id, "c1");
        assert!(j.is_some());
        // O chamado que ainda toca nao recebe credencial.
        let (c, j) = parse_active(&json!({ "call": call_json("ringing"), "join": null })).unwrap();
        assert!(c.is_some());
        assert!(j.is_none());
    }

    #[test]
    fn flags_are_read_by_name() {
        assert_eq!(
            parse_flag(&json!({ "can_call": true }), "can_call"),
            Ok(true)
        );
        assert!(parse_flag(&json!({}), "auto_netplay").is_err());
    }
}
