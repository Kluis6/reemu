//! Filtro de candidatos do SDP da outra ponta: só ficam os candidatos de relay.
//!
//! O assento nunca manda nada ao IP real de quem está do outro lado. Antes de o SDP chegar à
//! biblioteca WebRTC, saem dele as linhas `a=candidate` que não são de relay UDP com IP literal
//! (`host`, `srflx`, `prflx`, mDNS `.local`, TCP), e as de relay além da oitava. Nas de relay que
//! ficam, o `raddr` (o endereço público ou local de onde o relay foi pedido, que o Firefox
//! escreve) vira o endereço não especificado: ninguém vê o IP de ninguém. O resto do SDP fica
//! igual, byte a byte, com a quebra de linha que veio.
// O assento usa este filtro numa tarefa posterior; até lá nada o chama.
#![allow(dead_code)]

use std::net::{IpAddr, SocketAddr};

use crate::relay::MAX_PEERS;

/// Início de uma linha de candidato (RFC 8839, seção 5.1).
const CANDIDATE: &str = "a=candidate:";

/// O SDP filtrado e os endereços de relay que ficaram nele, na ordem do SDP.
///
/// Sem `Debug`: o SDP leva `ice-ufrag`, `ice-pwd` e a impressão digital do DTLS.
pub(crate) struct RelayOnly {
    pub(crate) sdp: String,
    pub(crate) candidates: Vec<SocketAddr>,
}

/// Deixa no SDP só os candidatos de relay: transporte `udp` (sem diferenciar maiúsculas),
/// `typ relay` e endereço IP literal, no máximo [`MAX_PEERS`]. Em cada um que fica, o par
/// `raddr <ip> rport <porta>` vira o endereço não especificado da família do candidato e a porta
/// 0 (`raddr 0.0.0.0 rport 0` no IPv4, `raddr :: rport 0` no IPv6, como o `str0m` escreve os
/// candidatos de relay dele); linha sem `raddr` fica como veio. As demais linhas ficam como
/// vieram, inclusive o `\r\n`.
pub(crate) fn relay_only(sdp: &str) -> RelayOnly {
    let mut filtrado = String::with_capacity(sdp.len());
    let mut candidates = Vec::new();
    for linha in sdp.split_inclusive('\n') {
        let conteudo = linha.trim_end_matches(['\r', '\n']);
        if !conteudo.starts_with(CANDIDATE) {
            filtrado.push_str(linha);
            continue;
        }
        if let Some(endereco) = relay_address(conteudo) {
            if candidates.len() < MAX_PEERS {
                candidates.push(endereco);
                filtrado.push_str(&hide_related_address(conteudo, endereco));
                filtrado.push_str(&linha[conteudo.len()..]);
            }
        }
    }
    RelayOnly {
        sdp: filtrado,
        candidates,
    }
}

/// A linha do candidato com o valor de `raddr` trocado pelo endereço não especificado da família
/// de `candidate` e o de `rport` por `0`. Cada campo sai com o espaço que veio depois dele, então
/// o resto da linha fica byte a byte.
fn hide_related_address(linha: &str, candidate: SocketAddr) -> String {
    let nao_especificado = if candidate.is_ipv4() { "0.0.0.0" } else { "::" };
    let mut saida = String::with_capacity(linha.len());
    let mut chave = "";
    for pedaco in linha.split_inclusive(|c: char| c.is_ascii_whitespace()) {
        let campo = pedaco.trim_end_matches(|c: char| c.is_ascii_whitespace());
        if campo.is_empty() {
            // Espaço repetido: não é campo, e a chave anterior continua valendo.
            saida.push_str(pedaco);
            continue;
        }
        let valor = match chave {
            "raddr" => nao_especificado,
            "rport" => "0",
            _ => campo,
        };
        saida.push_str(valor);
        saida.push_str(&pedaco[campo.len()..]);
        chave = campo;
    }
    saida
}

