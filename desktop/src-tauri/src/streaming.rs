//! Bundled sender lifecycle. A process running is not evidence of displayed video.
use crate::{network, store};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct StreamingConfig {
    pub schema_version: u32,
    pub source: String,
    pub display_id: String,
    pub transmit_audio: bool,
    pub allow_input: bool,
    // Migration-only fields. The bundled launcher never executes these paths.
    pub sender_path: String,
    pub python_path: String,
    pub serial: String,
    pub address: String,
    pub transport: String,
    pub codec: String,
    pub fps: u32,
    pub profile: String,
    pub auto_start: bool,
}
impl Default for StreamingConfig {
    fn default() -> Self {
        Self {
            schema_version: 1,
            source: if cfg!(windows) { "extended" } else { "mirror" }.into(),
            display_id: "primary".into(),
            transmit_audio: false,
            allow_input: false,
            sender_path: String::new(),
            python_path: String::new(),
            serial: String::new(),
            address: String::new(),
            transport: "auto".into(),
            codec: "auto".into(),
            fps: 60,
            profile: "balanced".into(),
            auto_start: cfg!(windows),
        }
    }
}
fn capture_valid(c: &StreamingConfig, windows: bool) -> bool {
    if windows { return c.source == "extended" && c.display_id == "primary" && !c.allow_input; }
    let numeric = c.display_id.parse::<u32>().is_ok_and(|n| n > 0 && n.to_string() == c.display_id);
    match c.source.as_str() {
        "mirror" => !c.auto_start && (c.display_id == "primary" || numeric),
        "extended" => numeric || c.display_id == "virtual",
        _ => false,
    }
}
fn validate(c: &StreamingConfig) -> Result<()> {
    if c.schema_version != 1
        || !capture_valid(c,cfg!(windows))
        || !["auto", "usb", "wifi"].contains(&c.transport.as_str())
        || !["auto", "ultra"].contains(&c.codec.as_str())
        || (c.codec == "ultra" && c.profile != "original")
        || !(1..=60).contains(&c.fps)
        || !["quality", "balanced", "fast", "original"].contains(&c.profile.as_str())
    {
        return Err("副屏配置无效".into());
    }
    for text in [&c.sender_path, &c.python_path, &c.serial, &c.address] {
        if text.len() > 4096 || text.contains(['\0', '\r', '\n']) {
            return Err("副屏配置包含无效内容".into());
        }
    }
    Ok(())
}
/// Internal snapshot supplied by lib.rs; never serialized to the UI.
#[derive(Clone)]
pub struct StreamingTarget {
    pub address: String,
    pub device_id: String,
    pub token: String,
    pub capabilities: Vec<String>,
}
impl StreamingTarget {
    // The board emits the capability only for requests made to the GO address.
    // An ordinary LAN router may use the same IP. Never infer P2P from IP alone.
    fn direct(&self) -> bool {
        self.capabilities.iter().any(|c| c == "network.p2p.v1")
            && network::device_url(&self.address).is_ok_and(|u| u.host_str() == Some("192.168.49.1"))
    }
    fn request(&self) -> Value {
        json!({"address":self.address,"deviceId":self.device_id,"token":self.token,"capabilities":self.capabilities})
    }
    fn valid(&self) -> bool {
        network::device_url(&self.address).is_ok()
            && !self.device_id.is_empty()
            && self.device_id.len() <= 128
            && !self.token.is_empty()
            && self.token.len() <= 2048
            && !self.token.contains(['\r', '\n', '\0'])
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Saved {
    // Legacy extended profiles referred to Windows IDD, never a physical monitor.
    #[serde(default)]
    capture_platform: String,
    revision: u64,
    config: StreamingConfig,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamingOption {
    pub option: String,
    pub value: Value,
}
fn action(o: &StreamingOption) -> Result<String> {
    let value = o
        .value
        .as_str()
        .map(str::to_string)
        .or_else(|| o.value.as_u64().map(|v| v.to_string()))
        .ok_or("副屏选项值无效")?;
    let (prefix, allowed) = match o.option.as_str() {
        "transport" => ("", vec!["usb", "wifi"]),
        "profile" => ("profile-", vec!["quality", "balanced", "fast", "original"]),
        "fpsCap" => ("cap-", vec!["30", "45", "60"]),
        "hud" => ("hud-", vec!["off", "compact", "detail"]),
        "transparency" => ("alpha-", vec!["30", "60", "85"]),
        _ => return Err("不支持此副屏选项".into()),
    };
    if !allowed.contains(&value.as_str()) {
        return Err("副屏选项值无效".into());
    }
    Ok(format!("{prefix}{value}"))
}
fn hidden(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    #[cfg(target_os = "linux")]
    if std::env::var_os("APPIMAGE").is_some() || std::env::var_os("APPDIR").is_some() {
        // The sender and portal helper need system GStreamer, not the WebKit bundle.
        for key in ["LD_LIBRARY_PATH", "LD_PRELOAD", "GI_TYPELIB_PATH", "GST_PLUGIN_PATH",
            "GST_PLUGIN_SYSTEM_PATH", "GST_PLUGIN_SCANNER", "GST_PLUGIN_PATH_1_0",
            "GST_PLUGIN_SYSTEM_PATH_1_0", "GST_PLUGIN_SCANNER_1_0", "PYTHONHOME", "PYTHONPATH"] {
            command.env_remove(key);
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = command;
}
fn empty_board() -> Value {
    json!({"state":"unknown","checkedAt":null,"via":null,"controlProtocol":null,"mode":null,"brightness":null,"profile":null,"fpsCap":null,"hud":null,"transparency":null,"connected":null,"visible":null,"frames":null,"contentFps":null,"p95FrameMs":null,"error":null})
}
fn idle_connection() -> Value {
    json!({"state":"idle","message":"尚未开始串流","transport":null,"framesAcknowledged":null,"checkedAt":null})
}
fn unavailable(message: &str, action: &str, state: &str) -> Value {
    json!({"dependencies":[],"detected":{"adbPath":"","pairingRoot":""},"readiness":{"state":state,"canStart":false,"message":message,"action":action,"selectedTransport":null}})
}

fn rpc(component: &Path, request: &Value, timeout: Duration) -> Result<Value> {
    if std::env::var("T113_DESK_TEST_MODE").as_deref() == Ok("1") {
        return Err("测试模式禁止访问真实串流组件".into());
    }
    if !component.is_file() {
        return Err("此版本未附带对应平台的副屏组件".into());
    }
    let input = serde_json::to_vec(request).map_err(|_| "副屏请求无效")?;
    if input.len() > 32768 {
        return Err("副屏请求过大".into());
    }
    let mut command = Command::new(component);
    command
        .arg("--request")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    hidden(&mut command);
    let mut child = command
        .spawn()
        .map_err(|_| "无法运行内置串流组件，请修复安装")?;
    let stdout = child.stdout.take().ok_or("无法读取副屏组件结果")?;
    // Drain while running; waiting first can deadlock a Windows pipe buffer.
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.take(65537).read_to_end(&mut bytes);
        bytes
    });
    let written = child
        .stdin
        .take()
        .ok_or("无法建立副屏组件输入通道")
        .and_then(|mut pipe| pipe.write_all(&input).map_err(|_| "无法传递副屏操作"));
    if written.is_err() {
        let _ = child.kill();
        let _ = child.wait();
        let _ = reader.join();
        return Err("无法传递副屏操作".into());
    }
    let until = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(30)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err("副屏操作超时，请检查连接后重试".into());
            }
        }
    };
    let bytes = reader.join().map_err(|_| "无法读取副屏组件结果")?;
    if bytes.len() > 65536 {
        return Err("副屏组件响应过大".into());
    }
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|_| "副屏组件返回无效结果，请修复安装")?;
    if !status.success() || value["ok"] != true {
        return Err(value["error"]
            .as_str()
            .filter(|s| s.chars().count() <= 300 && !s.contains(['\r', '\n', '\0']))
            .unwrap_or("副屏操作未完成，请检查连接后重试")
            .into());
    }
    Ok(value)
}

struct LaunchSession {
    directory: PathBuf,
    journal: PathBuf,
    status: PathBuf,
    nonce: String,
    generation: u64,
    resolved: Value,
    target: StreamingTarget,
    config: StreamingConfig,
    forward_cleaned: bool,
    restore_pending: bool,
}
impl LaunchSession {
    fn status_nonce(&self) -> String {
        if self.generation == 0 { self.nonce.clone() }
        else { format!("{}-{}", self.nonce, self.generation) }
    }
    fn can_reuse(&self, target: &StreamingTarget, next: &Value) -> bool {
        !self.forward_cleaned && self.target.device_id == target.device_id
            && self.target.token == target.token && self.target.address == target.address
            && self.target.direct() == target.direct() && next["deviceId"] == target.device_id
            && next["serial"].as_str().is_some_and(|v| !v.is_empty())
            && self.resolved["serial"] == next["serial"] && self.resolved["channel"] == next["channel"]
    }
    fn restore_serial(&self) -> Value {
        if self.resolved["transport"] == "usb" { self.resolved["serial"].clone() }
        else { Value::Null }
    }
}
// The user's transport preference is distinct from the physical route of a session.
#[derive(Default)]
struct RoutePolicy {
    sample: Option<bool>,
    count: u8,
    last_probe: Option<Instant>,
    // Respect a deliberate mode change on the panel until the cable changes.
    manual: Option<bool>,
}
impl RoutePolicy {
    fn candidate(&mut self, lane: &str, plugged: Option<bool>, panel_changed: bool,
                 now: Instant) -> Option<&'static str> {
        if panel_changed { self.manual = plugged; }
        if self.sample != plugged || plugged.is_none() {
            self.sample = plugged;
            self.count = 1;
            self.last_probe = None;
            return None;
        }
        self.count = self.count.saturating_add(1);
        if self.count < 2 || self.manual == plugged { return None; }
        self.manual = None;
        let next = if plugged? { "usb" } else { "wifi" };
        if next == lane || self.last_probe.is_some_and(|t| now.duration_since(t) < Duration::from_secs(10)) {
            return None;
        }
        self.last_probe = Some(now);
        Some(next)
    }
}

