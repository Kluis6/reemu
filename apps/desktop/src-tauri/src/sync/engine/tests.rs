//! Testes do motor (saíram de `engine.rs`).

use super::app::playing_from;
use super::*;
use crate::alvanista::client::{Client, Entitlements, Me};
use crate::alvanista::store::test_support::{tokens, MemSecrets, SERIAL};
use crate::alvanista::store::Store;
use crate::alvanista::AlvanistaStatus;
use crate::sync::api::SavesApi;
use crate::sync::device::{DeviceStore, HardwarePayload};
use domain::library::Rom;
use domain::save_state::SaveStateRepository;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use wiremock::matchers::{body_partial_json, method, path, query_param};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

pub(super) const SAVES: &str = "/api/v1/saves";
const DEVICES: &str = "/api/partner/v1/save-devices";
const ZELDA: &str = "file:gba/Zelda.srm";

pub(super) struct Rig {
    pub(super) engine: Engine,
    pub(super) sync: Arc<SyncService>,
    pub(super) alva: Alvanista,
    secrets: Arc<MemSecrets>,
    store: Store,
    pub(super) server: MockServer,
    pub(super) root: PathBuf,
    playing: Arc<Mutex<Playing>>,
    events: Arc<Mutex<Vec<SyncEvent>>>,
    /// Quantas vezes o motor pediu para reler as configurações em memória.
    pub(super) reloads: Arc<AtomicUsize>,
    repo: SyncRepo,
    roms: RomsRepo,
    states: db::SaveStateRepo,
    pub(super) db: db::Db,
}

/// As pastas do motor dentro da pasta de dados do teste.
pub(super) fn dirs_in(root: &Path) -> Dirs {
    Dirs {
        data: root.to_path_buf(),
        saves: root.join("saves"),
        system: root.join("system"),
        shaders: root.join("shaders"),
        decorations: root.join("decorations"),
        cores: root.join("cores"),
    }
}

/// O relê das configurações em memória, contado.
pub(super) fn counting_reload(reloads: &Arc<AtomicUsize>) -> ReloadFn {
    let n = reloads.clone();
    Box::new(move || {
        n.fetch_add(1, SeqCst);
        Box::pin(async {})
    })
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("reemu-sync-engine-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Sessão com `saves`, o aparelho `dev1` ("Sala") ligado, chaveiro em
/// memória, o Alvanista de mentira e uma pasta de dados vazia.
pub(super) async fn rig(name: &str) -> Rig {
    let r = rig_bare(name).await;
    // A conta conectada é conhecida (N1): sem o AlvaID a passada não anda.
    // O plano fica desconhecido (`entitlements: None`), como antes.
    r.store
        .mirror_put(&Me {
            id: "alva_default".into(),
            username: "toy".into(),
            avatar_url: None,
            hero_url: None,
            bio: None,
            profile_url: "https://www.alvanista.com/u/toy".into(),
            card: None,
            entitlements: None,
        })
        .await
        .unwrap();
    // A base já é desta conta (uma passada dos game saves gravou o dono):
    // a passada de states só anda assim (R30).
    r.sync
        .devices
        .set_base_account("alva_default")
        .await
        .unwrap();
    r
}

/// O mesmo, sem o espelho do `/me`: a conta ainda não é conhecida.
pub(super) async fn rig_bare(name: &str) -> Rig {
    let server = MockServer::start().await;
    let secrets = Arc::new(MemSecrets::default());
    let db = db::connect_in_memory().await.unwrap();
    let store = Store::new(db.clone(), secrets.clone());
    store
        .start_session(&tokens("1"), &["profile:read", "saves"])
        .await
        .unwrap();
    let alva = Alvanista::new(Client::with_api(
        server.uri(),
        Store::new(db.clone(), secrets.clone()),
    ));
    let sync = Arc::new(SyncService::new(
        SavesApi::new(server.uri()),
        DeviceStore::new(db.clone(), secrets.clone()),
    ));
    sync.devices
        .save(
            &Device {
                id: "dev1".into(),
                label: "Sala".into(),
            },
            "asv_secret",
        )
        .await
        .unwrap();
    sync.devices.set_enabled(true).await.unwrap();
    // Como no app: a conta que acaba no site leva o aparelho junto.
    alva.attach_sync(sync.clone());
    let root = temp(name);
    let playing = Arc::new(Mutex::new(Playing::Idle));
    let events = Arc::new(Mutex::new(Vec::new()));
    let reloads = Arc::new(AtomicUsize::new(0));
    let (p, ev) = (playing.clone(), events.clone());
    let engine = Engine::new(
        sync.clone(),
        db.clone(),
        dirs_in(&root),
        Box::new(move || p.lock().unwrap().clone()),
        Box::new(move |e| ev.lock().unwrap().push(e)),
        counting_reload(&reloads),
    );
    Rig {
        engine,
        sync,
        alva,
        secrets,
        store,
        server,
        root,
        playing,
        events,
        reloads,
        repo: SyncRepo::new(db.clone()),
        roms: RomsRepo::new(db.clone()),
        states: db::SaveStateRepo::new(db.clone()),
        db,
    }
}

impl Rig {
    pub(super) fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    pub(super) fn write(&self, rel: &str, bytes: &[u8]) {
        let p = self.path(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }

    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        std::fs::read(self.path(rel)).ok()
    }

    async fn rom(&self, id: &str, file: &str, system: &str) {
        self.roms
            .add(&Rom {
                id: id.into(),
                file_path: format!("C:/roms/{file}"),
                crc32: "CRC".into(),
                md5: "MD5".into(),
                system_id: system.into(),
                added_at: 0,
                last_played_at: None,
                is_favorite: false,
                user_title: None,
                ..Default::default()
            })
            .await
            .unwrap();
    }

    async fn base(&self, key: &str, rel: &str, local: &[u8], remote: &[u8], ids: (&str, &str)) {
        self.repo
            .base_put(&BaseRow {
                key: key.into(),
                kind: "file".into(),
                remote_save_id: ids.0.into(),
                remote_version_id: ids.1.into(),
                remote_hash: sha(remote),
                local_hash: sha(local),
                local_path: self.path(rel).to_string_lossy().into_owned(),
                rom_crc32: Some("CRC".into()),
                synced_at: 1,
                wiped_at: None,
                backup_path: None,
                local_size: None,
                local_mtime_ns: None,
                local_row: None,
            })
            .await
            .unwrap();
    }

    async fn base_of(&self, key: &str) -> Option<BaseRow> {
        self.repo.base_get(key).await.unwrap()
    }

    /// Cada arquivo de `sync-backups`: (caminho depois do carimbo, bytes).
    pub(super) fn backups(&self) -> Vec<(String, Vec<u8>)> {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = entry.path();
                if p.is_dir() {
                    walk(&p, out);
                } else {
                    out.push(p);
                }
            }
        }
        let root = self.path("sync-backups");
        let mut files = Vec::new();
        walk(&root, &mut files);
        files.sort();
        files
            .into_iter()
            .map(|p| {
                let rel = p.strip_prefix(&root).unwrap();
                let after_stamp: PathBuf = rel.components().skip(1).collect();
                let name = after_stamp.to_string_lossy().replace('\\', "/");
                (name, std::fs::read(&p).unwrap())
            })
            .collect()
    }

    pub(super) async fn reqs(&self, m: &str, path_prefix: &str) -> Vec<Request> {
        self.server
            .received_requests()
            .await
            .unwrap()
            .into_iter()
            .filter(|r| r.method.as_str() == m && r.url.path().starts_with(path_prefix))
            .collect()
    }

    async fn content_gets(&self) -> usize {
        self.reqs("GET", SAVES)
            .await
            .iter()
            .filter(|r| r.url.path().ends_with("/content"))
            .count()
    }

    async fn listings(&self) -> usize {
        self.reqs("GET", SAVES)
            .await
            .iter()
            .filter(|r| r.url.path() == SAVES)
            .count()
    }

    fn events(&self) -> Vec<SyncEvent> {
        self.events.lock().unwrap().clone()
    }

    pub(super) fn set_playing(&self, p: Playing) {
        *self.playing.lock().unwrap() = p;
    }

    async fn pass(&self) -> Result<PassReport, SyncError> {
        self.engine.pass(&self.alva, PassScope::All).await
    }

    /// O estado da página, como o comando o devolve.
    async fn status(&self) -> crate::sync::SyncStatus {
        self.sync
            .status_with(&self.alva, HardwarePayload::default())
            .await
            .unwrap()
    }
}

pub(super) fn sha(b: &[u8]) -> String {
    sha256_hex(b)
}

pub(super) fn device(id: &str, label: &str) -> Value {
    json!({"id": id, "label": label, "client_kind": "reemu",
           "created_at": "2026-11-01T00:00:00Z"})
}

fn devices_body(rows: Vec<Value>) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({ "devices": rows }))
}

pub(super) async fn mount_devices(server: &MockServer, rows: Vec<Value>) {
    Mock::given(method("GET"))
        .and(path(DEVICES))
        .respond_with(devices_body(rows))
        .mount(server)
        .await;
}

/// Respostas em sequência; a última se repete.
struct Seq(AtomicUsize, Vec<ResponseTemplate>);

impl Respond for Seq {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        let n = self.0.fetch_add(1, SeqCst);
        self.1[n.min(self.1.len() - 1)].clone()
    }
}

fn seq(responses: Vec<ResponseTemplate>) -> Seq {
    Seq(AtomicUsize::new(0), responses)
}

/// Uma linha `kind=file` da conta (sem dono), cuja versão atual foi
/// escrita por `writer`.
fn row(
    save_id: &str,
    filename: &str,
    platform: &str,
    core: Option<&str>,
    bytes: &[u8],
    version: &str,
    writer: Option<&str>,
) -> Value {
    json!({
        "save_id": save_id, "filename": filename, "slug": null, "kind": "file",
        "platform": platform, "game_uuid": null, "core": core, "core_version": null,
        "visibility": "private",
        "current": {
            "version_id": version, "content_hash": sha(bytes), "size_bytes": bytes.len(),
            "server_created_at": "2026-11-13T10:00:00.250Z",
            "client_mtime": "2026-11-13T09:59:00Z",
            "last_seen_at": "2026-11-13T10:00:00Z", "source_client": "retroarch",
            "origin_media": "upload", "device_token_id": writer
        },
        "version_count": 3, "deleted_at": null, "device_token_id": null
    })
}

fn tombstone(mut r: Value) -> Value {
    r["deleted_at"] = json!("2026-11-13T11:00:00Z");
    r
}

pub(super) fn files_body(rows: Vec<Value>) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(Value::Array(rows))
}

/// A listagem só responde com `kind=file` e `include_deleted=true`: sem
/// eles o motor recebe 404 e a passada falha.
fn files_mock() -> wiremock::MockBuilder {
    Mock::given(method("GET"))
        .and(path(SAVES))
        .and(query_param("kind", "file"))
        .and(query_param("include_deleted", "true"))
}

/// A listagem filtrada como o GameKave filtra (`list_files`): `filename`
/// exato, `core` contra `COALESCE(core, '')` e `platform` exato. As linhas
/// podem mudar no meio do teste (outra máquina enviou).
#[derive(Clone)]
struct Listing(Arc<Mutex<Vec<Value>>>);

impl Listing {
    fn set(&self, rows: Vec<Value>) {
        *self.0.lock().unwrap() = rows;
    }
}

impl Respond for Listing {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let q: HashMap<String, String> = req.url.query_pairs().into_owned().collect();
        let rows = self
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|r| {
                q.get("filename")
                    .is_none_or(|f| r["filename"].as_str() == Some(f.as_str()))
                    && q.get("core")
                        .is_none_or(|c| r["core"].as_str().unwrap_or("") == c)
                    && q.get("platform")
                        .is_none_or(|p| r["platform"].as_str() == Some(p.as_str()))
            })
            .cloned()
            .collect();
        files_body(rows)
    }
}

async fn mount_listing(server: &MockServer, rows: Vec<Value>) -> Listing {
    let listing = Listing(Arc::new(Mutex::new(rows)));
    files_mock()
        .respond_with(listing.clone())
        .mount(server)
        .await;
    listing
}

async fn mount_files(server: &MockServer, rows: Vec<Value>) {
    mount_listing(server, rows).await;
}

/// Os pedidos de listagem: os `filename` e `core` de cada um (`-` quando
/// o pedido não filtra por ele).
async fn listing_filters(r: &Rig) -> Vec<(String, String)> {
    r.reqs("GET", SAVES)
        .await
        .iter()
        .filter(|q| q.url.path() == SAVES)
        .map(|q| {
            let get = |k: &str| {
                q.url
                    .query_pairs()
                    .find(|(n, _)| n == k)
                    .map_or("-".to_owned(), |(_, v)| v.into_owned())
            };
            (get("filename"), get("core"))
        })
        .collect()
}

pub(super) fn uploaded(save_id: &str, version: &str) -> ResponseTemplate {
    ResponseTemplate::new(201).set_body_json(json!({
        "save_id": save_id, "version_id": version, "deduplicated": false
    }))
}

pub(super) async fn mount_upload(server: &MockServer, save_id: &str, version: &str) {
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(uploaded(save_id, version))
        .mount(server)
        .await;
}

pub(super) async fn mount_content(server: &MockServer, save_id: &str, version: &str, bytes: &[u8]) {
    Mock::given(method("GET"))
        .and(path(format!(
            "{SAVES}/{save_id}/versions/{version}/content"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(bytes.to_vec()))
        .mount(server)
        .await;
}

fn unauthorized() -> ResponseTemplate {
    ResponseTemplate::new(401).set_body_json(json!({"error": "invalid_token"}))
}

/// O valor de um campo do multipart.
pub(super) fn field(body: &[u8], name: &str) -> Option<String> {
    let text = String::from_utf8_lossy(body);
    let at = text.find(&format!("name=\"{name}\""))?;
    let rest = &text[at..];
    let start = rest.find("\r\n\r\n")? + 4;
    let end = rest[start..].find("\r\n--")? + start;
    Some(rest[start..end].to_owned())
}

async fn never_reconnect() -> Result<AlvanistaStatus, String> {
    panic!("não devia pedir consentimento");
}

#[tokio::test]
async fn first_pass_uploads_local_only_and_writes_base_after_201() {
    let _serial = SERIAL.lock().await;
    let r = rig("first").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.write("saves/Zelda.srm", b"zelda-1");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    mount_upload(&r.server, "s1", "v1").await;

    let report = r.pass().await.unwrap();
    assert_eq!((report.uploaded, report.downloaded), (1, 0));
    let base = r.base_of(ZELDA).await.unwrap();
    assert_eq!(base.local_hash, sha(b"zelda-1"));
    assert_eq!(base.remote_hash, sha(b"zelda-1"));
    assert_eq!(
        (
            base.remote_save_id.as_str(),
            base.remote_version_id.as_str()
        ),
        ("s1", "v1")
    );
    assert_eq!(PathBuf::from(&base.local_path), r.path("saves/Zelda.srm"));
    assert_eq!(base.rom_crc32.as_deref(), Some("CRC"));

    let posts = r.reqs("POST", SAVES).await;
    assert_eq!(posts.len(), 1);
    let auth = posts[0].headers.get("authorization").unwrap();
    assert_eq!(auth.to_str().unwrap(), "Bearer asv_secret");
    let body = &posts[0].body;
    assert_eq!(field(body, "platform").as_deref(), Some("gba"));
    assert_eq!(field(body, "kind").as_deref(), Some("file"));
    assert_eq!(field(body, "filename").as_deref(), Some("Zelda.srm"));
    assert_eq!(field(body, "core"), None, "save de ROM novo vai sem core");
    assert_eq!(field(body, "core_version"), None);
    assert!(field(body, "client_mtime")
        .and_then(|t| parse_time(&t))
        .is_some());
    assert_eq!(field(body, "file").as_deref(), Some("zelda-1"));

    assert!(r.events().contains(&SyncEvent::Pass {
        uploaded: 1,
        downloaded: 0,
        backed_up: 0
    }));
    let rt = r.sync.runtime();
    assert!(rt.last_pass_at.is_some());
    assert_eq!(rt.last_error, None);
}

#[tokio::test]
async fn upload_failure_leaves_base_untouched() {
    let _serial = SERIAL.lock().await;
    let r = rig("upfail").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.write("saves/Zelda.srm", b"progress");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(seq(vec![ResponseTemplate::new(500), uploaded("s1", "v1")]))
        .mount(&r.server)
        .await;

    assert_eq!(r.pass().await, Err(SyncError::Offline));
    assert!(r.base_of(ZELDA).await.is_none(), "base sem 2xx");
    assert_eq!(r.sync.runtime().last_error.as_deref(), Some("offline"));

    let report = r.pass().await.unwrap();
    assert_eq!(report.uploaded, 1);
    assert_eq!(r.reqs("POST", SAVES).await.len(), 2);
    assert_eq!(r.base_of(ZELDA).await.unwrap().local_hash, sha(b"progress"));
}

/// Review Focus 2: o envio falha depois de o jogo gravar; a base não anda,
/// a próxima passada sobe de novo e a cópia velha da nuvem nunca desce
/// por cima da mais nova daqui.
#[tokio::test]
async fn a_failed_upload_never_brings_the_older_cloud_copy_down() {
    let _serial = SERIAL.lock().await;
    let r = rig("rf2").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.base(ZELDA, "saves/Zelda.srm", b"old", b"old", ("s1", "v1"))
        .await;
    r.write("saves/Zelda.srm", b"newer");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![row(
            "s1",
            "Zelda.srm",
            "gba",
            None,
            b"old",
            "v1",
            Some("dev1"),
        )],
    )
    .await;
    mount_content(&r.server, "s1", "v1", b"old").await;
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(seq(vec![ResponseTemplate::new(503), uploaded("s1", "v2")]))
        .mount(&r.server)
        .await;

    assert_eq!(r.pass().await, Err(SyncError::Offline));
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"newer");
    assert_eq!(r.base_of(ZELDA).await.unwrap().local_hash, sha(b"old"));

    let report = r.pass().await.unwrap();
    assert_eq!((report.uploaded, report.downloaded), (1, 0));
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"newer");
    let base = r.base_of(ZELDA).await.unwrap();
    assert_eq!(
        (base.local_hash, base.remote_version_id),
        (sha(b"newer"), "v2".into())
    );
    assert_eq!(r.content_gets().await, 0);
    assert!(r.backups().is_empty());
}

#[tokio::test]
async fn download_moves_previous_bytes_to_backup() {
    let _serial = SERIAL.lock().await;
    let r = rig("download").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.base(ZELDA, "saves/Zelda.srm", b"old", b"old", ("s1", "v1"))
        .await;
    r.write("saves/Zelda.srm", b"old");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![row(
            "s1",
            "Zelda.srm",
            "gba",
            None,
            b"new",
            "v2",
            Some("dev2"),
        )],
    )
    .await;
    mount_content(&r.server, "s1", "v2", b"new").await;

    let report = r.pass().await.unwrap();
    assert_eq!((report.uploaded, report.downloaded), (0, 1));
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"new");
    assert_eq!(
        r.backups(),
        vec![("saves/Zelda.srm".to_owned(), b"old".to_vec())]
    );
    let base = r.base_of(ZELDA).await.unwrap();
    assert_eq!(
        (base.local_hash, base.remote_version_id),
        (sha(b"new"), "v2".into())
    );
    assert!(r.reqs("POST", SAVES).await.is_empty());
    let leftovers: Vec<_> = std::fs::read_dir(r.path("saves"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(leftovers, vec!["Zelda.srm".to_owned()], "sobrou temporário");
}

#[tokio::test]
async fn a_cloud_copy_that_does_not_match_its_hash_is_not_written() {
    let _serial = SERIAL.lock().await;
    let r = rig("badhash").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.write("saves/Zelda.srm", b"old");
    r.base(ZELDA, "saves/Zelda.srm", b"old", b"old", ("s1", "v1"))
        .await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![row(
            "s1",
            "Zelda.srm",
            "gba",
            None,
            b"new",
            "v2",
            Some("dev2"),
        )],
    )
    .await;
    mount_content(&r.server, "s1", "v2", b"garbled").await;
    let report = r.pass().await.unwrap();
    assert_eq!(report.downloaded, 0);
    assert_eq!(report.errors.len(), 1);
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"old");
    assert!(r.backups().is_empty());
    assert_eq!(r.base_of(ZELDA).await.unwrap().remote_version_id, "v1");
}

async fn conflict_rig(name: &str) -> Rig {
    let r = rig(name).await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.base(ZELDA, "saves/Zelda.srm", b"old", b"old", ("s1", "v1"))
        .await;
    r.write("saves/Zelda.srm", b"mine");
    mount_devices(
        &r.server,
        vec![device("dev1", "Sala"), device("dev2", "Notebook")],
    )
    .await;
    mount_files(
        &r.server,
        vec![row(
            "s1",
            "Zelda.srm",
            "gba",
            None,
            b"theirs",
            "v2",
            Some("dev2"),
        )],
    )
    .await;
    mount_content(&r.server, "s1", "v2", b"theirs").await;
    r
}

#[tokio::test]
async fn both_changed_is_a_conflict_and_nothing_is_written() {
    let _serial = SERIAL.lock().await;
    let r = conflict_rig("conflict").await;

    let report = r.pass().await.unwrap();
    assert_eq!(report.conflicts, 1);
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"mine");
    assert!(r.backups().is_empty());
    assert!(r.reqs("POST", SAVES).await.is_empty());
    assert_eq!(r.content_gets().await, 0);
    assert_eq!(r.base_of(ZELDA).await.unwrap().local_hash, sha(b"old"));

    let rows = r.repo.conflicts_all().await.unwrap();
    assert_eq!(rows.len(), 1);
    let c = &rows[0];
    assert_eq!(c.key, ZELDA);
    assert_eq!(c.rom_id.as_deref(), Some("r1"));
    assert_eq!(c.local_hash, sha(b"mine"));
    assert_eq!(c.remote_hash, sha(b"theirs"));
    assert_eq!(c.remote_version_id, "v2");
    // O nome é de quem escreveu a versão da nuvem.
    assert_eq!(c.remote_device_label.as_deref(), Some("Notebook"));
    assert_eq!(r.status().await.conflicts, 1);
    let conflict_events = |r: &Rig| {
        r.events()
            .iter()
            .filter(|e| matches!(e, SyncEvent::Conflict { .. }))
            .count()
    };
    assert_eq!(conflict_events(&r), 1);

    // A próxima passada não avisa de novo nem escreve nada.
    r.pass().await.unwrap();
    assert_eq!(conflict_events(&r), 1);
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"mine");

    let view = r.engine.conflicts().await.unwrap();
    assert_eq!(view.len(), 1);
    assert_eq!(view[0].title, "Zelda");
    assert_eq!(view[0].local.machine, "Sala");
    assert_eq!(view[0].remote.machine, "Notebook");
    assert_eq!(view[0].local.device_id.as_deref(), Some("dev1"));
    assert_eq!(view[0].remote.device_id.as_deref(), Some("dev2"));
    assert_eq!((view[0].local.size, view[0].remote.size), (4, 6));
    assert_eq!(
        view[0].remote.saved_at,
        parse_time("2026-11-13T09:59:00Z").unwrap().0
    );
}

/// Review Focus 1: duas máquinas configuradas separadamente; cada arquivo
/// com bytes diferentes nos dois lados é um conflito, nada é
/// sobrescrito, e a página conta todos.
#[tokio::test]
async fn first_sync_with_diverging_files_is_all_conflicts_and_the_page_counts_them() {
    let _serial = SERIAL.lock().await;
    let r = rig("rf1").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.rom("r2", "Mario.gba", "gba").await;
    r.write("saves/Zelda.srm", b"zelda-here");
    r.write("saves/Mario.srm", b"mario-here");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![
            row("s1", "Zelda.srm", "gba", None, b"zelda-there", "v1", None),
            row("s2", "Mario.srm", "gba", None, b"mario-there", "v1", None),
        ],
    )
    .await;
    mount_content(&r.server, "s1", "v1", b"zelda-there").await;
    mount_content(&r.server, "s2", "v1", b"mario-there").await;

    let report = r.pass().await.unwrap();
    assert_eq!(report.conflicts, 2);
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"zelda-here");
    assert_eq!(r.read("saves/Mario.srm").unwrap(), b"mario-here");
    assert!(r.reqs("POST", SAVES).await.is_empty());
    assert_eq!(r.content_gets().await, 0);
    assert!(r.repo.base_all("file").await.unwrap().is_empty());
    let st = r
        .sync
        .status_with(&r.alva, HardwarePayload::default())
        .await
        .unwrap();
    assert_eq!(st.conflicts, 2);
}

#[tokio::test]
async fn resolve_remote_backs_up_then_downloads() {
    let _serial = SERIAL.lock().await;
    let r = conflict_rig("resolve-remote").await;
    r.pass().await.unwrap();

    r.engine
        .resolve(&r.alva, ZELDA, Keep::Remote)
        .await
        .unwrap();
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"theirs");
    assert_eq!(
        r.backups(),
        vec![("saves/Zelda.srm".to_owned(), b"mine".to_vec())]
    );
    let base = r.base_of(ZELDA).await.unwrap();
    assert_eq!(
        (base.local_hash, base.remote_hash, base.remote_version_id),
        (sha(b"theirs"), sha(b"theirs"), "v2".into())
    );
    assert!(r.repo.conflicts_all().await.unwrap().is_empty());
    assert_eq!(r.status().await.conflicts, 0);
    assert!(r.reqs("POST", SAVES).await.is_empty());
}

#[tokio::test]
async fn resolve_local_uploads_into_the_row_and_clears_the_conflict() {
    let _serial = SERIAL.lock().await;
    let r = conflict_rig("resolve-local").await;
    mount_upload(&r.server, "s1", "v3").await;
    r.pass().await.unwrap();

    r.engine.resolve(&r.alva, ZELDA, Keep::Local).await.unwrap();
    let posts = r.reqs("POST", SAVES).await;
    assert_eq!(posts.len(), 1);
    assert_eq!(field(&posts[0].body, "file").as_deref(), Some("mine"));
    assert_eq!(field(&posts[0].body, "platform").as_deref(), Some("gba"));
    let base = r.base_of(ZELDA).await.unwrap();
    assert_eq!(
        (base.local_hash, base.remote_version_id),
        (sha(b"mine"), "v3".into())
    );
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"mine");
    assert!(r.backups().is_empty());
    assert!(r.repo.conflicts_all().await.unwrap().is_empty());
}

#[tokio::test]
async fn resolve_remote_against_a_tombstone_accepts_the_deletion() {
    let _serial = SERIAL.lock().await;
    let r = rig("resolve-tomb").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.base(ZELDA, "saves/Zelda.srm", b"a", b"a", ("s1", "v1"))
        .await;
    r.write("saves/Zelda.srm", b"a2");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![tombstone(row(
            "s1",
            "Zelda.srm",
            "gba",
            None,
            b"a",
            "v1",
            None,
        ))],
    )
    .await;
    mount_content(&r.server, "s1", "v1", b"a").await;
    assert_eq!(r.pass().await.unwrap().conflicts, 1);
    // I-4: o diálogo sabe que o outro lado é uma remoção no site.
    let view = r.engine.conflicts().await.unwrap();
    assert!(view[0].remote.deleted && !view[0].local.deleted);
    assert!(r.repo.conflicts_all().await.unwrap()[0].remote_deleted);

    r.engine
        .resolve(&r.alva, ZELDA, Keep::Remote)
        .await
        .unwrap();
    assert!(r.read("saves/Zelda.srm").is_none());
    assert_eq!(
        r.backups(),
        vec![("saves/Zelda.srm".to_owned(), b"a2".to_vec())]
    );
    // A base fica como marca de "apagado no site", com o lugar do arquivo.
    let base = r.base_of(ZELDA).await.unwrap();
    assert!(base.wiped_at.is_some());
    assert!(PathBuf::from(base.backup_path.unwrap()).ends_with("saves/Zelda.srm"));
    assert_eq!(
        r.engine.save_status("r1").await.unwrap().state,
        SaveLineState::Removed
    );
    assert!(r.repo.conflicts_all().await.unwrap().is_empty());
    assert_eq!(r.content_gets().await, 0, "nada desce de uma linha apagada");
}

