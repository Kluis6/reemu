//! Codificador e decodificador em Rust puro do protocolo binário Google Cast v2
//! (`extensions.api.cast_channel.CastMessage` sobre enquadramento u32 big-endian).
//!
//! Referência de wire format (Chromium `components/media_router/common/providers/cast/channel/cast_message.proto`):
//! - field 1 (varint): protocol_version (0 = CASTV2_1_0)
//! - field 2 (len):    source_id (string)
//! - field 3 (len):    destination_id (string)
//! - field 4 (len):    namespace (string)
//! - field 5 (varint): payload_type (0 = STRING, 1 = BINARY)
//! - field 6 (len):    payload_utf8 (string)
//! - field 7 (len):    payload_binary (bytes)

use thiserror::Error;

pub const PROTOCOL_VERSION_CASTV2_1_0: u32 = 0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CastPayload {
    Utf8(String),
    Binary(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastMessage {
    pub protocol_version: u32,
    pub source_id: String,
    pub destination_id: String,
    pub namespace: String,
    pub payload: CastPayload,
}

#[derive(Debug, Error)]
pub enum CastProtoError {
    #[error("varint truncado ou inválido")]
    InvalidVarint,
    #[error("campo truncado no CastMessage")]
    Truncated,
    #[error("UTF-8 inválido no CastMessage: {0}")]
    InvalidUtf8(#[from] std::string::FromUtf8Error),
    #[error("wire type protobuf não suportado: {0}")]
    UnsupportedWireType(u8),
    #[error("tamanho de quadro Cast inválido: {0} bytes")]
    InvalidFrameLen(usize),
}

pub const MAX_CAST_FRAME_BYTES: usize = 512 * 1024;

impl CastMessage {
    pub fn utf8(
        source_id: impl Into<String>,
        destination_id: impl Into<String>,
        namespace: impl Into<String>,
        payload: impl Into<String>,
    ) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION_CASTV2_1_0,
            source_id: source_id.into(),
            destination_id: destination_id.into(),
            namespace: namespace.into(),
            payload: CastPayload::Utf8(payload.into()),
        }
    }

    pub fn encode_protobuf(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(128);
        encode_varint_field(&mut out, 1, u64::from(self.protocol_version));
        encode_bytes_field(&mut out, 2, self.source_id.as_bytes());
        encode_bytes_field(&mut out, 3, self.destination_id.as_bytes());
        encode_bytes_field(&mut out, 4, self.namespace.as_bytes());
        match &self.payload {
            CastPayload::Utf8(s) => {
                encode_varint_field(&mut out, 5, 0);
                encode_bytes_field(&mut out, 6, s.as_bytes());
            }
            CastPayload::Binary(b) => {
                encode_varint_field(&mut out, 5, 1);
                encode_bytes_field(&mut out, 7, b);
            }
        }
        out
    }

    /// Enquadramento Cast v2: `[u32 big-endian length][protobuf bytes]`.
    pub fn encode_framed(&self) -> Vec<u8> {
        let body = self.encode_protobuf();
        let mut framed = Vec::with_capacity(4 + body.len());
        framed.extend_from_slice(&(body.len() as u32).to_be_bytes());
        framed.extend_from_slice(&body);
        framed
    }

    pub fn decode_protobuf(bytes: &[u8]) -> Result<Self, CastProtoError> {
        let mut pos = 0usize;
        let mut protocol_version = 0u32;
        let mut source_id = String::new();
        let mut destination_id = String::new();
        let mut namespace = String::new();
        let mut payload_type = 0u32;
        let mut payload_utf8: Option<String> = None;
        let mut payload_binary: Option<Vec<u8>> = None;

        while pos < bytes.len() {
            let tag = read_varint(bytes, &mut pos)?;
            let field_num = (tag >> 3) as u32;
            let wire_type = (tag & 0x07) as u8;
            match wire_type {
                0 => {
                    let v = read_varint(bytes, &mut pos)?;
                    match field_num {
                        1 => protocol_version = v as u32,
                        5 => payload_type = v as u32,
                        _ => {}
                    }
                }
                2 => {
                    let len = read_varint(bytes, &mut pos)? as usize;
                    if pos + len > bytes.len() {
                        return Err(CastProtoError::Truncated);
                    }
                    let slice = &bytes[pos..pos + len];
                    pos += len;
                    match field_num {
                        2 => source_id = String::from_utf8(slice.to_vec())?,
                        3 => destination_id = String::from_utf8(slice.to_vec())?,
                        4 => namespace = String::from_utf8(slice.to_vec())?,
                        6 => payload_utf8 = Some(String::from_utf8(slice.to_vec())?),
                        7 => payload_binary = Some(slice.to_vec()),
                        _ => {}
                    }
                }
                1 => {
                    if pos + 8 > bytes.len() {
                        return Err(CastProtoError::Truncated);
                    }
                    pos += 8;
                }
                5 => {
                    if pos + 4 > bytes.len() {
                        return Err(CastProtoError::Truncated);
                    }
                    pos += 4;
                }
                other => return Err(CastProtoError::UnsupportedWireType(other)),
            }
        }

        let payload = if payload_type == 1 {
            CastPayload::Binary(payload_binary.unwrap_or_default())
        } else {
            CastPayload::Utf8(payload_utf8.unwrap_or_default())
        };

        Ok(Self {
            protocol_version,
            source_id,
            destination_id,
            namespace,
            payload,
        })
    }

    pub fn payload_str(&self) -> Option<&str> {
        match &self.payload {
            CastPayload::Utf8(s) => Some(s.as_str()),
            CastPayload::Binary(_) => None,
        }
    }
}

fn encode_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let mut byte = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if v == 0 {
            break;
        }
    }
}

