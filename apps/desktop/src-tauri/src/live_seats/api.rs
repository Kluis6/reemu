//! Cliente HTTP das rotas de parceiro de assentos da live (`/api/partner/v1/live/*`)
//! e cliente WHEP para reproducao do video pelo convidado no ReEmu sem afrouxar a CSP
//! do WebView2. Nunca registra tokens, senhas TURN nem texto SDP em logs.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use reqwest::Method;
use serde_json::{json, Map, Value};

use crate::alvanista::client::Client;
use crate::realtime::{map_client_error, map_non_success};

use super::dto::{ReadyAnswer, TurnCredentials, WatchJoinInfo};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

const BASE: &str = "/api/partner/v1/live";
const WHEP_TIMEOUT: Duration = Duration::from_secs(12);

fn enc(segment: &str) -> String {
    url::form_urlencoded::byte_serialize(segment.as_bytes()).collect()
}

#[derive(Debug, Clone, Default)]
pub struct SeatSettingsPatch {
    pub requests_open: Option<bool>,
    pub supported: Option<bool>,
    pub ports: Option<u8>,
}

impl SeatSettingsPatch {
    fn to_json(&self) -> Value {
        let mut m = Map::new();
        if let Some(open) = self.requests_open {
            m.insert("requests_open".into(), json!(open));
        }
        if let Some(sup) = self.supported {
            m.insert("supported".into(), json!(sup));
        }
        if let Some(ports) = self.ports {
            m.insert("ports".into(), json!(ports));
        }
        Value::Object(m)
    }
}

pub trait LiveSeatsApi: Send + Sync {
    // --- Host ---
    fn host_seats(&self) -> BoxFuture<'_, Result<Value, String>>;
    fn set_settings<'a>(
        &'a self,
        patch: &'a SeatSettingsPatch,
    ) -> BoxFuture<'a, Result<Value, String>>;
    fn accept<'a>(
        &'a self,
        request_id: &'a str,
        port: Option<u8>,
    ) -> BoxFuture<'a, Result<Value, String>>;
    fn decline<'a>(&'a self, request_id: &'a str) -> BoxFuture<'a, Result<(), String>>;
    fn block<'a>(&'a self, request_id: &'a str) -> BoxFuture<'a, Result<(), String>>;
    fn ready<'a>(&'a self, seat_id: &'a str) -> BoxFuture<'a, Result<ReadyAnswer, String>>;
    fn signal<'a>(
        &'a self,
        seat_id: &'a str,
        kind: &'a str,
        sdp: &'a str,
    ) -> BoxFuture<'a, Result<(), String>>;
    fn report_played<'a>(
        &'a self,
        seat_id: &'a str,
        played_seconds: u32,
    ) -> BoxFuture<'a, Result<(), String>>;
    fn host_close<'a>(
        &'a self,
        seat_id: &'a str,
        reason: &'a str,
        played_seconds: u32,
    ) -> BoxFuture<'a, Result<(), String>>;
    fn restore_control<'a>(&'a self, seat_id: &'a str) -> BoxFuture<'a, Result<(), String>>;
    fn leave_seat<'a>(&'a self, seat_id: &'a str) -> BoxFuture<'a, Result<(), String>>;

    // --- Guest (ReEmu) ---
    fn watch_state<'a>(&'a self, live_id: &'a str) -> BoxFuture<'a, Result<Value, String>>;
    fn watch_join<'a>(&'a self, live_id: &'a str) -> BoxFuture<'a, Result<WatchJoinInfo, String>>;
    fn watch_heartbeat<'a>(&'a self, live_id: &'a str) -> BoxFuture<'a, Result<(), String>>;
    fn watch_leave<'a>(&'a self, live_id: &'a str) -> BoxFuture<'a, Result<(), String>>;
    fn guest_seats<'a>(&'a self, live_id: &'a str) -> BoxFuture<'a, Result<Value, String>>;
    fn guest_request<'a>(
        &'a self,
        live_id: &'a str,
        mode: &'a str,
    ) -> BoxFuture<'a, Result<Value, String>>;
    fn guest_cancel<'a>(&'a self, live_id: &'a str) -> BoxFuture<'a, Result<(), String>>;
    fn guest_connect<'a>(
        &'a self,
        seat_id: &'a str,
    ) -> BoxFuture<'a, Result<TurnCredentials, String>>;
}

pub struct AlvanistaLiveSeats {
    client: Client,
}

impl AlvanistaLiveSeats {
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

impl LiveSeatsApi for AlvanistaLiveSeats {
    fn host_seats(&self) -> BoxFuture<'_, Result<Value, String>> {
        Box::pin(async move { self.send(Method::GET, &format!("{BASE}/seats"), None).await })
    }

