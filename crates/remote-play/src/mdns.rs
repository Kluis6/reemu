//! Descoberta e anúncio mDNS / DNS-SD em Rust puro (RFC 6762 / RFC 6763):
//!
//! - **Descoberta**: consulta `_googlecast._tcp.local.` na rede local (224.0.0.251:5353)
//!   para localizar dispositivos Google Chromecast, Chromecast com Google TV e
//!   TVs com Chromecast integrado.
//! - **Anúncio**: responde consultas e envia anúncios periódicos para:
//!   - `_nvstream._tcp.local.` (descoberta automática pelo Moonlight na Apple TV);
//!   - `_reemu._tcp.local.` (descoberta por clientes Google TV / navegador LAN).

use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const MDNS_MULTICAST_V4: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
pub const MDNS_PORT: u16 = 5353;

pub const SERVICE_GOOGLECAST: &str = "_googlecast._tcp.local";
pub const SERVICE_NVSTREAM: &str = "_nvstream._tcp.local";
pub const SERVICE_REEMU: &str = "_reemu._tcp.local";

const TYPE_A: u16 = 1;
const TYPE_PTR: u16 = 12;
const TYPE_TXT: u16 = 16;
const TYPE_SRV: u16 = 33;
const CLASS_IN: u16 = 1;
const CLASS_IN_FLUSH: u16 = 0x8001;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredChromecast {
    pub id: String,
    pub name: String,
    pub model: String,
    pub host: String,
    pub port: u16,
    pub status_text: String,
}

#[derive(Debug, Clone)]
pub struct ServiceAnnouncement {
    pub service_type: String,
    pub instance_name: String,
    pub host_label: String,
    pub ip: Ipv4Addr,
    pub port: u16,
    pub txt: Vec<(String, String)>,
}

/// Faz uma varredura ativa por dispositivos `_googlecast._tcp.local.` na LAN.
pub fn discover_chromecasts(timeout: Duration) -> Vec<DiscoveredChromecast> {
    let Ok(sock) = create_mdns_socket() else {
        log::warn!("remote-play: falha ao abrir socket mDNS para busca de Chromecasts");
        return Vec::new();
    };
    let _ = sock.set_read_timeout(Some(Duration::from_millis(120)));

    let query = build_ptr_query(SERVICE_GOOGLECAST);
    let dest = SocketAddr::V4(SocketAddrV4::new(MDNS_MULTICAST_V4, MDNS_PORT));
    let _ = sock.send_to(&query, dest);

    let deadline = Instant::now() + timeout;
    let mut resent = false;
    let mut acc = DiscoveryAccumulator::default();
    let mut buf = [0u8; 4096];

    while Instant::now() < deadline {
        if !resent && deadline.saturating_duration_since(Instant::now()) < timeout / 2 {
            let _ = sock.send_to(&query, dest);
            resent = true;
        }
        match sock.recv_from(&mut buf) {
            Ok((n, src)) => {
                acc.ingest_packet(&buf[..n], src);
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(_) => break,
        }
    }

    acc.into_chromecasts()
}

/// Loop bloqueante (rodar em thread dedicada) que anuncia os serviços mDNS do
/// ReEmu e responde consultas PTR na LAN até `stop` ficar `true`.
pub fn run_mdns_advertiser(announcements: Vec<ServiceAnnouncement>, stop: Arc<AtomicBool>) {
    let Ok(sock) = create_mdns_socket() else {
        log::warn!("remote-play: não foi possível abrir socket mDNS advertiser (porta 5353)");
        return;
    };
    let _ = sock.set_read_timeout(Some(Duration::from_millis(350)));
    let dest = SocketAddr::V4(SocketAddrV4::new(MDNS_MULTICAST_V4, MDNS_PORT));

    let packets: Vec<(String, Vec<u8>)> = announcements
        .iter()
        .map(|a| {
            (
                a.service_type.to_ascii_lowercase(),
                build_service_announcement(a, 120),
            )
        })
        .collect();

    // Envia burst inicial (RFC 6762 recomenda 2-3 envios no boot).
    for (_, pkt) in &packets {
        let _ = sock.send_to(pkt, dest);
    }
    let mut last_broadcast = Instant::now();
    let mut buf = [0u8; 2048];

    while !stop.load(Ordering::Relaxed) {
        if last_broadcast.elapsed() >= Duration::from_secs(45) {
            for (_, pkt) in &packets {
                let _ = sock.send_to(pkt, dest);
            }
            last_broadcast = Instant::now();
        }
        match sock.recv_from(&mut buf) {
            Ok((n, _)) => {
                let questions = parse_question_names(&buf[..n]);
                for q in questions {
                    let ql = q.to_ascii_lowercase();
                    for (svc, pkt) in &packets {
                        if ql == *svc || ql == "_services._dns-sd._udp.local" {
                            let _ = sock.send_to(pkt, dest);
                        }
                    }
                }
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(_) => std::thread::sleep(Duration::from_millis(250)),
        }
    }

    // Goodbye (TTL = 0) ao desligar.
    for a in &announcements {
        let bye = build_service_announcement(a, 0);
        let _ = sock.send_to(&bye, dest);
    }
}

fn create_mdns_socket() -> std::io::Result<std::net::UdpSocket> {
    let sock = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    sock.set_reuse_address(true)?;
    #[cfg(all(unix, not(target_os = "solaris"), not(target_os = "illumos")))]
    {
        let _ = sock.set_reuse_port(true);
    }
    let bind_addr = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, MDNS_PORT);
    // Se a porta 5353 não puder ser vinculada exclusivamente, cai em porta efêmera
    // (ainda funciona perfeitamente para discovery/send).
    if sock.bind(&bind_addr.into()).is_err() {
        let fallback = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0);
        sock.bind(&fallback.into())?;
    }
    let _ = sock.join_multicast_v4(&MDNS_MULTICAST_V4, &Ipv4Addr::UNSPECIFIED);
    let _ = sock.set_multicast_ttl_v4(255);
    let _ = sock.set_multicast_loop_v4(true);
    Ok(sock.into())
}

