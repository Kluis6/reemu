//! Ajudantes partilhados dos testes de integração da `netplay-transport`: o servidor STUN falso e
//! o servidor TURN falso que retransmite de verdade, os dois numa task no loopback.
//!
//! Cada arquivo de teste é um crate próprio e declara `pub mod common;`: com o módulo público, o
//! ajudante que um dos arquivos não usa não vira código morto naquele crate.

pub mod fake_stun;
pub mod fake_turn;
