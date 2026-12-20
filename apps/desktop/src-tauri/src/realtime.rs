//! Comunicação em tempo real do Alvanista no ReEmu:
//! - Stream SSE autenticado (`GET /api/partner/v1/realtime/stream`) com
//!   reconexão automática com espera crescente; parado, não gasta CPU;
//! - Notificações gerais (`/api/partner/v1/notifications*`, escopo
//!   `notifications`) no sino lateral e nos toasts;
//! - Chat direto (`/api/partner/v1/chat/*`, escopo `chat`): conversas,
//!   envio, leitura e exclusão de mensagens, indicador de digitação e quem
//!   está online entre os Gamers conectados.
//!
//! O stream não conta como presença: quem diz se a pessoa está online é o
//! `POST /presence` (`crate::presence`). Todo id que chega aqui é um AlvaID.

use crate::alvanista::client::ClientError;
use crate::alvanista::{config, open_in_browser, Alvanista};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;

pub const REALTIME_STATE_EVENT: &str = "alvanista-realtime-state";
pub const REALTIME_PUSH_EVENT: &str = "alvanista-realtime-event";

const PREFS_FILE: &str = "alvanista_realtime_prefs.json";
const SSE_IDLE_TIMEOUT: Duration = Duration::from_secs(65);
const MAX_SSE_BUFFER_BYTES: usize = 256 * 1024;
const BACKOFF_STEPS_SECS: [u64; 5] = [2, 5, 15, 30, 60];

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimePrefsFile {
    #[serde(default = "default_true")]
    pub toasts_enabled: bool,
    #[serde(default = "default_true")]
    pub toasts_in_game: bool,
}

