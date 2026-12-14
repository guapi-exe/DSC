//! One subscriber per account. Neither the webview nor a card is a credential store.
use super::{
    merge, mqtt, text, PrinterAction, PrinterKind, PrinterProfile, PrinterRecord, PrinterSnapshot,
};
use crate::{model::Result, secrets, Backend};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tauri::State;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::{mpsc, oneshot, Mutex},
    time::{sleep, timeout},
};
use tokio_rustls::{client::TlsStream, TlsConnector};
const KEY: &str = "bambu-cloud-v1";
const SEC: Duration = Duration::from_secs(1);
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Region {
    Cn,
    Global,
}
impl Region {
    fn api(self) -> &'static str {
        match self {
            Self::Cn => "https://api.bambulab.cn",
            Self::Global => "https://api.bambulab.com",
        }
    }
    fn broker(self) -> &'static str {
        match self {
            Self::Cn => "cn.mqtt.bambulab.com",
            Self::Global => "us.mqtt.bambulab.com",
        }
    }
}
#[derive(Clone, Deserialize, Serialize)]
struct Account {
    region: Region,
    token: String,
    user: String,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct View {
    region: Option<Region>,
    message: String,
    printers: Vec<PrinterRecord>,
}
#[derive(Default)]
struct Session {
    account: Option<Account>,
    tx: Option<mpsc::Sender<Light>>,
    view: Arc<Mutex<View>>,
    worker: Option<tokio::task::JoinHandle<()>>,
    opened: bool,
    last_code: Option<Instant>,
    last_fetch: Option<Instant>,
    challenge: Option<(Region, String, Instant)>,
}
#[derive(Default)]
pub struct Cloud(Mutex<Session>);
impl Cloud {
    pub async fn suspend(&self) {
        let mut session = self.0.lock().await;
        session.reset();
        session.opened = false;
    }
}
struct Light {
    id: String,
    on: bool,
    answer: oneshot::Sender<Result<()>>,
}
fn account_ok(region: Region, id: &str) -> bool {
    if id.is_empty() || id.len() > 160 || id.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    if let Some((u, h)) = id.split_once('@') {
        return !u.is_empty() && h.contains('.') && !h.contains('@');
    }
    region == Region::Cn && id.len() == 11 && id.bytes().all(|b| b.is_ascii_digit())
}
fn normalize_account(region: Region, raw: &str) -> Result<String> {
    let raw = raw.trim();
    if raw.contains('@') && account_ok(region, raw) {
        return Ok(raw.to_owned());
    }
    if region != Region::Cn {
        return Err("国际区请填写邮箱，手机号请选择中国大陆".into());
    }
    let digits: String = raw
        .chars()
        .filter(|ch| !matches!(ch, ' ' | '-' | '(' | ')'))
        .collect();
    let number = digits
        .strip_prefix("+86")
        .or_else(|| digits.strip_prefix("0086"))
        .unwrap_or(&digits);
    if account_ok(region, number)
        && number.starts_with('1')
        && matches!(number.as_bytes()[1], b'3'..=b'9')
    {
        Ok(number.to_owned())
    } else {
        Err("请输入 11 位中国大陆手机号或有效邮箱".into())
    }
}
const SMS: &str = "/v1/user-service/user/sendsmscode";
const MAIL: &str = "/v1/user-service/user/sendemail/code";
fn code_request(id: &str) -> (&'static str, Value) {
    if id.contains('@') {
        (MAIL, json!({"email":id,"type":"codeLogin"}))
    } else {
        (SMS, json!({"phone":id,"type":"codeLogin"}))
    }
}
fn reply(path: &str, status: u16, bytes: &[u8]) -> Result<Value> {
    let send = path == SMS || path == MAIL;
    let stage = match path {
        SMS => "发送短信",
        MAIL => "发送邮件",
        "/v1/user-service/user/login" => "验证码登录",
        "/v1/iot-service/api/user/bind" => "读取打印机列表",
        _ => "读取账号信息",
    };
    let value = serde_json::from_slice::<Value>(bytes).ok();
    let v = value.as_ref().unwrap_or(&Value::Null);
    let message = ["error", "message", "loginType"]
        .iter()
        .filter_map(|k| v[*k].as_str())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let denied =
        |why: &str| -> Result<Value> { Err(format!("{stage}失败：{why}（HTTP {status}）")) };
    if status == 429 || message.contains("too many") || message.contains("频繁") {
        return denied("请求频繁，请稍后再试");
    }
    if message.contains("captcha")
        || message.contains("人机")
        || message.contains("csrf")
        || (status == 403 && value.is_none())
    {
        return denied("拓竹要求安全验证，请先到官方应用检查登录状态");
    }
    if matches!(status, 401 | 403) {
        return denied(if send {
            "拓竹拒绝了发码请求，请检查账号区域或稍后重试"
        } else if path.ends_with("/login") {
            "请核对验证码和账号区域"
        } else {
            "账号授权已失效或无权访问，请退出后重新登录"
        });
    }
    if !(200..300).contains(&status)
        || v.get("code")
            .is_some_and(|c| !c.is_null() && c != 0 && c != "0")
        || v["success"] == false
        || v["error"].as_str().is_some_and(|s| !s.is_empty())
    {
        return denied(if status >= 500 {
            "拓竹云暂不可用"
        } else if send {
            "请检查账号格式及区域，稍后重试"
        } else if path.ends_with("/login") {
            "请核对验证码是否正确或已过期"
        } else {
            "拓竹云未接受请求，请稍后重试"
        });
    }
    if send && bytes.is_empty() {
        return Ok(Value::Null);
    }
    if !v.is_object() {
        return denied("响应格式异常，请检查网络");
    }
    Ok(value.unwrap())
}
fn uid(s: &str) -> bool {
    !s.is_empty() && s.len() <= 24 && s.bytes().all(|b| b.is_ascii_digit())
}
fn username(token: &str) -> Option<String> {
    let data = URL_SAFE_NO_PAD
        .decode(token.split('.').nth(1)?.trim_end_matches('='))
        .ok()?;
    let claims: Value = serde_json::from_slice(&data).ok()?;
    let name = claims["username"].as_str()?;
    uid(name.strip_prefix("u_")?).then(|| name.to_owned())
}
async fn request(
    region: Region,
    path: &str,
    body: Option<Value>,
    token: Option<&str>,
) -> Result<Value> {
    // Use the regional API throughout; the browser /api proxy requires a CSRF cookie.
    let url = format!("{}{path}", region.api());
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(SEC * 12)
        .user_agent(concat!("DSC/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| "无法初始化拓竹云连接")?;
    let mut r = match body {
        Some(v) => client.post(url).json(&v),
        None => client.get(url),
    }
    .header("X-BBL-Client-Name", "DSC")
    .header("X-BBL-Client-Version", env!("CARGO_PKG_VERSION"));
    if let Some(t) = token {
        r = r.bearer_auth(t);
    }
    let mut resp = r
        .send()
        .await
        .map_err(|_| "拓竹云连接失败，请检查网络与账号区域")?;
    let status = resp.status().as_u16();
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|_| "云端响应中断")? {
        if bytes.len() + chunk.len() > 1024 * 1024 {
            return Err("云端响应过大".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    reply(path, status, &bytes)
}
async fn authenticate(region: Region, id: &str, code: &str) -> Result<Account> {
    let v = request(
        region,
        "/v1/user-service/user/login",
        Some(json!({"account":id,"code":code})),
        None,
    )
    .await?;
    let token = v["accessToken"]
        .as_str()
        .filter(|v| !v.is_empty() && v.len() < 1900 && v.bytes().all(|b| b.is_ascii_graphic()))
        .ok_or("未取得授权，请在拓竹官方应用检查账号验证要求")?;
    let user = if let Some(u) = username(token) {
        u
    } else {
        let info = request(
            region,
            "/v1/design-user-service/my/preference",
            None,
            Some(token),
        )
        .await?;
        let n = info["uid"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| info["uid"].to_string());
        if !uid(&n) {
            return Err("拓竹账号缺少用户标识".into());
        }
        format!("u_{n}")
    };
    Ok(Account {
        region,
        user,
        token: token.to_string(),
    })
}
fn records(v: &Value, region: Region) -> Result<Vec<PrinterRecord>> {
    let mut out: Vec<PrinterRecord> = vec![];
    for d in v["devices"].as_array().ok_or("未收到绑定设备列表")? {
        let Some(sn) = d["dev_id"].as_str().filter(|s| {
            (6..=64).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        }) else {
            continue;
        };
        if out
            .iter()
            .any(|r| r.profile.serial.eq_ignore_ascii_case(sn))
        {
            continue;
        }
        let id = format!("cloud/{sn}");
        let mut status = PrinterSnapshot::empty(&id);
        status.connection = if d["online"] == false {
            "offline"
        } else {
            "connecting"
        }
        .into();
        status.message = "等待拓竹云实时报告".into();
        let name = text(&d["name"])
            .or_else(|| text(&d["dev_product_name"]))
            .unwrap_or_else(|| "Bambu Lab".into());
        let profile = PrinterProfile {
            id,
            serial: sn.into(),
            name: name.chars().take(64).collect(),
            kind: PrinterKind::Bambu,
            address: region.broker().into(),
            enabled: true,
            allow_control: false,
            developer_mode: false,
            poll_interval_seconds: 0,
            certificate_fingerprint: String::new(),
        };
        out.push(PrinterRecord {
            profile,
            status,
            secret_configured: true,
        });
        if out.len() == 64 {
            break;
        }
    }
    Ok(out)
}
async fn devices(a: &Account) -> Result<Vec<PrinterRecord>> {
    records(
        &request(
            a.region,
            "/v1/iot-service/api/user/bind",
            None,
            Some(&a.token),
        )
        .await?,
        a.region,
    )
}

type Stream = TlsStream<TcpStream>;
async fn send<W: tokio::io::AsyncWrite + Unpin>(s: &mut W, h: u8, b: &[u8]) -> Result<()> {
    let mut bytes = vec![];
    mqtt::packet(&mut bytes, h, b)?;
    timeout(SEC * 5, s.write_all(&bytes))
        .await
        .map_err(|_| "发送超时")?
        .map_err(|_| "连接中断".into())
}
async fn frame<R: tokio::io::AsyncRead + Unpin>(s: &mut R) -> Result<Vec<u8>> {
    let mut n = 0;
    for k in 0..4 {
        let x = s.read_u8().await.map_err(|_| "包头截断")?;
        n += ((x & 127) as usize) << (k * 7);
        if n > 512 * 1024 {
            return Err("报告过大".into());
        }
        if x < 128 {
            let mut data = vec![0; n];
            s.read_exact(&mut data).await.map_err(|_| "报告截断")?;
            return Ok(data);
        }
    }
    Err("包长无效".into())
}
async fn connect(a: &Account, serials: &[String]) -> Result<Stream> {
    let host = a.region.broker();
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_| "TLS 配置失败")?
    .with_root_certificates(roots)
    .with_no_client_auth();
    let sock = TcpStream::connect((host, 8883))
        .await
        .map_err(|_| "无法连接拓竹云消息服务")?;
    let mut s = TlsConnector::from(Arc::new(cfg))
        .connect(host.try_into().map_err(|_| "主机名无效")?, sock)
        .await
        .map_err(|_| "拓竹云 TLS 验证失败")?;
    let mut b = vec![];
    mqtt::utf8(&mut b, "MQTT")?;
    b.extend([4, 0xc2, 0, 45]);
    mqtt::utf8(
        &mut b,
        &format!("DSC-{}", chrono::Utc::now().timestamp_micros()),
    )?;
    mqtt::utf8(&mut b, &a.user)?;
    mqtt::utf8(&mut b, &a.token)?;
    send(&mut s, 16, &b).await?;
    let mut ack = [0; 4];
    s.read_exact(&mut ack)
        .await
        .map_err(|_| "未收到拓竹云授权结果")?;
    if ack != [32, 2, 0, 0] {
        return Err("拓竹云未授权，请重新登录".into());
    }
    let mut sub = vec![0, 1];
    for sn in serials {
        mqtt::utf8(&mut sub, &format!("device/{sn}/report"))?;
        sub.push(0);
    }
    send(&mut s, 0x82, &sub).await?;
    Ok(s)
}
async fn publish(s: &mut Stream, sn: &str, v: Value) -> Result<()> {
    let mut b = vec![];
    mqtt::utf8(&mut b, &format!("device/{sn}/request"))?;
    b.extend(serde_json::to_vec(&v).map_err(|_| "消息格式无效")?);
    send(s, 0x30, &b).await
}
fn stale(r: &mut PrinterRecord, why: &str) {
    r.profile.allow_control = false;
    r.status.failure(why);
}
fn update(r: &mut PrinterRecord, raw: &mut Value, v: &Value) -> bool {
    if v["event"]["event"] == "client.disconnected" {
        stale(r, "打印机离线");
        *raw = Value::Null;
        return false;
    }
    let print = &v["print"];
    if !print.is_object()
        || !(print["command"] == "push_status" || print.get("gcode_state").is_some())
    {
        return false;
    }
    if print["msg"] == 0 {
        *raw = Value::Null;
    }
    // Keep a fixed set of fields; no cloud account metadata or LAN keys in snapshots.
    let mut patch = json!({});
    for k in [
        "gcode_state",
        "subtask_name",
        "gcode_file",
        "mc_percent",
        "mc_remaining_time",
        "nozzle_temper",
        "nozzle_target_temper",
        "bed_temper",
        "bed_target_temper",
        "chamber_temper",
        "layer_num",
        "total_layer_num",
        "lights_report",
        "fun",
        "flag3",
    ] {
        if let Some(value) = print.get(k) {
            patch[k] = value.clone();
        }
    }
    if patch.as_object().is_none_or(|p| p.is_empty()) {
        return false;
    }
    merge(raw, &patch);
    let mut s = mqtt::parse(&r.profile, raw);
    s.message = "拓竹云".into();
    s.capabilities.clear();
    s.control_access = "unknown".into();
    r.profile.allow_control = s.light_on.is_some();
    if let Some(on) = s.light_on {
        s.capabilities.push(if on {
            PrinterAction::LightOff
        } else {
            PrinterAction::LightOn
        });
    }
    r.status = s;
    true
}
fn decode<'a>(bytes: &[u8], serials: &'a [String]) -> Option<(&'a str, Value)> {
    let size = u16::from_be_bytes(bytes.get(..2)?.try_into().ok()?) as usize;
    let sn = std::str::from_utf8(bytes.get(2..2 + size)?)
        .ok()?
        .strip_prefix("device/")?
        .strip_suffix("/report")?;
    let known = serials.iter().find(|item| item.as_str() == sn)?;
    Some((known, serde_json::from_slice(bytes.get(2 + size..)?).ok()?))
}

async fn pump(
    mut s: Stream,
    serials: &[String],
    view: &Mutex<View>,
    rx: &mut mpsc::Receiver<Light>,
) -> Result<()> {
    let mut raw = std::collections::HashMap::<String, Value>::new();
    let mut seen = std::collections::HashMap::<String, Instant>::new();
    let mut pending: Option<(Light, Instant)> = None;
    let mut ping = Instant::now();
    let mut last = ping;
    let mut ready = false;
    loop {
        if last.elapsed() > if ready { SEC * 65 } else { SEC * 15 } {
            return Err("拓竹云响应超时".into());
        }
        if ping.elapsed() > SEC * 20 {
            send(&mut s, 0xc0, &[]).await?;
            ping = Instant::now();
        }
        if pending.as_ref().is_some_and(|(_, t)| t.elapsed() > SEC * 7) {
            let _ = pending
                .take()
                .unwrap()
                .0
                .answer
                .send(Err("未确认照明已变化，请查看打印机".into()));
        }
        if seen.values().any(|t| t.elapsed() > SEC * 90) {
            let mut v = view.lock().await;
            for r in &mut v.printers {
                let sn = &r.profile.serial;
                if seen.get(sn).is_some_and(|t| t.elapsed() > SEC * 90) {
                    seen.remove(sn);
                    raw.remove(sn);
                    stale(r, "实时报告已过期");
                }
            }
        }
        if let Ok(cmd) = rx.try_recv() {
            let sn = cmd.id.strip_prefix("cloud/").unwrap_or_default();
            let available = view.lock().await.printers.iter().any(|r| {
                r.profile.id == cmd.id
                    && r.profile.allow_control
                    && !r.status.stale
                    && r.status.light_on == Some(!cmd.on)
            });
            if !available || !ready || pending.is_some() || cmd.answer.is_closed() {
                let _ = cmd.answer.send(Err("设备状态已变化或仍在等待回执".into()));
                continue;
            }
            let action = if cmd.on {
                PrinterAction::LightOn
            } else {
                PrinterAction::LightOff
            };
            publish(
                &mut s,
                sn,
                mqtt::command_payload(&action, &chrono::Utc::now().timestamp_millis().to_string()),
            )
            .await?;
            pending = Some((cmd, Instant::now()));
        }
        // Only time out the first byte at idle. Never restart in the middle of a frame.
        let Ok(first) = timeout(Duration::from_millis(350), s.read_u8()).await else {
            continue;
        };
        let h = first.map_err(|_| "云连接断开")?;
        let b = timeout(SEC * 7, frame(&mut s))
            .await
            .map_err(|_| "报告接收超时")??;
        last = Instant::now();
        if h == 0x90 && !ready {
            if b.len() != serials.len() + 2 || b[..2] != [0, 1] || b[2..].iter().any(|&c| c != 0) {
                return Err("拓竹云未授权状态订阅".into());
            }
            ready = true;
            view.lock().await.message.clear();
            for sn in serials {
                publish(
                    &mut s,
                    sn,
                    json!({"pushing":{"sequence_id":"0","command":"pushall"}}),
                )
                .await?;
                sleep(Duration::from_millis(125)).await;
            }
        } else if h == 0x30 && ready {
            if let Some((sn, v)) = decode(&b, serials) {
                let mut state = view.lock().await;
                if let Some(row) = state.printers.iter_mut().find(|r| r.profile.serial == sn) {
                    if v["event"]["event"] == "client.disconnected" {
                        seen.remove(sn);
                        if pending
                            .as_ref()
                            .is_some_and(|(c, _)| c.id == row.profile.id)
                        {
                            if let Some((cmd, _)) = pending.take() {
                                let _ = cmd.answer.send(Err("设备离线，照明状态未确认".into()));
                            }
                        }
                    }
                    if update(row, raw.entry(sn.into()).or_default(), &v) {
                        seen.insert(sn.into(), Instant::now());
                        if v["print"]["lights_report"].is_array()
                            && pending.as_ref().is_some_and(|(c, _)| {
                                c.id == row.profile.id && row.status.light_on == Some(c.on)
                            })
                        {
                            let _ = pending.take().unwrap().0.answer.send(Ok(()));
                        }
                    }
                }
            }
        }
    }
}
async fn monitor(a: Account, view: Arc<Mutex<View>>, mut rx: mpsc::Receiver<Light>) {
    let serials: Vec<String> = view
        .lock()
        .await
        .printers
        .iter()
        .map(|r| r.profile.serial.clone())
        .collect();
    if serials.is_empty() {
        return;
    }
    let mut retry = 10;
    loop {
        let start = Instant::now();
        let result = match timeout(SEC * 15, connect(&a, &serials)).await {
            Ok(Ok(s)) => pump(s, &serials, &view, &mut rx).await,
            Ok(Err(e)) => Err(e),
            Err(_) => Err("拓竹云连接超时".into()),
        };
        let message = result.err().unwrap_or_else(|| "连接已结束".into());
        let denied = message.contains("未授权");
        {
            let mut state = view.lock().await;
            state.message = if denied {
                message.clone()
            } else {
                format!("{message}，稍后自动重连")
            };
            for r in &mut state.printers {
                stale(r, &message);
            }
        }
        if denied {
            return;
        }
        if start.elapsed() > SEC * 90 {
            retry = 10;
        }
        sleep(SEC * retry).await;
        retry = (retry * 2).min(300);
    }
}
impl Session {
    fn reset(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.abort();
        }
        self.tx = None;
        self.account = None;
        self.view = Arc::default();
        self.challenge = None;
        self.last_fetch = None;
    }
    fn start(&mut self, a: Account, rows: Vec<PrinterRecord>) {
        self.reset();
        self.view = Arc::new(Mutex::new(View {
            region: Some(a.region),
            message: String::new(),
            printers: rows,
        }));
        let (tx, rx) = mpsc::channel(1);
        self.tx = Some(tx);
        self.account = Some(a.clone());
        self.last_fetch = Some(Instant::now());
        self.worker = Some(tokio::spawn(monitor(a, self.view.clone(), rx)));
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Op {
    View,
    SendCode {
        region: Region,
        account: String,
    },
    Login {
        region: Region,
        account: String,
        code: String,
        remember: bool,
    },
    Refresh,
    Logout,
}
#[tauri::command]
pub async fn bambu_cloud(
    backend: State<'_, Backend>,
    cloud: State<'_, Cloud>,
    op: Op,
) -> Result<View> {
    let mut state = cloud.0.lock().await;
    if backend.snapshot()?.demo_mode {
        return Err("演示模式不访问拓竹云".into());
    }
    if !state.opened && !matches!(op, Op::Logout) {
        if let Some(saved) = secrets::get(KEY)? {
            let a: Account =
                serde_json::from_str(&saved).map_err(|_| "云凭据格式已变更，请退出并重新登录")?;
            state.account = Some(a.clone());
            state.last_fetch = Some(Instant::now());
            match devices(&a).await {
                Ok(rows) => state.start(a, rows),
                Err(e) => {
                    let mut view = state.view.lock().await;
                    view.region = Some(a.region);
                    view.message = e;
                }
            }
        }
    }
    state.opened = true;
    match op {
        Op::View => {}
        Op::SendCode { region, account } => {
            if state.account.is_some() {
                return Err("请先退出当前账号".into());
            }
            let account = normalize_account(region, &account)?;
            if state.last_code.is_some_and(|t| t.elapsed() < SEC * 60) {
                return Err("请在 60 秒后再发送验证码".into());
            }
            let (route, body) = code_request(&account);
            request(region, route, Some(body), None).await?;
            state.last_code = Some(Instant::now());
            state.challenge = Some((region, account, Instant::now()));
        }
        Op::Login {
            region,
            account,
            code,
            remember,
        } => {
            let account = normalize_account(region, &account)?;
            if !state
                .challenge
                .as_ref()
                .is_some_and(|(r, id, t)| *r == region && *id == account && t.elapsed() < SEC * 600)
                || !(4..=8).contains(&code.len())
                || !code.bytes().all(|b| b.is_ascii_digit())
            {
                return Err("请核对验证码或重新获取".into());
            }
            let a = authenticate(region, &account, &code).await?;
            let rows = devices(&a).await?;
            let saved = if remember {
                serde_json::to_string(&a).map_err(|_| "无法保存账号")?
            } else {
                String::new()
            };
            secrets::set(KEY, &saved)?;
            state.start(a, rows);
        }
        Op::Logout => {
            secrets::set(KEY, "")?;
            state.reset();
        }
        Op::Refresh => {
            if state.last_fetch.is_some_and(|t| t.elapsed() < SEC * 30) {
                return Err("已在接收实时状态，请稍后再刷新设备列表".into());
            }
            let a = state.account.clone().ok_or("请先登录拓竹云")?;
            state.last_fetch = Some(Instant::now());
            let rows = devices(&a).await?;
            state.start(a, rows);
        }
    }
    let v = state.view.lock().await;
    Ok(View {
        region: v.region,
        message: v.message.clone(),
        printers: v.printers.clone(),
    })
}
#[tauri::command]
pub async fn bambu_light(
    backend: State<'_, Backend>,
    cloud: State<'_, Cloud>,
    id: String,
    on: bool,
) -> Result<()> {
    if backend.snapshot()?.demo_mode {
        return Err("演示模式不控制打印机".into());
    }
    let (answer, rx) = oneshot::channel();
    {
        let state = cloud.0.lock().await;
        let v = state.view.lock().await;
        if !v.printers.iter().any(|r| {
            r.profile.id == id
                && r.status.connection == "online"
                && !r.status.stale
                && r.status.light_on == Some(!on)
        }) {
            return Err("当前设备不可操作".into());
        }
        state
            .tx
            .as_ref()
            .ok_or("云未连接")?
            .try_send(Light { id, on, answer })
            .map_err(|_| "请等待上一项操作完成")?;
    }
    timeout(SEC * 10, rx)
        .await
        .map_err(|_| "未收到照明回执，请查看打印机")?
        .map_err(|_| "云连接已断开，请查看打印机")?
}
#[tauri::command]
pub fn open_bambu_control() -> Result<String> {
    #[cfg(windows)]
    for root in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(dir) = std::env::var_os(root) {
            for (folder, exe, name) in [
                ("Bambu Connect", "Bambu Connect.exe", "Bambu Connect"),
                ("Bambu Connect", "BambuConnect.exe", "Bambu Connect"),
                ("Bambu Studio", "bambu-studio.exe", "Bambu Studio"),
                ("Bambu Studio", "BambuStudio.exe", "Bambu Studio"),
            ] {
                let path = std::path::PathBuf::from(&dir).join(folder).join(exe);
                if path.is_absolute() && path.is_file() {
                    std::process::Command::new(&path)
                        .spawn()
                        .map_err(|_| "无法打开官方应用")?;
                    return Ok(name.into());
                }
            }
        }
    }
    Err("未找到 Bambu Connect 或 Bambu Studio，请使用 Bambu Handy 控制打印任务".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn china_sms_login_route_and_errors() {
        let a = normalize_account(Region::Cn, " +86 130-0000-0000 ").unwrap();
        assert_eq!(a, "13000000000");
        assert!(normalize_account(Region::Global, &a).is_err());
        assert!(normalize_account(Region::Cn, "0086 123").is_err());
        let (path, body) = code_request(&a);
        assert_eq!(
            format!("{}{path}", Region::Cn.api()),
            "https://api.bambulab.cn/v1/user-service/user/sendsmscode"
        );
        assert_eq!(body, json!({"phone":a,"type":"codeLogin"}));
        assert!(reply(path, 200, b"{}").is_ok());
        assert!(reply(path, 204, b"").is_ok());
        assert!(reply(path, 200, br#"{"code":-1}"#).is_err());
        let err = reply(
            path,
            403,
            br#"{"error":"CSRF error: missing_cookie","message":"private-value"}"#,
        )
        .unwrap_err();
        assert!(err.contains("发送短信") && err.contains("403") && !err.contains("private-value"));
        assert!(reply(path, 429, b"").unwrap_err().contains("频繁"));
        assert!(reply("/v1/user-service/user/login", 401, b"")
            .unwrap_err()
            .contains("验证码登录"));
        assert!(reply("/v1/iot-service/api/user/bind", 403, b"{}")
            .unwrap_err()
            .contains("打印机列表"));
        assert_eq!(code_request("my@example.com").0, MAIL);
    }
    #[test]
    fn cloud_incremental_and_redaction() {
        let list = json!({"devices":[{"name":"P1S","dev_id":"ABC123","dev_access_code":"never-export"},{"dev_id":"ABC123"},{"dev_id":"not/valid"}]});
        let mut rows = records(&list, Region::Cn).unwrap();
        assert_eq!(rows.len(), 1);
        let r = &mut rows[0];
        let mut raw = Value::Null;
        assert!(update(
            r,
            &mut raw,
            &json!({"print":{"msg":0,"command":"push_status","gcode_state":"RUNNING","mc_percent":0,"mc_remaining_time":8,"lights_report":[{"node":"chamber_light","mode":"off"}],"dev_access_code":"never-export"}})
        ));
        update(
            r,
            &mut raw,
            &json!({"print":{"command":"push_status","mc_percent":79}}),
        );
        assert_eq!(r.status.progress, Some(79.));
        assert_eq!(r.status.remaining_seconds, Some(480.));
        assert_eq!(r.status.capabilities, vec![PrinterAction::LightOn]);
        assert!(!serde_json::to_string(&r).unwrap().contains("never-export"));
        assert!(!raw.to_string().contains("never-export"));
        update(
            r,
            &mut raw,
            &json!({"event":{"event":"client.disconnected"}}),
        );
        assert!(r.status.stale && r.status.capabilities.is_empty() && !r.profile.allow_control);
    }
    #[test]
    fn route_only_bound_reports() {
        let sns = vec!["ABC123".to_string()];
        let mut buf = vec![];
        mqtt::utf8(&mut buf, "device/ABC123/report").unwrap();
        buf.extend(b"{}");
        assert!(decode(&buf, &sns).is_some());
        assert!(decode(&buf, &[]).is_none());
        assert!(decode(&buf[..9], &sns).is_none());
        assert!(account_ok(Region::Global, "a@example.com"));
        assert!(!account_ok(Region::Global, "12345678901"));
    }
}