/// I-4: "Manter esta (sobe de novo)" contra uma remoção no site: o save
/// daqui sobe com os campos da linha apagada (o servidor abre uma linha
/// viva nova e a apagada fica), nada vai para o resguardo.
#[tokio::test]
async fn keeping_this_save_against_a_site_deletion_uploads_it_again() {
    let _serial = SERIAL.lock().await;
    let r = rig("keep-against-tomb").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.base(ZELDA, "saves/Zelda.srm", b"a", b"a", ("s1", "v1"))
        .await;
    r.write("saves/Zelda.srm", b"a2");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    // A última versão foi escrita por esta mesma máquina e apagada.
    let mut gone = tombstone(row(
        "s1",
        "Zelda.srm",
        "gba",
        None,
        b"a",
        "v1",
        Some("dev1"),
    ));
    gone["current"] = Value::Null;
    mount_files(&r.server, vec![gone]).await;
    mount_upload(&r.server, "s2", "v1").await;
    assert_eq!(r.pass().await.unwrap().conflicts, 1);
    let view = r.engine.conflicts().await.unwrap();
    assert!(view[0].remote.deleted);

    r.engine.resolve(&r.alva, ZELDA, Keep::Local).await.unwrap();
    let posts = r.reqs("POST", SAVES).await;
    assert_eq!(posts.len(), 1);
    assert_eq!(field(&posts[0].body, "file").as_deref(), Some("a2"));
    assert_eq!(field(&posts[0].body, "platform").as_deref(), Some("gba"));
    let base = r.base_of(ZELDA).await.unwrap();
    assert_eq!((base.remote_save_id.as_str(), base.wiped_at), ("s2", None));
    assert!(r.backups().is_empty());
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"a2");
}

/// Review Focus 5: o 401 no meio da passada, confirmado pela lista do
/// site. A passada para, o sync desliga, o token sai do chaveiro, a
/// página mostra a faixa, e nada foi escrito depois do 401.
#[tokio::test]
async fn revoked_mid_pass_stops_and_forgets() {
    let _serial = SERIAL.lock().await;
    let r = rig("revoked").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.rom("r2", "Mario.gba", "gba").await;
    r.rom("r3", "Chrono.sfc", "snes").await;
    r.write("saves/Zelda.srm", b"zelda");
    r.write("saves/Mario.srm", b"mario");
    Mock::given(method("GET"))
        .and(path(DEVICES))
        .respond_with(seq(vec![
            devices_body(vec![device("dev1", "Sala")]),
            // O site removeu a máquina: ela some da lista.
            devices_body(vec![device("dev2", "Notebook")]),
        ]))
        .mount(&r.server)
        .await;
    mount_files(
        &r.server,
        vec![row(
            "s9",
            "Chrono.srm",
            "snes",
            None,
            b"chrono",
            "v1",
            Some("dev2"),
        )],
    )
    .await;
    mount_content(&r.server, "s9", "v1", b"chrono").await;
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(unauthorized())
        .mount(&r.server)
        .await;

    assert_eq!(r.pass().await, Err(SyncError::Revoked));
    let to_saves: Vec<String> = r
        .server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|q| q.url.path().starts_with(SAVES))
        .map(|q| format!("{} {}", q.method, q.url.path()))
        .collect();
    assert_eq!(to_saves, vec!["GET /api/v1/saves", "POST /api/v1/saves"]);
    assert_eq!(r.reqs("GET", DEVICES).await.len(), 2);
    assert!(
        !r.secrets
            .secrets
            .lock()
            .unwrap()
            .contains_key("alvanista-saves"),
        "token no chaveiro"
    );
    assert!(!r.sync.devices.enabled().await.unwrap());
    assert_eq!(r.sync.devices.site_state().await.unwrap(), (false, true));
    assert!(r.repo.base_all("file").await.unwrap().is_empty());
    assert!(r.read("saves/Chrono.srm").is_none());
    assert!(r.backups().is_empty());
    assert!(r.events().contains(&SyncEvent::Error {
        code: "revoked".into()
    }));
    assert_eq!(r.sync.runtime().last_error.as_deref(), Some("revoked"));

    // A página: a faixa de revogada com "Ligar de novo".
    let st = r
        .sync
        .status_with(&r.alva, HardwarePayload::default())
        .await
        .unwrap();
    assert!(st.revoked && !st.enabled, "{st:?}");

    // Desligado: a passada seguinte nem vai à rede.
    let before = r.server.received_requests().await.unwrap().len();
    assert_eq!(r.pass().await, Err(SyncError::NotEnabled));
    assert_eq!(r.server.received_requests().await.unwrap().len(), before);
}

#[tokio::test]
async fn ligar_de_novo_after_a_revoked_pass_keeps_the_name() {
    let _serial = SERIAL.lock().await;
    let r = rig("relink").await;
    r.sync.devices.set_label("Quarto do Ed").await.unwrap();
    r.rom("r1", "Zelda.gba", "gba").await;
    r.write("saves/Zelda.srm", b"zelda");
    Mock::given(method("GET"))
        .and(path(DEVICES))
        .respond_with(seq(vec![
            devices_body(vec![device("dev1", "Quarto do Ed")]),
            devices_body(vec![]),
            devices_body(vec![]),
            devices_body(vec![device("dev9", "Quarto do Ed")]),
        ]))
        .mount(&r.server)
        .await;
    mount_files(&r.server, vec![]).await;
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(unauthorized())
        .mount(&r.server)
        .await;
    assert_eq!(r.pass().await, Err(SyncError::Revoked));

    Mock::given(method("POST"))
        .and(path(DEVICES))
        .and(body_partial_json(json!({"label": "Quarto do Ed"})))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "id": "dev9", "label": "Quarto do Ed", "client_kind": "reemu",
            "token": "asv_new", "token_prefix": "asv_ne",
            "created_at": "2026-11-13T12:00:00Z"
        })))
        .expect(1)
        .mount(&r.server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("{SAVES}/quota")))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"used_bytes": 1, "limit_bytes": 9})),
        )
        .mount(&r.server)
        .await;
    let st = r
        .sync
        .set_enabled_with(&r.alva, true, HardwarePayload::default(), never_reconnect)
        .await
        .unwrap();
    assert!(st.enabled && !st.revoked, "{st:?}");
    assert_eq!(st.device_id.as_deref(), Some("dev9"));
    assert_eq!(st.label, "Quarto do Ed");
    assert_eq!(r.sync.devices.token().unwrap().as_deref(), Some("asv_new"));
    // Sem token não há o que revogar: nenhum DELETE.
    assert!(r.reqs("DELETE", SAVES).await.is_empty());
}

#[tokio::test]
async fn transient_401_with_live_row_keeps_the_token() {
    let _serial = SERIAL.lock().await;
    let r = rig("transient401").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.write("saves/Zelda.srm", b"zelda");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(unauthorized())
        .mount(&r.server)
        .await;

    assert_eq!(r.pass().await, Err(SyncError::Offline));
    assert_eq!(
        r.sync.devices.token().unwrap().as_deref(),
        Some("asv_secret")
    );
    assert!(r.sync.devices.enabled().await.unwrap());
    assert_eq!(r.sync.devices.site_state().await.unwrap(), (false, false));
    assert!(r.base_of(ZELDA).await.is_none());
    assert_eq!(r.reqs("GET", DEVICES).await.len(), 2, "relê a lista");
    assert_eq!(r.sync.runtime().last_error.as_deref(), Some("offline"));
    assert!(!r
        .events()
        .iter()
        .any(|e| matches!(e, SyncEvent::Error { .. })));
}

#[tokio::test]
async fn a_401_on_the_listing_with_the_row_revoked_also_turns_sync_off() {
    let _serial = SERIAL.lock().await;
    let r = rig("listing401").await;
    let mut gone = device("dev1", "Sala");
    gone["revoked_at"] = json!("2026-11-13T12:00:00Z");
    Mock::given(method("GET"))
        .and(path(DEVICES))
        .respond_with(seq(vec![
            devices_body(vec![device("dev1", "Sala")]),
            devices_body(vec![gone]),
        ]))
        .mount(&r.server)
        .await;
    files_mock()
        .respond_with(unauthorized())
        .mount(&r.server)
        .await;
    assert_eq!(r.pass().await, Err(SyncError::Revoked));
    assert_eq!(r.sync.devices.token().unwrap(), None);
    assert!(!r.sync.devices.enabled().await.unwrap());
}

#[tokio::test]
async fn saves_off_makes_no_save_request_and_writes_nothing() {
    let _serial = SERIAL.lock().await;
    let r = rig("saves-off").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.rom("r2", "Chrono.sfc", "snes").await;
    r.write("saves/Zelda.srm", b"local");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![row("s2", "Chrono.srm", "snes", None, b"cloud", "v1", None)],
    )
    .await;
    mount_content(&r.server, "s2", "v1", b"cloud").await;
    r.base(ZELDA, "saves/Zelda.srm", b"old", b"old", ("s1", "v0"))
        .await;
    r.sync.devices.set_saves_enabled(false).await.unwrap();
    assert!(!r.sync.devices.saves_enabled().await.unwrap());

    let report = r.pass().await.unwrap();
    assert_eq!((report.uploaded, report.downloaded), (0, 0));
    assert_eq!(
        r.engine.prelaunch(&r.alva, "r2").await,
        PrelaunchOutcome::Skipped("saves_off".into())
    );
    r.engine
        .pass(&r.alva, PassScope::Rom("r1".into()))
        .await
        .unwrap();

    assert!(
        r.server.received_requests().await.unwrap().is_empty(),
        "nenhum pedido, nem a lista de aparelhos"
    );
    assert_eq!(r.read("saves/Zelda.srm").as_deref(), Some(&b"local"[..]));
    assert!(r.read("saves/Chrono.srm").is_none());
    assert_eq!(r.base_of(ZELDA).await.unwrap().local_hash, sha(b"old"));
    assert!(r.events().is_empty());

    // Ligar de novo (ausente vale ligado) volta a sincronizar.
    r.sync.devices.set_saves_enabled(true).await.unwrap();
    assert!(r.sync.devices.saves_enabled().await.unwrap());
    r.pass().await.unwrap();
    assert!(!r.server.received_requests().await.unwrap().is_empty());
}

/// Desligar os game saves (ou desligar e ligar de novo) enquanto o primeiro
/// arquivo sobe: o envio em curso termina e a base dele anda, mas o próximo
/// arquivo nem desce nem sobe, e nada muda no disco.
#[tokio::test]
async fn turning_game_saves_off_during_an_upload_stops_the_rest_of_the_list() {
    let _serial = SERIAL.lock().await;
    let (kirby, mario) = ("file:gba/Kirby.srm", "file:gba/Mario.srm");
    for back_on in [false, true] {
        let r = rig(if back_on { "f2-off-on" } else { "f2-off" }).await;
        // Na ordem da biblioteca: Kirby (só aqui, sobe devagar), Mario (a
        // nuvem tem um mais novo) e Zelda (mudou aqui).
        r.rom("r1", "Kirby.gba", "gba").await;
        r.rom("r2", "Mario.gba", "gba").await;
        r.rom("r3", "Zelda.gba", "gba").await;
        r.write("saves/Kirby.srm", b"kirby");
        r.base(mario, "saves/Mario.srm", b"old", b"old", ("s2", "v1"))
            .await;
        r.write("saves/Mario.srm", b"old");
        r.base(ZELDA, "saves/Zelda.srm", b"z-old", b"z-old", ("s3", "v1"))
            .await;
        r.write("saves/Zelda.srm", b"z-new");
        mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
        mount_files(
            &r.server,
            vec![
                row("s2", "Mario.srm", "gba", None, b"new", "v2", Some("dev2")),
                row("s3", "Zelda.srm", "gba", None, b"z-old", "v1", Some("dev1")),
            ],
        )
        .await;
        mount_content(&r.server, "s2", "v2", b"new").await;
        let (arrived, mut first) = tokio::sync::mpsc::unbounded_channel();
        Mock::given(method("POST"))
            .and(path(SAVES))
            .respond_with(Arrived(
                arrived,
                uploaded("s1", "v1").set_delay(Duration::from_millis(1500)),
            ))
            .mount(&r.server)
            .await;

        let (pass, _) = tokio::join!(r.pass(), async {
            first.recv().await;
            let hw = HardwarePayload::default;
            r.sync
                .set_saves_enabled_with(&r.alva, false, hw())
                .await
                .unwrap();
            if back_on {
                r.sync
                    .set_saves_enabled_with(&r.alva, true, hw())
                    .await
                    .unwrap();
            }
        });
        let report = pass.unwrap();
        assert_eq!(
            (report.uploaded, report.downloaded),
            (1, 0),
            "back_on={back_on}: só o envio que já corria"
        );
        assert_eq!(r.reqs("POST", SAVES).await.len(), 1);
        assert_eq!(r.base_of(kirby).await.unwrap().remote_version_id, "v1");
        assert_eq!(r.content_gets().await, 0, "back_on={back_on}");
        assert_eq!(r.read("saves/Mario.srm").unwrap(), b"old");
        assert_eq!(r.base_of(mario).await.unwrap().remote_version_id, "v1");
        assert_eq!(r.base_of(ZELDA).await.unwrap().local_hash, sha(b"z-old"));
        assert!(r.backups().is_empty());
    }
}

/// Os game saves desligam enquanto um save desce: os bytes chegam, mas nada
/// é gravado (nem o backup) e a base fica como estava.
#[tokio::test]
async fn turning_game_saves_off_while_a_save_comes_down_writes_nothing() {
    let _serial = SERIAL.lock().await;
    let r = rig("f2-download").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.base(ZELDA, "saves/Zelda.srm", b"old", b"old", ("s1", "v1"))
        .await;
    r.write("saves/Zelda.srm", b"old");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![row(
            "s1",
            "Zelda.srm",
            "gba",
            None,
            b"new",
            "v2",
            Some("dev2"),
        )],
    )
    .await;
    let (arrived, mut asked) = tokio::sync::mpsc::unbounded_channel();
    Mock::given(method("GET"))
        .and(path(format!("{SAVES}/s1/versions/v2/content")))
        .respond_with(Arrived(
            arrived,
            ResponseTemplate::new(200)
                .set_body_bytes(b"new".to_vec())
                .set_delay(Duration::from_millis(1500)),
        ))
        .mount(&r.server)
        .await;

    let (pass, _) = tokio::join!(r.pass(), async {
        asked.recv().await;
        r.sync
            .set_saves_enabled_with(&r.alva, false, HardwarePayload::default())
            .await
            .unwrap();
    });
    let report = pass.unwrap();
    assert_eq!((report.downloaded, report.deferred), (0, 1));
    assert_eq!(r.content_gets().await, 1);
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"old");
    assert!(r.backups().is_empty());
    assert_eq!(r.base_of(ZELDA).await.unwrap().remote_version_id, "v1");
}

#[tokio::test]
async fn paused_row_makes_no_traffic() {
    let _serial = SERIAL.lock().await;
    let r = rig("paused").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.write("saves/Zelda.srm", b"zelda");
    let mut paused = device("dev1", "Sala");
    paused["paused_at"] = json!("2026-11-13T12:00:00Z");
    mount_devices(&r.server, vec![paused]).await;

    assert_eq!(r.pass().await, Err(SyncError::Paused));
    let all = r.server.received_requests().await.unwrap();
    assert_eq!(all.len(), 1, "só a leitura da lista");
    assert_eq!(all[0].url.path(), DEVICES);
    assert_eq!(r.sync.devices.site_state().await.unwrap(), (true, false));
    assert_eq!(r.sync.runtime().last_error, None);
    assert!(r.base_of(ZELDA).await.is_none());

    // Pausada só aqui: nem a lista.
    r.sync.devices.set_paused(true).await.unwrap();
    assert_eq!(r.pass().await, Err(SyncError::Paused));
    assert_eq!(r.server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn receive_platforms_filters_downloads() {
    let _serial = SERIAL.lock().await;
    let r = rig("receive").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.rom("r2", "Chrono.sfc", "snes").await;
    r.rom("r3", "Mario.gba", "gba").await;
    let mut me = device("dev1", "Sala");
    me["receive_platforms"] = json!(["gba"]);
    mount_devices(&r.server, vec![me]).await;
    mount_files(
        &r.server,
        vec![
            row("s1", "Zelda.srm", "gba", None, b"zelda", "v1", None),
            row("s2", "Chrono.srm", "snes", None, b"chrono", "v1", None),
            // RetroArch plano arquiva em `other`; o jogo daqui é de GBA.
            row("s3", "Mario.srm", "other", None, b"mario", "v1", None),
        ],
    )
    .await;
    mount_content(&r.server, "s1", "v1", b"zelda").await;
    mount_content(&r.server, "s2", "v1", b"chrono").await;
    mount_content(&r.server, "s3", "v1", b"mario").await;

    let report = r.pass().await.unwrap();
    assert_eq!((report.downloaded, report.deferred), (2, 1));
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"zelda");
    assert_eq!(r.read("saves/Mario.srm").unwrap(), b"mario");
    assert!(r.read("saves/Chrono.srm").is_none());
    let mut gets: Vec<String> = r
        .reqs("GET", SAVES)
        .await
        .iter()
        .filter(|q| q.url.path().ends_with("/content"))
        .map(|q| q.url.path().to_owned())
        .collect();
    gets.sort();
    assert_eq!(
        gets,
        vec![
            "/api/v1/saves/s1/versions/v1/content",
            "/api/v1/saves/s3/versions/v1/content"
        ]
    );
}

/// Save da conta apagado no site, e a última versão foi escrita POR ESTA
/// máquina: o dono da linha (ninguém) decide, não quem escreveu. O
/// arquivo vai para o backup e não sobe de novo.
#[tokio::test]
async fn tombstone_of_account_save_backs_up_local() {
    let _serial = SERIAL.lock().await;
    let r = rig("tomb").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.base(ZELDA, "saves/Zelda.srm", b"old", b"old", ("s1", "v1"))
        .await;
    r.write("saves/Zelda.srm", b"old");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![tombstone(row(
            "s1",
            "Zelda.srm",
            "gba",
            None,
            b"old",
            "v1",
            Some("dev1"),
        ))],
    )
    .await;

    let report = r.pass().await.unwrap();
    assert_eq!(report.backed_up, 1);
    assert!(r.read("saves/Zelda.srm").is_none());
    assert_eq!(
        r.backups(),
        vec![("saves/Zelda.srm".to_owned(), b"old".to_vec())]
    );
    // S13: a base fica como marca, e a página do jogo diz que o save foi
    // apagado no site e abre a pasta onde o arquivo foi parar.
    let base = r.base_of(ZELDA).await.unwrap();
    assert!(base.wiped_at.is_some());
    let line = r.engine.save_status("r1").await.unwrap();
    assert_eq!(
        (line.state, line.key.as_deref(), line.versions),
        (SaveLineState::Removed, Some(ZELDA), 0)
    );
    let folder = r.engine.removed_folder(ZELDA).await.unwrap();
    assert!(folder.starts_with(r.path("sync-backups")));
    assert_eq!(
        std::fs::read(folder.join("Zelda.srm")).unwrap(),
        b"old",
        "a pasta é a do arquivo"
    );
    // O aviso da passada conta o que foi para o resguardo.
    assert!(r.events().contains(&SyncEvent::Pass {
        uploaded: 0,
        downloaded: 0,
        backed_up: 1
    }));

    let again = r.pass().await.unwrap();
    assert_eq!((again.uploaded, again.downloaded), (0, 0));
    assert!(
        r.reqs("POST", SAVES).await.is_empty(),
        "a remoção não se desfaz"
    );
    assert!(r.read("saves/Zelda.srm").is_none());
    assert_eq!(
        r.engine.save_status("r1").await.unwrap().state,
        SaveLineState::Removed,
        "a marca fica"
    );

    // Jogou de novo: o save novo é novo, sobe como linha viva e a marca sai.
    r.write("saves/Zelda.srm", b"new run");
    assert_eq!(
        r.engine.save_status("r1").await.unwrap().state,
        SaveLineState::Pending
    );
    mount_upload(&r.server, "s9", "v1").await;
    assert_eq!(r.pass().await.unwrap().uploaded, 1);
    let base = r.base_of(ZELDA).await.unwrap();
    assert_eq!((base.wiped_at, base.backup_path), (None, None));
    assert_eq!(r.engine.removed_folder(ZELDA).await, None);
}

/// S13 num jogo com dois saves (o `.srm` e o `.rtc`): o site apaga um, e a
/// linha da página diz a remoção e abre a pasta dele, não o "sincronizado"
/// do outro. A marca fica até a pessoa jogar de novo.
#[tokio::test]
async fn a_save_removed_on_the_site_wins_over_the_games_other_synced_save() {
    let _serial = SERIAL.lock().await;
    let r = rig("tomb-two").await;
    let rtc = "file:gba/Zelda.rtc";
    r.rom("r1", "Zelda.gba", "gba").await;
    r.base(ZELDA, "saves/Zelda.srm", b"old", b"old", ("s1", "v1"))
        .await;
    r.base(rtc, "saves/Zelda.rtc", b"clock", b"clock", ("s2", "v1"))
        .await;
    r.write("saves/Zelda.srm", b"old");
    r.write("saves/Zelda.rtc", b"clock");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![
            tombstone(row("s1", "Zelda.srm", "gba", None, b"old", "v1", None)),
            row("s2", "Zelda.rtc", "gba", None, b"clock", "v1", None),
        ],
    )
    .await;

    let report = r.pass().await.unwrap();
    assert_eq!((report.backed_up, report.uploaded), (1, 0));
    assert_eq!(r.read("saves/Zelda.rtc").unwrap(), b"clock");
    let line = r.engine.save_status("r1").await.unwrap();
    assert_eq!(
        (
            line.state,
            line.key.as_deref(),
            line.synced_at,
            line.versions
        ),
        (SaveLineState::Removed, Some(ZELDA), None, 0)
    );
    // "Abrir pasta" leva à pasta do arquivo apagado.
    let folder = r.engine.removed_folder(ZELDA).await.unwrap();
    assert_eq!(std::fs::read(folder.join("Zelda.srm")).unwrap(), b"old");

    // Jogou de novo: a marca sai e a linha volta a ser a dos saves.
    r.write("saves/Zelda.srm", b"new run");
    let line = r.engine.save_status("r1").await.unwrap();
    assert_eq!(
        (line.state, line.key.as_deref()),
        (SaveLineState::Pending, Some(ZELDA))
    );
}

/// Um cartão apagado no site é da plataforma inteira: com o outro cartão
/// sincronizado, a linha de cada jogo de PS2 segue dizendo "sincronizado",
/// não "apagado no site". O cartão que foi para o resguardo nem é listado
/// (só os cartões em disco entram); o caminho que chega à linha é um arquivo
/// vazio deixado no lugar dele, que vale por ausente.
#[tokio::test]
async fn a_card_removed_on_the_site_does_not_take_over_every_game_of_the_platform() {
    let _serial = SERIAL.lock().await;
    let r = rig("tomb-card").await;
    let core = Some("system/pcsx2/memcards");
    let (one, two) = (
        "file:ps2/system/pcsx2/memcards/Mcd001.ps2",
        "file:ps2/system/pcsx2/memcards/Mcd002.ps2",
    );
    r.rom("r1", "Gran Turismo 4.iso", "ps2").await;
    r.base(
        one,
        "system/pcsx2/memcards/Mcd001.ps2",
        b"one",
        b"one",
        ("m1", "v1"),
    )
    .await;
    r.base(
        two,
        "system/pcsx2/memcards/Mcd002.ps2",
        b"two",
        b"two",
        ("m2", "v1"),
    )
    .await;
    r.write("system/pcsx2/memcards/Mcd001.ps2", b"one");
    r.write("system/pcsx2/memcards/Mcd002.ps2", b"two");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![
            row("m1", "Mcd001.ps2", "ps2", core, b"one", "v1", None),
            tombstone(row("m2", "Mcd002.ps2", "ps2", core, b"two", "v1", None)),
        ],
    )
    .await;

    assert_eq!(r.pass().await.unwrap().backed_up, 1);
    let synced = (SaveLineState::Synced, Some(one));
    let line = r.engine.save_status("r1").await.unwrap();
    assert_eq!((line.state, line.key.as_deref()), synced);

    // Um arquivo vazio no lugar do cartão apagado: a marca da remoção chega
    // à linha, e mesmo assim o jogo segue com a do cartão sincronizado.
    r.write("system/pcsx2/memcards/Mcd002.ps2", b"");
    let line = r.engine.save_status("r1").await.unwrap();
    assert_eq!((line.state, line.key.as_deref()), synced);
    assert!(r.base_of(two).await.unwrap().wiped_at.is_some());
}

/// D127: a linha própria apagada (states e configurações; arquivo nunca
/// tem dono, então isto passa pelo executor direto) marca a base e deixa
/// o arquivo. Sem arquivo local, uma linha apagada só tira a base.
#[tokio::test]
async fn tombstone_of_own_row_keeps_local_and_clears_base() {
    let _serial = SERIAL.lock().await;
    let r = rig("ownrow").await;
    let key = "state:snes/snes9x/Chrono__quick.state";
    r.write("states/Chrono__quick.state", b"state");
    r.repo
        .base_put(&BaseRow {
            key: key.into(),
            kind: "state".into(),
            remote_save_id: "s1".into(),
            remote_version_id: "v1".into(),
            remote_hash: sha(b"state"),
            local_hash: sha(b"state"),
            local_path: r
                .path("states/Chrono__quick.state")
                .to_string_lossy()
                .into(),
            rom_crc32: None,
            synced_at: 1,
            wiped_at: None,
            backup_path: None,
            local_size: None,
            local_mtime_ns: None,
            local_row: None,
        })
        .await
        .unwrap();
    r.engine
        .base_only(key, Action::MarkBaseWipedKeepLocal)
        .await
        .unwrap();
    assert!(r.base_of(key).await.unwrap().wiped_at.is_some());
    assert_eq!(r.read("states/Chrono__quick.state").unwrap(), b"state");
    assert!(r.server.received_requests().await.unwrap().is_empty());

    // DropBase: arquivo local sumido e linha apagada.
    r.rom("r1", "Zelda.gba", "gba").await;
    r.base(ZELDA, "saves/Zelda.srm", b"old", b"old", ("s1", "v1"))
        .await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![tombstone(row(
            "s1",
            "Zelda.srm",
            "gba",
            None,
            b"old",
            "v1",
            None,
        ))],
    )
    .await;
    r.pass().await.unwrap();
    assert!(r.base_of(ZELDA).await.is_none());
    assert!(r.read("saves/Zelda.srm").is_none());
    assert!(r.backups().is_empty());
    assert_eq!(r.content_gets().await, 0);
}

#[tokio::test]
async fn adopt_writes_the_base_and_nothing_on_disk() {
    let _serial = SERIAL.lock().await;
    let r = rig("adopt").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.write("saves/Zelda.srm", b"same");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![row(
            "s1",
            "Zelda.srm",
            "gba",
            None,
            b"same",
            "v4",
            Some("dev2"),
        )],
    )
    .await;
    mount_content(&r.server, "s1", "v4", b"same").await;

    let report = r.pass().await.unwrap();
    assert_eq!(report, PassReport::default());
    let base = r.base_of(ZELDA).await.unwrap();
    assert_eq!(base.local_hash, sha(b"same"));
    assert_eq!(base.remote_hash, sha(b"same"));
    assert_eq!(
        (
            base.remote_save_id.as_str(),
            base.remote_version_id.as_str()
        ),
        ("s1", "v4")
    );
    assert!(r.reqs("POST", SAVES).await.is_empty());
    assert_eq!(r.content_gets().await, 0);
    assert!(r.backups().is_empty());
}

#[tokio::test]
async fn restore_uploads_the_old_version_as_current() {
    let _serial = SERIAL.lock().await;
    let r = rig("restore").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.base(ZELDA, "saves/Zelda.srm", b"two", b"two", ("s1", "v2"))
        .await;
    r.write("saves/Zelda.srm", b"two");
    mount_devices(
        &r.server,
        vec![device("dev1", "Sala"), device("dev2", "Notebook")],
    )
    .await;
    mount_files(
        &r.server,
        vec![row(
            "s1",
            "Zelda.srm",
            "gba",
            None,
            b"two",
            "v2",
            Some("dev1"),
        )],
    )
    .await;
    Mock::given(method("GET"))
        .and(path(format!("{SAVES}/s1/versions")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"version_id": "v2", "content_hash": sha(b"two"), "size_bytes": 3,
             "server_created_at": "2026-11-13T10:00:00Z", "client_mtime": null,
             "last_seen_at": "2026-11-13T10:00:00Z", "source_client": "reemu",
             "origin_media": "upload", "device_token_id": "dev1"},
            {"version_id": "v1", "content_hash": sha(b"one"), "size_bytes": 3,
             "server_created_at": "2026-11-12T10:00:00Z", "client_mtime": null,
             "last_seen_at": "2026-11-12T10:00:00Z", "source_client": "reemu",
             "origin_media": "upload", "device_token_id": "dev2"}
        ])))
        .mount(&r.server)
        .await;
    mount_content(&r.server, "s1", "v1", b"one").await;
    mount_upload(&r.server, "s1", "v3").await;

    let versions = r.engine.versions(&r.alva, ZELDA).await.unwrap();
    let seen: Vec<(&str, &str, bool)> = versions
        .iter()
        .map(|v| (v.version_id.as_str(), v.machine.as_str(), v.is_current))
        .collect();
    assert_eq!(seen, vec![("v2", "Sala", true), ("v1", "Notebook", false)]);
    assert_eq!(versions[0].device_id.as_deref(), Some("dev1"));
    assert_eq!(versions[1].device_id.as_deref(), Some("dev2"));
    assert_eq!(
        versions[1].created_at,
        parse_time("2026-11-12T10:00:00Z").unwrap().0
    );

    r.engine.restore(&r.alva, ZELDA, "v1").await.unwrap();
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"one");
    assert_eq!(
        r.backups(),
        vec![("saves/Zelda.srm".to_owned(), b"two".to_vec())]
    );
    let posts = r.reqs("POST", SAVES).await;
    assert_eq!(posts.len(), 1);
    assert_eq!(field(&posts[0].body, "file").as_deref(), Some("one"));
    assert_eq!(field(&posts[0].body, "platform").as_deref(), Some("gba"));
    let base = r.base_of(ZELDA).await.unwrap();
    assert_eq!(
        (base.local_hash, base.remote_hash, base.remote_version_id),
        (sha(b"one"), sha(b"one"), "v3".into())
    );
}

