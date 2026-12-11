//! Cliente HTTP das partidas marcadas (`/api/partner/v1/parties`) sobre
//! [`crate::alvanista::client::Client`]. Erros passam por [`crate::realtime`]
//! e sobem como o código do servidor. Nenhum corpo de resposta vai para log.

use std::future::Future;
use std::pin::Pin;

use reqwest::Method;
use serde_json::{json, Map, Value};

use crate::alvanista::client::Client;
use crate::realtime::{map_client_error, map_non_success};

use super::dto::{party_from_json, PartyDto, PartyListDto};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

const BASE: &str = "/api/partner/v1/parties";

/// Corpo de `POST /parties`. `starts_at: None` vira `"now"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartyCreateBody {
    pub game_id: Option<String>,
    pub ra_game_id: Option<u32>,
    pub game_title: String,
    pub system: String,
    pub content_md5: String,
    pub starts_at: Option<String>,
    pub invitee_alva_id: Option<String>,
    pub note: Option<String>,
}

impl PartyCreateBody {
    fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("game_title".into(), json!(self.game_title));
        m.insert("system".into(), json!(self.system));
        m.insert("content_md5".into(), json!(self.content_md5));
        m.insert(
            "starts_at".into(),
            json!(self.starts_at.as_deref().unwrap_or("now")),
        );
        if let Some(g) = self.game_id.as_deref().filter(|s| !s.trim().is_empty()) {
            m.insert("game_id".into(), json!(g.trim()));
        }
        if let Some(r) = self.ra_game_id {
            m.insert("ra_game_id".into(), json!(r));
        }
        if let Some(i) = self.invitee_alva_id.as_deref().filter(|s| !s.is_empty()) {
            m.insert("invitee_alva_id".into(), json!(i));
        }
        if let Some(n) = self.note.as_deref() {
            m.insert("note".into(), json!(n));
        }
        Value::Object(m)
    }
}

/// Abstração da API de partidas para o estado do pai e testes.
pub trait PartiesApi: Send + Sync {
    fn list(&self) -> BoxFuture<'_, Result<PartyListDto, String>>;
    fn board(&self, limit: u32) -> BoxFuture<'_, Result<Vec<PartyDto>, String>>;
    fn create<'a>(&'a self, body: &'a PartyCreateBody) -> BoxFuture<'a, Result<PartyDto, String>>;
    fn get<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<PartyDto, String>>;
    fn reschedule<'a>(
        &'a self,
        id: &'a str,
        starts_at: Option<&'a str>,
        note: Option<&'a str>,
    ) -> BoxFuture<'a, Result<PartyDto, String>>;
    fn cancel<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), String>>;
    fn accept_invite<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), String>>;
    fn decline_invite<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), String>>;
    /// Devolve o `status` da resposta: `requested` ou `confirmed`.
    fn join<'a>(
        &'a self,
        id: &'a str,
        note: Option<&'a str>,
    ) -> BoxFuture<'a, Result<String, String>>;
    fn leave<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), String>>;
    fn accept_request<'a>(
        &'a self,
        id: &'a str,
        alva_id: &'a str,
    ) -> BoxFuture<'a, Result<(), String>>;
    fn decline_request<'a>(
        &'a self,
        id: &'a str,
        alva_id: &'a str,
    ) -> BoxFuture<'a, Result<(), String>>;
}

/// Implementação real sobre a sessão autenticada do parceiro Alvanista.
pub struct AlvanistaParties {
    client: Client,
}

impl AlvanistaParties {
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

    async fn party(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<PartyDto, String> {
        let val = self.send(method, path, body).await?;
        party_from_json(&val).ok_or_else(|| "failed".to_owned())
    }

    async fn unit(&self, method: Method, path: &str) -> Result<(), String> {
        self.send(method, path, Some(&json!({}))).await.map(|_| ())
    }
}

fn parties_from(v: Option<&Value>) -> Vec<PartyDto> {
    v.and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(party_from_json).collect())
        .unwrap_or_default()
}

