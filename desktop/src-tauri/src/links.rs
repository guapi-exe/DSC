//! Native account discovery and the paired /v1/links bridge. Neither the GitHub
//! CLI token nor a private SSH key ever passes through the webview or the DSC.
pub(crate) mod desktop;
use crate::{
    device_sync,
    model::{AppState, Result},
    network, Backend,
};
use reqwest::Method;
use serde_json::{json, Value};
use std::{
    io::Read,
    net::Ipv4Addr,
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::State;

pub fn card(id: &str) -> bool {
    matches!(id, "github" | "smart-home" | "servers" | "smart-slot")
}
pub fn view_action(id: &str) -> bool {
    matches!(id, "fleet" | "rooms" | "activity" | "dismiss" | "follow" | "page-prev" | "page-next"
        | "peek-clock" | "peek-printers" | "peek-timer" | "peek-github" | "peek-servers" | "peek-music")
        || [("host-", 16), ("event-", 24), ("tab-", 3), ("room-", 48)].iter().any(|(prefix, max)| {
            id.strip_prefix(prefix).is_some_and(|number| {
                number.parse::<u8>().is_ok_and(|n| n > 0 && n <= *max && number == n.to_string())
            })
        })
}
fn login(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 39
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
// Only infer a suggestion from GitHub's two explicit private email formats.
// Never copy a personal email or a local display name to the UI or the device.
fn noreply_login(email: &str) -> Option<String> {
    let (left, domain) = email.split_once('@')?;
    if !domain.eq_ignore_ascii_case("users.noreply.github.com") {
        return None;
    }
    let name = match left.split_once('+') {
        Some((id, name)) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => name,
        Some(_) => return None,
        None => left,
    };
    login(name).then(|| name.to_owned())
}
fn ssh_greeting(text: &str) -> Option<String> {
    text.lines().find_map(|s| {
        let name = s.trim().strip_prefix("Hi ")?.strip_suffix(
            "! You've successfully authenticated, but GitHub does not provide shell access.",
        )?;
        login(name).then(|| name.to_owned())
    })
}
// The account list has no credentials. Never silently select among multiple identities.
fn manager_login(output: &str) -> Option<String> {
    let mut lines = output.lines().map(str::trim).filter(|v|!v.is_empty());
    let name=lines.next()?;
    (lines.next().is_none() && login(name)).then(|| name.to_owned())
}
fn system_tool(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    #[cfg(unix)]
    {
        use std::{env, path::PathBuf};
        // Finder, LaunchAgent and desktop sessions don't source shell profiles.
        // Extend only this child's PATH, including git-credential-manager helpers.
        let inherited = env::var_os("PATH").unwrap_or_default();
        let mut paths: Vec<PathBuf> = env::split_paths(&inherited)
            .filter(|p| p.is_absolute())
            .collect();
        #[cfg(target_os = "linux")]
        if env::var_os("APPIMAGE").is_some() || env::var_os("APPDIR").is_some() {
            if let Some(root) = env::var_os("APPDIR")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
            {
                paths.retain(|p| !p.starts_with(&root));
            }
            cmd.env_remove("LD_LIBRARY_PATH").env_remove("LD_PRELOAD");
        }
        #[cfg(target_os = "macos")]
        if program != "ssh" {
            // Prefer installed Git over Apple's command-line-tools installer stub.
            for path in ["/opt/local/bin", "/usr/local/bin", "/opt/homebrew/bin"] {
                let bin = PathBuf::from(path);
                if !paths.contains(&bin) {
                    paths.insert(0, bin);
                }
            }
        }
        for path in ["/usr/local/bin", "/usr/bin", "/bin"] {
            let bin = PathBuf::from(path);
            if !paths.contains(&bin) {
                paths.push(bin);
            }
        }
        #[cfg(target_os = "linux")]
        if program != "ssh" {
            paths.extend([
                PathBuf::from("/snap/bin"),
                PathBuf::from("/home/linuxbrew/.linuxbrew/bin"),
            ]);
            if let Some(home) = dirs::home_dir().filter(|p| p.is_absolute()) {
                paths.push(home.join(".local/bin"));
            }
        }
        if let Ok(path) = env::join_paths(paths) {
            cmd.env("PATH", path);
        }
    }
    cmd
}
fn lookup(program: &str, args: &[&str], ssh: bool) -> Option<String> {
    let mut cmd = system_tool(program);
    cmd.args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .stdin(Stdio::null())
        .stdout(if ssh { Stdio::null() } else { Stdio::piped() })
        .stderr(if ssh { Stdio::piped() } else { Stdio::null() });
    let mut child = cmd.spawn().ok()?;
    let end = Instant::now() + Duration::from_secs(8);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(40)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let mut value = String::new();
    if ssh && status.code() == Some(1) {
        child
            .stderr
            .take()?
            .take(4096)
            .read_to_string(&mut value)
            .ok()?;
        return ssh_greeting(&value);
    }
    if !ssh && status.success() {
        child
            .stdout
            .take()?
            .take(4096)
            .read_to_string(&mut value)
            .ok()?;
        if program == "git" && args == ["credential-manager", "github", "list"] {
            return manager_login(&value);
        }
        if program == "git" && args.last() == Some(&"user.email") {
            return noreply_login(value.trim());
        }
        return login(value.trim()).then(|| value.trim().to_string());
    }
    None
}
#[tauri::command]
pub async fn github_identity(method: String) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || -> Result<Value> {
        if method == "auto" {
            if let Some(name) = lookup(
                "gh",
                &["api", "--hostname", "github.com", "user", "--jq", ".login"],
                false,
            ) {
                return Ok(json!({"login":name,"via":"GitHub CLI"}));
            }
            if let Some(name) = lookup("git", &["credential-manager", "github", "list"], false) {
                return Ok(json!({"login":name,"via":"Git 凭据管理器"}));
            }
            if let Some(name) = lookup(
                "git",
                &["config", "--global", "--get", "github.user"],
                false,
            ) {
                return Ok(json!({"login":name,"via":"Git 配置 · 未验证"}));
            }
            if let Some(name) = lookup("git", &["config", "--global", "--get", "user.email"], false)
            {
                return Ok(json!({"login":name,"via":"Git 提交账号 · 未验证"}));
            }
            return Err("未识别到本机 GitHub 账号，可用 SSH 识别或填写用户名".into());
        }
        if method != "ssh" {
            return Err("不支持的识别方式".into());
        }
        lookup(
            "ssh",
            &[
                "-T",
                "-oBatchMode=yes",
                "-oStrictHostKeyChecking=yes",
                "-oUpdateHostKeys=no",
                "-oClearAllForwardings=yes",
                "-oForwardAgent=no",
                "-oConnectTimeout=5",
                "git@github.com",
            ],
            true,
        )
        .map(|name| json!({"login":name,"via":"SSH"}))
        .ok_or_else(|| {
            "SSH 未识别到账号，请检查本机 GitHub 主机记录和已加载的密钥，或直接填写用户名".into()
        })
    })
    .await
    .map_err(|_| "账号识别失败".to_owned())?
}
// Use the same canonical LAN origins as the receiver. Disallow paths, aliases,
// username@host notation, non-standard numeric addresses and implicit proxies.
fn home_origin(base: &str) -> bool {
    let Some(value) = base
        .strip_prefix("http://")
        .or_else(|| base.strip_prefix("https://"))
    else {
        return false;
    };
    let Some((ip, port)) = value.split_once(':') else {
        return false;
    };
    ip.parse::<Ipv4Addr>()
        .is_ok_and(|v| v.is_private() && v.to_string() == ip)
        && port
            .parse::<u16>()
            .is_ok_and(|v| v > 0 && v.to_string() == port)
}
fn entities(v: &Value) -> Result<Value> {
    let raw = v.as_array().ok_or("家庭设备列表格式不正确")?;
    let mut out = Vec::new();
    for item in raw {
        let Some(id) = item["entity_id"].as_str() else {
            continue;
        };
        let Some((kind, key)) = id.split_once('.') else {
            continue;
        };
        if !matches!(
            kind,
            "light" | "switch" | "fan" | "sensor" | "binary_sensor" | "input_boolean"
                | "humidifier" | "climate" | "cover" | "media_player" | "vacuum"
                | "air_quality" | "weather" | "device_tracker" | "number"
        ) || id.len() > 92
            || key.is_empty()
            || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            continue;
        }
        let name = item["attributes"]["friendly_name"]
            .as_str()
            .filter(|s| !s.trim().is_empty() && s.len() <= 80)
            .unwrap_or(id);
        out.push(json!({"id":id,"name":name}));
        if out.len() >= 2048 {
            break;
        }
    }
    Ok(Value::Array(out))
}
#[tauri::command]
pub async fn home_entities(base: String, token: String) -> Result<Value> {
    if !home_origin(&base) {
        return Err("请输入局域网 IPv4 地址和端口，例如 http://192.168.1.20:8123".into());
    }
    if !(16..=1024).contains(&token.len())
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+/=".contains(&b))
    {
        return Err("请填写 Home Assistant 长期访问令牌".into());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "无法初始化网络")?;
    let response = client
        .get(format!("{base}/api/states"))
        .bearer_auth(token)
        .send()
        .await
        .map_err(|_| "无法访问 Home Assistant，请检查服务地址及证书")?;
    let data = network::json_response(response, 1024 * 1024).await?;
    entities(&data)
}

