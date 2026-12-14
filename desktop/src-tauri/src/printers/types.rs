use crate::model::{now, Result};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PrinterKind {
    Bambu,
    Moonraker,
    Octoprint,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrinterProfile {
    pub id: String,
    pub name: String,
    pub kind: PrinterKind,
    pub address: String,
    pub serial: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub allow_control: bool,
    #[serde(default)]
    pub developer_mode: bool,
    pub poll_interval_seconds: u32,
    #[serde(default)]
    pub certificate_fingerprint: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PrinterAction {
    Pause,
    Resume,
    Cancel,
    LightOn,
    LightOff,
}
impl PrinterAction {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::Cancel => "cancel",
            Self::LightOn => "lightOn",
            Self::LightOff => "lightOff",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PrinterTemperature {
    pub actual: Option<f64>,
    pub target: Option<f64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrinterSnapshot {
    pub id: String,
    pub connection: String,
    pub state: String,
    pub message: String,
    pub job_name: Option<String>,
    pub progress: Option<f64>,
    pub elapsed_seconds: Option<f64>,
    pub remaining_seconds: Option<f64>,
    pub nozzle: PrinterTemperature,
    pub bed: PrinterTemperature,
    pub chamber: PrinterTemperature,
    pub current_layer: Option<u64>,
    pub total_layers: Option<u64>,
    pub light_on: Option<bool>,
    #[serde(default = "unknown_control_access")]
    pub control_access: String,
    pub updated_at: Option<String>,
    pub last_attempt_at: Option<String>,
    pub stale: bool,
    pub capabilities: Vec<PrinterAction>,
    pub firmware: Option<String>,
}
fn unknown_control_access() -> String { "unknown".into() }
impl PrinterSnapshot {
    pub fn empty(id: &str) -> Self {
        Self {
            id: id.into(),
            connection: "unconfigured".into(),
            state: "unknown".into(),
            message: "尚未读取打印机状态".into(),
            job_name: None,
            progress: None,
            elapsed_seconds: None,
            remaining_seconds: None,
            nozzle: Default::default(),
            bed: Default::default(),
            chamber: Default::default(),
            current_layer: None,
            total_layers: None,
            light_on: None,
            control_access: "unknown".into(),
            updated_at: None,
            last_attempt_at: None,
            stale: true,
            capabilities: vec![],
            firmware: None,
        }
    }
    pub fn failure(&mut self, error: &str) {
        self.failure_with_retry(error, u32::MAX);
    }
    pub fn failure_with_retry(&mut self, error: &str, consecutive_failures: u32) {
        self.connection =
            if error.contains("凭据") || error.contains("证书") || error.contains("未配置") {
                "unconfigured"
            } else if error.contains("401") || error.contains("403") || error.contains("拒绝") {
                "error"
            } else if consecutive_failures < 3 {
                "connecting"
            } else {
                "offline"
            }
            .into();
        self.message = error.into();
        self.stale = true;
        self.last_attempt_at = Some(now());
        self.capabilities.clear();
    }
    pub fn fresh(&mut self) {
        let t = now();
        self.connection = "online".into();
        self.stale = false;
        self.updated_at = Some(t.clone());
        self.last_attempt_at = Some(t);
    }
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrinterRecord {
    pub profile: PrinterProfile,
    pub status: PrinterSnapshot,
    pub secret_configured: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrinterEvent {
    pub id: String,
    pub printer_id: String,
    pub at: String,
    pub action: String,
    pub outcome: String,
    pub message: String,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrinterWorkspace {
    pub printers: Vec<PrinterRecord>,
    pub events: Vec<PrinterEvent>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrinterFile {
    pub name: String,
    pub path: String,
    pub size_bytes: Option<u64>,
    pub modified_at: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrinterFiles {
    pub supported: bool,
    pub message: String,
    pub files: Vec<PrinterFile>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrinterCommandResult {
    pub accepted: bool,
    pub confirmed: bool,
    pub message: String,
    pub snapshot: PrinterSnapshot,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrinterCertificate {
    pub address: String,
    pub fingerprint: String,
    pub subject: String,
    pub message: String,
}

pub fn private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
        IpAddr::V6(v) => v.is_loopback() || v.is_unique_local() || v.is_unicast_link_local(),
    }
}
pub fn endpoint(profile: &PrinterProfile) -> Result<url::Url> {
    let bambu = profile.kind == PrinterKind::Bambu;
    let s = if profile.address.contains("://") {
        profile.address.clone()
    } else {
        format!(
            "{}://{}",
            if bambu { "mqtts" } else { "http" },
            profile.address
        )
    };
    let mut u = url::Url::parse(&s).map_err(|_| "打印机地址无效".to_string())?;
    if (bambu && u.scheme() != "mqtts")
        || (!bambu && !["http", "https"].contains(&u.scheme()))
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
    {
        return Err("地址不得包含凭据、查询参数或非支持协议".into());
    }
    let host = u.host_str().ok_or("缺少主机")?.trim_matches(['[', ']']);
    if let Ok(ip) = host.parse::<IpAddr>() {
        if !private_ip(ip) {
            return Err("只允许局域网或回环打印机地址".into());
        }
    } else if host != "localhost" && !host.ends_with(".local") {
        return Err("请填写局域网IP或.local主机名".into());
    }
    if bambu {
        if u.path() != "" && u.path() != "/" {
            return Err("Bambu地址不能包含路径".into());
        }
        if u.port().is_some_and(|p| p != 8883) {
            return Err("Bambu LAN MQTT使用TLS端口8883".into());
        }
        u.set_port(Some(8883)).map_err(|_| "无效端口".to_string())?;
    } else {
        if u.path().contains("..") || u.path().contains('%') {
            return Err("不支持编码或上级路径".into());
        }
        if !u.path().ends_with('/') {
            u.set_path(&format!("{}/", u.path()));
        }
    }
    Ok(u)
}
pub async fn addresses(url: &url::Url) -> Result<Vec<SocketAddr>> {
    let host = url.host_str().ok_or("缺少主机")?.trim_matches(['[', ']']);
    let port = url.port_or_known_default().unwrap_or(8883);
    let addrs = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        tokio::net::lookup_host((host, port)),
    )
    .await
    .map_err(|_| "打印机主机解析超时".to_string())?
    .map_err(|_| "打印机主机无法解析".to_string())?
    .collect::<Vec<_>>();
    if addrs.is_empty() || addrs.iter().any(|a| !private_ip(a.ip())) {
        return Err("打印机主机未解析到受支持的局域网地址".into());
    }
    Ok(addrs)
}
pub fn validate(profile: &mut PrinterProfile) -> Result<()> {
    if !profile.id.is_empty() && !crate::store::valid_id(&profile.id) {
        return Err("打印机ID无效".into());
    }
    if profile.name.trim().is_empty()
        || profile.name.chars().count() > 64
        || profile.address.len() > 512
        || !(5..=300).contains(&profile.poll_interval_seconds)
    {
        return Err("打印机名称/地址/轮询间隔无效".into());
    }
    let url = endpoint(profile)?;
    if profile.kind == PrinterKind::Bambu {
        if profile.serial.len() < 6
            || profile.serial.len() > 64
            || !profile
                .serial
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err("Bambu序列号无效".into());
        }
        let fp = profile
            .certificate_fingerprint
            .replace(':', "")
            .to_ascii_lowercase();
        if !fp.is_empty() && (fp.len() != 64 || !fp.bytes().all(|b| b.is_ascii_hexdigit())) {
            return Err("证书SHA256指纹无效".into());
        }
        profile.certificate_fingerprint = fp;
    } else {
        profile.certificate_fingerprint.clear();
        profile.serial.clear();
        profile.developer_mode = false;
    }
    profile.address = url.to_string().trim_end_matches('/').into();
    Ok(())
}
pub fn capabilities(p: &PrinterProfile, s: &mut PrinterSnapshot, dev: Option<bool>) {
    s.capabilities.clear();
    if !p.enabled || !p.allow_control || s.stale || s.connection != "online" {
        return;
    }
    if p.kind == PrinterKind::Bambu {
        // Light status is independent of the printer's job-control permission.
        if let Some(on) = s.light_on {
            s.capabilities.push(if on { PrinterAction::LightOff } else { PrinterAction::LightOn });
        }
        if dev != Some(true) || s.control_access != "available" {
            s.message = if s.control_access == "signed-required" {
                "打印任务仅可查看".into()
            } else {
                "等待设备上报任务控制权限".into()
            };
            return;
        }
    }
    if s.state == "printing" {
        s.capabilities.push(PrinterAction::Pause);
        s.capabilities.push(PrinterAction::Cancel);
    } else if s.state == "paused" {
        s.capabilities.push(PrinterAction::Resume);
        s.capabilities.push(PrinterAction::Cancel);
    }
}
pub fn authorize(
    p: &PrinterProfile,
    s: &PrinterSnapshot,
    a: &PrinterAction,
    confirmed: bool,
) -> Result<()> {
    if !p.enabled || !p.allow_control {
        return Err("此打印机处于只读监控模式".into());
    }
    if *a == PrinterAction::Cancel && !confirmed {
        return Err("取消打印需要明确确认".into());
    }
    if s.stale || s.connection != "online" || !s.capabilities.contains(a) {
        return Err("当前状态或固件不支持该控制，未发送命令".into());
    }
    Ok(())
}
pub fn observed(a: &PrinterAction, s: &PrinterSnapshot) -> bool {
    !s.stale
        && s.connection == "online"
        && match a {
            PrinterAction::Pause => s.state == "paused",
            PrinterAction::Resume => s.state == "printing",
            PrinterAction::Cancel => s.state == "idle",
            PrinterAction::LightOn => s.light_on == Some(true),
            PrinterAction::LightOff => s.light_on == Some(false),
        }
}
pub fn num(v: &serde_json::Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| n.is_finite())
}
pub fn nonnegative(v: &serde_json::Value) -> Option<f64> {
    num(v).filter(|v| *v >= 0.)
}
pub fn text(v: &serde_json::Value) -> Option<String> {
    v.as_str()
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().filter(|c| !c.is_control()).take(256).collect())
}
pub fn merge(target: &mut serde_json::Value, patch: &serde_json::Value) {
    if let (Some(a), Some(b)) = (target.as_object_mut(), patch.as_object()) {
        for (k, v) in b {
            if let Some(old) = a.get_mut(k) {
                merge(old, v);
            } else {
                a.insert(k.clone(), v.clone());
            }
        }
    } else {
        *target = patch.clone();
    }
}