#[tokio::test]
async fn prelaunch_times_out_to_skipped() {
    let _serial = SERIAL.lock().await;
    let mut r = rig("timeout").await;
    r.engine.prelaunch_budget = Duration::from_millis(200);
    r.rom("r1", "Zelda.gba", "gba").await;
    Mock::given(method("GET"))
        .and(path(DEVICES))
        .respond_with(devices_body(vec![device("dev1", "Sala")]).set_delay(Duration::from_secs(3)))
        .mount(&r.server)
        .await;
    mount_files(
        &r.server,
        vec![row("s1", "Zelda.srm", "gba", None, b"cloud", "v1", None)],
    )
    .await;
    mount_content(&r.server, "s1", "v1", b"cloud").await;
    r.set_playing(Playing::Loading);

    assert_eq!(
        r.engine.prelaunch(&r.alva, "r1").await,
        PrelaunchOutcome::Skipped("timeout".into())
    );
    assert!(r.read("saves/Zelda.srm").is_none());
    assert!(r.repo.base_all("file").await.unwrap().is_empty());
    // M4: a tela fica sabendo, para o toast de "a nuvem não pôde ser
    // conferida".
    assert!(r.events().contains(&SyncEvent::Prelaunch {
        outcome: "skipped".into(),
        reason: Some("timeout".into())
    }));
}

/// Os 13 nomes de save de um stem, como a listagem de uma ROM os pede.
fn slot_names(stem: &str) -> Vec<(String, String)> {
    let mut names: Vec<(String, String)> = [
        "srm", "sav", "rtc", "fs", "eep", "fla", "mcr", "mcd", "bsv", "mpk", "ldci", "sram", "dsv",
    ]
    .iter()
    .map(|ext| (format!("{stem}.{ext}"), "-".to_owned()))
    .collect();
    names.sort();
    names
}

#[tokio::test]
async fn prelaunch_downloads_only_the_launched_game_with_a_fresh_read() {
    let _serial = SERIAL.lock().await;
    let r = rig("prelaunch").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.rom("r2", "Mario.gba", "gba").await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![
            row("s1", "Zelda.srm", "gba", None, b"zelda", "v1", None),
            row("s2", "Mario.srm", "gba", None, b"mario", "v1", None),
        ],
    )
    .await;
    mount_content(&r.server, "s1", "v1", b"zelda").await;
    mount_content(&r.server, "s2", "v1", b"mario").await;
    r.set_playing(Playing::Loading);

    assert_eq!(
        r.engine.prelaunch(&r.alva, "r1").await,
        PrelaunchOutcome::Downloaded
    );
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"zelda");
    assert!(r.read("saves/Mario.srm").is_none(), "só o jogo que abre");
    let mut asked = listing_filters(&r).await;
    asked.sort();
    assert_eq!(asked, slot_names("Zelda"), "só os nomes do jogo que abre");
    assert_eq!(r.reqs("GET", DEVICES).await.len(), 1);

    // O próximo jogo lê a linha da máquina e a nuvem de novo.
    assert_eq!(
        r.engine.prelaunch(&r.alva, "r2").await,
        PrelaunchOutcome::Downloaded
    );
    assert_eq!(r.read("saves/Mario.srm").unwrap(), b"mario");
    assert_eq!(r.reqs("GET", DEVICES).await.len(), 2);
    assert_eq!(
        r.engine.prelaunch(&r.alva, "r1").await,
        PrelaunchOutcome::UpToDate
    );
}

/// I-3: numa biblioteca grande, a checagem de antes de abrir consulta no
/// disco só as 13 vagas do jogo e pede à nuvem só os nomes dele: o resto
/// da biblioteca não entra no prazo de 5 s.
#[tokio::test]
async fn prelaunch_in_a_big_library_touches_only_the_launched_rom() {
    let _serial = SERIAL.lock().await;
    let r = rig("big-library").await;
    for i in 0..300 {
        r.rom(&format!("r{i:03}"), &format!("Game{i:03}.gba"), "gba")
            .await;
        r.write(&format!("saves/Game{i:03}.srm"), b"local only");
    }
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![
            row("s7", "Game007.srm", "gba", None, b"cloud", "v1", None),
            row("s8", "Game008.srm", "gba", None, b"other", "v1", None),
        ],
    )
    .await;
    mount_content(&r.server, "s7", "v1", b"cloud").await;
    r.set_playing(Playing::Loading);

    let saves = r.path("saves");
    let before = local::probe::count(&saves);
    assert_eq!(
        r.engine.prelaunch(&r.alva, "r007").await,
        PrelaunchOutcome::Conflict
    );
    assert_eq!(
        local::probe::count(&saves) - before,
        13,
        "o disco foi consultado fora das vagas do jogo"
    );
    let mut asked = listing_filters(&r).await;
    asked.sort();
    assert_eq!(asked, slot_names("Game007"));
    // Só o jogo que abre virou conflito; nada do resto foi tocado.
    let conflicts = r.repo.conflicts_all().await.unwrap();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].key, "file:gba/Game007.srm");
    assert!(r.repo.base_all("file").await.unwrap().is_empty());
    assert_eq!(r.content_gets().await, 0);

    // A passada completa lê a pasta de saves uma vez, não 13 por ROM (com
    // um jogo abrindo, nada sobe nem desce).
    r.set_playing(Playing::Running(None));
    let before = local::probe::count(&saves);
    r.pass().await.unwrap();
    assert_eq!(local::probe::count(&saves) - before, 1);
}

/// M5: outra máquina enviou depois da última passada daqui; a checagem de
/// antes de abrir lê a nuvem agora e traz o save novo (a leitura de até
/// 60 s atrás abria o jogo com o save velho).
#[tokio::test]
async fn prelaunch_sees_what_another_machine_uploaded_after_the_last_pass() {
    let _serial = SERIAL.lock().await;
    let r = rig("fresh-listing").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.base(ZELDA, "saves/Zelda.srm", b"old", b"old", ("s1", "v1"))
        .await;
    r.write("saves/Zelda.srm", b"old");
    mount_devices(
        &r.server,
        vec![device("dev1", "Sala"), device("dev2", "Notebook")],
    )
    .await;
    let listing = mount_listing(
        &r.server,
        vec![row(
            "s1",
            "Zelda.srm",
            "gba",
            None,
            b"old",
            "v1",
            Some("dev1"),
        )],
    )
    .await;
    mount_content(&r.server, "s1", "v2", b"newer").await;
    assert_eq!(r.pass().await.unwrap(), PassReport::default());

    // 30 s depois o Notebook envia.
    listing.set(vec![row(
        "s1",
        "Zelda.srm",
        "gba",
        None,
        b"newer",
        "v2",
        Some("dev2"),
    )]);
    r.set_playing(Playing::Loading);
    assert_eq!(
        r.engine.prelaunch(&r.alva, "r1").await,
        PrelaunchOutcome::Downloaded
    );
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"newer");
    assert_eq!(
        r.backups(),
        vec![("saves/Zelda.srm".to_owned(), b"old".to_vec())]
    );
}

/// D118 antes de abrir: outra máquina mudou o save depois da última passada
/// daqui, e este também mudou. A página do jogo só lê o SQLite, não vê
/// conflito guardado e abre a tela de jogo; a checagem de antes de abrir acha
/// o conflito e o load para antes do core, com o código que a tela de jogo
/// transforma no diálogo. Nada é escrito enquanto a pessoa decide.
#[tokio::test]
async fn a_conflict_found_before_launch_stops_the_load_until_the_person_decides() {
    let _serial = SERIAL.lock().await;
    let r = rig("prelaunch-conflict").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.base(ZELDA, "saves/Zelda.srm", b"old", b"old", ("s1", "v1"))
        .await;
    r.write("saves/Zelda.srm", b"old");
    mount_devices(
        &r.server,
        vec![device("dev1", "Sala"), device("dev2", "Notebook")],
    )
    .await;
    let listing = mount_listing(
        &r.server,
        vec![row(
            "s1",
            "Zelda.srm",
            "gba",
            None,
            b"old",
            "v1",
            Some("dev1"),
        )],
    )
    .await;
    mount_content(&r.server, "s1", "v2", b"theirs").await;
    assert_eq!(r.pass().await.unwrap(), PassReport::default());

    // Esta máquina jogou (o envio ainda não saiu) e o Notebook enviou.
    r.write("saves/Zelda.srm", b"mine");
    listing.set(vec![row(
        "s1",
        "Zelda.srm",
        "gba",
        None,
        b"theirs",
        "v2",
        Some("dev2"),
    )]);
    assert_eq!(
        r.engine.save_status("r1").await.unwrap().state,
        SaveLineState::Pending,
        "a página do jogo não tem o que perguntar"
    );

    r.set_playing(Playing::Loading);
    let stopped = r.engine.launch_check(&r.alva, "r1", false).await;
    assert_eq!(
        stopped.map_err(|e| e.code),
        Err(Some(crate::app_error::ErrorCode::SyncConflict))
    );
    // O load parou: nada desceu, subiu ou foi para o backup, e a base é a
    // de antes. O conflito ficou guardado para o diálogo da tela de jogo.
    r.set_playing(Playing::Idle);
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"mine");
    assert!(r.backups().is_empty());
    assert_eq!(r.content_gets().await, 0);
    assert!(r.reqs("POST", SAVES).await.is_empty());
    assert_eq!(r.base_of(ZELDA).await.unwrap().remote_version_id, "v1");
    assert_eq!(
        r.engine.save_status("r1").await.unwrap().state,
        SaveLineState::Conflict
    );
    assert_eq!(
        r.engine.conflicts().await.unwrap()[0].remote.machine,
        "Notebook"
    );

    // "Decidir depois": o load chama de novo e abre com o save daqui.
    r.set_playing(Playing::Loading);
    assert_eq!(r.engine.launch_check(&r.alva, "r1", true).await, Ok(()));
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"mine");
    assert_eq!(r.content_gets().await, 0);

    // "Manter a de Notebook": resolvido sem jogo abrindo, o load de novo
    // não acha conflito e abre com o save que desceu.
    r.set_playing(Playing::Idle);
    r.engine
        .resolve(&r.alva, ZELDA, Keep::Remote)
        .await
        .unwrap();
    r.set_playing(Playing::Loading);
    assert_eq!(r.engine.launch_check(&r.alva, "r1", false).await, Ok(()));
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"theirs");
    assert_eq!(
        r.backups(),
        vec![("saves/Zelda.srm".to_owned(), b"mine".to_vec())]
    );
}

/// M5: a pausa feita no site depois da última passada vale antes de abrir:
/// só a lista de aparelhos é lida, nada da nuvem.
#[tokio::test]
async fn prelaunch_honors_a_pause_made_after_the_last_pass() {
    let _serial = SERIAL.lock().await;
    let r = rig("fresh-pause").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    let mut paused = device("dev1", "Sala");
    paused["paused_at"] = json!("2026-11-13T12:00:00Z");
    Mock::given(method("GET"))
        .and(path(DEVICES))
        .respond_with(seq(vec![
            devices_body(vec![device("dev1", "Sala")]),
            devices_body(vec![paused]),
        ]))
        .mount(&r.server)
        .await;
    mount_files(
        &r.server,
        vec![row("s1", "Zelda.srm", "gba", None, b"cloud", "v1", None)],
    )
    .await;
    mount_content(&r.server, "s1", "v1", b"cloud").await;
    // Uma passada com um jogo aberto: lê a linha e a nuvem, não escreve.
    r.set_playing(Playing::Running(None));
    assert_eq!(r.pass().await.unwrap().deferred, 1);
    let listings = r.listings().await;

    r.set_playing(Playing::Loading);
    assert_eq!(
        r.engine.prelaunch(&r.alva, "r1").await,
        PrelaunchOutcome::Skipped("paused".into())
    );
    assert_eq!(r.reqs("GET", DEVICES).await.len(), 2);
    assert_eq!(r.listings().await, listings, "pausada não lista a nuvem");
    assert!(r.read("saves/Zelda.srm").is_none());
    assert_eq!(r.sync.devices.site_state().await.unwrap(), (true, false));
}

/// Depois de um envio a nuvem já é outra: a checagem de antes de abrir lê
/// de novo e nunca traz a versão anterior por cima do save que subiu.
#[tokio::test]
async fn prelaunch_after_an_upload_lists_again_and_keeps_the_new_save() {
    let _serial = SERIAL.lock().await;
    let r = rig("relist").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.base(ZELDA, "saves/Zelda.srm", b"old", b"old", ("s1", "v1"))
        .await;
    r.write("saves/Zelda.srm", b"newer");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    files_mock()
        .respond_with(seq(vec![
            files_body(vec![row(
                "s1",
                "Zelda.srm",
                "gba",
                None,
                b"old",
                "v1",
                None,
            )]),
            files_body(vec![row(
                "s1",
                "Zelda.srm",
                "gba",
                None,
                b"newer",
                "v2",
                Some("dev1"),
            )]),
        ]))
        .mount(&r.server)
        .await;
    mount_content(&r.server, "s1", "v1", b"old").await;
    mount_upload(&r.server, "s1", "v2").await;

    assert_eq!(r.pass().await.unwrap().uploaded, 1);
    r.set_playing(Playing::Loading);
    assert_eq!(
        r.engine.prelaunch(&r.alva, "r1").await,
        PrelaunchOutcome::UpToDate
    );
    // A completa e as 13 do jogo.
    assert_eq!(r.listings().await, 1 + 13);
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"newer");
    assert_eq!(r.content_gets().await, 0);
}

#[tokio::test]
async fn zero_byte_srm_is_not_uploaded() {
    let _serial = SERIAL.lock().await;
    let r = rig("zero").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.write("saves/Zelda.srm", b"");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    mount_upload(&r.server, "s1", "v1").await;

    let report = r.pass().await.unwrap();
    assert_eq!(report.uploaded, 0);
    assert!(r.reqs("POST", SAVES).await.is_empty());
    assert!(r.base_of(ZELDA).await.is_none());
}

#[tokio::test]
async fn no_srm_write_while_the_game_is_loaded() {
    let _serial = SERIAL.lock().await;
    let r = rig("playing").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.rom("r2", "Mario.gba", "gba").await;
    // O save do jogo aberto mudou na nuvem; o relógio dele mudou aqui.
    r.base(ZELDA, "saves/Zelda.srm", b"old", b"old", ("s1", "v1"))
        .await;
    r.write("saves/Zelda.srm", b"old");
    r.write("saves/Zelda.rtc", b"clock");
    // O save de outro jogo e um cartão de memória, só daqui.
    r.write("saves/Mario.srm", b"mario");
    r.write("system/pcsx2/memcards/Mcd001.ps2", b"card");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    let zelda = row("s1", "Zelda.srm", "gba", None, b"new", "v2", Some("dev2"));
    // Depois da primeira passada a nuvem já tem o save do Mario.
    let mario = row("s2", "Mario.srm", "gba", None, b"mario", "v1", Some("dev1"));
    files_mock()
        .respond_with(seq(vec![
            files_body(vec![zelda.clone()]),
            files_body(vec![zelda, mario]),
        ]))
        .mount(&r.server)
        .await;
    mount_content(&r.server, "s1", "v2", b"new").await;
    mount_upload(&r.server, "s2", "v1").await;

    r.set_playing(Playing::Running(Some("r1".into())));
    let report = r.pass().await.unwrap();
    assert_eq!(
        (report.downloaded, report.uploaded, report.deferred),
        (0, 1, 3)
    );
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"old");
    assert_eq!(r.content_gets().await, 0);
    assert!(r.backups().is_empty());
    let posts = r.reqs("POST", SAVES).await;
    assert_eq!(posts.len(), 1);
    assert_eq!(
        field(&posts[0].body, "filename").as_deref(),
        Some("Mario.srm")
    );

    // Abrindo um jogo, uma passada comum também não escreve nem sobe.
    r.set_playing(Playing::Loading);
    let report = r.pass().await.unwrap();
    assert_eq!((report.downloaded, report.uploaded), (0, 0));
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"old");

    // Jogo fechado: desce o save, sobem o relógio e o cartão.
    r.set_playing(Playing::Idle);
    let report = r.pass().await.unwrap();
    assert_eq!((report.downloaded, report.uploaded), (1, 2));
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"new");
    assert_eq!(
        r.backups(),
        vec![("saves/Zelda.srm".to_owned(), b"old".to_vec())]
    );
}

#[tokio::test]
async fn matches_a_retroarch_row_by_filename_and_uploads_into_it() {
    let _serial = SERIAL.lock().await;
    let r = rig("retroarch").await;
    r.rom("r1", "Chrono.sfc", "snes").await;
    let mut retroarch = row(
        "s9",
        "Chrono.srm",
        "snes",
        Some("Snes9x"),
        b"ra-1",
        "v1",
        Some("dev2"),
    );
    retroarch["core_version"] = json!("1.10");
    r.base(
        "file:snes/Chrono.srm",
        "saves/Chrono.srm",
        b"mine-1",
        b"ra-1",
        ("s9", "v1"),
    )
    .await;
    r.write("saves/Chrono.srm", b"mine-2");
    // Um RetroArch "plano" arquiva em `other`: a linha serve ao Zelda daqui.
    r.rom("r2", "Zelda.gba", "gba").await;
    r.write("saves/Zelda.srm", b"zelda");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![
            // A da plataforma do ReEmu ganha da de `other`.
            row("s8", "Chrono.srm", "other", None, b"stray", "v1", None),
            retroarch,
            row(
                "s5",
                "Zelda.srm",
                "other",
                None,
                b"zelda",
                "v1",
                Some("dev3"),
            ),
        ],
    )
    .await;
    mount_upload(&r.server, "s9", "v2").await;

    let report = r.pass().await.unwrap();
    assert_eq!(report.uploaded, 1);
    let posts = r.reqs("POST", SAVES).await;
    assert_eq!(posts.len(), 1);
    let body = &posts[0].body;
    assert_eq!(field(body, "filename").as_deref(), Some("Chrono.srm"));
    assert_eq!(field(body, "platform").as_deref(), Some("snes"));
    assert_eq!(field(body, "core").as_deref(), Some("Snes9x"));
    // A versão do core também é chave da linha no servidor.
    assert_eq!(field(body, "core_version").as_deref(), Some("1.10"));
    let chrono = r.base_of("file:snes/Chrono.srm").await.unwrap();
    assert_eq!(
        (
            chrono.remote_save_id.as_str(),
            chrono.remote_version_id.as_str()
        ),
        ("s9", "v2")
    );
    // Mesmos bytes na linha `other`: adotada, sem tráfego de bytes.
    assert_eq!(r.base_of(ZELDA).await.unwrap().remote_save_id, "s5");
}

#[tokio::test]
async fn a_new_card_goes_up_with_its_core() {
    let _serial = SERIAL.lock().await;
    let r = rig("card").await;
    r.write("system/pcsx2/memcards/Mcd001.ps2", b"card");
    r.write("system/dc/vmu_save_A1.bin", b"vmu");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    mount_upload(&r.server, "s3", "v1").await;

    assert_eq!(r.pass().await.unwrap().uploaded, 2);
    let posts = r.reqs("POST", SAVES).await;
    let sent: Vec<(Option<String>, Option<String>, Option<String>)> = posts
        .iter()
        .map(|p| {
            (
                field(&p.body, "platform"),
                field(&p.body, "core"),
                field(&p.body, "filename"),
            )
        })
        .collect();
    assert!(sent.contains(&(
        Some("ps2".into()),
        Some("system/pcsx2/memcards".into()),
        Some("Mcd001.ps2".into())
    )));
    assert!(sent.contains(&(
        Some("dreamcast".into()),
        Some("system/dc".into()),
        Some("vmu_save_A1.bin".into())
    )));
    assert!(r
        .base_of("file:ps2/system/pcsx2/memcards/Mcd001.ps2")
        .await
        .is_some());
}

#[tokio::test]
async fn a_card_only_in_the_cloud_comes_down_to_the_system_folder() {
    let _serial = SERIAL.lock().await;
    let r = rig("card-down").await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    let cards = Some("system/pcsx2/memcards");
    mount_files(
        &r.server,
        vec![
            row("s3", "Mcd001.ps2", "ps2", cards, b"card", "v1", None),
            // Nome com pasta nunca escolhe onde o arquivo cai.
            row("s4", "../evil.ps2", "ps2", cards, b"x", "v1", None),
        ],
    )
    .await;
    mount_content(&r.server, "s3", "v1", b"card").await;
    mount_content(&r.server, "s4", "v1", b"x").await;
    assert_eq!(r.pass().await.unwrap().downloaded, 1);
    assert_eq!(r.read("system/pcsx2/memcards/Mcd001.ps2").unwrap(), b"card");
    assert!(r.read("system/pcsx2/evil.ps2").is_none());
    assert_eq!(r.content_gets().await, 1);
}

/// Erro ao ler o disco acaba a passada: nada desce por cima de um save
/// que uma lista curta faria parecer apagado.
#[tokio::test]
async fn a_failed_local_listing_aborts_the_pass() {
    let _serial = SERIAL.lock().await;
    let r = rig("abort").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.base(ZELDA, "saves/Zelda.srm", b"a", b"a", ("s1", "v1"))
        .await;
    r.write("saves/Zelda.srm", b"unsynced");
    // `memcards` é um arquivo: ler a pasta falha sem ser NotFound.
    r.write("system/pcsx2/memcards", b"not a dir");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![row("s1", "Zelda.srm", "gba", None, b"cloud", "v2", None)],
    )
    .await;
    mount_content(&r.server, "s1", "v2", b"cloud").await;
    mount_upload(&r.server, "s1", "v3").await;

    assert!(matches!(r.pass().await, Err(SyncError::Failed(_))));
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"unsynced");
    assert_eq!(r.content_gets().await, 0);
    assert!(r.reqs("POST", SAVES).await.is_empty());
    assert_eq!(r.base_of(ZELDA).await.unwrap().local_hash, sha(b"a"));
    assert_eq!(r.sync.runtime().last_error.as_deref(), Some("failed"));
}

/// Os dois 402 que o Alvanista manda, com o corpo exato de
/// `billing.TierInsufficient` (internal/billing/errors.go).
fn gate_402() -> ResponseTemplate {
    ResponseTemplate::new(402).set_body_json(json!({"error": {
        "code": "tier_insufficient", "current_tier": "gamer",
        "required_quota": "save_sync_enabled", "required_value": true,
        "upgrade_to": "collector"}}))
}

/// A cota cheia: `saves.go` reescreve o 507 `quota_exceeded` do GameKave.
fn quota_402() -> ResponseTemplate {
    ResponseTemplate::new(402).set_body_json(json!({"error": {
        "code": "tier_insufficient", "current_tier": "collector",
        "required_quota": "emu_saves_quota_mb", "required_value": 1024,
        "upgrade_to": "collector"}}))
}

async fn mirror_with_save_sync(r: &Rig) {
    mirror_as(r, "u1").await;
}

/// O espelho do `/me` de uma conta (o AlvaID em `id`), plano com sync.
async fn mirror_as(r: &Rig, alva_id: &str) {
    r.store
        .mirror_put(&Me {
            id: alva_id.into(),
            username: "toy".into(),
            avatar_url: None,
            hero_url: None,
            bio: None,
            profile_url: "https://www.alvanista.com/u/toy".into(),
            card: None,
            entitlements: Some(Entitlements {
                save_sync: true,
                live: None,
            }),
        })
        .await
        .unwrap();
}

/// I-1: a cota cheia chega como o 402 de cota do Alvanista. Os envios
/// param, as descidas seguem, a tela recebe os números, e o espelho do
/// plano não muda: quem é Collector não vê "assine o Collector".
#[tokio::test]
async fn the_real_quota_402_stops_uploads_shows_the_numbers_and_keeps_the_plan() {
    let _serial = SERIAL.lock().await;
    let r = rig("quota").await;
    mirror_with_save_sync(&r).await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.rom("r2", "Mario.gba", "gba").await;
    r.rom("r3", "Chrono.sfc", "snes").await;
    r.write("saves/Zelda.srm", b"zelda");
    r.write("saves/Mario.srm", b"mario");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![row("s9", "Chrono.srm", "snes", None, b"chrono", "v1", None)],
    )
    .await;
    mount_content(&r.server, "s9", "v1", b"chrono").await;
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(quota_402())
        .mount(&r.server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("{SAVES}/quota")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"used_bytes": 100, "limit_bytes": 100})),
        )
        .mount(&r.server)
        .await;

    let report = r.pass().await.unwrap();
    assert_eq!(
        (report.uploaded, report.downloaded, report.deferred),
        (0, 1, 1)
    );
    assert_eq!(
        r.reqs("POST", SAVES).await.len(),
        1,
        "parou no primeiro 402 de cota"
    );
    assert_eq!(report.worst(), Some(SyncError::Quota));
    assert_eq!(r.read("saves/Chrono.srm").unwrap(), b"chrono");
    assert!(r.events().contains(&SyncEvent::Quota {
        used_bytes: 100,
        limit_bytes: 100
    }));
    assert_eq!(r.sync.runtime().last_error.as_deref(), Some("quota"));
    assert_eq!(r.alva.mirrored_save_sync().await, Some(true));
    let st = r.status().await;
    assert_eq!(st.availability, crate::sync::Availability::Ready);
    assert_eq!(st.last_error.as_deref(), Some("quota"));
    assert_eq!(st.quota.map(|q| q.used_bytes), Some(100));
}

#[tokio::test]
async fn the_gate_402_stops_uploads_keeps_downloads_and_shows_no_tier() {
    let _serial = SERIAL.lock().await;
    let r = rig("tier").await;
    mirror_with_save_sync(&r).await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.rom("r3", "Chrono.sfc", "snes").await;
    r.write("saves/Zelda.srm", b"zelda");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![row("s9", "Chrono.srm", "snes", None, b"chrono", "v1", None)],
    )
    .await;
    mount_content(&r.server, "s9", "v1", b"chrono").await;
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(gate_402())
        .mount(&r.server)
        .await;

    let report = r.pass().await.unwrap();
    assert_eq!((report.uploaded, report.downloaded), (0, 1));
    assert_eq!(report.worst(), Some(SyncError::NoTier));
    assert_eq!(r.alva.mirrored_save_sync().await, Some(false));
    assert_eq!(r.read("saves/Chrono.srm").unwrap(), b"chrono");
    assert!(!r
        .events()
        .iter()
        .any(|e| matches!(e, SyncEvent::Quota { .. })));
}

/// M10 (NFR-4): o log (que vai para o diagnóstico) nunca leva o nome de um
/// save, que é o nome da ROM: as falhas de um arquivo levam um rótulo.
#[tokio::test]
async fn failure_logs_never_name_the_save() {
    let _serial = SERIAL.lock().await;
    crate::sync::test_support::captured_logs();
    let r = rig("log-names").await;
    r.rom("r1", "Quuxomatic.gba", "gba").await;
    r.rom("r2", "Quuxomatic Two.gba", "gba").await;
    // Um "save" que não se lê (é uma pasta) e uma descida com bytes que
    // não batem com o hash.
    let unreadable = "file:gba/Quuxomatic.srm";
    r.base(unreadable, "saves/Quuxomatic.srm", b"a", b"a", ("s1", "v1"))
        .await;
    std::fs::create_dir_all(r.path("saves/Quuxomatic.srm")).unwrap();
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![row(
            "s2",
            "Quuxomatic Two.srm",
            "gba",
            None,
            b"good",
            "v1",
            None,
        )],
    )
    .await;
    mount_content(&r.server, "s2", "v1", b"garbled").await;

    let report = r.pass().await.unwrap();
    assert_eq!(report.errors.len(), 2, "{report:?}");
    assert!(r
        .engine
        .resolve(&r.alva, "file:gba/Quuxomatic Two.srm", Keep::Local)
        .await
        .is_err());

    let lines = crate::sync::test_support::captured_logs();
    let failures: Vec<&String> = lines
        .iter()
        .filter(|l| l.contains(&local::log_tag(unreadable)))
        .collect();
    assert!(!failures.is_empty(), "as falhas não chegaram ao log");
    for l in &lines {
        assert!(!l.contains("Quuxomatic"), "nome de save no log: {l}");
    }
}

