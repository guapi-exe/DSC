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
            source: "extended".into(),
            sender_path: String::new(),
            python_path: String::new(),
            serial: String::new(),
            address: String::new(),
            transport: "auto".into(),
            codec: "auto".into(),
            fps: 60,
            profile: "balanced".into(),
            auto_start: true,
        }
    }
}
fn validate(c: &StreamingConfig) -> Result<()> {
    if c.schema_version != 1
        || c.source != "extended"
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
    #[cfg(not(windows))]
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
        return Err("此版本未附带 Windows 串流组件".into());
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
    resolved: Value,
    target: StreamingTarget,
    config: StreamingConfig,
    forward_cleaned: bool,
    restore_pending: bool,
}
pub struct StreamingManager {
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
            component: component_dir.join("DSC-streaming.exe"),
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
    pub fn set_target(&mut self, target: Option<StreamingTarget>) {
        let changed = match (&self.target, &target) {
            (Some(a), Some(b)) => {
                a.address != b.address || a.device_id != b.device_id || a.token != b.token
            }
            (None, None) => false,
            _ => true,
        };
        if changed {
            self.usb_prepared = false;
            self.usb_retry = None;
            self.probe = None;
        }
        self.target = target.filter(StreamingTarget::valid);
    }
    fn load(&self) -> Result<Saved> {
        self.read_config().map(|(saved, _)| saved)
    }
    // Only migrate persisted preferences. New IPC requests must pass validate unchanged.
    fn read_config(&self) -> Result<(Saved, bool)> {
        let p = self.root.join("streaming.json");
        if !p.exists() {
            return Ok((Saved { revision: 0, config: StreamingConfig::default() }, false));
        }
        let mut saved: Saved = serde_json::from_slice(&store::read_bounded(&p, 16384)?)
            .map_err(|_| "副屏配置文件损坏，原文件已保留")?;
        let migrated = saved.config.codec == "lossless";
        if migrated {
            saved.config.codec = "auto".into();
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
            &Saved { revision, config },
        )
    }
    fn request(&self, operation: &str, config: &StreamingConfig) -> Value {
        json!({"operation":operation,"stateRoot":self.root,"config":config,"device":self.target.as_ref().map(StreamingTarget::request)})
    }
    fn preflight(&mut self, config: &StreamingConfig) -> Value {
        if !cfg!(windows) {
            return unavailable(
                "扩展桌面串流需要 Windows",
                "repair-installation",
                "unavailable",
            );
        }
        if !self.component.is_file() {
            return unavailable(
                "此版本未附带 Windows 串流组件",
                "repair-installation",
                "unavailable",
            );
        }
        if self.target.is_none() {
            return unavailable("请先连接并配对桌面屏", "connect-device", "device-required");
        }
        if std::env::var("T113_DESK_TEST_MODE").as_deref() == Ok("1") {
            return unavailable(
                "测试模式不会连接或采集真实设备",
                "connect-device",
                "unavailable",
            );
        }
        let key = format!(
            "{}:{}:{}:{}",
            config.transport,
            config.codec,
            config.fps,
            self.target.as_ref().map(|t| &t.device_id).unwrap()
        );
        if let Some((previous, when, value)) = &self.probe {
            if self.child.is_some()
                || (key == *previous && when.elapsed() < Duration::from_secs(15))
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
        if value["nonce"] != session.nonce
            || !["connecting", "receiving", "error"]
                .contains(&value["state"].as_str().unwrap_or(""))
        {
            return;
        }
        if value["state"] == "receiving" && value["framesAcknowledged"].as_u64().unwrap_or(0) == 0 {
            return;
        }
        if let Some(timestamp) = value["checkedAt"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        {
            if self.child.is_some()
                && chrono::Utc::now()
                    .signed_duration_since(timestamp)
                    .num_seconds()
                    > 8
            {
                value["state"] = json!("connecting");
                value["message"] = json!("等待桌面屏重新确认画面");
            }
        } else {
            return;
        }
        if let Some(object) = value.as_object_mut() {
            object.remove("nonce");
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
        if let Some(exit) = ended {
            self.child = None;
            self.exit = exit;
            self.error = Some("发送已停止，请检查连接后重试".into());
            self.connection["state"] = json!("error");
            self.connection["message"] = json!("发送已停止，请检查连接后重试");
            // Keep a device-requested video mode available for the supervisor
            // to reconnect. Explicit Stop still returns the screen to cards.
            if self.load().map(|s| s.config.auto_start).unwrap_or(false) {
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
        let config = draft.unwrap_or(saved.config);
        let probe = self.preflight(&config);
        Ok(
            json!({"revision":saved.revision,"config":config,"dependencies":probe["dependencies"],"detected":probe["detected"],"readiness":probe["readiness"],"connection":self.connection,
            "senderProcess":{"state":if self.child.is_some(){"running"}else if self.error.is_some(){"error"}else if self.started.is_some(){"exited"}else{"stopped"},"owned":self.child.is_some(),"pid":self.child.as_ref().map(Child::id),"startedAt":self.started,"exitCode":self.exit,"error":self.error,"cleanupPending":self.session.is_some()&&self.child.is_none()},
            "board":self.board,"capabilities":{"extendedDesktop":true,"mirror":false,"videoPetOverlay":false}}),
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
        self.start_inner(config, expected_revision, false)
    }
    pub fn apply(&mut self, config: StreamingConfig, expected_revision:u64)->Result<Value>{
        validate(&config)?;self.check(expected_revision)?;
        let running=self.child.is_some();
        let serial=self.session.as_ref().map(|s|s.resolved["serial"].clone()).unwrap_or(Value::Null);
        if running{self.stop_owned(false)?;}
        if let Some(target)=self.target.as_ref(){
            rpc(&self.component,&json!({"operation":"configure","device":target.request(),"serial":serial,"config":config}),Duration::from_secs(20))?;
        }
        if running{return self.start_inner(config,expected_revision,true)}
        self.save(config,expected_revision)
    }
    fn start_inner(&mut self, config: StreamingConfig, expected_revision: u64, following: bool) -> Result<Value> {
        validate(&config)?;
        self.poll();
        if self.child.is_some() {
            return Err("本应用启动的发送器已在运行".into());
        }
        self.cleanup_session()?;
        let _lock = self.lock()?;
        self.store_config(config.clone(), expected_revision)?;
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
                    && ["usb", "wifi"].contains(&v["transport"].as_str().unwrap_or(""))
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
        let request = json!({"config":config,"resolved":resolved,"journal":journal,"statusPath":status,"nonce":nonce});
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
        self.started = Some(chrono::Utc::now().to_rfc3339());
        self.exit = None;
        self.error = None;
        self.board = empty_board();
        self.connection = json!({"state":"connecting","message":"正在连接桌面屏，等待画面确认","transport":self.session.as_ref().unwrap().resolved["transport"],"framesAcknowledged":0,"checkedAt":chrono::Utc::now().to_rfc3339()});
        self.probe = Some((String::new(), Instant::now(), prepared));
        self.workspace()
    }
    pub fn stop(&mut self) -> Result<Value> {
        self.stop_owned(true)?;
        self.workspace()
    }
    fn stop_owned(&mut self, restore: bool) -> Result<()> {
        if let Some(child) = self.child.as_mut() {
            if child.try_wait().map_err(|_| "无法读取发送状态")?.is_none() {
                child.kill().map_err(|_| "无法停止本次发送")?;
            }
            self.exit = child.wait().map_err(|_| "无法等待本次发送结束")?.code();
        }
        self.child = None;
        self.started = None;
        self.error = None;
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
        if !cfg!(windows) || plugged != Some(true) || mode != Some("cards")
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
    pub fn follow_device(&mut self, mode: Option<&str>, secondary: &Value) -> Result<()> {
        if !cfg!(windows) { return Ok(()); }
        self.poll();
        let Some(mode)=mode else{return Ok(())};
        let saved=self.load()?;
        let lane=match mode{"wired"=>"usb","wireless"=>"wifi","cards"=>{
            if self.child.is_some()||self.session.is_some(){self.stop_owned(false)?;}
            self.follow_key.clear();self.follow_attempt=None;self.follow_failures=0;return Ok(())
        },_=>return Ok(())};
        if !saved.config.auto_start{return Ok(())}
        let Some(target)=self.target.as_ref() else{return Ok(())};
        let mut config=saved.config;config.transport=lane.into();
        if let Some(profile)=secondary["profile"].as_str().filter(|v|["quality","balanced","fast","original"].contains(v)){
            // A deliberate lower profile on the panel takes precedence over the host preset.
            if config.codec == "ultra" && profile != "original" { config.codec = "auto".into(); }
            config.profile=profile.into();
        }
        if let Some(fps)=secondary["fpsLimit"].as_u64().filter(|v|[30,45,60].contains(v)){config.fps=fps as u32;}
        let key=format!("{}:{lane}:{}:{}",target.device_id,config.profile,config.fps);
        if self.child.is_some(){
            if self.session.as_ref().is_some_and(|s|s.target.device_id==target.device_id&&s.resolved["transport"]==lane&&s.config.codec==config.codec&&s.config.fps==config.fps&&s.config.profile==config.profile){return Ok(())}
            self.stop_owned(false)?;
        }
        if self.follow_key!=key{self.follow_key=key;self.follow_attempt=None;self.follow_failures=0;}
        let retry=Duration::from_secs((2u64<<self.follow_failures.min(4)).min(30));
        if self.follow_attempt.is_some_and(|t|t.elapsed()<retry){return Ok(())}
        self.follow_attempt=Some(Instant::now());
        match self.start_inner(config,saved.revision,true){
            Ok(_)=>{self.follow_failures=0;Ok(())},
            Err(error)=>{self.follow_failures+=1;self.error=Some(error.clone());self.connection["state"]=json!("error");self.connection["message"]=json!(error);Ok(())}
        }
    }
    fn cleanup_session(&mut self) -> Result<()> {
        if self.child.is_some() {
            return Err("发送器尚未停止，无法清理连接".into());
        }
        let Some(session) = self.session.as_mut() else {
            return Ok(());
        };
        if !session.forward_cleaned {
            rpc(
                &self.component,
                &json!({"operation":"cleanup","journal":session.journal,"nonce":session.nonce,"serial":session.resolved["serial"]}),
                Duration::from_secs(12),
            )?;
            session.forward_cleaned = true;
        }
        if session.restore_pending {
            rpc(&self.component,&json!({"operation":"mode","device":session.target.request(),"serial":session.resolved["serial"],"mode":"cards"}),Duration::from_secs(20))
                .map_err(|_|"发送已停止，暂时无法恢复桌面卡片；连接设备后再次点击停止".to_string())?;
            session.restore_pending = false;
        }
        for path in [
            session.status.clone(),
            session.status.with_extension("new"),
            session.journal.with_extension("json.new"),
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
            Duration::from_secs(10),
        )?;
        self.probe = None;
        self.workspace()
    }
    pub fn refresh(&mut self) -> Result<Value> {
        self.probe = None;
        if self.session.is_none() {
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
    #[cfg(windows)]
    #[test]
    fn stop_reaps_only_our_owned_process() {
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
        assert!(short.auto_start);
        assert_eq!(short.profile,"balanced");
    }
    #[test]
    fn following_cards_and_offline_never_initiates_capture(){
        let directory=tempfile::tempdir().unwrap();
        let mut manager=StreamingManager::open(directory.path(),Path::new("missing")).unwrap();
        manager.follow_device(None,&Value::Null).unwrap();
        manager.follow_device(Some("cards"),&Value::Null).unwrap();
        manager.follow_device(Some("wireless"),&Value::Null).unwrap();
        assert!(manager.child.is_none()&&manager.session.is_none());
        assert!(manager.follow_attempt.is_none());
    }
    #[test]
    fn disabled_following_does_not_start_a_paired_screen(){
        let directory=tempfile::tempdir().unwrap();let mut manager=StreamingManager::open(directory.path(),Path::new("missing")).unwrap();
        let mut config=StreamingConfig::default();config.auto_start=false;manager.store_config(config,0).unwrap();
        manager.set_target(Some(StreamingTarget{address:"http://127.0.0.1:17832".into(),device_id:"test-device".into(),token:"test-token".into(),capabilities:vec!["mode.wireless".into()]}));
        manager.follow_device(Some("wireless"),&Value::Null).unwrap();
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