// Only the current device's renderable projection is cached, in memory, briefly.
struct Last {
    device: String,
    address: String,
    at: Instant,
    data: Value,
}
static CACHE: Mutex<Option<Last>> = Mutex::new(None);
static QUERY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
fn supported(s: &AppState) -> bool {
    !s.demo_mode && s.device.connected && s.device.capabilities.iter().any(|v| v == "links.v1")
}
fn remember(s: &AppState, v: &Value) {
    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some(Last {
            device: s.device.id.clone(),
            address: s.device.address.clone(),
            at: Instant::now(),
            data: v["data"].clone(),
        });
    }
}
pub fn preview(s: &AppState, id: &str) -> Option<Value> {
    if !supported(s) || !card(id) {
        return None;
    }
    let lock = CACHE.lock().ok()?;
    let last = lock.as_ref()?;
    if last.device != s.device.id
        || last.address != s.device.address
        || last.at.elapsed() > Duration::from_secs(5)
    {
        return None;
    }
    last.data.get(id).cloned()
}
pub async fn prime(s: &AppState, id: &str) {
    if !supported(s) || !card(id) || preview(s, id).is_some() {
        return;
    }
    let _guard = QUERY.lock().await;
    if preview(s, id).is_some() {
        return;
    }
    if let Ok(v) = device_sync::call(s, Method::GET, "/v1/links", None).await {
        remember(s, &v);
    }
}
#[tauri::command]
pub async fn saved_home_entities(
    backend: State<'_, Backend>,
    device_id: String,
    revision: u64,
) -> Result<Value> {
    let s = backend.snapshot()?;
    if s.device.id != device_id || !supported(&s) {
        return Err("请连接支持卡片服务的桌面屏".into());
    }
    let mut ticket = None;
    let deadline = Instant::now() + Duration::from_secs(18);
    loop {
        let cmd = json!({"source":"smart-home","type":if ticket.is_none(){"discover"}else{"catalog"},"ticket":ticket,"revision":revision});
        let reply = device_sync::call(&s, Method::POST, "/v1/links", Some(cmd)).await?;
        if let Some(list) = reply["entities"].as_array() {
            return Ok(Value::Array(
                list.iter()
                    .take(1024)
                    .filter_map(|v| {
                        Some(json!({"id":v["id"].as_str()?,"name":v["name"].as_str()?}))
                    })
                    .collect(),
            ));
        }
        if let Some(error) = reply["error"].as_str() {
            return Err(error.to_owned());
        }
        ticket = reply["ticket"].as_u64();
        if ticket.is_none() || reply["pending"] != true || Instant::now() >= deadline {
            return Err("设备查找超时，请检查屏幕与家庭网关的连接".into());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        if backend.snapshot()?.device.id != device_id {
            return Err("已切换设备".into());
        }
    }
}
#[tauri::command]
pub async fn card_services(
    backend: State<'_, Backend>,
    device_id: String,
    action: Option<Value>,
) -> Result<Value> {
    let _guard = QUERY.lock().await;
    let s = backend.snapshot()?;
    if s.device.id != device_id || !supported(&s) {
        return Err("请连接支持卡片服务的桌面屏".into());
    }
    if let Some(a) = &action {
        if !card(a["source"].as_str().unwrap_or_default())
            || !matches!(a["type"].as_str(), Some("save" | "refresh"))
        {
            return Err("不支持的服务操作".into());
        }
        if a["source"] == "smart-home"
            && a["config"]
                .get("base")
                .is_some_and(|v| !home_origin(v.as_str().unwrap_or_default()))
        {
            return Err("请输入局域网 IPv4 地址和端口".into());
        }
    }
    let path = device_sync::file(&backend, &s.device.id, "ssh-monitors")?;
    let mut local = desktop::Bindings::load(&path)?;
    let mut action = action;
    let manual = action.is_some();
    let mut new_hosts = None;
    if let Some(a) = action.as_mut().filter(|v| v["type"]=="save" && v["source"]=="servers") {
        new_hosts = Some(local.split(a)?);
    }
    let method = if action.is_some() {
        Method::POST
    } else {
        Method::GET
    };
    let mut v = device_sync::call(&s, method, "/v1/links", action)
        .await
        .map_err(|message| {
            if message.contains("409") {
                "配置已变更或设备正在执行命令，请重新读取后再保存".to_string()
            } else if message.contains("400") {
                "配置无效，请检查账号、地址和已选设备".to_string()
            } else {
                message
            }
        })?;
    if let Some(home) = v["config"]["smart-home"].as_object_mut() {
        home.remove("token");
    }
    if !v["config"]["revision"].is_u64() || !v["data"].is_object() {
        return Err("设备返回了无效配置".into());
    }
    if let Some(next) = new_hosts {
        next.save(&path)?;
        local = next;
    }
    local.annotate(&mut v);
    remember(&s, &v);
    if manual { desktop::wake(); }
    Ok(v)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_can_navigate_but_never_act_on_devices() {
        for id in ["host-16", "event-24", "room-48", "fleet", "rooms", "peek-printers", "tab-3", "page-next"] {
            assert!(view_action(id), "{id}");
        }
        for id in ["host-17", "room-0", "tab-04", "event-", "peek-apply", "switch-1-5", "dim-1-5", "apply-2", "open", "refresh", "pin", "automatic"] {
            assert!(!view_action(id), "{id}");
        }
    }
    #[test]
    fn credential_manager_requires_a_single_public_login() {
        assert_eq!(manager_login("octo-cat\r\n").as_deref(),Some("octo-cat"));
        assert_eq!(manager_login("octo-cat\nother"),None);
        assert_eq!(manager_login("user@example.org"),None);
        assert_eq!(manager_login("https://example.org"),None);
    }
    #[test]
    fn identity_suggestions_ignore_personal_and_invalid_addresses() {
        for text in [
            "octo-cat@users.noreply.github.com",
            "117+octo-cat@users.noreply.github.com",
        ] {
            assert_eq!(noreply_login(text).as_deref(), Some("octo-cat"));
        }
        for text in [
            "person@example.com",
            "bob@github.com",
            "wrong+person@users.noreply.github.com",
            "1+bot[bot]@users.noreply.github.com",
            "x@users.noreply.github.com.dev",
        ] {
            assert_eq!(noreply_login(text), None);
        }
    }
    #[test]
    fn ssh_accepts_only_the_authenticated_greeting() {
        assert_eq!(ssh_greeting("Hi guapi-exe! You've successfully authenticated, but GitHub does not provide shell access.\r\n").as_deref(),Some("guapi-exe"));
        for line in ["Hi wrong! Permission denied", "git@github.com: Permission denied (publickey).", "Hi one/other! You've successfully authenticated, but GitHub does not provide shell access."]{assert_eq!(ssh_greeting(line),None);}
        assert!(!login("--version"));
        assert!(!login("Alice Li"));
    }
    #[test]
    fn private_origins_only() {
        for value in [
            "http://192.168.0.20:8123",
            "https://10.0.0.2:443",
            "http://172.31.4.3:7000",
        ] {
            assert!(home_origin(value));
        }
        for value in [
            "http://192.168.0.7:8123/other",
            "http://192.168.0.7@other.test:8123",
            "http://10.0.0.1:1234?x",
            "http://192.168.1.2:0",
            "http://169.254.169.254:80",
            "https://example.com:443",
            "http://172.32.0.1:8123",
        ] {
            assert!(!home_origin(value));
        }
    }
    #[test]
    fn entities_only_export_supported_ids_and_names() {
        let input = json!([{"entity_id":"lock.door"},{"entity_id":"light.mijia","attributes":{"friendly_name":"卧室","extra":"private"}}, {"entity_id":"sensor.temperature"}, {"entity_id":"light.foo/tool"}, {"entity_id":"camera.outside"}]);
        assert_eq!(
            entities(&input).unwrap(),
            json!([{"id":"light.mijia","name":"卧室"},{"id":"sensor.temperature","name":"sensor.temperature"}])
        );
    }
}

#[cfg(test)]
#[test]
fn service_cards_render_live_snapshots() {
    let list = |v: Value, n| Value::Array(vec![v; n]);
    let cases = [
        (
            "github",
            json!({"login":"octocat","profile":{"name":"Mori","avatar":list(json!("1234".repeat(1024)),4)},"calendar":{"levels":list(json!(0.5),366),"first":"2024-01-01","last":"2024-12-31","weekday":1,"active":366,"longest":366,"total":1201,"months":[{"offset":0,"month":1}]},"age":350,"repository":{"name":"long-organization/example-dashboard","stars":801,"forks":31,"issues":13},"items":list(json!({"repo":"long-organization/example-dashboard","label":"更新 PR","time":1798233500,"number":237,"subject":"改进屏幕卡片的长标题布局与事件详情"}),24)}),
        ),
        (
            "servers",
            json!({"items":list(json!({"name":"测试主机","mount":"/volume1","memory":70,"cpu":25.3,"disk":97,"uptime":200000,"cores":8,"freeGiB":128,"ramGiB":32,"availableGiB":9.6,"load1":0.61,"interface":"eth0","rxBps":90000000,"txBps":907500,"rxHistory":[810000,92000000,90000000],"history":[90,30,25],"age":10}),16)}),
        ),
        (
            "smart-home",
            json!({"serial":1,"items":list(json!({"name":"客厅阅读灯","available":true,"dimmer":true,"state":"on","control":true,"brightness":153,"display":"已开 60%","id":"light.test","room":"书房"}),48)}),
        ),
        (
            "smart-slot",
            json!({"items":[{"key":"timer","title":"定时器","value":"00:12:00","progress":50,"line":"午休","open":true},{"key":"clock","title":"时钟","value":"17:26","line":"12月26日"}],"selected":1}),
        ),
    ];
    for (id, data) in cases {
        let script = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../../cards/{id}/card.lua")),
        )
        .unwrap();
        for (w, h, surface) in [
            (548, 322, "preview"),
            (942, 490, "preview"),
            (2048, 1536, "detail"),
            (1536, 2048, "detail"),
        ] {
            for theme in ["dark", "light"] {
                for paged in [false, true] {
                    let view = match (id, paged) {
                        ("github", true) => json!({"tab":2,"page":3}),
                        ("smart-home", true) => json!({"tab":3,"page":3}),
                        ("servers", true) => json!({"page":3}),
                        _ => json!({}),
                    };
                    let ctx = json!({"width":w,"height":h,"epochSeconds":1798234000,"now":"2026-12-26T10:00:00+08:00","surface":surface,"focused":surface=="detail","theme":theme,"actionFocus":0,"link":data,"state":view});
                    let scene = crate::lua::render_fixture(&script, ctx)
                        .unwrap_or_else(|e| panic!("{id} {surface}: {e}"))
                        .0;
                    let mut names = std::collections::HashSet::new();
                    for node in &scene.nodes {
                        assert!(names.insert(&node.id), "{id} duplicate {}", node.id);
                        assert!(
                            node.x >= 0.
                                && node.y >= 0.
                                && node.x + node.width.unwrap_or_default() <= w as f64 + 0.01
                                && node.y + node.height.unwrap_or_default() <= h as f64 + 0.01,
                            "{id}: {}",
                            node.id
                        );
                    }
                    if surface == "detail" {
                        assert!(scene.actions.iter().any(|v| v.id == "back"));
                        for (i, a) in scene.actions.iter().enumerate() {
                            assert!(a.width >= 88. && a.height >= 88., "{id}: small {}", a.id);
                            for b in &scene.actions[..i] {
                                assert!(a.x + a.width <= b.x + 0.01 || b.x + b.width <= a.x + 0.01
                                    || a.y + a.height <= b.y + 0.01 || b.y + b.height <= a.y + 0.01,
                                    "{id} overlapping targets {} / {}", a.id, b.id);
                            }
                        }
                        let expected = match (id, paged) {
                            ("github", true) => "event-18",
                            ("github", false) => "activity",
                            ("smart-home", true) => "switch-18-1",
                            ("smart-home", false) => "room-1",
                            ("servers", true) => "host-16",
                            ("servers", false) => "host-1",
                            _ => "peek-clock",
                        };
                        assert!(scene.actions.iter().any(|v| v.id == expected), "{id} missing {expected}");
                    } else {
                        assert!(
                            scene.nodes.len() <= 48 && scene.actions.is_empty(),
                            "{id} {}",
                            scene.nodes.len()
                        );
                    }
                }
            }
        }
    }
}
