//! Transporte de internet do netplay entre duas casas.
//!
//! Este crate reúne o que leva o laço de rollback para fora do loopback: o STUN que descobre o
//! endereço público do socket do jogador, o TURN que dá um relay quando o caminho direto não
//! existe, os candidatos e a sonda que escolhe o caminho, o certificado por partida e o QUIC
//! pinado na impressão digital dele, e o link da partida ([`link`]), que junta tudo: o filho
//! chama [`link::prepare`] no `NetplayPrepare` e [`link::connect`] no `NetplayPeer`, e recebe um
//! `netplay_link::Link` igual ao do loopback.

pub mod candidates;
pub mod cert;
pub mod link;
pub mod probe;
pub mod quic;
mod relay_socket;
pub mod stun;
pub mod turn;