/// M1: a base é da conta que a gravou. Outra conta nesta máquina, com um
/// save de mesmo nome e outros bytes, não desce por cima do local: sem a
/// base da anterior é conflito, como duas máquinas configuradas à parte.
/// E uma remoção na conta nova não manda o arquivo daqui para o resguardo.
#[tokio::test]
async fn another_account_does_not_inherit_the_base_of_the_previous_one() {
    let _serial = SERIAL.lock().await;
    let r = rig_bare("account").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.rom("r2", "Mario.gba", "gba").await;
    // A máquina sincronizou com a conta A.
    r.sync.devices.set_base_account("alva_A").await.unwrap();
    r.base(
        ZELDA,
        "saves/Zelda.srm",
        b"zelda-a",
        b"zelda-a",
        ("sA", "v1"),
    )
    .await;
    r.write("saves/Zelda.srm", b"zelda-a");
    let mario = "file:gba/Mario.srm";
    r.base(
        mario,
        "saves/Mario.srm",
        b"mario-a",
        b"mario-a",
        ("sM", "v1"),
    )
    .await;
    r.write("saves/Mario.srm", b"mario-a");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![
            row("sB", "Zelda.srm", "gba", None, b"zelda-b", "v1", None),
            tombstone(row("sN", "Mario.srm", "gba", None, b"mario-b", "v1", None)),
        ],
    )
    .await;
    mount_content(&r.server, "sB", "v1", b"zelda-b").await;
    mount_upload(&r.server, "sX", "v1").await;

    // Sem o perfil não se sabe de quem é a conta: nada anda.
    assert_eq!(r.pass().await, Err(SyncError::Offline));
    assert!(r.server.received_requests().await.unwrap().is_empty());

    // A pessoa conectou a conta B.
    mirror_as(&r, "alva_B").await;
    let report = r.pass().await.unwrap();
    assert_eq!(
        (report.conflicts, report.downloaded, report.backed_up),
        (1, 0, 0)
    );
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"zelda-a");
    assert_eq!(r.read("saves/Mario.srm").unwrap(), b"mario-a");
    assert!(r.backups().is_empty());
    assert_eq!(r.content_gets().await, 0);
    assert_eq!(
        r.sync.devices.base_account().await.unwrap().as_deref(),
        Some("alva_B")
    );
    // Sem base, a remoção de B é ausência: o Mario daqui sobe para B.
    assert_eq!(report.uploaded, 1);
    assert_eq!(r.base_of(mario).await.unwrap().remote_save_id, "sX");
    assert!(r.base_of(ZELDA).await.is_none());

    // A mesma conta de novo: a base fica.
    r.pass().await.unwrap();
    assert!(r.base_of(mario).await.is_some());
}

/// N1: sem o AlvaID da conta conectada (nenhum dono gravado e nenhum
/// espelho ainda) a passada acaba offline e não grava nada: uma base
/// escrita agora seria adotada pela primeira conta que aparecesse.
#[tokio::test]
async fn an_unknown_account_ends_offline_and_writes_no_base() {
    let _serial = SERIAL.lock().await;
    let r = rig_bare("unknown-account").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.write("saves/Zelda.srm", b"zelda-local");
    assert!(r.sync.devices.base_account().await.unwrap().is_none());
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![row(
            "s1",
            "Zelda.srm",
            "gba",
            None,
            b"zelda-cloud",
            "v1",
            None,
        )],
    )
    .await;
    mount_content(&r.server, "s1", "v1", b"zelda-cloud").await;
    mount_upload(&r.server, "sX", "v1").await;

    assert_eq!(r.pass().await, Err(SyncError::Offline));
    assert!(r.server.received_requests().await.unwrap().is_empty());
    assert!(r.repo.base_all("file").await.unwrap().is_empty());
    assert!(r.base_of(ZELDA).await.is_none());
    assert!(r.sync.devices.base_account().await.unwrap().is_none());
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"zelda-local");
}

/// N3: a linha do ReEmu (`gba`) do save foi apagada, mas há uma linha viva
/// `other` com o mesmo nome. O save local não mudou desde a base, então a
/// passada desce a cópia `other` por cima, depois de guardar a de cá em
/// `sync-backups`, e a base passa a apontar para a linha `other`.
#[tokio::test]
async fn a_live_other_row_replaces_the_unchanged_local_after_a_backup_when_the_reemu_row_is_deleted(
) {
    let _serial = SERIAL.lock().await;
    let r = rig("tomb-other").await;
    mirror_as(&r, "alva_A").await;
    // Esta máquina já sincronizava com a conta A.
    r.sync.devices.set_base_account("alva_A").await.unwrap();
    r.rom("r1", "Zelda.gba", "gba").await;
    r.base(ZELDA, "saves/Zelda.srm", b"old", b"old", ("s1", "v1"))
        .await;
    r.write("saves/Zelda.srm", b"old");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![
            tombstone(row("s1", "Zelda.srm", "gba", None, b"old", "v1", None)),
            row("s2", "Zelda.srm", "other", None, b"retro", "v7", None),
        ],
    )
    .await;
    mount_content(&r.server, "s2", "v7", b"retro").await;

    let report = r.pass().await.unwrap();
    assert_eq!((report.downloaded, report.backed_up), (1, 0));
    assert_eq!(
        r.backups(),
        vec![("saves/Zelda.srm".to_owned(), b"old".to_vec())]
    );
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"retro");
    let base = r.base_of(ZELDA).await.unwrap();
    assert_eq!(
        (
            base.remote_save_id.as_str(),
            base.remote_version_id.as_str()
        ),
        ("s2", "v7")
    );
    assert_eq!(base.local_hash, sha(b"retro"));
    assert!(base.wiped_at.is_none());
}

/// I-2 e M9: a nuvem recusa um save de N64 maior que o limite da
/// plataforma (413 `save_file_too_large`, corpo do GameKave). A página diz
/// `too_large` e qual arquivo; a passada seguinte não manda os mesmos
/// bytes de novo, mas segue dizendo; bytes novos sobem.
#[tokio::test]
async fn a_too_large_save_is_named_and_not_resent_until_its_bytes_change() {
    let _serial = SERIAL.lock().await;
    let r = rig("too-large").await;
    r.rom("r1", "Mario.n64", "n64").await;
    r.write("saves/Mario.srm", &vec![1u8; 4096]);
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(seq(vec![
            ResponseTemplate::new(413).set_body_json(json!({"error": {
                "code": "save_file_too_large",
                "message": "object exceeds the allowed size", "max_bytes": 65536}})),
            uploaded("s1", "v1"),
        ]))
        .mount(&r.server)
        .await;
    let key = "file:n64/Mario.srm";

    let report = r.pass().await.unwrap();
    assert_eq!(report.errors, vec![(key.to_owned(), SyncError::TooLarge)]);
    let st = r.status().await;
    assert_eq!(st.last_error.as_deref(), Some("too_large"));
    assert_eq!(st.last_error_file.as_deref(), Some("Mario.srm"));
    assert!(r.base_of(key).await.is_none());

    // Os mesmos bytes: nada sobe, a tela segue dizendo qual.
    let again = r.pass().await.unwrap();
    assert_eq!(again.errors, vec![(key.to_owned(), SyncError::TooLarge)]);
    assert_eq!(
        r.reqs("POST", SAVES).await.len(),
        1,
        "reenviou os mesmos bytes"
    );
    assert_eq!(
        r.status().await.last_error_file.as_deref(),
        Some("Mario.srm")
    );

    // O jogo gravou de novo: os bytes novos sobem.
    r.write("saves/Mario.srm", &vec![2u8; 4096]);
    let after = r.pass().await.unwrap();
    assert_eq!((after.uploaded, after.errors.len()), (1, 0));
    assert_eq!(r.reqs("POST", SAVES).await.len(), 2);
    let st = r.status().await;
    assert_eq!((st.last_error, st.last_error_file), (None, None));
}

/// M9: 422 `save_bios_rejected` e 400 `validation_failed` também são
/// recusa de vez: código `rejected`, sem reenvio dos mesmos bytes.
#[tokio::test]
async fn a_rejected_save_is_rejected_not_failed_and_is_not_resent() {
    let _serial = SERIAL.lock().await;
    let r = rig("rejected").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.rom("r2", "Chrono.sfc", "snes").await;
    r.write("saves/Zelda.srm", b"zelda");
    r.write("saves/Chrono.srm", b"chrono");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({"error": {
            "code": "save_bios_rejected", "message": "BIOS images are never stored"}})))
        .mount(&r.server)
        .await;

    let report = r.pass().await.unwrap();
    assert_eq!(report.errors.len(), 2);
    assert!(report.errors.iter().all(|(_, e)| *e == SyncError::Rejected));
    assert_eq!(r.sync.runtime().last_error.as_deref(), Some("rejected"));
    r.pass().await.unwrap();
    assert_eq!(r.reqs("POST", SAVES).await.len(), 2, "um envio por arquivo");
}

#[tokio::test]
async fn save_status_reports_what_the_game_page_shows() {
    let _serial = SERIAL.lock().await;
    let r = rig("saveline").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    let state = |s: SaveLineStatus| (s.state, s.key);

    let none = r.engine.save_status("r1").await.unwrap();
    assert_eq!(state(none), (SaveLineState::None, None));
    r.write("saves/Zelda.srm", b"a");
    let pending = r.engine.save_status("r1").await.unwrap();
    assert_eq!(state(pending), (SaveLineState::Pending, Some(ZELDA.into())));
    r.base(ZELDA, "saves/Zelda.srm", b"a", b"a", ("s1", "v1"))
        .await;
    let synced = r.engine.save_status("r1").await.unwrap();
    assert_eq!(synced.state, SaveLineState::Synced);
    assert_eq!(synced.synced_at, Some(1));
    r.repo
        .conflict_put(&ConflictRow {
            key: ZELDA.into(),
            local_hash: sha(b"a"),
            local_mtime: 1,
            local_size: 1,
            remote_save_id: "s1".into(),
            remote_version_id: "v2".into(),
            remote_hash: sha(b"b"),
            remote_device_label: None,
            remote_client_mtime: None,
            remote_size: 1,
            remote_deleted: false,
            rom_id: Some("r1".into()),
            seen_at: 1,
        })
        .await
        .unwrap();
    let conflict = r.engine.save_status("r1").await.unwrap();
    assert_eq!(
        state(conflict),
        (SaveLineState::Conflict, Some(ZELDA.into()))
    );
    r.repo.conflict_delete(ZELDA).await.unwrap();
    r.sync.devices.set_enabled(false).await.unwrap();
    let off = r.engine.save_status("r1").await.unwrap();
    assert_eq!((off.state, off.key), (SaveLineState::None, None));
    assert!(r.server.received_requests().await.unwrap().is_empty());
}

/// Os três portões da linha do jogo: sem rede, e `none` mesmo com save e
/// com conflito guardado.
#[tokio::test]
async fn save_status_is_none_without_network_when_sync_is_off_revoked_or_saves_off() {
    let _serial = SERIAL.lock().await;
    let r = rig("saveline-gates").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.write("saves/Zelda.srm", b"a");
    r.repo
        .conflict_put(&ConflictRow {
            key: ZELDA.into(),
            local_hash: sha(b"a"),
            local_mtime: 1,
            local_size: 1,
            remote_save_id: "s1".into(),
            remote_version_id: "v2".into(),
            remote_hash: sha(b"b"),
            remote_device_label: None,
            remote_client_mtime: None,
            remote_size: 1,
            remote_deleted: false,
            rom_id: Some("r1".into()),
            seen_at: 1,
        })
        .await
        .unwrap();
    let state = |s: SaveLineStatus| (s.state, s.key, s.versions);
    assert_eq!(
        r.engine.save_status("r1").await.unwrap().state,
        SaveLineState::Conflict
    );

    // 1. sync desligado
    r.sync.devices.set_enabled(false).await.unwrap();
    assert_eq!(
        state(r.engine.save_status("r1").await.unwrap()),
        (SaveLineState::None, None, 0)
    );
    r.sync.devices.set_enabled(true).await.unwrap();

    // 2. aparelho revogado
    r.sync.devices.set_site_state(false, true).await.unwrap();
    assert_eq!(
        state(r.engine.save_status("r1").await.unwrap()),
        (SaveLineState::None, None, 0)
    );
    r.sync.devices.set_site_state(false, false).await.unwrap();

    // 3. game saves desligados
    r.sync.devices.set_saves_enabled(false).await.unwrap();
    assert_eq!(
        state(r.engine.save_status("r1").await.unwrap()),
        (SaveLineState::None, None, 0)
    );
    r.sync.devices.set_saves_enabled(true).await.unwrap();

    assert_eq!(
        r.engine.save_status("r1").await.unwrap().state,
        SaveLineState::Conflict
    );
    assert!(r.server.received_requests().await.unwrap().is_empty());
}

/// Ação manual: com os game saves desligados, resolver um conflito que já
/// existe continua valendo.
#[tokio::test]
async fn resolve_still_works_with_saves_off() {
    let _serial = SERIAL.lock().await;
    let r = conflict_rig("resolve-saves-off").await;
    r.pass().await.unwrap();
    r.sync.devices.set_saves_enabled(false).await.unwrap();

    r.engine
        .resolve(&r.alva, ZELDA, Keep::Remote)
        .await
        .unwrap();
    assert_eq!(r.read("saves/Zelda.srm").unwrap(), b"theirs");
    assert!(r.repo.conflicts_all().await.unwrap().is_empty());
}

#[tokio::test]
async fn sync_now_runs_the_pass_before_hardware_and_quota() {
    let _serial = SERIAL.lock().await;
    let r = rig("now").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.write("saves/Zelda.srm", b"zelda");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    mount_upload(&r.server, "s1", "v1").await;
    Mock::given(method("PATCH"))
        .and(path(format!("{SAVES}/device")))
        .respond_with(ResponseTemplate::new(200).set_body_json(device("dev1", "Sala")))
        .mount(&r.server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("{SAVES}/quota")))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"used_bytes": 5, "limit_bytes": 50})),
        )
        .mount(&r.server)
        .await;

    let st = r
        .sync
        .now_with(&r.alva, HardwarePayload::default(), Some(&r.engine), || {})
        .await
        .unwrap();
    assert!(r.base_of(ZELDA).await.is_some());
    assert_eq!(st.last_error, None);
    assert!(st.last_pass_at.is_some());
    assert_eq!(st.quota.map(|q| q.used_bytes), Some(5));
    let order: Vec<String> = r
        .server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .map(|q| format!("{} {}", q.method, q.url.path()))
        .collect();
    let at = |what: &str| order.iter().position(|o| o == what).unwrap();
    assert!(at("POST /api/v1/saves") < at("PATCH /api/v1/saves/device"));
}

#[tokio::test]
async fn sync_now_with_a_live_row_does_not_read_a_bare_401_as_revoked() {
    let _serial = SERIAL.lock().await;
    let r = rig("now401").await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    for (m, p) in [("PATCH", "/device"), ("GET", "/quota")] {
        Mock::given(method(m))
            .and(path(format!("{SAVES}{p}")))
            .respond_with(unauthorized())
            .mount(&r.server)
            .await;
    }
    let st = r
        .sync
        .now_with(&r.alva, HardwarePayload::default(), Some(&r.engine), || {})
        .await
        .unwrap();
    assert!(!st.revoked && st.enabled, "{st:?}");
    assert_eq!(st.last_error.as_deref(), Some("offline"));
    assert_eq!(
        r.sync.devices.token().unwrap().as_deref(),
        Some("asv_secret")
    );
}

#[test]
fn the_owner_is_the_row_owner_never_the_writer() {
    let mut v = row("s1", "Zelda.srm", "gba", None, b"x", "v1", Some("dev1"));
    let account: RemoteFile = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(remote_of(&account).unwrap().device_token_id, None);
    v["device_token_id"] = json!("devX");
    let owned: RemoteFile = serde_json::from_value(v).unwrap();
    assert_eq!(
        remote_of(&owned).unwrap().device_token_id.as_deref(),
        Some("devX")
    );
    // Linha apagada sem versão ainda é uma marca de apagado.
    let mut gone = tombstone(row("s2", "Zelda.srm", "gba", None, b"x", "v1", None));
    gone["current"] = Value::Null;
    let gone: RemoteFile = serde_json::from_value(gone).unwrap();
    assert!(remote_of(&gone).unwrap().deleted);
    // Linha viva sem versão: nada a baixar.
    let mut empty = row("s3", "Zelda.srm", "gba", None, b"x", "v1", None);
    empty["current"] = Value::Null;
    let empty: RemoteFile = serde_json::from_value(empty).unwrap();
    assert_eq!(remote_of(&empty), None);
}

fn save_file(platform: &'static str, core: Option<&'static str>, filename: &str) -> SaveFile {
    SaveFile {
        key: format!("file:{platform}/{filename}"),
        rom_id: None,
        rom_crc32: None,
        game_uuid: None,
        platform,
        core,
        filename: filename.into(),
        path: PathBuf::from(filename),
        is_folder: core.is_some_and(|c| c.starts_with("saves/")),
    }
}

fn file_row(v: Value) -> RemoteFile {
    serde_json::from_value(v).unwrap()
}

fn written_at(mut v: Value, when: &str) -> Value {
    v["current"]["server_created_at"] = json!(when);
    v
}

#[test]
fn pick_follows_platform_then_other_and_prefers_live_account_newest() {
    let snes = save_file("snes", None, "Chrono.srm");
    let rows = [
        file_row(row("o1", "Chrono.srm", "other", None, b"x", "v1", None)),
        file_row(row(
            "s1",
            "Chrono.srm",
            "snes",
            Some("Snes9x"),
            b"x",
            "v1",
            None,
        )),
    ];
    assert_eq!(
        pick(&by_name(&rows, NameCase::HERE), &snes)
            .unwrap()
            .save_id,
        "s1"
    );
    let only_other = [file_row(row(
        "o1",
        "Chrono.srm",
        "other",
        None,
        b"x",
        "v1",
        None,
    ))];
    assert_eq!(
        pick(&by_name(&only_other, NameCase::HERE), &snes)
            .unwrap()
            .save_id,
        "o1"
    );
    let zelda = save_file("gba", None, "Zelda.srm");
    assert!(pick(&by_name(&only_other, NameCase::HERE), &zelda).is_none());

    // Entre várias da mesma plataforma: a viva, a da conta, a mais nova.
    let snes_row = |id: &str, when: &str| {
        written_at(row(id, "Chrono.srm", "snes", None, b"x", "v1", None), when)
    };
    let older = snes_row("a", "2026-11-13T10:00:00Z");
    let newer = snes_row("b", "2026-11-13T10:00:00.5Z");
    let dead_newest = tombstone(snes_row("c", "2026-11-14T00:00:00Z"));
    let mut device_newest = snes_row("d", "2026-11-15T00:00:00Z");
    device_newest["device_token_id"] = json!("devX");
    let rows: Vec<RemoteFile> = [older, newer, dead_newest, device_newest]
        .into_iter()
        .map(file_row)
        .collect();
    assert_eq!(
        pick(&by_name(&rows, NameCase::HERE), &snes)
            .unwrap()
            .save_id,
        "b"
    );

    // Linha de cartão ou VMU nunca serve a save de ROM.
    let card_row = [file_row(row(
        "k",
        "Chrono.srm",
        "snes",
        Some("system/dc"),
        b"x",
        "v1",
        None,
    ))];
    assert!(pick(&by_name(&card_row, NameCase::HERE), &snes).is_none());
    // Cartão: mesma pasta, e o nome como o disco compara (no Windows e no
    // macOS sem maiúsculas; no Linux `MCD001.PS2` é outro arquivo).
    let card = save_file("ps2", Some("system/pcsx2/memcards"), "Mcd001.ps2");
    let cards = [
        file_row(row(
            "m1",
            "MCD001.PS2",
            "ps2",
            Some("system/pcsx2/memcards"),
            b"x",
            "v1",
            None,
        )),
        file_row(row(
            "m2",
            "Mcd001.ps2",
            "ps2",
            Some("other/folder"),
            b"x",
            "v1",
            None,
        )),
    ];
    assert_eq!(
        pick(&by_name(&cards, NameCase::Fold), &card)
            .unwrap()
            .save_id,
        "m1"
    );
    assert!(pick(&by_name(&cards, NameCase::Exact), &card).is_none());

    // M6: a linha do ReEmu apagada no site não esconde a `other` viva
    // que um RetroArch plano segue escrevendo; sem viva, a apagada vale.
    let dead_snes = file_row(tombstone(row(
        "t1",
        "Chrono.srm",
        "snes",
        None,
        b"x",
        "v1",
        None,
    )));
    let live_other = file_row(row("o1", "Chrono.srm", "other", None, b"x", "v1", None));
    let rows = [dead_snes.clone(), live_other];
    assert_eq!(
        pick(&by_name(&rows, NameCase::HERE), &snes)
            .unwrap()
            .save_id,
        "o1"
    );
    let dead_other = file_row(tombstone(row(
        "t2",
        "Chrono.srm",
        "other",
        None,
        b"x",
        "v1",
        None,
    )));
    let rows = [dead_other, dead_snes];
    assert_eq!(
        pick(&by_name(&rows, NameCase::HERE), &snes)
            .unwrap()
            .save_id,
        "t1"
    );
}

/// No Linux `Game.srm` e `game.srm` são dois arquivos (duas ROMs cujo nome
/// só muda nas maiúsculas): a passada completa dá uma chave a cada um, com a
/// linha dela, e nenhum some da conciliação. No Windows e no macOS o disco
/// vê um arquivo só, e fica o primeiro. A regra vem de fora: o caso do Linux
/// roda em qualquer sistema.
#[tokio::test]
async fn saves_that_differ_only_in_case_are_two_files_where_the_disk_says_so() {
    let _serial = SERIAL.lock().await;
    for (case, want) in [
        (
            NameCase::Exact,
            vec![("file:snes/Game.srm", "s1"), ("file:snes/game.srm", "s2")],
        ),
        (NameCase::Fold, vec![("file:snes/Game.srm", "s1")]),
    ] {
        let mut r = rig(&format!("case-{case:?}")).await;
        r.engine.name_case = case;
        r.rom("r1", "Game.sfc", "snes").await;
        r.rom("r2", "game.sfc", "snes").await;
        let files: Vec<RemoteFile> = [
            row("s1", "Game.srm", "snes", None, b"upper", "v1", None),
            row("s2", "game.srm", "snes", None, b"lower", "v1", None),
        ]
        .into_iter()
        .map(file_row)
        .collect();
        // Nada em disco: só a nuvem diz que os arquivos existem.
        let local = account_saves(&r.roms, &r.path("saves"), &r.path("system"))
            .await
            .unwrap();
        let entries = r
            .engine
            .entries(&local, &files, &PassScope::All)
            .await
            .unwrap();
        let got: Vec<(&str, &str)> = entries
            .iter()
            .map(|e| {
                let row = e.row.as_ref().unwrap();
                (e.file.key.as_str(), row.save_id.as_str())
            })
            .collect();
        assert_eq!(got, want, "{case:?}");
    }
}

/// A atualização no Linux: até a 0.1.16 o cartão `Mcd001.ps2` daqui seguia a
/// linha `MCD001.PS2` (o nome do cartão comparava sem maiúsculas). Com a
/// comparação exata o par continua pela base: a primeira passada não sobe
/// uma segunda linha nem desce um segundo cartão. No Windows e no macOS
/// nada muda.
#[tokio::test]
async fn a_card_paired_across_case_keeps_its_row_after_the_upgrade() {
    let _serial = SERIAL.lock().await;
    let key = "file:ps2/system/pcsx2/memcards/Mcd001.ps2";
    let cloud = || {
        row(
            "m1",
            "MCD001.PS2",
            "ps2",
            Some("system/pcsx2/memcards"),
            b"card",
            "v1",
            None,
        )
    };
    for case in [NameCase::Exact, NameCase::Fold] {
        let mut r = rig(&format!("case-card-{case:?}")).await;
        r.engine.name_case = case;
        r.write("system/pcsx2/memcards/Mcd001.ps2", b"card");
        r.base(
            key,
            "system/pcsx2/memcards/Mcd001.ps2",
            b"card",
            b"card",
            ("m1", "v1"),
        )
        .await;
        mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
        mount_files(&r.server, vec![cloud()]).await;

        // Uma chave, a do cartão daqui, com a linha que a base segue.
        let local = account_saves(&r.roms, &r.path("saves"), &r.path("system"))
            .await
            .unwrap();
        let files = [file_row(cloud())];
        let entries = r
            .engine
            .entries(&local, &files, &PassScope::All)
            .await
            .unwrap();
        let got: Vec<(&str, Option<&str>)> = entries
            .iter()
            .map(|e| {
                let row = e.row.as_ref().map(|x| x.save_id.as_str());
                (e.file.key.as_str(), row)
            })
            .collect();
        assert_eq!(got, vec![(key, Some("m1"))], "{case:?}");

        let report = r.pass().await.unwrap();
        assert_eq!((report.uploaded, report.downloaded), (0, 0), "{case:?}");
        assert!(r.reqs("POST", SAVES).await.is_empty(), "{case:?}");
        assert_eq!(r.content_gets().await, 0, "{case:?}");
        assert!(r.backups().is_empty(), "{case:?}");
        assert_eq!(r.base_of(key).await.unwrap().remote_save_id, "m1");
    }
}

#[test]
fn parse_time_reads_rfc3339_with_fractions_and_offsets() {
    assert_eq!(parse_time("2026-11-13T10:00:00Z"), Some((1_794_564_000, 0)));
    assert_eq!(
        parse_time("2026-11-13T10:00:00.250Z"),
        Some((1_794_564_000, 250_000_000))
    );
    assert_eq!(
        parse_time("2026-11-13T07:00:00-03:00"),
        Some((1_794_564_000, 0))
    );
    assert_eq!(
        parse_time("2026-11-13T10:00:00.123456789123Z"),
        Some((1_794_564_000, 123_456_789))
    );
    for bad in [
        "2026-13-01T00:00:00Z",
        "yesterday",
        "2026-11-13T10:00:00",
        "2026-11-13T10:00:00.Z",
        "+026-11-13T10:00:00Z",
    ] {
        assert_eq!(parse_time(bad), None, "{bad}");
    }
    assert!(parse_time("2026-11-13T10:00:00.5Z") > parse_time("2026-11-13T10:00:00Z"));
}

#[test]
fn backup_stamps_use_the_local_clock() {
    let stamp = local_stamp();
    let at = chrono::NaiveDateTime::parse_from_str(&stamp, "%Y%m%d-%H%M%S").unwrap();
    let now = chrono::Local::now().naive_local();
    assert!((now - at).num_seconds().abs() <= 5, "{stamp}");
}

#[tokio::test]
async fn backups_keep_the_relative_path_and_never_overwrite() {
    let _serial = SERIAL.lock().await;
    let r = rig("backup").await;
    r.engine.new_stamp();
    r.write("saves/Zelda.srm", b"one");
    let first = r.engine.backup(&r.path("saves/Zelda.srm")).unwrap();
    r.write("saves/Zelda.srm", b"two");
    let second = r.engine.backup(&r.path("saves/Zelda.srm")).unwrap();
    assert_ne!(first, second);
    assert_eq!(
        second.file_name().unwrap().to_string_lossy(),
        "Zelda.srm (2)"
    );
    assert_eq!(std::fs::read(&first).unwrap(), b"one");
    assert_eq!(std::fs::read(&second).unwrap(), b"two");
    assert_eq!(
        r.read("saves/Zelda.srm").unwrap(),
        b"two",
        "o original fica"
    );
    // Fora da pasta de dados: só o nome.
    let outside = temp("backup-outside").join("Card.ps2");
    std::fs::write(&outside, b"c").unwrap();
    let third = r.engine.backup(&outside).unwrap();
    assert_eq!(
        third.parent().unwrap().parent().unwrap(),
        r.path("sync-backups")
    );
}

/// Fix R18 item 1: o prazo de antes de abrir corta a passada no meio de
/// uma renovação do par do parceiro. O servidor já trocou o par: o novo é
/// gravado assim mesmo e a sessão segue.
#[tokio::test]
async fn prelaunch_timeout_during_a_renewal_keeps_the_session() {
    let _serial = SERIAL.lock().await;
    let mut r = rig("renewal").await;
    r.engine.prelaunch_budget = Duration::from_millis(100);
    r.rom("r1", "Zelda.gba", "gba").await;
    Mock::given(method("GET"))
        .and(path(DEVICES))
        .respond_with(ResponseTemplate::new(401))
        .mount(&r.server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/partner/oauth/token"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({
                    "access_token": "alp_2", "refresh_token": "alr_2",
                    "token_type": "Bearer", "expires_in": 3600
                }))
                .set_delay(Duration::from_millis(400)),
        )
        .expect(1)
        .mount(&r.server)
        .await;
    r.set_playing(Playing::Loading);

    assert_eq!(
        r.engine.prelaunch(&r.alva, "r1").await,
        PrelaunchOutcome::Skipped("timeout".into())
    );
    let mut stored = None;
    for _ in 0..100 {
        stored = r.store.load_tokens().await.unwrap();
        if stored == Some(tokens("2")) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(stored, Some(tokens("2")), "o par novo se perdeu");
    assert!(r.store.has_session().await.unwrap());
    assert_eq!(
        r.sync.devices.token().unwrap().as_deref(),
        Some("asv_secret")
    );
}

