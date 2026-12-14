//! HTTP client for the Alvanista save-sync API, behind the `SaveApi` trait, plus
//! device-token minting (spec D97) and a `TokenStore` for holding the minted
//! `asv_` token between runs.

use crate::Error;
use serde::Deserialize;
use std::path::PathBuf;

/// A row from `GET /api/v1/saves?platform=pc&filename=snapshot.json`. The server
/// answer carries more fields than this (filename, kind, platform, visibility,
/// last_seen_at, source_client, origin_media); anything we do not name here is
/// ignored on deserialisation rather than rejected.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CloudSnapshotRow {
    pub save_id: String,
    #[serde(default)]
    pub core: String,
    #[serde(default)]
    pub slug: Option<String>,
    pub version_count: i64,
    #[serde(default)]
    pub current: Option<CloudVersion>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CloudVersion {
    pub version_id: String,
    pub content_hash: String,
    pub size_bytes: i64,
    pub server_created_at: String,
    #[serde(default)]
    pub device_token_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Outcome {
    pub save_id: String,
    pub version_id: String,
    pub deduplicated: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FileOutcome {
    pub path: String,
    pub save_id: String,
    pub version_id: String,
    pub deduplicated: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BatchOutcome {
    pub snapshot: Outcome,
    pub files: Vec<FileOutcome>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Quota {
    pub used_bytes: i64,
    pub limit_bytes: i64,
}

/// One save file going into a batch upload, keyed by its index into
/// `snapshot.files` (that index becomes the multipart part's filename).
pub struct BatchPart {
    pub index: usize,
    pub bytes: Vec<u8>,
}

#[async_trait::async_trait]
pub trait SaveApi: Send + Sync {
    /// GET /api/v1/saves?platform=pc&filename=snapshot.json
    async fn list_pc_snapshots(&self) -> Result<Vec<CloudSnapshotRow>, Error>;
    /// GET /api/v1/saves/{save_id}/versions/{version_id}/content
    async fn download_version(&self, save_id: &str, version_id: &str) -> Result<Vec<u8>, Error>;
    /// POST /api/v1/saves/batch. `base_version_id` (R-C1) is the version the
    /// caller last saw for this snapshot; the server answers 409 `snapshot_moved`
    /// when it no longer matches. `None` omits the check entirely (first upload).
    async fn upload_batch(
        &self,
        snapshot_json: &[u8],
        parts: Vec<BatchPart>,
        base_version_id: Option<&str>,
    ) -> Result<BatchOutcome, Error>;
    /// GET /api/v1/saves/quota
    async fn quota(&self) -> Result<Quota, Error>;
    /// Asks whether the server would accept a write from this device,
    /// without writing anything (ruling R-C42): an empty POST to
    /// /api/v1/saves/batch. Alvanista's `SaveAuth` keeps reads open for a
    /// device paused on the site and answers every write 423 before any
    /// handler runs, so only a write can tell a paused device from a resumed
    /// one. A 423 is `Err` with the `device_paused` code; any other 4xx
    /// (the handler refusing the empty body with 400, or the plan with 402)
    /// means the write got past the pause and is `Ok`; a 5xx or a transport
    /// failure is `Err`.
    async fn probe_write(&self) -> Result<(), Error>;
}

/// HTTP status Alvanista's `SaveAuth` answers a write from a paused device.
pub const DEVICE_PAUSED_STATUS: u16 = 423;

pub struct HttpApi {
    base: String,
    token: String,
    client: reqwest::Client,
}

/// Hand-written so the bearer token never leaks through `{:?}`: logs, panics,
/// and error contexts all format with Debug sooner or later.
impl std::fmt::Debug for HttpApi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpApi")
            .field("base", &self.base)
            .field("token", &"<redacted>")
            .finish()
    }
}

impl HttpApi {
    pub fn new(base: &str, token: &str) -> HttpApi {
        let builder = reqwest::Client::builder().timeout(std::time::Duration::from_secs(600));
        #[cfg(test)]
        let builder = builder.no_proxy();
        HttpApi {
            base: base.trim_end_matches('/').to_string(),
            token: token.to_string(),
            client: builder.build().expect("reqwest client"),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }

    /// Turns a non-2xx response into `Error::Api`, keeping the raw body text so
    /// callers can pull extra fields (e.g. `snapshot_moved`'s `current_version_id`)
    /// out of it without us having to model every error shape here.
    async fn check(resp: reqwest::Response) -> Result<reqwest::Response, Error> {
        let status = resp.status();
        if status.is_success() {
            return Ok(resp);
        }
        let body = resp.text().await.unwrap_or_default();
        let code = serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|v| {
                v.pointer("/error/code")
                    .and_then(|c| c.as_str())
                    .map(String::from)
            })
            .unwrap_or_else(|| status.canonical_reason().unwrap_or("error").to_string());
        Err(Error::Api {
            status: status.as_u16(),
            code,
            body,
        })
    }
}

/// The server's error code when the error came from the API: for example
/// "reference_stale", "snapshot_moved", "tier_insufficient", "device_paused",
/// "save_set_too_large", "billing_not_configured".
pub fn api_error_code(e: &Error) -> Option<&str> {
    match e {
        Error::Api { code, .. } => Some(code.as_str()),
        _ => None,
    }
}

#[async_trait::async_trait]
impl SaveApi for HttpApi {
    async fn list_pc_snapshots(&self) -> Result<Vec<CloudSnapshotRow>, Error> {
        let resp = self
            .client
            .get(self.url("/api/v1/saves?platform=pc&filename=snapshot.json"))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| Error::Network(e.to_string()))?;
        Ok(Self::check(resp)
            .await?
            .json()
            .await
            .map_err(|e| Error::Network(e.to_string()))?)
    }

    async fn download_version(&self, save_id: &str, version_id: &str) -> Result<Vec<u8>, Error> {
        let resp = self
            .client
            .get(self.url(&format!(
                "/api/v1/saves/{save_id}/versions/{version_id}/content"
            )))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| Error::Network(e.to_string()))?;
        let mut resp = Self::check(resp).await?;
        // Stream into a single growing buffer rather than `.bytes()` (which
        // hands back its own copy on top of the one it already holds) - a save
        // set can be several hundred MB, and that second copy is wasted peak
        // memory for no benefit.
        let mut buf = Vec::with_capacity(resp.content_length().unwrap_or(0) as usize);
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| Error::Network(e.to_string()))?
        {
            buf.extend_from_slice(&chunk);
        }
        Ok(buf)
    }

    async fn upload_batch(
        &self,
        snapshot_json: &[u8],
        parts: Vec<BatchPart>,
        base_version_id: Option<&str>,
    ) -> Result<BatchOutcome, Error> {
        let mut form = reqwest::multipart::Form::new().part(
            "snapshot",
            reqwest::multipart::Part::bytes(snapshot_json.to_vec())
                .mime_str("application/json")
                .map_err(|e| Error::Network(e.to_string()))?,
        );
        for p in parts {
            form = form.part(
                "file",
                reqwest::multipart::Part::bytes(p.bytes)
                    .file_name(p.index.to_string())
                    .mime_str("application/octet-stream")
                    .map_err(|e| Error::Network(e.to_string()))?,
            );
        }
        // R-C1: a plain text part, sent only when the caller has a version to
        // pin against; omitted entirely (not sent as empty) for a first upload.
        if let Some(bv) = base_version_id {
            form = form.text("base_version_id", bv.to_string());
        }
        let resp = self
            .client
            .post(self.url("/api/v1/saves/batch"))
            .bearer_auth(&self.token)
            .multipart(form)
            .send()
            .await
            .map_err(|e| Error::Network(e.to_string()))?;
        Ok(Self::check(resp)
            .await?
            .json()
            .await
            .map_err(|e| Error::Network(e.to_string()))?)
    }

    async fn quota(&self) -> Result<Quota, Error> {
        let resp = self
            .client
            .get(self.url("/api/v1/saves/quota"))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| Error::Network(e.to_string()))?;
        Ok(Self::check(resp)
            .await?
            .json()
            .await
            .map_err(|e| Error::Network(e.to_string()))?)
    }

    async fn probe_write(&self) -> Result<(), Error> {
        // No body and no Content-Type: the handler, if the request ever
        // reaches it, refuses the empty multipart outright and stores nothing.
        let resp = self
            .client
            .post(self.url("/api/v1/saves/batch"))
            .bearer_auth(&self.token)
            .header(reqwest::header::CONTENT_LENGTH, "0")
            .body(Vec::new())
            .send()
            .await
            .map_err(|e| Error::Network(e.to_string()))?;
        let status = resp.status();
        if status.as_u16() == DEVICE_PAUSED_STATUS {
            let body = resp.text().await.unwrap_or_default();
            return Err(Error::Api {
                status: status.as_u16(),
                code: "device_paused".into(),
                body,
            });
        }
        if status.is_success() || status.is_client_error() {
            return Ok(());
        }
        Self::check(resp).await.map(|_| ())
    }
}

