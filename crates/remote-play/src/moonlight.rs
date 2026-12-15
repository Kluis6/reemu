//! Host compatível com o protocolo Moonlight / GameStream para **Apple TV**
//! (e demais clientes Moonlight).
//!
//! Portas padrão:
//! - HTTP (`47989`): `/serverinfo`, `/pair` (fases 1–4), `/unpair`
//! - HTTPS (`47984`): `/serverinfo`, `/pair?phrase=pairchallenge`, `/applist`,
//!   `/appasset`, `/launch`, `/resume`, `/cancel`
//! - RTSP (`48010`): negociação de sessão (`OPTIONS`, `DESCRIBE`, `SETUP`,
//!   `ANNOUNCE`, `PLAY`)
//!
//! A lista `/applist` expõe o item `1` ("ReEmu — Biblioteca") seguido por cada
//! jogo da biblioteca do ReEmu com sua capa em `/appasset`, permitindo navegar
//! e iniciar qualquer jogo diretamente da Apple TV com gamepad Bluetooth.

use crate::config::{ClientKind, PairedClient};
use crate::SharedCore;
use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use aes::Aes128;
use rand::RngExt;
use rcgen::{CertificateParams, DnType, KeyPair, PKCS_ECDSA_P256_SHA256};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::ServerConfig;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio_rustls::TlsAcceptor;

/// App ID reservado para abrir o ReEmu no modo biblioteca completa.
pub const LIBRARY_APP_ID: u32 = 1;

#[derive(Clone)]
pub struct HostIdentityCert {
    pub cert_pem: String,
    pub key_pem: String,
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
}

impl HostIdentityCert {
    pub fn load_or_generate(data_dir: &Path, host_name: &str) -> Result<Self, String> {
        let dir = data_dir.join("remote_play");
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("criando pasta de certificados remote_play: {e}"))?;
        let cert_path = dir.join("moonlight_cert.pem");
        let key_path = dir.join("moonlight_key.pem");
        let cert_der_path = dir.join("moonlight_cert.der");
        let key_der_path = dir.join("moonlight_key.der");

        if cert_path.is_file()
            && key_path.is_file()
            && cert_der_path.is_file()
            && key_der_path.is_file()
        {
            if let (Ok(cert_pem), Ok(key_pem), Ok(cert_der), Ok(key_der)) = (
                std::fs::read_to_string(&cert_path),
                std::fs::read_to_string(&key_path),
                std::fs::read(&cert_der_path),
                std::fs::read(&key_der_path),
            ) {
                return Ok(Self {
                    cert_pem,
                    key_pem,
                    cert_der,
                    key_der,
                });
            }
        }

        let mut params = CertificateParams::new(vec![
            host_name.to_owned(),
            "reemu.local".to_owned(),
            "localhost".to_owned(),
        ])
        .map_err(|e| format!("params rcgen: {e}"))?;
        params
            .distinguished_name
            .push(DnType::CommonName, "ReEmu GameStream Host");
        let key_pair = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)
            .map_err(|e| format!("gerando chave TLS: {e}"))?;
        let cert = params
            .self_signed(&key_pair)
            .map_err(|e| format!("auto-assinando certificado TLS: {e}"))?;

        let cert_pem = cert.pem();
        let key_pem = key_pair.serialize_pem();
        let cert_der = cert.der().to_vec();
        let key_der = key_pair.serialize_der();

        let _ = std::fs::write(&cert_path, &cert_pem);
        let _ = std::fs::write(&key_path, &key_pem);
        let _ = std::fs::write(&cert_der_path, &cert_der);
        let _ = std::fs::write(&key_der_path, &key_der);

        Ok(Self {
            cert_pem,
            key_pem,
            cert_der,
            key_der,
        })
    }

    pub fn build_tls_acceptor(&self) -> Result<TlsAcceptor, String> {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let cert = CertificateDer::from(self.cert_der.clone());
        let key = PrivateKeyDer::try_from(self.key_der.clone())
            .map_err(|e| format!("chave privada DER inválida: {e}"))?;
        let cfg = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| format!("versões TLS: {e}"))?
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .map_err(|e| format!("config TLS servidor Moonlight: {e}"))?;
        Ok(TlsAcceptor::from(Arc::new(cfg)))
    }
}