impl PartiesApi for AlvanistaParties {
    fn list(&self) -> BoxFuture<'_, Result<PartyListDto, String>> {
        Box::pin(async move {
            let val = self.send(Method::GET, BASE, None).await?;
            Ok(PartyListDto {
                hosting: parties_from(val.get("hosting")),
                member: parties_from(val.get("member")),
                invites: parties_from(val.get("invites")),
                requests: parties_from(val.get("requests")),
                closed: parties_from(val.get("closed")),
            })
        })
    }

    fn board(&self, limit: u32) -> BoxFuture<'_, Result<Vec<PartyDto>, String>> {
        Box::pin(async move {
            let path = format!("{BASE}/board?limit={limit}");
            let val = self.send(Method::GET, &path, None).await?;
            Ok(parties_from(val.get("items").or(Some(&val))))
        })
    }

    fn create<'a>(&'a self, body: &'a PartyCreateBody) -> BoxFuture<'a, Result<PartyDto, String>> {
        Box::pin(async move { self.party(Method::POST, BASE, Some(&body.to_json())).await })
    }

    fn get<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<PartyDto, String>> {
        Box::pin(async move { self.party(Method::GET, &format!("{BASE}/{id}"), None).await })
    }

    fn reschedule<'a>(
        &'a self,
        id: &'a str,
        starts_at: Option<&'a str>,
        note: Option<&'a str>,
    ) -> BoxFuture<'a, Result<PartyDto, String>> {
        Box::pin(async move {
            let mut m = Map::new();
            if let Some(s) = starts_at {
                m.insert("starts_at".into(), json!(s));
            }
            if let Some(n) = note {
                m.insert("note".into(), json!(n));
            }
            self.party(
                Method::PATCH,
                &format!("{BASE}/{id}"),
                Some(&Value::Object(m)),
            )
            .await
        })
    }

    fn cancel<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.unit(Method::POST, &format!("{BASE}/{id}/cancel"))
                .await
        })
    }

    fn accept_invite<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.unit(Method::POST, &format!("{BASE}/{id}/invites/accept"))
                .await
        })
    }

    fn decline_invite<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.unit(Method::POST, &format!("{BASE}/{id}/invites/decline"))
                .await
        })
    }

    fn join<'a>(
        &'a self,
        id: &'a str,
        note: Option<&'a str>,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let payload = match note {
                Some(n) => json!({ "note": n }),
                None => json!({}),
            };
            let val = self
                .send(Method::POST, &format!("{BASE}/{id}/join"), Some(&payload))
                .await?;
            val.get("status")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| "failed".to_owned())
        })
    }

    fn leave<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.send(Method::DELETE, &format!("{BASE}/{id}/join"), None)
                .await
                .map(|_| ())
        })
    }

    fn accept_request<'a>(
        &'a self,
        id: &'a str,
        alva_id: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.unit(
                Method::POST,
                &format!("{BASE}/{id}/members/{alva_id}/accept"),
            )
            .await
        })
    }

    fn decline_request<'a>(
        &'a self,
        id: &'a str,
        alva_id: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.unit(
                Method::POST,
                &format!("{BASE}/{id}/members/{alva_id}/decline"),
            )
            .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alvanista::store::{test_support::*, Tokens};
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

    fn party_json(id: &str) -> Value {
        json!({
            "id": id,
            "post_id": "post1",
            "status": "open",
            "starts_at": "2026-12-20T20:00:00Z",
            "note": "bora",
            "host_alva_id": "alva_h",
            "max_players": 2,
            "confirmed_count": 2,
            "pending_requests": 1,
            "venue": "reemu",
            "viewer_membership": {"role": "host", "status": "confirmed"},
            "can_play": true,
            "rate_until": "2026-12-20T20:30:00Z",
            "game": {
                "game_id": "g1",
                "title": "Super Metroid",
                "cover_url": "https://x/c.png",
                "system": "snes",
                "platform_id": 19,
                "rom_md5": "0123456789abcdef0123456789abcdef",
                "ra_game_id": 228
            },
            "members": [
                {"alva_id": "alva_h", "username": "host", "avatar_url": null, "role": "host", "status": "confirmed", "present_at": null},
                {"alva_id": "alva_g", "username": "guest", "avatar_url": "https://x/a.png", "role": "guest", "status": "invited", "present_at": "2026-12-20T20:01:00Z"}
            ]
        })
    }

    fn sample_body() -> PartyCreateBody {
        PartyCreateBody {
            game_id: Some("g1".into()),
            ra_game_id: Some(228),
            game_title: "Super Metroid".into(),
            system: "snes".into(),
            content_md5: "0123456789abcdef0123456789abcdef".into(),
            starts_at: None,
            invitee_alva_id: Some("alva_g".into()),
            note: None,
        }
    }

    #[tokio::test]
    async fn create_sends_the_body_and_parses_the_party() {
        let (srv, client) = fake_api(|req| match (req.method.as_str(), req.url.path()) {
            ("POST", "/api/partner/v1/parties") => {
                let b: Value = serde_json::from_slice(&req.body).unwrap();
                assert_eq!(b["starts_at"], "now");
                assert_eq!(b["content_md5"], "0123456789abcdef0123456789abcdef");
                assert_eq!(b["invitee_alva_id"], "alva_g");
                assert_eq!(b["game_id"], "g1");
                assert_eq!(b["ra_game_id"], 228);
                assert!(b.get("note").is_none());
                (201, party_json("p1"))
            }
            _ => (404, json!({})),
        })
        .await;
        let api = AlvanistaParties::new(client);
        let p = api.create(&sample_body()).await.unwrap();
        assert_eq!(p.id, "p1");
        assert_eq!(p.post_id, "post1");
        assert_eq!(p.status, "open");
        assert_eq!(p.note.as_deref(), Some("bora"));
        assert_eq!(p.host_alva_id, "alva_h");
        assert_eq!(
            (p.max_players, p.confirmed_count, p.pending_requests),
            (2, 2, 1)
        );
        assert_eq!(p.venue, "reemu");
        assert_eq!(p.viewer_role.as_deref(), Some("host"));
        assert_eq!(p.viewer_status.as_deref(), Some("confirmed"));
        assert!(p.can_play);
        assert_eq!(p.rate_until.as_deref(), Some("2026-12-20T20:30:00Z"));
        assert_eq!(p.game.system, "snes");
        assert_eq!(p.game.platform_id, 19);
        assert_eq!(p.game.ra_game_id, Some(228));
        assert_eq!(p.members.len(), 2);
        assert_eq!(
            p.members[1].present_at.as_deref(),
            Some("2026-12-20T20:01:00Z")
        );
        assert_eq!(p.rom_id, None);
        drop(srv);
    }

    #[tokio::test]
    async fn list_splits_the_five_buckets() {
        let (srv, client) = fake_api(|req| match (req.method.as_str(), req.url.path()) {
            ("GET", "/api/partner/v1/parties") => (
                200,
                json!({
                    "hosting": [party_json("a")],
                    "member": [party_json("b"), party_json("c")],
                    "invites": [],
                    "requests": [party_json("d")],
                    "closed": [party_json("e")]
                }),
            ),
            _ => (404, json!({})),
        })
        .await;
        let l = AlvanistaParties::new(client).list().await.unwrap();
        assert_eq!(l.hosting.len(), 1);
        assert_eq!(l.member.len(), 2);
        assert!(l.invites.is_empty());
        assert_eq!(l.requests[0].id, "d");
        assert_eq!(l.closed[0].id, "e");
        drop(srv);
    }

    #[tokio::test]
    async fn board_passes_the_limit() {
        let (srv, client) = fake_api(|req| match (req.method.as_str(), req.url.path()) {
            ("GET", "/api/partner/v1/parties/board") => {
                assert_eq!(req.url.query(), Some("limit=7"));
                (200, json!({"items": [party_json("a")]}))
            }
            _ => (404, json!({})),
        })
        .await;
        let b = AlvanistaParties::new(client).board(7).await.unwrap();
        assert_eq!(b.len(), 1);
        drop(srv);
    }

    #[tokio::test]
    async fn join_returns_the_status_word() {
        let (srv, client) = fake_api(|req| match (req.method.as_str(), req.url.path()) {
            ("POST", "/api/partner/v1/parties/open/join") => (201, json!({"status": "requested"})),
            ("POST", "/api/partner/v1/parties/invited/join") => {
                (200, json!({"status": "confirmed"}))
            }
            _ => (404, json!({})),
        })
        .await;
        let api = AlvanistaParties::new(client);
        assert_eq!(api.join("open", Some("oi")).await.unwrap(), "requested");
        assert_eq!(api.join("invited", None).await.unwrap(), "confirmed");
        drop(srv);
    }

    #[tokio::test]
    async fn reschedule_patches_only_what_was_given() {
        let (srv, client) = fake_api(|req| match (req.method.as_str(), req.url.path()) {
            ("PATCH", "/api/partner/v1/parties/p1") => {
                let b: Value = serde_json::from_slice(&req.body).unwrap();
                assert_eq!(b, json!({"note": "x"}));
                (200, party_json("p1"))
            }
            _ => (404, json!({})),
        })
        .await;
        let p = AlvanistaParties::new(client)
            .reschedule("p1", None, Some("x"))
            .await
            .unwrap();
        assert_eq!(p.id, "p1");
        drop(srv);
    }

    #[tokio::test]
    async fn unit_routes_hit_the_expected_paths() {
        let (srv, client) = fake_api(|req| match (req.method.as_str(), req.url.path()) {
            ("POST", "/api/partner/v1/parties/p1/cancel")
            | ("POST", "/api/partner/v1/parties/p1/invites/accept")
            | ("POST", "/api/partner/v1/parties/p1/invites/decline")
            | ("DELETE", "/api/partner/v1/parties/p1/join")
            | ("POST", "/api/partner/v1/parties/p1/members/alva_g/accept")
            | ("POST", "/api/partner/v1/parties/p1/members/alva_g/decline") => {
                (200, json!({"ok": true}))
            }
            _ => (404, json!({"error": {"code": "wrong_route"}})),
        })
        .await;
        let api = AlvanistaParties::new(client);
        api.cancel("p1").await.unwrap();
        api.accept_invite("p1").await.unwrap();
        api.decline_invite("p1").await.unwrap();
        api.leave("p1").await.unwrap();
        api.accept_request("p1", "alva_g").await.unwrap();
        api.decline_request("p1", "alva_g").await.unwrap();
        drop(srv);
    }

    #[tokio::test]
    async fn server_errors_become_codes() {
        let (srv, client) = fake_api(|req| match req.url.path() {
            "/api/partner/v1/parties/a" => (422, json!({"error": {"code": "game_unresolved"}})),
            "/api/partner/v1/parties/b" => (403, json!({"error": {"code": "not_friend"}})),
            "/api/partner/v1/parties/c" => (404, json!({"error": {"code": "party_not_found"}})),
            "/api/partner/v1/parties/d" => (409, json!({"error": {"code": "party_mismatch"}})),
            "/api/partner/v1/parties/e" => (
                403,
                json!({"error": "account_muted", "muted_until": "2026-12-20T00:00:00Z", "message": "m"}),
            ),
            _ => (404, json!({})),
        })
        .await;
        let api = AlvanistaParties::new(client);
        assert_eq!(api.get("a").await.unwrap_err(), "game_unresolved");
        assert_eq!(api.get("b").await.unwrap_err(), "not_friend");
        assert_eq!(api.get("c").await.unwrap_err(), "party_not_found");
        assert_eq!(api.get("d").await.unwrap_err(), "party_mismatch");
        assert_eq!(api.get("e").await.unwrap_err(), "account_muted");
        drop(srv);
    }
}