impl Default for RealtimePrefsFile {
    fn default() -> Self {
        Self {
            toasts_enabled: true,
            toasts_in_game: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimePrefsDto {
    pub toasts_enabled: bool,
    pub toasts_in_game: bool,
}

impl From<&RealtimePrefsFile> for RealtimePrefsDto {
    fn from(p: &RealtimePrefsFile) -> Self {
        Self {
            toasts_enabled: p.toasts_enabled,
            toasts_in_game: p.toasts_in_game,
        }
    }
}

fn read_prefs_file(data_dir: &Path) -> RealtimePrefsFile {
    std::fs::read(data_dir.join(PREFS_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice::<RealtimePrefsFile>(&b).ok())
        .unwrap_or_default()
}

fn write_prefs_file(data_dir: &Path, prefs: &RealtimePrefsFile) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(prefs).map_err(|e| e.to_string())?;
    std::fs::write(data_dir.join(PREFS_FILE), bytes).map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Default)]
struct LiveCounters {
    stream_connected: bool,
    self_id: Option<String>,
    unread_notifications: i64,
    unread_messages: i64,
    online_friend_ids: HashSet<String>,
}

pub struct RealtimeState {
    data_dir: PathBuf,
    prefs: Mutex<RealtimePrefsFile>,
    live: Mutex<LiveCounters>,
    /// Idioma da interface (`pt`, `en`, `es`): o servidor escreve os títulos
    /// das notificações nele. `None` = o idioma da conta no Alvanista.
    lang: Mutex<Option<String>>,
    wake: Notify,
    worker_started: AtomicBool,
}

impl RealtimeState {
    pub fn new(data_dir: PathBuf) -> Self {
        let prefs = read_prefs_file(&data_dir);
        Self {
            data_dir,
            prefs: Mutex::new(prefs),
            live: Mutex::new(LiveCounters::default()),
            lang: Mutex::new(None),
            wake: Notify::new(),
            worker_started: AtomicBool::new(false),
        }
    }

    /// Acorda o worker. `notify_one` guarda o aviso se ninguém estiver
    /// esperando naquele instante (ex.: no meio da conexão); com
    /// `notify_waiters` ele se perdia e o worker dormia até o próximo.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// Guarda o idioma; devolve `true` se mudou.
    fn set_lang(&self, raw: &str) -> bool {
        let next = normalize_lang(raw);
        let mut guard = self.lang.lock().unwrap_or_else(|p| p.into_inner());
        if *guard == next {
            return false;
        }
        *guard = next;
        true
    }

    fn lang(&self) -> Option<String> {
        self.lang.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn snapshot(&self) -> RealtimeStateSnapshotDto {
        let prefs = self.prefs.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let live = self.live.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let mut online_friend_ids: Vec<String> = live.online_friend_ids.into_iter().collect();
        online_friend_ids.sort();
        RealtimeStateSnapshotDto {
            stream_connected: live.stream_connected,
            self_id: live.self_id,
            unread_notifications: live.unread_notifications.max(0),
            unread_messages: live.unread_messages.max(0),
            online_friend_ids,
            prefs: RealtimePrefsDto::from(&prefs),
        }
    }

    pub fn set_prefs(
        &self,
        toasts_enabled: Option<bool>,
        toasts_in_game: Option<bool>,
    ) -> Result<RealtimePrefsDto, String> {
        let mut guard = self.prefs.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(v) = toasts_enabled {
            guard.toasts_enabled = v;
        }
        if let Some(v) = toasts_in_game {
            guard.toasts_in_game = v;
        }
        write_prefs_file(&self.data_dir, &guard)?;
        Ok(RealtimePrefsDto::from(&*guard))
    }

    fn reset_disconnected(&self, clear_counts: bool) {
        let mut live = self.live.lock().unwrap_or_else(|p| p.into_inner());
        live.stream_connected = false;
        if clear_counts {
            live.self_id = None;
            live.unread_notifications = 0;
            live.unread_messages = 0;
            live.online_friend_ids.clear();
        }
    }

    fn apply_frame(&self, frame: &PartnerSseFrame) -> Option<RealtimeEventDto> {
        match frame.event_type.as_str() {
            "init" => {
                let parsed: InitWire = serde_json::from_value(frame.data.clone()).ok()?;
                let mut live = self.live.lock().unwrap_or_else(|p| p.into_inner());
                live.stream_connected = true;
                if !parsed.self_id.trim().is_empty() {
                    live.self_id = Some(parsed.self_id);
                }
                live.unread_notifications = parsed.unread_notifications.max(0);
                live.unread_messages = parsed.unread_messages.max(0);
                live.online_friend_ids = parsed
                    .online_friend_ids
                    .into_iter()
                    .filter(|s| s.starts_with("alva_"))
                    .collect();
                None
            }
            "notification" => {
                let wire: PartnerNotificationWire =
                    serde_json::from_value(frame.data.clone()).ok()?;
                let dto: PartnerNotificationDto = wire.into();
                if !dto.is_read {
                    let mut live = self.live.lock().unwrap_or_else(|p| p.into_inner());
                    live.unread_notifications = live.unread_notifications.saturating_add(1);
                }
                Some(RealtimeEventDto {
                    event_type: "notification".into(),
                    notification: Some(dto),
                    ..Default::default()
                })
            }
            "new_message" => {
                let wire: PartnerMessageWire = serde_json::from_value(frame.data.clone()).ok()?;
                let dto: PartnerMessageDto = wire.into();
                {
                    let mut live = self.live.lock().unwrap_or_else(|p| p.into_inner());
                    let sent_by_me = live.self_id.as_deref() == Some(dto.sender_id.as_str());
                    if !sent_by_me && !dto.is_read && !dto.deleted {
                        live.unread_messages = live.unread_messages.saturating_add(1);
                    }
                }
                Some(RealtimeEventDto {
                    event_type: "new_message".into(),
                    message: Some(dto),
                    ..Default::default()
                })
            }
            "delete_message" => {
                let parsed: DeleteMessageWire = serde_json::from_value(frame.data.clone()).ok()?;
                Some(RealtimeEventDto {
                    event_type: "delete_message".into(),
                    delete_message: Some(DeleteMessageEventDto {
                        message_id: parsed.message_id,
                        deleted_by: parsed.deleted_by,
                        sender_id: parsed.sender_id,
                        recipient_id: parsed.recipient_id,
                    }),
                    ..Default::default()
                })
            }
            "message_read" => {
                // Leitura feita pela própria conta (outra aba, outro aparelho)
                // não diz quantas eram: a tela recarrega as conversas e o
                // contador volta certo de `unread_total`.
                let parsed: MessageReadWire = serde_json::from_value(frame.data.clone()).ok()?;
                Some(RealtimeEventDto {
                    event_type: "message_read".into(),
                    message_read: Some(MessageReadEventDto {
                        reader_id: parsed.reader_id,
                        thread_with: parsed.thread_with,
                    }),
                    ..Default::default()
                })
            }
            "typing" => {
                let parsed: TypingWire = serde_json::from_value(frame.data.clone()).ok()?;
                Some(RealtimeEventDto {
                    event_type: "typing".into(),
                    typing: Some(TypingEventDto {
                        user_id: parsed.user_id,
                        username: parsed.username,
                    }),
                    ..Default::default()
                })
            }
            "presence_online" => {
                let parsed: PresenceUserWire = serde_json::from_value(frame.data.clone()).ok()?;
                if !parsed.user_id.starts_with("alva_") {
                    return None;
                }
                {
                    let mut live = self.live.lock().unwrap_or_else(|p| p.into_inner());
                    live.online_friend_ids.insert(parsed.user_id.clone());
                }
                Some(RealtimeEventDto {
                    event_type: "presence_online".into(),
                    presence_user_id: Some(parsed.user_id),
                    ..Default::default()
                })
            }
            "presence_offline" => {
                let parsed: PresenceUserWire = serde_json::from_value(frame.data.clone()).ok()?;
                if !parsed.user_id.starts_with("alva_") {
                    return None;
                }
                {
                    let mut live = self.live.lock().unwrap_or_else(|p| p.into_inner());
                    live.online_friend_ids.remove(&parsed.user_id);
                }
                Some(RealtimeEventDto {
                    event_type: "presence_offline".into(),
                    presence_user_id: Some(parsed.user_id),
                    ..Default::default()
                })
            }
            // O servidor descartou eventos porque o app ficou para trás: a
            // interface relê as listas e os contadores.
            "resync" => Some(RealtimeEventDto {
                event_type: "resync".into(),
                ..Default::default()
            }),
            "friend_event" => {
                let kind = frame
                    .data
                    .get("kind")
                    .and_then(|v| v.as_str())
                    .unwrap_or("friend_updated")
                    .to_owned();
                Some(RealtimeEventDto {
                    event_type: "friend_event".into(),
                    friend_event_kind: Some(kind),
                    ..Default::default()
                })
            }
            _ => None,
        }
    }
}

// --- Parser incremental de Server-Sent Events (SSE) ------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct PartnerSseFrame {
    pub event_type: String,
    pub data: serde_json::Value,
}

#[derive(Deserialize)]
struct RawEnvelope {
    #[serde(rename = "type")]
    event_type: String,
    #[serde(default)]
    data: serde_json::Value,
}

#[derive(Default)]
pub struct SseParser {
    buf: Vec<u8>,
    data_lines: Vec<String>,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_chunk(&mut self, chunk: &[u8]) -> Vec<PartnerSseFrame> {
        if self.buf.len().saturating_add(chunk.len()) > MAX_SSE_BUFFER_BYTES {
            self.buf.clear();
            self.data_lines.clear();
            return Vec::new();
        }
        self.buf.extend_from_slice(chunk);

        let mut out = Vec::new();
        while let Some(nl_pos) = self.buf.iter().position(|&b| b == b'\n') {
            let mut line_bytes: Vec<u8> = self.buf.drain(..=nl_pos).collect();
            if line_bytes.last() == Some(&b'\n') {
                line_bytes.pop();
            }
            if line_bytes.last() == Some(&b'\r') {
                line_bytes.pop();
            }
            let line = String::from_utf8_lossy(&line_bytes);

            if line.is_empty() {
                if !self.data_lines.is_empty() {
                    let joined = self.data_lines.join("\n");
                    self.data_lines.clear();
                    if let Ok(env) = serde_json::from_str::<RawEnvelope>(&joined) {
                        out.push(PartnerSseFrame {
                            event_type: env.event_type,
                            data: env.data,
                        });
                    }
                }
                continue;
            }

            if line.starts_with(':') {
                continue;
            }

            if let Some(rest) = line.strip_prefix("data:") {
                let payload = rest.strip_prefix(' ').unwrap_or(rest);
                self.data_lines.push(payload.to_owned());
            }
        }
        out
    }
}

// --- DTOs para o frontend React --------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimeStateSnapshotDto {
    pub stream_connected: bool,
    pub self_id: Option<String>,
    pub unread_notifications: i64,
    pub unread_messages: i64,
    pub online_friend_ids: Vec<String>,
    pub prefs: RealtimePrefsDto,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerNotificationDto {
    pub id: String,
    /// Tipo do evento no Alvanista (`social.comment`, `social.like`…).
    pub kind: String,
    /// Frase pronta, no idioma pedido (ex.: "kess comentou no seu post.").
    pub title: String,
    /// Trecho do conteúdo (o comentário, a mensagem); pode vir vazio.
    pub body: String,
    pub actor_id: Option<String>,
    pub actor_username: Option<String>,
    pub actor_avatar_url: Option<String>,
    /// Arte do aviso (badge, conquista), só `https`.
    pub image_url: Option<String>,
    /// Onde a notificação abre no site; sempre do domínio do Alvanista.
    pub web_url: Option<String>,
    pub is_read: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerNotificationsPageDto {
    pub items: Vec<PartnerNotificationDto>,
    pub total: i64,
    pub unread: i64,
    pub page: u32,
    pub page_size: u32,
}

/// A mensagem que uma resposta cita. `body` vem com até 160 caracteres, em
/// uma linha e sem as imagens (`has_image` diz que havia); `sender_id` vem
/// vazio quando o autor foi removido; `deleted` vem com `body` vazio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerQuoteDto {
    pub id: i64,
    pub sender_id: String,
    pub body: String,
    pub has_image: bool,
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerMessageDto {
    pub id: i64,
    pub message_id: String,
    pub sender_id: String,
    pub sender_username: Option<String>,
    pub sender_avatar_url: Option<String>,
    pub recipient_id: String,
    pub body: String,
    pub is_read: bool,
    pub is_system: bool,
    pub deleted: bool,
    pub created_at: String,
    /// So a linha de uma ligacao de voz (`kind: "voice_call"`) traz isto; o
    /// servidor nao manda o de nenhuma outra mensagem de sistema.
    #[serde(default)]
    pub metadata: Option<serde_json::Value>,
    /// So a mensagem que responde a outra traz isto; a ultima mensagem da
    /// lista de conversas nunca traz.
    #[serde(default)]
    pub reply_to: Option<PartnerQuoteDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerConversationDto {
    pub other_id: String,
    pub other_username: String,
    pub other_avatar_url: Option<String>,
    pub online: bool,
    pub unread_count: i64,
    pub last_message: Option<PartnerMessageDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerConversationsPageDto {
    pub items: Vec<PartnerConversationDto>,
    pub total: i64,
    pub unread_total: i64,
    pub page: u32,
    pub page_size: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerChatThreadDto {
    pub other_id: String,
    pub other_username: String,
    pub other_avatar_url: Option<String>,
    pub online: bool,
    pub is_friend: bool,
    pub items: Vec<PartnerMessageDto>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteMessageEventDto {
    pub message_id: i64,
    pub deleted_by: String,
    pub sender_id: String,
    pub recipient_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageReadEventDto {
    pub reader_id: String,
    pub thread_with: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypingEventDto {
    pub user_id: String,
    pub username: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimeEventDto {
    pub event_type: String,
    pub notification: Option<PartnerNotificationDto>,
    pub message: Option<PartnerMessageDto>,
    pub delete_message: Option<DeleteMessageEventDto>,
    pub message_read: Option<MessageReadEventDto>,
    pub typing: Option<TypingEventDto>,
    pub presence_user_id: Option<String>,
    pub friend_event_kind: Option<String>,
}

// --- Wire structs do backend Alvanista (`/api/partner/v1/*`) ---------------

#[derive(Deserialize)]
struct InitWire {
    #[serde(default)]
    self_id: String,
    #[serde(default)]
    unread_notifications: i64,
    #[serde(default)]
    unread_messages: i64,
    #[serde(default)]
    online_friend_ids: Vec<String>,
}

#[derive(Deserialize)]
struct PartnerNotificationWire {
    id: String,
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    actor_id: Option<String>,
    #[serde(default)]
    actor_username: Option<String>,
    #[serde(default)]
    actor_avatar_url: Option<String>,
    #[serde(default)]
    image_url: Option<String>,
    #[serde(default)]
    web_url: Option<String>,
    #[serde(default)]
    is_read: bool,
    #[serde(default)]
    created_at: String,
}

impl From<PartnerNotificationWire> for PartnerNotificationDto {
    fn from(w: PartnerNotificationWire) -> Self {
        Self {
            id: w.id,
            kind: w.kind,
            title: w.title,
            body: w.body,
            actor_id: w.actor_id.filter(|s| !s.is_empty()),
            actor_username: w.actor_username.filter(|s| !s.is_empty()),
            actor_avatar_url: w.actor_avatar_url.filter(|s| !s.is_empty()),
            image_url: w.image_url.filter(|s| s.starts_with("https://")),
            web_url: w.web_url.filter(|s| !s.is_empty()),
            is_read: w.is_read,
            created_at: w.created_at,
        }
    }
}

#[derive(Deserialize)]
struct NotificationsPageWire {
    #[serde(default)]
    items: Vec<PartnerNotificationWire>,
    #[serde(default)]
    total: i64,
    #[serde(default)]
    unread: i64,
    #[serde(default)]
    page: u32,
    #[serde(default)]
    page_size: u32,
}

#[derive(Deserialize)]
struct PartnerMessageWire {
    id: i64,
    #[serde(default)]
    message_id: String,
    #[serde(default)]
    sender_id: String,
    #[serde(default)]
    sender_username: Option<String>,
    #[serde(default)]
    sender_avatar_url: Option<String>,
    #[serde(default)]
    recipient_id: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    is_read: bool,
    #[serde(default)]
    is_system: bool,
    #[serde(default)]
    deleted: bool,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    metadata: Option<serde_json::Value>,
    /// Lido solto (`Value`): uma citacao malformada some, mas a mensagem que
    /// a carrega chega do mesmo jeito.
    #[serde(default)]
    reply_to: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct PartnerQuoteWire {
    id: i64,
    #[serde(default)]
    sender_id: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    has_image: bool,
    #[serde(default)]
    deleted: bool,
}

impl From<PartnerQuoteWire> for PartnerQuoteDto {
    fn from(w: PartnerQuoteWire) -> Self {
        // Uma citacao apagada nunca mostra texto, mesmo que o servidor mande.
        let gone = w.deleted;
        Self {
            id: w.id,
            sender_id: w.sender_id,
            body: if gone { String::new() } else { w.body },
            has_image: !gone && w.has_image,
            deleted: gone,
        }
    }
}

impl From<PartnerMessageWire> for PartnerMessageDto {
    fn from(w: PartnerMessageWire) -> Self {
        Self {
            id: w.id,
            message_id: w.message_id,
            sender_id: w.sender_id,
            sender_username: w.sender_username.filter(|s| !s.is_empty()),
            sender_avatar_url: w.sender_avatar_url.filter(|s| !s.is_empty()),
            recipient_id: w.recipient_id,
            body: w.body,
            is_read: w.is_read,
            is_system: w.is_system,
            deleted: w.deleted,
            created_at: w.created_at,
            metadata: w.metadata.filter(|m| !m.is_null()),
            reply_to: w
                .reply_to
                .and_then(|v| serde_json::from_value::<PartnerQuoteWire>(v).ok())
                .map(Into::into),
        }
    }
}

#[derive(Deserialize)]
struct PartnerConversationWire {
    other_id: String,
    #[serde(default)]
    other_username: String,
    #[serde(default)]
    other_avatar_url: Option<String>,
    #[serde(default)]
    online: bool,
    #[serde(default)]
    unread_count: i64,
    #[serde(default)]
    last_message: Option<PartnerMessageWire>,
}

#[derive(Deserialize)]
struct ConversationsPageWire {
    #[serde(default)]
    items: Vec<PartnerConversationWire>,
    #[serde(default)]
    total: i64,
    #[serde(default)]
    unread_total: i64,
    #[serde(default)]
    page: u32,
    #[serde(default)]
    page_size: u32,
}

#[derive(Deserialize)]
struct ChatThreadWire {
    other_id: String,
    #[serde(default)]
    other_username: String,
    #[serde(default)]
    other_avatar_url: Option<String>,
    #[serde(default)]
    online: bool,
    #[serde(default)]
    is_friend: bool,
    #[serde(default)]
    items: Vec<PartnerMessageWire>,
    #[serde(default)]
    total: i64,
    #[serde(default)]
    page: u32,
    #[serde(default)]
    page_size: u32,
}

#[derive(Deserialize)]
struct DeleteMessageWire {
    message_id: i64,
    #[serde(default)]
    deleted_by: String,
    #[serde(default)]
    sender_id: String,
    #[serde(default)]
    recipient_id: String,
}

#[derive(Deserialize)]
struct MessageReadWire {
    #[serde(default)]
    reader_id: String,
    #[serde(default)]
    thread_with: String,
}

#[derive(Deserialize)]
struct TypingWire {
    #[serde(default)]
    user_id: String,
    #[serde(default)]
    username: String,
}

#[derive(Deserialize)]
struct PresenceUserWire {
    #[serde(default)]
    user_id: String,
}

// --- Helpers de erro e validação -------------------------------------------

/// `pt-BR` → `pt`, `en-US` → `en`. Só letras, até 8: o valor vai numa query.
fn normalize_lang(raw: &str) -> Option<String> {
    let base = raw.trim().split(['-', '_']).next().unwrap_or_default();
    if base.is_empty() || base.len() > 8 || !base.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    Some(base.to_ascii_lowercase())
}

fn stream_path(lang: Option<&str>) -> String {
    match lang {
        Some(l) => format!("/api/partner/v1/realtime/stream?lang={l}"),
        None => "/api/partner/v1/realtime/stream".to_owned(),
    }
}

fn is_valid_alva_id(raw: &str) -> bool {
    let s = raw.trim();
    let Some(rest) = s.strip_prefix("alva_") else {
        return false;
    };
    !rest.is_empty()
        && rest.len() <= 80
        && rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub(crate) fn map_client_error(err: ClientError) -> String {
    match err {
        ClientError::AuthEnded => "no_account".to_owned(),
        ClientError::Transient(_) => "offline".to_owned(),
        ClientError::Rejected(code) => {
            if code == "insufficient_scope" {
                "needs_consent".to_owned()
            } else {
                code
            }
        }
    }
}

pub(crate) fn map_non_success(status: u16, body: &serde_json::Value) -> String {
    // O servidor manda `error` como texto (formato antigo) ou como objeto
    // `{ "code": ... }` (formato da partida em rede).
    let error = body.get("error");
    let code = error
        .and_then(|v| v.as_str())
        .or_else(|| error.and_then(|v| v.get("code")).and_then(|v| v.as_str()))
        .unwrap_or_default();
    match (status, code) {
        (401, _) => "no_account".into(),
        (403, "insufficient_scope") => "needs_consent".into(),
        (403, "not_friends") => "not_friends".into(),
        (422, "invitee_busy") => "invitee_busy".into(),
        (409, "already_invited") => "already_invited".into(),
        (409, "invalid_state") => "invalid_state".into(),
        (410, "expired") => "expired".into(),
        (503, "netplay_unavailable") => "netplay_unavailable".into(),
        (
            403,
            "not_friend" | "account_muted" | "email_not_verified" | "not_host" | "not_member"
            | "blocked",
        )
        | (404, "party_not_found" | "member_not_found" | "game_not_found") => code.to_owned(),
        (404, "voice_disabled")
        | (409, "busy" | "not_ringing")
        | (403, "not_participant")
        | (503, "voice_paused") => code.to_owned(),
        (403, _) => "forbidden".into(),
        (404, "netplay_not_found") => "netplay_not_found".into(),
        (404, _) => "not_found".into(),
        (429, "report_limit_reached") => code.to_owned(),
        (429, _) => "rate_limited".into(),
        _ if !code.is_empty() => code.to_owned(),
        _ => "failed".into(),
    }
}

fn has_realtime_scope_for(st: &crate::alvanista::AlvanistaStatus) -> bool {
    st.connected
        && !st.ended
        && st.scopes.iter().any(|s| {
            s == config::SCOPE_NOTIFICATIONS
                || s == config::SCOPE_CHAT
                || s == config::SCOPE_NETPLAY
                || s == config::SCOPE_LIVE
                || s == config::SCOPE_VOICE
        })
}

async fn has_realtime_scope(alva: &Alvanista) -> bool {
    if !alva.has_session().await {
        return false;
    }
    has_realtime_scope_for(&alva.cached_status().await)
}

fn emit_state<R: tauri::Runtime>(app: &AppHandle<R>) {
    if let Some(rt) = app.try_state::<Arc<RealtimeState>>() {
        let _ = app.emit(REALTIME_STATE_EVENT, rt.snapshot());
    }
}

// --- Loop SSE resiliente em segundo plano ----------------------------------

pub fn notify_auth_changed(app: &AppHandle) {
    if let Some(rt) = app.try_state::<Arc<RealtimeState>>() {
        rt.wake();
    }
}

pub fn spawn_on_start(app: AppHandle) {
    let Some(rt) = app.try_state::<Arc<RealtimeState>>() else {
        return;
    };
    if rt.worker_started.swap(true, Ordering::SeqCst) {
        rt.wake();
        return;
    }
    let rt_clone = Arc::clone(&rt);
    tauri::async_runtime::spawn(async move {
        run_sse_worker(app, rt_clone).await;
    });
}

async fn run_sse_worker(app: AppHandle, rt: Arc<RealtimeState>) {
    let mut backoff_idx: usize = 0;

    loop {
        let Some(alva) = app.try_state::<Alvanista>() else {
            return;
        };

        if !has_realtime_scope(&alva).await {
            let has_sess = alva.has_session().await;
            rt.reset_disconnected(!has_sess);
            emit_state(&app);
            rt.wake.notified().await;
            backoff_idx = 0;
            continue;
        }

        match alva.partner_sse(&stream_path(rt.lang().as_deref())).await {
            Ok(mut resp) => {
                backoff_idx = 0;
                {
                    let mut live = rt.live.lock().unwrap_or_else(|p| p.into_inner());
                    live.stream_connected = true;
                }
                emit_state(&app);

                let mut parser = SseParser::new();
                loop {
                    tokio::select! {
                        _ = rt.wake.notified() => {
                            // Mudanca de sessao/escopos ou pedido explicito de reconexao.
                            break;
                        }
                        chunk_res = tokio::time::timeout(SSE_IDLE_TIMEOUT, resp.chunk()) => {
                            match chunk_res {
                                Ok(Ok(Some(bytes))) => {
                                    for frame in parser.push_chunk(&bytes) {
                                        if frame.event_type.starts_with("netplay_") {
                                            if let Some(np) =
                                                app.try_state::<crate::netplay::NetplayState>()
                                            {
                                                np.on_frame(&app, &frame).await;
                                            }
                                        }
                                        if frame.event_type.starts_with("party_") {
                                            if let Some(ps) =
                                                app.try_state::<crate::parties::PartiesState>()
                                            {
                                                ps.on_frame(&app, &frame).await;
                                            }
                                        }
                                        if frame.event_type == "live_seats"
                                            || frame.event_type.starts_with("live_seat_")
                                        {
                                            crate::live_seats::dispatch_sse_frame(&app, &frame)
                                                .await;
                                        }
                                        if frame.event_type.starts_with("voice_call_") {
                                            if let Some(vs) =
                                                app.try_state::<Arc<crate::voice::VoiceState>>()
                                            {
                                                vs.on_frame(&frame).await;
                                            }
                                        }
                                        if frame.event_type == "init" && alva.has_scope(config::SCOPE_VOICE).await {
                                            // Reabrir o stream (queda, troca de rede): olha de novo se ha toque.
                                            if let Some(vs) =
                                                app.try_state::<Arc<crate::voice::VoiceState>>()
                                            {
                                                let vs = Arc::clone(&vs);
                                                tauri::async_runtime::spawn(async move {
                                                    vs.probe().await;
                                                });
                                            }
                                        }
                                        let maybe_ev = rt.apply_frame(&frame);
                                        emit_state(&app);
                                        if let Some(ev) = maybe_ev {
                                            let _ = app.emit(REALTIME_PUSH_EVENT, &ev);
                                        }
                                    }
                                }
                                Ok(Ok(None)) | Ok(Err(_)) | Err(_) => {
                                    break;
                                }
                            }
                        }
                    }
                }

                rt.reset_disconnected(false);
                emit_state(&app);
            }
            Err(ClientError::AuthEnded) => {
                if let Some(vs) = app.try_state::<Arc<crate::voice::VoiceState>>() {
                    let vs = Arc::clone(&vs);
                    tauri::async_runtime::spawn(async move { vs.on_account_ended().await });
                }
                rt.reset_disconnected(true);
                emit_state(&app);
                rt.wake.notified().await;
                backoff_idx = 0;
                continue;
            }
            Err(ClientError::Rejected(_)) => {
                rt.reset_disconnected(false);
                emit_state(&app);
                rt.wake.notified().await;
                backoff_idx = 0;
                continue;
            }
            Err(ClientError::Transient(_)) => {
                rt.reset_disconnected(false);
                emit_state(&app);
            }
        }

        let wait_secs = BACKOFF_STEPS_SECS[backoff_idx.min(BACKOFF_STEPS_SECS.len() - 1)];
        backoff_idx = (backoff_idx + 1).min(BACKOFF_STEPS_SECS.len() - 1);
        tokio::select! {
            _ = rt.wake.notified() => {
                backoff_idx = 0;
            }
            _ = tokio::time::sleep(Duration::from_secs(wait_secs)) => {}
        }
    }
}

// --- Logica compartilhada REST (testavel sem AppHandle<Wry>) ---------------

async fn fetch_notifications_core(
    rt: &RealtimeState,
    alva: &Alvanista,
    page: u32,
    page_size: u32,
    unread_only: bool,
    category: Option<&str>,
) -> Result<PartnerNotificationsPageDto, String> {
    let p = page.max(1);
    let ps = page_size.clamp(1, 50);
    let query = {
        let mut qs = url::form_urlencoded::Serializer::new(String::new());
        qs.append_pair("page", &p.to_string());
        qs.append_pair("page_size", &ps.to_string());
        if unread_only {
            qs.append_pair("unread_only", "true");
        }
        if let Some(cat) = category.map(str::trim).filter(|s| !s.is_empty()) {
            qs.append_pair("category", cat);
        }
        if let Some(lang) = rt.lang() {
            qs.append_pair("lang", &lang);
        }
        qs.finish()
    };
    let path = format!("/api/partner/v1/notifications?{query}");
    let (status, val) = alva
        .partner_json(reqwest::Method::GET, &path, None)
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    let parsed: NotificationsPageWire =
        serde_json::from_value(val).map_err(|_| "failed".to_owned())?;
    {
        let mut live = rt.live.lock().unwrap_or_else(|p| p.into_inner());
        live.unread_notifications = parsed.unread.max(0);
    }
    Ok(PartnerNotificationsPageDto {
        items: parsed.items.into_iter().map(Into::into).collect(),
        total: parsed.total,
        unread: parsed.unread,
        page: parsed.page.max(p),
        page_size: parsed.page_size.max(ps),
    })
}

async fn mark_notification_read_core(
    rt: &RealtimeState,
    alva: &Alvanista,
    notification_id: &str,
) -> Result<(), String> {
    let clean = notification_id.trim();
    if clean.is_empty() || clean.len() > 80 || clean.contains('/') {
        return Err("invalid_request".into());
    }
    let path = format!("/api/partner/v1/notifications/{clean}/read");
    let (status, val) = alva
        .partner_json(reqwest::Method::POST, &path, None)
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    {
        let mut live = rt.live.lock().unwrap_or_else(|p| p.into_inner());
        live.unread_notifications = (live.unread_notifications - 1).max(0);
    }
    Ok(())
}

async fn mark_all_notifications_read_core(
    rt: &RealtimeState,
    alva: &Alvanista,
) -> Result<i64, String> {
    let (status, val) = alva
        .partner_json(
            reqwest::Method::POST,
            "/api/partner/v1/notifications/read-all",
            None,
        )
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    let updated = val.get("updated").and_then(|v| v.as_i64()).unwrap_or(0);
    {
        let mut live = rt.live.lock().unwrap_or_else(|p| p.into_inner());
        live.unread_notifications = 0;
    }
    Ok(updated)
}

async fn fetch_conversations_core(
    rt: &RealtimeState,
    alva: &Alvanista,
    page: u32,
    page_size: u32,
) -> Result<PartnerConversationsPageDto, String> {
    let p = page.max(1);
    let ps = page_size.clamp(1, 50);
    let path = format!("/api/partner/v1/chat/conversations?page={p}&page_size={ps}");
    let (status, val) = alva
        .partner_json(reqwest::Method::GET, &path, None)
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    let parsed: ConversationsPageWire =
        serde_json::from_value(val).map_err(|_| "failed".to_owned())?;
    {
        let mut live = rt.live.lock().unwrap_or_else(|p| p.into_inner());
        live.unread_messages = parsed.unread_total.max(0);
        for c in &parsed.items {
            if c.online && is_valid_alva_id(&c.other_id) {
                live.online_friend_ids.insert(c.other_id.clone());
            }
        }
    }
    Ok(PartnerConversationsPageDto {
        items: parsed
            .items
            .into_iter()
            .map(|c| PartnerConversationDto {
                other_id: c.other_id,
                other_username: c.other_username,
                other_avatar_url: c.other_avatar_url.filter(|s| !s.is_empty()),
                online: c.online,
                unread_count: c.unread_count.max(0),
                last_message: c.last_message.map(Into::into),
            })
            .collect(),
        total: parsed.total,
        unread_total: parsed.unread_total.max(0),
        page: parsed.page.max(p),
        page_size: parsed.page_size.max(ps),
    })
}

async fn fetch_chat_thread_core(
    alva: &Alvanista,
    alva_id: &str,
    page: u32,
    page_size: u32,
) -> Result<PartnerChatThreadDto, String> {
    let clean = alva_id.trim();
    if !is_valid_alva_id(clean) {
        return Err("invalid_request".into());
    }
    let p = page.max(1);
    let ps = page_size.clamp(1, 100);
    let path = format!("/api/partner/v1/chat/threads/{clean}?page={p}&page_size={ps}");
    let (status, val) = alva
        .partner_json(reqwest::Method::GET, &path, None)
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    let parsed: ChatThreadWire = serde_json::from_value(val).map_err(|_| "failed".to_owned())?;
    Ok(PartnerChatThreadDto {
        other_id: parsed.other_id,
        other_username: parsed.other_username,
        other_avatar_url: parsed.other_avatar_url.filter(|s| !s.is_empty()),
        online: parsed.online,
        is_friend: parsed.is_friend,
        items: parsed.items.into_iter().map(Into::into).collect(),
        total: parsed.total,
        page: parsed.page.max(p),
        page_size: parsed.page_size.max(ps),
    })
}

/// O corpo do `POST /chat/messages`. A chave `reply_to_id` so existe quando a
/// mensagem responde a outra: o servidor trata a ausencia como "sem citacao".
fn send_payload(recipient: &str, body: &str, reply_to_id: Option<i64>) -> serde_json::Value {
    let mut payload = serde_json::json!({
        "recipient_id": recipient,
        "body": body,
    });
    if let (Some(id), Some(map)) = (reply_to_id, payload.as_object_mut()) {
        map.insert("reply_to_id".into(), id.into());
    }
    payload
}

async fn send_chat_message_core(
    alva: &Alvanista,
    recipient_id: &str,
    body: &str,
    reply_to_id: Option<i64>,
) -> Result<PartnerMessageDto, String> {
    let clean_recipient = recipient_id.trim();
    let clean_body = body.trim();
    if !is_valid_alva_id(clean_recipient)
        || clean_body.is_empty()
        || clean_body.chars().count() > 4000
        || reply_to_id.is_some_and(|id| id < 1)
    {
        return Err("invalid_request".into());
    }
    let payload = send_payload(clean_recipient, clean_body, reply_to_id);
    let (status, val) = alva
        .partner_json(
            reqwest::Method::POST,
            "/api/partner/v1/chat/messages",
            Some(&payload),
        )
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    let parsed: PartnerMessageWire =
        serde_json::from_value(val).map_err(|_| "failed".to_owned())?;
    Ok(parsed.into())
}

// --- Comandos Tauri --------------------------------------------------------

#[tauri::command]
pub fn alvanista_realtime_state(
    rt: tauri::State<'_, Arc<RealtimeState>>,
) -> RealtimeStateSnapshotDto {
    rt.snapshot()
}

#[tauri::command]
pub fn alvanista_set_realtime_prefs(
    app: AppHandle,
    rt: tauri::State<'_, Arc<RealtimeState>>,
    toasts_enabled: Option<bool>,
    toasts_in_game: Option<bool>,
) -> Result<RealtimePrefsDto, String> {
    let next = rt.set_prefs(toasts_enabled, toasts_in_game)?;
    emit_state(&app);
    Ok(next)
}

#[tauri::command]
pub fn alvanista_realtime_reconnect(app: AppHandle) {
    spawn_on_start(app);
}

/// A interface avisa o idioma ao abrir e a cada troca. Mudou com o stream
/// aberto: reconecta, para os próximos títulos já virem no idioma novo.
#[tauri::command]
pub fn alvanista_realtime_set_language(rt: tauri::State<'_, Arc<RealtimeState>>, lang: String) {
    if rt.set_lang(&lang) && rt.worker_started.load(Ordering::SeqCst) {
        rt.wake();
    }
}

#[tauri::command]
pub async fn alvanista_notifications_list(
    app: AppHandle,
    rt: tauri::State<'_, Arc<RealtimeState>>,
    page: Option<u32>,
    page_size: Option<u32>,
    unread_only: Option<bool>,
    category: Option<String>,
) -> Result<PartnerNotificationsPageDto, String> {
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| "no_account".to_owned())?;
    let out = fetch_notifications_core(
        &rt,
        &alva,
        page.unwrap_or(1),
        page_size.unwrap_or(25),
        unread_only.unwrap_or(false),
        category.as_deref(),
    )
    .await?;
    emit_state(&app);
    Ok(out)
}

#[tauri::command]
pub async fn alvanista_notification_mark_read(
    app: AppHandle,
    rt: tauri::State<'_, Arc<RealtimeState>>,
    notification_id: String,
) -> Result<(), String> {
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| "no_account".to_owned())?;
    mark_notification_read_core(&rt, &alva, &notification_id).await?;
    emit_state(&app);
    Ok(())
}

#[tauri::command]
pub async fn alvanista_notifications_mark_all_read(
    app: AppHandle,
    rt: tauri::State<'_, Arc<RealtimeState>>,
) -> Result<i64, String> {
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| "no_account".to_owned())?;
    let updated = mark_all_notifications_read_core(&rt, &alva).await?;
    emit_state(&app);
    Ok(updated)
}

#[tauri::command]
pub fn alvanista_open_notification_url(url: String) -> Result<(), String> {
    open_in_browser(url.trim())
}

#[tauri::command]
pub async fn alvanista_chat_conversations(
    app: AppHandle,
    rt: tauri::State<'_, Arc<RealtimeState>>,
    page: Option<u32>,
    page_size: Option<u32>,
) -> Result<PartnerConversationsPageDto, String> {
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| "no_account".to_owned())?;
    let out =
        fetch_conversations_core(&rt, &alva, page.unwrap_or(1), page_size.unwrap_or(30)).await?;
    emit_state(&app);
    Ok(out)
}

#[tauri::command]
pub async fn alvanista_chat_thread(
    app: AppHandle,
    alva_id: String,
    page: Option<u32>,
    page_size: Option<u32>,
) -> Result<PartnerChatThreadDto, String> {
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| "no_account".to_owned())?;
    fetch_chat_thread_core(&alva, &alva_id, page.unwrap_or(1), page_size.unwrap_or(50)).await
}

#[tauri::command]
pub async fn alvanista_chat_send(
    app: AppHandle,
    recipient_id: String,
    body: String,
    reply_to_id: Option<i64>,
) -> Result<PartnerMessageDto, String> {
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| "no_account".to_owned())?;
    send_chat_message_core(&alva, &recipient_id, &body, reply_to_id).await
}

#[tauri::command]
pub async fn alvanista_chat_mark_read(app: AppHandle, alva_id: String) -> Result<(), String> {
    let clean = alva_id.trim();
    if !is_valid_alva_id(clean) {
        return Err("invalid_request".into());
    }
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| "no_account".to_owned())?;
    let path = format!("/api/partner/v1/chat/threads/{clean}/read");
    let (status, val) = alva
        .partner_json(reqwest::Method::PUT, &path, None)
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    Ok(())
}

#[tauri::command]
pub async fn alvanista_chat_delete_message(app: AppHandle, message_id: i64) -> Result<(), String> {
    if message_id <= 0 {
        return Err("invalid_request".into());
    }
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| "no_account".to_owned())?;
    let path = format!("/api/partner/v1/chat/messages/{message_id}");
    let (status, val) = alva
        .partner_json(reqwest::Method::DELETE, &path, None)
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    Ok(())
}

#[tauri::command]
pub async fn alvanista_chat_typing(app: AppHandle, recipient_id: String) -> Result<(), String> {
    let clean = recipient_id.trim();
    if !is_valid_alva_id(clean) {
        return Err("invalid_request".into());
    }
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| "no_account".to_owned())?;
    let payload = serde_json::json!({ "recipient_id": clean });
    let (status, val) = alva
        .partner_json(
            reqwest::Method::POST,
            "/api/partner/v1/chat/typing",
            Some(&payload),
        )
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_non_success(status, &val));
    }
    Ok(())
}

// --- Imagens no chat ----------------------------------------------------------
//
// Mesmo formato do chat do site: a imagem sobe para `POST /chat/images`, que
// devolve uma URL pública, e a mensagem leva `![alt](url)` no texto. Quem monta
// o texto e envia é a tela; aqui só se lê o arquivo escolhido (clipe ou
// arrastar) e se faz o upload.

/// Teto de uma imagem de chat: o mesmo do compositor do site e do servidor.
const CHAT_IMAGE_MAX_BYTES: u64 = 10 * 1024 * 1024;

/// Tipo e extensão de uma imagem pelos primeiros bytes. O servidor confere de
/// novo; aqui é para recusar cedo, sem gastar o upload.
fn sniff_chat_image(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some(("image/png", "png"));
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(("image/jpeg", "jpg"));
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(("image/gif", "gif"));
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("image/webp", "webp"));
    }
    None
}

