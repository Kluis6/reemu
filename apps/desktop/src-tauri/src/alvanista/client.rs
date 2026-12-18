//! Cliente HTTP do provedor OAuth do Alvanista (`/api/partner`).
//!
//! Classes de erro (`ClientError`):
//! - `AuthEnded`: a conexão acabou de vez. Só quando a renovação responde 400
//!   `invalid_grant`, ou quando o `/me` ainda dá 401 logo depois de uma
//!   renovação que deu certo. Os tokens guardados são apagados.
//! - `Transient`: 429, 5xx, timeout, rede fora do ar, `/me` 404. Os tokens
//!   ficam como estão; a tela mostra "sem conexão" e tenta depois.
//! - `Rejected`: o servidor recusou o pedido (400 `invalid_request`, 403
//!   `insufficient_scope`...). Não adianta repetir igual.
//!
//! O refresh token roda a cada uso; usar um antigo encerra a sessão do
//! aparelho. Por isso a renovação é uma de cada vez e o par novo é gravado
//! antes de ser usado.

use super::config::{base_urls, CLIENT_ID};
use super::store::{
    is_latest_rotation, remember_rotation, rotated_from, Store, Tokens, REFRESH_LOCK,
};
use reqwest::StatusCode;
use serde::Deserialize;
use std::time::Duration;
use thiserror::Error;

const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ClientError {
    #[error("a conexão com o Alvanista acabou")]
    AuthEnded,
    #[error("Alvanista indisponível: {0}")]
    Transient(String),
    #[error("o Alvanista recusou o pedido: {0}")]
    Rejected(String),
}

type Result<T> = std::result::Result<T, ClientError>;

/// Perfil público devolvido por `GET /api/partner/v1/me`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Me {
    pub id: String,
    pub username: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub hero_url: Option<String>,
    #[serde(default)]
    pub bio: Option<String>,
    pub profile_url: String,
    /// O cartão do perfil, como o servidor o manda. Quem lê é a tela; um campo
    /// novo do servidor passa sem mudar o Rust.
    #[serde(default)]
    pub card: Option<serde_json::Value>,
    /// O que o plano da conta libera. Ausente em servidores sem o campo.
    #[serde(default)]
    pub entitlements: Option<Entitlements>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct Entitlements {
    #[serde(default)]
    pub save_sync: bool,
    /// O que o plano inclui da transmissão ao vivo. Ausente em servidores
    /// sem a função.
    #[serde(default)]
    pub live: Option<LiveEntitlement>,
}

/// A transmissão ao vivo no plano da conta, como o `/me` a manda. Com
/// `enabled: false` os demais campos não vêm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct LiveEntitlement {
    pub enabled: bool,
    #[serde(default)]
    pub unlimited: Option<bool>,
    #[serde(default)]
    pub promo: Option<bool>,
    #[serde(default)]
    pub max_seconds: Option<u32>,
}

/// Resposta pública de `GET /api/partner/v1/home?lang=<lang>`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct HomeFeedResponseWire {
    #[serde(default)]
    pub items: Vec<HomeFeedItemWire>,
}

/// Item bruto devolvido pelo endpoint público de novidades da tela inicial.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct HomeFeedItemWire {
    pub id: String,
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub image_url: Option<String>,
    pub url: String,
    #[serde(default)]
    pub starts_at: Option<String>,
    #[serde(default)]
    pub ends_at: Option<String>,
    #[serde(default)]
    pub sponsored: bool,
}

/// Página pública de artigos e análises (`GET /api/partner/v1/articles`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PartnerArticlesResponseWire {
    #[serde(default)]
    pub items: Vec<PartnerArticleItemWire>,
    #[serde(default)]
    pub total: u64,
    #[serde(default)]
    pub page: u32,
    #[serde(default)]
    pub page_size: u32,
    #[serde(default)]
    pub has_more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PartnerArticleItemWire {
    pub id: String,
    #[serde(default)]
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub image_url: Option<String>,
    pub url: String,
    #[serde(default)]
    pub author_username: Option<String>,
    #[serde(default)]
    pub author_avatar_url: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub featured: bool,
    #[serde(default)]
    pub published_at: Option<String>,
}

/// Resposta pública de fallback (`GET /api/v1/articles`) usada caso o servidor
/// ainda não exponha `/api/partner/v1/articles`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct LegacyArticlesResponseWire {
    #[serde(default)]
    pub items: Vec<LegacyArticleRecordWire>,
    #[serde(default)]
    pub total: u64,
    #[serde(default)]
    pub page: u32,
    #[serde(default)]
    pub page_size: u32,
    #[serde(default)]
    pub has_more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct LegacyArticleRecordWire {
    #[serde(default)]
    pub post_id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub post_type: Option<String>,
    #[serde(default)]
    pub featured_image: Option<String>,
    #[serde(default)]
    pub is_draft: bool,
    #[serde(default)]
    pub is_featured: bool,
    #[serde(default)]
    pub is_nsfw: bool,
    #[serde(default)]
    pub is_spoiler: bool,
    #[serde(default)]
    pub visibility: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub author_username: Option<String>,
    #[serde(default)]
    pub author_avatar_url: Option<String>,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: String,
    /// Escopos concedidos (convenção OAuth, separados por espaço), se o
    /// servidor os informa.
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Deserialize)]
struct ErrorBody {
    #[serde(default)]
    error: String,
}

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    sse_http: reqwest::Client,
    api: String,
    store: Store,
}

impl Client {
    /// Cliente das URLs de `config::base_urls()`.
    pub fn new(store: Store) -> Self {
        Self::with_api(base_urls().1, store)
    }

    pub fn with_api(api: String, store: Store) -> Self {
        let builder = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .user_agent(concat!("ReEmu/", env!("CARGO_PKG_VERSION")));
        let sse_builder = reqwest::Client::builder()
            .connect_timeout(TIMEOUT)
            .user_agent(concat!("ReEmu/", env!("CARGO_PKG_VERSION")));
        // Os testes falam com um servidor local: sem proxy do ambiente.
        #[cfg(test)]
        let (builder, sse_builder) = (builder.no_proxy(), sse_builder.no_proxy());
        Self {
            // Sem TLS/backend o cliente não sobe; melhor falhar alto do que
            // cair num cliente sem timeout nem User-Agent.
            http: builder
                .build()
                .expect("cliente HTTP do Alvanista (reqwest) não pôde ser criado"),
            sse_http: sse_builder
                .build()
                .expect("cliente SSE do Alvanista (reqwest) não pôde ser criado"),
            api: api.trim_end_matches('/').to_owned(),
            store,
        }
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub(crate) async fn public_checkins(
        &self,
        author_id: &str,
        page: u32,
    ) -> Result<serde_json::Value> {
        self.http
            .get(format!("{}/api/v1/checkins", self.api))
            .query(&[
                ("author_id", author_id),
                ("page", &page.to_string()),
                ("page_size", "30"),
            ])
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|err| ClientError::Transient(err.to_string()))?
            .json()
            .await
            .map_err(|err| ClientError::Transient(err.to_string()))
    }

    pub(crate) async fn public_profile(&self, username: &str) -> Result<Option<serde_json::Value>> {
        let mut target = url::Url::parse(&format!("{}/api/v1/public/profiles", self.api))
            .map_err(|err| ClientError::Transient(err.to_string()))?;
        target
            .path_segments_mut()
            .map_err(|()| ClientError::Transient("url invalida".into()))?
            .push(username);
        let resp = self
            .http
            .get(target)
            .send()
            .await
            .map_err(|err| ClientError::Transient(err.to_string()))?;
        if resp.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let resp = resp
            .error_for_status()
            .map_err(|err| ClientError::Transient(err.to_string()))?;
        resp.json()
            .await
            .map(Some)
            .map_err(|err| ClientError::Transient(err.to_string()))
    }