// A USB plug only signals power. A handover requires the paired screen and a
// prepared data channel, plus an authenticated status read on the new route.
fn verified_lane<'a>(probe: &'a Value, id: &str, requested: &str) -> Option<&'a str> {
    let r = &probe["resolved"];
    let lane = r["transport"].as_str()?;
    (probe["readiness"]["canStart"] == true && r["deviceId"] == id
        && matches!(lane, "usb" | "wifi") && (requested == "auto" || requested == lane)
        && r["pairingReady"] == true && (lane != "usb" || r["usbMatched"] == true))
        .then_some(lane)
}

struct LinkWatch {
    observed: Option<String>,
    progress_at: Instant,
}
impl LinkWatch {
    fn new() -> Self { Self { observed: None, progress_at: Instant::now() } }
    fn observe(&mut self, value: &Value, now: Instant) {
        // Current senders count both fresh frames and idle PING acknowledgements.
        // Older components only have the timestamp of the last status write.
        let marker = match value["responses"].as_u64() {
            Some(0) => None,
            Some(n) if self.observed.as_deref().and_then(|s| s.parse::<u64>().ok())
                .is_some_and(|last| last >= n) => None,
            Some(n) => Some(n.to_string()),
            None => value["checkedAt"].as_str().map(str::to_owned),
        };
        if marker.is_some() && marker != self.observed {
            self.observed = marker;
            self.progress_at = now;
        }
    }
    fn waiting_for_capture(&self, config: &StreamingConfig, acknowledged: u64, macos: bool, now: Instant) -> bool {
        // ScreenCaptureKit may request permission on the first manual capture of
        // an external or temporary display too. Never delay a live-stream recovery.
        let interactive = config.source == "mirror"
            || (macos && config.source == "extended" && !config.auto_start);
        interactive && acknowledged == 0 && now.duration_since(self.progress_at) < Duration::from_secs(65)
    }
    fn expired(&self, now: Instant) -> bool {
        now.duration_since(self.progress_at) >= Duration::from_secs(20)
    }
}

