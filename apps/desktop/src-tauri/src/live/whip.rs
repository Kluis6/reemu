//! Cliente WHIP do app: abre a sessão com o servidor de mídia (POST da oferta SDP,
//! resposta SDP e URL do recurso) e a encerra (DELETE do recurso).
//! A URL do WHIP carrega a credencial de publicação, então nenhum erro, log, `Display`
//! ou `Debug` deste módulo pode conter a URL, o bearer ou o SDP: os erros são só códigos
//! e nunca repassam o texto do `reqwest`, cuja mensagem inclui a URL. O cabeçalho
//! `Authorization` é montado antes do pedido e marcado como sensível.

use std::time::Duration;

use reqwest::header::{HeaderValue, AUTHORIZATION, CONTENT_TYPE, LOCATION};
use reqwest::StatusCode;

/// Tamanho máximo aceito para o SDP de resposta (o real tem poucos KB).
const MAX_ANSWER_BYTES: usize = 64 * 1024;

/// Resposta do servidor à oferta. Guarda o SDP, por isso não deriva `Debug`.
pub struct WhipAnswer {
    pub sdp: String,
    /// URL do recurso (cabeçalho `Location`), já absoluta e sem usuário nem senha. É o alvo
    /// do DELETE.
    pub resource: Option<String>,
}

impl std::fmt::Debug for WhipAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WhipAnswer").finish_non_exhaustive()
    }
}

/// Falhas do WHIP. Não carregam texto de fora: só o código HTTP, quando há.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WhipError {
    #[error("o servidor de mídia recusou a transmissão (HTTP {0})")]
    Status(u16),
    #[error("sem resposta do servidor de mídia")]
    Network,
    #[error("resposta inválida do servidor de mídia")]
    BadAnswer,
    /// A credencial de envio não pode virar um cabeçalho. Sem o texto dela: nenhum pedido saiu.
    #[error("a credencial de envio não é válida")]
    BadCredential,
}

/// O único jeito de fazer um POST ou um DELETE de WHIP: prazo de 10 s por pedido, sem seguir
/// redirecionamento (um redirecionamento levaria a credencial a outro endereço). Não há cliente
/// reserva se a construção falhar: um cliente padrão seguiria redirecionamentos. Embrulha um
/// `reqwest::Client`, que é uma alça compartilhada, então clonar é barato. Não deriva `Debug`.
#[derive(Clone)]
pub struct WhipClient {
    http: reqwest::Client,
}

impl WhipClient {
    pub fn new() -> Result<WhipClient, WhipError> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| WhipError::Network)?;
        Ok(WhipClient { http })
    }

    /// Envia a oferta e devolve a resposta SDP. Só o 201 é sucesso. Um `Location` de outra
    /// origem é descartado (`resource` fica `None`): a credencial não sai da origem da oferta. O
    /// recurso guardado nunca leva usuário nem senha. Uma credencial que não é valor de
    /// cabeçalho válido é `BadCredential`, sem pedido nenhum.
    ///
    /// Um 201 com recurso cujo corpo é recusado devolve o erro da leitura, e o recurso, que o
    /// servidor já criou, é apagado com a mesma credencial: melhor esforço, numa tarefa do
    /// runtime, sem esperar o DELETE.
    pub async fn post_offer(
        &self,
        url: &str,
        bearer: Option<&str>,
        offer: &str,
    ) -> Result<WhipAnswer, WhipError> {
        let base = url::Url::parse(url).map_err(|_| WhipError::BadAnswer)?;
        let auth = authorization(bearer)?;
        let mut req = self
            .http
            .post(base.clone())
            .header(CONTENT_TYPE, "application/sdp")
            .body(offer.to_owned());
        if let Some(value) = auth {
            req = req.header(AUTHORIZATION, value);
        }
        let resp = req.send().await.map_err(|_| WhipError::Network)?;
        let status = resp.status();
        if !status.is_success() {
            return Err(WhipError::Status(status.as_u16()));
        }
        if status != StatusCode::CREATED {
            return Err(WhipError::BadAnswer);
        }
        let resource = resp
            .headers()
            .get(LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|loc| resource_from(&base, loc));
        match read_answer(resp).await {
            Ok(sdp) => Ok(WhipAnswer { sdp, resource }),
            Err(e) => {
                // Sem uma resposta aceita, ninguém mais apagaria o recurso.
                if let Some(resource) = resource {
                    self.delete_detached(resource, bearer.map(str::to_owned));
                }
                Err(e)
            }
        }
    }

    /// O DELETE de `resource` numa tarefa do runtime, sem esperar. A falha é só registrada, sem
    /// a URL: `WhipError` não a carrega.
    fn delete_detached(&self, resource: String, bearer: Option<String>) {
        let http = self.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = http.delete(&resource, bearer.as_deref()).await {
                log::warn!(target: "live", "transmissão: o recurso WHIP não foi apagado ({e})");
            }
        });
    }

    /// Encerra a sessão. Aceita 200, 204 e 404: depois de parar o publicador o servidor
    /// já pode ter soltado a sessão. Uma credencial que não é valor de cabeçalho válido é
    /// `BadCredential`, sem pedido nenhum.
    pub async fn delete(&self, resource: &str, bearer: Option<&str>) -> Result<(), WhipError> {
        let target = url::Url::parse(resource).map_err(|_| WhipError::BadAnswer)?;
        let auth = authorization(bearer)?;
        let mut req = self.http.delete(target);
        if let Some(value) = auth {
            req = req.header(AUTHORIZATION, value);
        }
        let resp = req.send().await.map_err(|_| WhipError::Network)?;
        match resp.status().as_u16() {
            200 | 204 | 404 => Ok(()),
            code => Err(WhipError::Status(code)),
        }
    }
}