struct ChatImageFile {
    bytes: Vec<u8>,
    mime: &'static str,
    ext: &'static str,
}

/// Lê e confere o arquivo: `image_unreadable`, `image_too_large` (acima de
/// 10 MB) ou `image_unsupported` (não é JPEG, PNG, GIF nem WebP).
fn read_chat_image(path: &Path) -> Result<ChatImageFile, String> {
    let meta = std::fs::metadata(path).map_err(|_| "image_unreadable".to_owned())?;
    if !meta.is_file() {
        return Err("image_unreadable".into());
    }
    if meta.len() > CHAT_IMAGE_MAX_BYTES {
        return Err("image_too_large".into());
    }
    let bytes = std::fs::read(path).map_err(|_| "image_unreadable".to_owned())?;
    if bytes.len() as u64 > CHAT_IMAGE_MAX_BYTES {
        return Err("image_too_large".into());
    }
    let (mime, ext) = sniff_chat_image(&bytes).ok_or_else(|| "image_unsupported".to_owned())?;
    Ok(ChatImageFile { bytes, mime, ext })
}

/// Erros do upload: os de imagem têm código próprio; o resto segue o chat.
fn map_image_upload_error(status: u16, body: &serde_json::Value) -> String {
    let code = body
        .get("error")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    match (status, code) {
        (413, _) => "image_too_large".into(),
        (415, _) => "image_unsupported".into(),
        (403, "email_not_verified") => "email_not_verified".into(),
        _ => map_non_success(status, body),
    }
}

