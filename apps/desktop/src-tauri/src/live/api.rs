//! Cliente das quatro rotas de transmissão ao vivo do Alvanista (`allowance`, `start`,
//! `current` e `end`), pelas rotas de parceiro.
//!
//! O módulo só traduz: o que o servidor responde vira um tipo do ReEmu, e toda recusa
//! vira uma `Refusal` que a camada de sessão sabe mostrar. O que o ReEmu não reconhece
//! (um código novo, uma resposta 2xx ilegível, uma URL de ingestão fora da regra) vira
//! `Refusal::Unavailable`: na dúvida, a transmissão não começa.
//!
//! A credencial de envio e a URL do WHIP vivem só em `Secret`, que nunca se imprime, e
//! nada da resposta vai para o log.

use std::fmt;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;

use crate::alvanista::client::{partner_error_code, ClientError};
use crate::alvanista::Alvanista;

const ALLOWANCE_PATH: &str = "/api/partner/v1/live/allowance";
const START_PATH: &str = "/api/partner/v1/live/start";
const CURRENT_PATH: &str = "/api/partner/v1/live/current";
const END_PATH: &str = "/api/partner/v1/live/end";

/// Texto que não pode aparecer em log, erro nem mensagem: só `expose` entrega o conteúdo.
/// Não deriva `Debug`; o `Debug` e o `Display` escritos à mão não mostram nada.
pub(crate) struct Secret(String);

impl Secret {
    /// Guarda o texto; daqui em diante ele só sai por `expose`.
    pub(crate) fn new(value: String) -> Self {
        Self(value)
    }

    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<segredo>")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<segredo>")
    }
}

/// O que o plano da pessoa permite transmitir agora.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Allowance {
    pub enabled: bool,
    pub unlimited: bool,
    pub paused: bool,
    pub max_seconds: Option<u32>,
    pub daily_seconds_left: Option<u32>,
    pub daily_resets_at: Option<DateTime<Utc>>,
    pub budget_resets_at: Option<DateTime<Utc>>,
}

/// Para onde e com que credencial enviar a mídia. Sem `Debug`.
pub(crate) struct Ingest {
    pub url: Secret,
    pub token: Secret,
    pub token_expires_at: DateTime<Utc>,
}

/// Resposta do `start`. Sem `Debug`, porque carrega a ingestão.
pub(crate) struct StartAnswer {
    pub live_id: String,
    pub session_id: i64,
    pub post_id: String,
    pub state: LiveState,
    pub ingest: Ingest,
    /// Hora do servidor no cabeçalho HTTP `Date` da resposta, usada para medir
    /// quanto falta da credencial sem depender do relógio de parede local.
    pub server_now: Option<DateTime<Utc>>,
    pub max_seconds: Option<u32>,
    pub unlimited: bool,
    pub watch_url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum LiveState {
    Pending,
    Live,
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EndReason {
    Host,
    SessionEnded,
    TimeLimit,
    BudgetLimit,
    BitrateLimit,
    SignalLost,
    NeverStarted,
    NodeLost,
    Admin,
    Other,
}

impl EndReason {
    fn from_wire(s: &str) -> Self {
        match s {
            "host" => Self::Host,
            "session_ended" => Self::SessionEnded,
            "time_limit" => Self::TimeLimit,
            "budget_limit" => Self::BudgetLimit,
            "bitrate_limit" => Self::BitrateLimit,
            "signal_lost" => Self::SignalLost,
            "never_started" => Self::NeverStarted,
            "node_lost" => Self::NodeLost,
            "admin" => Self::Admin,
            _ => Self::Other,
        }
    }
}

/// A transmissão em andamento (ou recém encerrada) da pessoa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CurrentLive {
    pub live_id: String,
    pub state: LiveState,
    pub viewers: u32,
    pub max_seconds: Option<u32>,
    pub started_at: Option<DateTime<Utc>>,
    pub ends_at: Option<DateTime<Utc>>,
    pub end_reason: Option<EndReason>,
    pub watch_url: String,
}

/// Por que a transmissão não pôde seguir, já traduzido para o que o ReEmu sabe mostrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refusal {
    Unavailable,
    Paused,
    Billing,
    Tier,
    NoSession,
    VisibilityPrivate,
    BudgetExhausted { resets_at: Option<DateTime<Utc>> },
    DailyLimit { resets_at: Option<DateTime<Utc>> },
    Capacity,
    InvalidRequest,
    MissingScope,
    AuthEnded,
    Network,
}

