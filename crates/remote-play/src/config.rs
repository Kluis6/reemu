//! Configuração persistida, pareamento por PIN e identidade do host na LAN.

use rand::RngExt;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const DEFAULT_LAN_PORT: u16 = 47990;
pub const DEFAULT_MOONLIGHT_HTTP_PORT: u16 = 47989;
pub const DEFAULT_MOONLIGHT_HTTPS_PORT: u16 = 47984;
pub const DEFAULT_MOONLIGHT_RTSP_PORT: u16 = 48010;
/// App ID do Default Media Receiver do Google Cast (fallback quando o usuário
/// ainda não configurou um Custom Web Receiver App ID próprio).
pub const GOOGLE_DEFAULT_MEDIA_RECEIVER_ID: &str = "CC1AD845";
pub const PIN_TTL_SECS: u64 = 180;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientKind {
    Chromecast,
    GoogleTv,
    WebosTv,
    AppleTvMoonlight,
    WifiGamepad,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum InputMode {
    /// Controles no PC, na TV (Bluetooth) e via Wi-Fi funcionam simultaneamente.
    #[default]
    Hybrid,
    /// Apenas controles conectados localmente no PC.
    PcOnly,
    /// Apenas controles remotos vindos da TV ou Wi-Fi.
    RemoteOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VideoResolution {
    #[default]
    P720,
    P1080,
}

impl VideoResolution {
    pub fn max_dimensions(self) -> (u32, u32) {
        match self {
            Self::P720 => (1280, 720),
            Self::P1080 => (1920, 1080),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EncoderPreference {
    #[default]
    Auto,
    Nvenc,
    Amf,
    Qsv,
    Vaapi,
    Software,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairedClient {
    pub id: String,
    pub name: String,
    pub kind: ClientKind,
    /// Token bearer (clientes web/TV/gamepad) ou fingerprint SHA-256 do cert
    /// do cliente (Moonlight / Apple TV).
    pub secret_hash: String,
    pub paired_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePlayConfig {
    pub enabled: bool,
    pub host_name: String,
    pub host_uuid: String,
    pub lan_port: u16,
    pub moonlight_enabled: bool,
    pub moonlight_http_port: u16,
    pub moonlight_https_port: u16,
    pub moonlight_rtsp_port: u16,
    pub chromecast_enabled: bool,
    /// App ID de Custom Web Receiver registrado na Google Cast Developer Console.
    /// Quando vazio, o ReEmu usa o Default Media Receiver (`CC1AD845`) para
    /// mídia direta ou orienta o acesso direto via `/tv` no Google TV.
    pub cast_app_id: String,
    pub input_mode: InputMode,
    #[serde(default)]
    pub reserve_pc_player1: bool,
    #[serde(default)]
    pub gamepad_port_overrides: BTreeMap<String, usize>,
    pub resolution: VideoResolution,
    pub target_fps: u32,
    pub bitrate_kbps: u32,
    pub jpeg_quality: u8,
    pub encoder: EncoderPreference,
    pub paired_clients: Vec<PairedClient>,
}

impl Default for RemotePlayConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host_name: default_host_name(),
            host_uuid: uuid::Uuid::new_v4().to_string(),
            lan_port: DEFAULT_LAN_PORT,
            moonlight_enabled: true,
            moonlight_http_port: DEFAULT_MOONLIGHT_HTTP_PORT,
            moonlight_https_port: DEFAULT_MOONLIGHT_HTTPS_PORT,
            moonlight_rtsp_port: DEFAULT_MOONLIGHT_RTSP_PORT,
            chromecast_enabled: true,
            cast_app_id: String::new(),
            input_mode: InputMode::Hybrid,
            reserve_pc_player1: false,
            gamepad_port_overrides: BTreeMap::new(),
            resolution: VideoResolution::P720,
            target_fps: 60,
            bitrate_kbps: 12_000,
            jpeg_quality: 76,
            encoder: EncoderPreference::Auto,
            paired_clients: Vec::new(),
        }
    }
}

impl RemotePlayConfig {
    pub fn config_path(data_dir: &Path) -> PathBuf {
        data_dir.join("remote_play.json")
    }

    pub fn load(data_dir: &Path) -> Self {
        let path = Self::config_path(data_dir);
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        let mut cfg: Self = serde_json::from_str(&raw).unwrap_or_default();
        if cfg.host_uuid.trim().is_empty() {
            cfg.host_uuid = uuid::Uuid::new_v4().to_string();
        }
        if cfg.host_name.trim().is_empty() {
            cfg.host_name = default_host_name();
        }
        cfg.target_fps = cfg.target_fps.clamp(24, 60);
        cfg.bitrate_kbps = cfg.bitrate_kbps.clamp(2_000, 60_000);
        cfg.jpeg_quality = cfg.jpeg_quality.clamp(40, 95);
        cfg.gamepad_port_overrides
            .retain(|k, port| !k.trim().is_empty() && *port < 4);
        cfg
    }

    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(data_dir)
            .map_err(|e| format!("criando pasta de remote_play: {e}"))?;
        let path = Self::config_path(data_dir);
        let tmp = data_dir.join("remote_play.json.tmp");
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|e| format!("serializando remote_play.json: {e}"))?;
        std::fs::write(&tmp, bytes).map_err(|e| format!("gravando remote_play.json.tmp: {e}"))?;
        std::fs::rename(&tmp, &path).map_err(|e| format!("salvando remote_play.json: {e}"))?;
        Ok(())
    }

    pub fn effective_cast_app_id(&self) -> &str {
        let trimmed = self.cast_app_id.trim();
        if trimmed.is_empty() {
            GOOGLE_DEFAULT_MEDIA_RECEIVER_ID
        } else {
            trimmed
        }
    }

    pub fn has_custom_cast_app(&self) -> bool {
        let trimmed = self.cast_app_id.trim();
        !trimmed.is_empty() && trimmed != GOOGLE_DEFAULT_MEDIA_RECEIVER_ID
    }
}

#[derive(Debug, Clone)]
pub struct ActivePin {
    pub code: String,
    pub expires_at: Instant,
    pub failed_attempts: u8,
}

impl ActivePin {
    pub fn generate() -> Self {
        let mut rng = rand::rng();
        let value: u32 = rng.random_range(0..10_000);
        Self {
            code: format!("{value:04}"),
            expires_at: Instant::now() + Duration::from_secs(PIN_TTL_SECS),
            failed_attempts: 0,
        }
    }

    pub fn remaining_secs(&self) -> u64 {
        self.expires_at
            .saturating_duration_since(Instant::now())
            .as_secs()
    }

    pub fn is_valid(&self, candidate: &str) -> bool {
        self.remaining_secs() > 0 && self.code == candidate.trim()
    }
}

pub fn hash_secret(secret: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(secret.as_bytes());
    hex::encode(h.finalize())
}

pub fn generate_token() -> String {
    let mut bytes = [0u8; 24];
    let mut rng = rand::rng();
    for b in &mut bytes {
        *b = rng.random();
    }
    hex::encode(bytes)
}

pub fn default_host_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .map(|h| format!("ReEmu ({h})"))
        .unwrap_or_else(|| "ReEmu PC".to_owned())
}

/// Detecta o IPv4 principal da rede local sem enviar nenhum pacote pela rede
/// (apenas resolve a rota de saída do SO via `connect` UDP).
pub fn detect_lan_ipv4() -> Ipv4Addr {
    let probes = ["192.168.1.1:80", "10.0.0.1:80", "8.8.8.8:80"];
    for target in probes {
        if let Ok(sock) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) {
            if sock.connect(target).is_ok() {
                if let Ok(addr) = sock.local_addr() {
                    if let IpAddr::V4(v4) = addr.ip() {
                        if !v4.is_loopback() && !v4.is_unspecified() {
                            return v4;
                        }
                    }
                }
            }
        }
    }
    Ipv4Addr::LOCALHOST
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_generation_and_validation() {
        let pin = ActivePin::generate();
        assert_eq!(pin.code.len(), 4);
        assert!(pin.code.chars().all(|c| c.is_ascii_digit()));
        assert!(pin.is_valid(&pin.code));
        assert!(!pin.is_valid("99999"));
        assert!(pin.remaining_secs() > 0);
    }

    #[test]
    fn config_roundtrip_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = RemotePlayConfig {
            enabled: true,
            host_name: "Sala ReEmu".to_owned(),
            cast_app_id: "ABCDEF12".to_owned(),
            ..RemotePlayConfig::default()
        };
        cfg.save(dir.path()).unwrap();

        let loaded = RemotePlayConfig::load(dir.path());
        assert!(loaded.enabled);
        assert_eq!(loaded.host_name, "Sala ReEmu");
        assert_eq!(loaded.effective_cast_app_id(), "ABCDEF12");
        assert!(loaded.has_custom_cast_app());
    }
}