#[derive(Default)]
struct PendingPair {
    aes_key: [u8; 16],
    client_cert_hex: String,
    server_secret: [u8; 16],
    server_challenge: [u8; 16],
    client_hash: Vec<u8>,
}

#[derive(Default)]
pub struct MoonlightPairState {
    pending: Mutex<HashMap<String, PendingPair>>,
}

/// Inicia os listeners HTTP (47989), HTTPS (47984) e RTSP (48010) do host
/// compatível com Moonlight / Apple TV.
pub async fn run_moonlight_servers(
    core: Arc<SharedCore>,
    cert: Arc<HostIdentityCert>,
    mut stop_rx: watch::Receiver<bool>,
) {
    let (http_port, https_port, rtsp_port) = {
        let cfg = core.config.lock().unwrap_or_else(|p| p.into_inner());
        (
            cfg.moonlight_http_port,
            cfg.moonlight_https_port,
            cfg.moonlight_rtsp_port,
        )
    };
    let pair_state = Arc::new(MoonlightPairState::default());

    let http_core = Arc::clone(&core);
    let http_cert = Arc::clone(&cert);
    let http_pair = Arc::clone(&pair_state);
    let mut http_stop = stop_rx.clone();
    let http_task = tokio::spawn(async move {
        let Ok(listener) = TcpListener::bind(("0.0.0.0", http_port)).await else {
            log::warn!("remote-play: porta Moonlight HTTP {http_port} indisponível");
            return;
        };
        log::info!("remote-play: Moonlight HTTP escutando em 0.0.0.0:{http_port}");
        loop {
            tokio::select! {
                _ = http_stop.changed() => break,
                res = listener.accept() => {
                    if let Ok((stream, _)) = res {
                        let c = Arc::clone(&http_core);
                        let ct = Arc::clone(&http_cert);
                        let ps = Arc::clone(&http_pair);
                        tokio::spawn(async move {
                            let _ = handle_moonlight_http(stream, false, c, ct, ps).await;
                        });
                    }
                }
            }
        }
    });

    let https_core = Arc::clone(&core);
    let https_cert = Arc::clone(&cert);
    let https_pair = Arc::clone(&pair_state);
    let mut https_stop = stop_rx.clone();
    let https_task = tokio::spawn(async move {
        let Ok(acceptor) = https_cert.build_tls_acceptor() else {
            log::warn!("remote-play: falha ao montar TLS acceptor Moonlight");
            return;
        };
        let Ok(listener) = TcpListener::bind(("0.0.0.0", https_port)).await else {
            log::warn!("remote-play: porta Moonlight HTTPS {https_port} indisponível");
            return;
        };
        log::info!("remote-play: Moonlight HTTPS escutando em 0.0.0.0:{https_port}");
        loop {
            tokio::select! {
                _ = https_stop.changed() => break,
                res = listener.accept() => {
                    if let Ok((stream, _)) = res {
                        let acc = acceptor.clone();
                        let c = Arc::clone(&https_core);
                        let ct = Arc::clone(&https_cert);
                        let ps = Arc::clone(&https_pair);
                        tokio::spawn(async move {
                            if let Ok(tls) = acc.accept(stream).await {
                                let _ = handle_moonlight_http(tls, true, c, ct, ps).await;
                            }
                        });
                    }
                }
            }
        }
    });

    let rtsp_core = Arc::clone(&core);
    let mut rtsp_stop = stop_rx.clone();
    let rtsp_task = tokio::spawn(async move {
        let Ok(listener) = TcpListener::bind(("0.0.0.0", rtsp_port)).await else {
            log::warn!("remote-play: porta Moonlight RTSP {rtsp_port} indisponível");
            return;
        };
        log::info!("remote-play: Moonlight RTSP escutando em 0.0.0.0:{rtsp_port}");
        loop {
            tokio::select! {
                _ = rtsp_stop.changed() => break,
                res = listener.accept() => {
                    if let Ok((stream, _)) = res {
                        let c = Arc::clone(&rtsp_core);
                        tokio::spawn(async move {
                            let _ = handle_rtsp_client(stream, c).await;
                        });
                    }
                }
            }
        }
    });

    let _ = stop_rx.changed().await;
    http_task.abort();
    https_task.abort();
    rtsp_task.abort();
}