/// Fix R18 item 1: a renovação que o prazo cortou descobre que a conta
/// acabou no site. O aparelho é revogado e esquecido mesmo sem ninguém
/// esperando: o `asv_` não fica no chaveiro.
#[tokio::test]
async fn a_dropped_prelaunch_that_finds_the_account_ended_still_forgets_the_device() {
    let _serial = SERIAL.lock().await;
    let mut r = rig("ended").await;
    r.engine.prelaunch_budget = Duration::from_millis(100);
    r.rom("r1", "Zelda.gba", "gba").await;
    Mock::given(method("GET"))
        .and(path(DEVICES))
        .respond_with(ResponseTemplate::new(401))
        .mount(&r.server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/partner/oauth/token"))
        .respond_with(
            ResponseTemplate::new(400)
                .set_body_json(json!({"error": "invalid_grant"}))
                .set_delay(Duration::from_millis(400)),
        )
        .mount(&r.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(format!("{SAVES}/device")))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&r.server)
        .await;
    r.set_playing(Playing::Loading);

    assert_eq!(
        r.engine.prelaunch(&r.alva, "r1").await,
        PrelaunchOutcome::Skipped("timeout".into())
    );
    // O esquecer apaga o SQLite e depois o chaveiro: espera os dois.
    for _ in 0..100 {
        if r.sync.devices.device().await.unwrap().is_none()
            && r.sync.devices.token().unwrap().is_none()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(r.sync.devices.device().await.unwrap(), None);
    assert_eq!(r.sync.devices.token().unwrap(), None, "asv_ no chaveiro");
    assert!(!r.store.has_session().await.unwrap());
}

/// M4: com um load em andamento e um core aberto, o `current_rom` ainda é
/// o do jogo anterior; sem core, o load ainda deixa a passada de antes de
/// abrir escrever.
#[test]
fn the_probe_never_names_the_previous_game_while_loading() {
    let prev = || Some("r-old".to_owned());
    assert_eq!(playing_from(true, true, prev()), Playing::Running(None));
    assert_eq!(playing_from(true, false, prev()), Playing::Running(prev()));
    assert_eq!(playing_from(false, true, prev()), Playing::Loading);
    assert_eq!(playing_from(false, false, None), Playing::Idle);
}

/// M5: duas ROMs de mesmo stem dividem o arquivo; fechar a segunda também
/// sobe o save.
#[tokio::test]
async fn a_rom_pass_takes_the_file_its_stem_shares_with_another_rom() {
    let _serial = SERIAL.lock().await;
    let r = rig("shared-stem").await;
    r.rom("r1", "Game.gba", "gba").await;
    r.rom("r2", "Game.nes", "nes").await;
    r.write("saves/Game.srm", b"played on nes");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    mount_upload(&r.server, "s1", "v1").await;

    let report = r
        .engine
        .pass(&r.alva, PassScope::Rom("r2".into()))
        .await
        .unwrap();
    assert_eq!(report.uploaded, 1);
    assert!(r.base_of("file:gba/Game.srm").await.is_some());
}

/// M6: o jogo saiu da biblioteca; o conflito dele sai da lista na
/// passada seguinte, em vez de contar na página para sempre.
#[tokio::test]
async fn a_conflict_whose_rom_left_the_library_is_dropped() {
    let _serial = SERIAL.lock().await;
    let r = rig("orphan-conflict").await;
    r.repo
        .conflict_put(&ConflictRow {
            key: ZELDA.into(),
            local_hash: sha(b"a"),
            local_mtime: 1,
            local_size: 1,
            remote_save_id: "s1".into(),
            remote_version_id: "v2".into(),
            remote_hash: sha(b"b"),
            remote_device_label: None,
            remote_client_mtime: None,
            remote_size: 1,
            remote_deleted: false,
            rom_id: Some("r1".into()),
            seen_at: 1,
        })
        .await
        .unwrap();
    assert_eq!(r.status().await.conflicts, 1);
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;

    r.pass().await.unwrap();
    assert!(r.repo.conflicts_all().await.unwrap().is_empty());
    assert_eq!(r.status().await.conflicts, 0);
}

/// M7: um 200 sem `devices` é resposta ilegível: a passada acaba offline e
/// a máquina não vira revogada.
#[tokio::test]
async fn an_unexpected_device_list_is_offline_not_revoked() {
    let _serial = SERIAL.lock().await;
    let r = rig("odd-list").await;
    Mock::given(method("GET"))
        .and(path(DEVICES))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"items": []})))
        .mount(&r.server)
        .await;
    assert_eq!(r.pass().await, Err(SyncError::Offline));
    assert_eq!(
        r.sync.devices.token().unwrap().as_deref(),
        Some("asv_secret")
    );
    assert!(r.sync.devices.enabled().await.unwrap());
    assert_eq!(r.sync.devices.site_state().await.unwrap(), (false, false));
}

/// M8: o app fechou entre o temporário e o `rename`. A próxima passada
/// tira os `.sync-tmp` e só eles.
#[tokio::test]
async fn stale_temporaries_are_swept_at_pass_start() {
    let _serial = SERIAL.lock().await;
    let r = rig("sweep").await;
    r.write("saves/Zelda.srm.sync-tmp", b"half");
    r.write("system/pcsx2/memcards/Mcd001.ps2.sync-tmp", b"half");
    r.write("system/dc/vmu_save_A1.bin.sync-tmp", b"half");
    // O temporário da própria sessão e outros arquivos ficam.
    r.write("saves/Zelda.srm.tmp", b"session");
    r.write("saves/notes.txt", b"mine");
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;

    r.pass().await.unwrap();
    assert!(r.read("saves/Zelda.srm.sync-tmp").is_none());
    assert!(r
        .read("system/pcsx2/memcards/Mcd001.ps2.sync-tmp")
        .is_none());
    assert!(r.read("system/dc/vmu_save_A1.bin.sync-tmp").is_none());
    assert_eq!(r.read("saves/Zelda.srm.tmp").unwrap(), b"session");
    assert_eq!(r.read("saves/notes.txt").unwrap(), b"mine");
}

// --- save states (D116, D122, D127) ------------------------------------

const CORE: &str = "snes9x_libretro";
const V163: &str = "1.63 fae2fea";
const CHRONO: &str = "Chrono Trigger (USA).sfc";
const SLOT3: &str = "Chrono Trigger (USA)__slot3.state";
const SLOT3_KEY: &str = "state:snes/snes9x_libretro/Chrono Trigger (USA)__slot3.state";

impl Rig {
    /// Grava um save state como o app grava (`save_state::save`).
    async fn save_state(
        &self,
        rom: &str,
        slot: Option<u32>,
        version: Option<&str>,
        bytes: &[u8],
        thumb: Option<&[u8]>,
    ) -> domain::save_state::SaveStateMetadata {
        crate::save_state::save(
            &self.states,
            &self.path("saves"),
            rom,
            CORE,
            slot,
            bytes,
            thumb,
            None,
            version.map(Into::into),
        )
        .await
        .unwrap()
    }

    async fn state_pass(&self, rom: &str) -> Result<PassReport, SyncError> {
        self.engine
            .pass(&self.alva, PassScope::State(rom.into()))
            .await
    }

    /// Os envios `kind=state`, na ordem em que chegaram.
    async fn state_posts(&self) -> Vec<Request> {
        self.reqs("POST", SAVES)
            .await
            .into_iter()
            .filter(|q| field(&q.body, "kind").as_deref() == Some("state"))
            .collect()
    }

    /// As listagens de um `kind`.
    async fn kind_listings(&self, kind: &str) -> Vec<Request> {
        self.reqs("GET", SAVES)
            .await
            .into_iter()
            .filter(|q| {
                q.url.path() == SAVES && q.url.query_pairs().any(|(k, v)| k == "kind" && v == kind)
            })
            .collect()
    }

    /// Por que o state desta chave fica só aqui (`None`: não fica).
    fn local_only(&self, key: &str) -> Option<&'static str> {
        self.sync
            .runtime()
            .states_local
            .iter()
            .find(|((_, k), _)| k == key)
            .map(|(_, (reason, _))| *reason)
    }
}

/// Uma linha `kind=state` desta máquina (dona `dev1`).
fn state_row(save_id: &str, filename: &str, bytes: &[u8], version: &str) -> Value {
    json!({
        "save_id": save_id, "filename": filename, "slug": null, "kind": "state",
        "platform": "snes", "game_uuid": null, "core": CORE, "core_version": V163,
        "visibility": "private",
        "current": {
            "version_id": version, "content_hash": sha(bytes), "size_bytes": bytes.len(),
            "server_created_at": "2026-11-13T10:00:00Z", "client_mtime": null,
            "last_seen_at": "2026-11-13T10:00:00Z", "source_client": "reemu",
            "origin_media": "upload", "device_token_id": "dev1"
        },
        "version_count": 1, "deleted_at": null, "device_token_id": "dev1"
    })
}

/// A listagem dos states desta máquina: só responde a `kind=state` com o
/// dono e as apagadas, como o motor tem de pedir.
async fn mount_states(server: &MockServer) -> Listing {
    let listing = Listing(Arc::new(Mutex::new(Vec::new())));
    Mock::given(method("GET"))
        .and(path(SAVES))
        .and(query_param("kind", "state"))
        .and(query_param("device_token_id", "dev1"))
        .and(query_param("include_deleted", "true"))
        .respond_with(listing.clone())
        .mount(server)
        .await;
    listing
}

/// O envio grava a linha como o GameKave: uma viva por plataforma, nome,
/// core e versão, desta máquina. A primeira de um nome é `s-<nome>`; uma
/// nova depois de apagada, `s-<nome>-<n>`.
struct Uploads(Listing, AtomicUsize);

impl Respond for Uploads {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let n = self.1.fetch_add(1, SeqCst) + 1;
        let get = |k: &str| field(&req.body, k).unwrap_or_default();
        let (name, core, version) = (get("filename"), get("core"), get("core_version"));
        let mut fresh = state_row("", &name, get("file").as_bytes(), &format!("v{n}"));
        fresh["platform"] = json!(get("platform"));
        fresh["core"] = json!(core);
        fresh["core_version"] = json!(version);
        let mut rows = self.0 .0.lock().unwrap();
        let live = rows.iter_mut().find(|r| {
            r["deleted_at"].is_null()
                && r["filename"] == fresh["filename"]
                && r["core"] == fresh["core"]
                && r["core_version"] == fresh["core_version"]
        });
        let save_id = match live {
            Some(row) => {
                row["current"] = fresh["current"].clone();
                row["save_id"].as_str().unwrap().to_owned()
            }
            None => {
                let first = format!("s-{name}");
                let id = if rows.iter().any(|r| r["save_id"] == first) {
                    format!("{first}-{n}")
                } else {
                    first
                };
                fresh["save_id"] = json!(id);
                rows.push(fresh);
                id
            }
        };
        uploaded(&save_id, &format!("v{n}"))
    }
}

/// A nuvem de states de mentira: a listagem e o envio sobre as mesmas
/// linhas.
async fn mount_state_cloud(server: &MockServer) -> Listing {
    let listing = mount_states(server).await;
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(Uploads(listing.clone(), AtomicUsize::new(0)))
        .mount(server)
        .await;
    listing
}

/// "Apagar tudo" no site: toda linha vira marca de apagado.
fn wipe_all(cloud: &Listing) {
    for row in cloud.0.lock().unwrap().iter_mut() {
        row["deleted_at"] = json!("2026-11-13T11:00:00Z");
    }
}

/// D116: o state sobe com `kind=state`, a plataforma, o nome portátil, o
/// core e a versão gravada; a miniatura vai em seguida com os mesmos
/// campos e o nome mais `.png`. Com o jogo aberto vale (só lê). Sem mudança
/// nada sobe de novo.
#[tokio::test]
async fn state_saved_is_uploaded_with_core_and_version_and_thumbnail() {
    let _serial = SERIAL.lock().await;
    let r = rig("state-up").await;
    r.rom("6f1c-uuid", CHRONO, "snes").await;
    let meta = r
        .save_state("6f1c-uuid", Some(3), Some(V163), b"state-1", Some(b"png-1"))
        .await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_state_cloud(&r.server).await;
    r.set_playing(Playing::Running(Some("6f1c-uuid".into())));

    let report = r.state_pass("6f1c-uuid").await.unwrap();
    assert_eq!((report.states_uploaded, report.uploaded), (1, 0));
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    let posts = r.state_posts().await;
    assert_eq!(posts.len(), 2);
    let png_name = format!("{SLOT3}.png");
    for (req, name, bytes) in [
        (&posts[0], SLOT3, "state-1"),
        (&posts[1], png_name.as_str(), "png-1"),
    ] {
        let body = &req.body;
        let auth = req.headers.get("authorization").unwrap();
        assert_eq!(auth.to_str().unwrap(), "Bearer asv_secret");
        assert_eq!(field(body, "kind").as_deref(), Some("state"));
        assert_eq!(field(body, "platform").as_deref(), Some("snes"));
        assert_eq!(field(body, "filename").as_deref(), Some(name));
        assert_eq!(field(body, "core").as_deref(), Some(CORE));
        assert_eq!(field(body, "core_version").as_deref(), Some(V163));
        assert!(field(body, "client_mtime")
            .and_then(|t| parse_time(&t))
            .is_some());
        assert_eq!(field(body, "file").as_deref(), Some(bytes));
    }
    // Uma listagem: os states desta máquina na plataforma da ROM, os
    // apagados inclusive (o mock só responde assim).
    let lists = r.kind_listings("state").await;
    assert_eq!(lists.len(), 1);
    let q: HashMap<String, String> = lists[0].url.query_pairs().into_owned().collect();
    assert_eq!(q.get("platform").map(String::as_str), Some("snes"));

    let base = r.base_of(SLOT3_KEY).await.unwrap();
    assert_eq!(base.kind, "state");
    assert_eq!(base.local_hash, sha(b"state-1"));
    assert_eq!(base.remote_hash, sha(b"state-1"));
    assert_eq!(base.remote_save_id, format!("s-{SLOT3}"));
    assert_eq!(base.local_path, meta.file_path);
    let thumb = r.base_of(&format!("{SLOT3_KEY}.png")).await.unwrap();
    assert_eq!(thumb.local_hash, sha(b"png-1"));
    assert_eq!(thumb.remote_save_id, format!("s-{png_name}"));
    // A passada de states não dá o aviso de game saves enviados.
    assert!(!r
        .events()
        .iter()
        .any(|e| matches!(e, SyncEvent::Pass { .. })));
    assert!(r.events().contains(&SyncEvent::Status));

    let again = r.state_pass("6f1c-uuid").await.unwrap();
    assert_eq!(again.states_uploaded, 0);
    assert_eq!(r.state_posts().await.len(), 2, "nada mudou, nada sobe");
    assert_eq!(r.status().await.states_local_only, 0);
}

/// D122: sem a versão do core registrada (ou em branco) o state não sobe e
/// a página conta que ele fica só aqui. Sem state com versão, a nuvem nem
/// é lida.
#[tokio::test]
async fn unversioned_state_stays_local() {
    let _serial = SERIAL.lock().await;
    let r = rig("state-unversioned").await;
    r.rom("r1", CHRONO, "snes").await;
    r.save_state("r1", Some(1), None, b"old", Some(b"png"))
        .await;
    r.save_state("r1", Some(2), Some("  "), b"blank", None)
        .await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    mount_state_cloud(&r.server).await;

    let report = r.pass().await.unwrap();
    assert_eq!(report.states_uploaded, 0);
    assert!(report.errors.is_empty());
    assert!(r.state_posts().await.is_empty());
    assert!(r.kind_listings("state").await.is_empty());
    let slot1 = "state:snes/snes9x_libretro/Chrono Trigger (USA)__slot1.state";
    assert!(r.base_of(slot1).await.is_none());
    assert_eq!(r.local_only(slot1), Some("unversioned"));
    let st = r.status().await;
    assert!(st.states_enabled);
    assert_eq!(st.states_local_only, 2);
    assert_eq!(st.last_error, None);
}

/// 413 de um state (o teto de objeto da nuvem): código próprio, o nome na
/// nuvem na página, e os mesmos bytes não sobem de novo (nem a miniatura,
/// sem o state). Bytes novos sobem.
#[tokio::test]
async fn too_large_state_is_remembered_not_retried() {
    let _serial = SERIAL.lock().await;
    let r = rig("state-too-large").await;
    r.rom("r1", CHRONO, "snes").await;
    r.save_state("r1", Some(3), Some(V163), &[1u8; 4096], Some(b"png"))
        .await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_states(&r.server).await;
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(seq(vec![
            ResponseTemplate::new(413).set_body_json(json!({"error": {
                "code": "save_file_too_large",
                "message": "object exceeds the allowed size", "max_bytes": 1024}})),
            uploaded("s1", "v1"),
        ]))
        .mount(&r.server)
        .await;

    let report = r.state_pass("r1").await.unwrap();
    assert_eq!(
        report.errors,
        vec![(SLOT3_KEY.to_owned(), SyncError::StateTooLarge)]
    );
    assert_eq!(
        r.state_posts().await.len(),
        1,
        "a miniatura não vai sem o state"
    );
    assert!(r.base_of(SLOT3_KEY).await.is_none());
    let st = r.status().await;
    assert_eq!(st.last_error.as_deref(), Some("state_too_large"));
    assert_eq!(st.last_error_file.as_deref(), Some(SLOT3));
    assert_eq!(st.states_local_only, 1);

    let again = r.state_pass("r1").await.unwrap();
    assert_eq!(
        again.errors,
        vec![(SLOT3_KEY.to_owned(), SyncError::StateTooLarge)]
    );
    assert_eq!(r.state_posts().await.len(), 1, "reenviou os mesmos bytes");
    assert_eq!(r.local_only(SLOT3_KEY), Some("too_large"));

    r.save_state("r1", Some(3), Some(V163), &[2u8; 512], Some(b"png"))
        .await;
    let after = r.state_pass("r1").await.unwrap();
    assert_eq!((after.states_uploaded, after.errors.len()), (1, 0));
    assert_eq!(r.state_posts().await.len(), 3, "o state novo e a miniatura");
    let st = r.status().await;
    assert_eq!((st.last_error, st.last_error_file), (None, None));
    assert_eq!(st.states_local_only, 0);
}

/// Um state e a miniatura já na nuvem; depois o site apagou tudo desta
/// máquina (as duas linhas viram marcas de apagado).
async fn wiped_rig(name: &str) -> (Rig, domain::save_state::SaveStateMetadata) {
    let r = rig(name).await;
    r.rom("r1", CHRONO, "snes").await;
    let meta = r
        .save_state("r1", Some(3), Some(V163), b"state", Some(b"png"))
        .await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    let cloud = mount_state_cloud(&r.server).await;
    r.state_pass("r1").await.unwrap();
    assert_eq!(r.state_posts().await.len(), 2);
    wipe_all(&cloud);
    (r, meta)
}

/// D127: "apagar tudo" no site limpa a nuvem, não a máquina. A base fica
/// marcada, o arquivo e a miniatura ficam onde estão (nada no resguardo),
/// e as passadas seguintes não sobem de novo. A página conta o state como
/// só desta máquina. Gravado de novo, ele sobe normalmente.
#[tokio::test]
async fn wiped_states_stay_local_until_asked() {
    let _serial = SERIAL.lock().await;
    let (r, meta) = wiped_rig("state-wiped").await;

    let report = r.pass().await.unwrap();
    assert_eq!(report.states_uploaded, 0);
    assert_eq!(r.state_posts().await.len(), 2, "nada subiu de novo");
    assert!(r.base_of(SLOT3_KEY).await.unwrap().wiped_at.is_some());
    let png_key = format!("{SLOT3_KEY}.png");
    assert!(r.base_of(&png_key).await.unwrap().wiped_at.is_some());
    assert_eq!(std::fs::read(&meta.file_path).unwrap(), b"state");
    let thumb = meta.thumbnail_path.clone().unwrap();
    assert_eq!(std::fs::read(&thumb).unwrap(), b"png");
    assert!(r.backups().is_empty(), "nada vai para o resguardo");
    assert_eq!(r.local_only(SLOT3_KEY), Some("wiped"));
    assert_eq!(r.status().await.states_local_only, 1);

    r.pass().await.unwrap();
    r.state_pass("r1").await.unwrap();
    assert_eq!(r.state_posts().await.len(), 2, "a remoção não se desfaz");
    assert_eq!(std::fs::read(&meta.file_path).unwrap(), b"state");
    assert_eq!(r.local_only(SLOT3_KEY), Some("wiped"));

    // Jogou e gravou de novo: o state novo sobe como linha nova.
    r.save_state("r1", Some(3), Some(V163), b"after the wipe", Some(b"png 2"))
        .await;
    let report = r.state_pass("r1").await.unwrap();
    assert_eq!(report.states_uploaded, 1);
    let posts = r.state_posts().await;
    assert_eq!(posts.len(), 4);
    assert_eq!(
        field(&posts[2].body, "file").as_deref(),
        Some("after the wipe")
    );
    let base = r.base_of(SLOT3_KEY).await.unwrap();
    assert_eq!(base.wiped_at, None);
    assert_eq!(base.local_hash, sha(b"after the wipe"));
    assert_eq!(r.status().await.states_local_only, 0);
}

/// "Enviar os states antigos também": as marcas saem e os states que o
/// "apagar tudo" deixou só aqui sobem de novo, com a miniatura. Só os
/// states: os game saves não são listados.
#[tokio::test]
async fn upload_old_states_sends_them() {
    let _serial = SERIAL.lock().await;
    let (r, _) = wiped_rig("state-old").await;
    r.pass().await.unwrap();
    assert_eq!(r.local_only(SLOT3_KEY), Some("wiped"));
    let file_lists = r.kind_listings("file").await.len();

    let report = r.engine.upload_old_states(&r.alva).await.unwrap();
    assert_eq!(report.states_uploaded, 1);
    let posts = r.state_posts().await;
    assert_eq!(posts.len(), 4);
    assert_eq!(field(&posts[2].body, "filename").as_deref(), Some(SLOT3));
    assert_eq!(field(&posts[2].body, "file").as_deref(), Some("state"));
    let png_name = format!("{SLOT3}.png");
    assert_eq!(
        field(&posts[3].body, "filename").as_deref(),
        Some(png_name.as_str())
    );
    for key in [SLOT3_KEY.to_owned(), format!("{SLOT3_KEY}.png")] {
        assert_eq!(r.base_of(&key).await.unwrap().wiped_at, None, "{key}");
    }
    assert_eq!(r.status().await.states_local_only, 0);
    assert_eq!(r.kind_listings("file").await.len(), file_lists);
}

/// R28: o nome na nuvem é o mesmo em duas máquinas cujas ROMs têm ids
/// diferentes (e pastas diferentes); o arquivo local leva o id e não é
/// portátil, o nome na nuvem é, e o core vai em campo próprio.
#[tokio::test]
async fn the_cloud_name_of_a_state_is_the_same_on_two_machines() {
    let _serial = SERIAL.lock().await;
    let mut names = Vec::new();
    for (machine, rom_id, folder) in [
        ("portable-a", "1111-aaaa", ""),
        ("portable-b", "2222-bbbb", "Jogos/SNES/"),
    ] {
        let r = rig(machine).await;
        r.rom(rom_id, &format!("{folder}{CHRONO}"), "snes").await;
        let slot = r.save_state(rom_id, Some(3), Some(V163), b"s3", None).await;
        let quick = r.save_state(rom_id, None, Some(V163), b"q", None).await;
        assert!(slot.file_path.contains(rom_id), "o arquivo local leva o id");
        assert!(quick.file_path.contains(rom_id));
        mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
        mount_state_cloud(&r.server).await;
        r.state_pass(rom_id).await.unwrap();
        let mut got: Vec<(String, String)> = r
            .state_posts()
            .await
            .iter()
            .map(|q| {
                (
                    field(&q.body, "filename").unwrap(),
                    field(&q.body, "core").unwrap(),
                )
            })
            .collect();
        got.sort();
        assert!(got.iter().all(|(name, _)| !name.contains(rom_id)));
        names.push(got);
    }
    assert_eq!(names[0], names[1]);
    assert_eq!(
        names[0],
        vec![
            (
                "Chrono Trigger (USA)__quick.state".to_owned(),
                CORE.to_owned()
            ),
            (SLOT3.to_owned(), CORE.to_owned()),
        ]
    );
}

/// O interruptor dos states desligado: nenhum pedido de state (nem com a
/// base marcada e "enviar os antigos"), a base e os arquivos como estão.
/// Com os game saves ligados, a passada só fala deles.
#[tokio::test]
async fn states_off_sends_no_state_request() {
    let _serial = SERIAL.lock().await;
    let r = rig("states-off").await;
    r.rom("r1", CHRONO, "snes").await;
    let meta = r
        .save_state("r1", Some(3), Some(V163), b"state", Some(b"png"))
        .await;
    let wiped = BaseRow {
        key: SLOT3_KEY.into(),
        kind: "state".into(),
        remote_save_id: "s1".into(),
        remote_version_id: "v1".into(),
        remote_hash: sha(b"old"),
        local_hash: sha(b"old"),
        local_path: meta.file_path.clone(),
        rom_crc32: None,
        synced_at: 1,
        wiped_at: Some(5),
        backup_path: None,
        local_size: None,
        local_mtime_ns: None,
        local_row: None,
    };
    r.repo.base_put(&wiped).await.unwrap();
    r.sync.devices.set_states_enabled(false).await.unwrap();
    r.sync.devices.set_saves_enabled(false).await.unwrap();

    r.pass().await.unwrap();
    r.state_pass("r1").await.unwrap();
    r.engine.upload_old_states(&r.alva).await.unwrap();
    assert!(
        r.server.received_requests().await.unwrap().is_empty(),
        "nenhum pedido, nem a lista de aparelhos"
    );
    assert_eq!(r.base_of(SLOT3_KEY).await.unwrap(), wiped);
    assert_eq!(std::fs::read(&meta.file_path).unwrap(), b"state");

    r.sync.devices.set_saves_enabled(true).await.unwrap();
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    mount_state_cloud(&r.server).await;
    r.pass().await.unwrap();
    assert_eq!(r.kind_listings("file").await.len(), 1);
    assert!(r.kind_listings("state").await.is_empty());
    assert!(r.reqs("POST", SAVES).await.is_empty());
    assert_eq!(r.base_of(SLOT3_KEY).await.unwrap(), wiped);
    let st = r.status().await;
    assert!(!st.states_enabled);
    assert_eq!(st.states_local_only, 0);
}

/// Uma rajada de QuickSaves: só a última gravação roda a passada (as de
/// antes desistem enquanto esperam), e sobe uma vez, com os últimos bytes.
/// Um save depois da rajada sobe de novo.
#[tokio::test]
async fn a_burst_of_quick_saves_uploads_once_with_the_last_bytes() {
    let _serial = SERIAL.lock().await;
    let mut r = rig("state-burst").await;
    // Folga larga: as gravações seguidas levam milissegundos, e a espera
    // de cada uma ainda corre quando a seguinte chega, mesmo com a máquina
    // ocupada.
    r.engine.state_debounce = Duration::from_secs(1);
    r.rom("r1", CHRONO, "snes").await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_state_cloud(&r.server).await;
    let r = &r;
    // Grava e pega a senha, como o comando faz; a espera vem depois.
    let quick_save = |bytes: &'static [u8]| async move {
        r.save_state("r1", Some(0), Some(V163), bytes, Some(b"png"))
            .await;
        r.engine.state_ticket("r1")
    };
    let settle = |ticket: u64| async move {
        if !r.engine.state_settled("r1", ticket).await {
            return false;
        }
        r.state_pass("r1").await.unwrap();
        true
    };
    // Cada save grava enquanto as esperas dos anteriores ainda correm.
    let first = quick_save(b"one").await;
    let ran = tokio::join!(settle(first), async {
        let second = quick_save(b"two").await;
        tokio::join!(settle(second), async {
            let third = quick_save(b"three").await;
            settle(third).await
        })
    });
    assert_eq!(ran, (false, (false, true)));
    let posts = r.state_posts().await;
    assert_eq!(posts.len(), 2, "o state e a miniatura, uma vez");
    assert_eq!(field(&posts[0].body, "file").as_deref(), Some("three"));
    assert_eq!(
        field(&posts[0].body, "filename").as_deref(),
        Some("Chrono Trigger (USA)__slot0.state")
    );

    let fourth = quick_save(b"four").await;
    assert!(settle(fourth).await);
    let posts = r.state_posts().await;
    assert_eq!(posts.len(), 3, "a miniatura não mudou");
    assert_eq!(field(&posts[2].body, "file").as_deref(), Some("four"));
}

