//! Cliente Google Cast v2 sobre TLS (porta 8009).
//!
//! Conecta-se a um Chromecast descoberto via mDNS na LAN, faz o handshake
//! `tp.connection` / `tp.heartbeat`, lança o Custom Web Receiver do ReEmu (ou o
//! Default Media Receiver como fallback) e entrega a URL LAN + token da sessão.

use crate::cast_proto::{CastMessage, MAX_CAST_FRAME_BYTES};
use crate::config::GOOGLE_DEFAULT_MEDIA_RECEIVER_ID;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, Error as TlsError, SignatureScheme};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

const NS_CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
const NS_HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
const NS_RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
const NS_MEDIA: &str = "urn:x-cast:com.google.cast.media";
pub const NS_REEMU_CAST: &str = "urn:x-cast:com.reemu.cast";

const SENDER_ID: &str = "sender-reemu-0";
const RECEIVER_ID: &str = "receiver-0";

#[derive(Debug, Error)]
pub enum CastError {
    #[error("falha de conexão TCP com o Chromecast ({0}): {1}")]
    Connect(String, std::io::Error),
    #[error("falha no handshake TLS com o Chromecast: {0}")]
    Tls(String),
    #[error("falha de E/S no canal Cast v2: {0}")]
    Io(#[from] std::io::Error),
    #[error("quadro Cast inválido: {0}")]
    Proto(#[from] crate::cast_proto::CastProtoError),
    #[error("tempo esgotado aguardando resposta do Chromecast")]
    Timeout,
    #[error("o Chromecast rejeitou o lançamento do aplicativo: {0}")]
    LaunchRejected(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveCastSession {
    pub device_id: String,
    pub device_name: String,
    pub host: String,
    pub port: u16,
    pub app_id: String,
    pub session_id: Option<String>,
    pub transport_id: Option<String>,
}

/// Dispositivos Chromecast usam certificados auto-assinados emitidos pela CA
/// interna do dispositivo na LAN. Este verificador fica restrito ao socket
/// Cast v2 (`:8009`) na rede local.
#[derive(Debug)]
struct CastLanCertVerifier;

impl ServerCertVerifier for CastLanCertVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![
            SignatureScheme::RSA_PKCS1_SHA256,
            SignatureScheme::RSA_PKCS1_SHA384,
            SignatureScheme::RSA_PKCS1_SHA512,
            SignatureScheme::RSA_PSS_SHA256,
            SignatureScheme::RSA_PSS_SHA384,
            SignatureScheme::RSA_PSS_SHA512,
            SignatureScheme::ECDSA_NISTP256_SHA256,
            SignatureScheme::ECDSA_NISTP384_SHA384,
            SignatureScheme::ED25519,
        ]
    }
}

fn cast_tls_connector() -> Result<TlsConnector, CastError> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let cfg = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| CastError::Tls(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(CastLanCertVerifier))
        .with_no_client_auth();
    Ok(TlsConnector::from(Arc::new(cfg)))
}

async fn write_cast_msg<W: AsyncWriteExt + Unpin>(
    w: &mut W,
    msg: &CastMessage,
) -> Result<(), CastError> {
    w.write_all(&msg.encode_framed()).await?;
    w.flush().await?;
    Ok(())
}

async fn read_cast_msg<R: AsyncReadExt + Unpin>(r: &mut R) -> Result<CastMessage, CastError> {
    let mut hdr = [0u8; 4];
    r.read_exact(&mut hdr).await?;
    let len = u32::from_be_bytes(hdr) as usize;
    if len == 0 || len > MAX_CAST_FRAME_BYTES {
        return Err(CastError::Proto(
            crate::cast_proto::CastProtoError::InvalidFrameLen(len),
        ));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).await?;
    Ok(CastMessage::decode_protobuf(&body)?)
}

/// Inicia transmissão no Chromecast:
/// - Com Custom Receiver App ID configurado: lança o app e envia no namespace
///   `urn:x-cast:com.reemu.cast` a URL LAN, token e endpoints do ReEmu.
/// - Com Default Media Receiver (`CC1AD845`): carrega o stream LAN de vídeo
///   direto (`/stream/video.mjpg`) para espelhar a sessão na TV.
pub async fn launch_cast_session(
    device_id: &str,
    device_name: &str,
    host: &str,
    port: u16,
    app_id: &str,
    lan_base_url: &str,
    session_token: &str,
) -> Result<ActiveCastSession, CastError> {
    let addr = format!("{host}:{port}");
    let tcp = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(&addr))
        .await
        .map_err(|_| CastError::Timeout)?
        .map_err(|e| CastError::Connect(addr.clone(), e))?;
    let _ = tcp.set_nodelay(true);

    let connector = cast_tls_connector()?;
    let server_name = ServerName::try_from(host.to_owned())
        .or_else(|_| ServerName::try_from("chromecast.local".to_owned()))
        .map_err(|e| CastError::Tls(e.to_string()))?;

    let mut tls = tokio::time::timeout(Duration::from_secs(5), connector.connect(server_name, tcp))
        .await
        .map_err(|_| CastError::Timeout)?
        .map_err(|e| CastError::Tls(e.to_string()))?;

    // 1. Conecta ao receiver principal
    write_cast_msg(
        &mut tls,
        &CastMessage::utf8(
            SENDER_ID,
            RECEIVER_ID,
            NS_CONNECTION,
            r#"{"type":"CONNECT"}"#,
        ),
    )
    .await?;

    // 2. Lança o App ID
    let launch_payload = serde_json::json!({
        "type": "LAUNCH",
        "requestId": 1,
        "appId": app_id,
    })
    .to_string();
    write_cast_msg(
        &mut tls,
        &CastMessage::utf8(SENDER_ID, RECEIVER_ID, NS_RECEIVER, launch_payload),
    )
    .await?;

