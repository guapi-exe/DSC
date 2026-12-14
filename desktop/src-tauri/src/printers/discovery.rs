//! Bounded, credential-free IPv4 LAN service discovery. Advertisements are hints,
//! never identity or authentication proof. No HTTP fetches or subnet port scans.
use serde::Serialize;
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    collections::{BTreeMap, HashMap},
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrinterDiscoveryCandidate {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub address: String,
    pub serial: String,
    pub model: String,
    pub source: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrinterDiscoveryResult {
    pub scan_id: String,
    pub candidates: Vec<PrinterDiscoveryCandidate>,
    pub cancelled: bool,
    pub warnings: Vec<String>,
}
#[derive(Default)]
pub struct DiscoveryManager(Mutex<Option<(String, Arc<AtomicBool>)>>);
impl DiscoveryManager {
    pub fn begin(&self, id: &str, timeout: u64) -> Result<Arc<AtomicBool>, String> {
        if id.is_empty()
            || id.len() > 64
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || !(1000..=15000).contains(&timeout)
        {
            return Err("扫描参数无效（时限 1–15 秒）".into());
        }
        let mut active = self.0.lock().map_err(|_| "扫描状态不可用")?;
        if active.is_some() {
            return Err("已有打印机扫描正在进行".into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *active = Some((id.into(), cancel.clone()));
        Ok(cancel)
    }
    pub fn cancel(&self, id: &str) -> bool {
        self.0
            .lock()
            .ok()
            .and_then(|a| {
                a.as_ref().filter(|(key, _)| key == id).map(|(_, c)| {
                    c.store(true, Ordering::Relaxed);
                    true
                })
            })
            .unwrap_or(false)
    }
    pub fn finish(&self, id: &str) {
        if let Ok(mut a) = self.0.lock() {
            if a.as_ref().is_some_and(|(key, _)| key == id) {
                *a = None;
            }
        }
    }
}
pub(super) fn local_ip(ip: Ipv4Addr) -> bool {
    (ip.is_private() || ip.is_link_local()) && ip.octets()[3] != 255 && ip.octets()[3] != 0
}
fn on_link(ip: Ipv4Addr, interfaces: &[(Ipv4Addr, Ipv4Addr)]) -> bool {
    local_ip(ip)
        && interfaces.iter().any(|(host, mask)| {
            u32::from(ip) & u32::from(*mask) == u32::from(*host) & u32::from(*mask)
        })
}
fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(128).collect()
}
fn ssdp(data: &[u8], source: Ipv4Addr) -> Option<PrinterDiscoveryCandidate> {
    let text = std::str::from_utf8(data).ok()?;
    if !text.starts_with("NOTIFY * HTTP/1.1\r\n") && !text.starts_with("HTTP/1.1 200 OK\r\n") {
        return None;
    }
    let mut h = HashMap::new();
    for line in text.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim().to_ascii_lowercase();
            if h.insert(k, v.trim()).is_some() {
                return None;
            }
        }
    }
    let model = *h.get("devmodel.bambu.com")?;
    if model.is_empty() || h.get("nts").is_some_and(|v| *v == "ssdp:byebye") {
        return None;
    }
    let serial = *h.get("usn")?;
    if serial.is_empty()
        || serial.len() > 64
        || !serial
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    let location = h.get("location")?.parse::<Ipv4Addr>().ok()?;
    if location != source || !local_ip(source) {
        return None;
    }
    Some(PrinterDiscoveryCandidate {
        id: format!("bambu-{source}"),
        kind: "bambu".into(),
        name: clean(h.get("devname.bambu.com").copied().unwrap_or("Bambu")),
        address: source.to_string(),
        serial: serial.into(),
        model: clean(model),
        source: "ssdp".into(),
    })
}
fn u16_at(b: &[u8], p: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(p..p + 2)?.try_into().ok()?))
}
// Bounded compression traversal; cycles, oversized names and malformed packets fail closed.
fn name(b: &[u8], pos: &mut usize) -> Option<String> {
    let mut p = *pos;
    let mut jumped = false;
    let mut out = Vec::new();
    let mut size = 0;
    for _ in 0..64 {
        let n = *b.get(p)?;
        p += 1;
        if n == 0 {
            if !jumped {
                *pos = p;
            }
            return Some(out.join(".").to_ascii_lowercase());
        }
        if n & 0xc0 == 0xc0 {
            let target = (((n & 0x3f) as usize) << 8) | *b.get(p)? as usize;
            if !jumped {
                *pos = p + 1;
                jumped = true;
            }
            if target >= p - 1 {
                return None;
            }
            p = target;
            continue;
        }
        if n > 63 {
            return None;
        }
        let label = std::str::from_utf8(b.get(p..p + n as usize)?).ok()?;
        size += n as usize + 1;
        if size > 255 || label.chars().any(|c| c.is_control()) {
            return None;
        }
        out.push(label.to_string());
        p += n as usize;
    }
    None
}
#[derive(Default)]
struct DnsCache {
    services: BTreeMap<String, (String, u16)>,
    addresses: BTreeMap<String, Ipv4Addr>,
    paths: BTreeMap<String, String>,
}
impl DnsCache {
    fn ingest(&mut self, b: &[u8], source: Ipv4Addr) {
        if b.len() < 12 || u16_at(b, 2).unwrap_or(0) & 0x800f != 0x8000 {
            return;
        }
        let mut p = 12;
        let q = u16_at(b, 4).unwrap_or(0);
        if q > 32 {
            return;
        }
        for _ in 0..q {
            if name(b, &mut p).is_none() {
                return;
            }
            p += 4;
            if p > b.len() {
                return;
            }
        }
        let count = (6..=10)
            .step_by(2)
            .map(|i| u16_at(b, i).unwrap_or(0) as usize)
            .sum::<usize>();
        if count > 256 {
            return;
        }
        for _ in 0..count {
            let Some(owner) = name(b, &mut p) else {
                return;
            };
            let Some(typ) = u16_at(b, p) else {
                return;
            };
            let Some(len) = u16_at(b, p + 8) else {
                return;
            };
            let Some(header) = b.get(p..p + 10) else {
                return;
            };
            let alive = header[4..8] != [0, 0, 0, 0];
            let internet_class = u16_at(header, 2).unwrap_or(0) & 0x7fff == 1;
            p += 10;
            let end = p + len as usize;
            if end > b.len() {
                return;
            }
            if !internet_class {
                p = end;
                continue;
            }
            if !alive {
                self.services.remove(&owner);
                self.addresses.remove(&owner);
                self.paths.remove(&owner);
                p = end;
                continue;
            }
            if typ == 1 && len == 4 {
                let ip = Ipv4Addr::new(b[p], b[p + 1], b[p + 2], b[p + 3]);
                if ip == source && self.addresses.len() < 256 {
                    self.addresses.insert(owner, ip);
                }
            } else if typ == 33
                && len >= 7
                && (owner.ends_with("._moonraker._tcp.local")
                    || owner.ends_with("._octoprint._tcp.local"))
            {
                let port = u16_at(b, p + 4).unwrap_or(0);
                let mut at = p + 6;
                if let Some(host) = name(b, &mut at) {
                    if port > 0
                        && at <= end
                        && host.ends_with(".local")
                        && self.services.len() < 256
                    {
                        self.services.insert(owner, (host, port));
                    }
                }
            } else if typ == 16 {
                let mut at = p;
                while at < end {
                    let n = b[at] as usize;
                    at += 1;
                    if at + n > end {
                        break;
                    }
                    if let Ok(txt) = std::str::from_utf8(&b[at..at + n]) {
                        if let Some(path) = txt.strip_prefix("path=") {
                            if safe_path(path) && self.paths.len() < 256 {
                                self.paths.insert(owner.clone(), path.into());
                            }
                        }
                    }
                    at += n;
                }
            }
            p = end;
        }
    }
    fn candidates(&self) -> Vec<PrinterDiscoveryCandidate> {
        self.services
            .iter()
            .filter_map(|(instance, (host, port))| {
                let ip = self.addresses.get(host)?;
                let kind = if instance.ends_with("._moonraker._tcp.local") {
                    "moonraker"
                } else {
                    "octoprint"
                };
                let path = self.paths.get(instance).map(String::as_str).unwrap_or("");
                Some(PrinterDiscoveryCandidate {
                    id: format!("{kind}-{ip}-{port}-{path}"),
                    kind: kind.into(),
                    name: clean(instance.split("._").next().unwrap_or(kind)),
                    address: format!("http://{ip}:{port}{}", path.trim_end_matches('/')),
                    serial: String::new(),
                    model: String::new(),
                    source: "mdns".into(),
                })
            })
            .collect()
    }
}
fn safe_path(path: &str) -> bool {
    path.len() <= 256
        && path.starts_with('/')
        && !path.starts_with("//")
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-_.~".contains(&b))
        && !path.split('/').any(|p| p == ".." || p == ".")
}
fn query() -> Vec<u8> {
    let mut b = vec![0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0];
    for service in ["_moonraker._tcp.local", "_octoprint._tcp.local"] {
        for label in service.split('.') {
            b.push(label.len() as u8);
            b.extend(label.bytes());
        }
        b.extend([0, 0, 12, 0, 1]);
    }
    b
}
fn listener(
    port: u16,
    group: Ipv4Addr,
    interfaces: &[(Ipv4Addr, Ipv4Addr)],
) -> std::io::Result<UdpSocket> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)).into())?;
    for (ip, _) in interfaces {
        let _ = s.join_multicast_v4(&group, ip);
    }
    s.set_nonblocking(true)?;
    Ok(s.into())
}
pub fn scan(scan_id: String, timeout_ms: u64, cancel: Arc<AtomicBool>) -> PrinterDiscoveryResult {
    let mut result = PrinterDiscoveryResult {
        scan_id,
        candidates: vec![],
        cancelled: false,
        warnings: vec![],
    };
    let interfaces = super::discovery_interfaces::interfaces();
    if interfaces.is_empty() {
        result
            .warnings
            .push("没有可用的 IPv4 局域网网卡；可手动填写地址".into());
        return result;
    }
    let ssdp_group = Ipv4Addr::new(239, 255, 255, 250);
    let mdns_group = Ipv4Addr::new(224, 0, 0, 251);
    let mut sockets = vec![];
    for (port, group) in [(1990, ssdp_group), (2021, ssdp_group), (5353, mdns_group)] {
        match listener(port, group, &interfaces) {
            Ok(s) => sockets.push((s, port == 5353)),
            Err(_) => result.warnings.push(format!(
                "UDP {port} 监听不可用，可能被其他程序占用；可关闭相关程序后重试"
            )),
        }
    }
    for (ip, _) in &interfaces {
        if let Ok(s) = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)) {
            if s.bind(&SocketAddr::from((*ip, 0)).into()).is_ok() {
                let _ = s.set_multicast_if_v4(ip);
                let _ = s.set_multicast_ttl_v4(1);
                let _ = s.set_nonblocking(true);
                let s: UdpSocket = s.into();
                let _ = s.send_to(&query(), (mdns_group, 5353));
                for port in [1990, 2021] {
                    let request=format!("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:{port}\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: urn:bambulab-com:device:3dprinter:1\r\n\r\n");
                    let _ = s.send_to(request.as_bytes(), (ssdp_group, port));
                }
                sockets.push((s, false));
            }
        }
    }
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    result.candidates = collect(&sockets, &interfaces, deadline, &cancel);
    result.cancelled = cancel.load(Ordering::Relaxed);
    result
}
fn collect(
    sockets: &[(UdpSocket, bool)],
    interfaces: &[(Ipv4Addr, Ipv4Addr)],
    deadline: Instant,
    cancel: &AtomicBool,
) -> Vec<PrinterDiscoveryCandidate> {
    let mut found = BTreeMap::new();
    let mut dns = DnsCache::default();
    let mut buffer = [0u8; 9000];
    while Instant::now() < deadline && !cancel.load(Ordering::Relaxed) {
        for (s, is_dns) in sockets {
            for _ in 0..32 {
                if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
                    break;
                }
                match s.recv_from(&mut buffer) {
                    Ok((n, SocketAddr::V4(peer)))
                        if n < buffer.len() && on_link(*peer.ip(), interfaces) =>
                    {
                        let b = &buffer[..n];
                        if *is_dns || peer.port() == 5353 {
                            dns.ingest(b, *peer.ip());
                        } else if let Some(c) = ssdp(b, *peer.ip()) {
                            if found.len() < 128 {
                                found.insert(c.id.clone(), c);
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    for c in dns.candidates() {
        if found.len() < 128 {
            found.insert(c.id.clone(), c);
        }
    }
    found.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn encode_name(s: &str) -> Vec<u8> {
        let mut b = vec![];
        for l in s.split('.') {
            b.push(l.len() as u8);
            b.extend(l.bytes());
        }
        b.push(0);
        b
    }
    fn record(owner: &str, typ: u16, data: &[u8]) -> Vec<u8> {
        let mut b = encode_name(owner);
        b.extend(typ.to_be_bytes());
        b.extend([0, 1, 0, 0, 0, 120]);
        b.extend((data.len() as u16).to_be_bytes());
        b.extend(data);
        b
    }
    fn packet(records: Vec<Vec<u8>>) -> Vec<u8> {
        let mut b = vec![0, 0, 0x84, 0, 0, 0];
        b.extend((records.len() as u16).to_be_bytes());
        b.extend([0, 0, 0, 0]);
        for r in records {
            b.extend(r);
        }
        b
    }
    #[test]
    fn receive_loop_exits_on_deadline_and_cancellation_without_network() {
        let started = Instant::now();
        assert!(collect(
            &[],
            &[],
            started + Duration::from_millis(40),
            &AtomicBool::new(false)
        )
        .is_empty());
        assert!(started.elapsed() >= Duration::from_millis(40));
        assert!(started.elapsed() < Duration::from_millis(500));
        let started = Instant::now();
        assert!(collect(
            &[],
            &[],
            started + Duration::from_secs(15),
            &AtomicBool::new(true)
        )
        .is_empty());
        assert!(started.elapsed() < Duration::from_millis(100));
    }
    #[test]
    fn ssdp_rejects_redirects_duplicates_and_bad_identity() {
        let ip = Ipv4Addr::new(192, 168, 1, 20);
        let msg="NOTIFY * HTTP/1.1\r\nLocation: 192.168.1.20\r\nUSN: 01ABC123\r\nDevModel.bambu.com: BL-P001\r\nDevName.bambu.com: Desk\r\n\r\n";
        assert_eq!(ssdp(msg.as_bytes(), ip).unwrap().serial, "01ABC123");
        assert!(ssdp(msg.replace("192.168.1.20", "8.8.8.8").as_bytes(), ip).is_none());
        assert!(ssdp(format!("{msg}USN: other\r\n").as_bytes(), ip).is_none());
        assert!(ssdp(msg.replace("01ABC123", "bad/serial").as_bytes(), ip).is_none());
        assert!(ssdp(
            msg.replace("192.168.1.20", "http://192.168.1.20/redirect")
                .as_bytes(),
            ip
        )
        .is_none());
    }
    #[test]
    fn mdns_merges_split_records_deduplicates_and_preserves_safe_path() {
        let ip = Ipv4Addr::new(192, 168, 1, 20);
        let owner = "Printer._octoprint._tcp.local";
        let mut srv = vec![0, 0, 0, 0, 0x13, 0x88];
        srv.extend(encode_name("printer.local"));
        let services = packet(vec![
            record(owner, 33, &srv),
            record(owner, 16, b"\x0cpath=/octopi"),
        ]);
        let addresses = packet(vec![record("printer.local", 1, &ip.octets())]);
        let mut cache = DnsCache::default();
        cache.ingest(&services, ip);
        assert!(cache.candidates().is_empty());
        cache.ingest(&addresses, ip);
        cache.ingest(&services, ip);
        assert_eq!(cache.candidates().len(), 1);
        assert_eq!(
            cache.candidates()[0].address,
            "http://192.168.1.20:5000/octopi"
        );
        let mut forged = DnsCache::default();
        forged.ingest(&services, ip);
        forged.ingest(&addresses, Ipv4Addr::new(192, 168, 1, 21));
        assert!(forged.candidates().is_empty());
        let generic = packet(vec![record("Printer._http._tcp.local", 33, &srv)]);
        let mut c = DnsCache::default();
        c.ingest(&generic, ip);
        c.ingest(&addresses, ip);
        assert!(c.candidates().is_empty());
    }
    #[test]
    fn malformed_dns_and_paths_are_bounded() {
        assert!(name(&[0xc0, 0], &mut 0).is_none());
        assert!(name(&[63, 1], &mut 0).is_none());
        for p in [
            "//evil",
            "/../evil",
            "/x?token=a",
            "/x#y",
            "/x%2f..",
            "https://evil",
        ] {
            assert!(!safe_path(p));
        }
        let mut c = DnsCache::default();
        for n in 0..256 {
            c.ingest(&vec![0xff; n], Ipv4Addr::new(10, 0, 0, 2));
        }
        assert!(c.candidates().is_empty());
    }
    #[test]
    fn cancellation_is_scoped_and_timeout_is_validated() {
        let manager = DiscoveryManager::default();
        assert!(manager.begin("x", 999).is_err());
        assert!(manager.begin("x", 15001).is_err());
        assert!(manager.begin("../x", 6000).is_err());
        let flag = manager.begin("scan-1", 1000).unwrap();
        assert!(manager.begin("scan-2", 1000).is_err());
        assert!(!manager.cancel("stale"));
        assert!(!flag.load(Ordering::Relaxed));
        assert!(manager.cancel("scan-1"));
        assert!(flag.load(Ordering::Relaxed));
        manager.finish("stale");
        assert!(manager.begin("scan-2", 1000).is_err());
        manager.finish("scan-1");
        assert!(manager.begin("scan-2", 1000).is_ok());
    }
    #[test]
    fn local_subnet_filter_rejects_public_and_other_networks() {
        let interfaces = [(
            Ipv4Addr::new(192, 168, 1, 2),
            Ipv4Addr::new(255, 255, 255, 0),
        )];
        assert!(on_link(Ipv4Addr::new(192, 168, 1, 5), &interfaces));
        for ip in [
            Ipv4Addr::new(8, 8, 8, 8),
            Ipv4Addr::LOCALHOST,
            Ipv4Addr::new(192, 168, 2, 5),
            Ipv4Addr::new(192, 168, 1, 255),
        ] {
            assert!(!on_link(ip, &interfaces));
        }
    }
}
