//! Protocolo no fio: pacote de input por datagrama (o formato do pacote,
//! abaixo, little-endian) e mensagens de controle (bincode) pelo canal
//! confiável.
//!
//! ```text
//! u8  type              0x01 Input, 0x02 ResyncReq, 0x03 Ping, 0x04 Pong
//! u8  flags             bit0: tem checksum; bit1: tem extensão analógica
//! u32 current_frame     frame do input mais novo carregado
//! u32 ack_frame         fronteira contígua dos inputs do outro lado, ou NO_ACK
//! i8  local_advantage   em frames, para o controle de deriva
//! u8  input_count       1 a 16 em Input; 0 nos demais tipos
//! u32 inputs[input_count]                    de current_frame - input_count + 1 a current_frame
//! [u32 checksum_frame, u32 state_checksum]   se bit0
//! [i16 lx, ly, rx, ry] × input_count         se bit1
//! [u64 ping_us]                              só Ping e Pong
//! ```
//!
//! O decode nunca entra em pânico e nunca aloca a partir de um contador
//! declarado antes de os bytes correspondentes estarem presentes.

use crate::handshake::{Hello, Manifest};
use crate::session::EndReason;
use crate::{Frame, Input, MAX_REDUNDANCY};
use serde::{Deserialize, Serialize};

/// Tamanho do cabeçalho fixo.
pub const HEADER_BYTES: usize = 12;
/// `ack_frame` de quem ainda não recebeu nenhum input do outro lado
/// (`0xFFFF_FFFF`): nenhum frame real chega ao topo do contador.
pub const NO_ACK: Frame = Frame::MAX;
/// 12 + 16 × 4 + 8 (checksum), sem analógico.
pub const MAX_PACKET_BYTES: usize = 84;

const FLAG_CHECKSUM: u8 = 0b01;
const FLAG_ANALOG: u8 = 0b10;
/// Bytes do `u64 ping_us` de Ping e Pong.
const PING_BYTES: usize = 8;

/// Tipo do pacote, primeiro byte do datagrama.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PacketType {
    Input = 0x01,
    ResyncReq = 0x02,
    Ping = 0x03,
    Pong = 0x04,
}

/// Pacote de datagrama decodificado.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct InputPacket {
    pub kind: PacketType,
    /// O frame do input mais novo carregado.
    pub current_frame: Frame,
    /// Fronteira contígua: o último frame do outro lado recebido com todos os
    /// anteriores também recebidos (não o maior recebido), ou [`NO_ACK`].
    pub ack_frame: Frame,
    pub local_advantage: i8,
    /// 1..=16, do (current_frame - n + 1) ao current_frame.
    pub inputs: Vec<Input>,
    /// Flag bit0: (frame, checksum do estado).
    pub checksum: Option<(Frame, u32)>,
    /// Flag bit1: um (lx, ly, rx, ry) por input.
    pub analog: Option<Vec<[i16; 4]>>,
    /// Só Ping e Pong: carimbo de quem mandou o Ping.
    pub ping_us: Option<u64>,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ProtoError {
    #[error("curto demais")]
    Truncated,
    #[error("tipo {0:#x}")]
    UnknownType(u8),
    #[error("input_count {0}")]
    BadCount(u8),
    #[error("flags {0:#x}")]
    BadFlags(u8),
    #[error("controle: {0}")]
    Control(String),
}

/// Mensagens do canal de controle (confiável, ordenado).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub enum Control {
    Hello(Hello),
    Manifest(Manifest),
    /// Convidado sem a ROM local pede a cópia oferecida pelo host (`rom_offer`).
    RequestRom,
    /// Host envia os bytes da ROM oferecida (até `MAX_ROM_OFFER_BYTES`).
    Rom {
        bytes: Vec<u8>,
    },
    // Convidado: tem o conteúdo do manifesto; o host pode servir o estado inicial.
    ContentOk,
    Options(Vec<(String, String)>),
    State {
        frame: Frame,
        bytes: Vec<u8>,
    },
    Ready {
        rtt_us: u32,
    },
    /// Host → convidado: o atraso em vigor (`manual`: escolhido, não pelo
    /// RTT). Convidado → host: um pedido, sempre `manual`.
    InputDelay {
        frames: u8,
        manual: bool,
    },
    Pause {
        on: bool,
        by: u8,
    },
    ResyncReq {
        frame: Frame,
    },
    ResyncState {
        frame: Frame,
        bytes: Vec<u8>,
    },
    /// Convidado para host: pedido para inverter as portas 0 e 1 na partida.
    SwapSidesReq,
    /// Host para convidado: estado da inversão de portas a partir de `effective_frame`.
    SwapSides {
        effective_frame: Frame,
        swapped: bool,
    },
    Bye {
        reason: EndReason,
    },
}