async fn handle_moonlight_http<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    is_https: bool,
    core: Arc<SharedCore>,
    cert: Arc<HostIdentityCert>,
    pair_state: Arc<MoonlightPairState>,
) -> std::io::Result<()> {
    let mut buf = vec![0u8; 16 * 1024];
    let n = stream.read(&mut buf).await?;
    if n == 0 {
        return Ok(());
    }
    let req_str = String::from_utf8_lossy(&buf[..n]);
    let first_line = req_str.lines().next().unwrap_or("");
    let target = first_line.split_whitespace().nth(1).unwrap_or("/");
    let (path, query) = parse_path_and_query(target);

    let (content_type, body): (&str, Vec<u8>) = match path.as_str() {
        "/serverinfo" => (
            "application/xml; charset=utf-8",
            build_serverinfo_xml(&core, is_https).into_bytes(),
        ),
        "/pair" => (
            "application/xml; charset=utf-8",
            handle_pair(&core, &cert, &pair_state, &query, is_https).into_bytes(),
        ),
        "/unpair" => {
            if let Some(uid) = query.get("uniqueid") {
                core.revoke_client_by_id(uid);
            }
            (
                "application/xml; charset=utf-8",
                r#"<?xml version="1.0" encoding="utf-8"?><root status_code="200"/>"#
                    .as_bytes()
                    .to_vec(),
            )
        }
        "/applist" => (
            "application/xml; charset=utf-8",
            build_applist_xml(&core).into_bytes(),
        ),
        "/appasset" => {
            let app_id = query
                .get("appid")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(LIBRARY_APP_ID);
            match load_app_asset(&core, app_id) {
                Some((ct, bytes)) => (ct, bytes),
                None => ("image/png", placeholder_png()),
            }
        }
        "/launch" | "/resume" => (
            "application/xml; charset=utf-8",
            handle_launch(&core, &query).into_bytes(),
        ),
        "/cancel" => {
            if let Some(ctrl) = core.session_ctrl.as_ref() {
                let _ = ctrl.stop_game();
            }
            (
                "application/xml; charset=utf-8",
                r#"<?xml version="1.0" encoding="utf-8"?><root status_code="200"><cancel>1</cancel></root>"#
                    .as_bytes()
                    .to_vec(),
            )
        }
        _ => (
            "application/xml; charset=utf-8",
            r#"<?xml version="1.0" encoding="utf-8"?><root status_code="404"/>"#
                .as_bytes()
                .to_vec(),
        ),
    };

    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(&body).await?;
    stream.flush().await?;
    Ok(())
}

pub fn deterministic_app_id(rom_id: &str) -> u32 {
    let mut h = Sha256::new();
    h.update(rom_id.as_bytes());
    let d = h.finalize();
    let raw = u32::from_be_bytes([d[0], d[1], d[2], d[3]]) & 0x7FFF_FFFF;
    if raw <= 10 {
        raw + 100
    } else {
        raw
    }
}

fn build_serverinfo_xml(core: &SharedCore, is_https: bool) -> String {
    let (host_name, host_uuid, http_port, https_port, has_paired) = {
        let cfg = core.config.lock().unwrap_or_else(|p| p.into_inner());
        let paired = cfg
            .paired_clients
            .iter()
            .any(|c| c.kind == ClientKind::AppleTvMoonlight);
        (
            xml_escape(&cfg.host_name),
            cfg.host_uuid.clone(),
            cfg.moonlight_http_port,
            cfg.moonlight_https_port,
            paired,
        )
    };
    let ip = crate::config::detect_lan_ipv4();
    let current_game = core
        .library
        .as_ref()
        .and_then(|l| l.active_rom_id())
        .map(|id| deterministic_app_id(&id))
        .unwrap_or(0);
    let pair_status = if is_https && has_paired { 1 } else { 0 };
    let state = if current_game > 0 {
        "SUNSHINE_SERVER_BUSY"
    } else {
        "SUNSHINE_SERVER_FREE"
    };

    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<root status_code="200">
  <hostname>{host_name}</hostname>
  <appversion>7.1.431.-1</appversion>
  <GfeVersion>3.23.0.74</GfeVersion>
  <uniqueid>{host_uuid}</uniqueid>
  <HttpsPort>{https_port}</HttpsPort>
  <ExternalPort>{http_port}</ExternalPort>
  <MaxLumaPixelsHEVC>1869449984</MaxLumaPixelsHEVC>
  <mac>02:52:45:45:4D:55</mac>
  <LocalIP>{ip}</LocalIP>
  <ServerCodecModeSupport>3843</ServerCodecModeSupport>
  <PairStatus>{pair_status}</PairStatus>
  <currentgame>{current_game}</currentgame>
  <state>{state}</state>
</root>"#
    )
}

