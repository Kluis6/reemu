//! DTOs da partida em rede que chegam ao front (gerados para TypeScript pelo
//! ts-rs nos testes): o estado da partida (`netplay-status`), o convite
//! recebido (`netplay-invite`), a ficha do core verificado e as configurações
//! de jogo online. Só dados: quem monta o estado e o convite é `flow.rs`.
//! Nenhum deles carrega a credencial do relay.

use serde::{Deserialize, Serialize};

/// Fase da partida, vista deste lado. No TypeScript, uma união de strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "NetplayPhase"))]
pub enum NetplayPhase {
    /// Nenhuma partida.
    #[default]
    Idle,
    /// Host: sessão criada e convite enviado, esperando a resposta.
    Hosting,
    /// Convidado: convite recebido, esperando a pessoa responder.
    Invited,
    /// Convidado: aceitou; o filho está sendo preparado.
    Accepting,
    /// Os dois lados se conhecem; o filho procura o caminho e conecta.
    Connecting,
    /// Partida rodando.
    Running,
    /// A partida terminou; `end_reason` diz por quê.
    Ended,
}

/// O outro jogador, como a tela mostra.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "NetplayPeerDto"))]
pub struct NetplayPeerDto {
    pub alva_id: String,
    pub username: String,
    pub avatar_url: Option<String>,
}

/// Avanço de uma transferência entre os jogadores, em bytes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "NetplayTransferDto"))]
pub struct NetplayTransferDto {
    pub received: u64,
    pub total: u64,
}

/// O estado inteiro da partida para a tela (evento `netplay-status` e
/// comando `netplay_state`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "NetplayStatusDto"))]
pub struct NetplayStatusDto {
    pub phase: NetplayPhase,
    pub session_id: Option<String>,
    /// `"host"` ou `"guest"`.
    pub role: Option<String>,
    pub peer: Option<NetplayPeerDto>,
    /// Em `Hosting` e `Invited`: quando o convite expira, RFC 3339 do servidor.
    pub expires_at: Option<String>,
    /// Em `Hosting`: o Alvanista identificou o jogo (D220); `false` mostra a
    /// nota de que a partida não vira cartão no feed.
    pub game_id_known: Option<bool>,
    /// `"direct6"`, `"direct4"` ou `"relay"`.
    pub path: Option<String>,
    pub rtt_ms: Option<u32>,
    /// Frames re-simulados por frame, média do último segundo.
    pub rollback_avg: Option<f32>,
    pub rollback_max: Option<u32>,
    pub stalls: Option<u32>,
    pub resyncs: Option<u32>,
    /// Atraso de input efetivo, em frames.
    pub input_delay: Option<u8>,
    pub stalled: bool,
    pub transfer: Option<NetplayTransferDto>,
    /// `"rom"`, `"state"` ou `"resync"` enquanto há transferência em curso.
    pub transfer_kind: Option<String>,
    /// `host_left`, `guest_left`, `disconnected`, `desync`, `error`,
    /// `expired`, `superseded` ou `declined`.
    pub end_reason: Option<String>,
    /// Porta atual do controle deste lado (`0` = P1, `1` = P2) quando em partida.
    pub local_port: Option<u8>,
    /// `true` quando a partida está em `Running` e aceita inverter as portas P1 e P2.
    pub swap_sides_supported: bool,
    /// Partida marcada a que a sessão pertence.
    pub party_id: Option<String>,
}

/// Convite recebido, como o diálogo mostra. `has_content` e `rom_id` são
/// decididos no Rust pelo md5 do convite; o front nunca vê o md5.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "NetplayInviteDto"))]
pub struct NetplayInviteDto {
    pub session_id: String,
    pub host: NetplayPeerDto,
    pub game_title: String,
    pub system: String,
    pub core_id: String,
    pub core_version: String,
    pub has_content: bool,
    pub rom_id: Option<String>,
    /// O host ofereceu enviar uma cópia temporária da ROM para esta partida.
    pub rom_offer: bool,
    /// RFC 3339 do servidor.
    pub expires_at: String,
    /// Partida marcada a que o convite pertence.
    pub party_id: Option<String>,
    /// Situação do convidado na partida (`invited`, ...).
    pub party_member_status: Option<String>,
}

/// Ficha de um core verificado para jogar online, como o lobby mostra.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "NetplayVerifiedDto"))]
pub struct NetplayVerifiedDto {
    pub core_id: String,
    pub library_version: String,
    pub tested_on: String,
    pub notes: String,
    pub single_port: bool,
    pub has_rtc: bool,
}

/// Configurações de jogo online guardadas em `app-settings.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "NetplaySettings"))]
pub struct NetplaySettings {
    /// 0 é automático; 1 a 4 frames fixos.
    pub input_delay: u8,
    /// A partida sempre passa pelo relay; nenhum endereço deste lado sai.
    pub relay_only: bool,
    pub show_hud: bool,
    /// Valor inicial da chave de oferta de ROM ao abrir o lobby como host.
    #[serde(default)]
    pub rom_offer_default: bool,
}