// --- save states, fix round 1 (R29) --------------------------------------

/// O envio de um `kind` só.
struct KindIs(&'static str);

impl wiremock::Match for KindIs {
    fn matches(&self, req: &Request) -> bool {
        field(&req.body, "kind").as_deref() == Some(self.0)
    }
}

/// Os game saves sobem para `s-<nome>`, à frente da nuvem de states.
async fn mount_file_uploads(server: &MockServer, template: ResponseTemplate) {
    Mock::given(method("POST"))
        .and(path(SAVES))
        .and(KindIs("file"))
        .respond_with(template)
        .with_priority(1)
        .mount(server)
        .await;
}

impl Rig {
    /// O app abriu de novo: um motor novo sobre o mesmo banco e as mesmas
    /// pastas, sem nada guardado em memória.
    fn restart(&mut self) {
        let (p, ev) = (self.playing.clone(), self.events.clone());
        self.engine = Engine::new(
            self.sync.clone(),
            self.db.clone(),
            dirs_in(&self.root),
            Box::new(move || p.lock().unwrap().clone()),
            Box::new(move |e| ev.lock().unwrap().push(e)),
            counting_reload(&self.reloads),
        );
    }
}

/// I2: os bytes de um state só sobem com a linha que os gravou. Um arquivo
/// com mtime depois da linha (a vaga sendo gravada de novo) fica para a
/// passada do save que o gravou: nada sobe, nada vai para a base.
#[tokio::test]
async fn a_state_written_after_its_row_is_not_sent_under_that_row() {
    use domain::save_state::SaveStateRepository;
    let _serial = SERIAL.lock().await;
    let r = rig("state-after-row").await;
    r.rom("r1", CHRONO, "snes").await;
    let mut meta = r
        .save_state("r1", Some(3), Some(V163), b"bytes", None)
        .await;
    // A linha diz que foi gravada um minuto antes destes bytes.
    r.states.delete_state(&meta.id).await.unwrap();
    meta.created_at -= 60;
    r.states.record_state(&meta).await.unwrap();
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_state_cloud(&r.server).await;

    let report = r.state_pass("r1").await.unwrap();
    assert_eq!((report.states_uploaded, report.deferred), (0, 1));
    assert!(r.state_posts().await.is_empty());
    assert!(r.base_of(SLOT3_KEY).await.is_none());
    // N4: fica só aqui, e a página conta.
    assert_eq!(r.local_only(SLOT3_KEY), Some("deferred"));
    assert_eq!(r.status().await.states_local_only, 1);
}

/// I2 + I3: um save de state que chega enquanto a passada dos game saves
/// roda sobe com a versão da linha dele, lida junto com os bytes (o core
/// foi atualizado: 1.64), nunca com a versão de uma linha lida antes.
#[tokio::test]
async fn a_state_saved_during_the_game_save_pass_goes_up_with_its_own_version() {
    let _serial = SERIAL.lock().await;
    let r = rig("state-during-files").await;
    r.rom("r1", CHRONO, "snes").await;
    r.rom("r2", "Zelda.gba", "gba").await;
    r.write("saves/Zelda.srm", b"zelda");
    r.save_state("r1", Some(3), Some(V163), b"old", None).await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    mount_state_cloud(&r.server).await;
    r.state_pass("r1").await.unwrap();
    assert_eq!(r.state_posts().await.len(), 1);
    mount_file_uploads(
        &r.server,
        uploaded("f1", "v1").set_delay(Duration::from_millis(800)),
    )
    .await;

    let (report, _) = tokio::join!(r.pass(), async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        r.save_state("r1", Some(3), Some("1.64 2b1c0d7"), b"new", None)
            .await
    });
    let report = report.unwrap();
    assert_eq!((report.uploaded, report.states_uploaded), (1, 1));
    let posts = r.state_posts().await;
    assert_eq!(posts.len(), 2);
    assert_eq!(field(&posts[1].body, "file").as_deref(), Some("new"));
    assert_eq!(
        field(&posts[1].body, "core_version").as_deref(),
        Some("1.64 2b1c0d7")
    );
}

/// I3: um state grande subindo devagar não segura a checagem de antes de
/// abrir um jogo: ela termina dentro do prazo dela, com a nuvem conferida.
#[tokio::test]
async fn a_long_state_upload_does_not_hold_up_the_prelaunch() {
    let _serial = SERIAL.lock().await;
    let mut r = rig("state-vs-prelaunch").await;
    r.engine.prelaunch_budget = Duration::from_secs(1);
    r.rom("r1", CHRONO, "snes").await;
    r.rom("r2", "Zelda.gba", "gba").await;
    r.save_state("r1", Some(3), Some(V163), b"big", None).await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    mount_states(&r.server).await;
    Mock::given(method("POST"))
        .and(path(SAVES))
        .and(KindIs("state"))
        .respond_with(uploaded("s1", "v1").set_delay(Duration::from_millis(2500)))
        .mount(&r.server)
        .await;
    let r = &r;

    let (state, (outcome, waited)) = tokio::join!(r.state_pass("r1"), async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let started = std::time::Instant::now();
        let outcome = r.engine.prelaunch(&r.alva, "r2").await;
        (outcome, started.elapsed())
    });
    assert_eq!(outcome, PrelaunchOutcome::UpToDate);
    assert!(waited < Duration::from_secs(1), "{waited:?}");
    assert_eq!(state.unwrap().states_uploaded, 1);
}

/// I4: o state falha na rede depois de os game saves subirem: o relatório
/// dos game saves fica inteiro (o aviso de enviados, a hora da passada) e
/// a página não diz `offline` por isso.
#[tokio::test]
async fn a_state_network_failure_keeps_the_game_save_report() {
    let _serial = SERIAL.lock().await;
    let r = rig("state-fail-keeps").await;
    r.rom("r1", CHRONO, "snes").await;
    r.rom("r2", "Zelda.gba", "gba").await;
    r.write("saves/Zelda.srm", b"zelda");
    r.save_state("r1", Some(3), Some(V163), b"state", None)
        .await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    mount_states(&r.server).await;
    mount_file_uploads(&r.server, uploaded("f1", "v1")).await;
    Mock::given(method("POST"))
        .and(path(SAVES))
        .and(KindIs("state"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&r.server)
        .await;

    let report = r.pass().await.unwrap();
    assert_eq!((report.uploaded, report.states_uploaded), (1, 0));
    assert!(r.events().contains(&SyncEvent::Pass {
        uploaded: 1,
        downloaded: 0,
        backed_up: 0
    }));
    assert!(r.base_of(ZELDA).await.is_some());
    assert!(r.base_of(SLOT3_KEY).await.is_none());
    let st = r.status().await;
    assert!(st.last_pass_at.is_some());
    assert_eq!(st.last_error, None);
}

/// M2: uma passada de states não apaga o erro de um game save nem mexe na
/// hora da última passada (que é a dos game saves).
#[tokio::test]
async fn a_state_pass_leaves_the_game_save_status_alone() {
    let _serial = SERIAL.lock().await;
    let r = rig("state-status").await;
    r.rom("r1", CHRONO, "snes").await;
    r.save_state("r1", Some(3), Some(V163), b"state", None)
        .await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_state_cloud(&r.server).await;
    {
        let mut rt = r.sync.runtime();
        rt.last_error = Some("too_large".into());
        rt.last_error_file = Some("Mario.srm".into());
        rt.last_pass_at = Some(123);
    }

    assert_eq!(r.state_pass("r1").await.unwrap().states_uploaded, 1);
    let st = r.status().await;
    assert_eq!(st.last_error.as_deref(), Some("too_large"));
    assert_eq!(st.last_error_file.as_deref(), Some("Mario.srm"));
    assert_eq!(st.last_pass_at, Some(123));
}

/// M3 (D117 "e de novo ao fechar"): fechar o jogo roda a passada dos game
/// saves da ROM e, depois, a dos states dela.
#[tokio::test]
async fn closing_a_game_runs_its_state_pass_after_the_save_pass() {
    let _serial = SERIAL.lock().await;
    let r = rig("state-close").await;
    r.rom("r1", CHRONO, "snes").await;
    r.write("saves/Chrono Trigger (USA).srm", b"sram");
    r.save_state("r1", Some(3), Some(V163), b"state", None)
        .await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    mount_file_uploads(&r.server, uploaded("f1", "v1")).await;
    mount_state_cloud(&r.server).await;

    let (saves, states) = r.engine.after_close(&r.alva, "r1").await;
    assert_eq!(saves.unwrap().uploaded, 1);
    assert_eq!(states.unwrap().states_uploaded, 1);
    let kinds: Vec<String> = r
        .reqs("POST", SAVES)
        .await
        .iter()
        .filter_map(|q| field(&q.body, "kind"))
        .collect();
    assert_eq!(kinds, vec!["file", "state"]);
}

/// M4: o 413 de um state diz o teto (`max_bytes`). Daí em diante um state
/// maior que ele nem é enviado (fica só aqui, dito pelo nome); um menor
/// sobe.
#[tokio::test]
async fn the_ceiling_from_a_413_holds_back_bigger_states_without_sending_them() {
    let _serial = SERIAL.lock().await;
    let r = rig("state-ceiling").await;
    r.rom("r1", CHRONO, "snes").await;
    r.save_state("r1", Some(3), Some(V163), &[3u8; 512], None)
        .await;
    r.save_state("r1", Some(2), Some(V163), &[2u8; 2048], None)
        .await;
    r.save_state("r1", Some(1), Some(V163), &[1u8; 4096], None)
        .await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_states(&r.server).await;
    struct Ceiling;
    impl Respond for Ceiling {
        fn respond(&self, req: &Request) -> ResponseTemplate {
            if field(&req.body, "file").unwrap_or_default().len() > 1024 {
                ResponseTemplate::new(413).set_body_json(json!({"error": {
                    "code": "save_file_too_large", "max_bytes": 1024}}))
            } else {
                uploaded("s3", "v1")
            }
        }
    }
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(Ceiling)
        .mount(&r.server)
        .await;

    let report = r.state_pass("r1").await.unwrap();
    let slot = |n: u32| format!("state:snes/snes9x_libretro/Chrono Trigger (USA)__slot{n}.state");
    // A ordem entre as três depende do segundo em que foram gravadas: a
    // primeira grande que vai ouve o 413, e a outra grande nem é enviada.
    let mut names: Vec<String> = r
        .state_posts()
        .await
        .iter()
        .filter_map(|q| field(&q.body, "filename"))
        .collect();
    names.sort();
    assert_eq!(names.len(), 2, "uma das grandes não foi enviada: {names:?}");
    assert_eq!(names[1], SLOT3);
    assert!(names[0].ends_with("__slot1.state") || names[0].ends_with("__slot2.state"));
    assert_eq!(report.states_uploaded, 1);
    let mut errors = report.errors.clone();
    errors.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        errors,
        vec![
            (slot(1), SyncError::StateTooLarge),
            (slot(2), SyncError::StateTooLarge)
        ]
    );
    assert_eq!(r.local_only(&slot(1)), Some("too_large"));
    assert_eq!(r.local_only(&slot(2)), Some("too_large"));
    assert_eq!(r.status().await.states_local_only, 2);
}

/// M6: a listagem dos states falha: a passada acaba sem enviar nada e sem
/// mexer na base (uma linha apagada no site nunca vira "sumiu" e sobe).
#[tokio::test]
async fn a_failed_state_listing_sends_nothing_and_keeps_the_base() {
    let _serial = SERIAL.lock().await;
    let r = rig("state-list-fails").await;
    r.rom("r1", CHRONO, "snes").await;
    let meta = r
        .save_state("r1", Some(3), Some(V163), b"state", None)
        .await;
    let base = BaseRow {
        key: SLOT3_KEY.into(),
        kind: "state".into(),
        remote_save_id: "s1".into(),
        remote_version_id: "v1".into(),
        remote_hash: sha(b"state"),
        local_hash: sha(b"state"),
        local_path: meta.file_path.clone(),
        rom_crc32: None,
        synced_at: 1,
        wiped_at: None,
        backup_path: None,
        local_size: None,
        local_mtime_ns: None,
        local_row: None,
    };
    r.repo.base_put(&base).await.unwrap();
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    Mock::given(method("GET"))
        .and(path(SAVES))
        .and(query_param("kind", "state"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&r.server)
        .await;
    mount_state_uploads_counted(&r.server).await;

    assert_eq!(r.state_pass("r1").await, Err(SyncError::Offline));
    assert!(r.reqs("POST", SAVES).await.is_empty());
    assert_eq!(r.base_of(SLOT3_KEY).await.unwrap(), base);
}

/// Um envio que nunca devia acontecer (o teste confere que nada chegou).
async fn mount_state_uploads_counted(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(uploaded("x", "x"))
        .mount(server)
        .await;
}

/// M6: sem base, a nuvem já tem estes bytes na linha desta máquina (mesmo
/// core e versão): a base é adotada, com o tamanho e o mtime, sem envio.
#[tokio::test]
async fn a_state_already_in_the_cloud_is_adopted() {
    let _serial = SERIAL.lock().await;
    let r = rig("state-adopt").await;
    r.rom("r1", CHRONO, "snes").await;
    r.save_state("r1", Some(3), Some(V163), b"same", None).await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    let cloud = mount_state_cloud(&r.server).await;
    cloud.set(vec![state_row("s9", SLOT3, b"same", "v4")]);

    let report = r.state_pass("r1").await.unwrap();
    assert_eq!(report.states_uploaded, 0);
    assert!(r.state_posts().await.is_empty());
    let base = r.base_of(SLOT3_KEY).await.unwrap();
    assert_eq!(
        (
            base.remote_save_id.as_str(),
            base.remote_version_id.as_str()
        ),
        ("s9", "v4")
    );
    assert_eq!(base.local_hash, sha(b"same"));
    assert_eq!(base.local_size, Some(4));
    assert!(base.local_mtime_ns.is_some());
}

/// M7: o tamanho e o mtime vão com a base. Com o app aberto de novo, um
/// state com os dois iguais não é relido (o hash da base vale, mesmo com
/// bytes trocados por fora sem mexer em nada disso); com o mtime mudado,
/// é lido e sobe.
#[tokio::test]
async fn after_a_restart_an_unchanged_state_is_not_read_again() {
    let _serial = SERIAL.lock().await;
    let mut r = rig("state-restart").await;
    r.rom("r1", CHRONO, "snes").await;
    let meta = r
        .save_state("r1", Some(3), Some(V163), b"original", None)
        .await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_state_cloud(&r.server).await;
    r.state_pass("r1").await.unwrap();
    let base = r.base_of(SLOT3_KEY).await.unwrap();
    assert_eq!(base.local_size, Some(8));
    let path = PathBuf::from(&meta.file_path);
    let when = std::fs::metadata(&path).unwrap().modified().unwrap();

    r.restart();
    // Mesmo tamanho, mesmo mtime, bytes outros: só uma leitura veria.
    std::fs::write(&path, b"replaced").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(when)
        .unwrap();
    r.state_pass("r1").await.unwrap();
    assert_eq!(r.state_posts().await.len(), 1, "o arquivo foi relido");

    // O mtime mudou: lido de novo, e os bytes novos sobem.
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(when + Duration::from_secs(1))
        .unwrap();
    // A linha é de antes deste mtime por menos de 2 s: ainda é dela.
    r.state_pass("r1").await.unwrap();
    let posts = r.state_posts().await;
    assert_eq!(posts.len(), 2);
    assert_eq!(field(&posts[1].body, "file").as_deref(), Some("replaced"));
}

/// M1 e M8: a conta da página acompanha o disco. O state que sai daqui
/// sai da conta (na passada de todos e na de uma ROM), e o state de uma
/// ROM que perdeu o nome na nuvem para outra entra nela como duplicado.
#[tokio::test]
async fn the_local_only_count_follows_deleted_and_duplicate_states() {
    use domain::save_state::SaveStateRepository;
    let _serial = SERIAL.lock().await;
    let r = rig("state-count").await;
    r.rom("r1", CHRONO, "snes").await;
    let old = r.save_state("r1", Some(1), None, b"old", None).await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    mount_state_cloud(&r.server).await;

    r.pass().await.unwrap();
    assert_eq!(r.status().await.states_local_only, 1);
    crate::save_state::delete(&r.states, &old.id).await.unwrap();
    r.pass().await.unwrap();
    assert_eq!(r.status().await.states_local_only, 0);

    let old = r.save_state("r1", Some(1), None, b"old", None).await;
    r.state_pass("r1").await.unwrap();
    assert_eq!(r.status().await.states_local_only, 1);
    crate::save_state::delete(&r.states, &old.id).await.unwrap();
    r.state_pass("r1").await.unwrap();
    assert_eq!(r.status().await.states_local_only, 0);

    // Duas pastas, o mesmo jogo: um nome na nuvem, o mais novo sobe.
    r.rom("eu", "europa/Game.sfc", "snes").await;
    r.rom("us", "usa/Game.sfc", "snes").await;
    // O de "eu" é de um minuto antes (o `created_at` é em segundos).
    let mut eu = r.save_state("eu", Some(1), Some(V163), b"eu", None).await;
    r.states.delete_state(&eu.id).await.unwrap();
    eu.created_at -= 60;
    r.states.record_state(&eu).await.unwrap();
    r.save_state("us", Some(1), Some(V163), b"us", None).await;
    r.pass().await.unwrap();
    let posts = r.state_posts().await;
    assert_eq!(posts.len(), 1);
    assert_eq!(field(&posts[0].body, "file").as_deref(), Some("us"));
    let key = "state:snes/snes9x_libretro/Game__slot1.state";
    assert_eq!(r.local_only(key), Some("duplicate"));
    assert_eq!(r.status().await.states_local_only, 1);
    // A passada de uma ROM não sobe o duplicado por cima.
    r.state_pass("eu").await.unwrap();
    assert_eq!(r.state_posts().await.len(), 1);
    assert_eq!(r.local_only(key), Some("duplicate"));
}

// --- save states, fix round 2 (R30) --------------------------------------

/// O envio de um state responde 413 com o teto quando passa dele.
struct OverCeiling(usize);

impl Respond for OverCeiling {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        if field(&req.body, "file").unwrap_or_default().len() > self.0 {
            ResponseTemplate::new(413).set_body_json(json!({"error": {
                "code": "save_file_too_large", "max_bytes": self.0}}))
        } else {
            uploaded("s-ok", "v1")
        }
    }
}

/// N1: a passada de states nunca apaga a base. Com a base ainda de outra
/// conta, ela termina `offline` sem pedido nenhum e sem tocar em nada; a
/// passada dos game saves faz a troca, e os states andam depois dela.
#[tokio::test]
async fn a_state_pass_never_wipes_the_base_of_another_account() {
    let _serial = SERIAL.lock().await;
    let r = rig("state-account").await;
    r.rom("r1", CHRONO, "snes").await;
    r.save_state("r1", Some(3), Some(V163), b"state", None)
        .await;
    r.sync.devices.set_base_account("alva_old").await.unwrap();
    r.base(ZELDA, "saves/Zelda.srm", b"old", b"old", ("s1", "v1"))
        .await;
    let other = BaseRow {
        key: SLOT3_KEY.into(),
        kind: "state".into(),
        ..r.base_of(ZELDA).await.unwrap()
    };
    r.repo.base_put(&other).await.unwrap();
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    mount_state_cloud(&r.server).await;

    assert_eq!(r.state_pass("r1").await, Err(SyncError::Offline));
    assert_eq!(
        r.engine.upload_old_states(&r.alva).await,
        Err(SyncError::Offline)
    );
    assert!(r.server.received_requests().await.unwrap().is_empty());
    assert!(r.base_of(ZELDA).await.is_some());
    assert_eq!(r.base_of(SLOT3_KEY).await.unwrap(), other);
    assert_eq!(
        r.sync.devices.base_account().await.unwrap().as_deref(),
        Some("alva_old")
    );

    // A passada dos game saves troca a conta e apaga a base; os states,
    // depois dela, sobem para a conta nova.
    let report = r.pass().await.unwrap();
    assert_eq!(
        r.sync.devices.base_account().await.unwrap().as_deref(),
        Some("alva_default")
    );
    assert!(r.base_of(ZELDA).await.is_none());
    assert_eq!(report.states_uploaded, 1);
    assert_ne!(r.base_of(SLOT3_KEY).await.unwrap(), other);
}

/// N2: o aviso de um state recusado é da ROM dele. Um QuickSave em outro
/// jogo (a passada de states daquela ROM) não o apaga.
#[tokio::test]
async fn a_quick_save_in_one_game_keeps_another_games_state_banner() {
    let _serial = SERIAL.lock().await;
    let r = rig("state-banner").await;
    r.rom("r1", CHRONO, "snes").await;
    r.rom("r2", "Zelda.gba", "gba").await;
    r.save_state("r1", Some(3), Some(V163), &[1u8; 4096], None)
        .await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_states(&r.server).await;
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(OverCeiling(1024))
        .mount(&r.server)
        .await;

    r.state_pass("r1").await.unwrap();
    let st = r.status().await;
    assert_eq!(st.last_error.as_deref(), Some("state_too_large"));
    assert_eq!(st.last_error_file.as_deref(), Some(SLOT3));

    r.save_state("r2", Some(0), Some("0.10"), b"zelda", None)
        .await;
    assert_eq!(r.state_pass("r2").await.unwrap().states_uploaded, 1);
    let st = r.status().await;
    assert_eq!(st.last_error.as_deref(), Some("state_too_large"));
    assert_eq!(st.last_error_file.as_deref(), Some(SLOT3));
}

/// N3: desligar os states no meio de um envio longo. A passada em curso
/// termina, mas o que ela diria (o 413, a conta) não é gravado: nenhum
/// aviso de state com os states desligados, nem depois de religar.
#[tokio::test]
async fn turning_states_off_during_a_long_state_upload_leaves_no_banner() {
    let _serial = SERIAL.lock().await;
    let r = rig("state-off-midway").await;
    r.rom("r1", CHRONO, "snes").await;
    r.save_state("r1", Some(3), Some(V163), &[1u8; 4096], None)
        .await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_states(&r.server).await;
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(
            ResponseTemplate::new(413)
                .set_body_json(json!({"error": {
                    "code": "save_file_too_large", "max_bytes": 1024}}))
                .set_delay(Duration::from_millis(800)),
        )
        .mount(&r.server)
        .await;

    let (pass, off) = tokio::join!(r.state_pass("r1"), async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        r.sync
            .set_states_enabled_with(&r.alva, false, HardwarePayload::default())
            .await
    });
    assert_eq!(pass.unwrap().errors.len(), 1, "o 413 chegou à passada");
    assert!(!off.unwrap().states_enabled);
    let st = r.status().await;
    assert_eq!((st.last_error, st.last_error_file), (None, None));
    assert_eq!(st.states_local_only, 0);
    {
        let rt = r.sync.runtime();
        assert!(rt.state_errors.is_empty(), "a passada gravou depois");
        assert!(rt.states_local.is_empty());
    }

    // Ligar de novo (sem passada ainda): nada velho volta.
    r.sync.devices.set_states_enabled(true).await.unwrap();
    let st = r.status().await;
    assert_eq!((st.last_error, st.states_local_only), (None, 0));
}

/// N5: a vaga gravada de novo dentro do mesmo tique de 2 s do FAT32 tem o
/// mesmo tamanho e o mesmo mtime, mas é outra linha: o hash guardado não
/// vale para ela, o arquivo é lido e os bytes novos sobem.
#[tokio::test]
async fn a_slot_saved_again_within_one_fat32_tick_is_read_again() {
    let _serial = SERIAL.lock().await;
    let r = rig("state-fat-tick").await;
    r.rom("r1", CHRONO, "snes").await;
    let first = r
        .save_state("r1", Some(3), Some(V163), b"first!!!", None)
        .await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_state_cloud(&r.server).await;
    r.state_pass("r1").await.unwrap();
    let base = r.base_of(SLOT3_KEY).await.unwrap();
    assert_eq!(base.local_row.as_deref(), Some(first.id.as_str()));
    let path = PathBuf::from(&first.file_path);
    let when = std::fs::metadata(&path).unwrap().modified().unwrap();

    let second = r
        .save_state("r1", Some(3), Some(V163), b"second!!", None)
        .await;
    assert_eq!(second.file_path, first.file_path);
    assert_ne!(second.id, first.id);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(when)
        .unwrap();

    r.state_pass("r1").await.unwrap();
    let posts = r.state_posts().await;
    assert_eq!(posts.len(), 2, "o hash da linha antiga valeu");
    assert_eq!(field(&posts[1].body, "file").as_deref(), Some("second!!"));
    let base = r.base_of(SLOT3_KEY).await.unwrap();
    assert_eq!(base.local_row.as_deref(), Some(second.id.as_str()));
}

// --- states de outras máquinas (D116, D122) ----------------------------

const V_OTHER: &str = "1.63 2b1c0d7";

/// Uma linha `kind=state` de outra máquina: `device`, a vaga no nome,
/// o core e a versão (`None`: sem versão), escrita em `at`.
fn other_state(
    save_id: &str,
    filename: &str,
    device: &str,
    core: &str,
    core_version: Option<&str>,
    at: &str,
    bytes: &[u8],
) -> Value {
    let mut r = state_row(save_id, filename, bytes, &format!("v-{save_id}"));
    r["device_token_id"] = json!(device);
    r["core"] = json!(core);
    r["core_version"] = json!(core_version);
    r["current"]["device_token_id"] = json!(device);
    r["current"]["server_created_at"] = json!(at);
    // O Alvanista rotula toda linha de aparelho com o nome do dono.
    r["device_label"] = json!(match device {
        "dev1" => "Sala",
        "dev2" => "Quarto",
        "dev3" => "Trabalho",
        _ => "",
    });
    r
}

/// A miniatura de um state: o mesmo nome mais `.png`, `kind=state`.
fn other_thumb(save_id: &str, of: &Value, bytes: &[u8]) -> Value {
    other_state(
        save_id,
        &format!("{}.png", of["filename"].as_str().unwrap()),
        of["device_token_id"].as_str().unwrap(),
        of["core"].as_str().unwrap(),
        of["core_version"].as_str(),
        "2026-11-13T10:00:01Z",
        bytes,
    )
}

/// A listagem de states de todas as máquinas: `kind=state` e a plataforma,
/// sem `device_token_id`.
async fn mount_all_states(server: &MockServer, rows: Vec<Value>) -> Listing {
    let listing = Listing(Arc::new(Mutex::new(rows)));
    Mock::given(method("GET"))
        .and(path(SAVES))
        .and(query_param("kind", "state"))
        .and(query_param("platform", "snes"))
        .respond_with(listing.clone())
        .mount(server)
        .await;
    listing
}

/// Duas outras máquinas na conta, além desta (`dev1`).
async fn remote_rig(name: &str, rows: Vec<Value>) -> Rig {
    let r = rig(name).await;
    r.rom("r1", CHRONO, "snes").await;
    mount_devices(
        &r.server,
        vec![
            device("dev1", "Sala"),
            device("dev2", "Quarto"),
            device("dev3", "Trabalho"),
        ],
    )
    .await;
    mount_all_states(&r.server, rows).await;
    r
}

async fn remote(r: &Rig, installed: Option<&str>) -> RemoteStates {
    r.engine
        .states_for(&r.alva, "r1", Some(CORE), installed)
        .await
}

const SLOT1: &str = "Chrono Trigger (USA)__slot1.state";
const LOCAL1: &str = "saves/r1__snes9x_libretro__slot1.state";
const T0: &str = "2026-11-13T10:00:00Z";