    fn set_settings<'a>(
        &'a self,
        patch: &'a SeatSettingsPatch,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let body = patch.to_json();
            self.send(Method::PUT, &format!("{BASE}/seat-settings"), Some(&body))
                .await
        })
    }

    fn accept<'a>(
        &'a self,
        request_id: &'a str,
        port: Option<u8>,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let body = match port {
                Some(p) => json!({ "port": p }),
                None => json!({}),
            };
            self.send(
                Method::POST,
                &format!("{BASE}/seat-requests/{}/accept", enc(request_id)),
                Some(&body),
            )
            .await
        })
    }

    fn decline<'a>(&'a self, request_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let _ = self
                .send(
                    Method::POST,
                    &format!("{BASE}/seat-requests/{}/decline", enc(request_id)),
                    None,
                )
                .await?;
            Ok(())
        })
    }

    fn block<'a>(&'a self, request_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let _ = self
                .send(
                    Method::POST,
                    &format!("{BASE}/seat-requests/{}/block", enc(request_id)),
                    None,
                )
                .await?;
            Ok(())
        })
    }

    fn ready<'a>(&'a self, seat_id: &'a str) -> BoxFuture<'a, Result<ReadyAnswer, String>> {
        Box::pin(async move {
            let val = self
                .send(
                    Method::POST,
                    &format!("{BASE}/seats/{}/ready", enc(seat_id)),
                    None,
                )
                .await?;
            ReadyAnswer::from_json(&val).ok_or_else(|| "invalid_ready_response".to_owned())
        })
    }

    fn signal<'a>(
        &'a self,
        seat_id: &'a str,
        kind: &'a str,
        sdp: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let body = json!({ "kind": kind, "sdp": sdp });
            let _ = self
                .send(
                    Method::POST,
                    &format!("{BASE}/seats/{}/signal", enc(seat_id)),
                    Some(&body),
                )
                .await?;
            Ok(())
        })
    }

    fn report_played<'a>(
        &'a self,
        seat_id: &'a str,
        played_seconds: u32,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let body = json!({ "played_seconds": played_seconds });
            let _ = self
                .send(
                    Method::POST,
                    &format!("{BASE}/seats/{}/played", enc(seat_id)),
                    Some(&body),
                )
                .await?;
            Ok(())
        })
    }

    fn host_close<'a>(
        &'a self,
        seat_id: &'a str,
        reason: &'a str,
        played_seconds: u32,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let body = json!({ "reason": reason, "played_seconds": played_seconds });
            let _ = self
                .send(
                    Method::POST,
                    &format!("{BASE}/seats/{}/close", enc(seat_id)),
                    Some(&body),
                )
                .await?;
            Ok(())
        })
    }

    fn restore_control<'a>(&'a self, seat_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let _ = self
                .send(
                    Method::POST,
                    &format!("{BASE}/seats/{}/restore-control", enc(seat_id)),
                    None,
                )
                .await?;
            Ok(())
        })
    }

    fn leave_seat<'a>(&'a self, seat_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let _ = self
                .send(
                    Method::DELETE,
                    &format!("{BASE}/seats/{}", enc(seat_id)),
                    None,
                )
                .await?;
            Ok(())
        })
    }

    fn watch_state<'a>(&'a self, live_id: &'a str) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            self.send(Method::GET, &format!("{BASE}/watch/{}", enc(live_id)), None)
                .await
        })
    }

    fn watch_join<'a>(&'a self, live_id: &'a str) -> BoxFuture<'a, Result<WatchJoinInfo, String>> {
        Box::pin(async move {
            let val = self
                .send(
                    Method::POST,
                    &format!("{BASE}/watch/{}/join", enc(live_id)),
                    None,
                )
                .await?;
            WatchJoinInfo::from_json(&val).ok_or_else(|| "invalid_join_response".to_owned())
        })
    }

    fn watch_heartbeat<'a>(&'a self, live_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let _ = self
                .send(
                    Method::POST,
                    &format!("{BASE}/watch/{}/heartbeat", enc(live_id)),
                    None,
                )
                .await?;
            Ok(())
        })
    }

    fn watch_leave<'a>(&'a self, live_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let _ = self
                .send(
                    Method::DELETE,
                    &format!("{BASE}/watch/{}", enc(live_id)),
                    None,
                )
                .await?;
            Ok(())
        })
    }

    fn guest_seats<'a>(&'a self, live_id: &'a str) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            self.send(
                Method::GET,
                &format!("{BASE}/watch/{}/seats", enc(live_id)),
                None,
            )
            .await
        })
    }

    fn guest_request<'a>(
        &'a self,
        live_id: &'a str,
        mode: &'a str,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let body = json!({ "mode": mode });
            self.send(
                Method::POST,
                &format!("{BASE}/watch/{}/seat-requests", enc(live_id)),
                Some(&body),
            )
            .await
        })
    }

    fn guest_cancel<'a>(&'a self, live_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let _ = self
                .send(
                    Method::DELETE,
                    &format!("{BASE}/watch/{}/seat-requests", enc(live_id)),
                    None,
                )
                .await?;
            Ok(())
        })
    }

    fn guest_connect<'a>(
        &'a self,
        seat_id: &'a str,
    ) -> BoxFuture<'a, Result<TurnCredentials, String>> {
        Box::pin(async move {
            let val = self
                .send(
                    Method::POST,
                    &format!("{BASE}/seats/{}/connect", enc(seat_id)),
                    None,
                )
                .await?;
            TurnCredentials::from_json(&val).ok_or_else(|| "invalid_connect_response".to_owned())
        })
    }
}