/// D97: the Companion mints its own device token (`client_kind: "companion"`)
/// using the session bearer it already holds; the answer carries the plaintext
/// `asv_` token exactly once, so the caller must hand it straight to a
/// `TokenStore` and never log it.
pub async fn mint_device_token(
    base: &str,
    session_bearer: &str,
    label: &str,
) -> Result<String, Error> {
    #[derive(Deserialize)]
    struct Minted {
        token: String,
    }
    // The API caps labels at 80 characters; truncate by character (not byte)
    // so we never send a string split mid-codepoint.
    let label: String = label.chars().take(80).collect();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| Error::Network(e.to_string()))?;
    let resp = client
        .post(format!(
            "{}/api/v1/me/save-devices",
            base.trim_end_matches('/')
        ))
        .bearer_auth(session_bearer)
        .json(&serde_json::json!({ "label": label, "client_kind": "companion" }))
        .send()
        .await
        .map_err(|e| Error::Network(e.to_string()))?;
    let m: Minted = HttpApi::check(resp)
        .await?
        .json()
        .await
        .map_err(|e| Error::Network(e.to_string()))?;
    Ok(m.token)
}

pub trait TokenStore: Send + Sync {
    fn load(&self) -> Option<String>;
    fn save(&self, token: &str) -> Result<(), Error>;
    fn clear(&self);
}