/// O recurso a guardar a partir do cabeçalho `Location`, resolvido contra a URL do POST.
/// `None` quando o cabeçalho está em branco, não resolve ou aponta para outra origem
/// (esquema, host ou porta diferentes).
fn resource_from(base: &url::Url, location: &str) -> Option<String> {
    let location = location.trim();
    if location.is_empty() {
        return None;
    }
    let mut target = base.join(location).ok()?;
    if target.origin() != base.origin() {
        return None;
    }
    // O recurso guardado nunca leva usuário nem senha.
    target.set_username("").ok()?;
    target.set_password(None).ok()?;
    Some(target.into())
}

/// O valor do cabeçalho `Authorization`, montado antes de qualquer pedido e marcado como
/// sensível. Uma credencial que não é valor de cabeçalho válido (uma quebra de linha, por
/// exemplo) é `BadCredential`, e nenhum pedido sai.
fn authorization(bearer: Option<&str>) -> Result<Option<HeaderValue>, WhipError> {
    let Some(token) = bearer else {
        return Ok(None);
    };
    let mut value =
        HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| WhipError::BadCredential)?;
    value.set_sensitive(true);
    Ok(Some(value))
}

/// Lê o corpo da resposta até `MAX_ANSWER_BYTES`, parando ao passar do limite, e só
/// aceita um SDP (começa com `v=0`, ignorando espaço no início).
async fn read_answer(mut resp: reqwest::Response) -> Result<String, WhipError> {
    if resp
        .content_length()
        .is_some_and(|len| len > MAX_ANSWER_BYTES as u64)
    {
        return Err(WhipError::BadAnswer);
    }
    let mut body: Vec<u8> = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|_| WhipError::Network)? {
        if body.len() + chunk.len() > MAX_ANSWER_BYTES {
            return Err(WhipError::BadAnswer);
        }
        body.extend_from_slice(&chunk);
    }
    let sdp = String::from_utf8(body).map_err(|_| WhipError::BadAnswer)?;
    if !sdp.trim_start().starts_with("v=0") {
        return Err(WhipError::BadAnswer);
    }
    Ok(sdp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, header_exists, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const SDP: &str = "v=0\r\ns=answer\r\n";
    const OFFER: &str = "v=0\r\ns=offer\r\n";

    fn whip_url(server: &MockServer) -> String {
        format!("{}/live/x/whip", server.uri())
    }

    fn created(location: Option<&str>) -> ResponseTemplate {
        let mut r = ResponseTemplate::new(201).set_body_string(SDP);
        if let Some(l) = location {
            r = r.insert_header("Location", l);
        }
        r
    }

    #[tokio::test]
    async fn post_sends_the_offer_as_sdp() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/live/x/whip"))
            .and(header("content-type", "application/sdp"))
            .and(wiremock::matchers::body_string(OFFER))
            .respond_with(created(None))
            .expect(1)
            .mount(&server)
            .await;
        let answer = WhipClient::new()
            .unwrap()
            .post_offer(&whip_url(&server), None, OFFER)
            .await
            .unwrap();
        assert_eq!(answer.sdp, SDP);
    }

    #[tokio::test]
    async fn bearer_goes_only_in_the_header() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(created(None))
            .mount(&server)
            .await;
        let http = WhipClient::new().unwrap();
        http.post_offer(&whip_url(&server), Some("abc"), OFFER)
            .await
            .unwrap();
        http.post_offer(&whip_url(&server), None, OFFER)
            .await
            .unwrap();
        let reqs = server.received_requests().await.unwrap();
        assert_eq!(reqs.len(), 2);
        assert_eq!(
            reqs[0]
                .headers
                .get("authorization")
                .unwrap()
                .to_str()
                .unwrap(),
            "Bearer abc"
        );
        assert!(reqs[0].url.query().is_none());
        assert!(!reqs[0].url.as_str().contains("abc"));
        assert!(reqs[1].headers.get("authorization").is_none());
    }

    #[tokio::test]
    async fn relative_location_becomes_absolute() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/live/x/whip"))
            .respond_with(created(Some("/live/x/whip/123")))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/abs"))
            .respond_with(created(Some(&format!("{}/res/9", server.uri()))))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/none"))
            .respond_with(created(None))
            .mount(&server)
            .await;
        let http = WhipClient::new().unwrap();
        let rel = http
            .post_offer(&whip_url(&server), None, OFFER)
            .await
            .unwrap();
        assert_eq!(
            rel.resource,
            Some(format!("{}/live/x/whip/123", server.uri()))
        );
        let abs = http
            .post_offer(&format!("{}/abs", server.uri()), None, OFFER)
            .await
            .unwrap();
        assert_eq!(
            abs.resource.as_deref(),
            Some(format!("{}/res/9", server.uri()).as_str())
        );
        let none = http
            .post_offer(&format!("{}/none", server.uri()), None, OFFER)
            .await
            .unwrap();
        assert_eq!(none.resource, None);
    }

    #[tokio::test]
    async fn a_location_on_another_host_is_dropped() {
        let server = MockServer::start().await;
        let other_port = server.address().port().wrapping_add(1);
        let own_other_port = format!("http://127.0.0.1:{other_port}/live/x/whip/123");
        let http = WhipClient::new().unwrap();
        for loc in [
            "http://203.0.113.9/live/x/whip/123".to_string(),
            own_other_port,
        ] {
            server.reset().await;
            Mock::given(method("POST"))
                .respond_with(created(Some(&loc)))
                .mount(&server)
                .await;
            let answer = http
                .post_offer(&whip_url(&server), Some("abc"), OFFER)
                .await
                .unwrap();
            assert_eq!(answer.resource, None, "{loc}");
        }
    }

    #[tokio::test]
    async fn an_oversized_answer_is_refused() {
        let server = MockServer::start().await;
        let body = format!("v=0\r\n{}", "a".repeat(MAX_ANSWER_BYTES + 1));
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(201).set_body_string(body))
            .mount(&server)
            .await;
        let err = WhipClient::new()
            .unwrap()
            .post_offer(&whip_url(&server), None, OFFER)
            .await
            .unwrap_err();
        assert_eq!(err, WhipError::BadAnswer);
    }

    #[tokio::test]
    async fn a_non_sdp_answer_is_refused() {
        let http = WhipClient::new().unwrap();
        for body in ["<html>erro</html>", "{\"error\":\"x\"}"] {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .respond_with(ResponseTemplate::new(201).set_body_string(body))
                .mount(&server)
                .await;
            let err = http
                .post_offer(&whip_url(&server), None, OFFER)
                .await
                .unwrap_err();
            assert_eq!(err, WhipError::BadAnswer, "{body}");
        }
    }

    /// Os DELETE que o servidor recebeu, esperando até que um deles vá a `until` por no máximo
    /// `ceiling`.
    async fn deletes_until(
        server: &MockServer,
        until: &str,
        ceiling: Duration,
    ) -> Vec<wiremock::Request> {
        let end = tokio::time::Instant::now() + ceiling;
        loop {
            let deletes: Vec<wiremock::Request> = server
                .received_requests()
                .await
                .unwrap_or_default()
                .into_iter()
                .filter(|r| r.method.as_str() == "DELETE")
                .collect();
            if deletes.iter().any(|r| r.url.path() == until) || tokio::time::Instant::now() >= end {
                return deletes;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// Um 201 com recurso e um corpo que não é SDP: o erro é o da resposta, e o recurso que o
    /// servidor criou recebe um DELETE com a mesma credencial, só no cabeçalho.
    #[tokio::test]
    async fn a_refused_answer_deletes_the_resource() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(
                ResponseTemplate::new(201)
                    .insert_header("Location", "/whip/sessao-1")
                    .set_body_string("<html>erro</html>"),
            )
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .respond_with(ResponseTemplate::new(204))
            .mount(&server)
            .await;
        let err = WhipClient::new()
            .unwrap()
            .post_offer(&whip_url(&server), Some("tok"), OFFER)
            .await
            .unwrap_err();
        assert_eq!(err, WhipError::BadAnswer);
        let deletes = deletes_until(&server, "/whip/sessao-1", Duration::from_secs(5)).await;
        assert!(
            !deletes.is_empty(),
            "o recurso da resposta recusada não recebeu DELETE"
        );
        assert_eq!(deletes.len(), 1, "mais de um DELETE");
        let delete = &deletes[0];
        assert!(
            delete.url.path() == "/whip/sessao-1",
            "o DELETE não foi ao recurso da resposta"
        );
        let auth = delete
            .headers
            .get("authorization")
            .and_then(|v| v.to_str().ok());
        assert!(
            auth == Some("Bearer tok"),
            "o DELETE não levou a credencial no cabeçalho"
        );
        assert!(
            delete.url.query().is_none() && !delete.url.as_str().contains("tok"),
            "a credencial foi para o endereço do DELETE"
        );
    }

    /// O mesmo sem `Location`: o erro é o da resposta, e sem recurso conhecido nenhum DELETE sai.
    #[tokio::test]
    async fn a_refused_answer_without_a_location_deletes_nothing() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/live/x/whip"))
            .respond_with(ResponseTemplate::new(201).set_body_string("<html>erro</html>"))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/sentinela"))
            .respond_with(
                ResponseTemplate::new(201)
                    .insert_header("Location", "/fim")
                    .set_body_string("<html>erro</html>"),
            )
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .respond_with(ResponseTemplate::new(204))
            .mount(&server)
            .await;
        let http = WhipClient::new().unwrap();
        let err = http
            .post_offer(&whip_url(&server), Some("tok"), OFFER)
            .await
            .unwrap_err();
        assert_eq!(err, WhipError::BadAnswer);
        // Para saber que nenhum DELETE vem a caminho, uma resposta recusada com recurso vem
        // depois, de sentinela: quando o DELETE dela chega, o que viesse da primeira já teria
        // chegado.
        let sentinel = http
            .post_offer(&format!("{}/sentinela", server.uri()), Some("tok"), OFFER)
            .await
            .unwrap_err();
        assert_eq!(sentinel, WhipError::BadAnswer);
        let deletes = deletes_until(&server, "/fim", Duration::from_secs(5)).await;
        assert!(
            deletes.iter().any(|r| r.url.path() == "/fim"),
            "o sentinela não chegou"
        );
        assert_eq!(
            deletes.len(),
            1,
            "uma resposta recusada sem recurso mandou DELETE"
        );
    }

    #[tokio::test]
    async fn a_blank_location_is_absent() {
        let http = WhipClient::new().unwrap();
        for loc in ["", "   "] {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .respond_with(created(Some(loc)))
                .mount(&server)
                .await;
            let answer = http
                .post_offer(&whip_url(&server), None, OFFER)
                .await
                .unwrap();
            assert_eq!(answer.resource, None, "{loc:?}");
        }
    }

    #[tokio::test]
    async fn refusals_keep_the_code() {
        let http = WhipClient::new().unwrap();
        for code in [401u16, 403, 404, 503] {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .respond_with(ResponseTemplate::new(code))
                .mount(&server)
                .await;
            let err = http
                .post_offer(&whip_url(&server), None, OFFER)
                .await
                .unwrap_err();
            assert_eq!(err, WhipError::Status(code));
        }
    }

    #[tokio::test]
    async fn other_success_codes_are_not_accepted() {
        let http = WhipClient::new().unwrap();
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/ok200"))
            .respond_with(ResponseTemplate::new(200).set_body_string(SDP))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/empty"))
            .respond_with(ResponseTemplate::new(201))
            .mount(&server)
            .await;
        let a = http
            .post_offer(&format!("{}/ok200", server.uri()), None, OFFER)
            .await;
        assert_eq!(a.unwrap_err(), WhipError::BadAnswer);
        let b = http
            .post_offer(&format!("{}/empty", server.uri()), None, OFFER)
            .await;
        assert_eq!(b.unwrap_err(), WhipError::BadAnswer);
    }

    #[tokio::test]
    async fn redirects_are_not_followed() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/live/x/whip"))
            .respond_with(ResponseTemplate::new(307).insert_header("Location", "/elsewhere"))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/elsewhere"))
            .respond_with(created(None))
            .expect(0)
            .mount(&server)
            .await;
        let err = WhipClient::new()
            .unwrap()
            .post_offer(&whip_url(&server), Some("abc"), OFFER)
            .await
            .unwrap_err();
        assert_eq!(err, WhipError::Status(307));
        let reqs = server.received_requests().await.unwrap();
        assert!(reqs.iter().all(|r| r.url.path() != "/elsewhere"));
    }

    #[tokio::test]
    async fn dead_server_is_network() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let err = WhipClient::new()
            .unwrap()
            .post_offer(&format!("http://127.0.0.1:{port}/whip"), None, OFFER)
            .await
            .unwrap_err();
        assert_eq!(err, WhipError::Network);
    }

    #[tokio::test]
    async fn delete_accepts_gone_sessions() {
        let http = WhipClient::new().unwrap();
        for code in [200u16, 204, 404] {
            let server = MockServer::start().await;
            Mock::given(method("DELETE"))
                .and(header_exists("authorization"))
                .respond_with(ResponseTemplate::new(code))
                .expect(1)
                .mount(&server)
                .await;
            let target = format!("{}/res/1", server.uri());
            assert_eq!(http.delete(&target, Some("abc")).await, Ok(()));
            let reqs = server.received_requests().await.unwrap();
            assert_eq!(
                reqs[0]
                    .headers
                    .get("authorization")
                    .unwrap()
                    .to_str()
                    .unwrap(),
                "Bearer abc"
            );
        }
        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .respond_with(ResponseTemplate::new(500))
            .mount(&server)
            .await;
        let target = format!("{}/res/1", server.uri());
        assert_eq!(
            http.delete(&target, None).await,
            Err(WhipError::Status(500))
        );
    }

    #[tokio::test]
    async fn a_bearer_that_is_not_a_legal_header_is_a_bad_credential() {
        let server = MockServer::start().await;
        Mock::given(wiremock::matchers::any())
            .respond_with(created(None))
            .mount(&server)
            .await;
        let http = WhipClient::new().unwrap();
        let bearer = Some("linha\nquebrada");
        let posted = http.post_offer(&whip_url(&server), bearer, OFFER).await;
        let deleted = http
            .delete(&format!("{}/res/1", server.uri()), bearer)
            .await;
        assert_eq!(posted.unwrap_err(), WhipError::BadCredential);
        assert_eq!(deleted, Err(WhipError::BadCredential));
        assert!(server.received_requests().await.unwrap().is_empty());
    }

    fn base(url: &str) -> url::Url {
        url::Url::parse(url).unwrap()
    }

    #[test]
    fn a_location_with_user_and_password_loses_them() {
        let resource = resource_from(&base("http://host/x"), "http://user:pass@host/r");
        assert_eq!(resource.as_deref(), Some("http://host/r"));
    }

    #[test]
    fn a_location_on_another_scheme_is_dropped() {
        assert_eq!(resource_from(&base("http://h/x"), "https://h/r"), None);
    }

    #[test]
    fn a_location_with_the_explicit_default_port_is_the_same_origin() {
        let resource = resource_from(&base("http://h/x"), "http://h:80/r");
        assert_eq!(resource.as_deref(), Some("http://h/r"));
    }

    /// Um servidor de mentira que responde `answer` a todo pedido.
    async fn answering(answer: ResponseTemplate) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(wiremock::matchers::any())
            .respond_with(answer)
            .mount(&server)
            .await;
        server
    }

    #[tokio::test]
    async fn errors_carry_no_secret() {
        let http = WhipClient::new().unwrap();
        // Cada erro com o endereço do servidor a que aquele pedido foi.
        let mut errors = Vec::new();
        let post = |server: &MockServer| format!("{}/live/abc/whip", server.uri());
        for code in [401u16, 403, 404, 503, 307, 200] {
            let s = answering(ResponseTemplate::new(code).set_body_string(SDP)).await;
            let e = http
                .post_offer(&post(&s), Some("abc"), OFFER)
                .await
                .unwrap_err();
            errors.push((e, s.address().to_string()));
        }
        // Um 201 cujo corpo não é SDP, e um cujo corpo passa do limite.
        let oversized = format!("v=0\r\nabc{}", "a".repeat(MAX_ANSWER_BYTES));
        for body in ["<html>abc</html>".to_string(), oversized] {
            let s = answering(ResponseTemplate::new(201).set_body_string(body)).await;
            let e = http
                .post_offer(&post(&s), Some("abc"), OFFER)
                .await
                .unwrap_err();
            errors.push((e, s.address().to_string()));
        }
        // Um DELETE respondido com erro.
        let s = answering(ResponseTemplate::new(500)).await;
        let e = http
            .delete(&format!("{}/live/abc/whip/1", s.uri()), Some("abc"))
            .await
            .unwrap_err();
        errors.push((e, s.address().to_string()));
        // Uma credencial que não é valor de cabeçalho: nenhum pedido sai.
        let s = answering(created(None)).await;
        let illegal = Some("abc\r\nX-Outro: abc");
        let e = http
            .post_offer(&post(&s), illegal, OFFER)
            .await
            .unwrap_err();
        errors.push((e, s.address().to_string()));
        let e = http.delete(&post(&s), illegal).await.unwrap_err();
        errors.push((e, s.address().to_string()));
        // Uma URL inválida: o "endereço" é a própria URL.
        let invalid = "http://abc:99999/live/abc/whip";
        let e = http
            .post_offer(invalid, Some("abc"), OFFER)
            .await
            .unwrap_err();
        errors.push((e, invalid.to_string()));
        let e = http.delete(invalid, Some("abc")).await.unwrap_err();
        errors.push((e, invalid.to_string()));
        // Um servidor morto.
        let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = dead.local_addr().unwrap().port();
        drop(dead);
        let e = http
            .post_offer(
                &format!("http://127.0.0.1:{port}/live/abc/whip"),
                Some("abc"),
                OFFER,
            )
            .await
            .unwrap_err();
        errors.push((e, format!("127.0.0.1:{port}")));
        let e = http
            .delete(&format!("http://127.0.0.1:{port}/r"), Some("abc"))
            .await
            .unwrap_err();
        errors.push((e, format!("127.0.0.1:{port}")));
        for (e, host) in errors {
            for text in [format!("{e}"), format!("{e:?}")] {
                assert!(!text.contains("abc"), "{text}");
                assert!(!text.contains(&host), "{text}");
                assert!(!text.contains("v=0"), "{text}");
            }
        }
        let answer = WhipAnswer {
            sdp: SDP.into(),
            resource: Some("http://h/secret".into()),
        };
        let dbg = format!("{answer:?}");
        assert!(!dbg.contains("v=0") && !dbg.contains("secret"));
    }
}
