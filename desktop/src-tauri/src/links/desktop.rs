//! Paired desktop telemetry. Local SSH destinations are never taken from the
//! screen, and neither SSH credentials nor command output are synced as state.
use super::*;
use crate::{store, ShutdownState};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io::Write, path::Path, thread};
use tauri::Manager;

const PREFIX: &str = "desktop-ssh://";
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Binding {
    target: String,
    mount: String,
}
#[derive(Default)]
pub(super) struct Bindings(BTreeMap<String, Binding>);
fn valid_id(id: &str) -> bool {
    id.strip_prefix(PREFIX).is_some_and(|v| {
        v.len() == 32
            && v.bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    })
}
fn valid_name(v: &str, max: usize) -> bool {
    !v.is_empty()
        && v.len() <= max
        && !v.starts_with(['-', '.'])
        && v.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c))
}
fn valid_target(target: &str) -> bool {
    let (user, address) = target
        .split_once('@')
        .map_or((None, target), |(a, b)| (Some(a), b));
    if user.is_some_and(|v| !valid_name(v, 64)) {
        return false;
    }
    let (host, port) = address
        .split_once(':')
        .map_or((address, None), |(a, b)| (a, Some(b)));
    valid_name(host, 253)
        && !host.contains("..")
        && port.is_none_or(|n| {
            n.bytes().all(|b| b.is_ascii_digit()) && n.parse::<u16>().is_ok_and(|n| n > 0)
        })
}
fn valid_mount(v: &str) -> bool {
    v == "/"
        || (v.starts_with('/')
            && v.len() <= 90
            && v[1..].split('/').all(|part| {
                !matches!(part, "" | "." | "..")
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            }))
}

impl Bindings {
    pub(super) fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let rows: BTreeMap<String, Binding> =
            serde_json::from_slice(&store::read_bounded(path, 32768)?)
                .map_err(|_| "本机 SSH 配置损坏，已保留原文件")?;
        if rows.len() > 16
            || rows
                .iter()
                .any(|(id, v)| !valid_id(id) || !valid_target(&v.target) || !valid_mount(&v.mount))
        {
            return Err("本机 SSH 配置无效".into());
        }
        Ok(Self(rows))
    }
    pub(super) fn save(&self, path: &Path) -> Result<()> {
        if self.0.is_empty() && !path.exists() {
            return Ok(());
        }
        store::atomic_json(path, &self.0)
    }
    // Only an explicit local edit may create a binding. A foreign handle can
    // be reordered but is never probed by this computer.
    pub(super) fn split(&self, a: &mut Value) -> Result<Self> {
        let hosts = a["config"]["hosts"].as_array_mut().ok_or("主机列表无效")?;
        if hosts.len() > 16 {
            return Err("主机数量超过上限".into());
        }
        let mut next = BTreeMap::new();
        for h in hosts {
            let target = h.as_object_mut().and_then(|v| v.remove("localTarget"));
            let id = h["base"].as_str().unwrap_or("");
            if !id.starts_with(PREFIX) {
                if target.is_some() {
                    return Err("请使用本机 SSH 连接".into());
                }
                continue;
            }
            let mount = h["mount"].as_str().unwrap_or("/");
            if !valid_id(id) || !valid_mount(mount) || next.contains_key(id) {
                return Err("SSH 来源或挂载点无效".into());
            }
            if let Some(t) = target {
                let target = t
                    .as_str()
                    .filter(|s| valid_target(s))
                    .ok_or("请输入 SSH 别名或 用户名@主机:端口")?;
                let item = Binding {
                    target: target.to_string(),
                    mount: mount.into(),
                };
                if self.0.get(id).is_some_and(|old| old != &item) {
                    return Err("更换目标时请重新添加本机 SSH 主机".into());
                }
                if next.values().any(|b| b == &item) {
                    return Err("主机与挂载点重复".into());
                }
                next.insert(id.into(), item);
            } else if let Some(old) = self.0.get(id).filter(|v| v.mount == mount) {
                next.insert(id.into(), old.clone());
            }
        }
        Ok(Self(next))
    }
    fn lookup(&self, host: &Value) -> Option<&Binding> {
        let b = self.0.get(host["base"].as_str()?)?;
        (host["mount"] == b.mount).then_some(b)
    }
    pub(super) fn annotate(&self, v: &mut Value) {
        if let Some(hosts) = v
            .pointer_mut("/config/servers/hosts")
            .and_then(|v| v.as_array_mut())
        {
            for h in hosts {
                if let Some(obj) = h.as_object_mut() {
                    obj.remove("localTarget");
                }
                if let Some(row) = self.lookup(h) {
                    h["localTarget"] = json!(row.target);
                }
            }
        }
    }
}