/// The fallback when no keyring is reachable (Linux Gaming Mode has no unlocked
/// wallet, or a headless/test environment): a file only the owning user can
/// read. On Unix this really is mode 0600. On Windows there is no equivalent
/// POSIX permission bit to set here; the real store on that platform is the
/// Tauri crate's `keyring`-backed `TokenStore` over Windows Credential Manager
/// (Task 9) - this type stays as the Linux fallback and the on-disk shape used
/// by these tests.
pub struct FileTokenStore(pub PathBuf);

impl TokenStore for FileTokenStore {
    fn load(&self) -> Option<String> {
        std::fs::read_to_string(&self.0)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    fn save(&self, token: &str) -> Result<(), Error> {
        if let Some(parent) = self.0.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // Create the file with the private mode already applied, rather than
        // writing it world/group-readable first and narrowing it afterwards -
        // that window, however short, is a real window.
        #[cfg(unix)]
        let mut file = {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&self.0)?
        };
        #[cfg(not(unix))]
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&self.0)?;
        use std::io::Write;
        file.write_all(token.as_bytes())?;
        // `mode` only applies when the file is created: a file that already
        // existed keeps whatever mode it had, so narrow it every time as well.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }

    fn clear(&self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

    type MultipartPartMeta = (String, Option<String>, usize);

    #[derive(Default)]
    struct Seen {
        auth: Vec<String>,
        parts: Vec<MultipartPartMeta>,
        base_version_id_calls: Vec<Option<String>>,
    }

    fn extract_quoted_attr(header_line: &str, attr: &str) -> Option<String> {
        let needle = format!("{attr}=\"");
        let start = header_line.find(&needle)? + needle.len();
        let rest = &header_line[start..];
        let end = rest.find('"')?;
        Some(rest[..end].to_string())
    }

    fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        if needle.is_empty() || haystack.len() < needle.len() {
            return None;
        }
        haystack.windows(needle.len()).position(|w| w == needle)
    }

