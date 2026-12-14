//! PC management bridge. The companion animation and cloud request run on the device.
use crate::{
    model::{self, Result},
    network, secrets, store, Backend,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::State;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct CompanionConfig {
    pub name: String,
    pub enabled: bool,
    pub agent_enabled: bool,
    pub device_tools: bool,
    pub memory_tools: bool,
    pub max_rounds: u8,
    pub position: String,
    pub size: u16,
    pub animation: bool,
    pub show_on_screensaver: bool,
    pub bubble: bool,
    pub personality: String,
    pub memory: String,
    pub screen_context: bool,
}
impl Default for CompanionConfig {
    fn default() -> Self {
        Self {
            name: "小鲸".into(),
            enabled: false,
            agent_enabled: false,
            device_tools: false,
            memory_tools: false,
            max_rounds: 3,
            position: "bottom-right".into(),
            size: 128,
            animation: true,
            show_on_screensaver: false,
            bubble: true,
            personality: "你是 DSC 实体屏上的友好小鲸鱼。简短、诚实地回答用户，不假装执行操作。"
                .into(),
            memory: String::new(),
            screen_context: false,
        }
    }
}
pub fn validate(config: &CompanionConfig) -> Result<()> {
    if !(1..=4).contains(&config.max_rounds) {
        return Err("Agent 轮数必须为 1～4".into());
    }
    if config.name.trim().is_empty()
        || config.name.len() > 48
        || config.name.chars().any(char::is_control)
        || !["bottom-left", "bottom-right", "top-left", "top-right"]
            .contains(&config.position.as_str())
        || !(96..=160).contains(&config.size)
        || config.personality.len() > 1024
        || config.memory.len() > 2048
        || config.personality.contains('\0')
        || config.memory.contains('\0')
    {
        return Err(
            "伙伴名称、位置、尺寸或文字超出限制；名称最多 48 字节，人格 1024 字节，记忆 2048 字节"
                .into(),
        );
    }
    Ok(())
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Desired {
    schema_version: u32,
    revision: u64,
    config: CompanionConfig,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentStatus {
    runtime: String,
    location: String,
    phase: String,
    round: u8,
    max_rounds: u8,
    tool_calls: u32,
    queued: u32,
    memory_entries: u32,
    memory_revision: u64,
    memory_available: bool,
    context_bytes: u32,
    last_tool: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteStatus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent: Option<AgentStatus>,
    state: String,
    task: String,
    request_id: Option<String>,
    available: bool,
    overlay_available: bool,
    key_configured: bool,
    error: Option<String>,
    bubble: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct Message {
    role: String,
    content: String,
    at: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Remote {
    schema_version: u32,
    revision: u64,
    config: CompanionConfig,
    status: RemoteStatus,
    history: Vec<Message>,
}
fn remote_value(value: Value) -> Result<Value> {
    let remote: Remote = serde_json::from_value(value).map_err(|_| "屏幕伙伴返回的数据格式无效")?;
    validate(&remote.config)?;
    if let Some(a) = &remote.status.agent {
        if a.runtime != "cortico-native"
            || a.location != "device"
            || !["idle", "model", "tools", "done", "error", "cancelled"].contains(&a.phase.as_str())
            || a.tool_calls > 8
            || a.queued > 4
            || a.memory_entries > 16
            || a.context_bytes > 65536
            || !(1..=4).contains(&a.max_rounds)
            || a.round > 4
            || a.last_tool
                .as_ref()
                .is_some_and(|t| t.len() > 64 || !t.is_ascii())
            || a.memory_revision > 9_007_199_254_740_991
        {
            return Err("设备 Agent 状态超出协议范围".into());
        }
    }
    if remote.schema_version != 1
        || remote.revision > 9_007_199_254_740_991
        || remote.history.len() > 12
        || !["idle", "thinking", "happy", "error"].contains(&remote.status.state.as_str())
        || !["idle", "running", "done", "error", "cancelled"].contains(&remote.status.task.as_str())
        || remote.status.bubble.len() > 2048
        || remote.status.error.as_ref().is_some_and(|v| v.len() > 2048)
        || remote
            .status
            .request_id
            .as_ref()
            .is_some_and(|v| v.len() > 96)
        || remote.history.iter().any(|m| {
            !["user", "assistant"].contains(&m.role.as_str())
                || m.content.len() > 2048
                || m.at.len() > 64
        })
    {
        return Err("屏幕伙伴状态超出协议预算".into());
    }
    serde_json::to_value(remote).map_err(|_| "无法读取屏幕伙伴状态".into())
}
fn adapt_config(config: &mut Value, supports_agent: bool) -> Result<()> {
    if supports_agent {
        return Ok(());
    }
    let object = config.as_object_mut().ok_or("伙伴配置格式无效")?;
    if ["agentEnabled", "deviceTools", "memoryTools"]
        .iter()
        .any(|key| object.get(*key).and_then(Value::as_bool) == Some(true))
        || object.get("maxRounds").and_then(Value::as_u64) != Some(3)
    {
        return Err("此设备固件不支持 Agent 配置；请升级固件或恢复 Agent 默认设置。".into());
    }
    for key in ["agentEnabled", "deviceTools", "memoryTools", "maxRounds"] {
        object.remove(key);
    }
    Ok(())
}
#[derive(Serialize, Deserialize)]
struct MemoryEntry {
    key: String,
    value: String,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Memory {
    schema_version: u32,
    revision: u64,
    entries: Vec<MemoryEntry>,
    available: bool,
    error: Option<String>,
}
fn memory_value(raw: Value) -> Result<Value> {
    if serde_json::to_vec(&raw)
        .map_err(|_| "无效的记忆数据")?
        .len()
        > 32768
    {
        return Err("设备工具记忆超过 32 KiB".into());
    }
    let m: Memory = serde_json::from_value(raw).map_err(|_| "屏幕工具记忆返回格式无效")?;
    if m.schema_version != 1
        || m.revision > 9_007_199_254_740_991
        || m.entries.len() > 16
        || m.error.as_ref().is_some_and(|v| v.len() > 2048)
        || m.entries.iter().any(|e| {
            e.key.is_empty()
                || e.key.len() > 32
                || !e
                    .key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                || e.value.len() > 1024
                || e.key.contains('\0')
                || e.value.contains('\0')
        })
    {
        return Err("屏幕工具记忆超出协议预算".into());
    }
    serde_json::to_value(m).map_err(|_| "无法读取屏幕工具记忆".into())
}
#[derive(Default)]
struct Cache {
    address: String,
    remote: Option<Value>,
    checked_at: Option<String>,
    error: Option<String>,
}
pub struct CompanionManager {
    root: PathBuf,
    desired: Mutex<Desired>,
    cache: Mutex<Cache>,
    gate: tokio::sync::Mutex<()>,
}
impl CompanionManager {
    pub fn open(root: &Path) -> Result<Self> {
        let path = root.join("companion-desired.json");
        let desired = if path.exists() {
            serde_json::from_slice::<Desired>(&store::read_bounded(&path, 32 * 1024)?)
                .map_err(|_| "伙伴配置损坏；原文件已保留")?
        } else {
            Desired {
                schema_version: 1,
                revision: 0,
                config: CompanionConfig::default(),
            }
        };
        if desired.schema_version != 1 || desired.revision > 9_007_199_254_740_991 {
            return Err("伙伴配置版本无效".into());
        }
        validate(&desired.config)?;
        Ok(Self {
            root: root.into(),
            desired: Mutex::new(desired),
            cache: Mutex::new(Cache::default()),
            gate: tokio::sync::Mutex::new(()),
        })
    }
    fn desired(&self) -> Result<Desired> {
        self.desired
            .lock()
            .map(|v| v.clone())
            .map_err(|_| "伙伴配置忙".into())
    }
    fn save(&self, config: CompanionConfig, revision: u64) -> Result<()> {
        validate(&config)?;
        let mut current = self.desired.lock().map_err(|_| "伙伴配置忙")?;
        if current.revision != revision {
            return Err("伙伴配置已更新，请重新读取后保存".into());
        }
        let next = Desired {
            schema_version: 1,
            revision: revision
                .checked_add(1)
                .filter(|v| *v <= 9_007_199_254_740_991)
                .ok_or("伙伴配置修订已达上限")?,
            config,
        };
        store::atomic_json(&self.root.join("companion-desired.json"), &next)?;
        *current = next;
        Ok(())
    }
    fn view(&self, backend: &Backend) -> Result<Value> {
        let app = backend.snapshot()?;
        let desired = self.desired()?;
        let cache = self.cache.lock().map_err(|_| "伙伴状态忙")?;
        let connected = app.device.connected && !app.demo_mode;
        let supported = connected
            && app
                .device
                .capabilities
                .iter()
                .any(|v| v == "companion.overlay");
        let matched = connected && cache.address == app.device.address;
        Ok(
            json!({"revision":desired.revision,"desired":desired.config,"credentialConfigured":secrets::get("companion-deepseek")?.is_some(),
            "connected":connected,"supported":supported,"deviceAddress":if connected{Some(app.device.address.as_str())}else{None},
            "remote":if matched{cache.remote.clone()}else{None},"checkedAt":if matched{cache.checked_at.clone()}else{None},"error":if matched{cache.error.clone()}else{None}}),
        )
    }
    fn target(backend: &Backend) -> Result<(String, url::Url, String)> {
        let app = backend.snapshot()?;
        if app.demo_mode || !app.device.connected {
            return Err("请连接真实设备后再操作屏幕伙伴".into());
        }
        if !app
            .device
            .capabilities
            .iter()
            .any(|v| v == "companion.overlay")
        {
            return Err(
                "设备当前运行时未提供屏幕伙伴；需要部署支持 companion.overlay 的新版本".into(),
            );
        }
        let token =
            secrets::get(&network::token_name(&app.device.address))?.ok_or("设备配对令牌缺失")?;
        let base = network::device_url(&app.device.address)?;
        Ok((app.device.address, base, token))
    }
    async fn memory_request(&self, backend: &Backend, method: reqwest::Method) -> Result<Value> {
        let _guard = self
            .gate
            .try_lock()
            .map_err(|_| "屏幕伙伴请求正在进行，请稍候")?;
        let (_, base, token) = Self::target(backend)?;
        if method == reqwest::Method::DELETE {
            let current = remote_value(
                network::request(&base, &token, reqwest::Method::GET, "/v1/companion", None)
                    .await?,
            )?;
            if current
                .pointer("/status/agent/memoryAvailable")
                .and_then(Value::as_bool)
                != Some(true)
                || current.pointer("/status/task").and_then(Value::as_str) == Some("running")
            {
                return Err("设备工具记忆不可用，或设备任务尚未结束。".into());
            }
        }
        memory_value(network::request(&base, &token, method, "/v1/companion/memory", None).await?)
    }
    async fn request(
        &self,
        backend: &Backend,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value> {
        let _guard = self
            .gate
            .try_lock()
            .map_err(|_| "屏幕伙伴请求正在进行，请稍候")?;
        let (address, base, token) = Self::target(backend)?;
        let mut body = body;
        if path == "/v1/companion" && method == reqwest::Method::PUT {
            // Probe the authenticated target inside the same operation; cached capabilities may be stale.
            let current = remote_value(
                network::request(&base, &token, reqwest::Method::GET, path, None).await?,
            )?;
            let config = body
                .as_mut()
                .and_then(|b| b.get_mut("config"))
                .ok_or("缺少伙伴配置")?;
            adapt_config(config, current.pointer("/status/agent").is_some())?;
        }
        let result = network::request(&base, &token, method, path, body)
            .await
            .and_then(remote_value);
        let mut cache = self.cache.lock().map_err(|_| "伙伴状态忙")?;
        cache.address = address;
        cache.checked_at = Some(model::now());
        match result {
            Ok(value) => {
                cache.remote = Some(value.clone());
                cache.error = None;
                Ok(value)
            }
            Err(error) => {
                cache.remote = None;
                cache.error = Some(error.clone());
                Err(error)
            }
        }
    }
}
#[tauri::command]
pub fn get_companion_workspace(
    manager: State<'_, CompanionManager>,
    backend: State<'_, Backend>,
) -> Result<Value> {
    manager.view(&backend)
}
#[tauri::command]
pub fn save_companion_config(
    manager: State<'_, CompanionManager>,
    backend: State<'_, Backend>,
    config: CompanionConfig,
    expected_revision: u64,
) -> Result<Value> {
    manager.save(config, expected_revision)?;
    manager.view(&backend)
}
#[tauri::command]
pub async fn refresh_companion(
    manager: State<'_, CompanionManager>,
    backend: State<'_, Backend>,
) -> Result<Value> {
    manager
        .request(&backend, reqwest::Method::GET, "/v1/companion", None)
        .await?;
    manager.view(&backend)
}
#[tauri::command]
pub async fn sync_companion_config(
    manager: State<'_, CompanionManager>,
    backend: State<'_, Backend>,
    expected_revision: u64,
    expected_device_revision: u64,
) -> Result<Value> {
    let desired = manager.desired()?;
    if desired.revision != expected_revision {
        return Err("本机伙伴配置已更新，请重新读取".into());
    }
    manager
        .request(
            &backend,
            reqwest::Method::PUT,
            "/v1/companion",
            Some(json!({"config":desired.config,"expectedRevision":expected_device_revision})),
        )
        .await?;
    manager.view(&backend)
}
#[tauri::command]
pub async fn set_companion_secret(
    manager: State<'_, CompanionManager>,
    backend: State<'_, Backend>,
    secret: String,
    sync_to_device: bool,
) -> Result<Value> {
    if secret.len() > 256 || !secret.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("API Key 格式无效".into());
    }
    secrets::set("companion-deepseek", &secret)?;
    if sync_to_device {
        manager
            .request(
                &backend,
                reqwest::Method::PUT,
                "/v1/companion/credential",
                Some(json!({"apiKey":secret})),
            )
            .await
            .map_err(|e| format!("密钥已保存到本机；同步屏幕失败：{e}"))?;
    }
    manager.view(&backend)
}
#[tauri::command]
pub async fn send_companion_message(
    manager: State<'_, CompanionManager>,
    backend: State<'_, Backend>,
    text: String,
    expected_device_revision: u64,
) -> Result<Value> {
    if text.trim().is_empty() || text.len() > 1024 || text.contains('\0') {
        return Err("消息不能为空，最多 1024 UTF-8 字节".into());
    }
    manager
        .request(
            &backend,
            reqwest::Method::POST,
            "/v1/companion/message",
            Some(json!({"text":text,"expectedRevision":expected_device_revision})),
        )
        .await?;
    manager.view(&backend)
}
#[tauri::command]
pub async fn cancel_companion_message(
    manager: State<'_, CompanionManager>,
    backend: State<'_, Backend>,
) -> Result<Value> {
    manager
        .request(
            &backend,
            reqwest::Method::POST,
            "/v1/companion/cancel",
            Some(json!({})),
        )
        .await?;
    manager.view(&backend)
}
#[tauri::command]
pub async fn clear_companion_history(
    manager: State<'_, CompanionManager>,
    backend: State<'_, Backend>,
) -> Result<Value> {
    manager
        .request(
            &backend,
            reqwest::Method::DELETE,
            "/v1/companion/history",
            None,
        )
        .await?;
    manager.view(&backend)
}

#[tauri::command]
pub async fn get_companion_memory(
    manager: State<'_, CompanionManager>,
    backend: State<'_, Backend>,
) -> Result<Value> {
    manager.memory_request(&backend, reqwest::Method::GET).await
}
#[tauri::command]
pub async fn clear_companion_memory(
    manager: State<'_, CompanionManager>,
    backend: State<'_, Backend>,
) -> Result<Value> {
    manager
        .memory_request(&backend, reqwest::Method::DELETE)
        .await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_config_migrates_and_sync_preserves_old_shape() {
        let mut legacy = serde_json::to_value(CompanionConfig::default()).unwrap();
        adapt_config(&mut legacy, false).unwrap();
        assert!(legacy.get("agentEnabled").is_none());
        let restored: CompanionConfig = serde_json::from_value(legacy.clone()).unwrap();
        assert_eq!(restored, CompanionConfig::default());
        let mut enabled = serde_json::to_value(restored).unwrap();
        enabled["agentEnabled"] = json!(true);
        assert!(adapt_config(&mut enabled, false).is_err());
        assert!(adapt_config(&mut enabled, true).is_ok());
        let mut config: CompanionConfig = serde_json::from_value(enabled).unwrap();
        config.max_rounds = 5;
        assert!(validate(&config).is_err());
    }
    #[test]
    fn agent_status_is_typed_and_bounded() {
        let agent = json!({"runtime":"cortico-native","location":"device","phase":"model","round":1,"maxRounds":3,"toolCalls":0,"queued":0,"memoryEntries":0,"memoryRevision":0,"memoryAvailable":true,"contextBytes":128,"lastTool":null,"secret":"drop"});
        let mut raw = json!({"schemaVersion":1,"revision":0,"config":CompanionConfig::default(),"status":{"agent":agent,"state":"thinking","task":"running","available":true,"overlayAvailable":true,"keyConfigured":true,"error":null,"bubble":""},"history":[]});
        assert!(remote_value(raw.clone())
            .unwrap()
            .pointer("/status/agent/secret")
            .is_none());
        raw["status"]["agent"]["contextBytes"] = json!(65537);
        assert!(remote_value(raw).is_err());
    }
    #[test]
    fn maximum_escaped_text_survives_reopen() {
        let temp = tempfile::tempdir().unwrap();
        let manager = CompanionManager::open(temp.path()).unwrap();
        let mut cfg = CompanionConfig::default();
        cfg.memory = "\x01".repeat(2048);
        cfg.personality = "\x01".repeat(1024);
        manager.save(cfg.clone(), 0).unwrap();
        assert_eq!(
            CompanionManager::open(temp.path())
                .unwrap()
                .desired()
                .unwrap()
                .config,
            cfg
        );
    }
    #[test]
    fn tool_memory_has_bounded_fields() {
        let ok = json!({"schemaVersion":1,"revision":1,"available":true,"error":null,"entries":[{"key":"pet_name","value":"小鲸"}],"secret":"discard"});
        assert!(memory_value(ok.clone()).unwrap().get("secret").is_none());
        let mut bad = ok.clone();
        bad["entries"][0]["key"] = json!("../other");
        assert!(memory_value(bad).is_err());
        let mut bad = ok.clone();
        bad["entries"][0]["value"] = json!("鲸".repeat(342));
        assert!(memory_value(bad).is_err());
        let mut bad = ok;
        bad["entries"] = json!(vec![json!({"key":"k","value":"v"}); 17]);
        assert!(memory_value(bad).is_err());
    }
    #[test]
    fn companion_desired_is_independent_and_atomic() {
        let temp = tempfile::tempdir().unwrap();
        let manager = CompanionManager::open(temp.path()).unwrap();
        let mut cfg = CompanionConfig::default();
        cfg.enabled = true;
        cfg.memory = "保持原有页面".into();
        manager.save(cfg.clone(), 0).unwrap();
        let before = std::fs::read(temp.path().join("companion-desired.json")).unwrap();
        assert!(manager.save(CompanionConfig::default(), 0).is_err());
        cfg.size = 800;
        assert!(manager.save(cfg, 1).is_err());
        assert_eq!(
            before,
            std::fs::read(temp.path().join("companion-desired.json")).unwrap()
        );
        assert_eq!(
            CompanionManager::open(temp.path())
                .unwrap()
                .desired()
                .unwrap()
                .config
                .memory,
            "保持原有页面"
        );
        assert!(!temp.path().join("state.json").exists());
    }
    #[test]
    fn companion_limits_count_utf8_and_unknown_remote_fields_do_not_leak() {
        let mut cfg = CompanionConfig::default();
        cfg.name = "鲸".repeat(17);
        assert!(validate(&cfg).is_err());
        cfg = CompanionConfig::default();
        cfg.personality = "鲸".repeat(342);
        assert!(validate(&cfg).is_err());
        let raw = json!({"schemaVersion":1,"revision":0,"config":CompanionConfig::default(),"status":{"state":"idle","task":"idle","requestId":null,"available":false,"overlayAvailable":true,"keyConfigured":false,"error":null,"bubble":""},"history":[],"apiKey":"must-not-return"});
        assert!(remote_value(raw.clone()).unwrap().get("apiKey").is_none());
        let mut bad = raw;
        bad["history"] = json!([{"role":"system","content":"bad","at":"2026-12-03"}]);
        assert!(remote_value(bad).is_err());
    }
}