/// Serializa o pacote em `out` (acrescenta; não limpa).
///
/// Só `Input` carrega inputs e extensões; nos demais tipos o `input_count`
/// é 0 e as flags são 0. Mais de 16 inputs são truncados em 16.
pub fn encode(p: &InputPacket, out: &mut Vec<u8>) {
    let is_input = p.kind == PacketType::Input;
    let n = if is_input {
        p.inputs.len().min(MAX_REDUNDANCY)
    } else {
        0
    };
    let mut flags = 0u8;
    if is_input && p.checksum.is_some() {
        flags |= FLAG_CHECKSUM;
    }
    if is_input && p.analog.is_some() {
        flags |= FLAG_ANALOG;
    }
    out.push(p.kind as u8);
    out.push(flags);
    out.extend_from_slice(&p.current_frame.to_le_bytes());
    out.extend_from_slice(&p.ack_frame.to_le_bytes());
    out.push(p.local_advantage as u8);
    out.push(n as u8);
    for input in &p.inputs[..n] {
        out.extend_from_slice(&input.to_le_bytes());
    }
    if flags & FLAG_CHECKSUM != 0 {
        if let Some((frame, sum)) = p.checksum {
            out.extend_from_slice(&frame.to_le_bytes());
            out.extend_from_slice(&sum.to_le_bytes());
        }
    }
    if let Some(analog) = p.analog.as_ref().filter(|_| flags & FLAG_ANALOG != 0) {
        // Um bloco de 4 × i16 por input; falta de entrada vira zero.
        for i in 0..n {
            for v in analog.get(i).copied().unwrap_or([0; 4]) {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    if matches!(p.kind, PacketType::Ping | PacketType::Pong) {
        out.extend_from_slice(&p.ping_us.unwrap_or(0).to_le_bytes());
    }
}

fn le_u32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

/// Lê um datagrama. Nunca entra em pânico.
pub fn decode(bytes: &[u8]) -> Result<InputPacket, ProtoError> {
    if bytes.len() < HEADER_BYTES {
        return Err(ProtoError::Truncated);
    }
    let kind = match bytes[0] {
        0x01 => PacketType::Input,
        0x02 => PacketType::ResyncReq,
        0x03 => PacketType::Ping,
        0x04 => PacketType::Pong,
        other => return Err(ProtoError::UnknownType(other)),
    };
    let flags = bytes[1];
    if flags & !(FLAG_CHECKSUM | FLAG_ANALOG) != 0 {
        return Err(ProtoError::BadFlags(flags));
    }
    let current_frame = le_u32(&bytes[2..6]);
    let ack_frame = le_u32(&bytes[6..10]);
    let local_advantage = bytes[10] as i8;
    let count = bytes[11];
    let n = count as usize;
    let mut packet = InputPacket {
        kind,
        current_frame,
        ack_frame,
        local_advantage,
        inputs: Vec::new(),
        checksum: None,
        analog: None,
        ping_us: None,
    };
    let rest = &bytes[HEADER_BYTES..];

    if kind != PacketType::Input {
        // Ping, Pong e ResyncReq não têm inputs nem extensões.
        if n != 0 {
            return Err(ProtoError::BadCount(count));
        }
        if flags != 0 {
            return Err(ProtoError::BadFlags(flags));
        }
        if matches!(kind, PacketType::Ping | PacketType::Pong) {
            if rest.len() < PING_BYTES {
                return Err(ProtoError::Truncated);
            }
            let mut b = [0u8; 8];
            b.copy_from_slice(&rest[..PING_BYTES]);
            packet.ping_us = Some(u64::from_le_bytes(b));
        }
        return Ok(packet);
    }

    if n == 0 || n > MAX_REDUNDANCY {
        return Err(ProtoError::BadCount(count));
    }
    // Tamanho exigido calculado antes de qualquer alocação.
    let mut need = n * 4;
    if flags & FLAG_CHECKSUM != 0 {
        need += 8;
    }
    if flags & FLAG_ANALOG != 0 {
        need += n * 8;
    }
    if rest.len() < need {
        return Err(ProtoError::Truncated);
    }
    let mut pos = 0;
    packet.inputs = (0..n)
        .map(|i| le_u32(&rest[i * 4..i * 4 + 4]))
        .collect::<Vec<_>>();
    pos += n * 4;
    if flags & FLAG_CHECKSUM != 0 {
        packet.checksum = Some((le_u32(&rest[pos..pos + 4]), le_u32(&rest[pos + 4..pos + 8])));
        pos += 8;
    }
    if flags & FLAG_ANALOG != 0 {
        let analog = (0..n)
            .map(|i| {
                let base = pos + i * 8;
                let mut a = [0i16; 4];
                for (k, v) in a.iter_mut().enumerate() {
                    *v = i16::from_le_bytes([rest[base + k * 2], rest[base + k * 2 + 1]]);
                }
                a
            })
            .collect();
        packet.analog = Some(analog);
    }
    Ok(packet)
}

/// Serializa uma mensagem de controle (bincode 2, configuração padrão).
pub fn encode_control(msg: &Control) -> Vec<u8> {
    // Os tipos de Control são todos serializáveis; falha aqui seria bug do bincode.
    bincode::serde::encode_to_vec(msg, bincode::config::standard()).unwrap_or_default()
}

/// Lê uma mensagem de controle.
pub fn decode_control(bytes: &[u8]) -> Result<Control, ProtoError> {
    bincode::serde::decode_from_slice::<Control, _>(bytes, bincode::config::standard())
        .map(|(msg, _)| msg)
        .map_err(|e| ProtoError::Control(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input_packet(n: usize) -> InputPacket {
        InputPacket {
            kind: PacketType::Input,
            current_frame: 1000,
            ack_frame: 990,
            local_advantage: -3,
            inputs: (0..n as u32).map(|i| 0x0100_0000 + i).collect(),
            checksum: None,
            analog: None,
            ping_us: None,
        }
    }

    #[test]
    fn input_packet_round_trips_with_checksum_and_analog() {
        let mut p = input_packet(4);
        p.checksum = Some((120, 0xDEAD_BEEF));
        p.analog = Some(vec![
            [1, -2, 3, -4],
            [i16::MIN, i16::MAX, 0, 7],
            [0; 4],
            [9, 8, 7, 6],
        ]);
        let mut out = Vec::new();
        encode(&p, &mut out);
        assert_eq!(decode(&out), Ok(p));
    }

    #[test]
    fn header_is_12_bytes_and_16_inputs_with_checksum_is_84() {
        let mut out = Vec::new();
        encode(&input_packet(1), &mut out);
        assert_eq!(out.len(), 16);
        let mut p = input_packet(16);
        p.checksum = Some((60, 1));
        let mut out = Vec::new();
        encode(&p, &mut out);
        assert_eq!(out.len(), 84);
        assert_eq!(out.len(), MAX_PACKET_BYTES);
    }

    #[test]
    fn layout_is_little_endian_and_in_spec_order() {
        let mut p = input_packet(2);
        p.checksum = Some((5, 6));
        let mut out = Vec::new();
        encode(&p, &mut out);
        assert_eq!(out[0], 0x01);
        assert_eq!(out[1], 0b01);
        assert_eq!(&out[2..6], &1000u32.to_le_bytes());
        assert_eq!(&out[6..10], &990u32.to_le_bytes());
        assert_eq!(out[10], (-3i8) as u8);
        assert_eq!(out[11], 2);
        assert_eq!(&out[12..16], &p.inputs[0].to_le_bytes());
        assert_eq!(&out[16..20], &p.inputs[1].to_le_bytes());
        assert_eq!(&out[20..24], &5u32.to_le_bytes());
        assert_eq!(&out[24..28], &6u32.to_le_bytes());
    }

    #[test]
    fn ping_and_pong_carry_the_timestamp() {
        for kind in [PacketType::Ping, PacketType::Pong] {
            let p = InputPacket {
                kind,
                current_frame: 7,
                ack_frame: 6,
                local_advantage: 0,
                inputs: Vec::new(),
                checksum: None,
                analog: None,
                ping_us: Some(123),
            };
            let mut out = Vec::new();
            encode(&p, &mut out);
            assert_eq!(out.len(), 20);
            assert_eq!(decode(&out).map(|d| d.ping_us), Ok(Some(123)));
        }
    }

    #[test]
    fn decode_rejects_garbage_without_panicking() {
        let mut s: u64 = 42;
        let mut next = || {
            s ^= s >> 12;
            s ^= s << 25;
            s ^= s >> 27;
            s.wrapping_mul(0x2545_F491_4F6C_DD1D)
        };
        for _ in 0..10_000 {
            let len = (next() % 101) as usize;
            let bytes: Vec<u8> = (0..len).map(|_| (next() >> 32) as u8).collect();
            let _ = decode(&bytes);
        }

        assert_eq!(decode(&[0x01; 11]), Err(ProtoError::Truncated));
        let header = |t: u8, flags: u8, count: u8| {
            let mut h = vec![t, flags, 0, 0, 0, 0, 0, 0, 0, 0, 0, count];
            h.extend_from_slice(&[0; 8]);
            h
        };
        assert_eq!(
            decode(&header(0x09, 0, 1)),
            Err(ProtoError::UnknownType(0x09))
        );
        assert_eq!(decode(&header(0x01, 0, 0)), Err(ProtoError::BadCount(0)));
        assert_eq!(decode(&header(0x01, 0, 17)), Err(ProtoError::BadCount(17)));
        assert_eq!(
            decode(&header(0x01, 0x04, 1)),
            Err(ProtoError::BadFlags(0x04))
        );
        // 16 inputs declarados, só 8 bytes depois do cabeçalho: 20 no total.
        assert_eq!(decode(&header(0x01, 0, 16)), Err(ProtoError::Truncated));
    }

    #[test]
    fn control_round_trips_and_rejects_garbage() {
        let msgs = vec![
            Control::Hello(Hello {
                protocol_version: 1,
                app_version: "1.0.0".into(),
                os: "windows".into(),
                arch: "x86_64".into(),
                core_id: "snes9x".into(),
                library_version: "1.62".into(),
                serialization_quirks: 0,
                state_size: 1024,
                fps: 60.0,
                sample_rate: 32040.0,
                role: crate::session::Role::Host,
            }),
            Control::Manifest(Manifest {
                system: "snes".into(),
                rom_size: 4,
                crc32: 5,
                md5: "m".into(),
                sha1: None,
                bios: vec![("a.bin".into(), "1".into())],
                rom_offer: true,
            }),
            Control::ContentOk,
            Control::Options(vec![("a".into(), "b".into())]),
            Control::State {
                frame: 9,
                bytes: vec![1, 2, 3],
            },
            Control::Ready { rtt_us: 42_000 },
            Control::InputDelay {
                frames: 3,
                manual: true,
            },
            Control::Pause { on: true, by: 1 },
            Control::ResyncReq { frame: 77 },
            Control::ResyncState {
                frame: 78,
                bytes: vec![9; 10],
            },
            Control::Bye {
                reason: EndReason::Desync,
            },
            Control::Bye {
                reason: EndReason::Incompatible(crate::handshake::Incompatible::Core(
                    "snes9x / bsnes".into(),
                )),
            },
            Control::Bye {
                reason: EndReason::Error(crate::session::ErrorKind::ResyncTimeout),
            },
        ];
        for m in msgs {
            assert_eq!(decode_control(&encode_control(&m)), Ok(m));
        }
        assert!(matches!(
            decode_control(b"\xff\xff\xff"),
            Err(ProtoError::Control(_))
        ));
    }

    #[test]
    fn every_proper_prefix_is_truncated() {
        for with_checksum in [false, true] {
            for with_analog in [false, true] {
                for n in [1usize, 16] {
                    let mut p = input_packet(n);
                    if with_checksum {
                        p.checksum = Some((60, 0xABCD_1234));
                    }
                    if with_analog {
                        p.analog = Some((0..n as i16).map(|i| [i, -i, i + 1, i - 1]).collect());
                    }
                    let mut out = Vec::new();
                    encode(&p, &mut out);
                    assert_eq!(decode(&out), Ok(p));
                    for len in 0..out.len() {
                        assert_eq!(
                            decode(&out[..len]),
                            Err(ProtoError::Truncated),
                            "prefixo de {len} bytes (checksum={with_checksum}, analog={with_analog}, n={n})"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn analog_and_ping_layouts_are_pinned() {
        let mut p = input_packet(2);
        p.checksum = Some((5, 6));
        p.analog = Some(vec![[0x0102, -2, 3, 4], [5, 6, 7, 8]]);
        let mut out = Vec::new();
        encode(&p, &mut out);
        assert_eq!(out[1], 0b11);
        // inputs em 12..20, checksum em 20..28, analógico a partir de 28.
        assert_eq!(out.len(), 12 + 8 + 8 + 16);
        assert_eq!(&out[28..30], &[0x02, 0x01]);
        assert_eq!(&out[30..32], &(-2i16).to_le_bytes());
        assert_eq!(&out[32..34], &3i16.to_le_bytes());
        assert_eq!(&out[34..36], &4i16.to_le_bytes());
        assert_eq!(&out[36..38], &5i16.to_le_bytes());

        let ping = InputPacket {
            kind: PacketType::Ping,
            current_frame: 1,
            ack_frame: 2,
            local_advantage: 0,
            inputs: Vec::new(),
            checksum: None,
            analog: None,
            ping_us: Some(0x0102_0304_0506_0708),
        };
        let mut out = Vec::new();
        encode(&ping, &mut out);
        assert_eq!(out[0], 0x03);
        assert_eq!(out[11], 0);
        assert_eq!(&out[12..20], &[8, 7, 6, 5, 4, 3, 2, 1]);
    }
}