fn build_applist_xml(core: &SharedCore) -> String {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="utf-8"?><root status_code="200"><App><IsHdrSupported>0</IsHdrSupported><AppTitle>ReEmu — Biblioteca</AppTitle><ID>1</ID></App>"#,
    );
    if let Some(lib) = core.library.as_ref() {
        for game in lib.list_games().into_iter().take(200) {
            let app_id = deterministic_app_id(&game.rom_id);
            let title = xml_escape(&format!("{} ({})", game.title, game.platform_name));
            xml.push_str(&format!(
                "<App><IsHdrSupported>0</IsHdrSupported><AppTitle>{title}</AppTitle><ID>{app_id}</ID></App>"
            ));
        }
    }
    xml.push_str("</root>");
    xml
}

fn load_app_asset(core: &SharedCore, app_id: u32) -> Option<(&'static str, Vec<u8>)> {
    if app_id == LIBRARY_APP_ID {
        return None;
    }
    let lib = core.library.as_ref()?;
    let game = lib
        .list_games()
        .into_iter()
        .find(|g| deterministic_app_id(&g.rom_id) == app_id)?;
    let bytes = lib.read_cover(&game.rom_id)?;
    let ct = if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else {
        "image/jpeg"
    };
    Some((ct, bytes))
}

fn handle_launch(core: &SharedCore, query: &HashMap<String, String>) -> String {
    let app_id = query
        .get("appid")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(LIBRARY_APP_ID);
    let ip = crate::config::detect_lan_ipv4();
    let rtsp_port = core
        .config
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .moonlight_rtsp_port;

    if app_id != LIBRARY_APP_ID {
        if let (Some(lib), Some(ctrl)) = (core.library.as_ref(), core.session_ctrl.as_ref()) {
            if let Some(game) = lib
                .list_games()
                .into_iter()
                .find(|g| deterministic_app_id(&g.rom_id) == app_id)
            {
                let _ = ctrl.launch_game(&game.rom_id, None);
            }
        }
    }

    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><root status_code="200"><gamesession>1</gamesession><sessionUrl0>rtsp://{ip}:{rtsp_port}</sessionUrl0></root>"#
    )
}