    #[cfg(test)]
    /// Troca o `code` do callback pelos tokens. Não grava: quem chama grava
    /// com `store().save_tokens` quando for usar.
    pub async fn exchange(
        &self,
        code: &str,
        verifier: &str,
        redirect_uri: &str,
        device_id: &str,
    ) -> Result<Tokens> {
        Ok(self
            .exchange_scoped(code, verifier, redirect_uri, device_id)
            .await?
            .0)
    }

    /// Como `exchange`, mais os escopos que o servidor disse ter concedido.
    pub async fn exchange_scoped(
        &self,
        code: &str,
        verifier: &str,
        redirect_uri: &str,
        device_id: &str,
    ) -> Result<(Tokens, Option<String>)> {
        self.token_request_scoped(&[
            ("grant_type", "authorization_code"),
            ("client_id", CLIENT_ID),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("code_verifier", verifier),
            ("device_id", device_id),
        ])
        .await
    }

    /// Renova o par e grava o novo antes de devolvê-lo. Uma renovação por vez
    /// no processo (`REFRESH_LOCK`). Se `current` já foi trocado (por outra
    /// chamada deste processo, ou o par guardado já é outro), devolve o par
    /// mais novo em vez de gastar o refresh token de novo.
    ///
    /// Roda numa tarefa própria: quem espera pode desistir no meio (o prazo
    /// de antes de abrir um jogo) depois de o servidor já ter trocado o par.
    /// Abandonada ali, a troca deixaria o refresh token antigo, já gasto, como
    /// o guardado, e o próximo uso dele encerraria a sessão. A tarefa termina
    /// e grava o par novo de qualquer jeito.
    pub async fn refresh(&self, current: &Tokens) -> Result<Tokens> {
        let worker = self.clone();
        let current = current.clone();
        tokio::spawn(async move { worker.refresh_now(&current).await })
            .await
            .unwrap_or_else(|e| {
                Err(ClientError::Transient(format!(
                    "renovação interrompida: {e}"
                )))
            })
    }

    async fn refresh_now(&self, current: &Tokens) -> Result<Tokens> {
        let _one_at_a_time = REFRESH_LOCK.lock().await;
        if let Some((done, received_at)) = rotated_from(&current.refresh_token) {
            match self.store.load().await {
                Ok(Some(stored)) if stored.tokens == done => {}
                // Gravado depois de o par da memória chegar: outra instância
                // do ReEmu renovou (ou conectou) por cima. O guardado ganha, e
                // o da memória não volta pro disco (o refresh dele pode já
                // ter sido gasto lá).
                Ok(Some(stored)) if stored.saved_at > received_at => return Ok(stored.tokens),
                // A troca aconteceu aqui e a gravação falhou: tenta de novo.
                _ => self.save_with_retry(&done).await,
            }
            return Ok(done);
        }
        if !is_latest_rotation(&current.refresh_token) {
            match self.store.load_tokens().await {
                Ok(Some(stored)) if stored.refresh_token != current.refresh_token => {
                    return Ok(stored);
                }
                Ok(_) => {}
                Err(e) => log::warn!("alvanista: não deu pra ler a sessão guardada: {e}"),
            }
        }
        match self
            .token_request(&[
                ("grant_type", "refresh_token"),
                ("client_id", CLIENT_ID),
                ("refresh_token", &current.refresh_token),
            ])
            .await
        {
            Ok(new) => {
                // Primeiro na memória: o refresh token antigo já foi gasto no
                // servidor, e o par novo não pode se perder se a gravação falhar.
                remember_rotation(&current.refresh_token, &new);
                self.save_with_retry(&new).await;
                Ok(new)
            }
            Err(ClientError::Rejected(code)) if code == "invalid_grant" => {
                if let Err(e) = self.store.clear_tokens_unlocked().await {
                    log::warn!("alvanista: não deu pra apagar a sessão: {e}");
                }
                self.session_ended().await;
                Err(ClientError::AuthEnded)
            }
            Err(e) => Err(e),
        }
    }

    /// O servidor encerrou a sessão: o marcador sai mesmo que o chaveiro não
    /// tenha deixado apagar, porque o par que sobrou lá já está morto.
    async fn session_ended(&self) {
        if let Err(e) = self.store.unmark_session().await {
            log::warn!("alvanista: marcador de sessão não apagado: {e}");
        }
    }

    /// Grava o par, com uma segunda tentativa. Se as duas falham o par segue
    /// valendo na memória do processo (`refresh` o devolve), e o erro vai
    /// para o log.
    async fn save_with_retry(&self, tokens: &Tokens) {
        if self.store.save_tokens(tokens).await.is_ok() {
            return;
        }
        if let Err(e) = self.store.save_tokens(tokens).await {
            log::warn!("alvanista: não deu pra guardar a sessão renovada: {e}");
        }
    }

    /// Avisa o Alvanista que a sessão deste aparelho acabou (revoga o refresh
    /// token, e com ele a família). O Alvanista sempre responde 200; falha de
    /// rede aqui não impede o usuário de desconectar localmente. Devolve se o
    /// servidor confirmou (resposta 2xx).
    pub async fn revoke(&self, tokens: &Tokens) -> bool {
        let sent = self
            .http
            .post(format!("{}/api/partner/oauth/revoke", self.api))
            .form(&[
                ("token", tokens.refresh_token.as_str()),
                ("client_id", CLIENT_ID),
            ])
            .send()
            .await;
        match sent {
            Ok(r) => {
                log::info!("alvanista: revogação respondeu {}", r.status().as_u16());
                r.status().is_success()
            }
            Err(e) => {
                log::warn!("alvanista: revogação não chegou: {}", e.without_url());
                false
            }
        }
    }

    /// Perfil da conta conectada. Num 401 renova uma vez (gravando o par
    /// novo), tenta de novo e, se ainda for 401, a conexão acabou. O
    /// `tokens` do chamador fica com o par atual.
    pub async fn me(&self, tokens: &mut Tokens) -> Result<Me> {
        let mut result = self.get_me(&tokens.access_token).await;
        if matches!(result, Err(MeError::Unauthorized)) {
            *tokens = self.refresh(tokens).await?;
            result = self.get_me(&tokens.access_token).await;
        }
        match result {
            Ok(mut me) => {
                match self.store.mirror_put(&me).await {
                    // Um `/me` sem cartão mantém o guardado da mesma conta.
                    Ok(kept) => me.card = kept.card,
                    Err(e) => {
                        log::warn!("alvanista: não deu pra guardar o espelho do perfil: {e}");
                    }
                }
                Ok(me)
            }
            // Só chega aqui um 401 logo depois de uma renovação que deu certo.
            Err(MeError::Unauthorized) => Err(self.end_unauthorized().await),
            Err(MeError::Failed(e)) => Err(e),
        }
    }