fn encode_varint_field(out: &mut Vec<u8>, field_num: u32, v: u64) {
    encode_varint(out, u64::from(field_num) << 3);
    encode_varint(out, v);
}

fn encode_bytes_field(out: &mut Vec<u8>, field_num: u32, data: &[u8]) {
    encode_varint(out, (u64::from(field_num) << 3) | 2);
    encode_varint(out, data.len() as u64);
    out.extend_from_slice(data);
}

fn read_varint(bytes: &[u8], pos: &mut usize) -> Result<u64, CastProtoError> {
    let mut result = 0u64;
    let mut shift = 0u32;
    loop {
        if *pos >= bytes.len() || shift >= 64 {
            return Err(CastProtoError::InvalidVarint);
        }
        let b = bytes[*pos];
        *pos += 1;
        result |= u64::from(b & 0x7f) << shift;
        if (b & 0x80) == 0 {
            return Ok(result);
        }
        shift += 7;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cast_message_utf8_roundtrip() {
        let msg = CastMessage::utf8(
            "sender-0",
            "receiver-0",
            "urn:x-cast:com.google.cast.receiver",
            r#"{"type":"GET_STATUS","requestId":1}"#,
        );
        let framed = msg.encode_framed();
        let len = u32::from_be_bytes(framed[..4].try_into().unwrap()) as usize;
        assert_eq!(len, framed.len() - 4);
        let decoded = CastMessage::decode_protobuf(&framed[4..]).unwrap();
        assert_eq!(decoded, msg);
    }

    #[test]
    fn cast_message_binary_roundtrip() {
        let msg = CastMessage {
            protocol_version: PROTOCOL_VERSION_CASTV2_1_0,
            source_id: "s".into(),
            destination_id: "d".into(),
            namespace: "urn:x-cast:com.reemu.cast".into(),
            payload: CastPayload::Binary(vec![1, 2, 3, 255]),
        };
        let encoded = msg.encode_protobuf();
        let decoded = CastMessage::decode_protobuf(&encoded).unwrap();
        assert_eq!(decoded, msg);
    }
}