    fn parse_multipart_body(
        content_type: &str,
        body: &[u8],
    ) -> (Vec<MultipartPartMeta>, Option<String>) {
        let boundary = content_type
            .split(';')
            .map(str::trim)
            .find_map(|p| p.strip_prefix("boundary="))
            .map(|b| b.trim_matches('"'))
            .unwrap_or("");
        if boundary.is_empty() {
            return (Vec::new(), None);
        }
        let open = format!("--{boundary}").into_bytes();
        let next_delim = format!("\r\n--{boundary}").into_bytes();
        let Some(first) = find_subslice(body, &open) else {
            return (Vec::new(), None);
        };
        let mut pos = first + open.len();
        let mut parts = Vec::new();
        let mut base_version_id = None;

        while pos + 2 <= body.len() {
            if &body[pos..pos + 2] == b"--" {
                break;
            }
            if &body[pos..pos + 2] == b"\r\n" {
                pos += 2;
            }
            let Some(rel_end) = find_subslice(&body[pos..], &next_delim) else {
                break;
            };
            let part = &body[pos..pos + rel_end];
            if let Some(hdr_end) = find_subslice(part, b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&part[..hdr_end]);
                let payload = &part[hdr_end + 4..];
                let mut name = String::new();
                let mut fname = None;
                for line in headers.lines() {
                    if line
                        .to_ascii_lowercase()
                        .starts_with("content-disposition:")
                    {
                        if let Some(n) = extract_quoted_attr(line, "name") {
                            name = n;
                        }
                        fname = extract_quoted_attr(line, "filename");
                    }
                }
                if name == "base_version_id" {
                    base_version_id = Some(String::from_utf8_lossy(payload).into_owned());
                }
                parts.push((name, fname, payload.len()));
            }
            pos += rel_end + next_delim.len();
        }
        (parts, base_version_id)
    }

    struct ListResponder {
        seen: Arc<Mutex<Seen>>,
    }

    impl Respond for ListResponder {
        fn respond(&self, req: &Request) -> ResponseTemplate {
            if let Some(auth) = req.headers.get("authorization") {
                if let Ok(s) = auth.to_str() {
                    self.seen.lock().unwrap().auth.push(s.to_string());
                }
            }
            ResponseTemplate::new(200).set_body_json(serde_json::json!([{
                "save_id": "s1",
                "filename": "snapshot.json",
                "kind": "file",
                "platform": "pc",
                "core": "steam:1",
                "slug": "Game",
                "visibility": "private",
                "version_count": 3,
                "current": {
                    "version_id": "v3",
                    "content_hash": "h",
                    "size_bytes": 10,
                    "server_created_at": "2026-09-28T00:00:00Z",
                    "last_seen_at": "2026-09-28T00:00:00Z",
                    "source_client": "companion",
                    "origin_media": "unknown",
                    "device_token_id": "dev"
                }
            }]))
        }
    }

    struct BatchResponder {
        seen: Arc<Mutex<Seen>>,
        batch_status: u16,
        error_body: serde_json::Value,
    }

    impl Respond for BatchResponder {
        fn respond(&self, req: &Request) -> ResponseTemplate {
            let ct = req
                .headers
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            let (parts, base_vid) = parse_multipart_body(ct, &req.body);
            {
                let mut g = self.seen.lock().unwrap();
                g.parts.extend(parts);
                g.base_version_id_calls.push(base_vid);
            }
            if (200..300).contains(&self.batch_status) {
                ResponseTemplate::new(self.batch_status).set_body_json(serde_json::json!({
                    "snapshot": { "save_id": "s1", "version_id": "v4", "deduplicated": false },
                    "files": [{ "path": "<base>/a.sav", "save_id": "a", "version_id": "va", "deduplicated": false }]
                }))
            } else {
                ResponseTemplate::new(self.batch_status).set_body_json(self.error_body.clone())
            }
        }
    }

    async fn serve(
        seen: Arc<Mutex<Seen>>,
        batch_status: u16,
        error_body: serde_json::Value,
        content: Vec<u8>,
    ) -> (MockServer, String) {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/v1/saves"))
            .respond_with(ListResponder { seen: seen.clone() })
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/v1/saves/batch"))
            .respond_with(BatchResponder {
                seen,
                batch_status,
                error_body,
            })
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/v1/saves/s1/versions/v3/content"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(content))
            .mount(&server)
            .await;
        let uri = server.uri();
        (server, uri)
    }

    #[tokio::test]
    async fn lists_snapshots_with_the_bearer_and_downloads_bytes() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let (_srv, base) =
            serve(seen.clone(), 201, serde_json::json!({}), b"bytes!".to_vec()).await;
        let api = HttpApi::new(&base, "asv_abc");
        let rows = api.list_pc_snapshots().await.unwrap();
        assert_eq!(rows[0].core, "steam:1");
        assert_eq!(rows[0].current.as_ref().unwrap().version_id, "v3");
        assert_eq!(seen.lock().unwrap().auth[0], "Bearer asv_abc");
        assert_eq!(
            api.download_version("s1", "v3").await.unwrap(),
            b"bytes!".to_vec()
        );
    }

    #[tokio::test]
    async fn download_version_streams_a_multi_chunk_body_into_one_buffer() {
        // A few MB comfortably exceeds any single hyper/reqwest chunk, so this
        // only passes if the `chunk()` loop actually accumulates every chunk
        // rather than returning after the first one.
        let big: Vec<u8> = (0..(5 * 1024 * 1024usize))
            .map(|i| (i % 251) as u8)
            .collect();
        let seen = Arc::new(Mutex::new(Seen::default()));
        let (_srv, base) = serve(seen, 201, serde_json::json!({}), big.clone()).await;
        let api = HttpApi::new(&base, "asv_abc");
        let downloaded = api.download_version("s1", "v3").await.unwrap();
        assert_eq!(downloaded.len(), big.len());
        assert_eq!(downloaded, big);
    }

    #[tokio::test]
    async fn upload_batch_sends_the_snapshot_and_indexed_file_parts() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let (_srv, base) = serve(seen.clone(), 201, serde_json::json!({}), Vec::new()).await;
        let api = HttpApi::new(&base, "asv_abc");
        let out = api
            .upload_batch(
                br#"{"v":1}"#,
                vec![
                    BatchPart {
                        index: 0,
                        bytes: vec![1, 2, 3],
                    },
                    BatchPart {
                        index: 2,
                        bytes: vec![9],
                    },
                ],
                None,
            )
            .await
            .unwrap();
        assert_eq!(out.snapshot.version_id, "v4");
        let parts = seen.lock().unwrap().parts.clone();
        assert_eq!(parts[0], ("snapshot".to_string(), None, 7));
        assert_eq!(parts[1], ("file".to_string(), Some("0".to_string()), 3));
        assert_eq!(parts[2], ("file".to_string(), Some("2".to_string()), 1));
        assert_eq!(seen.lock().unwrap().base_version_id_calls, vec![None]);

        api.upload_batch(br#"{"v":1}"#, vec![], Some("base-v9"))
            .await
            .unwrap();
        assert_eq!(
            seen.lock().unwrap().base_version_id_calls,
            vec![None, Some("base-v9".to_string())]
        );
    }

    #[tokio::test]
    async fn api_errors_carry_the_server_code() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let (_srv, base) = serve(
            seen,
            409,
            serde_json::json!({ "error": { "code": "reference_stale", "path": "<base>/b.sav" } }),
            Vec::new(),
        )
        .await;
        let api = HttpApi::new(&base, "asv_abc");
        let err = api.upload_batch(b"{}", vec![], None).await.unwrap_err();
        assert_eq!(api_error_code(&err), Some("reference_stale"));
        match err {
            Error::Api { status, .. } => assert_eq!(status, 409),
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn snapshot_moved_error_carries_the_current_version_id() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let (_srv, base) = serve(
            seen,
            409,
            serde_json::json!({ "error": { "code": "snapshot_moved", "current_version_id": "v9" } }),
            Vec::new(),
        )
        .await;
        let api = HttpApi::new(&base, "asv_abc");
        let err = api.upload_batch(b"{}", vec![], None).await.unwrap_err();
        assert_eq!(api_error_code(&err), Some("snapshot_moved"));
        match &err {
            Error::Api { status, body, .. } => {
                assert_eq!(*status, 409);
                let v: serde_json::Value = serde_json::from_str(body).unwrap();
                assert_eq!(v["error"]["current_version_id"], "v9");
            }
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn snapshot_moved_error_tolerates_a_null_current_version_id() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let (_srv, base) = serve(
            seen,
            409,
            serde_json::json!({ "error": { "code": "snapshot_moved", "current_version_id": null } }),
            Vec::new(),
        )
        .await;
        let api = HttpApi::new(&base, "asv_abc");
        let err = api.upload_batch(b"{}", vec![], None).await.unwrap_err();
        assert_eq!(api_error_code(&err), Some("snapshot_moved"));
        match &err {
            Error::Api { body, .. } => {
                let v: serde_json::Value = serde_json::from_str(body).unwrap();
                assert!(v["error"]["current_version_id"].is_null());
            }
            other => panic!("{other:?}"),
        }
    }

    /// What the probe's server saw: authorization, content-length,
    /// content-type and the body's length, per request.
    type ProbeSeen = Arc<Mutex<Vec<(String, Option<String>, Option<String>, usize)>>>;

    struct ProbeResponder {
        seen: ProbeSeen,
        status: u16,
        body: serde_json::Value,
    }

    impl Respond for ProbeResponder {
        fn respond(&self, req: &Request) -> ResponseTemplate {
            let header = |n: &str| {
                req.headers
                    .get(n)
                    .and_then(|v| v.to_str().ok())
                    .map(String::from)
            };
            self.seen.lock().unwrap().push((
                header("authorization").unwrap_or_default(),
                header("content-length"),
                header("content-type"),
                req.body.len(),
            ));
            ResponseTemplate::new(self.status).set_body_json(self.body.clone())
        }
    }

    async fn serve_probe(status: u16, body: serde_json::Value) -> (MockServer, String, ProbeSeen) {
        let seen: ProbeSeen = Arc::new(Mutex::new(Vec::new()));
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/v1/saves/batch"))
            .respond_with(ProbeResponder {
                seen: seen.clone(),
                status,
                body,
            })
            .mount(&server)
            .await;
        let uri = server.uri();
        (server, uri, seen)
    }

    /// Ruling R-C42: the write probe is an empty POST with the device
    /// bearer; 423 is `device_paused`, any other 4xx got past the pause.
    #[tokio::test]
    async fn probe_write_sends_an_empty_post_and_reads_423_as_device_paused() {
        let (_srv, base, seen) = serve_probe(
            423,
            serde_json::json!({ "error": { "code": "device_paused" } }),
        )
        .await;
        let err = HttpApi::new(&base, "asv_abc")
            .probe_write()
            .await
            .unwrap_err();
        assert_eq!(api_error_code(&err), Some("device_paused"));
        assert!(matches!(err, Error::Api { status: 423, .. }), "{err:?}");
        assert_eq!(
            seen.lock().unwrap().clone(),
            vec![("Bearer asv_abc".to_string(), Some("0".to_string()), None, 0)],
            "an empty body, Content-Length 0, no Content-Type"
        );

        // A 423 whose body names no code is still the pause.
        let (_srv, base, _) = serve_probe(423, serde_json::json!({})).await;
        let err = HttpApi::new(&base, "asv_abc")
            .probe_write()
            .await
            .unwrap_err();
        assert_eq!(api_error_code(&err), Some("device_paused"));

        for status in [400u16, 402, 413] {
            let (_srv, base, _) = serve_probe(
                status,
                serde_json::json!({ "error": { "code": "validation_failed" } }),
            )
            .await;
            assert!(
                HttpApi::new(&base, "asv_abc").probe_write().await.is_ok(),
                "{status} means the write got past the pause"
            );
        }

        let (_srv, base, _) = serve_probe(503, serde_json::json!({})).await;
        let err = HttpApi::new(&base, "asv_abc")
            .probe_write()
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Api { status: 503, .. }), "{err:?}");

        // Nothing listens on the discard port: a transport failure.
        let err = HttpApi::new("http://127.0.0.1:9", "asv_abc")
            .probe_write()
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Network(_)), "{err:?}");
    }

    #[test]
    fn file_token_store_round_trips_and_is_private() {
        let d = tempfile::TempDir::new().unwrap();
        let store = FileTokenStore(d.path().join("token"));
        assert!(store.load().is_none());
        store.save("asv_secret").unwrap();
        assert_eq!(store.load().as_deref(), Some("asv_secret"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(d.path().join("token"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        store.clear();
        assert!(store.load().is_none());
    }
}