pub struct NoAccountLiveSeats;

impl LiveSeatsApi for NoAccountLiveSeats {
    fn host_seats(&self) -> BoxFuture<'_, Result<Value, String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn set_settings<'a>(
        &'a self,
        _patch: &'a SeatSettingsPatch,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn accept<'a>(
        &'a self,
        _request_id: &'a str,
        _port: Option<u8>,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn decline<'a>(&'a self, _request_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn block<'a>(&'a self, _request_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn ready<'a>(&'a self, _seat_id: &'a str) -> BoxFuture<'a, Result<ReadyAnswer, String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn signal<'a>(
        &'a self,
        _seat_id: &'a str,
        _kind: &'a str,
        _sdp: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn report_played<'a>(
        &'a self,
        _seat_id: &'a str,
        _played_seconds: u32,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn host_close<'a>(
        &'a self,
        _seat_id: &'a str,
        _reason: &'a str,
        _played_seconds: u32,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn restore_control<'a>(&'a self, _seat_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn leave_seat<'a>(&'a self, _seat_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn watch_state<'a>(&'a self, _live_id: &'a str) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn watch_join<'a>(&'a self, _live_id: &'a str) -> BoxFuture<'a, Result<WatchJoinInfo, String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn watch_heartbeat<'a>(&'a self, _live_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn watch_leave<'a>(&'a self, _live_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn guest_seats<'a>(&'a self, _live_id: &'a str) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn guest_request<'a>(
        &'a self,
        _live_id: &'a str,
        _mode: &'a str,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn guest_cancel<'a>(&'a self, _live_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".into()) })
    }
    fn guest_connect<'a>(
        &'a self,
        _seat_id: &'a str,
    ) -> BoxFuture<'a, Result<TurnCredentials, String>> {
        Box::pin(async { Err("no_account".into()) })
    }
}

/// Realiza a troca SDP WHEP (RFC 9725) em Rust para o player `<video>` do convidado,
/// preservando a CSP estrita do WebView2 e mantendo o token Bearer fora do JS.
pub async fn whep_exchange(
    whep_url: &str,
    bearer_token: &str,
    offer_sdp: &str,
) -> Result<(String, Option<String>), String> {
    let base = url::Url::parse(whep_url).map_err(|_| "whep_invalid_url".to_owned())?;
    if !matches!(base.scheme(), "https" | "http") {
        return Err("whep_invalid_scheme".into());
    }
    let http = reqwest::Client::builder()
        .timeout(WHEP_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "whep_client_failed".to_owned())?;

    let resp = http
        .post(base.clone())
        .bearer_auth(bearer_token)
        .header(reqwest::header::CONTENT_TYPE, "application/sdp")
        .header(reqwest::header::ACCEPT, "application/sdp")
        .body(offer_sdp.to_owned())
        .send()
        .await
        .map_err(|_| "whep_network_error".to_owned())?;

    let status = resp.status();
    if status != reqwest::StatusCode::CREATED && !status.is_success() {
        return Err(format!("whep_http_{}", status.as_u16()));
    }
    let session_url = resp
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|loc| base.join(loc).ok())
        .filter(|u| u.origin() == base.origin())
        .map(|u| u.to_string());
    let answer_sdp = resp
        .text()
        .await
        .map_err(|_| "whep_body_error".to_owned())?;
    if answer_sdp.trim().is_empty() {
        return Err("whep_empty_answer".into());
    }
    Ok((answer_sdp, session_url))
}

pub async fn whep_delete(session_url: &str, bearer_token: &str) {
    let Ok(parsed) = url::Url::parse(session_url) else {
        return;
    };
    if !matches!(parsed.scheme(), "https" | "http") {
        return;
    }
    let Ok(http) = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        return;
    };
    let _ = http.delete(parsed).bearer_auth(bearer_token).send().await;
}