    /// Pedido JSON autenticado contra `/api/partner/v1/*`, com a mesma
    /// renovação em 401 usada por `me`.
    ///
    /// Sem sessão marcada, devolve `AuthEnded` sem tocar no chaveiro nem na
    /// rede. Em 404 genérico, 429 ou 5xx devolve `Transient` (exceto 503
    /// `rom_resolve_disabled` e 404 `game_not_found`, `party_not_found`, `member_not_found`, devolvidos com status e
    /// corpo para quem chamou tratar como regra de negócio, assim como os
    /// demais 4xx).
    pub(crate) async fn authed_json(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<(u16, serde_json::Value)> {
        self.authed_json_with_timeout(method, path, body, None)
            .await
    }

    pub(crate) async fn authed_json_with_timeout(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&serde_json::Value>,
        timeout: Option<Duration>,
    ) -> Result<(u16, serde_json::Value)> {
        self.authed_json_with_server_date(method, path, body, timeout)
            .await
            .map(|(status, val, _)| (status, val))
    }

    pub(crate) async fn authed_json_with_server_date(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&serde_json::Value>,
        timeout: Option<Duration>,
    ) -> Result<(
        u16,
        serde_json::Value,
        Option<chrono::DateTime<chrono::Utc>>,
    )> {
        match self.store.has_session().await {
            Ok(true) => {}
            Ok(false) => return Err(ClientError::AuthEnded),
            Err(e) => return Err(ClientError::Transient(e.to_string())),
        }
        let mut tokens = match self.store.load().await {
            Ok(Some(loaded)) => loaded.tokens,
            Ok(None) => {
                self.session_ended().await;
                return Err(ClientError::AuthEnded);
            }
            Err(e) => return Err(ClientError::Transient(e.to_string())),
        };
        let mut result = self
            .send_authed_json(&tokens.access_token, method.clone(), path, body, timeout)
            .await;
        if matches!(result, Err(MeError::Unauthorized)) {
            tokens = self.refresh(&tokens).await?;
            result = self
                .send_authed_json(&tokens.access_token, method, path, body, timeout)
                .await;
        }
        match result {
            Ok(out) => Ok(out),
            Err(MeError::Unauthorized) => Err(self.end_unauthorized().await),
            Err(MeError::Failed(e)) => Err(e),
        }
    }

    /// Envio `multipart/form-data` autenticado contra `/api/partner/v1/*` (usado
    /// para screenshots e notas de audio do Meu Log), com renovacao automatica
    /// de token num 401.
    pub(crate) async fn authed_multipart<F>(
        &self,
        method: reqwest::Method,
        path: &str,
        make_form: F,
    ) -> Result<(u16, serde_json::Value)>
    where
        F: Fn() -> std::result::Result<reqwest::multipart::Form, String>,
    {
        match self.store.has_session().await {
            Ok(true) => {}
            Ok(false) => return Err(ClientError::AuthEnded),
            Err(e) => return Err(ClientError::Transient(e.to_string())),
        }
        let mut tokens = match self.store.load().await {
            Ok(Some(loaded)) => loaded.tokens,
            Ok(None) => {
                self.session_ended().await;
                return Err(ClientError::AuthEnded);
            }
            Err(e) => return Err(ClientError::Transient(e.to_string())),
        };
        let form1 = make_form().map_err(ClientError::Transient)?;
        let mut result = self
            .send_authed_multipart(&tokens.access_token, method.clone(), path, form1)
            .await;
        if matches!(result, Err(MeError::Unauthorized)) {
            tokens = self.refresh(&tokens).await?;
            let form2 = make_form().map_err(ClientError::Transient)?;
            result = self
                .send_authed_multipart(&tokens.access_token, method, path, form2)
                .await;
        }
        match result {
            Ok(out) => Ok(out),
            Err(MeError::Unauthorized) => Err(self.end_unauthorized().await),
            Err(MeError::Failed(e)) => Err(e),
        }
    }

    /// `PUT` direto numa URL pre-assinada de R2 devolvida por `/gamelog/.../uploads`
    /// (sem cabecalho `Authorization`, apenas os cabecalhos indicados pelo servidor).
    pub(crate) async fn put_presigned_bytes(
        &self,
        upload_url: &str,
        headers: &std::collections::HashMap<String, String>,
        bytes: Vec<u8>,
    ) -> std::result::Result<(), String> {
        let mut req = self
            .http
            .put(upload_url)
            .timeout(Duration::from_secs(300))
            .body(bytes);
        for (k, v) in headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("envio de video falhou: {}", e.without_url()))?;
        if !resp.status().is_success() {
            return Err(format!(
                "armazenamento recusou o video (HTTP {})",
                resp.status().as_u16()
            ));
        }
        Ok(())
    }

    pub(crate) async fn open_authed_sse(&self, path: &str) -> Result<reqwest::Response> {
        match self.store.has_session().await {
            Ok(true) => {}
            Ok(false) => return Err(ClientError::AuthEnded),
            Err(e) => return Err(ClientError::Transient(e.to_string())),
        }
        let mut tokens = match self.store.load().await {
            Ok(Some(loaded)) => loaded.tokens,
            Ok(None) => {
                self.session_ended().await;
                return Err(ClientError::AuthEnded);
            }
            Err(e) => return Err(ClientError::Transient(e.to_string())),
        };

        let mut resp = self
            .sse_http
            .get(format!("{}{path}", self.api))
            .header(reqwest::header::ACCEPT, "text/event-stream")
            .header(reqwest::header::CACHE_CONTROL, "no-cache")
            .bearer_auth(&tokens.access_token)
            .send()
            .await
            .map_err(transport)?;

        if resp.status() == StatusCode::UNAUTHORIZED {
            tokens = self.refresh(&tokens).await?;
            resp = self
                .sse_http
                .get(format!("{}{path}", self.api))
                .header(reqwest::header::ACCEPT, "text/event-stream")
                .header(reqwest::header::CACHE_CONTROL, "no-cache")
                .bearer_auth(&tokens.access_token)
                .send()
                .await
                .map_err(transport)?;
        }

        let status = resp.status();
        if status == StatusCode::UNAUTHORIZED {
            return Err(self.end_unauthorized().await);
        }
        if status.is_success() {
            return Ok(resp);
        }

        let parsed = resp.json::<serde_json::Value>().await.ok();
        let code = parsed.as_ref().and_then(partner_error_code);
        if status == StatusCode::FORBIDDEN {
            return Err(ClientError::Rejected(
                code.unwrap_or("insufficient_scope").to_owned(),
            ));
        }
        Err(ClientError::Transient(format!("HTTP {}", status.as_u16())))
    }

    async fn end_unauthorized(&self) -> ClientError {
        if let Err(e) = self.store.clear_tokens().await {
            log::warn!("alvanista: não deu pra apagar a sessão: {e}");
        }
        self.session_ended().await;
        ClientError::AuthEnded
    }

    async fn send_authed_json(
        &self,
        access_token: &str,
        method: reqwest::Method,
        path: &str,
        body: Option<&serde_json::Value>,
        timeout: Option<Duration>,
    ) -> std::result::Result<
        (
            u16,
            serde_json::Value,
            Option<chrono::DateTime<chrono::Utc>>,
        ),
        MeError,
    > {
        let mut req = self
            .http
            .request(method, format!("{}{path}", self.api))
            .bearer_auth(access_token);
        if let Some(t) = timeout {
            req = req.timeout(t);
        }
        if let Some(b) = body {
            req = req.json(b);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| MeError::Failed(transport(e)))?;
        let server_date = Self::response_server_date(&resp);
        let (status, val) = Self::parse_partner_response(path, resp).await?;
        Ok((status, val, server_date))
    }