/// A URL que o servidor devolveu, só se for `https` (vai parar no texto da
/// mensagem e é exibida como imagem do outro lado).
fn uploaded_image_url(body: &serde_json::Value) -> Option<String> {
    let url = body.get("url")?.as_str()?.trim();
    (url.starts_with("https://") && !url.contains(char::is_whitespace) && !url.contains(')'))
        .then(|| url.to_owned())
}

/// Imagem de chat do Alvanista: `https://cdn.alvanista.com/content-images/…`,
/// o único lugar onde o chat do site e o upload acima guardam imagens.
fn is_chat_image_url(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else {
        return false;
    };
    u.scheme() == "https"
        && u.host_str() == Some("cdn.alvanista.com")
        && u.port().is_none()
        && u.username().is_empty()
        && u.password().is_none()
        && u.path().starts_with("/content-images/")
}

/// Abre uma imagem do chat no navegador. O `open_in_browser` do Alvanista só
/// aceita páginas do site; este só aceita imagens do chat.
#[tauri::command]
pub fn alvanista_open_chat_image(url: String) -> Result<(), String> {
    let clean = url.trim();
    if !is_chat_image_url(clean) {
        return Err("invalid_request".into());
    }
    open::that_detached(clean).map_err(|_| "failed".to_owned())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatImageUploadDto {
    pub url: String,
}

#[tauri::command]
pub async fn alvanista_chat_upload_image(
    app: AppHandle,
    path: String,
) -> Result<ChatImageUploadDto, String> {
    let alva = app
        .try_state::<Alvanista>()
        .ok_or_else(|| "no_account".to_owned())?;
    let file_path = PathBuf::from(path.trim());
    let file = tauri::async_runtime::spawn_blocking(move || read_chat_image(&file_path))
        .await
        .map_err(|_| "image_unreadable".to_owned())??;
    let ChatImageFile { bytes, mime, ext } = file;
    let (status, val) = alva
        .partner_multipart(
            reqwest::Method::POST,
            "/api/partner/v1/chat/images",
            move || {
                let part = reqwest::multipart::Part::bytes(bytes.clone())
                    .file_name(format!("image.{ext}"))
                    .mime_str(mime)
                    .map_err(|e| e.to_string())?;
                Ok(reqwest::multipart::Form::new().part("file", part))
            },
        )
        .await
        .map_err(map_client_error)?;
    if !(200..300).contains(&status) {
        return Err(map_image_upload_error(status, &val));
    }
    let url = uploaded_image_url(&val).ok_or_else(|| "failed".to_owned())?;
    Ok(ChatImageUploadDto { url })
}

static CHAT_PASTE_SEQ: AtomicU64 = AtomicU64::new(0);
const CHAT_PASTE_MAX_AGE: Duration = Duration::from_secs(3600);

fn stage_chat_image_bytes(bytes: &[u8], dir: &Path) -> Result<PathBuf, String> {
    if bytes.is_empty() {
        return Err("image_unreadable".into());
    }
    if bytes.len() as u64 > CHAT_IMAGE_MAX_BYTES {
        return Err("image_too_large".into());
    }
    let (_, ext) = sniff_chat_image(bytes).ok_or_else(|| "image_unsupported".to_owned())?;
    std::fs::create_dir_all(dir).map_err(|_| "image_unreadable".to_owned())?;
    if let Ok(entries) = std::fs::read_dir(dir) {
        let now = std::time::SystemTime::now();
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                let stale = meta
                    .modified()
                    .ok()
                    .and_then(|m| now.duration_since(m).ok())
                    .is_some_and(|age| age > CHAT_PASTE_MAX_AGE);
                if stale && meta.is_file() {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = CHAT_PASTE_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_path = dir.join(format!("colada-{ts}-{seq}.{ext}"));
    std::fs::write(&file_path, bytes).map_err(|_| "image_unreadable".to_owned())?;
    Ok(file_path)
}

/// Recebe uma imagem colada da área de transferência (Ctrl+V) em Base64,
/// valida o formato e o limite de 10 MB e devolve um caminho temporário para o
/// fluxo normal de anexo do chat.
#[tauri::command]
pub async fn alvanista_stage_chat_image(data_base64: String) -> Result<String, String> {
    use base64::Engine as _;
    let clean = data_base64.trim();
    if clean.is_empty() {
        return Err("image_unreadable".into());
    }
    let max_b64 = ((CHAT_IMAGE_MAX_BYTES * 4) / 3) + 64;
    if clean.len() as u64 > max_b64 {
        return Err("image_too_large".into());
    }
    let clean_owned = clean.to_owned();
    let path = tauri::async_runtime::spawn_blocking(move || {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(clean_owned)
            .map_err(|_| "image_unreadable".to_owned())?;
        let dir = std::env::temp_dir().join("reemu-chat-paste");
        stage_chat_image_bytes(&bytes, &dir)
    })
    .await
    .map_err(|_| "image_unreadable".to_owned())??;
    Ok(path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alvanista::AlvanistaStatus;

    #[test]
    fn netplay_scope_alone_opens_the_stream() {
        let status = AlvanistaStatus {
            connected: true,
            ended: false,
            scopes: vec![config::SCOPE_NETPLAY.to_owned()],
            ..Default::default()
        };
        assert!(has_realtime_scope_for(&status));
    }

    #[test]
    fn voice_scope_alone_opens_the_stream() {
        let status = AlvanistaStatus {
            connected: true,
            ended: false,
            scopes: vec![config::SCOPE_VOICE.to_owned()],
            ..Default::default()
        };
        assert!(has_realtime_scope_for(&status));
    }

    #[test]
    fn voice_server_codes_map_to_ui_codes() {
        let body = |code: &str| serde_json::json!({ "error": code });
        assert_eq!(
            map_non_success(404, &body("voice_disabled")),
            "voice_disabled"
        );
        assert_eq!(map_non_success(409, &body("busy")), "busy");
        assert_eq!(map_non_success(409, &body("not_ringing")), "not_ringing");
        assert_eq!(
            map_non_success(403, &body("not_participant")),
            "not_participant"
        );
        assert_eq!(map_non_success(503, &body("voice_paused")), "voice_paused");
        assert_eq!(map_non_success(403, &body("blocked")), "blocked");
        assert_eq!(
            map_non_success(403, &body("account_muted")),
            "account_muted"
        );
        assert_eq!(map_non_success(403, &body("not_friends")), "not_friends");
        assert_eq!(map_non_success(400, &body("self")), "self");
        assert_eq!(
            map_non_success(409, &body("already_reported")),
            "already_reported"
        );
        assert_eq!(
            map_non_success(429, &body("report_limit_reached")),
            "report_limit_reached"
        );
        // Sem um desses codigos o 404 e o 403 genericos continuam como eram.
        assert_eq!(map_non_success(404, &body("not_found")), "not_found");
        assert_eq!(map_non_success(403, &body("other")), "forbidden");
    }

    #[test]
    fn partner_message_keeps_voice_call_metadata() {
        let frame = PartnerSseFrame {
            event_type: "new_message".into(),
            data: serde_json::json!({
                "id": 7,
                "message_id": "m7",
                "sender_id": "alva_a",
                "recipient_id": "alva_b",
                "body": "Chamada de voz",
                "is_system": true,
                "metadata": { "kind": "voice_call", "call_id": "c1", "duration_s": 95 }
            }),
        };
        let rt = RealtimeState::new(std::env::temp_dir());
        let ev = rt.apply_frame(&frame).expect("evento");
        let md = ev.message.expect("mensagem").metadata.expect("metadata");
        assert_eq!(md["kind"], "voice_call");
        assert_eq!(md["call_id"], "c1");
        assert_eq!(md["duration_s"], 95);
        // Sem metadata na rede, nada aparece.
        let bare = PartnerSseFrame {
            event_type: "new_message".into(),
            data: serde_json::json!({ "id": 8, "body": "oi" }),
        };
        assert!(rt
            .apply_frame(&bare)
            .unwrap()
            .message
            .unwrap()
            .metadata
            .is_none());
    }

    fn message_frame(extra: serde_json::Value) -> PartnerSseFrame {
        let mut data = serde_json::json!({
            "id": 12,
            "message_id": "m12",
            "sender_id": "alva_kess",
            "recipient_id": "alva_me",
            "body": "Bora",
        });
        data.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        PartnerSseFrame {
            event_type: "new_message".into(),
            data,
        }
    }

    #[test]
    fn new_message_with_reply_to_carries_the_quote() {
        let rt = RealtimeState::new(std::env::temp_dir());
        let frame = message_frame(serde_json::json!({
            "reply_to": {
                "id": 5,
                "sender_id": "alva_me",
                "body": "Joga hoje?",
                "has_image": true,
                "deleted": false
            }
        }));
        let quote = rt
            .apply_frame(&frame)
            .unwrap()
            .message
            .unwrap()
            .reply_to
            .expect("citacao");
        assert_eq!(
            quote,
            PartnerQuoteDto {
                id: 5,
                sender_id: "alva_me".into(),
                body: "Joga hoje?".into(),
                has_image: true,
                deleted: false,
            }
        );
        // No fio da tela a citacao sai em camelCase.
        let json = serde_json::to_value(&quote).unwrap();
        assert_eq!(json["senderId"], "alva_me");
        assert_eq!(json["hasImage"], true);
    }

    #[test]
    fn new_message_without_or_with_null_reply_to_has_no_quote() {
        let rt = RealtimeState::new(std::env::temp_dir());
        let absent = message_frame(serde_json::json!({}));
        assert!(rt
            .apply_frame(&absent)
            .unwrap()
            .message
            .unwrap()
            .reply_to
            .is_none());
        let null = message_frame(serde_json::json!({ "reply_to": null }));
        assert!(rt
            .apply_frame(&null)
            .unwrap()
            .message
            .unwrap()
            .reply_to
            .is_none());
    }

    #[test]
    fn deleted_quote_may_come_without_sender_or_body() {
        let rt = RealtimeState::new(std::env::temp_dir());
        let frame = message_frame(serde_json::json!({
            "reply_to": { "id": 5, "sender_id": "", "body": "", "deleted": true }
        }));
        let quote = rt
            .apply_frame(&frame)
            .unwrap()
            .message
            .unwrap()
            .reply_to
            .unwrap();
        assert!(quote.deleted);
        assert!(quote.sender_id.is_empty());
        assert!(quote.body.is_empty());
        assert!(!quote.has_image);
    }

    #[test]
    fn malformed_reply_to_drops_the_quote_but_keeps_the_message() {
        let rt = RealtimeState::new(std::env::temp_dir());
        for bad in [
            serde_json::json!("texto"),
            serde_json::json!({ "body": "sem id" }),
            serde_json::json!({ "id": "5" }),
        ] {
            let frame = message_frame(serde_json::json!({ "reply_to": bad }));
            let msg = rt.apply_frame(&frame).unwrap().message.unwrap();
            assert_eq!(msg.id, 12);
            assert!(msg.reply_to.is_none());
        }
    }

    #[test]
    fn send_payload_carries_reply_to_id_only_when_replying() {
        let with = send_payload("alva_kess", "Bora", Some(5));
        assert_eq!(with["reply_to_id"], 5);
        assert_eq!(with["recipient_id"], "alva_kess");
        assert_eq!(with["body"], "Bora");
        let without = send_payload("alva_kess", "Bora", None);
        assert!(without.get("reply_to_id").is_none());
        assert!(!without.to_string().contains("reply_to_id"));
    }

    #[test]
    fn reply_not_found_reaches_the_screen_as_its_own_code() {
        assert_eq!(
            map_non_success(400, &serde_json::json!({ "error": "reply_not_found" })),
            "reply_not_found"
        );
    }

    #[tokio::test]
    async fn send_rejects_a_reply_id_below_one() {
        use crate::alvanista::client::Client;
        use crate::alvanista::store::test_support::{store_with, MemSecrets, SERIAL};

        let _serial = SERIAL.lock().await;
        let (store, _) = store_with(MemSecrets::default()).await;
        let alva = Alvanista::new(Client::with_api("http://127.0.0.1:9".into(), store));
        for bad in [0_i64, -3] {
            let err = send_chat_message_core(&alva, "alva_kess", "Bora", Some(bad))
                .await
                .unwrap_err();
            assert_eq!(err, "invalid_request");
        }
    }

    #[test]
    fn netplay_server_codes_map_to_ui_codes() {
        let body = |code: &str| serde_json::json!({"error": {"code": code}});
        assert_eq!(map_non_success(422, &body("invitee_busy")), "invitee_busy");
        assert_eq!(
            map_non_success(409, &body("already_invited")),
            "already_invited"
        );
        assert_eq!(
            map_non_success(409, &body("invalid_state")),
            "invalid_state"
        );
        assert_eq!(map_non_success(410, &body("expired")), "expired");
        assert_eq!(
            map_non_success(503, &body("netplay_unavailable")),
            "netplay_unavailable"
        );
        assert_eq!(map_non_success(403, &body("not_friends")), "not_friends");
        // O formato antigo (`error` como texto) segue valendo.
        assert_eq!(
            map_non_success(403, &serde_json::json!({"error": "not_friends"})),
            "not_friends"
        );
    }

    #[test]
    fn party_server_codes_map_to_ui_codes() {
        let nested = |code: &str| serde_json::json!({"error": {"code": code}});
        for (status, code) in [
            (403, "not_friend"),
            (403, "account_muted"),
            (403, "email_not_verified"),
            (403, "not_host"),
            (403, "not_member"),
            (403, "blocked"),
            (404, "party_not_found"),
            (404, "member_not_found"),
            (404, "game_not_found"),
        ] {
            assert_eq!(map_non_success(status, &nested(code)), code);
        }
        // Os gates compartilhados mandam o corpo plano.
        let flat = serde_json::json!({
            "error": "account_muted",
            "muted_until": "2026-12-20T00:00:00Z",
            "message": "m"
        });
        assert_eq!(map_non_success(403, &flat), "account_muted");
        assert_eq!(
            map_non_success(403, &serde_json::json!({"error": "email_not_verified"})),
            "email_not_verified"
        );
        for code in ["party_mismatch", "game_unresolved", "party_full"] {
            assert_eq!(map_non_success(409, &nested(code)), code);
        }
        assert_eq!(map_non_success(403, &nested("other")), "forbidden");
        assert_eq!(map_non_success(404, &nested("other")), "not_found");
    }

    #[test]
    fn chat_image_is_checked_before_the_upload() {
        let dir = std::env::temp_dir().join(format!("reemu-chat-image-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let png = dir.join("ok.png");
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        bytes.extend_from_slice(&[0; 32]);
        std::fs::write(&png, &bytes).unwrap();
        let file = read_chat_image(&png).unwrap();
        assert_eq!(
            (file.mime, file.ext, file.bytes.len()),
            ("image/png", "png", 40)
        );

        // A extensão não decide: um texto chamado .jpg é recusado.
        let fake = dir.join("fake.jpg");
        std::fs::write(&fake, b"not a picture at all").unwrap();
        assert_eq!(
            stage_chat_image_bytes(b"not a picture at all", &dir).unwrap_err(),
            "image_unsupported"
        );
        let staged = stage_chat_image_bytes(&bytes, &dir).unwrap();
        assert!(staged.extension().is_some_and(|e| e == "png"));
        assert_eq!(std::fs::read(&staged).unwrap(), bytes);
        assert_eq!(
            read_chat_image(&fake).err().as_deref(),
            Some("image_unsupported")
        );

        let big = dir.join("big.png");
        let f = std::fs::File::create(&big).unwrap();
        f.set_len(CHAT_IMAGE_MAX_BYTES + 1).unwrap();
        drop(f);
        assert_eq!(
            read_chat_image(&big).err().as_deref(),
            Some("image_too_large")
        );

        assert_eq!(
            read_chat_image(&dir.join("missing.png")).err().as_deref(),
            Some("image_unreadable")
        );
        assert_eq!(
            read_chat_image(&dir).err().as_deref(),
            Some("image_unreadable")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_chat_images_open_in_the_browser() {
        assert!(is_chat_image_url(
            "https://cdn.alvanista.com/content-images/0c7e/1764460000-ab12cd34-rs.webp"
        ));
        for bad in [
            "http://cdn.alvanista.com/content-images/a.webp",
            "https://cdn.alvanista.com/avatars/a.webp",
            "https://cdn.alvanista.com.evil.example/content-images/a.webp",
            "https://user@cdn.alvanista.com/content-images/a.webp",
            "https://cdn.alvanista.com:8443/content-images/a.webp",
            "https://www.alvanista.com/content-images/a.webp",
            "file:///C:/Windows/System32/calc.exe",
            "",
        ] {
            assert!(!is_chat_image_url(bad), "{bad}");
        }
        assert_eq!(
            alvanista_open_chat_image("https://evil.example/x.png".into())
                .err()
                .as_deref(),
            Some("invalid_request")
        );
    }

    #[test]
    fn chat_image_types_come_from_the_bytes() {
        assert_eq!(
            sniff_chat_image(b"\xFF\xD8\xFF\xE0rest"),
            Some(("image/jpeg", "jpg"))
        );
        assert_eq!(sniff_chat_image(b"GIF89a...."), Some(("image/gif", "gif")));
        assert_eq!(
            sniff_chat_image(b"RIFF\0\0\0\0WEBPVP8 "),
            Some(("image/webp", "webp"))
        );
        assert_eq!(sniff_chat_image(b"RIFF\0\0\0\0WAVEfmt "), None);
        assert_eq!(sniff_chat_image(b"<svg xmlns="), None);
        assert_eq!(sniff_chat_image(b""), None);
    }

    #[test]
    fn chat_image_upload_errors_and_url() {
        let err = |status, code: &str| {
            map_image_upload_error(status, &serde_json::json!({ "error": code }))
        };
        assert_eq!(err(413, "too_large"), "image_too_large");
        assert_eq!(err(415, "unsupported_type"), "image_unsupported");
        assert_eq!(err(403, "email_not_verified"), "email_not_verified");
        assert_eq!(err(403, "insufficient_scope"), "needs_consent");
        assert_eq!(err(429, "rate_limited"), "rate_limited");
        assert_eq!(err(404, ""), "not_found");

        let ok = serde_json::json!({ "url": " https://cdn.alvanista.com/content-images/u/1-a-rs.webp " });
        assert_eq!(
            uploaded_image_url(&ok).as_deref(),
            Some("https://cdn.alvanista.com/content-images/u/1-a-rs.webp")
        );
        for bad in [
            "http://cdn.alvanista.com/x.webp",
            "",
            "https://a b",
            "https://x/(y)",
        ] {
            assert_eq!(
                uploaded_image_url(&serde_json::json!({ "url": bad })),
                None,
                "{bad}"
            );
        }
        assert_eq!(uploaded_image_url(&serde_json::json!({})), None);
    }

    #[test]
    fn lang_is_normalized_before_it_reaches_a_query() {
        assert_eq!(normalize_lang("pt-BR").as_deref(), Some("pt"));
        assert_eq!(normalize_lang("en_US").as_deref(), Some("en"));
        assert_eq!(normalize_lang(" ES ").as_deref(), Some("es"));
        assert_eq!(normalize_lang(""), None);
        assert_eq!(normalize_lang("pt&x=1"), None);
        assert_eq!(
            stream_path(Some("pt")),
            "/api/partner/v1/realtime/stream?lang=pt"
        );
        assert_eq!(stream_path(None), "/api/partner/v1/realtime/stream");

        let tmp = tempfile::tempdir().unwrap();
        let rt = RealtimeState::new(tmp.path().to_path_buf());
        assert!(rt.set_lang("pt-BR"));
        assert!(!rt.set_lang("pt"), "o mesmo idioma não reconecta");
        assert_eq!(rt.lang().as_deref(), Some("pt"));
    }

    #[test]
    fn resync_frame_reaches_the_interface() {
        let mut parser = SseParser::new();
        let frames = parser.push_chunk(b"data: {\"type\":\"resync\",\"data\":{}}\n\n");
        let tmp = tempfile::tempdir().unwrap();
        let rt = RealtimeState::new(tmp.path().to_path_buf());
        let ev = rt.apply_frame(&frames[0]).expect("resync vira evento");
        assert_eq!(ev.event_type, "resync");
    }

    #[test]
    fn notification_image_only_keeps_https() {
        let wire: PartnerNotificationWire = serde_json::from_value(serde_json::json!({
            "id": "n1", "type": "sync.achievement_unlocked", "title": "t",
            "image_url": "http://cdn.example/x.png", "is_read": false,
            "created_at": "2026-11-30T00:00:00Z"
        }))
        .unwrap();
        let dto: PartnerNotificationDto = wire.into();
        assert_eq!(dto.image_url, None);
        assert_eq!(dto.kind, "sync.achievement_unlocked");
    }

    #[test]
    fn sse_parser_handles_split_chunks_comments_and_multiple_frames() {
        let mut parser = SseParser::new();
        assert!(parser.push_chunk(b": heartbeat\n\n").is_empty());

        let part1 = b"data: {\"type\":\"init\",\"data\":{\"self_id\":\"alva_me\",";
        let part2 = b"\"unread_notifications\":4,\"unread_messages\":2,\"online_friend_ids\":[\"alva_f1\"]}}\r\n\r\n";
        assert!(parser.push_chunk(part1).is_empty());
        let frames = parser.push_chunk(part2);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].event_type, "init");

        let tmp = tempfile::tempdir().unwrap();
        let rt = RealtimeState::new(tmp.path().to_path_buf());
        assert!(rt.apply_frame(&frames[0]).is_none());
        let snap = rt.snapshot();
        assert!(snap.stream_connected);
        assert_eq!(snap.self_id.as_deref(), Some("alva_me"));
        assert_eq!(snap.unread_notifications, 4);
        assert_eq!(snap.unread_messages, 2);
        assert_eq!(snap.online_friend_ids, vec!["alva_f1".to_owned()]);

        let msg_chunk = br#"data: {"type":"new_message","data":{"id":7,"message_id":"m7","sender_id":"alva_f1","sender_username":"kess","recipient_id":"alva_me","body":"Oi!","is_read":false,"is_system":false,"deleted":false,"created_at":"2026-11-29T16:00:00Z"}}

data: {"type":"presence_offline","data":{"user_id":"alva_f1"}}

"#;
        let next_frames = parser.push_chunk(msg_chunk);
        assert_eq!(next_frames.len(), 2);
        let ev1 = rt.apply_frame(&next_frames[0]).unwrap();
        assert_eq!(ev1.event_type, "new_message");
        assert_eq!(ev1.message.unwrap().body, "Oi!");
        assert_eq!(rt.snapshot().unread_messages, 3);

        let ev2 = rt.apply_frame(&next_frames[1]).unwrap();
        assert_eq!(ev2.event_type, "presence_offline");
        assert!(rt.snapshot().online_friend_ids.is_empty());
    }

    #[tokio::test]
    async fn sse_stream_and_chat_notifications_rest_roundtrip() {
        use crate::alvanista::client::Client;
        use crate::alvanista::store::test_support::{store_with, tokens, MemSecrets, SERIAL};
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::time::Instant;

        let _serial = SERIAL.lock().await;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());

        std::thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(15);
            while Instant::now() < until {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    match stream.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                let raw = String::from_utf8_lossy(&buf);
                let first = raw.lines().next().unwrap_or_default();
                if first.starts_with("GET /api/partner/v1/realtime/stream ") {
                    let sse = concat!(
                        ": heartbeat\n\n",
                        "data: {\"type\":\"init\",\"data\":{\"self_id\":\"alva_me\",\"unread_notifications\":1,\"unread_messages\":0,\"online_friend_ids\":[]}}\n\n",
                        "data: {\"type\":\"notification\",\"data\":{\"id\":\"n1\",\"type\":\"social.comment\",\"title\":\"Novo comentario\",\"body\":\"Show!\",\"actor_id\":\"alva_kess\",\"actor_username\":\"kess\",\"is_read\":false,\"created_at\":\"2026-11-29T16:00:00Z\"}}\n\n"
                    );
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                        sse.len()
                    );
                } else if first.starts_with("POST /api/partner/v1/chat/messages ") {
                    let body = r#"{"id":99,"message_id":"u99","sender_id":"alva_me","recipient_id":"alva_kess","body":"Bora jogar!","is_read":false,"is_system":false,"deleted":false,"created_at":"2026-11-29T16:01:00Z"}"#;
                    let _ = write!(
                        stream,
                        "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                } else if first.starts_with("GET /api/partner/v1/notifications?") {
                    let body = r#"{"items":[{"id":"n1","type":"social.comment","title":"Novo comentario","body":"Show!","actor_id":"alva_kess","actor_username":"kess","is_read":false,"created_at":"2026-11-29T16:00:00Z"}],"total":1,"unread":1,"page":1,"page_size":20}"#;
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                }
            }
        });

        let (store, _) = store_with(MemSecrets::default()).await;
        let alva = Alvanista::new(Client::with_api(base, store));
        alva.store()
            .start_session(
                &tokens("rt_tok"),
                &["profile:read", "notifications", "chat"],
            )
            .await
            .unwrap();

        let tmp = tempfile::tempdir().unwrap();
        let rt = RealtimeState::new(tmp.path().to_path_buf());

        let mut resp = alva
            .partner_sse("/api/partner/v1/realtime/stream")
            .await
            .unwrap();
        let mut parser = SseParser::new();
        let mut events = Vec::new();
        while let Some(c) = resp.chunk().await.unwrap() {
            for f in parser.push_chunk(&c) {
                if let Some(ev) = rt.apply_frame(&f) {
                    events.push(ev);
                }
            }
        }
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "notification");
        assert_eq!(rt.snapshot().unread_notifications, 2);

        let page = fetch_notifications_core(&rt, &alva, 1, 20, false, None)
            .await
            .unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(rt.snapshot().unread_notifications, 1);

        let sent = send_chat_message_core(&alva, "alva_kess", "Bora jogar!", None)
            .await
            .unwrap();
        assert_eq!(sent.id, 99);
        assert_eq!(sent.recipient_id, "alva_kess");
    }
}