pub fn build_ptr_query(service: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    // Header: ID=0, Flags=0, QDCOUNT=1, AN=0, NS=0, AR=0
    out.extend_from_slice(&[0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    write_dns_name(&mut out, service);
    out.extend_from_slice(&TYPE_PTR.to_be_bytes());
    out.extend_from_slice(&CLASS_IN.to_be_bytes());
    out
}

pub fn build_service_announcement(ann: &ServiceAnnouncement, ttl: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(256);
    let instance_fqdn = format!(
        "{}.{}",
        sanitize_label(&ann.instance_name),
        ann.service_type
    );
    let host_fqdn = format!("{}.local", sanitize_label(&ann.host_label));

    // Header: QR=1, AA=1 (0x8400), QD=0, AN=4 (PTR + SRV + TXT + A)
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&0x8400u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&4u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());

    // 1. PTR: _svc._tcp.local -> Instance._svc._tcp.local
    let mut ptr_rdata = Vec::new();
    write_dns_name(&mut ptr_rdata, &instance_fqdn);
    write_rr(
        &mut out,
        &ann.service_type,
        TYPE_PTR,
        CLASS_IN,
        ttl,
        &ptr_rdata,
    );

    // 2. SRV: Instance -> priority 0, weight 0, port, host.local
    let mut srv_rdata = Vec::new();
    srv_rdata.extend_from_slice(&0u16.to_be_bytes());
    srv_rdata.extend_from_slice(&0u16.to_be_bytes());
    srv_rdata.extend_from_slice(&ann.port.to_be_bytes());
    write_dns_name(&mut srv_rdata, &host_fqdn);
    write_rr(
        &mut out,
        &instance_fqdn,
        TYPE_SRV,
        CLASS_IN_FLUSH,
        ttl,
        &srv_rdata,
    );

    // 3. TXT: key=val
    let mut txt_rdata = Vec::new();
    if ann.txt.is_empty() {
        txt_rdata.push(0);
    } else {
        for (k, v) in &ann.txt {
            let entry = format!("{k}={v}");
            let b = entry.as_bytes();
            if b.len() < 255 {
                txt_rdata.push(b.len() as u8);
                txt_rdata.extend_from_slice(b);
            }
        }
    }
    write_rr(
        &mut out,
        &instance_fqdn,
        TYPE_TXT,
        CLASS_IN_FLUSH,
        ttl,
        &txt_rdata,
    );

    // 4. A: host.local -> IPv4
    write_rr(
        &mut out,
        &host_fqdn,
        TYPE_A,
        CLASS_IN_FLUSH,
        ttl,
        &ann.ip.octets(),
    );

    out
}

fn sanitize_label(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == ' ' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('-');
    if trimmed.is_empty() {
        "ReEmu".to_owned()
    } else {
        trimmed.chars().take(48).collect()
    }
}

fn write_rr(out: &mut Vec<u8>, name: &str, rtype: u16, class: u16, ttl: u32, rdata: &[u8]) {
    write_dns_name(out, name);
    out.extend_from_slice(&rtype.to_be_bytes());
    out.extend_from_slice(&class.to_be_bytes());
    out.extend_from_slice(&ttl.to_be_bytes());
    out.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
    out.extend_from_slice(rdata);
}

fn write_dns_name(out: &mut Vec<u8>, name: &str) {
    for label in name.trim_end_matches('.').split('.') {
        if label.is_empty() {
            continue;
        }
        let b = label.as_bytes();
        let len = b.len().min(63);
        out.push(len as u8);
        out.extend_from_slice(&b[..len]);
    }
    out.push(0);
}

fn read_dns_name(pkt: &[u8], pos: &mut usize) -> Option<String> {
    let mut labels = Vec::new();
    let mut cur = *pos;
    let mut jumped = false;
    let mut jumps = 0u8;

    loop {
        if cur >= pkt.len() || jumps > 12 {
            return None;
        }
        let len = pkt[cur];
        if len == 0 {
            cur += 1;
            if !jumped {
                *pos = cur;
            }
            break;
        }
        if (len & 0xC0) == 0xC0 {
            if cur + 1 >= pkt.len() {
                return None;
            }
            let ptr = (((len & 0x3F) as usize) << 8) | (pkt[cur + 1] as usize);
            if !jumped {
                *pos = cur + 2;
                jumped = true;
            }
            cur = ptr;
            jumps += 1;
            continue;
        }
        let n = len as usize;
        cur += 1;
        if cur + n > pkt.len() {
            return None;
        }
        labels.push(String::from_utf8_lossy(&pkt[cur..cur + n]).into_owned());
        cur += n;
        if !jumped {
            *pos = cur;
        }
    }

    Some(labels.join("."))
}

fn parse_question_names(pkt: &[u8]) -> Vec<String> {
    if pkt.len() < 12 {
        return Vec::new();
    }
    let flags = u16::from_be_bytes([pkt[2], pkt[3]]);
    // QR bit == 0 significa query
    if (flags & 0x8000) != 0 {
        return Vec::new();
    }
    let qdcount = u16::from_be_bytes([pkt[4], pkt[5]]);
    let mut pos = 12usize;
    let mut out = Vec::new();
    for _ in 0..qdcount {
        let Some(name) = read_dns_name(pkt, &mut pos) else {
            break;
        };
        if pos + 4 > pkt.len() {
            break;
        }
        pos += 4;
        out.push(name);
    }
    out
}

#[derive(Default)]
struct DiscoveryAccumulator {
    /// instance_fqdn -> (target_host, port)
    srvs: HashMap<String, (String, u16)>,
    /// instance_fqdn -> TXT key/values
    txts: HashMap<String, HashMap<String, String>>,
    /// host_fqdn (lowercase) -> IPv4
    ips: HashMap<String, Ipv4Addr>,
    /// instance_fqdn -> source IP fallback
    src_ips: HashMap<String, Ipv4Addr>,
}

impl DiscoveryAccumulator {
    fn ingest_packet(&mut self, pkt: &[u8], src: SocketAddr) {
        if pkt.len() < 12 {
            return;
        }
        let qd = u16::from_be_bytes([pkt[4], pkt[5]]);
        let an = u16::from_be_bytes([pkt[6], pkt[7]]);
        let ns = u16::from_be_bytes([pkt[8], pkt[9]]);
        let ar = u16::from_be_bytes([pkt[10], pkt[11]]);

        let mut pos = 12usize;
        for _ in 0..qd {
            if read_dns_name(pkt, &mut pos).is_none() || pos + 4 > pkt.len() {
                return;
            }
            pos += 4;
        }

        let total_rr = an.saturating_add(ns).saturating_add(ar);
        for _ in 0..total_rr {
            let Some(name) = read_dns_name(pkt, &mut pos) else {
                break;
            };
            if pos + 10 > pkt.len() {
                break;
            }
            let rtype = u16::from_be_bytes([pkt[pos], pkt[pos + 1]]);
            let rdlen = u16::from_be_bytes([pkt[pos + 8], pkt[pos + 9]]) as usize;
            pos += 10;
            if pos + rdlen > pkt.len() {
                break;
            }
            let rdata_start = pos;
            let rdata = &pkt[pos..pos + rdlen];
            pos += rdlen;

            let name_lc = name.to_ascii_lowercase();
            match rtype {
                TYPE_SRV if name_lc.ends_with(SERVICE_GOOGLECAST) && rdlen >= 6 => {
                    let port = u16::from_be_bytes([rdata[4], rdata[5]]);
                    let mut tpos = rdata_start + 6;
                    if let Some(target) = read_dns_name(pkt, &mut tpos) {
                        self.srvs
                            .insert(name_lc.clone(), (target.to_ascii_lowercase(), port));
                        if let SocketAddr::V4(v4) = src {
                            self.src_ips.insert(name_lc, *v4.ip());
                        }
                    }
                }
                TYPE_TXT if name_lc.ends_with(SERVICE_GOOGLECAST) => {
                    let map = self.txts.entry(name_lc.clone()).or_default();
                    let mut p = 0usize;
                    while p < rdata.len() {
                        let l = rdata[p] as usize;
                        p += 1;
                        if p + l > rdata.len() {
                            break;
                        }
                        let s = String::from_utf8_lossy(&rdata[p..p + l]);
                        if let Some((k, v)) = s.split_once('=') {
                            map.insert(k.to_owned(), v.to_owned());
                        }
                        p += l;
                    }
                    if let SocketAddr::V4(v4) = src {
                        self.src_ips.entry(name_lc).or_insert(*v4.ip());
                    }
                }
                TYPE_A if rdlen == 4 => {
                    let ip = Ipv4Addr::new(rdata[0], rdata[1], rdata[2], rdata[3]);
                    self.ips.insert(name_lc, ip);
                }
                _ => {}
            }
        }
    }

    fn into_chromecasts(self) -> Vec<DiscoveredChromecast> {
        let mut out = Vec::new();
        for (instance, (target, port)) in &self.srvs {
            let Some(ip) = self
                .ips
                .get(target)
                .copied()
                .or_else(|| self.src_ips.get(instance).copied())
            else {
                continue;
            };
            let txt = self.txts.get(instance);
            let id = txt
                .and_then(|t| t.get("id"))
                .cloned()
                .unwrap_or_else(|| format!("{ip}:{port}"));
            let name = txt.and_then(|t| t.get("fn")).cloned().unwrap_or_else(|| {
                instance
                    .split('.')
                    .next()
                    .unwrap_or("Chromecast")
                    .to_owned()
            });
            let model = txt
                .and_then(|t| t.get("md"))
                .cloned()
                .unwrap_or_else(|| "Google Cast".to_owned());
            let status_text = txt.and_then(|t| t.get("rs")).cloned().unwrap_or_default();

            out.push(DiscoveredChromecast {
                id,
                name,
                model,
                host: ip.to_string(),
                port: *port,
                status_text,
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out.dedup_by(|a, b| a.id == b.id);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mdns_announcement_roundtrip_chromecast() {
        let ann = ServiceAnnouncement {
            service_type: SERVICE_GOOGLECAST.to_owned(),
            instance_name: "Chromecast Sala".to_owned(),
            host_label: "chromecast-sala".to_owned(),
            ip: Ipv4Addr::new(192, 168, 1, 55),
            port: 8009,
            txt: vec![
                ("id".into(), "abc123".into()),
                ("fn".into(), "TV da Sala".into()),
                ("md".into(), "Chromecast with Google TV".into()),
            ],
        };
        let pkt = build_service_announcement(&ann, 120);
        let mut acc = DiscoveryAccumulator::default();
        acc.ingest_packet(
            &pkt,
            SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, 55), 5353)),
        );
        let found = acc.into_chromecasts();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "abc123");
        assert_eq!(found[0].name, "TV da Sala");
        assert_eq!(found[0].model, "Chromecast with Google TV");
        assert_eq!(found[0].host, "192.168.1.55");
        assert_eq!(found[0].port, 8009);
    }

    #[test]
    fn mdns_ptr_query_parses_question() {
        let q = build_ptr_query(SERVICE_NVSTREAM);
        let names = parse_question_names(&q);
        assert_eq!(names, vec![SERVICE_NVSTREAM.to_owned()]);
    }
}