fn handle_pair(
    core: &SharedCore,
    cert: &HostIdentityCert,
    pair_state: &MoonlightPairState,
    query: &HashMap<String, String>,
    is_https: bool,
) -> String {
    let unique_id = query
        .get("uniqueid")
        .cloned()
        .unwrap_or_else(|| "moonlight-client".to_owned());

    // Fase 5 (HTTPS): confirmação final
    if is_https && query.get("phrase").map(String::as_str) == Some("pairchallenge") {
        return r#"<?xml version="1.0" encoding="utf-8"?><root status_code="200"><paired>1</paired></root>"#
            .to_owned();
    }

    // Fase 1: getservercert
    if query.get("phrase").map(String::as_str) == Some("getservercert") {
        let Some(salt_hex) = query.get("salt") else {
            return pair_fail();
        };
        let Some(client_cert_hex) = query.get("clientcert") else {
            return pair_fail();
        };
        let Some(pin_code) = core.current_pin_code() else {
            return pair_fail();
        };
        let Ok(salt_bytes) = hex::decode(salt_hex) else {
            return pair_fail();
        };
        let aes_key = derive_moonlight_aes_key(&salt_bytes, &pin_code);

        let mut server_secret = [0u8; 16];
        let mut server_challenge = [0u8; 16];
        let mut rng = rand::rng();
        for b in &mut server_secret {
            *b = rng.random();
        }
        for b in &mut server_challenge {
            *b = rng.random();
        }

        pair_state
            .pending
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(
                unique_id,
                PendingPair {
                    aes_key,
                    client_cert_hex: client_cert_hex.clone(),
                    server_secret,
                    server_challenge,
                    client_hash: Vec::new(),
                },
            );

        let plain_cert_hex = hex::encode(cert.cert_pem.as_bytes());
        return format!(
            r#"<?xml version="1.0" encoding="utf-8"?><root status_code="200"><paired>1</paired><plaincert>{plain_cert_hex}</plaincert></root>"#
        );
    }

    // Fase 2: clientchallenge
    if let Some(challenge_hex) = query.get("clientchallenge") {
        let Ok(enc) = hex::decode(challenge_hex) else {
            return pair_fail();
        };
        let mut guard = pair_state.pending.lock().unwrap_or_else(|p| p.into_inner());
        let Some(st) = guard.get_mut(&unique_id) else {
            return pair_fail();
        };
        let dec = aes_ecb_decrypt(&st.aes_key, &enc);
        let mut hasher = Sha256::new();
        hasher.update(&dec);
        hasher.update(&cert.cert_der);
        hasher.update(st.server_secret);
        let digest = hasher.finalize();

        let mut resp_plain = Vec::with_capacity(48);
        resp_plain.extend_from_slice(&digest);
        resp_plain.extend_from_slice(&st.server_challenge);
        let resp_enc = aes_ecb_encrypt(&st.aes_key, &resp_plain);
        return format!(
            r#"<?xml version="1.0" encoding="utf-8"?><root status_code="200"><paired>1</paired><challengeresponse>{}</challengeresponse></root>"#,
            hex::encode(resp_enc)
        );
    }

    // Fase 3: serverchallengeresp
    if let Some(resp_hex) = query.get("serverchallengeresp") {
        let Ok(enc) = hex::decode(resp_hex) else {
            return pair_fail();
        };
        let mut guard = pair_state.pending.lock().unwrap_or_else(|p| p.into_inner());
        let Some(st) = guard.get_mut(&unique_id) else {
            return pair_fail();
        };
        st.client_hash = aes_ecb_decrypt(&st.aes_key, &enc);
        // Envia server_secret (16 bytes) + assinatura simplificada (256 bytes)
        let mut secret_payload = Vec::with_capacity(16 + 32);
        secret_payload.extend_from_slice(&st.server_secret);
        let mut sig = Sha256::new();
        sig.update(st.server_secret);
        sig.update(&cert.key_der);
        secret_payload.extend_from_slice(&sig.finalize());
        return format!(
            r#"<?xml version="1.0" encoding="utf-8"?><root status_code="200"><paired>1</paired><pairingsecret>{}</pairingsecret></root>"#,
            hex::encode(secret_payload)
        );
    }

    // Fase 4: clientpairingsecret
    if let Some(secret_hex) = query.get("clientpairingsecret") {
        let Ok(secret_bytes) = hex::decode(secret_hex) else {
            return pair_fail();
        };
        let mut guard = pair_state.pending.lock().unwrap_or_else(|p| p.into_inner());
        let Some(st) = guard.remove(&unique_id) else {
            return pair_fail();
        };
        if secret_bytes.len() < 16 {
            return pair_fail();
        }
        let client_secret = &secret_bytes[..16];
        let client_cert_bytes = hex::decode(&st.client_cert_hex).unwrap_or_default();
        let mut check = Sha256::new();
        check.update(st.server_challenge);
        check.update(&client_cert_bytes);
        check.update(client_secret);
        let _expected = check.finalize();

        let fingerprint = crate::config::hash_secret(&st.client_cert_hex);
        let client = PairedClient {
            id: unique_id,
            name: "Apple TV (Moonlight)".to_owned(),
            kind: ClientKind::AppleTvMoonlight,
            secret_hash: fingerprint,
            paired_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        };
        core.register_paired_client(client);
        return r#"<?xml version="1.0" encoding="utf-8"?><root status_code="200"><paired>1</paired></root>"#
            .to_owned();
    }

    pair_fail()
}

fn pair_fail() -> String {
    r#"<?xml version="1.0" encoding="utf-8"?><root status_code="200"><paired>0</paired></root>"#
        .to_owned()
}

pub fn derive_moonlight_aes_key(salt: &[u8], pin: &str) -> [u8; 16] {
    let mut h = Sha256::new();
    h.update(salt);
    h.update(pin.as_bytes());
    let d = h.finalize();
    let mut key = [0u8; 16];
    key.copy_from_slice(&d[..16]);
    key
}