    fn response_server_date(resp: &reqwest::Response) -> Option<chrono::DateTime<chrono::Utc>> {
        resp.headers()
            .get(reqwest::header::DATE)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| chrono::DateTime::parse_from_rfc2822(s).ok())
            .map(|dt| dt.with_timezone(&chrono::Utc))
    }

    async fn send_authed_multipart(
        &self,
        access_token: &str,
        method: reqwest::Method,
        path: &str,
        form: reqwest::multipart::Form,
    ) -> std::result::Result<(u16, serde_json::Value), MeError> {
        let resp = self
            .http
            .request(method, format!("{}{path}", self.api))
            .timeout(Duration::from_secs(120))
            .bearer_auth(access_token)
            .multipart(form)
            .send()
            .await
            .map_err(|e| MeError::Failed(transport(e)))?;
        Self::parse_partner_response(path, resp).await
    }

    async fn parse_partner_response(
        path: &str,
        resp: reqwest::Response,
    ) -> std::result::Result<(u16, serde_json::Value), MeError> {
        let status = resp.status();
        let route = path.split('?').next().unwrap_or(path);
        log::debug!("alvanista: {route} respondeu {}", status.as_u16());
        if status == StatusCode::UNAUTHORIZED {
            return Err(MeError::Unauthorized);
        }
        if status == StatusCode::NO_CONTENT {
            return Ok((status.as_u16(), serde_json::Value::Null));
        }
        if status.is_success() {
            let bytes = resp
                .bytes()
                .await
                .map_err(|_| MeError::Failed(ClientError::Transient("resposta ilegível".into())))?;
            if bytes.is_empty() {
                return Ok((status.as_u16(), serde_json::Value::Null));
            }
            let val: serde_json::Value = serde_json::from_slice(&bytes)
                .map_err(|_| MeError::Failed(ClientError::Transient("resposta ilegível".into())))?;
            return Ok((status.as_u16(), val));
        }
        let parsed = resp.json::<serde_json::Value>().await.ok();
        let code = parsed.as_ref().and_then(partner_error_code);
        // A exceção que guarda o corpo é por código de erro, não por rota: um código destes
        // que o servidor passe a dar noutra rota também guarda o corpo lá.
        if (status == StatusCode::SERVICE_UNAVAILABLE
            && matches!(
                code,
                Some(
                    "rom_resolve_disabled"
                        | "netplay_unavailable"
                        | "live_unavailable"
                        | "live_paused"
                        | "billing_unavailable"
                        | "capacity"
                        | "voice_paused"
                        | "reports_unavailable"
                )
            ))
            || (status == StatusCode::INTERNAL_SERVER_ERROR
                && code == Some("billing_not_configured"))
            || (status == StatusCode::NOT_FOUND
                && matches!(
                    code,
                    Some(
                        "game_not_found"
                            | "not_found"
                            | "session_not_found"
                            | "netplay_not_found"
                            | "party_not_found"
                            | "member_not_found"
                            | "voice_disabled"
                    )
                ))
            || (status == StatusCode::TOO_MANY_REQUESTS
                && matches!(code, Some("rate_limited" | "report_limit_reached")))
            || (status.as_u16() == 507 && code == Some("quota_exceeded"))
        {
            return Ok((status.as_u16(), parsed.unwrap_or(serde_json::Value::Null)));
        }
        if status == StatusCode::NOT_FOUND
            || status == StatusCode::TOO_MANY_REQUESTS
            || status.is_server_error()
        {
            return Err(MeError::Failed(ClientError::Transient(format!(
                "{}",
                status.as_u16()
            ))));
        }
        Ok((status.as_u16(), parsed.unwrap_or(serde_json::Value::Null)))
    }

    async fn token_request(&self, form: &[(&str, &str)]) -> Result<Tokens> {
        Ok(self.token_request_scoped(form).await?.0)
    }

    async fn token_request_scoped(
        &self,
        form: &[(&str, &str)],
    ) -> Result<(Tokens, Option<String>)> {
        let resp = self
            .http
            .post(format!("{}/api/partner/oauth/token", self.api))
            .form(form)
            .send()
            .await
            .map_err(transport)?;
        let status = resp.status();
        log::info!("alvanista: /token respondeu {}", status.as_u16());
        if status.is_success() {
            let body: TokenResponse = resp
                .json()
                .await
                .map_err(|_| ClientError::Transient("resposta do /token ilegível".into()))?;
            return Ok((
                Tokens {
                    access_token: body.access_token,
                    refresh_token: body.refresh_token,
                },
                body.scope,
            ));
        }
        Err(classify(status, error_code(resp).await))
    }

    async fn get_me(&self, access_token: &str) -> std::result::Result<Me, MeError> {
        let resp = self
            .http
            .get(format!("{}/api/partner/v1/me", self.api))
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(|e| MeError::Failed(transport(e)))?;
        let status = resp.status();
        log::info!("alvanista: /me respondeu {}", status.as_u16());
        if status == StatusCode::UNAUTHORIZED {
            return Err(MeError::Unauthorized);
        }
        if status.is_success() {
            return resp.json().await.map_err(|_| {
                MeError::Failed(ClientError::Transient("resposta do /me ilegível".into()))
            });
        }
        // Um 404 no /me não é "a conta acabou": pode ser deploy no meio.
        let err = if status == StatusCode::NOT_FOUND {
            ClientError::Transient("not_found".into())
        } else {
            classify(status, error_code(resp).await)
        };
        Err(MeError::Failed(err))
    }

    /// Novidades públicas da tela inicial (`GET /api/partner/v1/home?lang=<lang>`).
    /// Endpoint público: não envia token nem lê o chaveiro.
    pub async fn get_home_feed(&self, lang: &str) -> Result<Vec<HomeFeedItemWire>> {
        let resp = self
            .http
            .get(format!("{}/api/partner/v1/home", self.api))
            .query(&[("lang", lang)])
            .send()
            .await
            .map_err(transport)?;
        let status = resp.status();
        log::debug!("alvanista: /home ({lang}) respondeu {}", status.as_u16());
        if status.is_success() {
            let body: HomeFeedResponseWire = resp
                .json()
                .await
                .map_err(|_| ClientError::Transient("resposta do /home ilegível".into()))?;
            return Ok(body.items);
        }
        if status == StatusCode::NOT_FOUND
            || status == StatusCode::TOO_MANY_REQUESTS
            || status.is_server_error()
        {
            return Err(ClientError::Transient(format!("{}", status.as_u16())));
        }
        Err(classify(status, error_code(resp).await))
    }

    /// Lista pública de artigos e análises (`GET /api/partner/v1/articles`),
    /// com fallback transparente para `GET /api/v1/articles` caso a rota de
    /// parceiro responda `404`. Nunca envia token nem acessa o chaveiro.
    pub async fn get_articles_page(
        &self,
        scope: &str,
        page: u32,
        page_size: u32,
        query: Option<&str>,
        lang: &str,
        site_base: &str,
    ) -> Result<PartnerArticlesResponseWire> {
        let page_str = page.max(1).to_string();
        let size_str = page_size.clamp(1, 40).to_string();
        let mut params: Vec<(&str, &str)> = vec![
            ("scope", scope),
            ("page", &page_str),
            ("page_size", &size_str),
            ("lang", lang),
        ];
        if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
            params.push(("q", q));
        }

        let resp = self
            .http
            .get(format!("{}/api/partner/v1/articles", self.api))
            .query(&params)
            .send()
            .await
            .map_err(transport)?;
        let status = resp.status();
        log::debug!(
            "alvanista: /partner/v1/articles ({scope}, p={page}) respondeu {}",
            status.as_u16()
        );
        if status.is_success() {
            return resp
                .json::<PartnerArticlesResponseWire>()
                .await
                .map_err(|_| ClientError::Transient("resposta de /articles ilegível".into()));
        }
        if status == StatusCode::NOT_FOUND {
            return self
                .get_legacy_articles_fallback(scope, page, page_size, query, site_base)
                .await;
        }
        if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
            return Err(ClientError::Transient(format!("{}", status.as_u16())));
        }
        Err(classify(status, error_code(resp).await))
    }

    async fn get_legacy_articles_fallback(
        &self,
        scope: &str,
        page: u32,
        page_size: u32,
        query: Option<&str>,
        site_base: &str,
    ) -> Result<PartnerArticlesResponseWire> {
        let query = query.map(str::trim).filter(|s| !s.is_empty());
        let Some(q) = query else {
            return self
                .get_legacy_articles_page(scope, page, page_size, None, site_base)
                .await;
        };
        // A `/api/v1/articles` não tem busca por texto: com busca, percorre as
        // primeiras páginas (até `LEGACY_SEARCH_PAGES` × 40 artigos) e filtra
        // aqui, em vez de filtrar só a página pedida e esconder o resto.
        let mut found = Vec::new();
        for p in 1..=LEGACY_SEARCH_PAGES {
            let part = self
                .get_legacy_articles_page(scope, p, 40, Some(q), site_base)
                .await?;
            found.extend(part.items);
            if !part.has_more {
                break;
            }
        }
        let total = found.len() as u64;
        Ok(PartnerArticlesResponseWire {
            items: found,
            total,
            page: 1,
            page_size: page_size.clamp(1, 40),
            has_more: false,
        })
    }

    /// Um artigo com o texto completo (`GET /api/v1/articles/{post_id}`), para
    /// a leitura dentro do ReEmu. A rota não tem documentação pública: o
    /// formato foi conferido na resposta real em 2026-12-17 (o mesmo registro
    /// da listagem). O `post_id` chega já validado (`articles::is_valid_id`).
    pub async fn get_article(&self, post_id: &str) -> Result<LegacyArticleRecordWire> {
        let resp = self
            .http
            .get(format!("{}/api/v1/articles/{post_id}", self.api))
            .send()
            .await
            .map_err(transport)?;
        let status = resp.status();
        if status.is_success() {
            return resp.json().await.map_err(|_| {
                ClientError::Transient("resposta de /v1/articles/{id} ilegível".into())
            });
        }
        if status == StatusCode::NOT_FOUND {
            return Err(ClientError::Rejected("not_found".into()));
        }
        Err(classify(status, error_code(resp).await))
    }

    async fn get_legacy_articles_page(
        &self,
        scope: &str,
        page: u32,
        page_size: u32,
        query: Option<&str>,
        site_base: &str,
    ) -> Result<PartnerArticlesResponseWire> {
        let page_str = page.max(1).to_string();
        let size_str = page_size.clamp(1, 40).to_string();
        let mut params: Vec<(&str, &str)> = vec![("page", &page_str), ("page_size", &size_str)];
        if scope == "featured" {
            params.push(("featured", "true"));
        } else if scope == "reemu" {
            params.push(("tag", "ReEmu"));
        }
        let resp = self
            .http
            .get(format!("{}/api/v1/articles", self.api))
            .query(&params)
            .send()
            .await
            .map_err(transport)?;
        let status = resp.status();
        if status.is_success() {
            let legacy: LegacyArticlesResponseWire = resp
                .json()
                .await
                .map_err(|_| ClientError::Transient("resposta de /v1/articles ilegível".into()))?;
            let server_has_more = legacy.has_more;
            let mut converted =
                super::articles::convert_legacy_articles_page(legacy, query, site_base);
            if query.is_some() {
                // A página filtrada diz `has_more = false`; quem percorre as
                // páginas precisa saber se o servidor ainda tem mais.
                converted.has_more = server_has_more;
            }
            return Ok(converted);
        }
        if status == StatusCode::NOT_FOUND
            || status == StatusCode::TOO_MANY_REQUESTS
            || status.is_server_error()
        {
            return Err(ClientError::Transient(format!("{}", status.as_u16())));
        }
        Err(classify(status, error_code(resp).await))
    }
}