fn parse_date(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

fn opt_date(s: Option<&str>) -> Option<DateTime<Utc>> {
    s.and_then(parse_date)
}

/// Traduz uma recusa do servidor (status e corpo) para uma `Refusal`.
/// Todo par que não está na tabela vira `Unavailable`.
pub(crate) fn refusal_from(status: u16, body: &Value) -> Refusal {
    let code = partner_error_code(body);
    let resets_at = || {
        opt_date(
            body.get("error")
                .and_then(|e| e.get("resets_at"))
                .and_then(Value::as_str),
        )
    };
    match (status, code) {
        (503, Some("live_unavailable")) => Refusal::Unavailable,
        (400, Some("invalid_request")) => Refusal::InvalidRequest,
        (503, Some("live_paused")) => Refusal::Paused,
        (503, Some("billing_unavailable")) | (500, Some("billing_not_configured")) => {
            Refusal::Billing
        }
        (402, Some("tier_insufficient")) => Refusal::Tier,
        (409, Some("no_session")) => Refusal::NoSession,
        (409, Some("visibility_private")) => Refusal::VisibilityPrivate,
        (402, Some("budget_exhausted")) => Refusal::BudgetExhausted {
            resets_at: resets_at(),
        },
        (402, Some("daily_limit_reached")) => Refusal::DailyLimit {
            resets_at: resets_at(),
        },
        (503, Some("capacity")) => Refusal::Capacity,
        (403, Some("insufficient_scope")) => Refusal::MissingScope,
        (429, _) => Refusal::Network,
        _ => Refusal::Unavailable,
    }
}

fn refusal_from_client(err: ClientError) -> Refusal {
    match err {
        ClientError::AuthEnded => Refusal::AuthEnded,
        ClientError::Transient(_) | ClientError::Rejected(_) => Refusal::Network,
    }
}

/// A regra da URL de ingestão: protocolo WHIP e `https`. Em build de depuração também
/// vale `http` para `127.0.0.1` e `localhost` (a ponta a ponta local).
fn ingest_is_acceptable(protocol: &str, url: &str) -> bool {
    if protocol != "whip" {
        return false;
    }
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    match parsed.scheme() {
        "https" => parsed.host_str().is_some(),
        "http" => {
            cfg!(debug_assertions) && matches!(parsed.host_str(), Some("127.0.0.1" | "localhost"))
        }
        _ => false,
    }
}

/// Faz o pedido e separa o sucesso (2xx, com o corpo e a data do servidor) da recusa já traduzida.
async fn call_with_date(
    alva: &Alvanista,
    method: reqwest::Method,
    path: &str,
    body: Option<&Value>,
    timeout: Option<Duration>,
) -> Result<(Value, Option<DateTime<Utc>>), Refusal> {
    let (status, val, server_now) = alva
        .partner_json_with_server_date(method, path, body, timeout)
        .await
        .map_err(refusal_from_client)?;
    if (200..300).contains(&status) {
        return Ok((val, server_now));
    }
    let refusal = refusal_from(status, &val);
    log::debug!("live: {path} recusada: {refusal:?}");
    Err(refusal)
}

async fn call(
    alva: &Alvanista,
    method: reqwest::Method,
    path: &str,
    body: Option<&Value>,
    timeout: Option<Duration>,
) -> Result<Value, Refusal> {
    call_with_date(alva, method, path, body, timeout)
        .await
        .map(|(val, _)| val)
}

#[derive(Deserialize)]
struct AllowanceWire {
    enabled: bool,
    #[serde(default)]
    unlimited: bool,
    #[serde(default)]
    paused: bool,
    #[serde(default)]
    max_seconds: Option<u32>,
    #[serde(default)]
    daily_seconds_left: Option<u32>,
    #[serde(default)]
    daily_resets_at: Option<String>,
    #[serde(default)]
    budget_resets_at: Option<String>,
}

/// Lê o que o plano permite. Um plano sem transmissão é `Ok` com `enabled: false`.
pub(crate) async fn allowance(alva: &Alvanista) -> Result<Allowance, Refusal> {
    let val = call(alva, reqwest::Method::GET, ALLOWANCE_PATH, None, None).await?;
    let wire: AllowanceWire = serde_json::from_value(val).map_err(|_| Refusal::Unavailable)?;
    Ok(Allowance {
        enabled: wire.enabled,
        unlimited: wire.unlimited,
        paused: wire.paused,
        max_seconds: wire.max_seconds,
        daily_seconds_left: wire.daily_seconds_left,
        daily_resets_at: opt_date(wire.daily_resets_at.as_deref()),
        budget_resets_at: opt_date(wire.budget_resets_at.as_deref()),
    })
}

#[derive(Deserialize)]
struct IngestWire {
    protocol: String,
    url: String,
    token: String,
    token_expires_at: String,
}

#[derive(Deserialize, Default)]
struct LimitsWire {
    #[serde(default)]
    unlimited: bool,
}

#[derive(Deserialize)]
struct StartWire {
    live_id: String,
    session_id: i64,
    post_id: String,
    state: LiveState,
    ingest: IngestWire,
    #[serde(default)]
    max_seconds: Option<u32>,
    #[serde(default)]
    limits: LimitsWire,
    watch_url: String,
}

/// Pede ao servidor para começar a transmitir a sessão de jogo `session_id`.
pub(crate) async fn start(alva: &Alvanista, session_id: i64) -> Result<StartAnswer, Refusal> {
    let body = serde_json::json!({ "session_id": session_id, "trigger": "manual" });
    let (val, server_now) =
        call_with_date(alva, reqwest::Method::POST, START_PATH, Some(&body), None).await?;
    let wire: StartWire = serde_json::from_value(val).map_err(|_| Refusal::Unavailable)?;
    if !ingest_is_acceptable(&wire.ingest.protocol, &wire.ingest.url) {
        return Err(Refusal::Unavailable);
    }
    let token_expires_at = parse_date(&wire.ingest.token_expires_at).ok_or(Refusal::Unavailable)?;
    Ok(StartAnswer {
        live_id: wire.live_id,
        session_id: wire.session_id,
        post_id: wire.post_id,
        state: wire.state,
        ingest: Ingest {
            url: Secret::new(wire.ingest.url),
            token: Secret::new(wire.ingest.token),
            token_expires_at,
        },
        server_now,
        max_seconds: wire.max_seconds,
        unlimited: wire.limits.unlimited,
        watch_url: wire.watch_url,
    })
}

#[derive(Deserialize)]
struct CurrentWire {
    live_id: String,
    state: LiveState,
    viewers: u32,
    #[serde(default)]
    max_seconds: Option<u32>,
    #[serde(default)]
    started_at: Option<String>,
    #[serde(default)]
    ends_at: Option<String>,
    #[serde(default)]
    end_reason: Option<String>,
    watch_url: String,
}

/// Consulta a transmissão em andamento; `Ok(None)` quando não há nenhuma.
pub(crate) async fn current(alva: &Alvanista) -> Result<Option<CurrentLive>, Refusal> {
    let val = call(alva, reqwest::Method::GET, CURRENT_PATH, None, None).await?;
    let live = match val.get("live") {
        Some(Value::Null) => return Ok(None),
        Some(live) => live.clone(),
        None => return Err(Refusal::Unavailable),
    };
    let wire: CurrentWire = serde_json::from_value(live).map_err(|_| Refusal::Unavailable)?;
    Ok(Some(CurrentLive {
        live_id: wire.live_id,
        state: wire.state,
        viewers: wire.viewers,
        max_seconds: wire.max_seconds,
        started_at: opt_date(wire.started_at.as_deref()),
        ends_at: opt_date(wire.ends_at.as_deref()),
        end_reason: wire.end_reason.as_deref().map(EndReason::from_wire),
        watch_url: wire.watch_url,
    }))
}

/// Encerra a transmissão. `timeout` limita o pedido (ao fechar o app, por exemplo).
pub(crate) async fn end(alva: &Alvanista, timeout: Option<Duration>) -> Result<(), Refusal> {
    call(alva, reqwest::Method::POST, END_PATH, None, timeout)
        .await
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alvanista::client::Client;
    use crate::alvanista::store::test_support::{tokens, MemSecrets};
    use crate::alvanista::store::Store;
    use serde_json::json;
    use std::sync::Arc;
    use std::time::Instant;
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn alva_connected(server: &MockServer) -> Arc<Alvanista> {
        let secrets = Arc::new(MemSecrets::default());
        let db = db::connect_in_memory().await.unwrap();
        let store = Store::new(db, secrets);
        store
            .start_session(&tokens("live"), &["profile:read", "live"])
            .await
            .unwrap();
        Arc::new(Alvanista::new(Client::with_api(server.uri(), store)))
    }

    fn utc(s: &str) -> DateTime<Utc> {
        parse_date(s).unwrap()
    }

    async fn serve(
        verb: &str,
        route: &str,
        status: u16,
        body: Option<Value>,
    ) -> (MockServer, Arc<Alvanista>) {
        let server = MockServer::start().await;
        let template = match body {
            Some(b) => ResponseTemplate::new(status).set_body_json(b),
            None => ResponseTemplate::new(status),
        };
        Mock::given(method(verb))
            .and(path(route))
            .respond_with(template)
            .mount(&server)
            .await;
        let alva = alva_connected(&server).await;
        (server, alva)
    }

    fn allowance_limited() -> Value {
        json!({"enabled":true,"unlimited":false,"promo":false,"max_seconds":180,"daily_seconds_left":360,"daily_resets_at":"2026-12-07T03:00:00Z","budget_cents":300,"budget_used_cents":2,"budget_resets_at":"2027-01-01T00:00:00Z","paused":false})
    }

    fn start_limited() -> Value {
        json!({"live_id":"11111111-1111-1111-1111-111111111111","session_id":123,"post_id":"22222222-2222-2222-2222-222222222222","state":"pending",
            "ingest":{"protocol":"whip","url":"https://node.test/caminho-secreto/whip","token":"SEGREDO-DE-TESTE-123","token_expires_at":"2026-12-06T17:04:00Z"},
            "max_seconds":180,
            "limits":{"enabled":true,"unlimited":false,"promo":false,"max_seconds":180,"daily_seconds_left":540,"daily_resets_at":"2026-12-07T03:00:00Z","budget_cents":300,"budget_used_cents":0,"budget_resets_at":"2027-01-01T00:00:00Z","paused":false},
            "recommended":{"resolution":"1280x720","video_bitrate_kbps":2500,"video_codec":"h264","audio_codec":"opus"},
            "watch_url":"https://www.alvanista.com/live/22222222-2222-2222-2222-222222222222"})
    }

    fn start_unlimited() -> Value {
        let mut v = start_limited();
        v.as_object_mut().unwrap().remove("max_seconds");
        v["limits"] = json!({"enabled":true,"unlimited":true,"promo":false,"budget_cents":300,"budget_used_cents":0,"budget_resets_at":"2027-01-01T00:00:00Z","paused":false});
        v["ingest"]["token_expires_at"] = json!("2026-12-06T21:00:00Z");
        v
    }

    fn current_pending() -> Value {
        json!({"live":{"live_id":"11111111-1111-1111-1111-111111111111","session_id":123,"post_id":"22222222-2222-2222-2222-222222222222","state":"pending","viewers":0,"max_seconds":180,"watch_url":"https://www.alvanista.com/live/22222222-2222-2222-2222-222222222222"}})
    }

    fn current_live_limited() -> Value {
        let mut v = current_pending();
        v["live"]["state"] = json!("live");
        v["live"]["viewers"] = json!(4);
        v["live"]["started_at"] = json!("2026-12-06T17:00:05Z");
        v["live"]["ends_at"] = json!("2026-12-06T17:03:05Z");
        v
    }

    fn current_live_unlimited() -> Value {
        let mut v = current_live_limited();
        let live = v["live"].as_object_mut().unwrap();
        live.remove("max_seconds");
        live.remove("ends_at");
        v
    }

    fn current_ended() -> Value {
        let mut v = current_live_limited();
        v["live"]["state"] = json!("ended");
        v["live"]["viewers"] = json!(0);
        v["live"]["ended_at"] = json!("2026-12-06T17:03:05Z");
        v["live"]["end_reason"] = json!("time_limit");
        v
    }

    #[test]
    fn refusals_are_translated_from_the_server_answers() {
        let f8 = |status, body: Value| refusal_from(status, &body);
        assert_eq!(
            f8(503, json!({"error":{"code":"live_unavailable"}})),
            Refusal::Unavailable
        );
        assert_eq!(
            f8(400, json!({"error":{"code":"invalid_request"}})),
            Refusal::InvalidRequest
        );
        assert_eq!(
            f8(503, json!({"error":{"code":"live_paused"}})),
            Refusal::Paused
        );
        assert_eq!(
            f8(503, json!({"error":{"code":"billing_unavailable"}})),
            Refusal::Billing
        );
        assert_eq!(
            f8(
                402,
                json!({"error":{"code":"tier_insufficient","current_tier":"free","required_quota":"live_stream_enabled","upgrade_to":"patron"}})
            ),
            Refusal::Tier
        );
        assert_eq!(
            f8(
                500,
                json!({"error":{"code":"billing_not_configured","quota_key":"live_stream_max_minutes"}})
            ),
            Refusal::Billing
        );
        assert_eq!(
            f8(409, json!({"error":{"code":"no_session"}})),
            Refusal::NoSession
        );
        assert_eq!(
            f8(409, json!({"error":{"code":"visibility_private"}})),
            Refusal::VisibilityPrivate
        );
        assert_eq!(
            f8(
                402,
                json!({"error":{"code":"budget_exhausted","resets_at":"2027-01-01T00:00:00Z","upgrade_to":"patron"}})
            ),
            Refusal::BudgetExhausted {
                resets_at: Some(utc("2027-01-01T00:00:00Z"))
            }
        );
        assert_eq!(
            f8(
                402,
                json!({"error":{"code":"daily_limit_reached","resets_at":"2026-12-07T03:00:00Z","upgrade_to":"patron"}})
            ),
            Refusal::DailyLimit {
                resets_at: Some(utc("2026-12-07T03:00:00Z"))
            }
        );
        assert_eq!(
            f8(503, json!({"error":{"code":"capacity"}})),
            Refusal::Capacity
        );
        assert_eq!(
            f8(403, json!({"error":"insufficient_scope"})),
            Refusal::MissingScope
        );
    }

    #[test]
    fn a_daily_limit_without_a_readable_date_has_no_reset() {
        assert_eq!(
            refusal_from(
                402,
                &json!({"error":{"code":"daily_limit_reached","upgrade_to":"patron"}})
            ),
            Refusal::DailyLimit { resets_at: None }
        );
        assert_eq!(
            refusal_from(
                402,
                &json!({"error":{"code":"daily_limit_reached","resets_at":"amanhã"}})
            ),
            Refusal::DailyLimit { resets_at: None }
        );
    }

    #[test]
    fn an_unknown_refusal_is_unavailable() {
        assert_eq!(
            refusal_from(402, &json!({"error":{"code":"codigo_novo"}})),
            Refusal::Unavailable
        );
        assert_eq!(
            refusal_from(409, &json!({"error":{"code":"codigo_novo"}})),
            Refusal::Unavailable
        );
        assert_eq!(refusal_from(418, &Value::Null), Refusal::Unavailable);
    }

    #[test]
    fn client_errors_are_translated() {
        assert_eq!(
            refusal_from_client(ClientError::AuthEnded),
            Refusal::AuthEnded
        );
        assert_eq!(
            refusal_from_client(ClientError::Transient("429".into())),
            Refusal::Network
        );
        assert_eq!(
            refusal_from_client(ClientError::Rejected("x".into())),
            Refusal::Network
        );
    }

    #[test]
    fn the_ingest_url_is_https_whip_or_local_http_in_debug() {
        assert!(ingest_is_acceptable("whip", "https://node.test/x/whip"));
        assert!(!ingest_is_acceptable("rtmp", "https://node.test/x/whip"));
        assert!(!ingest_is_acceptable("whip", "não é uma url"));
        assert!(!ingest_is_acceptable("whip", "ftp://node.test/x/whip"));
        assert!(!ingest_is_acceptable("whip", "http://node.test/x/whip"));
        assert!(!ingest_is_acceptable(
            "whip",
            "http://localhost.exemplo.test/x/whip"
        ));
        assert!(!ingest_is_acceptable(
            "whip",
            "http://127.0.0.1.exemplo.test/x"
        ));
        let local_ok = cfg!(debug_assertions);
        assert_eq!(
            ingest_is_acceptable("whip", "http://127.0.0.1:8889/x/whip"),
            local_ok
        );
        assert_eq!(
            ingest_is_acceptable("whip", "http://localhost:8889/x/whip"),
            local_ok
        );
    }

    #[test]
    fn secrets_never_print() {
        let s = Secret::new("SEGREDO-DE-TESTE-123".into());
        assert_eq!(format!("{s:?}"), "<segredo>");
        assert_eq!(format!("{s}"), "<segredo>");
        assert_eq!(s.expose(), "SEGREDO-DE-TESTE-123");
    }

    #[tokio::test]
    async fn allowance_reads_a_limited_plan() {
        let (_s, alva) = serve("GET", ALLOWANCE_PATH, 200, Some(allowance_limited())).await;
        let a = allowance(&alva).await.unwrap();
        assert!(a.enabled);
        assert!(!a.unlimited);
        assert!(!a.paused);
        assert_eq!(a.max_seconds, Some(180));
        assert_eq!(a.daily_seconds_left, Some(360));
        assert_eq!(a.daily_resets_at, Some(utc("2026-12-07T03:00:00Z")));
        assert_eq!(a.budget_resets_at, Some(utc("2027-01-01T00:00:00Z")));
    }

    #[tokio::test]
    async fn allowance_reads_an_unlimited_plan() {
        let body = json!({"enabled":true,"unlimited":true,"promo":false,"budget_cents":300,"budget_used_cents":2,"budget_resets_at":"2027-01-01T00:00:00Z","paused":false});
        let (_s, alva) = serve("GET", ALLOWANCE_PATH, 200, Some(body)).await;
        let a = allowance(&alva).await.unwrap();
        assert!(a.enabled);
        assert!(a.unlimited);
        assert_eq!(a.max_seconds, None);
        assert_eq!(a.daily_seconds_left, None);
        assert_eq!(a.daily_resets_at, None);
    }

    #[tokio::test]
    async fn allowance_reads_a_plan_without_live() {
        let body = json!({"enabled":false,"unlimited":false,"promo":false,"paused":false});
        let (_s, alva) = serve("GET", ALLOWANCE_PATH, 200, Some(body)).await;
        let a = allowance(&alva).await.unwrap();
        assert!(!a.enabled);
        assert_eq!(a.max_seconds, None);
    }

    #[tokio::test]
    async fn allowance_treats_missing_flags_as_false() {
        let (_s, alva) = serve("GET", ALLOWANCE_PATH, 200, Some(json!({"enabled":true}))).await;
        let a = allowance(&alva).await.unwrap();
        assert!(a.enabled && !a.unlimited && !a.paused);
    }

    #[tokio::test]
    async fn an_access_error_from_the_server_is_translated() {
        let (_s, alva) = serve(
            "GET",
            ALLOWANCE_PATH,
            403,
            Some(json!({"error":"insufficient_scope"})),
        )
        .await;
        assert!(matches!(allowance(&alva).await, Err(Refusal::MissingScope)));
        let (_s, alva) = serve(
            "GET",
            ALLOWANCE_PATH,
            429,
            Some(json!({"error":"rate_limited","message":"Too many requests. Please try again later.","retry_after":7})),
        )
        .await;
        assert!(matches!(allowance(&alva).await, Err(Refusal::Network)));
    }

    #[tokio::test]
    async fn start_sends_the_session_and_reads_the_answer() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path(START_PATH))
            .and(body_json(json!({"session_id":123,"trigger":"manual"})))
            .respond_with(ResponseTemplate::new(200).set_body_json(start_limited()))
            .expect(1)
            .mount(&server)
            .await;
        let alva = alva_connected(&server).await;
        let Ok(a) = start(&alva, 123).await else {
            panic!("o start devia ter sido aceito");
        };
        assert_eq!(a.session_id, 123);
        assert_eq!(a.live_id, "11111111-1111-1111-1111-111111111111");
        assert_eq!(a.post_id, "22222222-2222-2222-2222-222222222222");
        assert_eq!(a.state, LiveState::Pending);
        assert_eq!(
            a.ingest.url.expose(),
            "https://node.test/caminho-secreto/whip"
        );
        assert_eq!(a.ingest.token.expose(), "SEGREDO-DE-TESTE-123");
        assert_eq!(a.ingest.token_expires_at, utc("2026-12-06T17:04:00Z"));
        assert_eq!(a.max_seconds, Some(180));
        assert!(!a.unlimited);
        assert_eq!(
            a.watch_url,
            "https://www.alvanista.com/live/22222222-2222-2222-2222-222222222222"
        );
    }

    #[tokio::test]
    async fn start_reads_an_unlimited_plan() {
        let (_s, alva) = serve("POST", START_PATH, 200, Some(start_unlimited())).await;
        let Ok(a) = start(&alva, 123).await else {
            panic!("o start devia ter sido aceito");
        };
        assert_eq!(a.max_seconds, None);
        assert!(a.unlimited);
        assert_eq!(a.ingest.token_expires_at, utc("2026-12-06T21:00:00Z"));
    }

    #[tokio::test]
    async fn start_with_an_ingest_that_is_not_https_whip_is_unavailable() {
        let mut rtmp = start_limited();
        rtmp["ingest"]["protocol"] = json!("rtmp");
        let mut http = start_limited();
        http["ingest"]["url"] = json!("http://node.test/caminho-secreto/whip");
        for body in [rtmp, http] {
            let (_s, alva) = serve("POST", START_PATH, 200, Some(body)).await;
            assert!(matches!(
                start(&alva, 123).await.err(),
                Some(Refusal::Unavailable)
            ));
        }
    }

    #[tokio::test]
    async fn start_with_an_unreadable_answer_is_unavailable() {
        let mut no_ingest = start_limited();
        no_ingest.as_object_mut().unwrap().remove("ingest");
        let mut bad_date = start_limited();
        bad_date["ingest"]["token_expires_at"] = json!("quando der");
        let mut bad_state = start_limited();
        bad_state["state"] = json!("estranho");
        for body in [no_ingest, bad_date, bad_state] {
            let (_s, alva) = serve("POST", START_PATH, 200, Some(body)).await;
            assert!(matches!(
                start(&alva, 123).await.err(),
                Some(Refusal::Unavailable)
            ));
        }
    }

    #[tokio::test]
    async fn start_translates_a_refusal() {
        let (_s, alva) = serve(
            "POST",
            START_PATH,
            402,
            Some(json!({"error":{"code":"daily_limit_reached","resets_at":"2026-12-07T03:00:00Z","upgrade_to":"patron"}})),
        )
        .await;
        assert_eq!(
            start(&alva, 123).await.err(),
            Some(Refusal::DailyLimit {
                resets_at: Some(utc("2026-12-07T03:00:00Z"))
            })
        );
    }

    #[tokio::test]
    async fn current_reads_each_form() {
        let pending = {
            let (_s, alva) = serve("GET", CURRENT_PATH, 200, Some(current_pending())).await;
            current(&alva).await.unwrap().unwrap()
        };
        assert_eq!(pending.state, LiveState::Pending);
        assert_eq!(pending.viewers, 0);
        assert_eq!(pending.max_seconds, Some(180));
        assert_eq!(pending.started_at, None);
        assert_eq!(pending.ends_at, None);
        assert_eq!(pending.end_reason, None);

        let limited = {
            let (_s, alva) = serve("GET", CURRENT_PATH, 200, Some(current_live_limited())).await;
            current(&alva).await.unwrap().unwrap()
        };
        assert_eq!(limited.state, LiveState::Live);
        assert_eq!(limited.viewers, 4);
        assert_eq!(limited.max_seconds, Some(180));
        assert_eq!(limited.started_at, Some(utc("2026-12-06T17:00:05Z")));
        assert_eq!(limited.ends_at, Some(utc("2026-12-06T17:03:05Z")));

        let unlimited = {
            let (_s, alva) = serve("GET", CURRENT_PATH, 200, Some(current_live_unlimited())).await;
            current(&alva).await.unwrap().unwrap()
        };
        assert_eq!(unlimited.state, LiveState::Live);
        assert_eq!(unlimited.max_seconds, None);
        assert_eq!(unlimited.ends_at, None);
        assert_eq!(unlimited.started_at, Some(utc("2026-12-06T17:00:05Z")));

        let ended = {
            let (_s, alva) = serve("GET", CURRENT_PATH, 200, Some(current_ended())).await;
            current(&alva).await.unwrap().unwrap()
        };
        assert_eq!(ended.state, LiveState::Ended);
        assert_eq!(ended.viewers, 0);
        assert_eq!(ended.end_reason, Some(EndReason::TimeLimit));
        assert_eq!(
            ended.watch_url,
            "https://www.alvanista.com/live/22222222-2222-2222-2222-222222222222"
        );

        let (_s, alva) = serve("GET", CURRENT_PATH, 200, Some(json!({"live":null}))).await;
        assert_eq!(current(&alva).await, Ok(None));
    }

    #[tokio::test]
    async fn current_reads_an_unknown_end_reason() {
        let mut body = current_ended();
        body["live"]["end_reason"] = json!("algo_novo");
        let (_s, alva) = serve("GET", CURRENT_PATH, 200, Some(body)).await;
        let c = current(&alva).await.unwrap().unwrap();
        assert_eq!(c.end_reason, Some(EndReason::Other));
    }

    #[test]
    fn every_known_end_reason_is_read() {
        let cases = [
            ("host", EndReason::Host),
            ("session_ended", EndReason::SessionEnded),
            ("time_limit", EndReason::TimeLimit),
            ("budget_limit", EndReason::BudgetLimit),
            ("bitrate_limit", EndReason::BitrateLimit),
            ("signal_lost", EndReason::SignalLost),
            ("never_started", EndReason::NeverStarted),
            ("node_lost", EndReason::NodeLost),
            ("admin", EndReason::Admin),
        ];
        for (wire, expected) in cases {
            assert_eq!(EndReason::from_wire(wire), expected);
        }
    }

    #[tokio::test]
    async fn end_accepts_204() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path(END_PATH))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;
        let alva = alva_connected(&server).await;
        assert_eq!(end(&alva, None).await, Ok(()));
    }

    #[tokio::test]
    async fn end_respects_its_timeout() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path(END_PATH))
            .respond_with(ResponseTemplate::new(204).set_delay(Duration::from_secs(5)))
            .mount(&server)
            .await;
        let alva = alva_connected(&server).await;
        let started = Instant::now();
        let result = end(&alva, Some(Duration::from_millis(300))).await;
        assert_eq!(result, Err(Refusal::Network));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test]
    async fn start_reads_the_http_date_header_into_server_now() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path(START_PATH))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("Date", "Sun, 06 Dec 2026 17:00:02 GMT")
                    .set_body_json(start_limited()),
            )
            .expect(1)
            .mount(&server)
            .await;
        let alva = alva_connected(&server).await;
        let answer = start(&alva, 123).await.unwrap();
        assert_eq!(answer.server_now, Some(utc("2026-12-06T17:00:02Z")));
    }
}