#[tokio::test]
async fn states_for_marks_available_only_on_exact_match() {
    let _serial = SERIAL.lock().await;
    let mut rows = vec![
        other_state("same", SLOT1, "dev2", CORE, Some(V163), T0, b"a"),
        other_state(
            "build",
            "Chrono Trigger (USA)__slot2.state",
            "dev2",
            CORE,
            Some(V_OTHER),
            "2026-11-13T09:00:00Z",
            b"b",
        ),
        other_state(
            "core",
            "Chrono Trigger (USA)__slot3.state",
            "dev3",
            "bsnes_libretro",
            Some(V163),
            "2026-11-13T08:00:00Z",
            b"c",
        ),
        other_state(
            "none",
            "Chrono Trigger (USA)__quick.state",
            "dev3",
            CORE,
            None,
            "2026-11-13T07:00:00Z",
            b"d",
        ),
    ];
    rows.push(other_thumb("same-png", &rows[0], b"png"));
    let r = remote_rig("remote-exact", rows).await;

    let got = remote(&r, Some(V163)).await;
    assert!(!got.offline);
    assert_eq!(got.installed_version.as_deref(), Some(V163));
    let by_id = |id: &str| got.states.iter().find(|s| s.id == id).unwrap().clone();
    assert_eq!(got.states.len(), 4, "a miniatura não é um state");

    let same = by_id("same");
    assert!(same.available);
    assert_eq!(same.reason, None);
    assert_eq!(same.slot, Some(1));
    assert_eq!(same.machine, "Quarto");
    assert!(same.has_thumbnail);
    assert_eq!(same.size, 1);
    // Só o hash do build muda: `1.63 fae2fea` contra `1.63 2b1c0d7`.
    let build = by_id("build");
    assert!(!build.available);
    assert_eq!(build.reason.as_deref(), Some("other_version"));
    assert_eq!(build.core_version.as_deref(), Some(V_OTHER));
    assert!(!build.has_thumbnail);
    let core = by_id("core");
    assert_eq!(core.reason.as_deref(), Some("other_core"));
    assert_eq!(core.machine, "Trabalho");
    assert!(
        r.reqs("GET", DEVICES).await.is_empty(),
        "ler não toca na lista de aparelhos"
    );
    let none = by_id("none");
    assert_eq!(none.reason.as_deref(), Some("unversioned"));
    assert_eq!(none.slot, None, "quick é a vaga sem número");
    assert!(!none.available);
    // O mais novo primeiro.
    let order: Vec<&str> = got.states.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(order, ["same", "build", "core", "none"]);

    // Sem versão instalada nada é comprovado: nada fica disponível.
    let unknown = remote(&r, None).await;
    assert!(unknown.states.iter().all(|s| !s.available));
    let same = unknown.states.iter().find(|s| s.id == "same").unwrap();
    assert_eq!(same.reason.as_deref(), Some("unversioned"));

    // Um pedido só: `kind=state` e a plataforma, sem `filename` nem dono.
    let q = r.kind_listings("state").await;
    let has = |k: &str| q[0].url.query_pairs().any(|(n, _)| n == k);
    assert!(has("platform"));
    assert!(!has("filename") && !has("device_token_id") && !has("core"));
}

#[tokio::test]
async fn states_for_keeps_the_newest_row_per_device_filename_core() {
    let _serial = SERIAL.lock().await;
    let rows = vec![
        // A mesma vaga da mesma máquina e do mesmo core, antes e depois
        // de o core atualizar: só a nova.
        other_state("old", SLOT1, "dev2", CORE, Some(V_OTHER), T0, b"o"),
        other_state(
            "new",
            SLOT1,
            "dev2",
            CORE,
            Some(V163),
            "2026-11-14T10:00:00Z",
            b"n",
        ),
        // Outra máquina, o mesmo nome: é outra linha.
        other_state(
            "pc",
            SLOT1,
            "dev3",
            CORE,
            Some(V163),
            "2026-11-12T10:00:00Z",
            b"p",
        ),
        // Outro core da mesma máquina: é outra linha.
        other_state(
            "bs",
            SLOT1,
            "dev2",
            "bsnes_libretro",
            Some("v115"),
            "2026-11-11T10:00:00Z",
            b"q",
        ),
    ];
    let r = remote_rig("remote-newest", rows).await;
    let got = remote(&r, Some(V163)).await;
    let ids: Vec<&str> = got.states.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["new", "pc", "bs"], "a velha de dev2 não aparece");
    assert!(got.states[0].available);
    assert_eq!(got.states[0].core_version.as_deref(), Some(V163));
}

#[tokio::test]
async fn states_for_skips_this_devices_rows_and_other_games() {
    let _serial = SERIAL.lock().await;
    let rows = vec![
        other_state("mine", SLOT1, "dev1", CORE, Some(V163), T0, b"m"),
        other_state(
            "other-game",
            "Super Mario World (USA)__slot1.state",
            "dev2",
            CORE,
            Some(V163),
            T0,
            b"x",
        ),
        // O stem de outra ROM que só começa igual.
        other_state(
            "longer",
            "Chrono Trigger (USA) Hack__slot1.state",
            "dev2",
            CORE,
            Some(V163),
            T0,
            b"y",
        ),
        other_state(
            "bad-slot",
            "Chrono Trigger (USA)__slotX.state",
            "dev2",
            CORE,
            Some(V163),
            T0,
            b"z",
        ),
        other_state("theirs", SLOT1, "dev2", CORE, Some(V163), T0, b"t"),
    ];
    let r = remote_rig("remote-skips", rows).await;
    let got = remote(&r, Some(V163)).await;
    let ids: Vec<&str> = got.states.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["theirs"]);
}

#[tokio::test]
async fn a_listing_error_gives_an_empty_list_and_writes_nothing() {
    let _serial = SERIAL.lock().await;
    let r = rig("remote-error").await;
    r.rom("r1", CHRONO, "snes").await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    Mock::given(method("GET"))
        .and(path(SAVES))
        .respond_with(ResponseTemplate::new(500))
        .mount(&r.server)
        .await;
    r.save_state("r1", Some(1), Some(V163), b"mine", None).await;
    let before = r.read(LOCAL1);

    let got = remote(&r, Some(V163)).await;
    assert!(got.offline);
    assert!(got.states.is_empty());
    let dl = r
        .engine
        .download_state(&r.alva, "r1", Some(CORE), Some(V163), "x", true)
        .await;
    assert!(dl.is_err());
    // Nada mudou: nem arquivo, nem linha, nem backup, nem base.
    assert_eq!(r.read(LOCAL1), before);
    assert_eq!(r.states.list_states_for_rom("r1").await.unwrap().len(), 1);
    assert!(r.backups().is_empty());
    assert!(r.repo.base_get(SLOT3_KEY).await.unwrap().is_none());
    assert!(r.reqs("POST", SAVES).await.is_empty());

    // Com os states desligados nem a listagem sai.
    r.sync.devices.set_states_enabled(false).await.unwrap();
    let n = r.listings().await;
    let off = remote(&r, Some(V163)).await;
    assert!(off.offline && off.states.is_empty());
    assert_eq!(r.listings().await, n);
}

/// Uma ROM e um state de `dev2` no slot 1 pronto para baixar, com a
/// miniatura.
async fn download_rig(name: &str, version: &str) -> Rig {
    let st = other_state(
        "s1",
        SLOT1,
        "dev2",
        CORE,
        Some(version),
        T0,
        b"remote-bytes",
    );
    let th = other_thumb("t1", &st, b"remote-png");
    let r = remote_rig(name, vec![st, th]).await;
    mount_content(&r.server, "s1", "v-s1", b"remote-bytes").await;
    mount_content(&r.server, "t1", "v-t1", b"remote-png").await;
    r
}

async fn download(
    r: &Rig,
    overwrite: bool,
) -> Result<domain::save_state::SaveStateMetadata, String> {
    r.engine
        .download_state(&r.alva, "r1", Some(CORE), Some(V163), "s1", overwrite)
        .await
}

#[tokio::test]
async fn download_state_refuses_unavailable() {
    let _serial = SERIAL.lock().await;
    for (version, core, expected) in [
        (Some(V_OTHER), CORE, "other_version"),
        (Some(V163), "bsnes_libretro", "other_core"),
        (None, CORE, "unversioned"),
    ] {
        let st = other_state("s1", SLOT1, "dev2", core, version, T0, b"remote-bytes");
        let r = remote_rig("remote-refuse", vec![st]).await;
        mount_content(&r.server, "s1", "v-s1", b"remote-bytes").await;
        assert_eq!(download(&r, true).await.unwrap_err(), expected);
        assert_eq!(r.content_gets().await, 0, "{expected}: nada baixado");
        assert!(r.states.list_states_for_rom("r1").await.unwrap().is_empty());
        assert!(r.read(LOCAL1).is_none());
    }
    // Um id que a listagem não tem.
    let r = download_rig("remote-refuse-id", V163).await;
    let got = r
        .engine
        .download_state(&r.alva, "r1", Some(CORE), Some(V163), "nope", true)
        .await;
    assert_eq!(got.unwrap_err(), "not_found");
}

#[tokio::test]
async fn download_state_asks_before_overwriting() {
    let _serial = SERIAL.lock().await;
    let r = download_rig("remote-asks", V163).await;
    r.save_state(
        "r1",
        Some(1),
        Some(V163),
        b"local-bytes",
        Some(b"local-png"),
    )
    .await;

    assert_eq!(download(&r, false).await.unwrap_err(), "slot_occupied");
    assert_eq!(r.content_gets().await, 0, "perguntou antes de baixar");
    assert_eq!(r.read(LOCAL1).unwrap(), b"local-bytes");
    assert!(r.backups().is_empty());

    let meta = download(&r, true).await.unwrap();
    assert_eq!(meta.slot, Some(1));
    assert_eq!(r.read(LOCAL1).unwrap(), b"remote-bytes");
    // Uma vaga livre não pergunta.
    let r = download_rig("remote-free", V163).await;
    assert!(download(&r, false).await.is_ok());
}

#[tokio::test]
async fn download_state_backs_up_the_slot_before_replacing_it() {
    let _serial = SERIAL.lock().await;
    let r = download_rig("remote-backup", V163).await;
    r.save_state(
        "r1",
        Some(1),
        Some(V163),
        b"local-bytes",
        Some(b"local-png"),
    )
    .await;

    let meta = download(&r, true).await.unwrap();
    let backups = r.backups();
    let names: Vec<&str> = backups.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "saves/r1__snes9x_libretro__slot1.png",
            "saves/r1__snes9x_libretro__slot1.state"
        ]
    );
    assert_eq!(backups[0].1, b"local-png");
    assert_eq!(backups[1].1, b"local-bytes");
    // O de agora é o baixado, com a miniatura e a versão DESTA máquina.
    assert_eq!(r.read(LOCAL1).unwrap(), b"remote-bytes");
    assert_eq!(
        r.read("saves/r1__snes9x_libretro__slot1.png").unwrap(),
        b"remote-png"
    );
    assert_eq!(meta.core_version.as_deref(), Some(V163));
    assert_eq!(meta.core_id, CORE);
    let rows = r.states.list_states_for_rom("r1").await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, meta.id);
}

#[tokio::test]
async fn a_failed_backup_leaves_the_slot_alone() {
    let _serial = SERIAL.lock().await;
    let r = download_rig("remote-backup-fails", V163).await;
    r.save_state("r1", Some(1), Some(V163), b"local-bytes", None)
        .await;
    // `sync-backups` é um arquivo: a pasta de resguardo não pode nascer.
    r.write("sync-backups", b"not a folder");

    assert_eq!(download(&r, true).await.unwrap_err(), "backup_failed");
    assert_eq!(
        r.read(LOCAL1).unwrap(),
        b"local-bytes",
        "sem backup nada é trocado"
    );
    assert_eq!(r.states.list_states_for_rom("r1").await.unwrap().len(), 1);
}

#[tokio::test]
async fn download_state_maps_slot0_to_the_quicksave_slot() {
    let _serial = SERIAL.lock().await;
    let zero = other_state(
        "z",
        "Chrono Trigger (USA)__slot0.state",
        "dev2",
        CORE,
        Some(V163),
        T0,
        b"zero",
    );
    let quick = other_state(
        "q",
        "Chrono Trigger (USA)__quick.state",
        "dev2",
        CORE,
        Some(V163),
        "2026-11-13T09:00:00Z",
        b"quick",
    );
    let r = remote_rig("remote-slot0", vec![zero, quick]).await;
    mount_content(&r.server, "z", "v-z", b"zero").await;
    mount_content(&r.server, "q", "v-q", b"quick").await;
    let list = remote(&r, Some(V163)).await;
    assert_eq!(list.states[0].slot, Some(0));
    assert_eq!(list.states[1].slot, None);

    let get = |id: &'static str, overwrite: bool| {
        r.engine
            .download_state(&r.alva, "r1", Some(CORE), Some(V163), id, overwrite)
    };
    let meta = get("z", false).await.unwrap();
    assert_eq!(meta.slot, Some(0));
    let local = r
        .states
        .find_state_in_slot("r1", CORE, 0)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(std::fs::read(&local.file_path).unwrap(), b"zero");

    let meta = get("q", false).await.unwrap();
    assert_eq!(meta.slot, None);
    // Pedir de novo a vaga sem número pergunta, e trocar deixa uma linha.
    assert_eq!(get("q", false).await.unwrap_err(), "slot_occupied");
    get("q", true).await.unwrap();
    let rows = r.states.list_states_for_rom("r1").await.unwrap();
    assert_eq!(rows.iter().filter(|s| s.slot.is_none()).count(), 1);
}

#[tokio::test]
async fn a_download_never_writes_while_a_game_is_loading() {
    let _serial = SERIAL.lock().await;
    let r = download_rig("remote-loading", V163).await;
    r.set_playing(Playing::Loading);
    assert_eq!(download(&r, true).await.unwrap_err(), "loading");
    assert!(r.states.list_states_for_rom("r1").await.unwrap().is_empty());
    // Com o jogo rodando (o menu de pausa) é normal.
    r.set_playing(Playing::Running(Some("r1".into())));
    assert!(download(&r, true).await.is_ok());
}

#[tokio::test]
async fn a_downloaded_state_with_the_wrong_hash_is_not_written() {
    let _serial = SERIAL.lock().await;
    let st = other_state("s1", SLOT1, "dev2", CORE, Some(V163), T0, b"remote-bytes");
    let r = remote_rig("remote-hash", vec![st]).await;
    mount_content(&r.server, "s1", "v-s1", b"cut off").await;
    r.save_state("r1", Some(1), Some(V163), b"local-bytes", None)
        .await;
    assert_eq!(download(&r, true).await.unwrap_err(), "hash_mismatch");
    assert_eq!(r.read(LOCAL1).unwrap(), b"local-bytes");
    assert!(r.backups().is_empty());
}

#[tokio::test]
async fn the_thumbnail_of_a_remote_state_is_fetched_once() {
    let _serial = SERIAL.lock().await;
    let r = download_rig("remote-thumb", V163).await;
    let got = remote(&r, Some(V163)).await;
    assert!(got.states[0].has_thumbnail);
    assert_eq!(r.engine.state_thumbnail(&r.alva, "s1").await, b"remote-png");
    assert_eq!(r.engine.state_thumbnail(&r.alva, "s1").await, b"remote-png");
    assert_eq!(r.content_gets().await, 1);
    assert!(r
        .engine
        .state_thumbnail(&r.alva, "unknown")
        .await
        .is_empty());
}

/// O conteúdo de `s1` só chega depois de `ms`: o tempo em que a pessoa
/// ainda mexe na máquina.
async fn slow_download_rig(name: &str, ms: u64) -> Rig {
    let st = other_state("s1", SLOT1, "dev2", CORE, Some(V163), T0, b"remote-bytes");
    let r = remote_rig(name, vec![st]).await;
    Mock::given(method("GET"))
        .and(path(format!("{SAVES}/s1/versions/v-s1/content")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(b"remote-bytes".to_vec())
                .set_delay(Duration::from_millis(ms)),
        )
        .mount(&r.server)
        .await;
    r
}

#[tokio::test]
async fn a_quicksave_that_lands_during_the_download_is_asked_about_or_backed_up() {
    let _serial = SERIAL.lock().await;
    // Sem `overwrite`: a vaga ficou ocupada no meio, então pergunta.
    let r = slow_download_rig("remote-race-asks", 500).await;
    let (got, _) = tokio::join!(download(&r, false), async {
        tokio::time::sleep(Duration::from_millis(150)).await;
        r.save_state("r1", Some(1), Some(V163), b"quick-during", None)
            .await;
    });
    assert_eq!(got.unwrap_err(), "slot_occupied");
    assert_eq!(r.read(LOCAL1).unwrap(), b"quick-during");
    assert!(r.backups().is_empty());

    // Com `overwrite`: o que caiu na vaga vai para o resguardo antes.
    let r = slow_download_rig("remote-race-backs-up", 500).await;
    let (got, _) = tokio::join!(download(&r, true), async {
        tokio::time::sleep(Duration::from_millis(150)).await;
        r.save_state("r1", Some(1), Some(V163), b"quick-during", None)
            .await;
    });
    got.unwrap();
    assert_eq!(r.read(LOCAL1).unwrap(), b"remote-bytes");
    let backups = r.backups();
    assert_eq!(backups.len(), 1);
    assert_eq!(backups[0].1, b"quick-during");
}

#[tokio::test]
async fn a_launch_that_starts_during_the_download_stops_the_write() {
    let _serial = SERIAL.lock().await;
    let r = slow_download_rig("remote-race-loading", 500).await;
    r.set_playing(Playing::Idle);
    let (got, _) = tokio::join!(download(&r, true), async {
        tokio::time::sleep(Duration::from_millis(150)).await;
        r.set_playing(Playing::Loading);
    });
    assert_eq!(got.unwrap_err(), "loading");
    assert!(r.states.list_states_for_rom("r1").await.unwrap().is_empty());
    assert!(r.read(LOCAL1).is_none());
}

#[tokio::test]
async fn without_a_core_every_row_is_other_core() {
    let _serial = SERIAL.lock().await;
    let st = other_state("s1", SLOT1, "dev2", CORE, Some(V163), T0, b"x");
    let r = remote_rig("remote-no-core", vec![st]).await;
    let got = r.engine.states_for(&r.alva, "r1", None, Some(V163)).await;
    assert_eq!(got.states.len(), 1);
    assert!(!got.states[0].available);
    assert_eq!(got.states[0].reason.as_deref(), Some("other_core"));
    let dl = r
        .engine
        .download_state(&r.alva, "r1", None, Some(V163), "s1", true)
        .await;
    assert_eq!(dl.unwrap_err(), "other_core");
}

#[tokio::test]
async fn a_deleted_newest_row_takes_its_older_versions_with_it() {
    let _serial = SERIAL.lock().await;
    let old = other_state("old", SLOT1, "dev2", CORE, Some(V_OTHER), T0, b"o");
    let mut gone = other_state(
        "gone",
        SLOT1,
        "dev2",
        CORE,
        Some(V163),
        "2026-11-14T10:00:00Z",
        b"g",
    );
    gone["deleted_at"] = json!("2026-11-14T12:00:00Z");
    // Outro grupo, vivo; e uma linha viva mais nova que um apagamento velho.
    let live = other_state(
        "live",
        SLOT1,
        "dev3",
        CORE,
        Some(V163),
        "2026-11-14T10:00:00Z",
        b"l",
    );
    let older_gone = {
        let mut t = other_state(
            "t",
            SLOT1,
            "dev3",
            CORE,
            Some(V_OTHER),
            "2026-11-10T10:00:00Z",
            b"t",
        );
        t["deleted_at"] = json!("2026-11-11T10:00:00Z");
        t
    };
    let r = remote_rig("remote-tombstone", vec![old, gone, live, older_gone]).await;
    let got = remote(&r, Some(V163)).await;
    let ids: Vec<&str> = got.states.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["live"], "o grupo de dev2 saiu inteiro");
    let q = r.kind_listings("state").await;
    assert!(q[0]
        .url
        .query_pairs()
        .any(|(k, v)| k == "include_deleted" && v == "true"));
}

#[tokio::test]
async fn the_backup_leaves_the_pass_stamp_alone_and_the_hash_ignores_case() {
    let _serial = SERIAL.lock().await;
    let mut st = other_state("s1", SLOT1, "dev2", CORE, Some(V163), T0, b"remote-bytes");
    st["current"]["content_hash"] = json!(sha(b"remote-bytes").to_uppercase());
    let r = remote_rig("remote-stamp", vec![st]).await;
    mount_content(&r.server, "s1", "v-s1", b"remote-bytes").await;
    r.save_state("r1", Some(1), Some(V163), b"local-bytes", None)
        .await;
    *lock(&r.engine.stamp) = "20200101-000000".to_owned();

    download(&r, true).await.unwrap();
    assert_eq!(*lock(&r.engine.stamp), "20200101-000000");
    assert!(!r.path("sync-backups/20200101-000000").exists());
    assert_eq!(r.backups().len(), 1);
}

#[tokio::test]
async fn deleting_an_old_row_after_the_newer_one_keeps_the_newer_visible() {
    let _serial = SERIAL.lock().await;
    // X (core velho) foi apagado no site DEPOIS de Y (core novo) ser escrito.
    let mut x = other_state(
        "x",
        SLOT1,
        "dev2",
        CORE,
        Some(V_OTHER),
        "2026-11-10T10:00:00Z",
        b"x",
    );
    x["deleted_at"] = json!("2026-11-13T10:00:00Z");
    let y = other_state(
        "y",
        SLOT1,
        "dev2",
        CORE,
        Some(V163),
        "2026-11-12T10:00:00Z",
        b"y",
    );
    // Uma apagada sem versão nunca passa na frente de uma viva.
    let mut bare = other_state("bare", SLOT1, "dev3", CORE, Some(V163), T0, b"b");
    bare["deleted_at"] = json!("2026-11-20T10:00:00Z");
    bare["current"] = json!(null);
    let live3 = other_state(
        "l3",
        SLOT1,
        "dev3",
        CORE,
        Some(V_OTHER),
        "2026-11-01T10:00:00Z",
        b"l",
    );
    let r = remote_rig("remote-old-deleted", vec![x, y, bare, live3]).await;
    let got = remote(&r, Some(V163)).await;
    let ids: Vec<&str> = got.states.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["y", "l3"]);
}

#[tokio::test]
async fn a_quicksave_racing_the_download_write_is_serialized_and_never_lost() {
    let _serial = SERIAL.lock().await;
    let r = download_rig("remote-lock", V163).await;
    // Um QuickSave já gravando: segura a trava da ROM.
    let writing = crate::save_state::write_lock("r1").await;
    let mut fut = Box::pin(download(&r, false));
    let early = tokio::time::timeout(Duration::from_millis(400), &mut fut).await;
    assert!(early.is_err(), "o download espera a trava da ROM");
    assert!(r.read(LOCAL1).is_none(), "nada foi escrito enquanto isso");
    // O QuickSave grava na vaga e solta a trava.
    r.save_state("r1", Some(1), Some(V163), b"quick-just-saved", None)
        .await;
    drop(writing);
    // O download vê a vaga ocupada de agora e pergunta, sem apagar nada.
    assert_eq!(fut.await.unwrap_err(), "slot_occupied");
    assert_eq!(r.read(LOCAL1).unwrap(), b"quick-just-saved");
    assert!(r.backups().is_empty());

    // Com `overwrite`, o que acabou de ser gravado vai para o resguardo.
    let r = download_rig("remote-lock-overwrite", V163).await;
    let writing = crate::save_state::write_lock("r1").await;
    let mut fut = Box::pin(download(&r, true));
    assert!(tokio::time::timeout(Duration::from_millis(400), &mut fut)
        .await
        .is_err());
    r.save_state("r1", Some(1), Some(V163), b"quick-just-saved", None)
        .await;
    drop(writing);
    fut.await.unwrap();
    assert_eq!(r.read(LOCAL1).unwrap(), b"remote-bytes");
    let backups = r.backups();
    assert_eq!(backups.len(), 1, "o QuickSave não tinha miniatura");
    assert_eq!(backups[0].1, b"quick-just-saved");
}

// --- PR 3, correção final (R34) ------------------------------------------

/// Responde com `template` e avisa a cada pedido que chega (antes da
/// demora do `template`): o teste age no meio de um envio sem chutar
/// quanto tempo ele leva para começar.
struct Arrived(tokio::sync::mpsc::UnboundedSender<()>, ResponseTemplate);

impl Respond for Arrived {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        let _ = self.0.send(());
        self.1.clone()
    }
}

/// I1: desligar os states (ou o sync inteiro) enquanto um state sobe para
/// a lista: o envio em curso termina, a miniatura dele e o próximo state
/// não saem, e a conta da página não é refeita com metade da lista.
#[tokio::test]
async fn turning_states_or_sync_off_stops_the_rest_of_the_state_list() {
    let _serial = SERIAL.lock().await;
    for sync_off in [false, true] {
        let r = rig(if sync_off {
            "i1-sync-off"
        } else {
            "i1-states-off"
        })
        .await;
        r.rom("r1", CHRONO, "snes").await;
        r.save_state("r1", Some(1), Some(V163), b"one", Some(b"png 1"))
            .await;
        r.save_state("r1", Some(2), Some(V163), b"two", Some(b"png 2"))
            .await;
        mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
        mount_states(&r.server).await;
        let (arrived, mut first) = tokio::sync::mpsc::unbounded_channel();
        Mock::given(method("POST"))
            .and(path(SAVES))
            .respond_with(Arrived(
                arrived,
                uploaded("s1", "v1").set_delay(Duration::from_millis(1500)),
            ))
            .mount(&r.server)
            .await;

        let (pass, _) = tokio::join!(r.state_pass("r1"), async {
            first.recv().await;
            if sync_off {
                r.sync
                    .set_enabled_with(&r.alva, false, HardwarePayload::default(), never_reconnect)
                    .await
                    .unwrap();
            } else {
                r.sync
                    .set_states_enabled_with(&r.alva, false, HardwarePayload::default())
                    .await
                    .unwrap();
            }
        });
        pass.unwrap();
        assert_eq!(
            r.state_posts().await.len(),
            1,
            "sync_off={sync_off}: só o envio que já corria"
        );
        assert!(r.sync.runtime().states_local.is_empty());
    }
}

/// M1: uma falha de rede num state fica para a próxima, e a passada segue
/// com os outros; ela não vira aviso na página.
#[tokio::test]
async fn a_network_failure_on_one_state_leaves_it_for_later_and_the_rest_go_up() {
    let _serial = SERIAL.lock().await;
    let r = rig("m1-one").await;
    r.rom("r1", CHRONO, "snes").await;
    r.save_state("r1", Some(1), Some(V163), b"one", None).await;
    r.save_state("r1", Some(2), Some(V163), b"two", None).await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_states(&r.server).await;
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(seq(vec![ResponseTemplate::new(503), uploaded("s2", "v2")]))
        .mount(&r.server)
        .await;

    let report = r.state_pass("r1").await.unwrap();
    assert_eq!(r.state_posts().await.len(), 2);
    assert_eq!(report.states_uploaded, 1);
    let offline: Vec<_> = report
        .errors
        .iter()
        .filter(|(_, e)| *e == SyncError::Offline)
        .collect();
    assert_eq!(offline.len(), 1);
    // O que falhou não fica "só aqui": tenta de novo na próxima.
    assert!(r.local_only(&offline[0].0).is_none());
    assert_eq!(r.status().await.last_error, None);
}

/// M1: três falhas de rede seguidas acabam a passada (a rede caiu); um
/// envio que passa no meio zera a conta.
#[tokio::test]
async fn three_network_failures_in_a_row_end_the_state_pass() {
    let _serial = SERIAL.lock().await;
    for (name, responses, posts, ends) in [
        ("m1-three", vec![503, 503, 503, 503], 3, true),
        ("m1-reset", vec![503, 503, 201, 503, 503], 5, false),
    ] {
        let r = rig(name).await;
        r.rom("r1", CHRONO, "snes").await;
        for n in 0..responses.len() as u32 {
            r.save_state("r1", Some(n + 1), Some(V163), &[n as u8; 8], None)
                .await;
        }
        mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
        mount_states(&r.server).await;
        let templates = responses
            .iter()
            .map(|&code| match code {
                201 => uploaded("s-ok", "v1"),
                other => ResponseTemplate::new(other),
            })
            .collect();
        Mock::given(method("POST"))
            .and(path(SAVES))
            .respond_with(seq(templates))
            .mount(&r.server)
            .await;

        let result = r.state_pass("r1").await;
        assert_eq!(result.is_err(), ends, "{name}: {result:?}");
        if ends {
            assert_eq!(result, Err(SyncError::Offline));
        }
        assert_eq!(r.state_posts().await.len(), posts, "{name}");
    }
}

/// M3: a base sai numa troca de conta (A, B, A de volta). Um state que o
/// site apagou continua só aqui: a base volta já marcada, nada sobe. Com
/// bytes novos ele sobe como sempre.
#[tokio::test]
async fn a_state_the_site_wiped_stays_here_after_its_base_is_lost() {
    let _serial = SERIAL.lock().await;
    let (r, meta) = wiped_rig("m3-lost-base").await;
    // O que `own_account` faz na troca de conta.
    r.repo.clear_all().await.unwrap();
    assert!(r.base_of(SLOT3_KEY).await.is_none());

    let report = r.state_pass("r1").await.unwrap();
    assert_eq!(report.states_uploaded, 0);
    assert_eq!(r.state_posts().await.len(), 2, "nada subiu de novo");
    let base = r.base_of(SLOT3_KEY).await.unwrap();
    assert!(base.wiped_at.is_some());
    assert_eq!(base.local_hash, sha(b"state"));
    assert_eq!(base.remote_save_id, format!("s-{SLOT3}"));
    assert_eq!(r.local_only(SLOT3_KEY), Some("wiped"));
    assert_eq!(std::fs::read(&meta.file_path).unwrap(), b"state");
    assert!(r.backups().is_empty());

    r.state_pass("r1").await.unwrap();
    assert_eq!(r.state_posts().await.len(), 2, "segue só aqui");

    // "Enviar os states antigos também" segue valendo para ele.
    let sent = r.engine.upload_old_states(&r.alva).await.unwrap();
    assert_eq!(sent.states_uploaded, 1);
    assert_eq!(r.state_posts().await.len(), 4, "o state e a miniatura");
    assert_eq!(r.base_of(SLOT3_KEY).await.unwrap().wiped_at, None);
    assert_eq!(r.local_only(SLOT3_KEY), None);
}

