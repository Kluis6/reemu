//! Cliente HTTP da sinalização de netplay sobre [`crate::alvanista::client::Client`].
//!
//! Executa as chamadas de ciclo de vida da sessão (`/api/partner/v1/netplay/*`)
//! na ordem exigida pelo servidor (criar, preparar com o relay, publicar
//! impressão digital e candidatos, convidar; no convidado, preparar e aceitar).
//! Erros de transporte ou status fora de 2xx passam por [`crate::realtime`] para
//! virar os mesmos códigos amigáveis que a interface já trata. Nenhum corpo de
//! resposta vai para log, e [`RelayCredentials`] redige usuário e senha em
//! `Debug`.

use std::future::Future;
use std::pin::Pin;

use emu_session::RelayCredentials;
use reqwest::Method;
use serde_json::{json, Value};

use crate::alvanista::client::Client;
use crate::realtime::{map_client_error, map_non_success};

use super::dto::NetplayPeerDto;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Resposta de `POST /api/partner/v1/netplay/sessions`.
#[derive(Debug, Clone)]
pub struct Created {
    pub session_id: String,
    pub expires_at: String,
    pub game_id_known: bool,
    pub relay: Option<RelayCredentials>,
}

/// Resposta de `POST /api/partner/v1/netplay/sessions/:id/accept`.
#[derive(Debug, Clone)]
pub struct Accepted {
    pub host_fingerprint: String,
    pub host_candidates: Vec<String>,
    pub relay: Option<RelayCredentials>,
    pub host: NetplayPeerDto,
}

/// Corpo enviado pelo host na criação da sessão.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateBody {
    pub game_id: Option<String>,
    pub ra_game_id: u32,
    pub game_title: String,
    pub system: String,
    pub core_id: String,
    pub core_version: String,
    pub content_md5: String,
    pub rom_offer: bool,
    /// Partida marcada a que esta sessão pertence; só vai ao fio quando `Some`.
    pub party_id: Option<String>,
}

/// Abstração da sinalização para o `NetplayState` e testes futuros.
pub trait Signaling: Send + Sync {
    fn create<'a>(&'a self, body: &'a CreateBody) -> BoxFuture<'a, Result<Created, String>>;
    fn publish<'a>(
        &'a self,
        session_id: &'a str,
        fingerprint: &'a str,
        candidates: &'a [String],
    ) -> BoxFuture<'a, Result<(), String>>;
    fn invite<'a>(
        &'a self,
        session_id: &'a str,
        alva_id: &'a str,
    ) -> BoxFuture<'a, Result<(), String>>;
    fn accept<'a>(
        &'a self,
        session_id: &'a str,
        fingerprint: &'a str,
        candidates: &'a [String],
        has_content: bool,
    ) -> BoxFuture<'a, Result<Accepted, String>>;
    fn decline<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<(), String>>;
    fn connected<'a>(
        &'a self,
        session_id: &'a str,
        path: &'a str,
        rtt_ms: u32,
    ) -> BoxFuture<'a, Result<(), String>>;
    fn end<'a>(&'a self, session_id: &'a str, reason: &'a str)
        -> BoxFuture<'a, Result<(), String>>;
}

/// Implementação real sobre a sessão autenticada do parceiro Alvanista.
pub struct AlvanistaSignaling {
    client: Client,
}