const PROBE: &str = include_str!("monitor_probe.sh");
type Sample = std::result::Result<String, &'static str>;
fn read_limit(s: impl Read, n: u64) -> Vec<u8> {
    let mut b = Vec::new();
    let _ = s.take(n).read_to_end(&mut b);
    b
}
// A single dropped connection must not cause the live card to flicker offline.
// Only retry transport failures of recently healthy machines. Never repeat
// authentication, host-key, or malformed-sample errors in the same cycle.
fn read_host(recent: bool, mut fetch: impl FnMut() -> Sample, wait: impl FnOnce()) -> Sample {
    match fetch() {
        Err("offline" | "timeout") if recent => {
            wait();
            fetch()
        }
        result => result,
    }
}
fn probe(binding: &Binding) -> Sample {
    if !valid_target(&binding.target) || !valid_mount(&binding.mount) {
        return Err("probe");
    }
    let mut cmd = system_tool("ssh");
    cmd.args([
        "-T",
        "-oBatchMode=yes",
        "-oStrictHostKeyChecking=yes",
        "-oUpdateHostKeys=no",
        "-oConnectTimeout=6",
        "-oConnectionAttempts=1",
        "-oForwardAgent=no",
        "-oForwardX11=no",
        "-oClearAllForwardings=yes",
        "-oPermitLocalCommand=no",
        "-oControlMaster=no",
        "-oControlPath=none",
    ]);
    let host = if let Some((host, port)) = binding.target.split_once(':') {
        cmd.args(["-p", port]);
        host
    } else {
        &binding.target
    };
    // Untrusted mount names never enter a command line. Only a validated
    // absolute path and our fixed read-only POSIX probe go to ssh's stdin.
    cmd.args([host, "sh -s"])
        .env("SSH_ASKPASS_REQUIRE", "never")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|_| "offline")?;
    let output = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let out = thread::spawn(move || read_limit(output, 65537));
    let err = thread::spawn(move || read_limit(stderr, 8192));
    let script = format!(
        "mount='{}'\n{}\n",
        binding.mount,
        PROBE.replace("\r\n", "\n")
    );
    let _ = child.stdin.take().unwrap().write_all(script.as_bytes());
    let began = Instant::now();
    let ok = loop {
        match child.try_wait() {
            Ok(Some(code)) => break code.success(),
            Ok(None) if began.elapsed() < Duration::from_secs(11) => {
                thread::sleep(Duration::from_millis(60))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("timeout");
            }
        }
    };
    let data = out.join().map_err(|_| "probe")?;
    if !ok {
        let message = String::from_utf8_lossy(&err.join().unwrap_or_default()).to_ascii_lowercase();
        return Err(
            if message.contains("host key verification failed")
                || message.contains("host identification has changed")
            {
                "trust"
            } else if message.contains("permission denied") {
                "auth"
            } else if message.contains("timed out") {
                "timeout"
            } else {
                "offline"
            },
        );
    }
    metrics(&data, &binding.mount)
}

