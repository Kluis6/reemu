//! Filtro de candidatos do SDP da outra ponta: só ficam os candidatos de relay.
//!
//! O assento nunca manda nada ao IP real de quem está do outro lado. Antes de o SDP chegar à
//! biblioteca WebRTC, saem dele as linhas `a=candidate` que não são de relay UDP com IP literal
//! (`host`, `srflx`, `prflx`, mDNS `.local`, TCP), e as de relay além da oitava. O resto do SDP
//! fica igual, byte a byte, com a quebra de linha que veio.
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
/// `typ relay` e endereço IP literal, no máximo [`MAX_PEERS`]. As demais linhas ficam como
/// vieram, inclusive o `\r\n`.
pub(crate) fn relay_only(sdp: &str) -> RelayOnly {
    let mut filtrado = String::with_capacity(sdp.len());
    let mut candidates = Vec::new();
    for linha in sdp.split_inclusive('\n') {
        let conteudo = linha.trim_end_matches(['\r', '\n']);
        if conteudo.starts_with(CANDIDATE) {
            match relay_address(conteudo) {
                Some(endereco) if candidates.len() < MAX_PEERS => candidates.push(endereco),
                _ => continue,
            }
        }
        filtrado.push_str(linha);
    }
    RelayOnly {
        sdp: filtrado,
        candidates,
    }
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
        assert_eq!(filtrado.sdp, [CABECA, RELAY_V4, RELAY_V6, PE].concat());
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