impl AlvanistaSignaling {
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

impl Signaling for AlvanistaSignaling {
    fn create<'a>(&'a self, body: &'a CreateBody) -> BoxFuture<'a, Result<Created, String>> {
        Box::pin(async move {
            let mut payload = json!({
                "ra_game_id": body.ra_game_id,
                "game_title": body.game_title,
                "system": body.system,
                "core_id": body.core_id,
                "core_version": body.core_version,
                "content_md5": body.content_md5,
                "rom_offer": body.rom_offer,
            });
            if let Some(pid) = body.party_id.as_deref().filter(|s| !s.is_empty()) {
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("party_id".into(), Value::String(pid.to_owned()));
                }
            }
            if let Some(gid) = body
                .game_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("game_id".into(), Value::String(gid.to_owned()));
                }
            }
            let val = self
                .send(
                    Method::POST,
                    "/api/partner/v1/netplay/sessions",
                    Some(&payload),
                )
                .await?;
            let session_id =
                non_empty_str(&val, "session_id").ok_or_else(|| "failed".to_owned())?;
            let expires_at =
                non_empty_str(&val, "expires_at").ok_or_else(|| "failed".to_owned())?;
            let game_id_known = non_empty_str(&val, "game_id").is_some();
            let relay = val.get("relay").and_then(relay_from_json);
            Ok(Created {
                session_id,
                expires_at,
                game_id_known,
                relay,
            })
        })
    }

    fn publish<'a>(
        &'a self,
        session_id: &'a str,
        fingerprint: &'a str,
        candidates: &'a [String],
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let path = format!("/api/partner/v1/netplay/sessions/{session_id}/candidates");
            let payload = json!({
                "cert_fingerprint": fingerprint,
                "candidates": candidates,
            });
            let _ = self.send(Method::POST, &path, Some(&payload)).await?;
            Ok(())
        })
    }

    fn invite<'a>(
        &'a self,
        session_id: &'a str,
        alva_id: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let path = format!("/api/partner/v1/netplay/sessions/{session_id}/invite");
            let payload = json!({ "alva_id": alva_id });
            let _ = self.send(Method::POST, &path, Some(&payload)).await?;
            Ok(())
        })
    }

    fn accept<'a>(
        &'a self,
        session_id: &'a str,
        fingerprint: &'a str,
        candidates: &'a [String],
        has_content: bool,
    ) -> BoxFuture<'a, Result<Accepted, String>> {
        Box::pin(async move {
            let path = format!("/api/partner/v1/netplay/sessions/{session_id}/accept");
            let payload = json!({
                "cert_fingerprint": fingerprint,
                "candidates": candidates,
                "has_content": has_content,
            });
            let val = self.send(Method::POST, &path, Some(&payload)).await?;
            let host_obj = val.get("host").ok_or_else(|| "failed".to_owned())?;
            let host = peer_from_json(host_obj).ok_or_else(|| "failed".to_owned())?;
            let host_fingerprint =
                non_empty_str(host_obj, "cert_fingerprint").ok_or_else(|| "failed".to_owned())?;
            let host_candidates = host_obj
                .get("candidates")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect::<Vec<_>>()
                })
                .ok_or_else(|| "failed".to_owned())?;
            let relay = val.get("relay").and_then(relay_from_json);
            Ok(Accepted {
                host_fingerprint,
                host_candidates,
                relay,
                host,
            })
        })
    }

    fn decline<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let path = format!("/api/partner/v1/netplay/sessions/{session_id}/decline");
            let _ = self.send(Method::POST, &path, Some(&json!({}))).await?;
            Ok(())
        })
    }

    fn connected<'a>(
        &'a self,
        session_id: &'a str,
        path_kind: &'a str,
        rtt_ms: u32,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let path = format!("/api/partner/v1/netplay/sessions/{session_id}/connected");
            let payload = json!({
                "path": path_kind,
                "rtt_ms": rtt_ms,
            });
            let _ = self.send(Method::POST, &path, Some(&payload)).await?;
            Ok(())
        })
    }

    fn end<'a>(
        &'a self,
        session_id: &'a str,
        reason: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let path = format!("/api/partner/v1/netplay/sessions/{session_id}/end");
            let payload = json!({ "reason": reason });
            let _ = self.send(Method::POST, &path, Some(&payload)).await?;
            Ok(())
        })
    }
}