// Whitelist the numeric fields and labels. Login banners and other shell
// output must not be forwarded to the device or recorded in diagnostics.
fn metrics(data: &[u8], mount: &str) -> Sample {
    if data.len() > 65536 {
        return Err("probe");
    }
    let mut out = String::new();
    let mut has_memory = false;
    for line in std::str::from_utf8(data).map_err(|_| "probe")?.lines() {
        let Some((key, amount)) = line.split_once(' ') else {
            continue;
        };
        if !amount
            .parse::<f64>()
            .is_ok_and(|v| (0.0..=1e22).contains(&v))
            || amount.len() > 32
            || !amount
                .bytes()
                .all(|b| b.is_ascii_digit() || b".eE+-".contains(&b))
        {
            continue;
        }
        let keep = match key {
            "node_memory_MemTotal_bytes" => {
                has_memory = true;
                true
            }
            "node_memory_MemAvailable_bytes"
            | "node_time_seconds"
            | "node_boot_time_seconds"
            | "node_load1"
            | "node_load5"
            | "node_load15" => true,
            v if v.starts_with("node_cpu_seconds_total{") => v
                .strip_prefix("node_cpu_seconds_total{cpu=\"")
                .and_then(|t| t.split_once("\",mode=\""))
                .is_some_and(|(id, mode)| {
                    id.parse::<u16>().is_ok() && matches!(mode, "idle\"}" | "busy\"}")
                }),
            v if v.starts_with("node_network_") => {
                v.split_once("{device=\"").is_some_and(|(k, v)| {
                    matches!(
                        k,
                        "node_network_receive_bytes_total" | "node_network_transmit_bytes_total"
                    ) && v.strip_suffix("\"}").is_some_and(|dev| valid_name(dev, 31))
                })
            }
            v if v.starts_with("node_filesystem_") => {
                v.split_once("{mountpoint=\"").is_some_and(|(k, v)| {
                    matches!(
                        k,
                        "node_filesystem_avail_bytes" | "node_filesystem_size_bytes"
                    ) && v.strip_suffix("\"}") == Some(mount)
                })
            }
            _ => false,
        };
        if keep {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !has_memory || out.len() > 32768 {
        return Err("probe");
    }
    Ok(out)
}

fn attr<'a>(tag: &'a str, key: &str) -> Option<&'a str> {
    let tail = tag.split_once(key)?.1;
    let q = tail.chars().next()?;
    if !matches!(q, '\'' | '"') {
        return None;
    }
    tail[1..].split_once(q).map(|(s, _)| s)
}
fn calendar_cells(html: &str) -> Option<String> {
    let mut rows = String::new();
    let mut n = 0;
    for chunk in html.split("<td").skip(1) {
        let tag = chunk.split_once('>')?.0;
        let Some(date) = attr(tag, " data-date=") else {
            continue;
        };
        let level = attr(tag, " data-level=")?;
        if date.len() != 10
            || chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_err()
            || !matches!(level, "0" | "1" | "2" | "3" | "4")
        {
            return None;
        }
        rows.push_str(&format!("<td data-date='{date}' data-level='{level}'>"));
        n += 1;
    }
    if !(350..=378).contains(&n) {
        return None;
    }
    let plain = html
        .split('<')
        .map(|s| s.split_once('>').map_or(s, |(_, t)| t))
        .collect::<Vec<_>>()
        .join(" ");
    let words: Vec<_> = plain.split_whitespace().collect();
    if let Some(w) = words.windows(6).find(|w| {
        matches!(w[1], "contribution" | "contributions") && w[2..] == ["in", "the", "last", "year"]
    }) {
        if let Ok(v) = w[0].replace(',', "").parse::<u32>() {
            rows.push_str(&format!(" {v} contributions in the last year"));
        }
    }
    Some(rows)
}
async fn public_calendar(name: &str) -> Option<String> {
    if !login(name) {
        return None;
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(16))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("DSC Desktop")
        .build()
        .ok()?;
    let mut res = client
        .get(format!("https://github.com/users/{name}/contributions"))
        .header("Accept", "text/html")
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 1024 * 1024 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    calendar_cells(std::str::from_utf8(&bytes).ok()?)
}

static WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();
pub(super) fn wake() {
    WAKE.notify_one()
}
fn active(s: &AppState, kind: &str) -> bool {
    s.cards
        .iter()
        .any(|c| c.builtin && c.enabled && (c.manifest.id == kind || c.manifest.id == "smart-slot"))
}
fn same(backend: &Backend, s: &AppState) -> bool {
    backend.lock().is_ok_and(|b| {
        let now = &b.persisted.state;
        supported(now) && now.device.id == s.device.id && now.device.address == s.device.address
    })
}
async fn post(backend: &Backend, s: &AppState, body: Value) -> bool {
    if !same(backend, s) {
        return false;
    }
    device_sync::call(s, Method::POST, "/v1/links", Some(body))
        .await
        .is_ok_and(|ack| ack["accepted"] == true)
}
#[derive(Default)]
struct LoopState {
    last_calendar: Option<(String, Instant)>,
    cursor: usize,
}
async fn collect(backend: &Backend, clock: &mut LoopState) -> Result<u64> {
    let s = backend.snapshot()?;
    if !supported(&s) {
        return Ok(8);
    }
    let local = Bindings::load(&device_sync::file(backend, &s.device.id, "ssh-monitors")?)?;
    let servers = active(&s, "servers") && !local.0.is_empty();
    let github = active(&s, "github");
    if !github && !servers {
        return Ok(45);
    }
    let cfg = device_sync::call(&s, Method::GET, "/v1/links", None).await?;
    let revision = cfg["config"]["revision"].as_u64().ok_or("未知的卡片配置")?;
    if !same(backend, &s) {
        return Ok(8);
    }
    remember(&s, &cfg);
    let mut delay = if servers { 15 } else { 90 };
    let mut probes = tokio::task::JoinSet::new();
    if servers && cfg["features"]["desktopSsh"] == true {
        if let Some(hosts) = cfg["config"]["servers"]["hosts"].as_array() {
            let mut work: Vec<_> = hosts
                .iter()
                .take(16)
                .enumerate()
                .filter_map(|(i, h)| {
                    let binding = local.lookup(h)?.clone();
                    let base = h["base"].as_str()?.to_owned();
                    let item = &cfg["data"]["servers"]["items"][i];
                    if item["age"].is_null() && item["error"].is_null() {
                        delay = 3;
                    }
                    let recent = item["stale"] == false
                        && item["error"].is_null()
                        && item["age"].as_f64().is_some_and(|age| age < 40.0);
                    Some((base, binding, recent))
                })
                .collect();
            // Limit concurrent SSH processes; rotate large fleets fairly.
            let n = work.len();
            if n > 4 {
                work.rotate_left(clock.cursor % n);
                clock.cursor = (clock.cursor + 4) % n;
                delay = 4;
            }
            for (base, b, recent) in work.into_iter().take(4) {
                probes.spawn_blocking(move || {
                    let mount = b.mount.clone();
                    let result = read_host(
                        recent,
                        || probe(&b),
                        || thread::sleep(Duration::from_millis(1200)),
                    );
                    (base, mount, result)
                });
            }
        }
    }
    while let Some(result) = probes.join_next().await {
        if let Ok((id, mount, sample)) = result {
            let mut body = json!({"type":"desktop-sample","source":"servers","base":id,"mount":mount,"revision":revision});
            match sample {
                Ok(s) => body["metrics"] = json!(s),
                Err(e) => body["error"] = json!(e),
            }
            if !post(backend, &s, body).await {
                delay = 5;
            }
        }
    }
    let g = &cfg["data"]["github"];
    if github
        && cfg["features"]["desktopCalendar"] == true
        && g["loading"] != true
        && (g["calendarError"].is_string() || g["calendar"].is_null() && g["error"].is_string())
    {
        if let Some(name) = cfg["config"]["github"]["login"]
            .as_str()
            .filter(|n| login(n))
        {
            let key = format!("{}:{name}:{revision}", s.device.id);
            if !clock
                .last_calendar
                .as_ref()
                .is_some_and(|(k, t)| k == &key && t.elapsed() < Duration::from_secs(240))
            {
                clock.last_calendar = Some((key, Instant::now()));
                if let Some(cells) = public_calendar(name).await {
                    if !post(backend,&s,json!({"type":"desktop-calendar","source":"github","login":name,"revision":revision,"cells":cells})).await{clock.last_calendar=None;}
                }
            }
        }
    } else if github && g["loading"] == true && !servers {
        delay = 12;
    }
    Ok(delay)
}
pub(crate) fn start(handle: &tauri::AppHandle) {
    let app = handle.clone();
    tauri::async_runtime::spawn(async move {
        let mut seconds = 3;
        let mut state = LoopState::default();
        loop {
            let _ = tokio::time::timeout(Duration::from_secs(seconds), WAKE.notified()).await;
            if app
                .state::<ShutdownState>()
                .requested
                .load(std::sync::atomic::Ordering::SeqCst)
            {
                break;
            }
            let preferences = app
                .state::<crate::app_settings::SettingsManager>()
                .preferences();
            if !preferences.collection_enabled {
                seconds = 8;
                continue;
            }
            seconds = collect(&app.state::<Backend>(), &mut state)
                .await
                .unwrap_or(12);
            if preferences.low_power_mode && seconds == 15 {
                seconds = 25;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn destinations_stay_local_and_foreign_handles_are_not_trusted() {
        let mut v = json!({"config":{"hosts":[{"base":"desktop-ssh://0123456789abcdef0123456789abcdef","mount":"/","localTarget":"monitor@lab.example:2222"}]}});
        let rows = Bindings::default().split(&mut v).unwrap();
        assert!(!v.to_string().contains("lab.example"));
        let mut response = json!({"config":{"servers":v["config"]}});
        let h = &mut response["config"]["servers"]["hosts"][0];
        h["localTarget"] = json!("not-selected.example");
        assert!(Bindings::default().lookup(h).is_none());
        Bindings::default().annotate(&mut response);
        assert!(!response.to_string().contains("not-selected"));
        rows.annotate(&mut response);
        assert!(response.to_string().contains("monitor@lab.example:2222"));
        v["config"]["hosts"][0]["localTarget"] = json!("other");
        assert!(rows.split(&mut v).is_err());
        for v in [
            "-oOption",
            "user@-bad",
            "host;bad",
            "me@one:22:3",
            "a@b@c",
            "admin:password@host",
            "remote:0",
            "local\nother",
        ] {
            assert!(!valid_target(v))
        }
        for v in ["/x/../a", "/tmp/a;cmd", "./", "//a", "/a/.", "/a\n"] {
            assert!(!valid_mount(v))
        }
    }
    #[test]
    fn intermittent_links_retry_once_but_do_not_repeat_login_failures() {
        let mut samples = [Err("offline"), Ok("recovered".to_owned())].into_iter();
        assert_eq!(
            read_host(true, || samples.next().unwrap(), || {}),
            Ok("recovered".into())
        );
        let mut n = 0;
        assert_eq!(
            read_host(
                true,
                || {
                    n += 1;
                    Err("timeout")
                },
                || {}
            ),
            Err("timeout")
        );
        assert_eq!(n, 2);
        for code in ["trust", "auth", "probe"] {
            assert_eq!(read_host(true, || Err(code), || panic!()), Err(code));
        }
        assert_eq!(
            read_host(false, || Err("offline"), || panic!()),
            Err("offline")
        );
    }
    #[test]
    fn drops_banners_and_unexpected_labels() {
        let x=metrics(b"Private banner\nnode_memory_MemTotal_bytes 400\nnode_secret 47\nnode_load5 NaN\nnode_cpu_seconds_total{cpu=\"1\",mode=\"idle\"} 35\nnode_filesystem_avail_bytes{mountpoint=\"/data\"} 60\n","/").unwrap();
        assert_eq!(
            x,
            "node_memory_MemTotal_bytes 400\nnode_cpu_seconds_total{cpu=\"1\",mode=\"idle\"} 35\n"
        );
    }
    #[test]
    fn calendar_projects_only_dates_levels_and_total() {
        let days = (0..366)
            .map(|n| {
                format!(
                    "<td data-date=\"{}\" data-level=\"2\">",
                    chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()
                        + chrono::Duration::days(n)
                )
            })
            .collect::<String>();
        let s = calendar_cells(&format!(
            "<h2>1,234\n contributions in the last year</h2>unrelated{days}"
        ))
        .unwrap();
        assert!(
            s.len() < 24576
                && !s.contains("unrelated")
                && s.ends_with("1234 contributions in the last year")
        );
        assert!(calendar_cells("<td data-date='2024-03-01' data-level='1'>").is_none());
    }
}