    // 3. Aguarda RECEIVER_STATUS com sessionId e transportId
    let mut session_id: Option<String> = None;
    let mut transport_id: Option<String> = None;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    while tokio::time::Instant::now() < deadline {
        let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
        let msg = match tokio::time::timeout(rem, read_cast_msg(&mut tls)).await {
            Ok(Ok(m)) => m,
            Ok(Err(e)) => return Err(e),
            Err(_) => break,
        };
        if msg.namespace == NS_HEARTBEAT {
            if msg.payload_str().is_some_and(|s| s.contains("PING")) {
                let _ = write_cast_msg(
                    &mut tls,
                    &CastMessage::utf8(SENDER_ID, RECEIVER_ID, NS_HEARTBEAT, r#"{"type":"PONG"}"#),
                )
                .await;
            }
            continue;
        }
        if msg.namespace == NS_RECEIVER {
            if let Some(txt) = msg.payload_str() {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(txt) {
                    if val.get("type").and_then(|t| t.as_str()) == Some("LAUNCH_ERROR") {
                        let reason = val
                            .get("reason")
                            .and_then(|r| r.as_str())
                            .unwrap_or("erro desconhecido");
                        return Err(CastError::LaunchRejected(reason.to_owned()));
                    }
                    if let Some(apps) = val
                        .pointer("/status/applications")
                        .and_then(|a| a.as_array())
                    {
                        for app in apps {
                            if app.get("appId").and_then(|a| a.as_str()) == Some(app_id) {
                                session_id = app
                                    .get("sessionId")
                                    .and_then(|s| s.as_str())
                                    .map(ToOwned::to_owned);
                                transport_id = app
                                    .get("transportId")
                                    .and_then(|s| s.as_str())
                                    .map(ToOwned::to_owned);
                            }
                        }
                    }
                }
            }
            if transport_id.is_some() {
                break;
            }
        }
    }

    // 4. Conecta no transportId do app lançado e envia bootstrap do ReEmu
    if let Some(tid) = transport_id.as_deref() {
        let _ = write_cast_msg(
            &mut tls,
            &CastMessage::utf8(SENDER_ID, tid, NS_CONNECTION, r#"{"type":"CONNECT"}"#),
        )
        .await;

        if app_id != GOOGLE_DEFAULT_MEDIA_RECEIVER_ID {
            let bootstrap = serde_json::json!({
                "type": "REEMU_INIT",
                "lanBaseUrl": lan_base_url,
                "token": session_token,
                "tvUrl": format!("{lan_base_url}/tv?token={session_token}"),
                "wsMediaUrl": format!("{}/ws/media?token={session_token}", lan_base_url.replacen("http", "ws", 1)),
                "wsInputUrl": format!("{}/ws/input?token={session_token}", lan_base_url.replacen("http", "ws", 1)),
            })
            .to_string();
            let _ = write_cast_msg(
                &mut tls,
                &CastMessage::utf8(SENDER_ID, tid, NS_REEMU_CAST, bootstrap),
            )
            .await;
        } else {
            let media_load = serde_json::json!({
                "type": "LOAD",
                "requestId": 2,
                "autoplay": true,
                "media": {
                    "contentId": format!("{lan_base_url}/stream/video.mjpg?token={session_token}"),
                    "streamType": "LIVE",
                    "contentType": "multipart/x-mixed-replace;boundary=reemuframe",
                    "metadata": {
                        "metadataType": 0,
                        "title": "ReEmu Live"
                    }
                }
            })
            .to_string();
            let _ = write_cast_msg(
                &mut tls,
                &CastMessage::utf8(SENDER_ID, tid, NS_MEDIA, media_load),
            )
            .await;
        }
    }

    Ok(ActiveCastSession {
        device_id: device_id.to_owned(),
        device_name: device_name.to_owned(),
        host: host.to_owned(),
        port,
        app_id: app_id.to_owned(),
        session_id,
        transport_id,
    })
}

/// Encerra a sessão ativa no Chromecast via `STOP`.
pub async fn stop_cast_session(session: &ActiveCastSession) -> Result<(), CastError> {
    let addr = format!("{}:{}", session.host, session.port);
    let tcp = tokio::time::timeout(Duration::from_secs(4), TcpStream::connect(&addr))
        .await
        .map_err(|_| CastError::Timeout)?
        .map_err(|e| CastError::Connect(addr, e))?;
    let connector = cast_tls_connector()?;
    let server_name = ServerName::try_from(session.host.clone())
        .or_else(|_| ServerName::try_from("chromecast.local".to_owned()))
        .map_err(|e| CastError::Tls(e.to_string()))?;
    let mut tls = tokio::time::timeout(Duration::from_secs(4), connector.connect(server_name, tcp))
        .await
        .map_err(|_| CastError::Timeout)?
        .map_err(|e| CastError::Tls(e.to_string()))?;

    write_cast_msg(
        &mut tls,
        &CastMessage::utf8(
            SENDER_ID,
            RECEIVER_ID,
            NS_CONNECTION,
            r#"{"type":"CONNECT"}"#,
        ),
    )
    .await?;

    let stop_payload = if let Some(sid) = &session.session_id {
        serde_json::json!({ "type": "STOP", "requestId": 3, "sessionId": sid }).to_string()
    } else {
        serde_json::json!({ "type": "STOP", "requestId": 3 }).to_string()
    };
    write_cast_msg(
        &mut tls,
        &CastMessage::utf8(SENDER_ID, RECEIVER_ID, NS_RECEIVER, stop_payload),
    )
    .await?;
    Ok(())
}