/// O endereço de uma linha `a=candidate` de relay UDP com IP literal, ou `None` para qualquer
/// outra. Campos: fundação, componente, transporte, prioridade, endereço, porta, `typ`, tipo.
fn relay_address(linha: &str) -> Option<SocketAddr> {
    let mut campos = linha.strip_prefix(CANDIDATE)?.split_ascii_whitespace();
    let _fundacao = campos.next()?;
    let _componente = campos.next()?;
    let transporte = campos.next()?;
    let _prioridade = campos.next()?;
    let endereco = campos.next()?;
    let porta = campos.next()?;
    let typ = campos.next()?;
    let tipo = campos.next()?;
    if !transporte.eq_ignore_ascii_case("udp") || typ != "typ" || tipo != "relay" {
        return None;
    }
    let ip: IpAddr = endereco.parse().ok()?;
    let porta: u16 = porta.parse().ok()?;
    if ip.is_unspecified() || porta == 0 {
        return None;
    }
    Some(SocketAddr::new(ip, porta))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CABECA: &str = "v=0\r\n\
        o=- 4611731400430051336 2 IN IP4 127.0.0.1\r\n\
        s=-\r\n\
        t=0 0\r\n\
        a=group:BUNDLE 0\r\n\
        m=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\n\
        c=IN IP4 0.0.0.0\r\n\
        a=ice-ufrag:Zq7d\r\n\
        a=ice-pwd:pnF0fBoqZsHt9C3VbZkFjGd1\r\n\
        a=fingerprint:sha-256 6B:8B:F0:65:5F:78:E2:51:3B:AC:6F:F3:3F:46:1B:35\r\n\
        a=setup:actpass\r\n\
        a=mid:0\r\n\
        a=sctp-port:5000\r\n";

    const HOST: &str =
        "a=candidate:1 1 udp 2122260223 192.168.0.10 54321 typ host generation 0\r\n";
    const SRFLX: &str = "a=candidate:2 1 udp 1686052607 203.0.113.7 54321 typ srflx \
        raddr 192.168.0.10 rport 54321\r\n";
    const RELAY_V4: &str = "a=candidate:3 1 udp 41885439 198.51.100.9 40000 typ relay \
        raddr 203.0.113.7 rport 54321\r\n";
    /// A linha 3 depois do filtro: o `raddr` real some.
    const RELAY_V4_FILTRADA: &str = "a=candidate:3 1 udp 41885439 198.51.100.9 40000 typ relay \
        raddr 0.0.0.0 rport 0\r\n";
    const TCP: &str = "a=candidate:4 1 tcp 1518280447 192.168.0.10 9 typ host tcptype active\r\n";
    const MDNS: &str = "a=candidate:5 1 udp 2122260223 4f1d2a.local 50000 typ host\r\n";
    const RELAY_V6: &str = "a=candidate:6 1 UDP 41885439 2001:db8::9 40002 typ relay \
        raddr :: rport 0\r\n";
    const PE: &str = "a=end-of-candidates\r\na=max-message-size:262144\r\n";

    #[test]
    fn relay_only_mantem_so_relay_udp() {
        let oferta = [CABECA, HOST, SRFLX, RELAY_V4, TCP, MDNS, RELAY_V6, PE].concat();

        let filtrado = relay_only(&oferta);

        assert_eq!(
            filtrado.candidates,
            vec![
                "198.51.100.9:40000".parse::<SocketAddr>().unwrap(),
                "[2001:db8::9]:40002".parse::<SocketAddr>().unwrap(),
            ]
        );
        assert_eq!(
            filtrado.sdp,
            [CABECA, RELAY_V4_FILTRADA, RELAY_V6, PE].concat()
        );
    }

    #[test]
    fn relay_only_apaga_o_endereco_real_do_raddr() {
        let relay_lan = "a=candidate:7 1 udp 41885439 198.51.100.10 40004 typ relay \
            raddr 192.168.0.10 rport 50000 generation 0\r\n";
        let relay_v6 = "a=candidate:8 1 udp 41885439 2001:db8::10 40006 typ relay \
            raddr 2001:db8::77 rport 50002\r\n";
        let sem_raddr = "a=candidate:9 1 udp 41885439 198.51.100.11 40008 typ relay\r\n";
        let oferta = [
            CABECA, HOST, SRFLX, RELAY_V4, relay_lan, relay_v6, sem_raddr, PE,
        ]
        .concat();

        let filtrado = relay_only(&oferta);

        for real in ["203.0.113.7", "192.168.0.10", "2001:db8::77"] {
            assert!(
                !filtrado.sdp.contains(real),
                "{real} ficou no SDP: {}",
                filtrado.sdp
            );
        }
        // IPv4 vira `0.0.0.0`, IPv6 vira `::`; o resto da linha (inclusive o que vem depois do
        // `rport`) e a linha sem `raddr` ficam como vieram.
        let esperado = [
            CABECA,
            RELAY_V4_FILTRADA,
            "a=candidate:7 1 udp 41885439 198.51.100.10 40004 typ relay \
             raddr 0.0.0.0 rport 0 generation 0\r\n",
            "a=candidate:8 1 udp 41885439 2001:db8::10 40006 typ relay raddr :: rport 0\r\n",
            sem_raddr,
            PE,
        ]
        .concat();
        assert_eq!(filtrado.sdp, esperado);
    }

    #[test]
    fn relay_only_sem_relay_devolve_vazio() {
        let oferta = [CABECA, HOST, SRFLX, TCP, MDNS, PE].concat();

        let filtrado = relay_only(&oferta);

        assert!(filtrado.candidates.is_empty());
        assert_eq!(filtrado.sdp, [CABECA, PE].concat());
    }

    #[test]
    fn relay_only_corta_em_oito() {
        let linhas: Vec<String> = (0..10)
            .map(|i| {
                format!(
                    "a=candidate:{i} 1 udp 41885439 198.51.100.{i} {} typ relay \
                     raddr 0.0.0.0 rport 0\r\n",
                    40000 + i
                )
            })
            .collect();
        let oferta = format!("{CABECA}{}{PE}", linhas.concat());

        let filtrado = relay_only(&oferta);

        let esperados: Vec<SocketAddr> = (0..8)
            .map(|i| format!("198.51.100.{i}:{}", 40000 + i).parse().unwrap())
            .collect();
        assert_eq!(filtrado.candidates, esperados);
        assert_eq!(
            filtrado.sdp,
            format!("{CABECA}{}{PE}", linhas[..8].concat())
        );
    }

    #[test]
    fn relay_only_preserva_quebra_so_com_lf() {
        let oferta = "v=0\na=candidate:1 1 udp 1 192.168.0.10 1 typ host\n\
                      a=candidate:2 1 udp 1 198.51.100.9 40000 typ relay\na=mid:0";

        let filtrado = relay_only(oferta);

        assert_eq!(
            filtrado.sdp,
            "v=0\na=candidate:2 1 udp 1 198.51.100.9 40000 typ relay\na=mid:0"
        );
        assert_eq!(
            filtrado.candidates,
            vec!["198.51.100.9:40000".parse::<SocketAddr>().unwrap()]
        );
    }
}