pub struct StreamingManager {
    lcd: Value,
    route: RoutePolicy,
    watch: LinkWatch,
    fallback_at: Option<Instant>,
    recoveries: u32,
    switched: u32,
    blocked_until_cards: std::collections::BTreeSet<String>,
    root: PathBuf,
    component: PathBuf,
    target: Option<StreamingTarget>,
    child: Option<Child>,
    session: Option<LaunchSession>,
    started: Option<String>,
    exit: Option<i32>,
    error: Option<String>,
    board: Value,
    connection: Value,
    probe: Option<(String, Instant, Value)>,
    follow_attempt: Option<Instant>,
    follow_key: String,
    follow_failures: u32,
    usb_prepared: bool,
    usb_retry: Option<Instant>,
}
impl StreamingManager {
    /// Packaged streaming/ directory, or tools/streaming/runtime in development.
    pub fn open(root: &Path, component_dir: &Path) -> Result<Self> {
        fs::create_dir_all(root).map_err(|e| format!("副屏操作失败：{e}"))?;
        let value = Self {
            root: root.into(),
            lcd: Value::Null,
            route: RoutePolicy::default(),
            watch: LinkWatch::new(),
            fallback_at: None,
            recoveries: 0,
            switched: 0,
            blocked_until_cards: Default::default(),
            component: component_dir.join(if cfg!(windows) { "DSC-streaming.exe" } else { "DSC-streaming" }),
            target: None,
            child: None,
            session: None,
            started: None,
            exit: None,
            error: None,
            board: empty_board(),
            connection: idle_connection(),
            probe: None,
            follow_attempt: None,
            follow_key: String::new(),
            follow_failures: 0,
            usb_prepared: false,
            usb_retry: None,
        };
        value.load()?;
        Ok(value)
    }
    pub fn set_panel_metrics(&mut self, lcd: Value) { self.lcd = lcd; }
    fn blocked(&self) -> bool {
        self.target.as_ref().is_some_and(|t| self.blocked_until_cards.contains(&t.device_id))
    }
    fn clear_block(&mut self) {
        if let Some(t) = &self.target { self.blocked_until_cards.remove(&t.device_id); }
    }
    // Losing the LAN management path does not revoke an authenticated USB stream.
    // Never use an offline selection to prepare, start, or redirect a sender.
    pub fn monitor_target(&mut self, target: Option<StreamingTarget>, offline: Option<crate::model::DeviceInfo>) -> Result<()> {
        self.monitor_with(target, offline, |t| {
            crate::secrets::get(&network::token_name(&t.address)).ok().flatten().as_ref() == Some(&t.token)
        })
    }
    fn monitor_with(&mut self, target: Option<StreamingTarget>, offline: Option<crate::model::DeviceInfo>,
                    credential_valid: impl FnOnce(&StreamingTarget) -> bool) -> Result<()> {
        if let Some(device) = offline.filter(|_| target.is_none() && self.child.is_some() && !self.blocked()) {
            let same_usb = self.session.as_ref().is_some_and(|s| {
                s.resolved["transport"] == "usb" && s.resolved["usbMatched"] == true
                    && device.id == s.target.device_id && device.address == s.target.address
                    && credential_valid(&s.target)
            });
            if same_usb {
                self.poll();
                if self.child.is_some() && self.watch.observed.is_some() { return Ok(()); }
            }
        }
        self.set_target(target)
    }
    pub fn set_target(&mut self, target: Option<StreamingTarget>) -> Result<()> {
        let target = target.filter(StreamingTarget::valid);
        let changed = match (&self.target, &target) {
            (Some(a), Some(b)) => {
                a.address != b.address || a.device_id != b.device_id || a.token != b.token || a.direct() != b.direct()
            }
            (None, None) => false,
            _ => true,
        };
        if changed {
            // A sender owns the target it started with. Revoke it before exposing
            // a new credential, even on the same IP and even in manual mode.
            if self.session.is_some() || self.child.is_some() {
                self.stop_owned(false)?;
                if self.session.is_some() { return Err("正在清理上一次副屏连接".into()); }
            }
            self.reset_retry();
            self.recoveries = 0;
            self.switched = 0;
            self.connection = idle_connection();
            self.board = empty_board();
            self.watch = LinkWatch::new();
            self.exit = None;
            self.error = None;
            self.started = None;
            self.fallback_at = None;
            self.lcd = Value::Null;
            self.route = RoutePolicy::default();
            self.usb_prepared = false;
            self.usb_retry = None;
            self.probe = None;
        }
        self.target = target;
        Ok(())
    }
    fn reset_retry(&mut self) {
        self.follow_failures = 0;
        self.follow_attempt = None;
        self.follow_key.clear();
    }
    fn retry_delay(&self) -> Duration {
        Duration::from_secs((2u64 << self.follow_failures.saturating_sub(1).min(4)).min(30))
    }
    fn failed(&mut self) {
        self.follow_failures = self.follow_failures.saturating_add(1);
        self.follow_attempt = Some(Instant::now());
    }
    fn supervisor(&self) -> Value {
        let waiting = self.child.is_none() && !self.blocked() && self.follow_failures > 0
            && self.load().is_ok_and(|s| s.config.auto_start);
        let retry = if waiting { self.follow_attempt.map(|at| self.retry_delay().saturating_sub(at.elapsed()).as_secs_f64().ceil() as u64) } else { None };
        let age = (self.child.is_some() && self.watch.observed.is_some()).then(|| self.watch.progress_at.elapsed().as_secs());
        json!({"recoveries":self.recoveries, "routeChanges":self.switched,
            "retryInSeconds":retry,"lastResponseSeconds":age,"failures":self.follow_failures,
            "manuallyStopped":self.blocked()})
    }
    fn load(&self) -> Result<Saved> {
        self.read_config().map(|(saved, _)| saved)
    }
    // Only migrate persisted preferences. New IPC requests must pass validate unchanged.
    fn read_config(&self) -> Result<(Saved, bool)> {
        let p = self.root.join("streaming.json");
        if !p.exists() {
            return Ok((Saved { revision: 0, capture_platform: String::new(), config: StreamingConfig::default() }, false));
        }
        let mut saved: Saved = serde_json::from_slice(&store::read_bounded(&p, 16384)?)
            .map_err(|_| "副屏配置文件损坏，原文件已保留")?;
        let mut migrated = saved.config.codec == "lossless";
        if migrated {
            saved.config.codec = "auto".into();
        }
        // A display ID and capture permissions are local to one platform. Only an
        // untagged legacy Windows IDD profile may retain its automatic start.
        let legacy_idd = saved.capture_platform.is_empty() && cfg!(windows)
            && capture_valid(&saved.config, true);
        if !legacy_idd && saved.capture_platform != std::env::consts::OS {
            saved.config.source = StreamingConfig::default().source;
            saved.config.display_id = "primary".into();
            saved.config.auto_start = false;
            saved.config.transmit_audio = false;
            saved.config.allow_input = false;
            migrated = true;
        }
        validate(&saved.config)?;
        Ok((saved, migrated))
    }
    fn lock(&self) -> Result<fs::File> {
        let f = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.root.join("streaming.lock"))
            .map_err(|e| format!("副屏操作失败：{e}"))?;
        f.try_lock().map_err(|_| "副屏配置正被其他操作使用")?;
        Ok(f)
    }
    fn check(&self, revision: u64) -> Result<(Saved, bool)> {
        let (saved, migrated) = self.read_config()?;
        if saved.revision != revision {
            return Err("副屏配置已变化，请刷新后重试".into());
        }
        Ok((saved, migrated))
    }
    fn store_config(&self, config: StreamingConfig, expected: u64) -> Result<()> {
        validate(&config)?;
        let (old, migrated) = self.check(expected)?;
        if !migrated && old.config == config && self.root.join("streaming.json").is_file() {
            return Ok(());
        }
        let revision = old
            .revision
            .checked_add(1)
            .filter(|r| *r <= 9007199254740991)
            .ok_or("配置修订号已达上限")?;
        store::atomic_json(
            &self.root.join("streaming.json"),
            &Saved { revision, capture_platform: std::env::consts::OS.into(), config },
        )
    }
    fn request(&self, operation: &str, config: &StreamingConfig) -> Value {
        // Reuse the authenticated wireless transport, without persisting an override.
        let mut route = config.clone();
        if route.transport == "auto" && self.target.as_ref().is_some_and(StreamingTarget::direct) {
            route.transport = "wifi".into();
        }
        json!({"operation":operation,"stateRoot":self.root,"config":route,"device":self.target.as_ref().map(StreamingTarget::request)})
    }
    fn preflight(&mut self, config: &StreamingConfig) -> Value {
        if !self.component.is_file() {
            return unavailable(
                "此版本未附带对应平台的副屏组件",
                "repair-installation",
                "unavailable",
            );
        }
        if std::env::var("T113_DESK_TEST_MODE").as_deref() == Ok("1") {
            return unavailable(
                "测试模式不会连接或采集真实设备",
                "connect-device",
                "unavailable",
            );
        }
        let key = format!(
            "{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
            config.source, config.display_id, config.transmit_audio, config.allow_input, config.auto_start,
            config.transport,
            config.profile,
            config.codec,
            config.fps,
            self.target.as_ref().map(|t| t.device_id.as_str()).unwrap_or("-")
        );
        if let Some((previous, when, value)) = &self.probe {
            if self.child.is_some()
                || (key == *previous && when.elapsed() < Duration::from_secs(if value["readiness"]["action"] == "connect-usb" || value["display"]["state"] == "timeout" { 3 } else if self.target.is_some() { 15 } else { 120 }))
            {
                return value.clone();
            }
        }
        let value = match rpc(
            &self.component,
            &self.request("probe", config),
            Duration::from_secs(24),
        ) {
            Ok(value) => value,
            Err(error) => unavailable(&error, "connect-device", "unavailable"),
        };
        self.probe = Some((key, Instant::now(), value.clone()));
        value
    }
    fn read_ack(&mut self) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let Ok(bytes) = store::read_bounded(&session.status, 16384) else {
            return;
        };
        let Ok(mut value) = serde_json::from_slice::<Value>(&bytes) else {
            return;
        };
        if value["nonce"] != session.status_nonce()
            || value["transport"] != session.resolved["transport"]
            || !["connecting", "receiving", "error"]
                .contains(&value["state"].as_str().unwrap_or(""))
        {
            return;
        }
        if value["state"] == "receiving" && value["framesAcknowledged"].as_u64().unwrap_or(0) == 0 {
            return;
        }
        let fresh;
        if let Some(timestamp) = value["checkedAt"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        {
            let age = chrono::Utc::now().signed_duration_since(timestamp).num_seconds();
            fresh = (-2..=8).contains(&age);
            if !fresh {
                value["state"] = json!("connecting");
                value["message"] = json!("等待桌面屏重新确认画面");
            }
        } else {
            return;
        }
        if let Some(object) = value.as_object_mut() {
            object.remove("nonce");
        }
        if self.child.is_none() { return; }
        if fresh && value["state"] != "error" { self.watch.observe(&value, Instant::now()); }
        if value["state"] == "receiving" {
            if self.watch.progress_at.elapsed() >= Duration::from_secs(8) {
                value["state"] = json!("connecting");
                value["message"] = json!("正在等待屏幕确认，恢复后会自动继续");
            } else {
                // Process creation alone is not a successful reconnect.
                self.follow_failures = 0;
            }
        }
        self.connection = value;
    }
    fn poll(&mut self) {
        self.read_ack();
        let ended = if let Some(child) = self.child.as_mut() {
            match child.try_wait() {
                Ok(Some(status)) => Some(status.code()),
                Err(_) => {
                    self.error = Some("读取发送器状态失败".into());
                    None
                }
                _ => None,
            }
        } else {
            None
        };
        let now = Instant::now();
        let frames = self.connection["framesAcknowledged"].as_u64().unwrap_or(0);
        let waiting_for_permission = self.session.as_ref().is_some_and(|s| {
            self.watch.waiting_for_capture(&s.config, frames, cfg!(target_os = "macos"), now)
        });
        if self.child.is_some() && ended.is_none() && !waiting_for_permission && self.watch.expired(now) {
            self.recoveries = self.recoveries.saturating_add(1);
            let auto = self.load().is_ok_and(|s| s.config.auto_start);
            if let Err(error) = self.stop_owned(!auto) { self.error = Some(error); }
            if auto { self.failed(); }
            self.connection["state"] = json!("error");
            self.connection["message"] = json!("20 秒未收到画面或保活确认，等待设备重新连接");
            return;
        }
        if let Some(exit) = ended {
            self.child = None;
            self.exit = exit;
            // CaptureClosed includes a revoked portal or a system Stop Sharing action.
            // Never silently start a new capture in response to either event.
            if exit == Some(23) && !cfg!(windows) {
                self.finish_capture();
                return;
            }
            self.error = Some("发送已停止，请检查连接后重试".into());
            self.connection["state"] = json!("error");
            self.connection["message"] = json!("发送已停止，请检查连接后重试");
            // Keep a device-requested video mode available for the supervisor
            // to reconnect. Explicit Stop still returns the screen to cards.
            if self.load().map(|s| s.config.auto_start).unwrap_or(false) {
                self.failed();
                if let Some(session)=self.session.as_mut(){session.restore_pending=false;}
            }
            if let Err(error) = self.cleanup_session() {
                self.error = Some(error);
            }
        }
    }
    pub fn workspace(&mut self) -> Result<Value> {
        self.workspace_inner(None)
    }
    pub fn preview(&mut self, config: StreamingConfig) -> Result<Value> {
        validate(&config)?;
        self.workspace_inner(Some(config))
    }
    fn workspace_inner(&mut self, draft: Option<StreamingConfig>) -> Result<Value> {
        self.poll();
        let saved = self.load()?;
        let config = draft.as_ref().unwrap_or(&saved.config);
        let probe = self.preflight(config);
        Ok(
            json!({"revision":saved.revision,"config":config,"savedConfig":saved.config,"dependencies":probe["dependencies"],"detected":probe["detected"],"readiness":probe["readiness"],"connection":self.connection,"panel":self.lcd,"supervisor":self.supervisor(),
            "senderProcess":{"state":if self.child.is_some(){"running"}else if self.error.is_some(){"error"}else if self.started.is_some(){"exited"}else{"stopped"},"owned":self.child.is_some(),"pid":self.child.as_ref().map(Child::id),"startedAt":self.started,"exitCode":self.exit,"error":self.error,"cleanupPending":self.session.is_some()&&self.child.is_none()},
            "board":self.board,"capabilities":{"extendedDesktop":cfg!(windows)||probe["display"]["extendedDesktop"]==true,
                "mirror":!cfg!(windows),"sources":probe["sources"],"videoPetOverlay":false,
                "input":probe["display"]["input"]==true,"inputMessage":probe["display"]["inputMessage"],
                "rotation":cfg!(windows)||probe["display"]["rotation"]==true}}),
        )
    }
    pub fn save(&mut self, config: StreamingConfig, expected_revision: u64) -> Result<Value> {
        let _lock = self.lock()?;
        if self.child.is_some() {
            return Err("请先停止串流再修改配置".into());
        }
        self.store_config(config, expected_revision)?;
        self.probe = None;
        self.workspace()
    }
    pub fn start(&mut self, config: StreamingConfig, expected_revision: u64) -> Result<Value> {
        let mut result = self.start_inner(config.clone(), expected_revision, false, Some(config))?;
        self.clear_block();
        self.reset_retry();
        result["supervisor"] = self.supervisor();
        Ok(result)
    }
    pub fn apply(&mut self, config: StreamingConfig, expected_revision:u64)->Result<Value>{
        validate(&config)?;
        let (saved, _) = self.check(expected_revision)?;
        if self.child.is_some() {
            // Changes to the background policy do not invalidate the encoder.
            let mut previous = saved.config;
            previous.auto_start = config.auto_start;
            if previous == config {
                let _lock = self.lock()?;
                self.store_config(config, expected_revision)?;
                return self.workspace();
            }
            let session = self.session.as_ref().ok_or("请重新连接桌面屏")?;
            let id = &session.target.device_id;
            if self.target.as_ref().is_none_or(|t| t.device_id != *id) {
                return Err("设备已变更，请重新选择桌面屏".into());
            }
            // Keep the actual route for quality-only changes in automatic mode.
            let mut trial = config.clone();
            if config.transport == "auto" && previous.transport == "auto" {
                trial.transport = session.resolved["transport"].as_str().ok_or("连接状态无效")?.into();
            }
            let p = rpc(&self.component, &self.request("probe", &trial), Duration::from_secs(12))?;
            let lane = verified_lane(&p, id, &trial.transport).ok_or_else(|| {
                if p["readiness"]["canStart"] == false {
                    format!("{}，已保留当前副屏", p["readiness"]["message"].as_str().unwrap_or("新连接未就绪"))
                } else { "新连接未通过验证，已保留当前副屏".to_string() }
            })?;
            trial.transport = lane.into();
            let status = rpc(&self.component, &self.request("route-status", &trial), Duration::from_secs(10))?;
            let current = if session.resolved["transport"] == "usb" { "wired" } else { "wireless" };
            if status["deviceId"] != *id || status["mode"] != current {
                return Err("屏幕模式已改变，请刷新后重试".into());
            }
            return self.replace_active(trial, expected_revision, Some(config), p);
        }
        if let Some(target)=self.target.as_ref(){
            rpc(&self.component,&json!({"operation":"configure","device":target.request(),"serial":null,"config":config}),Duration::from_secs(20))?;
        }
        self.save(config,expected_revision)
    }
    fn start_inner(&mut self, config: StreamingConfig, expected_revision: u64, following: bool, persist: Option<StreamingConfig>) -> Result<Value> {
        validate(&config)?;
        self.poll();
        if self.child.is_some() {
            return Err("本应用启动的发送器已在运行".into());
        }
        self.cleanup_session()?;
        let _lock = self.lock()?;
        self.check(expected_revision)?;
        let target = self.target.clone().ok_or("请先连接并配对桌面屏")?;
        let prepared = rpc(
            &self.component,
            &self.request("prepare", &config),
            Duration::from_secs(40),
        )?;
        let resolved = prepared
            .get("resolved")
            .filter(|v| {
                v["serial"].as_str().is_some()
                    && v["deviceId"] == target.device_id
                    && ["usb", "wifi"].contains(&v["transport"].as_str().unwrap_or(""))
                    && (config.transport == "auto" || v["transport"] == config.transport)
                    && (v["transport"] != "usb" || v["usbMatched"] == true)
            })
            .cloned()
            .ok_or("内置组件没有确认可用连接")?;
        let mode = if resolved["transport"] == "usb" {
            "wired"
        } else {
            "wireless"
        };
        if !target
            .capabilities
            .iter()
            .any(|v| v == &format!("mode.{mode}"))
        {
            return Err("当前设备程序尚未启用副屏接收功能".into());
        }
        let directory = tempfile::Builder::new()
            .prefix("streaming-session-")
            .tempdir_in(&self.root)
            .map_err(|_| "无法创建副屏会话")?
            .keep();
        let journal = directory.join("forward.json");
        let status = directory.join("status.json");
        let nonce = format!(
            "dsc-{}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros(),
            directory.file_name().unwrap().to_string_lossy()
        );
        self.session = Some(LaunchSession {
            directory,
            journal: journal.clone(),
            status: status.clone(),
            nonce: nonce.clone(),
            generation: 0,
            resolved: resolved.clone(),
            target: target.clone(),
            config: config.clone(),
            forward_cleaned: false,
            restore_pending: !following,
        });
        let switched = rpc(
            &self.component,
            &json!({"operation":"mode","device":target.request(),"serial":resolved["serial"],"mode":mode,"profile":config.profile,"fps":config.fps}),
            Duration::from_secs(20),
        );
        if let Err(error) = switched {
            let restored = self.cleanup_session();
            return Err(restored.err().unwrap_or(error));
        }
        self.spawn_sender(prepared, expected_revision, following, persist)
    }

    // The probe and the authenticated route-status check both run while the
    // old sender is alive. Keep its display lease only across the exact same
    // pairing. Never adopt a Windows output that was active before DSC.
    fn replace_active(&mut self, config: StreamingConfig, revision: u64,
                      persist: Option<StreamingConfig>, prepared: Value) -> Result<Value> {
        validate(&config)?;
        let target = self.target.as_ref().ok_or("请先连接并配对桌面屏")?;
        let session = self.session.as_ref().ok_or("副屏连接已结束")?;
        let resolved = &prepared["resolved"];
        let lane = verified_lane(&prepared, &target.device_id, &config.transport)
            .ok_or("新连接不可用，已保留当前副屏")?;
        if !session.can_reuse(target, resolved) {
            return Err("副屏配对已变化，请停止后重新连接".into());
        }
        if prepared["keepDisplayV1"] != true {
            // Backward compatibility with an independently installed sender.
            self.stop_owned(false)?;
            return self.start_inner(config, revision, true, persist);
        }
        let _lock = self.lock()?;
        self.check(revision)?;
        let mode = if lane == "usb" { "wired" } else { "wireless" };
        let generation = session.generation.checked_add(1).ok_or("请重新连接副屏")?;
        // A mode write may still be refused after a successful probe. Leave
        // the old process and the saved configuration untouched on refusal.
        rpc(&self.component, &json!({"operation":"mode","device":target.request(),
            "serial":resolved["serial"],"mode":mode,"profile":config.profile,"fps":config.fps}),
            Duration::from_secs(20))?;
        self.reap_sender()?;
        let session = self.session.as_mut().unwrap();
        session.generation = generation;
        session.resolved = resolved.clone();
        session.config = config;
        session.restore_pending = true;
        // The old process has exited. Discard only its status and unfinished
        // writes. The committed lease is the sole owner of the Windows output.
        for path in [session.status.clone(), session.status.with_extension("new"),
                     session.journal.with_extension("json.new")] {
            if let Err(e) = fs::remove_file(path) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    self.cleanup_session()?;
                    return Err("无法刷新副屏状态，请重新连接".into());
                }
            }
        }
        if !session.journal.is_file() {
            // Replaced before the previous process acquired any resource.
            session.nonce = session.status_nonce();
            session.generation = 0;
        }
        self.spawn_sender(prepared, revision, true, persist)
    }

    fn spawn_sender(&mut self, prepared: Value, expected_revision: u64, following: bool,
                    persist: Option<StreamingConfig>) -> Result<Value> {
        let session = self.session.as_ref().ok_or("副屏连接已结束")?;
        let mut request = json!({"config":session.config,"resolved":session.resolved,
            "journal":session.journal,"statusPath":session.status,"nonce":session.status_nonce()});
        if session.generation > 0 { request["leaseNonce"] = json!(session.nonce); }
        let mut command = Command::new(&self.component);
        command
            .arg("--launch")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        hidden(&mut command);
        let launched = (|| -> Result<Child> {
            let mut child = command.spawn().map_err(|_| "无法启动内置发送组件")?;
            let input = serde_json::to_vec(&request).map_err(|_| "无法准备串流请求")?;
            let result = child
                .stdin
                .take()
                .ok_or("无法传递串流参数")
                .and_then(|mut pipe| pipe.write_all(&input).map_err(|_| "无法传递串流参数"));
            if result.is_err() {
                let _ = child.kill();
                let _ = child.wait();
                return Err("无法传递串流参数".into());
            }
            Ok(child)
        })();
        match launched {
            Ok(child) => self.child = Some(child),
            Err(error) => {
                let restored = self.cleanup_session();
                return Err(restored.err().unwrap_or(error));
            }
        }
        if let Some(session)=self.session.as_mut(){session.restore_pending=true;}
        if let Some(settings) = persist {
            if let Err(e) = self.store_config(settings, expected_revision) {
                self.stop_owned(!following)?;
                return Err(e);
            }
        }
        self.watch = LinkWatch::new();
        self.started = Some(chrono::Utc::now().to_rfc3339());
        self.exit = None;
        self.error = None;
        self.board = empty_board();
        self.connection = json!({"state":"connecting","message":"正在连接桌面屏，等待画面确认","transport":self.session.as_ref().unwrap().resolved["transport"],"framesAcknowledged":0,"checkedAt":chrono::Utc::now().to_rfc3339()});
        self.probe = Some((String::new(), Instant::now(), prepared));
        self.workspace()
    }
    fn block_follow(&mut self) {
        if let Some(id) = self.session.as_ref().map(|s| &s.target.device_id)
            .or_else(|| self.target.as_ref().map(|t| &t.device_id)) {
            self.blocked_until_cards.insert(id.clone());
        }
        self.reset_retry();
        self.route = RoutePolicy::default();
    }
    fn finish_capture(&mut self) {
        self.block_follow();
        if let Some(session) = self.session.as_mut() { session.restore_pending = true; }
        self.started = None;
        self.probe = None;
        self.error = self.cleanup_session().err();
        self.connection = idle_connection();
        self.connection["message"] = json!("系统已结束屏幕共享。请确认显示器和权限后重新开始。");
    }
    pub fn stop(&mut self) -> Result<Value> {
        self.block_follow();
        self.stop_owned(true)?;
        self.workspace()
    }
    fn reap_sender(&mut self) -> Result<()> {
        if let Some(child) = self.child.as_mut() {
            if child.try_wait().map_err(|_| "无法读取发送状态")?.is_none() {
                child.kill().map_err(|_| "无法停止本次发送")?;
            }
            self.exit = child.wait().map_err(|_| "无法等待本次发送结束")?.code();
        }
        self.child = None;
        self.started = None;
        self.error = None;
        Ok(())
    }
    fn stop_owned(&mut self, restore: bool) -> Result<()> {
        self.reap_sender()?;
        if !restore {if let Some(session)=self.session.as_mut(){session.restore_pending=false;}}
        if let Err(error) = self.cleanup_session() {
            self.error = Some(error);
        }
        self.connection = idle_connection();
        self.probe = None;
        Ok(())
    }
    /// On a fresh, authenticated USB connection prime only the video credentials.
    /// A mode request is still required to start capture. Never keep spawning ADB
    /// when the cable is absent or the channel has already been verified.
    pub fn prepare_usb_link(&mut self, mode: Option<&str>, plugged: Option<bool>) -> Result<()> {
        if plugged == Some(false) {
            self.usb_prepared = false;
            self.usb_retry = None;
        }
        if plugged != Some(true) || mode != Some("cards")
            || self.child.is_some() || self.session.is_some() || self.usb_prepared
            || self.usb_retry.is_some_and(|at| at.elapsed() < Duration::from_secs(30))
            || !self.component.is_file() || std::env::var("T113_DESK_TEST_MODE").as_deref() == Ok("1")
        {
            return Ok(());
        }
        let Some(target) = self.target.as_ref() else { return Ok(()) };
        if !target.capabilities.iter().any(|s| matches!(s.as_str(), "mode.wired" | "mode.wireless")) {
            return Ok(());
        }
        let config = self.load()?.config;
        if !config.auto_start { return Ok(()); }
        self.usb_retry = Some(Instant::now());
        let _lock = self.lock()?;
        let reply = rpc(&self.component, &self.request("prime-channel", &config), Duration::from_secs(25))?;
        if reply["pairingReady"] != true { return Err("副屏配对未完成，请检查 USB 连接".into()); }
        self.usb_prepared = true;
        self.probe = None;
        Ok(())
    }
    /// Runs independently of any visible page. Only a freshly authenticated
    /// device mode can request capture; cards/offline never starts a sender.
    pub(crate) fn hub_available(&self)->bool{
        self.component.is_file()&&self.load().is_ok_and(|s|s.config.source=="extended"&&s.config.auto_start)
            &&std::env::var("T113_DESK_TEST_MODE").as_deref()!=Ok("1")
    }
    pub(crate) fn hub_lane(&self, target: &StreamingTarget, usb:bool)->Option<&'static str>{
        // The relay observes the next snapshot before monitor_target is run.
        // Never decide a wake-up using the previous screen's connection.
        let current = self.target.as_ref()?;
        if current.device_id != target.device_id || current.address != target.address
            || current.token != target.token || current.direct() != target.direct() { return None; }
        if !self.hub_available()||self.child.is_some()||self.session.is_some()||self.blocked(){return None}
        Some(match self.load().ok()?.config.transport.as_str(){"usb" if !usb=>return None,"usb"=>"wired","wifi"=>"wireless",_ if self.target.as_ref().is_some_and(StreamingTarget::direct)=>"wireless",_ if usb=>"wired",_=>"wireless"})
    }
    pub(crate) fn hub_running(&self,id:&str)->bool{self.child.is_some()&&self.session.as_ref().is_some_and(|s|s.target.device_id==id)}
    pub(crate) fn hub_receiving(&self,id:&str)->bool {
        self.hub_running(id) && self.connection["state"]=="receiving"
            && self.connection["framesAcknowledged"].as_u64().unwrap_or(0)>0
            && self.watch.progress_at.elapsed()<Duration::from_secs(8)
    }
    pub(crate) fn hub_cancelled(&self,id:&str)->bool {
        self.blocked_until_cards.contains(id) || !self.hub_available()
    }
    pub(crate) fn hub_diagnostics(&self,id:&str)->Value{
        if !self.target.as_ref().is_some_and(|t|t.device_id==id){return Value::Null}
        json!({"connection":self.connection,"panel":self.lcd,"running":self.hub_running(id),"recoveries":self.recoveries,"routeChanges":self.switched})
    }
    pub fn follow_device(&mut self, mode: Option<&str>, secondary: &Value, plugged: Option<bool>) -> Result<()> {
        self.poll();
        // A failed LAN request can coincide with a working cable after resume.
        // Re-check a previously requested session over the paired USB API only.
        let fallback;
        let (mode, secondary, plugged) = if let Some(mode) = mode {
            self.fallback_at = None;
            (mode, secondary, plugged)
        } else {
            let Some(target) = self.target.as_ref() else { return Ok(()) };
            if self.blocked() || !self.component.is_file()
                || !self.session.as_ref().is_some_and(|s|s.target.device_id==target.device_id)
                    && !self.follow_key.starts_with(&format!("{}:", target.device_id))
                || self.fallback_at.is_some_and(|t| t.elapsed()<Duration::from_secs(6)) { return Ok(()); }
            let mut trial=self.load()?.config;
            if !trial.auto_start || trial.transport!="auto" { return Ok(()); }
            trial.transport="usb".into();
            self.fallback_at=Some(Instant::now());
            let Ok(status)=rpc(&self.component,&self.request("route-status",&trial),Duration::from_secs(10)) else {return Ok(())};
            if status["deviceId"] != target.device_id {return Ok(())}
            fallback=status;
            (fallback["mode"].as_str().unwrap_or(""), &fallback["secondary"], Some(true))
        };
        let saved=self.load()?;
        let mut lane=match mode{"wired"=>"usb","wireless"=>"wifi","cards"=>{
            if self.child.is_some()||self.session.is_some(){self.stop_owned(false)?;}
            self.route = RoutePolicy::default();
            self.clear_block();
            self.reset_retry();
            if self.session.is_none() { self.error = None; self.connection = idle_connection(); }
            return Ok(())
        },_=>return Ok(())};
        if saved.config.source == "mirror" { return Ok(()); }
        if !saved.config.auto_start && self.child.is_none(){return Ok(())}
        let Some(target)=self.target.as_ref() else{return Ok(())};
        if self.blocked() { return Ok(()); }
        let mut config=saved.config;
        let mut handover = None;
        if config.transport == "auto" && !(target.direct() && lane == "wifi") {
            let panel_changed = self.child.is_some() && self.session.as_ref().is_some_and(|s|
                s.target.device_id == target.device_id && s.resolved["transport"] != lane);
            let now = Instant::now();
            let mut candidate = self.route.candidate(lane, plugged, panel_changed, now);
            // With a charging-only cable USB power can stay present after the
            // transport dies. Require repeated failures before trying the LAN.
            if candidate.is_none() && lane == "usb" && self.child.is_none()
                && self.follow_failures >= 2 && plugged == Some(true)
                && self.route.manual.is_none()
                && self.route.last_probe.is_none_or(|at| now.duration_since(at) >= Duration::from_secs(10)) {
                self.route.last_probe = Some(now);
                candidate = Some("wifi");
            }
            if let Some(candidate) = candidate {
                // Never stop a healthy sender for a charger, another ADB device,
                // an unpaired endpoint, or a LAN address that cannot be reached.
                let mut trial = config.clone();
                trial.transport = candidate.into();
                if let Ok(probe) = rpc(&self.component, &self.request("probe", &trial), Duration::from_secs(12)) {
                    if verified_lane(&probe, &target.device_id, candidate).is_some()
                        && rpc(&self.component, &self.request("route-status", &trial), Duration::from_secs(10))
                            .is_ok_and(|s| s["deviceId"] == target.device_id && s["mode"] == mode) {
                        lane = candidate;
                        handover = Some(probe);
                    }
                }
            }
        } else { self.route = RoutePolicy::default(); }
        config.transport=lane.into();
        if let Some(profile)=secondary["profile"].as_str().filter(|v|["quality","balanced","fast","original"].contains(v)){
            // A deliberate lower profile on the panel takes precedence over the host preset.
            if config.codec == "ultra" && profile != "original" { config.codec = "auto".into(); }
            config.profile=profile.into();
        }
        if let Some(fps)=secondary["fpsLimit"].as_u64().filter(|v|[30,45,60].contains(v)){config.fps=fps as u32;}
        let key=format!("{}:{lane}:{}:{}:{}",target.device_id,config.profile,config.fps,target.address);
        if self.child.is_some(){
            if self.session.as_ref().is_some_and(|s|s.target.device_id==target.device_id&&(lane!="wifi"||s.target.address==target.address)&&s.resolved["transport"]==lane&&s.config.codec==config.codec&&s.config.fps==config.fps&&s.config.profile==config.profile){return Ok(())}
        }
        if self.follow_key!=key{self.follow_key=key;self.follow_attempt=None;self.follow_failures=0;}
        let retry = self.retry_delay();
        if self.follow_attempt.is_some_and(|t|t.elapsed()<retry){return Ok(())}
        self.follow_attempt=Some(Instant::now());
        let changing_route = handover.is_some() || self.session.as_ref().is_some_and(|s| s.resolved["transport"] != lane);
        let result = if self.child.is_some() {
            // Panel-initiated changes have an authenticated mode, but still
            // need to check that the newly selected physical route is ours.
            let probe = match handover {
                Some(value) => Ok(value),
                None => rpc(&self.component, &self.request("probe", &config), Duration::from_secs(12)),
            };
            probe.and_then(|p| self.replace_active(config, saved.revision, None, p))
        } else {
            self.start_inner(config, saved.revision, true, None)
        };
        match result {
            Ok(_)=>{
                if changing_route { self.switched = self.switched.saturating_add(1); }
                Ok(())
            },
            Err(error)=>{
                self.failed();
                self.error = Some(error.clone());
                if self.child.is_none() {
                    self.connection["state"] = json!("error");
                    self.connection["message"] = json!(error);
                }
                Ok(())
            }
        }
    }
    fn cleanup_session(&mut self) -> Result<()> {
        if self.child.is_some() {
            return Err("发送器尚未停止，无法清理连接".into());
        }
        let Some(session) = self.session.as_mut() else {
            return Ok(());
        };
        // Mode restoration is independent of ADB cleanup. In particular after
        // USB -> Wi-Fi, an offline ADB daemon must not strand the panel in video.
        let mut pending = None;
        if !session.forward_cleaned {
            let _ = fs::remove_file(session.journal.with_extension("json.new"));
            match rpc(&self.component,
                &json!({"operation":"cleanup","journal":session.journal,"nonce":session.nonce,"serial":session.resolved["serial"]}),
                Duration::from_secs(12)) {
                Ok(_) => session.forward_cleaned = true,
                Err(error) => pending = Some(error),
            }
        }
        if session.restore_pending {
            if rpc(&self.component, &json!({"operation":"mode","device":session.target.request(),
                "serial":session.restore_serial(),"mode":"cards"}), Duration::from_secs(20)).is_ok() {
                session.restore_pending = false;
            } else {
                pending = Some("发送已停止，暂时无法恢复桌面卡片；连接设备后再次点击停止".into());
            }
        }
        if let Some(error) = pending { return Err(error); }
        for path in [
            session.status.clone(),
            session.status.with_extension("new"),
            session.directory.join("diagnostics.json"),
            session.directory.join("diagnostics.new"),
        ] {
            let _ = fs::remove_file(path);
        }
        let _ = fs::remove_dir(&session.directory);
        self.session = None;
        Ok(())
    }
    pub fn setup_display(&mut self) -> Result<Value> {
        if self.child.is_some() {
            return Err("请先停止串流再设置显示支持".into());
        }
        rpc(
            &self.component,
            &json!({"operation":"setup-display"}),
            Duration::from_secs(55),
        )?;
        self.probe = None;
        self.workspace()
    }
    /// A foreground, explicit action. Ordinary probes and auto-connect never request access.
    pub fn request_input_access(&mut self) -> Result<Value> {
        if !cfg!(target_os = "macos") || self.session.is_some() || self.child.is_some() {
            return Err("请在 Mac 上停止共享后再授权触控回传。".into());
        }
        let reply = rpc(&self.component, &json!({"operation":"request-input-access"}), Duration::from_secs(24))?;
        if reply["requested"] != true {
            return Err("请在系统设置的辅助功能中允许 DSC。".into());
        }
        self.refresh()
    }
    pub fn refresh(&mut self) -> Result<Value> {
        if self.session.is_none() {
            self.probe = None;
            return self.workspace();
        }
        self.control("status")
    }
    pub fn set_option(&mut self, option: StreamingOption, expected_revision: u64) -> Result<Value> {
        let _lock = self.lock()?;
        self.check(expected_revision)?;
        if option.option == "transport" {
            return Err("请停止串流后选择连接方式，再点击开始".into());
        }
        self.control(&action(&option)?)
    }
    fn control(&mut self, action: &str) -> Result<Value> {
        let session = self.session.as_ref().ok_or("请先开始串流")?;
        let result = rpc(
            &self.component,
            &json!({"operation":"control","resolved":session.resolved,"action":action}),
            Duration::from_secs(15),
        );
        self.board = match result {
            Ok(value) => normalize(&value["status"]),
            Err(error) => {
                let mut board = empty_board();
                board["state"] = json!("error");
                board["error"] = json!(error);
                board
            }
        };
        self.workspace()
    }
}
impl Drop for StreamingManager {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.child = None;
        let _ = self.cleanup_session();
    }
}
fn normalize(s: &Value) -> Value {
    let mut out = empty_board();
    out["state"] = json!("reachable");
    out["checkedAt"] = json!(chrono::Utc::now().to_rfc3339());
    for key in ["via", "controlProtocol", "mode"] {
        out[key] = s[key].clone();
    }
    let number = |key: &str| {
        s[key]
            .as_u64()
            .or_else(|| s[key].as_str().and_then(|v| v.parse().ok()))
    };
    for (src, dst) in [
        ("brightness", "brightness"),
        ("cap", "fpsCap"),
        ("transparency", "transparency"),
        ("frames", "frames"),
        ("p95", "p95FrameMs"),
        ("fb_valid", "scanoutValid"),
        ("fb_failures", "scanoutFailures"),
        ("fb_restores", "scanoutRestores"),
        ("verrors", "decoderErrors"),
        ("refine_commits", "refineCommits"),
    ] {
        out[dst] = json!(number(src));
    }
    for key in ["connected", "visible"] {
        out[key] = json!(number(key).map(|n| n != 0));
    }
    out["contentFps"] = json!(number("fps10").map(|n| n as f64 / 10.));
    out["profile"] =
        json!(number("profile")
            .and_then(|i| ["quality", "balanced", "fast", "original"].get(i as usize).copied()));
    out["hud"] =
        json!(number("hud").and_then(|i| ["off", "compact", "detail"].get(i as usize).copied()));
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct_group_resolves_auto_only_on_the_verified_endpoint() {
        let root = tempfile::tempdir().unwrap();
        let mut manager = StreamingManager::open(root.path(),Path::new("missing")).unwrap();
        let mut target = StreamingTarget { address:"192.168.49.1:17832".into(), device_id:"dsc-test".into(),
            token:"test".into(),capabilities:vec!["mode.wireless".into()] };
        let mut config=StreamingConfig::default();
        manager.set_target(Some(target.clone())).unwrap();
        assert_eq!(manager.request("prepare", &config)["config"]["transport"],"auto");
        target.capabilities.push("network.p2p.v1".into());
        manager.set_target(Some(target.clone())).unwrap();
        assert_eq!(manager.request("prepare", &config)["config"]["transport"],"wifi");
        assert_eq!(config.transport,"auto");
        config.transport="usb".into();
        assert_eq!(manager.request("prepare", &config)["config"]["transport"],"usb");
        target.address="192.168.0.15".into();
        assert!(!target.direct());
    }
    #[cfg(windows)]
    fn sleeper() -> Child {
        let mut command = Command::new("powershell.exe");
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Start-Sleep -Seconds 20",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        hidden(&mut command);
        command.spawn().unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn losing_management_keeps_only_a_confirmed_usb_session_for_the_same_screen() {
        let root = tempfile::tempdir().unwrap();
        let device = crate::model::DeviceInfo { id: "a".into(), address: "192.168.0.42".into(), ..Default::default() };
        let target = StreamingTarget { device_id: device.id.clone(), address: device.address.clone(),
            token: "mock".into(), capabilities: vec![] };
        for reason in ["switched", "revoked", "manual", "timeout"] {
            let mut manager = StreamingManager::open(root.path(), Path::new("missing")).unwrap();
            manager.set_target(Some(target.clone())).unwrap();
            let directory = root.path().join(reason);
            fs::create_dir(&directory).unwrap();
            manager.session = Some(LaunchSession {
                status: directory.join("status.json"), journal: directory.join("forward.json"), directory,
                target: target.clone(), nonce: "test".into(), generation: 0, config: StreamingConfig::default(),
                forward_cleaned: true, restore_pending: false, resolved: json!({"transport":"usb", "usbMatched":true}),
            });
            manager.child = Some(sleeper());
            manager.watch.observe(&json!({"responses": 1}), Instant::now());
            manager.monitor_with(None, Some(device.clone()), |_| true).unwrap();
            assert!(manager.child.is_some());
            let mut offline = device.clone();
            if reason == "switched" { offline.id = "b".into(); }
            if reason == "timeout" { manager.watch.progress_at -= Duration::from_secs(21); }
            manager.monitor_with(None, (reason != "manual").then_some(offline), |_| reason != "revoked").unwrap();
            assert!(manager.child.is_none() && manager.session.is_none(), "{reason}");
        }
    }
    #[cfg(windows)]
    #[test]
    fn stop_reaps_only_our_owned_process() {
        let directory = tempfile::tempdir().unwrap();
        let mut manager = StreamingManager::open(directory.path(), Path::new("missing")).unwrap();
        let mut unrelated = sleeper();
        manager.child = Some(sleeper());
        let result = manager.stop();
        let untouched = unrelated.try_wait().unwrap().is_none();
        let _ = unrelated.kill();
        let _ = unrelated.wait();
        assert_eq!(result.unwrap()["senderProcess"]["state"], "stopped");
        assert!(untouched);
    }
    #[test]
    fn default_preferences_need_no_paths() {
        let c = StreamingConfig::default();
        assert!(validate(&c).is_ok());
        assert!(c.sender_path.is_empty() && c.python_path.is_empty() && c.serial.is_empty());
        let short: StreamingConfig =
            serde_json::from_value(json!({"transport":"wifi","fps":45})).unwrap();
        assert_eq!(short.codec, "auto");
        assert_eq!(short.auto_start,cfg!(windows));
        assert!(!short.transmit_audio);
        assert_eq!(short.profile,"balanced");
    }
    #[test]
    fn audio_is_opt_in_and_shared_screen_cannot_auto_start() {
        let mut cfg = StreamingConfig::default();
        assert!(!cfg.transmit_audio);
        cfg.transmit_audio = true;
        validate(&cfg).unwrap();
        assert_eq!(serde_json::from_value::<StreamingConfig>(json!(cfg)).unwrap(), cfg);
        cfg.source = "mirror".into();
        cfg.auto_start = true;
        assert!(validate(&cfg).is_err());
        cfg.auto_start = false;
        cfg.display_id = "../../unsafe".into();
        assert!(validate(&cfg).is_err());
    }
    #[test]
    fn platform_capture_modes_are_distinct_and_fail_closed() {
        for (source, display_id, auto_start, allow_input, windows, unix) in [
            ("mirror", "primary", false, false, false, true),
            ("mirror", "78", false, true, false, true),
            ("mirror", "78", true, false, false, false),
            ("mirror", "virtual", false, false, false, false),
            ("extended", "primary", true, false, true, false),
            ("extended", "primary", false, true, false, false),
            ("extended", "virtual", true, false, false, true),
            ("extended", "78", true, true, false, true),
            ("extended", "0", false, false, false, false),
            ("extended", "0078", false, false, false, false),
        ] {
            let c = StreamingConfig { source: source.into(), display_id: display_id.into(),
                auto_start, allow_input, ..Default::default() };
            assert_eq!(capture_valid(&c, true), windows);
            assert_eq!(capture_valid(&c, false), unix);
        }
    }
    #[test]
    fn imported_config_never_shares_an_unrelated_display_or_its_audio() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("streaming.json");
        let old = Saved { capture_platform: if cfg!(windows) { "linux" } else { "windows" }.into(),
            revision: 7, config: StreamingConfig { source:"extended".into(),
                display_id: if cfg!(windows) { "78" } else { "primary" }.into(),
                auto_start:true, allow_input:cfg!(windows), transmit_audio:true,
                transport:"wifi".into(), fps:45, ..Default::default() } };
        fs::write(&file, serde_json::to_vec(&old).unwrap()).unwrap();
        let m = StreamingManager::open(dir.path(), Path::new("missing")).unwrap();
        let (saved, migrated) = m.read_config().unwrap();
        assert!(migrated);
        assert_eq!(saved.config, StreamingConfig { transport:"wifi".into(), fps:45,
            auto_start:false, ..Default::default() });
        assert!(!m.hub_available());
        m.store_config(saved.config, 7).unwrap();
        let (saved, migrated) = m.read_config().unwrap();
        assert!(!migrated);
        assert_eq!(saved.capture_platform, std::env::consts::OS);
        assert_eq!(saved.revision, 8);
    }
    #[test]
    fn handover_requires_a_paired_channel_for_the_current_device() {
        let mut probe = json!({"readiness":{"canStart":true}, "resolved":{
            "deviceId":"a","transport":"usb","pairingReady":true,"usbMatched":true}});
        assert_eq!(verified_lane(&probe,"a","auto"), Some("usb"));
        assert_eq!(verified_lane(&probe,"a","wifi"), None);
        assert_eq!(verified_lane(&probe,"b","usb"), None);
        probe["resolved"]["usbMatched"] = json!(false);
        assert_eq!(verified_lane(&probe,"a","auto"), None);
        probe["resolved"]["transport"] = json!("wifi");
        assert_eq!(verified_lane(&probe,"a","wifi"), Some("wifi"));
        probe["resolved"]["pairingReady"] = json!(false);
        assert_eq!(verified_lane(&probe,"a","auto"), None);
    }
    #[test]
    fn failed_start_keeps_saved_route_and_stop_preference() {
        let dir = tempfile::tempdir().unwrap();
        let mut m = StreamingManager::open(dir.path(), Path::new("missing")).unwrap();
        m.set_target(Some(StreamingTarget { address:"192.168.0.1".into(),device_id:"test".into(),
            token:"test".into(),capabilities:vec![] })).unwrap();
        m.stop().unwrap();
        let saved = m.load().unwrap();
        let mut draft = saved.config.clone();
        draft.transport = "wifi".into();
        assert!(m.start(draft,saved.revision).is_err());
        assert_eq!(m.load().unwrap().config,saved.config);
        assert!(m.blocked());
    }
    #[test]
    fn unplug_replug_requires_stable_signal_and_respects_panel() {
        let t=Instant::now();
        let mut p=RoutePolicy::default();
        assert_eq!(p.candidate("usb",Some(false),false,t),None);
        assert_eq!(p.candidate("usb",Some(true),false,t),None);
        assert_eq!(p.candidate("usb",Some(false),false,t),None);
        assert_eq!(p.candidate("usb",Some(false),false,t),Some("wifi"));
        assert_eq!(p.candidate("wifi",Some(true),false,t),None);
        assert_eq!(p.candidate("wifi",Some(true),false,t),Some("usb"));
        assert_eq!(p.candidate("wifi",Some(true),true,t),None);
        assert_eq!(p.candidate("wifi",Some(true),false,t+Duration::from_secs(40)),None);
    }
    #[test]
    fn system_stop_cancels_pending_retry_only_for_the_current_screen() {
        let root = tempfile::tempdir().unwrap();
        let mut m = StreamingManager::open(root.path(), Path::new("missing")).unwrap();
        let screen = |id: &str| Some(StreamingTarget { device_id: id.into(),
            address: "192.168.0.42".into(), token: "test".into(), capabilities: vec![] });
        m.set_target(screen("office")).unwrap();
        m.failed();
        m.connection = json!({"state":"receiving", "framesAcknowledged":104});
        m.finish_capture();
        assert!(m.blocked());
        assert!(m.follow_attempt.is_none());
        assert_ne!(m.connection["state"], "receiving");
        m.set_target(screen("lab")).unwrap();
        assert!(!m.blocked());
        m.follow_device(Some("cards"), &Value::Null, None).unwrap();
        m.set_target(screen("office")).unwrap();
        m.follow_device(Some("wireless"), &Value::Null, None).unwrap();
        assert!(m.blocked() && m.follow_attempt.is_none());
        m.follow_device(Some("cards"), &Value::Null, None).unwrap();
        assert!(!m.blocked());
    }
    #[test]
    fn switching_targets_discards_measurements_but_preserves_explicit_stop_per_device() {
        let root = tempfile::tempdir().unwrap();
        let mut m = StreamingManager::open(root.path(),Path::new("missing")).unwrap();
        let screen = |id: &str| Some(StreamingTarget { address: "192.168.49.1:17832".into(),
            device_id: id.into(), token: "test".into(), capabilities: vec!["network.p2p.v1".into()] });
        m.set_target(screen("a")).unwrap();
        m.stop().unwrap();
        m.failed(); m.recoveries=4;
        m.connection = json!({"state":"receiving","contentFps":60});
        m.set_target(screen("b")).unwrap();
        assert!(!m.blocked());
        assert!(m.connection["contentFps"].is_null());
        assert_eq!(m.supervisor()["recoveries"],0);
        assert!(m.supervisor()["retryInSeconds"].is_null());
        m.follow_device(Some("cards"), &Value::Null, None).unwrap();
        m.set_target(screen("a")).unwrap();
        assert!(m.blocked());
        m.follow_device(Some("wireless"), &Value::Null, None).unwrap();
        assert!(m.follow_attempt.is_none());
    }
    #[cfg(windows)]
    #[test]
    fn handover_is_pairing_scoped_and_rejects_old_frame_confirmations() {
        let root = tempfile::tempdir().unwrap();
        let mut m = StreamingManager::open(root.path(), Path::new("missing")).unwrap();
        let target = StreamingTarget { device_id: "screen".into(), address:"192.168.0.42".into(),
            token: "local".into(), capabilities: vec![] };
        let directory = root.path().join("session");
        fs::create_dir(&directory).unwrap();
        let status = directory.join("status.json");
        let next = json!({"deviceId":"screen","transport":"wifi","serial":"board","channel":"a"});
        let mut session = LaunchSession {
            status: status.clone(), journal: directory.join("forward.json"), directory, generation: 1,
            target: target.clone(), nonce: "lease".into(), config: StreamingConfig::default(),
            forward_cleaned: false, restore_pending: false, resolved: next.clone(),
        };
        assert!(session.can_reuse(&target, &next));
        for key in ["channel", "deviceId", "serial"] {
            let mut changed = next.clone(); changed[key] = json!("unrelated");
            assert!(!session.can_reuse(&target, &changed));
        }
        let mut revoked = target.clone(); revoked.token = "renewed".into();
        assert!(!session.can_reuse(&revoked, &next));
        session.forward_cleaned = true;
        m.session = Some(session); m.child = Some(sleeper());
        for (nonce, lane, live) in [("lease","wifi",false),("lease-1","usb",false),("lease-1","wifi",true)] {
            let record = json!({"nonce":nonce,"transport":lane,"state":"receiving","responses":4,
                "checkedAt":chrono::Utc::now().to_rfc3339(),"framesAcknowledged":3});
            fs::write(&status, record.to_string()).unwrap();
            m.read_ack();
            assert_eq!(m.hub_receiving("screen"),live);
        }
    }
    #[cfg(windows)]
    #[test]
    fn resume_needs_the_current_selection_not_the_previous_device_or_token() {
        let root = tempfile::tempdir().unwrap();
        let mut m = StreamingManager::open(root.path(),root.path()).unwrap();
        fs::write(&m.component, "test").unwrap();
        let t = StreamingTarget { device_id:"a".into(),address:"192.168.0.41".into(),token:"key".into(),capabilities:vec![] };
        assert_eq!(m.hub_lane(&t, true),None);
        m.set_target(Some(t.clone())).unwrap();
        assert_eq!(m.hub_lane(&t, true),Some("wired"));
        assert_eq!(m.hub_lane(&t, false),Some("wireless"));
        for other in [StreamingTarget { token:"new".into(),..t.clone() },
                      StreamingTarget { device_id:"b".into(),..t.clone() }] {
            assert_eq!(m.hub_lane(&other, true),None);
        }
    }
    #[test]
    fn interactive_grace_only_applies_before_the_first_frame() {
        let watch = LinkWatch::new();
        let waiting = watch.progress_at + Duration::from_secs(21);
        let deadline = watch.progress_at + Duration::from_secs(65);
        let mut config = StreamingConfig {
            source: "extended".into(), display_id: "virtual".into(), auto_start: false, ..Default::default()
        };
        assert!(watch.expired(waiting));
        assert!(watch.waiting_for_capture(&config, 0, true, waiting));
        assert!(!watch.waiting_for_capture(&config, 0, true, deadline));
        assert!(!watch.waiting_for_capture(&config, 1, true, waiting));
        assert!(!watch.waiting_for_capture(&config, 0, false, waiting));
        config.display_id = "2".into();
        assert!(watch.waiting_for_capture(&config, 0, true, waiting));
        config.auto_start = true;
        assert!(!watch.waiting_for_capture(&config, 0, true, waiting));
        config.source = "mirror".into();
        config.auto_start = false;
        assert!(watch.waiting_for_capture(&config, 0, false, waiting));
        assert!(!watch.waiting_for_capture(&config, 7, false, waiting));
    }
    #[test]
    fn idle_acks_keep_session_but_old_status_writes_do_not() {
        let mut w=LinkWatch::new();let t=Instant::now();
        w.observe(&json!({"responses":0,"checkedAt":"starting"}),t);
        assert!(w.observed.is_none());
        w.observe(&json!({"responses":1}),t);
        w.observe(&json!({"responses":2}),t+Duration::from_secs(12));
        assert!(!w.expired(t+Duration::from_secs(25)));
        w.observe(&json!({"responses":2,"checkedAt":"new"}),t+Duration::from_secs(28));
        w.observe(&json!({"responses":1}),t+Duration::from_secs(29));
        assert!(w.expired(t+Duration::from_secs(33)));
    }
    #[test]
    fn following_cards_and_offline_never_initiates_capture(){
        let directory=tempfile::tempdir().unwrap();
        let mut manager=StreamingManager::open(directory.path(),Path::new("missing")).unwrap();
        manager.follow_device(None,&Value::Null,None).unwrap();
        manager.follow_device(Some("cards"),&Value::Null,None).unwrap();
        manager.follow_device(Some("wireless"),&Value::Null,None).unwrap();
        assert!(manager.child.is_none()&&manager.session.is_none());
        assert!(manager.follow_attempt.is_none());
    }
    #[test]
    fn disabled_following_does_not_start_a_paired_screen(){
        let directory=tempfile::tempdir().unwrap();let mut manager=StreamingManager::open(directory.path(),Path::new("missing")).unwrap();
        let mut config=StreamingConfig::default();config.auto_start=false;manager.store_config(config,0).unwrap();
        manager.set_target(Some(StreamingTarget{address:"http://127.0.0.1:17832".into(),device_id:"test-device".into(),token:"test-token".into(),capabilities:vec!["mode.wireless".into()]})).unwrap();
        manager.follow_device(Some("wireless"),&Value::Null,None).unwrap();
        assert!(manager.child.is_none()&&manager.follow_attempt.is_none()&&manager.error.is_none());
    }
    #[test]
    fn optimistic_save_and_missing_bundle_are_actionable() {
        let d = tempfile::tempdir().unwrap();
        let mut m = StreamingManager::open(d.path(), Path::new("missing")).unwrap();
        let mut c = StreamingConfig::default();
        c.fps = 45;
        assert_eq!(m.save(c.clone(), 0).unwrap()["revision"], 1);
        assert!(m.save(c, 0).is_err());
        let w = m.workspace().unwrap();
        assert_eq!(w["readiness"]["action"], "repair-installation");
        assert_eq!(w["connection"]["state"], "idle");
        assert!(!d.path().join("state.json").exists());
    }
    #[test]
    fn draft_preflight_does_not_save() {
        let d = tempfile::tempdir().unwrap();
        let mut m = StreamingManager::open(d.path(), Path::new("missing")).unwrap();
        let mut c = StreamingConfig::default();
        c.transport = "wifi".into();
        assert_eq!(m.preview(c).unwrap()["config"]["transport"], "wifi");
        assert_eq!(m.workspace().unwrap()["config"]["transport"], "auto");
        assert!(!d.path().join("streaming.json").exists());
    }
    #[test]
    fn retired_lossless_is_migrated_on_disk_only_and_cannot_be_requested() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("streaming.json");
        let mut config = StreamingConfig {
            codec: "lossless".into(), transport: "wifi".into(), profile: "original".into(),
            fps: 45, auto_start: false, ..Default::default()
        };
        let old = json!({ "revision": 7, "config": config }).to_string();
        fs::write(&file, &old).unwrap();
        let mut m = StreamingManager::open(dir.path(), Path::new("missing")).unwrap();
        assert!(m.preview(config.clone()).is_err());
        assert!(m.save(config.clone(), 7).is_err());
        assert!(m.apply(config.clone(), 7).is_err());
        assert!(m.start(config.clone(), 7).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), old);
        config.codec = "auto".into();
        assert_eq!(m.workspace().unwrap()["config"], json!(config));
        assert!(m.save(config.clone(), 6).is_err());
        m.save(config.clone(), 7).unwrap();
        let saved: Saved = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        assert_eq!(saved.config, config);
        assert_eq!(saved.revision, 8);
        assert_eq!(m.save(config, 8).unwrap()["revision"], 8);
    }
    #[test]
    fn ultra_requires_the_native_panel_profile() {
        let mut config=StreamingConfig { codec:"ultra".into(), ..Default::default() };
        assert!(validate(&config).is_err());
        config.profile="original".into();
        let roundtrip: StreamingConfig=serde_json::from_value(json!(config)).unwrap();
        assert_eq!(roundtrip.codec,"ultra");
        assert!(validate(&roundtrip).is_ok());
    }
    #[test]
    fn original_profile_round_trip() {
        let config=StreamingConfig { profile:"original".into(), transport:"usb".into(), ..Default::default() };
        assert!(validate(&config).is_ok());
        assert_eq!(action(&StreamingOption{option:"profile".into(),value:json!("original")}).unwrap(), "profile-original");
        assert_eq!(normalize(&json!({"mode":"usb", "profile":3}))["profile"], "original");
        assert_eq!(normalize(&json!({"mode":"usb", "profile":0}))["profile"], "quality");
    }
    #[test]
    fn option_allowlist() {
        assert_eq!(
            action(&StreamingOption {
                option: "profile".into(),
                value: json!("fast")
            })
            .unwrap(),
            "profile-fast"
        );
        assert!(action(&StreamingOption {
            option: "command".into(),
            value: json!("stop")
        })
        .is_err());
    }
    #[test]
    fn wireless_missing_metrics_stay_unknown() {
        let b = normalize(
            &json!({"mode":"wifi","via":"wifi","controlProtocol":"CTL2","profile":2,"cap":60}),
        );
        assert!(b["connected"].is_null());
        assert!(b["contentFps"].is_null());
        assert_eq!(b["profile"], "fast");
    }
    #[test]
    fn process_running_does_not_create_frame_evidence() {
        let d = tempfile::tempdir().unwrap();
        let mut m = StreamingManager::open(d.path(), Path::new("missing")).unwrap();
        m.started = Some("test".into());
        let w = m.workspace().unwrap();
        assert_eq!(w["connection"]["state"], "idle");
        assert!(w["board"]["visible"].is_null());
    }
}