/// M5: um state recusado de vez, com o hash guardado valendo (mesma linha,
/// tamanho e mtime), não é lido de novo a cada passada: mesmo trocados por
/// fora sem mudar nada disso, os bytes não são relidos nem enviados.
#[tokio::test]
async fn a_refused_state_is_not_read_again_while_its_stat_holds() {
    let _serial = SERIAL.lock().await;
    let r = rig("m5-refused").await;
    r.rom("r1", CHRONO, "snes").await;
    let meta = r
        .save_state("r1", Some(3), Some(V163), b"refused!", None)
        .await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_states(&r.server).await;
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(
            ResponseTemplate::new(400)
                .set_body_json(json!({"error": {"code": "validation_failed"}})),
        )
        .mount(&r.server)
        .await;

    let first = r.state_pass("r1").await.unwrap();
    assert_eq!(
        first.errors,
        vec![(SLOT3_KEY.to_owned(), SyncError::Rejected)]
    );
    assert_eq!(r.local_only(SLOT3_KEY), Some("rejected"));
    let path = PathBuf::from(&meta.file_path);
    let when = std::fs::metadata(&path).unwrap().modified().unwrap();
    std::fs::write(&path, b"changed!").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(when)
        .unwrap();

    let again = r.state_pass("r1").await.unwrap();
    assert_eq!(
        again.errors,
        vec![(SLOT3_KEY.to_owned(), SyncError::Rejected)]
    );
    assert_eq!(r.state_posts().await.len(), 1, "o arquivo foi relido");
    assert_eq!(r.local_only(SLOT3_KEY), Some("rejected"));
}

/// M2 (D128): pausada no site, a máquina não lista nem baixa os states das
/// outras, nem a miniatura deles. Retomada, tudo volta.
#[tokio::test]
async fn a_site_pause_keeps_other_machines_states_off_the_network() {
    let _serial = SERIAL.lock().await;
    let r = download_rig("m2-site-pause", V163).await;
    assert_eq!(remote(&r, Some(V163)).await.states.len(), 1);
    let listed = r.listings().await;
    r.sync.devices.set_site_state(true, false).await.unwrap();

    let got = remote(&r, Some(V163)).await;
    assert!(got.offline && got.states.is_empty());
    assert_eq!(download(&r, true).await.unwrap_err(), "paused");
    assert!(r.engine.state_thumbnail(&r.alva, "s1").await.is_empty());
    assert_eq!(r.listings().await, listed, "nenhuma listagem pausada");
    assert_eq!(r.content_gets().await, 0);
    assert!(r.states.list_states_for_rom("r1").await.unwrap().is_empty());

    r.sync.devices.set_site_state(false, false).await.unwrap();
    assert_eq!(remote(&r, Some(V163)).await.states.len(), 1);
}

/// M4: "Sincronizar agora" volta depois dos game saves; a passada dos
/// states é disparada à parte (e não com a máquina pausada no site).
#[tokio::test]
async fn sync_now_returns_after_the_game_saves_and_leaves_the_states_to_their_own_pass() {
    let _serial = SERIAL.lock().await;
    let r = rig("m4-now").await;
    r.rom("r1", "Zelda.gba", "gba").await;
    r.write("saves/Zelda.srm", b"zelda");
    r.rom("r2", CHRONO, "snes").await;
    r.save_state("r2", Some(1), Some(V163), b"state", None)
        .await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    mount_file_uploads(&r.server, uploaded("f1", "v1")).await;
    mount_state_cloud(&r.server).await;
    let fired = AtomicUsize::new(0);

    r.sync
        .now_with(&r.alva, HardwarePayload::default(), Some(&r.engine), || {
            fired.fetch_add(1, SeqCst);
        })
        .await
        .unwrap();
    assert!(r.base_of(ZELDA).await.is_some(), "os game saves subiram");
    assert!(
        r.state_posts().await.is_empty(),
        "o botão esperou os states"
    );
    assert!(r.kind_listings("state").await.is_empty());
    assert_eq!(fired.load(SeqCst), 1);
    // A metade dos states, por conta própria.
    let states = r.engine.pass(&r.alva, PassScope::States).await.unwrap();
    assert_eq!(states.states_uploaded, 1);

    // Pausada no site: nem a passada dos states é disparada.
    let r = rig("m4-paused").await;
    let mut paused = device("dev1", "Sala");
    paused["paused_at"] = json!("2026-11-13T00:00:00Z");
    mount_devices(&r.server, vec![paused]).await;
    let fired = AtomicUsize::new(0);
    r.sync
        .now_with(&r.alva, HardwarePayload::default(), Some(&r.engine), || {
            fired.fetch_add(1, SeqCst);
        })
        .await
        .unwrap();
    assert_eq!(fired.load(SeqCst), 0);
}

/// I2: cada state que fica só aqui tem o motivo pelo id dele (a vaga diz):
/// grande demais, recusado, ou de antes de a versão do core ser
/// registrada. Os da nuvem não têm nota; outra ROM ou os states desligados,
/// nenhuma.
#[tokio::test]
async fn the_notes_say_why_each_state_stays_here_by_its_id() {
    let _serial = SERIAL.lock().await;
    let r = rig("i2-notes").await;
    r.rom("r1", CHRONO, "snes").await;
    let big = r
        .save_state("r1", Some(1), Some(V163), &[1u8; 4096], None)
        .await;
    let bad = r
        .save_state("r1", Some(2), Some(V163), b"refused", None)
        .await;
    let old = r.save_state("r1", Some(3), None, b"old", None).await;
    r.save_state("r1", Some(4), Some(V163), b"fine", None).await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_states(&r.server).await;
    struct Refuses;
    impl Respond for Refuses {
        fn respond(&self, req: &Request) -> ResponseTemplate {
            let file = field(&req.body, "file").unwrap_or_default();
            if file.len() > 1024 {
                ResponseTemplate::new(413).set_body_json(json!({"error": {
                    "code": "save_file_too_large", "max_bytes": 1024}}))
            } else if file == "refused" {
                ResponseTemplate::new(400)
                    .set_body_json(json!({"error": {"code": "validation_failed"}}))
            } else {
                uploaded("s-ok", "v1")
            }
        }
    }
    Mock::given(method("POST"))
        .and(path(SAVES))
        .respond_with(Refuses)
        .mount(&r.server)
        .await;

    r.state_pass("r1").await.unwrap();
    let notes = r.sync.state_notes("r1").await.unwrap();
    let got: Vec<(String, String)> = notes.into_iter().map(|n| (n.state_id, n.reason)).collect();
    let mut want = vec![
        (big.id.clone(), "too_large".to_owned()),
        (bad.id.clone(), "rejected".to_owned()),
        (old.id.clone(), "unversioned".to_owned()),
    ];
    want.sort();
    assert_eq!(got, want);
    assert!(r.sync.state_notes("r2").await.unwrap().is_empty());

    r.sync.devices.set_states_enabled(false).await.unwrap();
    assert!(r.sync.state_notes("r1").await.unwrap().is_empty());
}

/// D171-D173: pastas de save (`PSP/SAVEDATA/<SLOT>`) sobem empacotadas em
/// `.zip` determinístico, descem em outra máquina sem reenvio na passada
/// seguinte, entram em conflito quando os dois lados mudam e copiam a pasta
/// inteira para `sync-backups` antes de substituir.
#[tokio::test]
async fn folder_saves_roundtrip_upload_download_conflict_and_backup() {
    let _serial = SERIAL.lock().await;
    let key = "file:other/saves/PSP/SAVEDATA/ULUS10041DATA00.zip";

    // Máquina A cria o slot SAVEDATA e sobe na primeira passada.
    let a = rig("folder-a").await;
    a.roms
        .add(&Rom {
            id: "psp1".into(),
            file_path: "C:/roms/Lumines.iso".into(),
            crc32: "CRCPSP".into(),
            md5: "MD5".into(),
            system_id: "psp".into(),
            serial: Some("ULUS-10041".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    a.write(
        "saves/PSP/SAVEDATA/ULUS10041DATA00/DATA.BIN",
        b"progress-v1",
    );
    a.write("saves/PSP/SAVEDATA/ULUS10041DATA00/PARAM.SFO", b"sfo-v1");
    let (zip_v1, hash_v1, _) =
        crate::sync::folder::pack_folder(&a.path("saves/PSP/SAVEDATA/ULUS10041DATA00")).unwrap();

    mount_devices(&a.server, vec![device("dev1", "Sala")]).await;
    let listing_a = mount_listing(&a.server, vec![]).await;
    mount_upload(&a.server, "save-psp-1", "ver-1").await;

    let rep_a = a.pass().await.unwrap();
    assert_eq!(
        (rep_a.uploaded, rep_a.downloaded, rep_a.conflicts),
        (1, 0, 0)
    );
    let posts = a.reqs("POST", SAVES).await;
    assert_eq!(posts.len(), 1);
    assert_eq!(field(&posts[0].body, "platform").as_deref(), Some("other"));
    assert_eq!(
        field(&posts[0].body, "core").as_deref(),
        Some("saves/PSP/SAVEDATA")
    );
    assert_eq!(
        field(&posts[0].body, "filename").as_deref(),
        Some("ULUS10041DATA00.zip")
    );
    let base_a = a.base_of(key).await.expect("base gravada");
    assert_eq!(base_a.local_hash, hash_v1);
    listing_a.set(vec![row(
        "save-psp-1",
        "ULUS10041DATA00.zip",
        "other",
        Some("saves/PSP/SAVEDATA"),
        &zip_v1,
        "ver-1",
        Some("dev1"),
    )]);
    let line = a.engine.save_status("psp1").await.unwrap();
    assert_eq!(line.state, SaveLineState::Synced);

    // Máquina B baixa a pasta, extrai os arquivos e não reenvia na 2a passada.
    let b = rig("folder-b").await;
    mount_devices(&b.server, vec![device("dev1", "Sala")]).await;
    let listing_b = mount_listing(
        &b.server,
        vec![row(
            "save-psp-1",
            "ULUS10041DATA00.zip",
            "other",
            Some("saves/PSP/SAVEDATA"),
            &zip_v1,
            "ver-1",
            Some("dev2"),
        )],
    )
    .await;
    mount_content(&b.server, "save-psp-1", "ver-1", &zip_v1).await;

    let rep_b1 = b.pass().await.unwrap();
    assert_eq!(
        (rep_b1.uploaded, rep_b1.downloaded, rep_b1.conflicts),
        (0, 1, 0)
    );
    assert_eq!(
        b.read("saves/PSP/SAVEDATA/ULUS10041DATA00/DATA.BIN")
            .as_deref(),
        Some(&b"progress-v1"[..])
    );
    assert_eq!(
        b.read("saves/PSP/SAVEDATA/ULUS10041DATA00/PARAM.SFO")
            .as_deref(),
        Some(&b"sfo-v1"[..])
    );

    let rep_b2 = b.pass().await.unwrap();
    assert_eq!(
        (rep_b2.uploaded, rep_b2.downloaded, rep_b2.conflicts),
        (0, 0, 0)
    );

    // Conflito dos dois lados: B edita localmente e outra máquina sobe `ver-2`.
    let remote_tmp = temp("folder-v2-src");
    std::fs::create_dir_all(&remote_tmp).unwrap();
    std::fs::write(remote_tmp.join("DATA.BIN"), b"progress-remote-v2").unwrap();
    std::fs::write(remote_tmp.join("PARAM.SFO"), b"sfo-v2").unwrap();
    let (zip_v2, _, _) = crate::sync::folder::pack_folder(&remote_tmp).unwrap();
    let _ = std::fs::remove_dir_all(&remote_tmp);

    b.write(
        "saves/PSP/SAVEDATA/ULUS10041DATA00/DATA.BIN",
        b"progress-local-diverged",
    );
    listing_b.set(vec![row(
        "save-psp-1",
        "ULUS10041DATA00.zip",
        "other",
        Some("saves/PSP/SAVEDATA"),
        &zip_v2,
        "ver-2",
        Some("dev2"),
    )]);
    mount_content(&b.server, "save-psp-1", "ver-2", &zip_v2).await;

    let rep_conflict = b.pass().await.unwrap();
    assert_eq!(rep_conflict.conflicts, 1);

    // Resolver com `Keep::Remote` copia a pasta local inteira para `sync-backups`
    // antes de aplicar `ver-2`.
    b.engine.resolve(&b.alva, key, Keep::Remote).await.unwrap();
    assert_eq!(
        b.read("saves/PSP/SAVEDATA/ULUS10041DATA00/DATA.BIN")
            .as_deref(),
        Some(&b"progress-remote-v2"[..])
    );
    let backups = b.backups();
    assert!(
        backups.iter().any(|(p, data)| {
            p == "saves/PSP/SAVEDATA/ULUS10041DATA00/DATA.BIN" && data == b"progress-local-diverged"
        }),
        "esperava DATA.BIN no resguardo: {backups:?}"
    );
    assert!(
        backups.iter().any(|(p, data)| {
            p == "saves/PSP/SAVEDATA/ULUS10041DATA00/PARAM.SFO" && data == b"sfo-v1"
        }),
        "esperava PARAM.SFO no resguardo: {backups:?}"
    );

    let _ = std::fs::remove_dir_all(&a.root);
    let _ = std::fs::remove_dir_all(&b.root);
}

#[tokio::test]
async fn sync_pass_unlocks_retroachievements_locally_and_pushes_updates() {
    let _serial = SERIAL.lock().await;
    let mut r = rig("creds-sync").await;
    let store = Arc::new(MemCredStore::default());
    r.engine.set_secret_store(store.clone());
    let ra_notified = Arc::new(AtomicUsize::new(0));
    let notified_cb = ra_notified.clone();
    r.engine.set_on_ra_changed(Box::new(move || {
        notified_cb.fetch_add(1, SeqCst);
    }));

    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(&r.server, vec![]).await;
    Mock::given(method("GET"))
        .and(path("/api/v1/saves/credentials"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "has_vault": true,
            "updated_at": "2026-11-26T18:00:00Z",
            "linked_ra_username": "edward",
            "credentials": {
                "retroachievements": {
                    "username": "edward",
                    "connect_token": "ra_token_from_cloud",
                    "hardcore": true,
                    "enabled": true,
                    "updated_at": "2026-11-26T18:00:00Z"
                }
            }
        })))
        .mount(&r.server)
        .await;

    r.pass().await.unwrap();

    let (ra_cfg, ra_tok) = crate::credentials::load_ra_session(&r.db, store.as_ref())
        .await
        .unwrap();
    assert!(ra_cfg.connected);
    assert!(ra_cfg.hardcore);
    assert!(ra_cfg.enabled);
    assert_eq!(ra_cfg.username.as_deref(), Some("edward"));
    assert_eq!(ra_cfg.linked_alvanista_username.as_deref(), Some("edward"));
    assert_eq!(ra_tok.as_deref(), Some("ra_token_from_cloud"));
    assert_eq!(ra_notified.load(SeqCst), 1);

    // Uma chave local nova sobe no PUT para o cofre criptografado.
    let meta_cfg = domain::metadata::MetadataConfig {
        provider: "thegamesdb".into(),
        screenscraper_user: None,
        screenscraper_password: None,
        thegamesdb_api_key: Some("tgdb_local_key".into()),
    };
    crate::credentials::save_config_tracked(&r.db, store.as_ref(), meta_cfg)
        .await
        .unwrap();

    Mock::given(method("PUT"))
        .and(path("/api/v1/saves/credentials"))
        .and(body_partial_json(json!({
            "providers": {
                "thegamesdb": {
                    "api_key": "tgdb_local_key"
                }
            }
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "has_vault": true,
            "updated_at": "2026-11-26T19:00:00Z",
            "linked_ra_username": "edward"
        })))
        .expect(1)
        .mount(&r.server)
        .await;

    r.engine.push_credentials_now(&r.alva).await.unwrap();
    let sync_meta = crate::credentials::load_sync_meta(&r.db).await.unwrap();
    assert!(!sync_meta.thegamesdb.dirty);
}

#[allow(clippy::too_many_arguments)]
fn row_with_identity(
    save_id: &str,
    filename: &str,
    platform: &str,
    bytes: &[u8],
    version: &str,
    writer: Option<&str>,
    game_uuid: Option<&str>,
    slug: Option<&str>,
) -> Value {
    let mut r = row(save_id, filename, platform, None, bytes, version, writer);
    r["game_uuid"] = match game_uuid {
        Some(u) => json!(u),
        None => Value::Null,
    };
    r["slug"] = match slug {
        Some(s) => json!(s),
        None => Value::Null,
    };
    r
}

async fn add_rom_full(
    r: &Rig,
    id: &str,
    file: &str,
    system: &str,
    crc32: &str,
    game_uuid: Option<&str>,
) {
    r.roms
        .add(&Rom {
            id: id.into(),
            file_path: format!("C:/roms/{file}"),
            crc32: crc32.into(),
            md5: "MD5".into(),
            system_id: system.into(),
            added_at: 0,
            last_played_at: None,
            is_favorite: false,
            user_title: None,
            ..Default::default()
        })
        .await
        .unwrap();
    if let Some(uid) = game_uuid {
        db::RomResolutionRepo::new(r.db.clone())
            .put(&domain::metadata::RomResolution {
                rom_id: id.into(),
                state: domain::metadata::ResolutionState::Found,
                game_uuid: Some(uid.into()),
                matched_by: Some("crc32".into()),
                reason: None,
                retry_after: None,
                media_pending: false,
                answer_json: None,
                resolved_at: 1_700_000_000,
            })
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn pc_a_uploads_metadata_and_pc_b_matches_different_rom_filename_end_to_end() {
    let _serial = SERIAL.lock().await;
    const CT_UUID: &str = "550e8400-e29b-41d4-a716-446655440000";
    const SM_UUID: &str = "11111111-2222-3333-4444-555555555555";
    const FF_UUID: &str = "deadbeef-dead-beef-dead-beefdeadbeef";

    // PC A: sobe "Chrono Trigger (USA).srm" com game_uuid e slug crc32.
    let pca = rig("cross-pca").await;
    add_rom_full(
        &pca,
        "ct_a",
        "Chrono Trigger (USA).sfc",
        "snes",
        "2D206BF7",
        Some(CT_UUID),
    )
    .await;
    pca.write("saves/Chrono Trigger (USA).srm", b"ct-pca-v1");
    mount_devices(&pca.server, vec![device("dev1", "Sala")]).await;
    mount_files(&pca.server, vec![]).await;
    mount_upload(&pca.server, "s_ct", "v1").await;

    let up_report = pca.pass().await.unwrap();
    assert_eq!((up_report.uploaded, up_report.downloaded), (1, 0));
    let pca_posts = pca.reqs("POST", SAVES).await;
    assert_eq!(pca_posts.len(), 1);
    let pca_body = &pca_posts[0].body;
    assert_eq!(
        field(pca_body, "filename").as_deref(),
        Some("Chrono Trigger (USA).srm")
    );
    assert_eq!(field(pca_body, "game_uuid").as_deref(), Some(CT_UUID));
    assert_eq!(field(pca_body, "slug").as_deref(), Some("crc32:2d206bf7"));

    // PC B: tem "Chrono_Trigger_US.sfc" (outro nome e outra revisao CRC, mesmo game_uuid)
    // e outra ROM nao relacionada ("Super_Metroid_US.sfc").
    let pcb = rig("cross-pcb").await;
    add_rom_full(
        &pcb,
        "ct_b",
        "Chrono_Trigger_US.sfc",
        "snes",
        "99999999",
        Some(CT_UUID),
    )
    .await;
    add_rom_full(
        &pcb,
        "sm_b",
        "Super_Metroid_US.sfc",
        "snes",
        "AABBCCDD",
        Some(SM_UUID),
    )
    .await;
    mount_devices(
        &pcb.server,
        vec![device("dev1", "Sala"), device("dev2", "Notebook")],
    )
    .await;
    let listing = mount_listing(
        &pcb.server,
        vec![
            row_with_identity(
                "s_ct",
                "Chrono Trigger (USA).srm",
                "snes",
                b"ct-pca-v1",
                "v1",
                Some("dev2"),
                Some(CT_UUID),
                Some("crc32:2d206bf7"),
            ),
            row_with_identity(
                "s_ff",
                "Final Fantasy VI (USA).srm",
                "snes",
                b"ff-save",
                "v1",
                Some("dev2"),
                Some(FF_UUID),
                Some("crc32:fedcba98"),
            ),
        ],
    )
    .await;
    mount_content(&pcb.server, "s_ct", "v1", b"ct-pca-v1").await;
    mount_content(&pcb.server, "s_ff", "v1", b"ff-save").await;
    mount_upload(&pcb.server, "s_ct", "v2").await;

    let dl_report = pcb.pass().await.unwrap();
    assert_eq!((dl_report.uploaded, dl_report.downloaded), (0, 1));
    assert_eq!(
        pcb.read("saves/Chrono_Trigger_US.srm").unwrap(),
        b"ct-pca-v1"
    );
    assert!(pcb.read("saves/Chrono Trigger (USA).srm").is_none());
    assert!(pcb.read("saves/Super_Metroid_US.srm").is_none());
    assert!(pcb.read("saves/Final Fantasy VI (USA).srm").is_none());

    let base = pcb
        .base_of("file:snes/Chrono_Trigger_US.srm")
        .await
        .unwrap();
    assert_eq!(
        (
            base.remote_save_id.as_str(),
            base.remote_version_id.as_str()
        ),
        ("s_ct", "v1")
    );
    let line = pcb.engine.save_status("ct_b").await.unwrap();
    assert_eq!(line.state, SaveLineState::Synced);
    assert_eq!(line.versions, 3);

    // PC B joga e fecha: after_close (PassScope::Rom) atualiza a MESMA linha s_ct
    // usando o filename da nuvem ("Chrono Trigger (USA).srm"), sem duplicar linha.
    pcb.write("saves/Chrono_Trigger_US.srm", b"ct-pcb-v2");
    let (saves_res, _) = pcb.engine.after_close(&pcb.alva, "ct_b").await;
    let close_report = saves_res.unwrap();
    assert_eq!((close_report.uploaded, close_report.downloaded), (1, 0));

    let pcb_posts = pcb.reqs("POST", SAVES).await;
    assert_eq!(pcb_posts.len(), 1);
    let pcb_body = &pcb_posts[0].body;
    assert_eq!(
        field(pcb_body, "filename").as_deref(),
        Some("Chrono Trigger (USA).srm")
    );
    assert_eq!(field(pcb_body, "file").as_deref(), Some("ct-pcb-v2"));
    // Ja tinha game_uuid e slug na linha remota: nao sobrescreve.
    assert_eq!(field(pcb_body, "game_uuid"), None);
    assert_eq!(field(pcb_body, "slug"), None);

    let updated_base = pcb
        .base_of("file:snes/Chrono_Trigger_US.srm")
        .await
        .unwrap();
    assert_eq!(
        (
            updated_base.remote_save_id.as_str(),
            updated_base.remote_version_id.as_str()
        ),
        ("s_ct", "v2")
    );
    let _ = listing;
}

#[tokio::test]
async fn prelaunch_resolve_and_restore_work_across_different_rom_filenames_by_crc32() {
    let _serial = SERIAL.lock().await;
    let pcb = rig("cross-crc-prelaunch").await;
    // Sem game_uuid local: casa exclusivamente pelo CRC32 de 8 hex.
    add_rom_full(
        &pcb,
        "ct_b",
        "Chrono_Trigger_US.sfc",
        "snes",
        "2D206BF7",
        None,
    )
    .await;
    mount_devices(
        &pcb.server,
        vec![device("dev1", "Sala"), device("dev2", "Notebook")],
    )
    .await;
    let listing = mount_listing(
        &pcb.server,
        vec![row_with_identity(
            "s_ct",
            "Chrono Trigger (USA).srm",
            "snes",
            b"from-pca-v1",
            "v1",
            Some("dev2"),
            None,
            Some("crc32:2d206bf7"),
        )],
    )
    .await;
    mount_content(&pcb.server, "s_ct", "v1", b"from-pca-v1").await;
    mount_content(&pcb.server, "s_ct", "v2", b"from-pca-v2").await;
    mount_upload(&pcb.server, "s_ct", "v3").await;

    pcb.set_playing(Playing::Loading);
    assert_eq!(
        pcb.engine.prelaunch(&pcb.alva, "ct_b").await,
        PrelaunchOutcome::Downloaded
    );
    assert_eq!(
        pcb.read("saves/Chrono_Trigger_US.srm").unwrap(),
        b"from-pca-v1"
    );

    // Conflito antes de abrir quando os dois lados mudam.
    pcb.write("saves/Chrono_Trigger_US.srm", b"pcb-local-edit");
    listing.set(vec![row_with_identity(
        "s_ct",
        "Chrono Trigger (USA).srm",
        "snes",
        b"from-pca-v2",
        "v2",
        Some("dev2"),
        None,
        Some("crc32:2d206bf7"),
    )]);
    assert_eq!(
        pcb.engine.prelaunch(&pcb.alva, "ct_b").await,
        PrelaunchOutcome::Conflict
    );

    // Resolve mantendo o local: sobe na mesma linha remota ("Chrono Trigger (USA).srm").
    pcb.set_playing(Playing::Idle);
    pcb.engine
        .resolve(&pcb.alva, "file:snes/Chrono_Trigger_US.srm", Keep::Local)
        .await
        .unwrap();
    let posts = pcb.reqs("POST", SAVES).await;
    assert_eq!(posts.len(), 1);
    assert_eq!(
        field(&posts[0].body, "filename").as_deref(),
        Some("Chrono Trigger (USA).srm")
    );

    // Historico e restore tambem encontram a linha s_ct mesmo com outro nome na nuvem.
    Mock::given(method("GET"))
        .and(path("/api/v1/saves/s_ct/versions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {
                "version_id": "v2",
                "content_hash": sha(b"from-pca-v2"),
                "size_bytes": 11,
                "server_created_at": "2026-11-13T10:05:00Z",
                "client_mtime": null,
                "last_seen_at": "2026-11-13T10:05:00Z",
                "source_client": "reemu",
                "origin_media": "rom",
                "device_token_id": "dev2"
            },
            {
                "version_id": "v1",
                "content_hash": sha(b"from-pca-v1"),
                "size_bytes": 11,
                "server_created_at": "2026-11-13T10:00:00Z",
                "client_mtime": null,
                "last_seen_at": "2026-11-13T10:00:00Z",
                "source_client": "reemu",
                "origin_media": "rom",
                "device_token_id": "dev2"
            }
        ])))
        .mount(&pcb.server)
        .await;

    let vers = pcb
        .engine
        .versions(&pcb.alva, "file:snes/Chrono_Trigger_US.srm")
        .await
        .unwrap();
    assert_eq!(vers.len(), 2);

    pcb.engine
        .restore(&pcb.alva, "file:snes/Chrono_Trigger_US.srm", "v1")
        .await
        .unwrap();
    assert_eq!(
        pcb.read("saves/Chrono_Trigger_US.srm").unwrap(),
        b"from-pca-v1"
    );
    let all_posts = pcb.reqs("POST", SAVES).await;
    assert_eq!(all_posts.len(), 2);
    assert_eq!(
        field(&all_posts[1].body, "filename").as_deref(),
        Some("Chrono Trigger (USA).srm")
    );
}

#[tokio::test]
async fn exact_stem_always_wins_over_cross_filename_fallback() {
    let _serial = SERIAL.lock().await;
    const CT_UUID: &str = "550e8400-e29b-41d4-a716-446655440000";
    let r = rig("exact-stem-wins").await;
    add_rom_full(
        &r,
        "ct_us",
        "Chrono Trigger (USA).sfc",
        "snes",
        "2D206BF7",
        Some(CT_UUID),
    )
    .await;
    add_rom_full(
        &r,
        "ct_jp",
        "Chrono_Trigger_JP.sfc",
        "snes",
        "12345678",
        Some(CT_UUID),
    )
    .await;
    mount_devices(&r.server, vec![device("dev1", "Sala")]).await;
    mount_files(
        &r.server,
        vec![row_with_identity(
            "s_ct",
            "Chrono Trigger (USA).srm",
            "snes",
            b"usa-only",
            "v1",
            None,
            Some(CT_UUID),
            Some("crc32:2d206bf7"),
        )],
    )
    .await;
    mount_content(&r.server, "s_ct", "v1", b"usa-only").await;

    let report = r.pass().await.unwrap();
    assert_eq!((report.uploaded, report.downloaded), (0, 1));
    assert_eq!(
        r.read("saves/Chrono Trigger (USA).srm").unwrap(),
        b"usa-only"
    );
    assert!(r.read("saves/Chrono_Trigger_JP.srm").is_none());
}