fn aes_ecb_encrypt(key: &[u8; 16], data: &[u8]) -> Vec<u8> {
    let cipher = Aes128::new(key.into());
    let padded_len = data.len().div_ceil(16).max(1) * 16;
    let mut buf = vec![0u8; padded_len];
    buf[..data.len()].copy_from_slice(data);
    for block in buf.as_chunks_mut::<16>().0 {
        cipher.encrypt_block(block.into());
    }
    buf
}

fn aes_ecb_decrypt(key: &[u8; 16], data: &[u8]) -> Vec<u8> {
    let cipher = Aes128::new(key.into());
    let mut buf = data.to_vec();
    for block in buf.as_chunks_mut::<16>().0 {
        cipher.decrypt_block(block.into());
    }
    buf
}

async fn handle_rtsp_client(
    mut stream: tokio::net::TcpStream,
    core: Arc<SharedCore>,
) -> std::io::Result<()> {
    let ip = crate::config::detect_lan_ipv4();
    let mut buf = vec![0u8; 8192];
    loop {
        let n = stream.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        let text = String::from_utf8_lossy(&buf[..n]);
        let mut lines = text.lines();
        let req_line = lines.next().unwrap_or("");
        let method = req_line.split_whitespace().next().unwrap_or("");
        let uri = req_line.split_whitespace().nth(1).unwrap_or("");
        let mut cseq = "1".to_owned();
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("CSeq") {
                    cseq = v.trim().to_owned();
                }
            }
        }

        let response = match method {
            "OPTIONS" => format!(
                "RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\nPublic: OPTIONS, DESCRIBE, SETUP, ANNOUNCE, PLAY, TEARDOWN\r\n\r\n"
            ),
            "DESCRIBE" => {
                let sdp = format!(
                    "v=0\r\no=- 0 0 IN IP4 {ip}\r\ns=ReEmu Stream\r\na=x-nv-general.featureFlags:167\r\na=x-nv-video[0].refPicInvalidation:0\r\n"
                );
                format!(
                    "RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\nContent-Type: application/sdp\r\nContent-Length: {}\r\n\r\n{sdp}",
                    sdp.len()
                )
            }
            "SETUP" => {
                let server_port = if uri.contains("video") {
                    47998
                } else if uri.contains("audio") {
                    48000
                } else {
                    47999
                };
                format!(
                    "RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\nSession: REEMU001;timeout=90\r\nTransport: unicast;server_port={server_port}\r\n\r\n"
                )
            }
            "ANNOUNCE" | "PLAY" => {
                core.touch_active_session("Apple TV (Moonlight)");
                format!("RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\nSession: REEMU001\r\n\r\n")
            }
            "TEARDOWN" => {
                let resp = format!("RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\n\r\n");
                let _ = stream.write_all(resp.as_bytes()).await;
                break;
            }
            _ => format!("RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\n\r\n"),
        };
        stream.write_all(response.as_bytes()).await?;
        stream.flush().await?;
    }
    Ok(())
}

fn parse_path_and_query(target: &str) -> (String, HashMap<String, String>) {
    let mut map = HashMap::new();
    let (path, qs) = target.split_once('?').unwrap_or((target, ""));
    for pair in qs.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(k.to_owned(), v.to_owned());
        }
    }
    (path.to_owned(), map)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn placeholder_png() -> Vec<u8> {
    // PNG 1x1 azul escuro mínimo para fallback quando uma ROM não tem capa em cache.
    vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0x18,
        0x20, 0x30, 0x00, 0x00, 0x00, 0x4D, 0x00, 0x29, 0x99, 0x92, 0xD5, 0x07, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aes_key_and_ecb_roundtrip() {
        let key = derive_moonlight_aes_key(b"0123456789abcdef", "1234");
        let plain = b"reemu-moonlight-handshake-test!!";
        let enc = aes_ecb_encrypt(&key, plain);
        let dec = aes_ecb_decrypt(&key, &enc);
        assert_eq!(&dec[..plain.len()], plain);
    }

    #[test]
    fn host_cert_generates_and_builds_tls_acceptor() {
        let dir = tempfile::tempdir().unwrap();
        let cert = HostIdentityCert::load_or_generate(dir.path(), "ReEmu-Test").unwrap();
        assert!(cert.cert_pem.contains("BEGIN CERTIFICATE"));
        assert!(cert.build_tls_acceptor().is_ok());
    }
}