/// Páginas de 40 artigos que a busca percorre na `/api/v1/articles`.
const LEGACY_SEARCH_PAGES: u32 = 5;

/// 401 é o único status que o `/me` trata à parte.
enum MeError {
    Unauthorized,
    Failed(ClientError),
}

fn transport(e: reqwest::Error) -> ClientError {
    ClientError::Transient(e.without_url().to_string())
}

pub(crate) fn partner_error_code(v: &serde_json::Value) -> Option<&str> {
    let err = v.get("error")?;
    err.as_str()
        .or_else(|| err.get("code").and_then(|c| c.as_str()))
}

async fn error_code(resp: reqwest::Response) -> String {
    resp.json::<ErrorBody>()
        .await
        .map(|b| b.error)
        .unwrap_or_default()
}

fn classify(status: StatusCode, code: String) -> ClientError {
    if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
        return ClientError::Transient(format!("{}", status.as_u16()));
    }
    ClientError::Rejected(if code.is_empty() {
        status.as_u16().to_string()
    } else {
        code
    })
}

#[cfg(test)]
mod tests {
    use super::super::store::test_support::*;
    use super::*;
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Debug)]
    struct Req {
        method: String,
        path: String,
        headers: HashMap<String, String>,
        body: String,
    }

    impl Req {
        fn form(&self, key: &str) -> Option<String> {
            url::form_urlencoded::parse(self.body.as_bytes())
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.into_owned())
        }
        fn bearer(&self) -> String {
            self.headers
                .get("authorization")
                .and_then(|h| h.strip_prefix("Bearer "))
                .unwrap_or_default()
                .to_owned()
        }
    }

    /// Alvanista de mentira em `std::net::TcpListener`: uma conexão por vez,
    /// `Connection: close`. Cada requisição vai para `log` (que o chaveiro de
    /// teste também usa, pra provar a ordem).
    struct Fake {
        base: String,
        log: Arc<Mutex<Vec<String>>>,
        reqs: Arc<Mutex<Vec<Req>>>,
        stop: Arc<AtomicBool>,
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
        }
    }

    fn start_fake(
        log: Arc<Mutex<Vec<String>>>,
        handler: impl Fn(&Req) -> (u16, String) + Send + 'static,
    ) -> Fake {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (log2, reqs2, stop2) = (log.clone(), reqs.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stop2.load(Ordering::SeqCst) {
                let Ok((mut s, _)) = listener.accept() else {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    continue;
                };
                s.set_nonblocking(false).unwrap();
                let req = read_req(&mut s);
                let tag = if req.path.contains("token") {
                    format!("POST token {}", req.form("grant_type").unwrap_or_default())
                } else if req.path.ends_with("/me") {
                    format!("GET me {}", req.bearer())
                } else {
                    format!("{} {}", req.method, req.path)
                };
                log2.lock().unwrap().push(tag);
                reqs2.lock().unwrap().push(req.clone());
                let (status, body) = handler(&req);
                let _ = write!(
                    s,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Fake {
            base,
            log,
            reqs,
            stop,
        }
    }

    fn read_req(s: &mut std::net::TcpStream) -> Req {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 2048];
        let (head_end, content_len) = loop {
            let n = s.read(&mut chunk).unwrap();
            buf.extend_from_slice(&chunk[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&buf[..pos]).to_lowercase();
                let len = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                break (pos + 4, len);
            }
            assert!(n > 0, "conexão fechada antes do cabeçalho");
        };
        while buf.len() < head_end + content_len {
            let n = s.read(&mut chunk).unwrap();
            buf.extend_from_slice(&chunk[..n]);
        }
        let text = String::from_utf8_lossy(&buf[..head_end]).into_owned();
        let mut lines = text.lines();
        let mut first = lines.next().unwrap().split_whitespace();
        let (method, path) = (
            first.next().unwrap().to_owned(),
            first.next().unwrap().to_owned(),
        );
        let headers = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_owned()))
            .collect();
        Req {
            method,
            path,
            headers,
            body: String::from_utf8_lossy(&buf[head_end..head_end + content_len]).into_owned(),
        }
    }

    /// Nomes novos por teste: a memória da última rotação é do processo, e
    /// os testes rodam juntos.
    fn names() -> (String, String) {
        use std::sync::atomic::AtomicUsize;
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        (format!("old{n}"), format!("new{n}"))
    }

    const ME_JSON: &str = r#"{"id":"alva_1","username":"toy","avatar_url":null,"hero_url":null,"bio":null,"profile_url":"https://www.alvanista.com/users/toy"}"#;

    fn pair_json(n: &str) -> String {
        format!(
            r#"{{"access_token":"alp_{n}","token_type":"Bearer","expires_in":3600,"refresh_token":"alr_{n}","scope":"profile:read"}}"#
        )
    }

    /// `/me` aceita só o access `alp_new`; o refresh `alr_old` troca por
    /// `new` uma vez (a segunda vez é reuso: `invalid_grant`).
    fn rotating_server(log: Arc<Mutex<Vec<String>>>, old: &str, new: &str) -> Fake {
        let used = Mutex::new(false);
        let (old_refresh, new_access, new) =
            (format!("alr_{old}"), format!("alp_{new}"), new.to_owned());
        start_fake(log, move |req| {
            if req.path.contains("token") {
                let mut used = used.lock().unwrap();
                if req.form("refresh_token").as_deref() == Some(old_refresh.as_str()) && !*used {
                    *used = true;
                    (200, pair_json(&new))
                } else {
                    (400, r#"{"error":"invalid_grant"}"#.into())
                }
            } else if req.bearer() == new_access {
                (200, ME_JSON.into())
            } else {
                (401, r#"{"error":"invalid_token"}"#.into())
            }
        })
    }

    async fn client_for(
        fake: &Fake,
        events: Arc<Mutex<Vec<String>>>,
        seed: Option<&Tokens>,
    ) -> Client {
        let (store, _) = store_with(MemSecrets {
            events: Some(events),
            ..Default::default()
        })
        .await;
        if let Some(t) = seed {
            store.start_session(t, &["profile:read"]).await.unwrap();
            // O save semeado não conta na ordem do teste.
            fake.log.lock().unwrap().clear();
        }
        Client::with_api(fake.base.clone(), store)
    }

    #[tokio::test]
    async fn me_refreshes_once_on_401_and_saves_new_pair_before_retry() {
        let _serial = SERIAL.lock().await;
        let (old, new) = names();
        let log = Arc::new(Mutex::new(Vec::new()));
        let fake = rotating_server(log.clone(), &old, &new);
        let client = client_for(&fake, log.clone(), Some(&tokens(&old))).await;

        let mut t = tokens(&old);
        let me = client.me(&mut t).await.unwrap();

        assert_eq!(me.username, "toy");
        assert_eq!(t, tokens(&new));
        assert_eq!(
            client.store().load_tokens().await.unwrap(),
            Some(tokens(&new))
        );
        // A gravação do par novo vem antes do /me com ele.
        assert_eq!(
            *log.lock().unwrap(),
            [
                format!("GET me alp_{old}"),
                "POST token refresh_token".to_owned(),
                "save".to_owned(),
                format!("GET me alp_{new}")
            ]
        );
        // O espelho foi guardado.
        assert_eq!(
            client.store().mirror_get().await.unwrap().unwrap().username,
            "toy"
        );
    }

    #[tokio::test]
    async fn me_second_401_ends_connection() {
        let _serial = SERIAL.lock().await;
        let (old, new) = names();
        let log = Arc::new(Mutex::new(Vec::new()));
        let new2 = new.clone();
        let fake = start_fake(log.clone(), move |req| {
            if req.path.contains("token") {
                (200, pair_json(&new2))
            } else {
                (401, r#"{"error":"invalid_token"}"#.into())
            }
        });
        let client = client_for(&fake, log.clone(), Some(&tokens(&old))).await;

        let mut t = tokens(&old);
        assert_eq!(client.me(&mut t).await, Err(ClientError::AuthEnded));
        // Renovou uma vez só, e a sessão guardada foi apagada.
        let refreshes = log
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.starts_with("POST token"))
            .count();
        assert_eq!(refreshes, 1);
        assert_eq!(client.store().load_tokens().await.unwrap(), None);
        // A sessão acabou no servidor: sai o marcador.
        assert!(!client.store().has_session().await.unwrap());
    }

    #[tokio::test]
    async fn refresh_invalid_grant_ends_connection() {
        let _serial = SERIAL.lock().await;
        let (old, _new) = names();
        let log = Arc::new(Mutex::new(Vec::new()));
        let fake = start_fake(log.clone(), |req| {
            if req.path.contains("token") {
                (
                    400,
                    r#"{"error":"invalid_grant","error_description":"x"}"#.into(),
                )
            } else {
                (401, r#"{"error":"invalid_token"}"#.into())
            }
        });
        let client = client_for(&fake, log, Some(&tokens(&old))).await;
        let mut t = tokens(&old);
        assert_eq!(client.me(&mut t).await, Err(ClientError::AuthEnded));
        assert_eq!(client.store().load_tokens().await.unwrap(), None);
        // A sessão acabou no servidor: sai o marcador.
        assert!(!client.store().has_session().await.unwrap());
    }

    #[tokio::test]
    async fn transient_failures_keep_the_tokens() {
        let _serial = SERIAL.lock().await;
        let (old, _new) = names();
        for (status, on_refresh) in [
            (503, false),
            (429, false),
            (404, false),
            (503, true),
            (429, true),
        ] {
            let log = Arc::new(Mutex::new(Vec::new()));
            let fake = start_fake(log.clone(), move |req| {
                if req.path.contains("token") {
                    (status, r#"{"error":"temporarily_unavailable"}"#.into())
                } else if on_refresh {
                    (401, r#"{"error":"invalid_token"}"#.into())
                } else {
                    (status, r#"{"error":"x"}"#.into())
                }
            });
            let client = client_for(&fake, log, Some(&tokens(&old))).await;
            let mut t = tokens(&old);
            let err = client.me(&mut t).await.unwrap_err();
            assert!(
                matches!(err, ClientError::Transient(_)),
                "{status}/{on_refresh}: {err:?}"
            );
            assert_eq!(
                client.store().load_tokens().await.unwrap(),
                Some(tokens(&old)),
                "{status}/{on_refresh}"
            );
        }
    }

    #[tokio::test]
    async fn unreachable_server_is_transient() {
        let (old, _new) = names();
        let log = Arc::new(Mutex::new(Vec::new()));
        let fake = start_fake(log.clone(), |_| (200, "{}".into()));
        let base = fake.base.clone();
        drop(fake); // porta fechada
        std::thread::sleep(std::time::Duration::from_millis(50));
        let (store, _) = store_with(MemSecrets::default()).await;
        store.save_tokens(&tokens(&old)).await.unwrap();
        let client = Client::with_api(base, store);
        let mut t = tokens(&old);
        assert!(matches!(
            client.me(&mut t).await,
            Err(ClientError::Transient(_))
        ));
        assert_eq!(
            client.store().load_tokens().await.unwrap(),
            Some(tokens(&old))
        );
    }

    #[tokio::test]
    async fn concurrent_refreshes_spend_the_refresh_token_once() {
        let _serial = SERIAL.lock().await;
        let (old, new) = names();
        let log = Arc::new(Mutex::new(Vec::new()));
        let fake = rotating_server(log.clone(), &old, &new);
        let client = client_for(&fake, log.clone(), Some(&tokens(&old))).await;

        let (mut a, mut b) = (tokens(&old), tokens(&old));
        let (ra, rb) = tokio::join!(client.me(&mut a), client.me(&mut b));
        assert!(ra.is_ok() && rb.is_ok(), "{ra:?} {rb:?}");
        let refreshes = log
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.starts_with("POST token"))
            .count();
        assert_eq!(refreshes, 1);
        assert_eq!(a, tokens(&new));
        assert_eq!(b, tokens(&new));
    }

    #[tokio::test]
    async fn exchange_posts_the_authorization_code_form() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let fake = start_fake(log.clone(), |_| (200, pair_json("x")));
        let client = client_for(&fake, log, None).await;
        let got = client
            .exchange(
                "the-code",
                "the-verifier",
                "http://127.0.0.1:99/callback",
                "dev_1",
            )
            .await
            .unwrap();
        assert_eq!(got, tokens("x"));

        let req = fake.reqs.lock().unwrap()[0].clone();
        assert_eq!(
            (req.method.as_str(), req.path.as_str()),
            ("POST", "/api/partner/oauth/token")
        );
        assert_eq!(
            req.headers.get("content-type").map(String::as_str),
            Some("application/x-www-form-urlencoded")
        );
        assert!(req.headers["user-agent"].starts_with("ReEmu/"));
        for (k, v) in [
            ("grant_type", "authorization_code"),
            ("client_id", "reemu"),
            ("code", "the-code"),
            ("code_verifier", "the-verifier"),
            ("redirect_uri", "http://127.0.0.1:99/callback"),
            ("device_id", "dev_1"),
        ] {
            assert_eq!(req.form(k).as_deref(), Some(v), "{k}");
        }
    }

    #[tokio::test]
    async fn exchange_rejection_is_not_an_ended_connection() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let fake = start_fake(log.clone(), |_| {
            (400, r#"{"error":"invalid_grant"}"#.into())
        });
        let client = client_for(&fake, log, None).await;
        assert_eq!(
            client
                .exchange("c", "v", "http://127.0.0.1:1/callback", "d")
                .await,
            Err(ClientError::Rejected("invalid_grant".into()))
        );
    }

    #[tokio::test]
    async fn revoke_sends_the_refresh_token() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let fake = start_fake(log.clone(), |_| (200, "{}".into()));
        let client = client_for(&fake, log, None).await;
        client.revoke(&tokens("a")).await;
        let req = fake.reqs.lock().unwrap()[0].clone();
        assert_eq!(req.path, "/api/partner/oauth/revoke");
        assert_eq!(req.form("token").as_deref(), Some("alr_a"));
        assert_eq!(req.form("client_id").as_deref(), Some("reemu"));
    }

    #[tokio::test]
    async fn refresh_survives_a_keyring_that_cannot_be_written() {
        let _serial = SERIAL.lock().await;
        let (old, new) = names();
        let log = Arc::new(Mutex::new(Vec::new()));
        let fake = rotating_server(log.clone(), &old, &new);
        let (store, secrets) = store_with(MemSecrets::default()).await;
        store.save_tokens(&tokens(&old)).await.unwrap();
        // O chaveiro continua com o par velho, e nada mais grava nele.
        secrets.readonly.store(true, Ordering::SeqCst);
        let client = Client::with_api(fake.base.clone(), store);

        let mut t = tokens(&old);
        client.me(&mut t).await.unwrap();
        assert_eq!(t, tokens(&new));
        // Quem ainda segura o par velho recebe o novo, nunca o velho.
        assert_eq!(client.refresh(&tokens(&old)).await, Ok(tokens(&new)));
        let spent = log
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.starts_with("POST token"))
            .count();
        assert_eq!(spent, 1);
    }

    /// Quem pediu a renovação desiste antes de o servidor responder (o prazo
    /// de antes de abrir um jogo). O servidor já trocou o par: o novo é gravado
    /// assim mesmo, e o refresh velho nunca é usado de novo.
    #[tokio::test]
    async fn a_refresh_whose_caller_gives_up_still_stores_the_new_pair() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let _serial = SERIAL.lock().await;
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/partner/oauth/token"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({
                        "access_token": "alp_late", "refresh_token": "alr_late",
                        "token_type": "Bearer", "expires_in": 3600
                    }))
                    .set_delay(Duration::from_millis(400)),
            )
            .expect(1)
            .mount(&server)
            .await;
        let (store, _secrets) = store_with(MemSecrets::default()).await;
        store
            .start_session(&tokens("early"), &["profile:read"])
            .await
            .unwrap();
        let client = Client::with_api(server.uri(), store.clone());

        let gave_up =
            tokio::time::timeout(Duration::from_millis(50), client.refresh(&tokens("early"))).await;
        assert!(gave_up.is_err(), "devia ter desistido antes da resposta");
        let mut stored = None;
        for _ in 0..100 {
            stored = store.load_tokens().await.unwrap();
            if stored == Some(tokens("late")) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(stored, Some(tokens("late")));
        assert!(store.has_session().await.unwrap());
        // Quem ainda segura o par velho recebe o novo, sem gastar o refresh de novo.
        assert_eq!(client.refresh(&tokens("early")).await, Ok(tokens("late")));
    }

    #[tokio::test]
    async fn rotated_pair_survives_failed_saves_in_memory() {
        let _serial = SERIAL.lock().await;
        let (old, new) = names();
        let log = Arc::new(Mutex::new(Vec::new()));
        let fake = rotating_server(log.clone(), &old, &new);
        // Chaveiro sem gravar.
        let db = db::connect_in_memory().await.unwrap();
        db.close().await;
        let secrets = Arc::new(MemSecrets::default());
        let store = Store::new(db, secrets.clone());
        let client = Client::with_api(fake.base.clone(), store);
        secrets.readonly.store(true, Ordering::SeqCst);

        // O par velho nunca foi gravado aqui; o chamador o traz na mão.
        let mut t = tokens(&old);
        client.me(&mut t).await.unwrap();
        assert_eq!(t, tokens(&new));
        // Nada foi gravado, mas a memória do processo entrega o par novo.
        assert_eq!(client.refresh(&tokens(&old)).await, Ok(tokens(&new)));
    }

    #[tokio::test]
    async fn refresh_never_rewrites_an_older_in_memory_pair_over_a_newer_stored_one() {
        let _serial = SERIAL.lock().await;
        let (old, new) = names();
        let (other, _) = names();
        let log = Arc::new(Mutex::new(Vec::new()));
        let fake = start_fake(log.clone(), |_| {
            (400, r#"{"error":"invalid_grant"}"#.into())
        });
        let (store, _) = store_with(MemSecrets::default()).await;
        // Este processo trocou old -> new e gravou.
        super::super::store::remember_rotation(&format!("alr_{old}"), &tokens(&new));
        store.save_tokens(&tokens(&new)).await.unwrap();
        // Outra instância do ReEmu renovou new -> other e gravou depois.
        store.save_tokens(&tokens(&other)).await.unwrap();
        let client = Client::with_api(fake.base.clone(), store);

        // Quem ainda segura old recebe o par guardado, que é mais novo, e o
        // new (refresh já gasto pela outra instância) não volta pro disco.
        assert_eq!(client.refresh(&tokens(&old)).await, Ok(tokens(&other)));
        assert_eq!(
            client.store().load_tokens().await.unwrap(),
            Some(tokens(&other))
        );
        assert!(log.lock().unwrap().is_empty(), "{:?}", log.lock().unwrap());
    }

    #[tokio::test]
    async fn refresh_rewrites_the_in_memory_pair_over_an_older_stored_one() {
        let _serial = SERIAL.lock().await;
        let (old, new) = names();
        let log = Arc::new(Mutex::new(Vec::new()));
        let fake = start_fake(log.clone(), |_| {
            (400, r#"{"error":"invalid_grant"}"#.into())
        });
        let (store, _) = store_with(MemSecrets::default()).await;
        // O par velho está guardado; a troca old -> new veio depois e a
        // gravação dela falhou.
        store.save_tokens(&tokens(&old)).await.unwrap();
        super::super::store::remember_rotation(&format!("alr_{old}"), &tokens(&new));
        let client = Client::with_api(fake.base.clone(), store);

        assert_eq!(client.refresh(&tokens(&old)).await, Ok(tokens(&new)));
        assert_eq!(
            client.store().load_tokens().await.unwrap(),
            Some(tokens(&new))
        );
        assert!(log.lock().unwrap().is_empty(), "{:?}", log.lock().unwrap());
    }

    #[tokio::test]
    async fn disconnect_forgets_every_rotation_and_never_rewrites_a_dead_pair() {
        let _serial = SERIAL.lock().await;
        let (old0, p1) = names();
        let (_, p2) = names();
        let log = Arc::new(Mutex::new(Vec::new()));
        let fake = start_fake(log.clone(), |_| {
            (400, r#"{"error":"invalid_grant"}"#.into())
        });
        let (store, _) = store_with(MemSecrets::default()).await;
        // Cadeia old0 -> P1 -> P2; P2 é o par guardado.
        super::super::store::remember_rotation(&format!("alr_{old0}"), &tokens(&p1));
        super::super::store::remember_rotation(&format!("alr_{p1}"), &tokens(&p2));
        store.save_tokens(&tokens(&p2)).await.unwrap();
        let client = Client::with_api(fake.base.clone(), store);
        assert_eq!(client.refresh(&tokens(&old0)).await, Ok(tokens(&p2)));

        client.store().clear_tokens().await.unwrap();
        // Uma conta nova entra.
        let (fresh, _) = names();
        client
            .store()
            .start_session(&tokens(&fresh), &["profile:read"])
            .await
            .unwrap();

        // Quem ainda segura old0 não recebe P1 nem P2, e nada é regravado.
        let got = client.refresh(&tokens(&old0)).await;
        assert!(!matches!(got, Ok(ref t) if *t == tokens(&p1) || *t == tokens(&p2)));
        assert_eq!(
            client.store().load_tokens().await.unwrap(),
            Some(tokens(&fresh))
        );
    }

    #[tokio::test]
    async fn start_session_forgets_rotations_of_the_previous_session() {
        let _serial = SERIAL.lock().await;
        let (old0, p1) = names();
        let (store, _) = store_with(MemSecrets::default()).await;
        super::super::store::remember_rotation(&format!("alr_{old0}"), &tokens(&p1));
        let (fresh, _) = names();
        store
            .start_session(&tokens(&fresh), &["profile:read"])
            .await
            .unwrap();
        assert_eq!(
            super::super::store::rotated_from(&format!("alr_{old0}")),
            None
        );
        assert_eq!(store.load_tokens().await.unwrap(), Some(tokens(&fresh)));
    }

    #[test]
    fn me_parses_entitlements_and_tolerates_their_absence() {
        let with: Me = serde_json::from_str(
            r#"{"id":"a","username":"u","profile_url":"https://x/u","entitlements":{"save_sync":true}}"#,
        )
        .unwrap();
        assert_eq!(
            with.entitlements,
            Some(Entitlements {
                save_sync: true,
                live: None
            })
        );
        let without: Me =
            serde_json::from_str(r#"{"id":"a","username":"u","profile_url":"https://x/u"}"#)
                .unwrap();
        assert_eq!(without.entitlements, None);
    }

    const ME_WITH_LIVE: &str = r#"{"id":"alva_1","username":"toy","avatar_url":null,"hero_url":null,"bio":null,"profile_url":"https://www.alvanista.com/users/toy","card":null,"entitlements":{"save_sync":true,"live":{"enabled":true,"unlimited":false,"promo":false,"max_seconds":180}}}"#;
    const ME_LIVE_OFF: &str = r#"{"id":"alva_1","username":"toy","avatar_url":null,"hero_url":null,"bio":null,"profile_url":"https://www.alvanista.com/users/toy","card":null,"entitlements":{"save_sync":true,"live":{"enabled":false}}}"#;
    const ME_OLD_SERVER: &str = r#"{"id":"alva_1","username":"toy","avatar_url":null,"hero_url":null,"bio":null,"profile_url":"https://www.alvanista.com/users/toy","card":null,"entitlements":{"save_sync":true}}"#;

    #[test]
    fn me_reads_the_live_entitlement() {
        let me: Me = serde_json::from_str(ME_WITH_LIVE).unwrap();
        assert_eq!(
            me.entitlements.unwrap().live,
            Some(LiveEntitlement {
                enabled: true,
                unlimited: Some(false),
                promo: Some(false),
                max_seconds: Some(180)
            })
        );
    }

    #[test]
    fn me_reads_a_disabled_live_entitlement() {
        let me: Me = serde_json::from_str(ME_LIVE_OFF).unwrap();
        assert_eq!(
            me.entitlements.unwrap().live,
            Some(LiveEntitlement {
                enabled: false,
                unlimited: None,
                promo: None,
                max_seconds: None
            })
        );
    }

    #[test]
    fn me_without_the_live_key_still_parses() {
        let me: Me = serde_json::from_str(ME_OLD_SERVER).unwrap();
        let ent = me.entitlements.unwrap();
        assert_eq!(ent.live, None);
        assert!(ent.save_sync);
    }

    #[tokio::test]
    async fn authed_json_refreshes_once_on_401() {
        let _serial = SERIAL.lock().await;
        let (old, new) = names();
        let log = Arc::new(Mutex::new(Vec::new()));
        let old_refresh = format!("alr_{old}");
        let new_access = format!("alp_{new}");
        let new2 = new.clone();
        let used = Mutex::new(false);
        let fake = start_fake(log.clone(), move |req| {
            if req.path.contains("token") {
                let mut used = used.lock().unwrap();
                if req.form("refresh_token").as_deref() == Some(old_refresh.as_str()) && !*used {
                    *used = true;
                    (200, pair_json(&new2))
                } else {
                    (400, r#"{"error":"invalid_grant"}"#.into())
                }
            } else if req.bearer() == new_access {
                (
                    200,
                    r#"{"results":[{"id":"r1","status":"unknown"}]}"#.into(),
                )
            } else {
                (401, r#"{"error":"invalid_token"}"#.into())
            }
        });
        let client = client_for(&fake, log.clone(), Some(&tokens(&old))).await;

        let payload = serde_json::json!({"items": [{"id": "r1", "system": "nes"}]});
        let (status, body) = client
            .authed_json(
                reqwest::Method::POST,
                "/api/partner/v1/games/resolve",
                Some(&payload),
            )
            .await
            .unwrap();

        assert_eq!(status, 200);
        assert_eq!(body["results"][0]["id"], "r1");
        assert_eq!(
            client.store().load_tokens().await.unwrap(),
            Some(tokens(&new))
        );
        let refreshes = log
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.starts_with("POST token"))
            .count();
        assert_eq!(refreshes, 1);
    }

    #[tokio::test]
    async fn authed_json_returns_4xx_body() {
        let _serial = SERIAL.lock().await;
        let (old, _) = names();
        let log = Arc::new(Mutex::new(Vec::new()));
        let fake = start_fake(log.clone(), |req| {
            if req.path.ends_with("/disabled") {
                (503, r#"{"error":{"code":"rom_resolve_disabled"}}"#.into())
            } else if req.path.ends_with("/missing-game") {
                (404, r#"{"error":{"code":"game_not_found"}}"#.into())
            } else {
                (
                    400,
                    r#"{"error":{"code":"validation_failed","message":"bad batch"}}"#.into(),
                )
            }
        });
        let client = client_for(&fake, log, Some(&tokens(&old))).await;

        let (status, body) = client
            .authed_json(reqwest::Method::POST, "/api/partner/v1/games/resolve", None)
            .await
            .unwrap();
        assert_eq!(status, 400);
        assert_eq!(body["error"]["code"], "validation_failed");

        let (status_503, body_503) = client
            .authed_json(
                reqwest::Method::POST,
                "/api/partner/v1/games/disabled",
                None,
            )
            .await
            .unwrap();
        assert_eq!(status_503, 503);
        assert_eq!(body_503["error"]["code"], "rom_resolve_disabled");

        let (status_404, body_404) = client
            .authed_json(
                reqwest::Method::POST,
                "/api/partner/v1/games/missing-game",
                None,
            )
            .await
            .unwrap();
        assert_eq!(status_404, 404);
        assert_eq!(body_404["error"]["code"], "game_not_found");
    }

    #[tokio::test]
    async fn authed_json_second_401_ends_session() {
        let _serial = SERIAL.lock().await;
        let (old, new) = names();
        let log = Arc::new(Mutex::new(Vec::new()));
        let new2 = new.clone();
        let fake = start_fake(log.clone(), move |req| {
            if req.path.contains("token") {
                (200, pair_json(&new2))
            } else {
                (401, r#"{"error":"invalid_token"}"#.into())
            }
        });
        let client = client_for(&fake, log.clone(), Some(&tokens(&old))).await;

        let got = client
            .authed_json(
                reqwest::Method::GET,
                "/api/partner/v1/games/search?q=x",
                None,
            )
            .await;
        assert_eq!(got, Err(ClientError::AuthEnded));
        let refreshes = log
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.starts_with("POST token"))
            .count();
        assert_eq!(refreshes, 1);
        assert_eq!(client.store().load_tokens().await.unwrap(), None);
        assert!(!client.store().has_session().await.unwrap());
    }
}
