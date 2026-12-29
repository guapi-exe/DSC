//! Bounded LAN discovery and screen-code pairing. No subnet scanning or token files.
use crate::{
    app_settings::SettingsManager,
    model::{AppState, DeviceInfo, Result},
    device_sync,
    network, secrets, Backend,
};
use chrono::Utc;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
use tauri::State;

const MAX_KNOWN: usize = 16;
const DISCOVERY_SECONDS: u64 = 3;
static CONFIG_LOCK: Mutex<()> = Mutex::new(());
static AUTO_SUPPRESSED: AtomicBool = AtomicBool::new(false);
static HEALTH_FAILURES: OnceLock<Mutex<BTreeMap<PathBuf, HealthFailures>>> = OnceLock::new();
// Healthy sessions need no extra traffic. Recheck a single missed heartbeat
// sooner, then slow down when the selected screen stays offline.
#[derive(Default)]
pub struct RecoveryClock {
    next: Option<Instant>,
    selection: String,
    misses: u8,
}
impl RecoveryClock {
    fn due(&mut self, key: &str, now: Instant) -> bool {
        if self.selection != key {
            self.selection = key.to_owned();
            self.next = None;
            self.misses = 0;
        }
        self.next.is_none_or(|t| now >= t)
    }
    fn schedule(&mut self, healthy: bool, now: Instant) {
        self.misses = if healthy { 0 } else { self.misses.saturating_add(1) };
        let delay = match self.misses { 0 => 15, 1 => 3, 2 => 6, 3 => 12, _ => 30 };
        self.next = Some(now + Duration::from_secs(delay));
    }
}

fn reconnect_target<'a>(known: &'a [KnownDevice], selected: &str) -> Option<&'a KnownDevice> {
    // A newly created state has no selection. Only in that case use the most
    // recently connected device. A different paired display is never a fallback.
    if selected.is_empty() { known.first() } else { known.iter().find(|d| d.id == selected) }
}
static LAST_TIME_SYNC: OnceLock<Mutex<BTreeMap<String, Instant>>> = OnceLock::new();
static DISCOVERED: OnceLock<Mutex<BTreeMap<PathBuf, (Instant, Vec<DeviceCandidate>)>>> =
    OnceLock::new();