fn non_empty_str(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Extrai [`RelayCredentials`] de um objeto `{urls, username, credential}`;
/// devolve `None` para `null`, campos ausentes ou `urls` vazio.
pub fn relay_from_json(v: &Value) -> Option<RelayCredentials> {
    if v.is_null() {
        return None;
    }
    serde_json::from_value::<RelayCredentials>(v.clone())
        .ok()
        .filter(|r| !r.urls.is_empty() && !r.username.is_empty() && !r.credential.is_empty())
}

/// Extrai [`NetplayPeerDto`] de um bloco `host` ou `guest` do servidor.
pub fn peer_from_json(v: &Value) -> Option<NetplayPeerDto> {
    Some(NetplayPeerDto {
        alva_id: non_empty_str(v, "alva_id")?,
        username: v
            .get("username")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        avatar_url: non_empty_str(v, "avatar_url"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alvanista::store::{test_support::*, Tokens};
    use std::sync::{Arc, Mutex};
    use wiremock::matchers::any;
    use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

    struct FnResponder<F>(F);

    impl<F> Respond for FnResponder<F>
    where
        F: Fn(&Request) -> (u16, Value) + Send + Sync + 'static,
    {
        fn respond(&self, request: &Request) -> ResponseTemplate {
            let (status, body) = (self.0)(request);
            if status == 204 {
                ResponseTemplate::new(204)
            } else {
                ResponseTemplate::new(status).set_body_json(body)
            }
        }
    }

    async fn fake_api<F>(handler: F) -> (MockServer, Client)
    where
        F: Fn(&Request) -> (u16, Value) + Send + Sync + 'static,
    {
        let server = MockServer::start().await;
        Mock::given(any())
            .respond_with(FnResponder(handler))
            .mount(&server)
            .await;
        let (store, _) = store_with(MemSecrets::default()).await;
        let tok = Tokens {
            access_token: "alp_test".into(),
            refresh_token: "alr_test".into(),
        };
        store
            .start_session(&tok, &["profile:read", "netplay"])
            .await
            .unwrap();
        let client = Client::with_api(server.uri(), store);
        (server, client)
    }

    fn sample_body() -> CreateBody {
        CreateBody {
            game_id: None,
            ra_game_id: 228,
            game_title: "Super Metroid".into(),
            system: "snes".into(),
            core_id: "snes9x".into(),
            core_version: "1.63".into(),
            content_md5: "0123456789abcdef0123456789abcdef".into(),
            rom_offer: false,
            party_id: None,
        }
    }

    fn sample_created() -> Created {
        Created {
            session_id: "s1".into(),
            expires_at: "2026-12-07T12:10:00Z".into(),
            game_id_known: false,
            relay: None,
        }
    }

    #[tokio::test]
    async fn create_sends_the_body_and_reads_relay_and_game_id() {
        let (srv, client) = fake_api(|req| match (req.method.as_str(), req.url.path()) {
            ("POST", "/api/partner/v1/netplay/sessions") => {
                let b: Value = serde_json::from_slice(&req.body).unwrap();
                assert_eq!(b["rom_offer"], false);
                assert_eq!(b["ra_game_id"], 228);
                assert_eq!(b["system"], "snes");
                assert!(b.get("cert_fingerprint").is_none());
                assert!(b.get("party_id").is_none());
                (
                    201,
                    json!({
                        "session_id": "s1",
                        "expires_at": "2026-12-07T12:10:00Z",
                        "game_id": null,
                        "relay": {
                            "urls": [
                                "turn:turn.cloudflare.com:3478?transport=udp",
                                "turn:turn.cloudflare.com:443?transport=udp"
                            ],
                            "username": "u",
                            "credential": "c",
                            "ttl": 7200
                        }
                    }),
                )
            }
            _ => (404, json!({})),
        })
        .await;
        let s = AlvanistaSignaling::new(client);
        let c = s.create(&sample_body()).await.unwrap();
        assert_eq!(c.session_id, "s1");
        assert!(!c.game_id_known);
        assert_eq!(c.relay.as_ref().unwrap().urls.len(), 2);
        drop(srv);
    }

    #[tokio::test]
    async fn create_forwards_party_id_when_set() {
        let (srv, client) = fake_api(|req| match (req.method.as_str(), req.url.path()) {
            ("POST", "/api/partner/v1/netplay/sessions") => {
                let b: Value = serde_json::from_slice(&req.body).unwrap();
                assert_eq!(b["party_id"], "p1");
                (
                    201,
                    json!({
                        "session_id": "s3",
                        "expires_at": "2026-12-07T12:10:00Z",
                        "game_id": null,
                        "relay": null
                    }),
                )
            }
            _ => (404, json!({})),
        })
        .await;
        let s = AlvanistaSignaling::new(client);
        let mut body = sample_body();
        body.party_id = Some("p1".into());
        let c = s.create(&body).await.unwrap();
        assert_eq!(c.session_id, "s3");
        drop(srv);
    }

    #[tokio::test]
    async fn create_forwards_rom_offer_when_enabled() {
        let (srv, client) = fake_api(|req| match (req.method.as_str(), req.url.path()) {
            ("POST", "/api/partner/v1/netplay/sessions") => {
                let b: Value = serde_json::from_slice(&req.body).unwrap();
                assert_eq!(b["rom_offer"], true);
                assert_eq!(b["game_id"], "11111111-1111-1111-1111-111111111111");
                (
                    201,
                    json!({
                        "session_id": "s2",
                        "expires_at": "2026-12-07T12:10:00Z",
                        "game_id": "11111111-1111-1111-1111-111111111111",
                        "relay": null
                    }),
                )
            }
            _ => (404, json!({})),
        })
        .await;
        let s = AlvanistaSignaling::new(client);
        let mut body = sample_body();
        body.game_id = Some("11111111-1111-1111-1111-111111111111".into());
        body.rom_offer = true;
        let c = s.create(&body).await.unwrap();
        assert_eq!(c.session_id, "s2");
        assert!(c.game_id_known);
        drop(srv);
    }

    #[tokio::test]
    async fn publish_invite_accept_decline_connected_end_hit_the_right_paths() {
        let log: Arc<Mutex<Vec<(String, String, Value)>>> = Arc::new(Mutex::new(Vec::new()));
        let log2 = log.clone();
        let (srv, client) = fake_api(move |req| {
            let body: Value = serde_json::from_slice(&req.body).unwrap_or(Value::Null);
            log2.lock().unwrap().push((
                req.method.as_str().to_owned(),
                req.url.path().to_owned(),
                body,
            ));
            if req.url.path().ends_with("/accept") {
                (
                    200,
                    json!({
                        "host": {
                            "alva_id": "alva_h",
                            "username": "toy",
                            "avatar_url": null,
                            "cert_fingerprint": "aa11",
                            "candidates": ["d6:[2001:db8::1]:53000"]
                        },
                        "relay": null
                    }),
                )
            } else {
                (204, Value::Null)
            }
        })
        .await;

        let s = AlvanistaSignaling::new(client);
        let cands = vec!["d4:203.0.113.5:53000".to_owned()];
        s.publish("s1", "ff00", &cands).await.unwrap();
        s.invite("s1", "alva_g").await.unwrap();
        let acc = s.accept("s1", "bb22", &cands, true).await.unwrap();
        assert_eq!(acc.host.alva_id, "alva_h");
        assert_eq!(acc.host_fingerprint, "aa11");
        assert_eq!(acc.host_candidates, vec!["d6:[2001:db8::1]:53000"]);
        s.decline("s1").await.unwrap();
        s.connected("s1", "direct6", 38).await.unwrap();
        s.end("s1", "host_left").await.unwrap();

        let calls = log.lock().unwrap().clone();
        assert_eq!(calls.len(), 6);
        assert_eq!(
            calls[0],
            (
                "POST".into(),
                "/api/partner/v1/netplay/sessions/s1/candidates".into(),
                json!({"cert_fingerprint": "ff00", "candidates": ["d4:203.0.113.5:53000"]})
            )
        );
        assert_eq!(
            calls[1],
            (
                "POST".into(),
                "/api/partner/v1/netplay/sessions/s1/invite".into(),
                json!({"alva_id": "alva_g"})
            )
        );
        assert_eq!(
            calls[2],
            (
                "POST".into(),
                "/api/partner/v1/netplay/sessions/s1/accept".into(),
                json!({"cert_fingerprint": "bb22", "candidates": ["d4:203.0.113.5:53000"], "has_content": true})
            )
        );
        assert_eq!(
            calls[3].1,
            "/api/partner/v1/netplay/sessions/s1/decline".to_owned()
        );
        assert_eq!(
            calls[4],
            (
                "POST".into(),
                "/api/partner/v1/netplay/sessions/s1/connected".into(),
                json!({"path": "direct6", "rtt_ms": 38})
            )
        );
        assert_eq!(
            calls[5],
            (
                "POST".into(),
                "/api/partner/v1/netplay/sessions/s1/end".into(),
                json!({"reason": "host_left"})
            )
        );
        drop(srv);
    }

    #[tokio::test]
    async fn server_errors_become_ui_codes() {
        for (status, body, want) in [
            (
                422,
                json!({"error": {"code": "invitee_busy"}}),
                "invitee_busy",
            ),
            (410, json!({"error": {"code": "expired"}}), "expired"),
            (
                403,
                json!({"error": {"code": "not_friends"}}),
                "not_friends",
            ),
            (
                404,
                json!({"error": {"code": "netplay_not_found"}}),
                "netplay_not_found",
            ),
            (
                429,
                json!({"error": {"code": "rate_limited"}}),
                "rate_limited",
            ),
            (
                503,
                json!({"error": {"code": "netplay_unavailable"}}),
                "netplay_unavailable",
            ),
            (401, json!({"error": "invalid_grant"}), "no_account"),
        ] {
            let (srv, client) = fake_api(move |_| (status, body.clone())).await;
            let s = AlvanistaSignaling::new(client);
            let err = s.invite("s1", "alva_g").await.unwrap_err();
            assert_eq!(err, want, "status {status} want {want}");
            drop(srv);
        }
    }

    #[test]
    fn relay_from_json_tolerates_null_and_missing() {
        assert!(relay_from_json(&json!(null)).is_none());
        assert!(relay_from_json(&json!({"username": "u"})).is_none());
        assert!(
            relay_from_json(&json!({"urls": [], "username": "u", "credential": "c"})).is_none()
        );
    }

    #[test]
    fn debug_of_created_never_prints_the_credential() {
        let c = Created {
            relay: Some(RelayCredentials {
                urls: vec![],
                username: "u-secret".into(),
                credential: "c-secret".into(),
            }),
            ..sample_created()
        };
        let s = format!("{c:?}");
        assert!(!s.contains("u-secret") && !s.contains("c-secret"));
    }
}