static PENDING: OnceLock<Mutex<BTreeMap<String, Pending>>> = OnceLock::new();
struct Pending {
    challenge: String,
    direct: bool,
    device_id: String,
    created: Instant,
}
#[derive(Default)]
struct HealthFailures {
    target: String,
    consecutive: u8,
}
impl HealthFailures {
    fn observe(&mut self, target: &str, healthy: bool) -> bool {
        if self.target != target {
            self.target = target.into();
            self.consecutive = 0;
        }
        self.consecutive = if healthy {
            0
        } else {
            self.consecutive.saturating_add(1)
        };
        self.consecutive >= 2
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCandidate {
    pub id: String,
    pub name: String,
    pub address: String,
    pub paired: bool,
    pub runtime_version: Option<String>,
    pub model: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KnownDevice {
    pub id: String,
    pub name: String,
    pub address: String,
    pub last_seen_at: Option<String>,
    #[serde(default)]
    pub connected: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionWorkspace {
    pub known: Vec<KnownDevice>,
    pub auto_reconnect: bool,
    pub discovery_enabled: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Profile {
    schema_version: u32,
    known: Vec<KnownDevice>,
    auto_reconnect: bool,
    discovery_enabled: bool,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            schema_version: 1,
            known: vec![],
            auto_reconnect: true,
            discovery_enabled: true,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingChallenge {
    pub challenge_id: String,
    pub expires_at: String,
    pub device_id: String,
    pub code_length: u32,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PairingComplete {
    device_id: String,
    client_id: String,
    token: String,
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}
fn hex(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|c| c.is_ascii_hexdigit())
}
fn public_text(text: &str, maximum: usize) -> bool {
    !text.is_empty() && text.len() <= maximum && !text.chars().any(char::is_control)
}
fn canonical(address: &str) -> Result<String> {
    Ok(network::device_url(address)?
        .as_str()
        .trim_end_matches('/')
        .into())
}
fn id_token_name(id: &str) -> String {
    format!("paired-device-id-{:x}", Sha256::digest(id.as_bytes()))
}
fn load(root: &Path) -> Result<Profile> {
    let path = root.join("connections.json");
    if !path.exists() {
        return Ok(Profile::default());
    }
    let data = crate::store::read_bounded(&path, 128 * 1024)?;
    let value: Profile =
        serde_json::from_slice(&data).map_err(|_| "设备连接配置格式无效；原文件保留")?;
    if value.schema_version != 1
        || value.known.len() > MAX_KNOWN
        || value.known.iter().any(|d| {
            !valid_id(&d.id)
                || !public_text(&d.name, 160)
                || network::device_url(&d.address).is_err()
        })
    {
        return Err("设备连接配置内容无效".into());
    }
    Ok(value)
}
fn save(root: &Path, value: &Profile) -> Result<()> {
    fs::create_dir_all(root).map_err(|_| "无法创建连接配置目录")?;
    let mut file = tempfile::NamedTempFile::new_in(root).map_err(|_| "无法创建连接配置文件")?;
    serde_json::to_writer_pretty(&mut file, value).map_err(|_| "无法保存连接配置")?;
    file.flush().map_err(|_| "无法保存连接配置")?;
    file.as_file().sync_all().map_err(|_| "无法同步连接配置")?;
    file.persist(root.join("connections.json"))
        .map_err(|_| "无法替换连接配置")?;
    Ok(())
}
fn project(profile: Profile, current: &DeviceInfo) -> ConnectionWorkspace {
    ConnectionWorkspace {
        known: profile
            .known
            .into_iter()
            .map(|mut device| {
                device.connected = current.connected
                    && current.id == device.id
                    && current.address == device.address;
                device
            })
            .collect(),
        auto_reconnect: profile.auto_reconnect,
        discovery_enabled: profile.discovery_enabled,
    }
}
#[tauri::command]
pub fn get_connection_workspace(
    backend: State<'_, Backend>,
    settings: State<'_, SettingsManager>,
) -> Result<ConnectionWorkspace> {
    Ok(project(
        load(&settings.data_dir)?,
        &backend.snapshot()?.device,
    ))
}
#[tauri::command]
pub fn save_connection_preferences(
    backend: State<'_, Backend>,
    settings: State<'_, SettingsManager>,
    auto_reconnect: bool,
    discovery_enabled: bool,
) -> Result<ConnectionWorkspace> {
    let _guard = CONFIG_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut profile = load(&settings.data_dir)?;
    let enable_auto = auto_reconnect && !profile.auto_reconnect;
    profile.auto_reconnect = auto_reconnect;
    profile.discovery_enabled = discovery_enabled;
    save(&settings.data_dir, &profile)?;
    if enable_auto {
        AUTO_SUPPRESSED.store(false, Ordering::Relaxed);
    }
    Ok(project(profile, &backend.snapshot()?.device))
}
/// Call from the existing explicit disconnect command, so a timer does not undo it.
pub fn suppress_auto_reconnect() {
    AUTO_SUPPRESSED.store(true, Ordering::Relaxed);
}
pub fn manually_disconnected() -> bool {
    AUTO_SUPPRESSED.load(Ordering::Relaxed)
}
pub fn remember_connected(root: &Path, info: &DeviceInfo, token: &str) -> Result<()> {
    if !valid_id(&info.id) || token.is_empty() || token.len() > 2048 {
        return Err("设备身份或令牌无效".into());
    }
    let address = canonical(&info.address)?;
    let _guard = CONFIG_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut profile = load(root)?;
    if !profile.known.iter().any(|d| d.id == info.id) && profile.known.len() >= MAX_KNOWN {
        return Err("最多保存 16 台已配对设备".into());
    }
    // Secrets remain in the existing OS credential store, never this JSON profile.
    secrets::set(&id_token_name(&info.id), token)?;
    secrets::set(&network::token_name(&address), token)?;
    profile.known.retain(|device| device.id != info.id);
    profile.known.insert(
        0,
        KnownDevice {
            id: info.id.clone(),
            name: info.name.clone(),
            address,
            last_seen_at: Some(Utc::now().to_rfc3339()),
            connected: false,
        },
    );
    save(root, &profile)?;
    AUTO_SUPPRESSED.store(false, Ordering::Relaxed);
    if let Some(failures) = HEALTH_FAILURES.get() {
        failures
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(root);
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiscoveryReply {
    #[serde(rename = "type")]
    kind: String,
    version: u32,
    nonce: String,
    id: String,
    name: String,
    model: String,
    runtime_version: String,
    port: u16,
}
fn parse_discovery(
    bytes: &[u8],
    source: SocketAddr,
    nonce: &str,
    known: &[KnownDevice],
) -> Option<DeviceCandidate> {
    if bytes.len() > 2048 || source.port() != 17833 {
        return None;
    }
    let reply: DiscoveryReply = serde_json::from_slice(bytes).ok()?;
    if reply.kind != "dsc.device"
        || reply.version != 1
        || reply.nonce != nonce
        || reply.port != 17832
        || !valid_id(&reply.id)
        || !public_text(&reply.name, 160)
        || !public_text(&reply.model, 128)
        || !public_text(&reply.runtime_version, 128)
    {
        return None;
    }
    // The payload cannot supply a host, URL or callback target. Only the UDP source
    // address is considered, and it must pass the existing LAN endpoint policy.
    let address = match source.ip() {
        IpAddr::V4(ip) => format!("http://{ip}:17832"),
        IpAddr::V6(ip) => format!("http://[{ip}]:17832"),
    };
    network::device_url(&address).ok()?;
    Some(DeviceCandidate {
        paired: known.iter().any(|d| d.id == reply.id),
        id: reply.id,
        name: reply.name,
        address,
        runtime_version: Some(reply.runtime_version),
        model: Some(reply.model),
    })
}
fn nonce() -> Result<String> {
    let mut bytes = [0u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "无法生成发现随机数")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Only a real host on an operational RFC1918 subnet can produce a directed
/// broadcast. Reject noncontiguous masks, point-to-point /31 and host-only /32.
fn directed_broadcast(ip: Ipv4Addr, mask: Ipv4Addr, up: bool, loopback: bool) -> Option<Ipv4Addr> {
    if !up || loopback || !ip.is_private() {
        return None;
    }
    let mask = u32::from(mask);
    let prefix = mask.leading_ones();
    if !(1..=30).contains(&prefix) || mask != u32::MAX << (32 - prefix) {
        return None;
    }
    let network = Ipv4Addr::from(u32::from(ip) & mask);
    let broadcast = Ipv4Addr::from(u32::from(ip) | !mask);
    // Do not extend a private interface's discovery traffic outside its private
    // address block through a suspiciously broad mask.
    if !network.is_private() || !broadcast.is_private() || ip == network || ip == broadcast {
        return None;
    }
    Some(broadcast)
}

#[cfg(windows)]
fn interface_broadcasts() -> Vec<Ipv4Addr> {
    use windows_sys::Win32::{
        NetworkManagement::{
            IpHelper::{
                GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
                GAA_FLAG_SKIP_FRIENDLY_NAME, GAA_FLAG_SKIP_MULTICAST, IF_TYPE_SOFTWARE_LOOPBACK,
                IP_ADAPTER_ADDRESSES_LH, IP_ADAPTER_UNICAST_ADDRESS_LH,
            },
            Ndis::IfOperStatusUp,
        },
        Networking::WinSock::{IpDadStatePreferred, AF_INET, SOCKADDR_IN},
    };
    // Microsoft recommends an initial 15 KiB buffer. Retry growth at most three
    // times while adapters change; fallback discovery remains available on error.
    // https://learn.microsoft.com/windows/win32/api/iphlpapi/nf-iphlpapi-getadaptersaddresses
    const BUFFER_OVERFLOW: u32 = 111;
    let mut size = 15 * 1024u32;
    let flags = GAA_FLAG_SKIP_ANYCAST
        | GAA_FLAG_SKIP_MULTICAST
        | GAA_FLAG_SKIP_DNS_SERVER
        | GAA_FLAG_SKIP_FRIENDLY_NAME;
    for _ in 0..3 {
        if size == 0 || size > 1024 * 1024 {
            return vec![];
        }
        // u64 storage supplies the alignment required by the API's unions.
        let mut storage = vec![0u64; (size as usize).div_ceil(8)];
        let first = storage.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        let capacity = storage.len() * 8;
        let start = storage.as_ptr() as usize;
        let within = |ptr: *const u8, length: usize| {
            let offset = (ptr as usize).checked_sub(start);
            !ptr.is_null()
                && offset
                    .and_then(|n| n.checked_add(length))
                    .is_some_and(|n| n <= capacity)
        };
        // SAFETY: owned, aligned buffer lives for the entire call/traversal. The
        // API receives its byte capacity and no callbacks or borrowed strings.
        let result = unsafe {
            GetAdaptersAddresses(AF_INET as u32, flags, std::ptr::null(), first, &mut size)
        };
        if result == BUFFER_OVERFLOW {
            continue;
        }
        if result != 0 {
            return vec![];
        }
        let mut broadcasts = BTreeSet::new();
        let mut next = first;
        for _ in 0..128 {
            if !within(next.cast(), std::mem::size_of::<IP_ADAPTER_ADDRESSES_LH>()) {
                break;
            }
            // SAFETY: the OS supplied this linked node inside the checked buffer.
            // Unaligned copy avoids making assumptions about link-node alignment.
            let adapter = unsafe { next.read_unaligned() };
            next = adapter.Next;
            let up = adapter.OperStatus == IfOperStatusUp;
            let loopback = adapter.IfType == IF_TYPE_SOFTWARE_LOOPBACK;
            if !up || loopback {
                continue;
            }
            let mut unicast = adapter.FirstUnicastAddress;
            for _ in 0..256 {
                if !within(
                    unicast.cast(),
                    std::mem::size_of::<IP_ADAPTER_UNICAST_ADDRESS_LH>(),
                ) {
                    break;
                }
                // SAFETY: same bounded OS-owned linked-buffer traversal.
                let address = unsafe { unicast.read_unaligned() };
                unicast = address.Next;
                let prefix = address.OnLinkPrefixLength;
                if !(1..=30).contains(&prefix)
                    || address.DadState != IpDadStatePreferred
                    || address.Address.iSockaddrLength < std::mem::size_of::<SOCKADDR_IN>() as i32
                    || !within(
                        address.Address.lpSockaddr.cast(),
                        std::mem::size_of::<SOCKADDR_IN>(),
                    )
                {
                    continue;
                }
                // SAFETY: bounds checked; AF_INET is checked before using its IPv4 union.
                let socket = unsafe {
                    address
                        .Address
                        .lpSockaddr
                        .cast::<SOCKADDR_IN>()
                        .read_unaligned()
                };
                if socket.sin_family != AF_INET {
                    continue;
                }
                let ip = Ipv4Addr::from(unsafe { socket.sin_addr.S_un.S_addr }.to_ne_bytes());
                let mask = Ipv4Addr::from(u32::MAX << (32 - prefix));
                if let Some(broadcast) = directed_broadcast(ip, mask, up, loopback) {
                    broadcasts.insert(broadcast);
                }
            }
        }
        return broadcasts.into_iter().collect();
    }
    vec![]
}

#[cfg(unix)]
pub(crate) fn unix_interfaces() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    let mut first = std::ptr::null_mut();
    let mut result = std::collections::BTreeSet::new();
    // SAFETY: getifaddrs owns the list until the matching freeifaddrs call. Only
    // read non-null IPv4 addresses for active broadcast-capable interfaces.
    unsafe {
        if libc::getifaddrs(&mut first) != 0 || first.is_null() { return vec![]; }
        let mut item = first;
        while let Some(entry) = item.as_ref() {
            item = entry.ifa_next;
            let flags = entry.ifa_flags as i32;
            if flags & libc::IFF_UP == 0 || flags & libc::IFF_LOOPBACK != 0 || flags & libc::IFF_BROADCAST == 0
                || entry.ifa_addr.is_null() || entry.ifa_netmask.is_null()
                || (*entry.ifa_addr).sa_family as i32 != libc::AF_INET { continue; }
            let ip = Ipv4Addr::from((*entry.ifa_addr.cast::<libc::sockaddr_in>()).sin_addr.s_addr.to_ne_bytes());
            let mask = Ipv4Addr::from((*entry.ifa_netmask.cast::<libc::sockaddr_in>()).sin_addr.s_addr.to_ne_bytes());
            if directed_broadcast(ip, mask, true, false).is_some() { result.insert((ip, mask)); }
        }
        libc::freeifaddrs(first);
    }
    result.into_iter().collect()
}

#[cfg(unix)]
fn interface_broadcasts() -> Vec<Ipv4Addr> {
    unix_interfaces().into_iter().filter_map(|(ip,mask)| directed_broadcast(ip,mask,true,false))
        .collect::<std::collections::BTreeSet<_>>().into_iter().collect()
}

async fn discover(root: &Path, profile: &Profile) -> Result<Vec<DeviceCandidate>> {
    if !profile.discovery_enabled {
        return Ok(vec![]);
    }
    let socket = tokio::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .await
        .map_err(|_| "无法打开局域网发现端口")?;
    socket
        .set_broadcast(true)
        .map_err(|_| "无法启用局域网广播")?;
    let nonce = nonce()?;
    let body = serde_json::to_vec(&json!({"type":"dsc.discover","version":1,"nonce":nonce}))
        .map_err(|_| "无法编码发现请求")?;
    let mut targets = BTreeSet::from([
        SocketAddr::from((Ipv4Addr::LOCALHOST, 17833)),
        SocketAddr::from((Ipv4Addr::BROADCAST, 17833)),
    ]);
    for broadcast in interface_broadcasts() {
        targets.insert(SocketAddr::from((broadcast, 17833)));
    }
    for device in &profile.known {
        if let Ok(base) = network::device_url(&device.address) {
            if let Some(url::Host::Ipv4(ip)) = base.host() {
                targets.insert(SocketAddr::from((ip, 17833)));
            }
        }
    }
    for target in targets {
        let _ = socket.send_to(&body, target).await;
    }
    let deadline = tokio::time::Instant::now() + Duration::from_secs(DISCOVERY_SECONDS);
    let mut bytes = [0u8; 2049];
    let mut results = BTreeMap::new();
    for _ in 0..256 {
        let received = tokio::time::timeout_at(deadline, socket.recv_from(&mut bytes)).await;
        let (length, source) = match received {
            Ok(Ok(packet)) => packet,
            // Windows reports ICMP port-unreachable from the loopback/known-IP
            // fallback as WSAECONNRESET on this same UDP socket. One unreachable
            // target must not discard replies from the remaining LAN adapters.
            Ok(Err(error))
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::ConnectionReset
                        | std::io::ErrorKind::ConnectionRefused
                        | std::io::ErrorKind::Interrupted
                ) =>
            {
                continue
            }
            _ => break,
        };
        if let Some(value) = parse_discovery(&bytes[..length], source, &nonce, &profile.known) {
            results.entry(value.id.clone()).or_insert(value);
        }
        if results.len() >= 64 {
            break;
        }
    }
    let results: Vec<_> = results.into_values().collect();
    let mut cache = DISCOVERED
        .get_or_init(|| Mutex::new(BTreeMap::new()))
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if cache.len() >= 4 {
        cache.clear();
    }
    cache.insert(root.to_owned(), (Instant::now(), results.clone()));
    Ok(results)
}
#[tauri::command]
pub async fn discover_devices(
    settings: State<'_, SettingsManager>,
) -> Result<Vec<DeviceCandidate>> {
    discover(&settings.data_dir, &load(&settings.data_dir)?).await
}

fn public_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|_| "无法创建设备连接".into())
}
async fn public_request(base: &url::Url, path: &str, body: Option<Value>) -> Result<Value> {
    let endpoint = base.join(path).map_err(|_| "设备接口无效")?;
    let client = public_client()?;
    let request = match body {
        Some(body) => client.post(endpoint).json(&body),
        None => client.get(endpoint),
    };
    let response = request
        .send()
        .await
        .map_err(|_| "无法连接设备；请检查局域网和地址")?;
    match response.status().as_u16() {
        409 if path == "/v1/pair/start" => return Err("请退出投屏或副屏，回到卡片模式再配对。".into()),
        409 if path == "/v1/pair/complete" => return Err("配对列表已满，请先在屏幕上移除不用的设备。".into()),
        403 if path == "/v1/pair/complete" => return Err("配对码不正确，请核对实体屏".into()),
        410 => return Err("配对码已过期，请重新获取".into()),
        429 => return Err("设备请求过多，请稍后重试".into()),
        _ => {}
    }
    network::json_response(response, 16 * 1024).await
}
async fn verify_identity(base: &url::Url, expected: &str) -> Result<Value> {
    let health = public_request(base, "/v1/health", None).await?;
    if health["ok"] != true || health["deviceId"].as_str() != Some(expected) {
        return Err("此地址的设备身份已改变，未发送保存的令牌".into());
    }
    Ok(health)
}
const DIRECT_ADDR: &str = "192.168.49.1:17832";

// Different screens share this address. A LAN address match alone must never
// select a credential or a pairing request for a direct connection.
fn direct_identity(base: &url::Url, health: &Value) -> Result<String> {
    let id = health["deviceId"].as_str().unwrap_or("");
    if base.host_str() != Some("192.168.49.1") || base.port() != Some(17832)
        || health["ok"] != true || !valid_id(id)
        || !health["capabilities"].as_array().is_some_and(|v| v.iter().any(|c| c == "network.p2p.v1"))
    {
        return Err("当前网络不是 DSC 直连网络，请核对屏幕上的 Wi-Fi 名称。".into());
    }
    Ok(id.to_owned())
}

async fn direct_probe(base: &url::Url) -> Result<String> {
    if base.host_str() != Some("192.168.49.1") {
        return Err("无效直连地址".into());
    }
    let health = public_request(base, "/v1/health", None).await
        .map_err(|_| "未找到直连屏幕。请加入屏幕显示的 DIRECT 网络，提示无法上网时选择保持连接。")?;
    direct_identity(base, &health)
}

#[tauri::command]
pub async fn inspect_direct_device(settings: State<'_, SettingsManager>) -> Result<DeviceCandidate> {
    let id = direct_probe(&network::device_url(DIRECT_ADDR)?).await?;
    let profile = load(&settings.data_dir)?;
    let saved = profile.known.iter().find(|d| d.id == id);
    Ok(DeviceCandidate {
        paired: saved.is_some() && secrets::get(&id_token_name(&id))?.is_some(),
        id,
        name: saved.map(|d| d.name.clone()).unwrap_or_else(|| "DSC 桌面屏".into()),
        address: DIRECT_ADDR.into(),
        runtime_version: None,
        model: None,
    })
}

#[tauri::command]
pub async fn request_device_pairing(address: String, direct: Option<bool>, expected_id: Option<String>) -> Result<PairingChallenge> {
    let base = network::device_url(&address)?;
    let direct = direct.unwrap_or(false);
    let direct_id = if direct {
        let id = direct_probe(&base).await?;
        if expected_id.as_ref().is_some_and(|expected| expected != &id) {
            return Err("屏幕已更换，请重新检测。".into());
        }
        Some(id)
    } else { None };
    let challenge: PairingChallenge =
        serde_json::from_value(public_request(&base, "/v1/pair/start", Some(json!({}))).await?)
            .map_err(|_| "设备返回无效配对挑战")?;
    let _expires = chrono::DateTime::parse_from_rfc3339(&challenge.expires_at)
        .map_err(|_| "配对有效期无效")?;
    if !hex(&challenge.challenge_id, 32)
        || direct_id.is_some_and(|id|id!=challenge.device_id)
        || !valid_id(&challenge.device_id)
        || challenge.code_length != 6
    {
        return Err("设备返回无效配对挑战".into());
    }
    let mut pending = PENDING
        .get_or_init(|| Mutex::new(BTreeMap::new()))
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    pending.retain(|_, value| value.created.elapsed().as_secs() < 120);
    if pending.len() >= 16 {
        pending.clear();
    }
    pending.insert(
        canonical(&address)?,
        Pending {
            challenge: challenge.challenge_id.clone(),
            direct,
            device_id: challenge.device_id.clone(),
            created: Instant::now(),
        },
    );
    Ok(challenge)
}
#[tauri::command]
pub async fn pair_device(
    backend: State<'_, Backend>,
    settings: State<'_, SettingsManager>,
    address: String,
    challenge_id: String,
    code: String,
) -> Result<AppState> {
    if code.len() != 6 || !code.bytes().all(|c| c.is_ascii_digit()) || !hex(&challenge_id, 32) {
        return Err("请输入实体屏显示的六位配对码".into());
    }
    let address = canonical(&address)?;
    let (expected, direct) = {
        let pending = PENDING
            .get_or_init(|| Mutex::new(BTreeMap::new()))
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        pending
            .get(&address)
            .filter(|p| p.challenge == challenge_id && p.created.elapsed().as_secs() < 120)
            .map(|p| (p.device_id.clone(), p.direct))
            .ok_or("请先向此设备重新请求配对码")?
    };
    let _guard = backend.device_gate.lock().await;
    let base = network::device_url(&address)?;
    let health = verify_identity(&base, &expected).await?;
    if direct { direct_identity(&base, &health)?; }
    let complete: PairingComplete = serde_json::from_value(
        public_request(
            &base,
            "/v1/pair/complete",
            Some(json!({"challengeId":challenge_id,"code":code,"name":match std::env::consts::OS { "windows"=>"DSC Windows", "macos"=>"DSC macOS", "linux"=>"DSC Linux", _=>"DSC" }})),
        )
        .await?,
    )
    .map_err(|_| "设备配对响应无效")?;
    if complete.device_id != expected || !hex(&complete.client_id, 32) || !hex(&complete.token, 64)
    {
        return Err("设备配对身份或令牌格式不匹配".into());
    }
    let info = verified_connect(&address, &expected, &complete.token, direct).await?;
    remember_connected(&settings.data_dir, &info, &complete.token)?;
    PENDING
        .get()
        .unwrap()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&address);
    AUTO_SUPPRESSED.store(false, Ordering::Relaxed);
    device_sync::select_device(&backend,info)
}
async fn verified_connect(address: &str, expected: &str, token: &str, direct: bool) -> Result<DeviceInfo> {
    let base = network::device_url(address)?;
    let health = verify_identity(&base, expected).await?;
    if direct { direct_identity(&base, &health)?; }
    let info = network::connect(address, token).await?;
    if info.id != expected || (direct && !info.capabilities.iter().any(|c| c == "network.p2p.v1")) {
        return Err("连接期间设备身份发生变化".into());
    }
    sync_device_time(&info, token, true).await;
    Ok(info)
}
async fn sync_device_time(device: &DeviceInfo, token: &str, force: bool) {
    let last_sync = LAST_TIME_SYNC.get_or_init(|| Mutex::new(BTreeMap::new()));
    if !force
        && last_sync
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&device.id)
            .is_some_and(|at| at.elapsed() < Duration::from_secs(900))
    {
        return;
    }
    let Ok(base) = network::device_url(&device.address) else {
        return;
    };
    let result = tokio::time::timeout(
        Duration::from_millis(1500),
        network::request(
            &base,
            token,
            reqwest::Method::POST,
            "/v1/clock/time",
            Some(json!({"epochSeconds": Utc::now().timestamp()})),
        ),
    )
    .await;
    if result.is_ok_and(|response| response.is_ok()) {
        let mut times = last_sync.lock().unwrap_or_else(|p| p.into_inner());
        if times.len() >= MAX_KNOWN {
            times.clear();
        }
        times.insert(device.id.clone(), Instant::now());
    }
}
fn cached_candidates(root: &Path) -> Vec<DeviceCandidate> {
    DISCOVERED
        .get_or_init(|| Mutex::new(BTreeMap::new()))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(root)
        .filter(|(at, _)| at.elapsed().as_secs() < 60)
        .map(|(_, values)| values.clone())
        .unwrap_or_default()
}
async fn reconnect_known(
    root: &Path,
    device: &KnownDevice,
    profile: &Profile,
    permit_discovery: bool,
) -> Result<DeviceInfo> {
    let token = match secrets::get(&id_token_name(&device.id))? {
        Some(token) => Some(token),
        None => secrets::get(&network::token_name(&device.address))?,
    }
    .ok_or("未找到已配对凭据，请重新输入实体屏配对码")?;
    let mut addresses: Vec<_> = cached_candidates(root)
        .into_iter()
        .filter(|d| d.id == device.id)
        .map(|d| d.address)
        .collect();
    addresses.push(device.address.clone());
    addresses.dedup();
    for address in &addresses {
        if let Ok(info) = verified_connect(address, &device.id, &token, false).await {
            remember_connected(root, &info, &token)?;
            return Ok(info);
        }
    }
    if permit_discovery && profile.discovery_enabled {
        for candidate in discover(root, profile)
            .await?
            .into_iter()
            .filter(|d| d.id == device.id && !addresses.contains(&d.address))
        {
            if let Ok(info) = verified_connect(&candidate.address, &device.id, &token, false).await {
                remember_connected(root, &info, &token)?;
                return Ok(info);
            }
        }
    }
    Err("已配对设备暂不可用或身份不符，请确认设备与局域网".into())
}
#[tauri::command]
pub async fn reconnect_device(
    backend: State<'_, Backend>,
    settings: State<'_, SettingsManager>,
    id: String,
    direct: Option<bool>,
) -> Result<AppState> {
    let _guard = backend.device_gate.lock().await;
    let profile = load(&settings.data_dir)?;
    let device = profile
        .known
        .iter()
        .find(|d| d.id == id)
        .ok_or("设备尚未配对")?;
    let info = tokio::time::timeout(
        Duration::from_secs(12),
        async {
            if direct != Some(true) {
                return reconnect_known(&settings.data_dir, device, &profile, true).await;
            }
            // An explicit direct request must not silently reconnect over LAN.
            let token = secrets::get(&id_token_name(&device.id))?.ok_or("请重新配对这块屏幕")?;
            let info = verified_connect(DIRECT_ADDR, &device.id, &token, true).await?;
            remember_connected(&settings.data_dir, &info, &token)?;
            Ok(info)
        },
    )
    .await
    .map_err(|_| "设备重连超时")??;
    AUTO_SUPPRESSED.store(false, Ordering::Relaxed);
    device_sync::select_device(&backend,info)
}
/// Silent background helper. The caller can emit a state update only when Some is returned.
pub async fn auto_reconnect(backend: &Backend, root: &Path, clock: &mut RecoveryClock) -> Option<DeviceInfo> {
    let state = backend.snapshot().ok()?;
    let target_key = format!("{}\n{}\n{}", state.device.id, state.device.address, state.device.connected);
    if !clock.due(&target_key, Instant::now()) { return None; }
    let profile = load(root).ok()?;
    if state.demo_mode
        || (!state.device.connected
            && (AUTO_SUPPRESSED.load(Ordering::Relaxed)
                || !profile.auto_reconnect
                || profile.known.is_empty()))
    {
        return None;
    }
    let _guard = backend.device_gate.try_lock().ok()?;
    let current = backend.snapshot().ok()?;
    if current.demo_mode {
        return None;
    }
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    let mut disconnected = None;
    if current.device.connected {
        let health = match network::device_url(&current.device.address) {
            Ok(base) => tokio::time::timeout_at(deadline,verify_identity(&base,&current.device.id)).await.ok().and_then(std::result::Result::ok),
            Err(_) => None,
        };
        let healthy=health.is_some();
        clock.schedule(healthy, Instant::now());
        let failed_twice = {
            let mut failures = HEALTH_FAILURES
                .get_or_init(|| Mutex::new(BTreeMap::new()))
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if !failures.contains_key(root) && failures.len() >= 4 {
                failures.clear();
            }
            failures.entry(root.to_owned()).or_default().observe(
                &format!("{}\n{}", current.device.id, current.device.address),
                healthy,
            )
        };
        if let Some(health)=health {
            if let Ok(caps)=serde_json::from_value::<Vec<String>>(health["capabilities"].clone()){
                if caps.len()<=64&&caps!=current.device.capabilities {
                    let _=backend.change(|p|{p.state.device.capabilities=caps;Ok(())});
                }
            }
            if let Ok(token) = crate::token(&current) {
                sync_device_time(&current.device, &token, false).await;
            }
            return None;
        }
        if !failed_twice {
            return None;
        }
        let updated = backend
            .change(|p| {
                p.state.device.connected = false;
                Ok(())
            })
            .ok()?;
        disconnected = Some(updated.device);
    }
    if AUTO_SUPPRESSED.load(Ordering::Relaxed)
        || !load(root).ok()?.auto_reconnect
        || profile.known.is_empty()
    {
        return disconnected;
    }
    let Some(device) = reconnect_target(&profile.known, &current.device.id) else { return disconnected };
    let info = tokio::time::timeout_at(deadline, reconnect_known(root, device, &profile, true))
        .await.ok().and_then(std::result::Result::ok);
    clock.schedule(info.is_some(), Instant::now());
    let Some(info) = info else {
        return disconnected;
    };
    let latest = backend.snapshot().ok()?;
    if latest.demo_mode
        || latest.device.connected
        || AUTO_SUPPRESSED.load(Ordering::Relaxed)
        || !load(root).ok()?.auto_reconnect
    {
        return disconnected;
    }
    device_sync::select_device(backend,info.clone()).ok()?;
    Some(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct_route_needs_identity_address_and_capability_together() {
        let base = network::device_url(DIRECT_ADDR).unwrap();
        let mut reply = json!({"ok":true,"deviceId":"screen-A","capabilities":["network.p2p.v1"]});
        assert_eq!(direct_identity(&base, &reply).unwrap(), "screen-A");
        assert!(direct_identity(&network::device_url("192.168.1.35").unwrap(), &reply).is_err());
        reply["deviceId"] = json!("bad id");
        assert!(direct_identity(&base, &reply).is_err());
        reply["deviceId"] = json!("screen-A");
        reply["capabilities"] = json!(["pairing.code6"]);
        assert!(direct_identity(&base, &reply).is_err());
    }
    #[test]
    fn directed_broadcast_supports_multiple_private_subnets() {
        let mask = Ipv4Addr::new(255, 255, 255, 0);
        assert_eq!(
            directed_broadcast(Ipv4Addr::new(192, 168, 1, 20), mask, true, false),
            Some(Ipv4Addr::new(192, 168, 1, 255))
        );
        assert_eq!(
            directed_broadcast(
                Ipv4Addr::new(10, 42, 0, 7),
                Ipv4Addr::new(255, 255, 0, 0),
                true,
                false
            ),
            Some(Ipv4Addr::new(10, 42, 255, 255))
        );
        assert_eq!(
            directed_broadcast(
                Ipv4Addr::new(172, 20, 1, 5),
                Ipv4Addr::new(255, 240, 0, 0),
                true,
                false
            ),
            Some(Ipv4Addr::new(172, 31, 255, 255))
        );
    }
    #[test]
    fn directed_broadcast_rejects_bad_masks_and_nonbroadcast_links() {
        let ip = Ipv4Addr::new(192, 168, 1, 20);
        for mask in [
            Ipv4Addr::new(255, 0, 255, 0),
            Ipv4Addr::UNSPECIFIED,
            Ipv4Addr::BROADCAST,
            Ipv4Addr::new(255, 255, 255, 254),
            Ipv4Addr::new(255, 254, 0, 0),
        ] {
            assert_eq!(directed_broadcast(ip, mask, true, false), None);
        }
        let mask = Ipv4Addr::new(255, 255, 255, 0);
        assert_eq!(directed_broadcast(ip, mask, false, false), None);
        assert_eq!(directed_broadcast(ip, mask, true, true), None);
        for ip in [
            Ipv4Addr::LOCALHOST,
            Ipv4Addr::UNSPECIFIED,
            Ipv4Addr::BROADCAST,
            Ipv4Addr::new(8, 8, 8, 8),
            Ipv4Addr::new(169, 254, 1, 2),
            Ipv4Addr::new(192, 168, 1, 0),
            Ipv4Addr::new(192, 168, 1, 255),
        ] {
            assert_eq!(directed_broadcast(ip, mask, true, false), None);
        }
    }
    /// Explicit read-only LAN smoke check. Does not pair or access any credential.
    #[test]
    #[ignore = "requires DSC_DISCOVERY_EXPECTED_ADDRESS for an authorized live LAN discovery"]
    fn live_windows_discovery_probe() {
        let expected = std::env::var("DSC_DISCOVERY_EXPECTED_ADDRESS")
            .expect("explicit expected device required");
        let expected = canonical(&expected).unwrap();
        if let Ok(broadcast) = std::env::var("DSC_DISCOVERY_EXPECTED_BROADCAST") {
            let broadcast: Ipv4Addr = broadcast.parse().unwrap();
            assert!(
                interface_broadcasts().contains(&broadcast),
                "expected private subnet broadcast was not enumerated"
            );
        }
        let dir = tempfile::tempdir().unwrap();
        let found = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(discover(dir.path(), &Profile::default()))
            .unwrap();
        assert!(
            found.iter().any(|d| d.address == expected),
            "expected device was not discovered"
        );
        println!(
            "Read-only LAN discovery found the expected device; {} candidate(s).",
            found.len()
        );
    }
    #[test]
    fn health_requires_two_consecutive_failures_and_resets_on_success_or_identity_change() {
        let mut health = HealthFailures::default();
        assert!(!health.observe("device-a@old-ip", false));
        assert!(!health.observe("device-a@old-ip", true));
        assert!(!health.observe("device-a@old-ip", false));
        assert!(health.observe("device-a@old-ip", false));
        assert!(!health.observe("device-a@new-ip", false));
        assert!(!health.observe("device-a@new-ip", true));
    }
    #[test]
    fn recovery_never_falls_through_to_another_paired_panel() {
        let known: Vec<_> = ["screen-b", "screen-c", "screen-a"].iter().map(|id| KnownDevice {
            id: id.to_string(), name: "DSC".into(), address: DIRECT_ADDR.into(),
            last_seen_at: None, connected: false,
        }).collect();
        assert_eq!(reconnect_target(&known, "screen-a").unwrap().id, "screen-a");
        assert!(reconnect_target(&known, "forgotten").is_none());
        assert_eq!(reconnect_target(&known, "").unwrap().id, "screen-b");
    }
    #[test]
    fn quick_second_check_then_bounded_offline_backoff() {
        let mut c = RecoveryClock::default();
        let t = Instant::now();
        assert!(c.due("a", t));
        for wait in [3, 6, 12, 30, 30] {
            c.schedule(false, t);
            assert!(!c.due("a", t+Duration::from_secs(wait-1)));
            assert!(c.due("a", t+Duration::from_secs(wait)));
        }
        assert!(c.due("a@new", t));
        c.schedule(true, t);
        assert!(!c.due("a@new", t+Duration::from_secs(14)));
    }
    #[test]
    fn discovery_binds_nonce_and_source_address_and_rejects_public_hosts() {
        let nonce = "12345678901234567890123456789012";
        let body = serde_json::to_vec(&json!({"type":"dsc.device","version":1,"nonce":nonce,"id":"dsc-test","name":"DSC","model":"t113-s3","runtimeVersion":"0.2","port":17832,"address":"http://evil.example"})).unwrap();
        let result =
            parse_discovery(&body, "192.168.1.2:17833".parse().unwrap(), nonce, &[]).unwrap();
        assert_eq!(result.address, "http://192.168.1.2:17832");
        assert!(
            parse_discovery(&body, "192.168.1.2:17833".parse().unwrap(), "wrong", &[]).is_none()
        );
        assert!(parse_discovery(&body, "8.8.8.8:17833".parse().unwrap(), nonce, &[]).is_none());
        assert!(parse_discovery(&body, "192.168.1.2:443".parse().unwrap(), nonce, &[]).is_none());
    }
    #[test]
    fn profile_contains_only_public_metadata_and_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile {
            known: vec![KnownDevice {
                id: "dsc-test".into(),
                name: "DSC".into(),
                address: "http://127.0.0.1:17832".into(),
                last_seen_at: None,
                connected: false,
            }],
            ..Profile::default()
        };
        save(dir.path(), &profile).unwrap();
        let text = fs::read_to_string(dir.path().join("connections.json")).unwrap();
        assert!(!text.contains("token"));
        assert!(!text.contains("code"));
        assert!(load(dir.path()).unwrap().auto_reconnect);
        assert!(serde_json::from_str::<Profile>(r#"{"schemaVersion":1,"known":[],"autoReconnect":true,"discoveryEnabled":true,"token":"secret"}"#).is_err());
    }
    #[test]
    fn fresh_health_identity_check_sends_no_bearer_to_reused_address() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut data = [0; 4096];
            let n = socket.read(&mut data).unwrap();
            let request = String::from_utf8_lossy(&data[..n]).to_ascii_lowercase();
            assert!(request.starts_with("get /v1/health "));
            assert!(!request.contains("authorization:"));
            let body = r#"{"ok":true,"deviceId":"other-device"}"#;
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        });
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let base = url::Url::parse(&format!("http://{address}")).unwrap();
        assert!(runtime
            .block_on(verify_identity(&base, "expected-device"))
            .unwrap_err()
            .contains("未发送"));
        server.join().unwrap();
    }
    #[test]
    fn udp_fixture_is_parsed_without_trusting_payload_hosts() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let server=tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let client=tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let challenge=nonce().unwrap();
            client.send_to(challenge.as_bytes(),server.local_addr().unwrap()).await.unwrap();
            let mut buffer=[0;2048];let (n,peer)=server.recv_from(&mut buffer).await.unwrap();
            let reply=json!({"type":"dsc.device","version":1,"nonce":std::str::from_utf8(&buffer[..n]).unwrap(),"id":"dsc-fixture","name":"Fixture","model":"t113","runtimeVersion":"test","port":17832});
            server.send_to(reply.to_string().as_bytes(),peer).await.unwrap();
            let (n,source)=client.recv_from(&mut buffer).await.unwrap();
            let source=SocketAddr::new(source.ip(),17833);
            assert_eq!(parse_discovery(&buffer[..n],source,&challenge,&[]).unwrap().id,"dsc-fixture");
        });
    }
}
