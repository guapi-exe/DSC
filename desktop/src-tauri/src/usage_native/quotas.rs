//! Provider quota metadata only. Never discovers or reads identity credentials.
//! See docs/USAGE-QUOTAS.md for source attribution and the data boundary.
use super::types::UsageSource;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime},
};

const CACHE_SECONDS: u64 = 60;
const STALE_SECONDS: i64 = 15 * 60;
const TAIL_BYTES: u64 = 1024 * 1024;
const MAX_FILES: usize = 24;
const MAX_ENTRIES: usize = 8192;
const MAX_BODY_BYTES: usize = 256 * 1024;
const PROVIDERS: [&str; 5] = ["claude", "copilot", "deepseek", "openrouter", "kimi"];
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindow {
    pub id: String,
    pub label: String,
    pub remaining_percent: Option<f64>,
    pub reset_at: Option<String>,
    pub unit: String,
    pub currency: Option<String>,
    pub remaining: Option<f64>,
    pub limit: Option<f64>,
    pub status: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaSnapshot {
    pub tool: String,
    pub plan: Option<String>,
    pub status: String,
    pub updated_at: Option<String>,
    pub source: String,
    pub windows: Vec<QuotaWindow>,
}

/// Only enablement is persisted. Credentials are write-only via set_quota_credential.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QuotaConfig {
    #[serde(default)]
    pub claude_enabled: bool,
    #[serde(default)]
    pub copilot_enabled: bool,
    #[serde(default)]
    pub deepseek_enabled: bool,
    #[serde(default)]
    pub openrouter_enabled: bool,
    #[serde(default)]
    pub kimi_enabled: bool,
}
impl QuotaConfig {
    fn enabled(&self, provider: &str) -> bool {
        match provider {
            "claude" => self.claude_enabled,
            "copilot" => self.copilot_enabled,
            "deepseek" => self.deepseek_enabled,
            "openrouter" => self.openrouter_enabled,
            "kimi" => self.kimi_enabled,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWorkspace {
    pub config: QuotaConfig,
    pub quotas: Vec<QuotaSnapshot>,
}
pub fn get_quota_workspace(root: &Path, sources: &[UsageSource]) -> Result<QuotaWorkspace> {
    Ok(QuotaWorkspace {
        config: get_quota_config(root)?,
        quotas: read_quotas(root, sources),
    })
}

struct CacheEntry {
    at: Instant,
    value: QuotaSnapshot,
}
static LOCAL: OnceLock<Mutex<BTreeMap<String, CacheEntry>>> = OnceLock::new();
static ONLINE: OnceLock<Mutex<BTreeMap<(PathBuf, String), CacheEntry>>> = OnceLock::new();
static ONLINE_BUSY: Mutex<bool> = Mutex::new(false);
fn local_cache() -> &'static Mutex<BTreeMap<String, CacheEntry>> {
    LOCAL.get_or_init(|| Mutex::new(BTreeMap::new()))
}
fn online_cache() -> &'static Mutex<BTreeMap<(PathBuf, String), CacheEntry>> {
    ONLINE.get_or_init(|| Mutex::new(BTreeMap::new()))
}
fn empty(tool: &str, status: &str, source: &str) -> QuotaSnapshot {
    QuotaSnapshot {
        tool: tool.into(),
        status: status.into(),
        source: source.into(),
        ..Default::default()
    }
}
fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|n| n.is_finite())
}
fn nonnegative(value: &Value) -> Option<f64> {
    number(value).filter(|n| *n >= 0.0)
}
fn iso(value: &Value) -> Option<String> {
    if let Some(seconds) = value.as_i64() {
        return DateTime::from_timestamp(seconds, 0).map(|v| v.to_rfc3339());
    }
    let raw = value.as_str()?;
    DateTime::parse_from_rfc3339(raw)
        .map(|v| v.with_timezone(&Utc).to_rfc3339())
        .ok()
        .or_else(|| {
            NaiveDate::parse_from_str(raw, "%Y-%m-%d")
                .ok()?
                .and_hms_opt(0, 0, 0)
                .map(|v| v.and_utc().to_rfc3339())
        })
}
fn safe_label(value: &Value) -> Option<String> {
    let s = value.as_str()?;
    if s.is_empty()
        || s.len() > 80
        || !s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " _-+.".contains(c))
    {
        return None;
    }
    Some(s.into())
}
fn age_snapshot(mut value: QuotaSnapshot, now: i64) -> QuotaSnapshot {
    if value.status == "ok" {
        let old = value
            .updated_at
            .as_deref()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .is_none_or(|at| now - at.timestamp() > STALE_SECONDS);
        for window in &mut value.windows {
            let expired = window
                .reset_at
                .as_deref()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .is_some_and(|at| at.timestamp() <= now);
            if (old || expired) && window.status != "unlimited" {
                window.status = "stale".into();
            }
        }
        if old || value.windows.iter().any(|w| w.status == "stale") {
            value.status = "stale".into();
        }
    }
    value
}

/// Read only enabled, user-authorized log sources. No network and no auth files.
pub fn read_local_quotas(sources: &[UsageSource]) -> Vec<QuotaSnapshot> {
    let mut values = Vec::new();
    let mut best_codex: Option<QuotaSnapshot> = None;
    for source in sources.iter().filter(|s| s.kind.name() == "codex") {
        let value = if !source.enabled {
            empty(
                "codex",
                if Path::new(&source.path).exists() {
                    "disabled"
                } else {
                    "notInstalled"
                },
                "localLog",
            )
        } else {
            let key = source.path.clone();
            let mut cache = local_cache().lock().unwrap_or_else(|p| p.into_inner());
            if let Some(hit) = cache
                .get(&key)
                .filter(|v| v.at.elapsed().as_secs() < CACHE_SECONDS)
            {
                age_snapshot(hit.value.clone(), Utc::now().timestamp())
            } else {
                let next = scan_codex(Path::new(&source.path));
                if cache.len() >= 24 {
                    cache.clear();
                }
                cache.insert(
                    key,
                    CacheEntry {
                        at: Instant::now(),
                        value: next.clone(),
                    },
                );
                next
            }
        };
        let newer = best_codex.as_ref().is_none_or(|old| {
            (!value.windows.is_empty() && old.windows.is_empty())
                || (value.windows.is_empty() == old.windows.is_empty()
                    && value.updated_at > old.updated_at)
        });
        if newer {
            best_codex = Some(value);
        }
    }
    values.push(best_codex.unwrap_or_else(|| empty("codex", "notInstalled", "localLog")));
    // These rows are capability declarations, not fabricated quota observations.
    for tool in PROVIDERS {
        values.push(empty(tool, "needsAuth", "officialApi"));
    }
    for tool in ["gemini", "cursor", "opencode", "pi"] {
        values.push(empty(tool, "unsupported", "none"));
    }
    values
}

/// Synchronous summary projection: passive logs plus previously fetched metadata.
/// Does not launch an online request. Online refresh is a separate explicit call.
pub fn read_quotas(root: &Path, sources: &[UsageSource]) -> Vec<QuotaSnapshot> {
    let mut values = read_local_quotas(sources);
    let config = get_quota_config(root);
    let cache = online_cache().lock().unwrap_or_else(|p| p.into_inner());
    for value in &mut values {
        if !PROVIDERS.contains(&value.tool.as_str()) {
            continue;
        }
        match &config {
            Err(_) => value.status = "error".into(),
            Ok(config) if !config.enabled(&value.tool) => value.status = "disabled".into(),
            Ok(_) => {
                if let Some(hit) = cache.get(&(root.to_owned(), value.tool.clone())) {
                    *value = age_snapshot(hit.value.clone(), Utc::now().timestamp());
                }
            }
        }
    }
    values
}

// The traversal and all tail reads are bounded. Symlinks/reparse points are skipped.
// Reverse names prioritise Codex's YYYY/MM/DD tree without scanning old session contents.
fn candidates(root: &Path) -> std::io::Result<Vec<(SystemTime, PathBuf)>> {
    let root_meta = fs::symlink_metadata(root)?;
    if is_link(&root_meta) {
        return Ok(Vec::new());
    }
    if root_meta.is_file() {
        return Ok(if root.extension().is_some_and(|v| v == "jsonl") {
            vec![(
                root_meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                root.to_owned(),
            )]
        } else {
            Vec::new()
        });
    }
    let mut stack = vec![(root.to_owned(), 0usize)];
    let mut files = Vec::new();
    let mut seen = 0;
    while let Some((dir, depth)) = stack.pop() {
        if seen >= MAX_ENTRIES {
            break;
        }
        if depth > 6 {
            continue;
        }
        let entries = match fs::read_dir(dir) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let mut dirs = Vec::new();
        for entry in entries.take(MAX_ENTRIES - seen) {
            seen += 1;
            let Ok(entry) = entry else { continue };
            let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if is_link(&meta) {
                continue;
            }
            if meta.is_dir() {
                dirs.push(entry.path());
            } else if meta.is_file() && entry.path().extension().is_some_and(|v| v == "jsonl") {
                files.push((
                    meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    entry.path(),
                ));
            }
        }
        dirs.sort();
        stack.extend(dirs.into_iter().map(|p| (p, depth + 1)));
    }
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.truncate(MAX_FILES);
    Ok(files)
}
fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}
fn scan_codex(root: &Path) -> QuotaSnapshot {
    let files = match candidates(root) {
        Ok(files) => files,
        Err(e) => {
            return empty(
                "codex",
                if e.kind() == std::io::ErrorKind::NotFound {
                    "notInstalled"
                } else {
                    "error"
                },
                "localLog",
            )
        }
    };
    let mut latest: Option<(i64, QuotaSnapshot)> = None;
    let mut read_error = false;
    for (_, path) in files {
        match read_codex_tail(&path) {
            Ok(Some((at, value))) if latest.as_ref().is_none_or(|v| at > v.0) => {
                latest = Some((at, value))
            }
            Err(_) => read_error = true,
            _ => {}
        }
    }
    latest
        .map(|(_, value)| age_snapshot(value, Utc::now().timestamp()))
        .unwrap_or_else(|| {
            empty(
                "codex",
                if read_error { "error" } else { "noData" },
                "localLog",
            )
        })
}
fn read_codex_tail(path: &Path) -> std::io::Result<Option<(i64, QuotaSnapshot)>> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let offset = length.saturating_sub(TAIL_BYTES);
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::with_capacity(TAIL_BYTES as usize);
    file.take(TAIL_BYTES).read_to_end(&mut bytes)?;
    let mut latest = None;
    for (index, line) in bytes.split(|c| *c == b'\n').enumerate() {
        if offset > 0 && index == 0 {
            continue;
        }
        // This filter avoids parsing conversation content; only event metadata is kept.
        if !line.windows(13).any(|w| w == b"\"rate_limits\"") {
            continue;
        }
        let Ok(value) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        if value["type"] != "event_msg" || value["payload"]["type"] != "token_count" {
            continue;
        }
        if let Some(parsed) = parse_codex_record(&value) {
            if latest
                .as_ref()
                .is_none_or(|v: &(i64, QuotaSnapshot)| parsed.0 > v.0)
            {
                latest = Some(parsed);
            }
        }
    }
    Ok(latest)
}
fn parse_codex_record(record: &Value) -> Option<(i64, QuotaSnapshot)> {
    let at = iso(&record["timestamp"])?;
    let timestamp = DateTime::parse_from_rfc3339(&at).ok()?.timestamp_millis();
    let rate = &record["payload"]["rate_limits"];
    // Other limit IDs may represent independent feature pools, never account quota.
    if rate["limit_id"].as_str().is_some_and(|v| v != "codex") {
        return None;
    }
    let mut result = empty("codex", "ok", "localLog");
    result.updated_at = Some(at);
    result.plan = safe_label(&rate["plan_type"]);
    for id in ["primary", "secondary"] {
        let window = &rate[id];
        let Some(used) = nonnegative(&window["used_percent"]) else {
            continue;
        };
        let minutes = window["window_minutes"].as_u64();
        let label = match minutes {
            Some(300) => "5h".into(),
            Some(10080) => "weekly".into(),
            Some(1440) => "daily".into(),
            Some(n) => format!("{}m", n),
            None => id.into(),
        };
        result.windows.push(QuotaWindow {
            id: id.into(),
            label,
            remaining_percent: Some((100.0 - used).clamp(0.0, 100.0)),
            reset_at: iso(&window["resets_at"]),
            unit: "percent".into(),
            status: "ok".into(),
            ..Default::default()
        });
    }
    if result.windows.is_empty() {
        None
    } else {
        Some((timestamp, result))
    }
}

pub fn get_quota_config(root: &Path) -> Result<QuotaConfig> {
    let path = root.join("native-usage/quota-config.json");
    match File::open(path) {
        Ok(file) => {
            if file.metadata().map_err(|_| "无法读取额度配置")?.len() > 4096 {
                return Err("额度配置超出上限".into());
            }
            serde_json::from_reader(file).map_err(|_| "额度配置格式无效".into())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(QuotaConfig::default()),
        Err(_) => Err("无法读取额度配置".into()),
    }
}
pub fn save_quota_config(root: &Path, config: QuotaConfig) -> Result<QuotaConfig> {
    let guard = ONLINE_BUSY.lock().unwrap_or_else(|p| p.into_inner());
    if *guard {
        return Err("额度刷新正在进行，请稍后保存".into());
    }
    let dir = root.join("native-usage");
    fs::create_dir_all(&dir).map_err(|_| "无法创建额度配置目录")?;
    let mut file = tempfile::NamedTempFile::new_in(&dir).map_err(|_| "无法创建额度配置")?;
    serde_json::to_writer(&mut file, &config).map_err(|_| "无法保存额度配置")?;
    file.flush().map_err(|_| "无法保存额度配置")?;
    file.as_file().sync_all().map_err(|_| "无法同步额度配置")?;
    file.persist(dir.join("quota-config.json"))
        .map_err(|_| "无法替换额度配置")?;
    online_cache()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .retain(|(p, _), _| p != root);
    Ok(config)
}
pub fn set_quota_credential(_root: &Path, provider: &str, token: &str) -> Result<()> {
    if !PROVIDERS.contains(&provider) {
        return Err("该工具未提供在线额度接口".into());
    }
    let guard = ONLINE_BUSY.lock().unwrap_or_else(|p| p.into_inner());
    if *guard {
        return Err("额度刷新正在进行，请稍后保存凭据".into());
    }
    crate::secrets::set(&format!("usage-quota-{provider}"), token.trim())?;
    online_cache()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .retain(|(_, tool), _| tool != provider);
    Ok(())
}

struct BusyGuard;
impl Drop for BusyGuard {
    fn drop(&mut self) {
        *ONLINE_BUSY.lock().unwrap_or_else(|p| p.into_inner()) = false;
    }
}
/// Online requests run only for explicitly enabled providers with an explicitly saved token.
pub async fn refresh_quotas(root: &Path, sources: &[UsageSource]) -> Result<Vec<QuotaSnapshot>> {
    {
        let mut busy = ONLINE_BUSY.lock().unwrap_or_else(|p| p.into_inner());
        if *busy {
            return Ok(read_quotas(root, sources));
        }
        *busy = true;
    }
    let _guard = BusyGuard;
    let config = get_quota_config(root)?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .connect_timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .user_agent("DSC-Quota/1.0")
        .build()
        .map_err(|_| "无法创建额度连接")?;
    for provider in PROVIDERS {
        if !config.enabled(provider) {
            continue;
        }
        let key = (root.to_owned(), provider.to_owned());
        if online_cache()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&key)
            .is_some_and(|v| v.at.elapsed().as_secs() < CACHE_SECONDS)
        {
            continue;
        }
        let snapshot = match crate::secrets::get(&format!("usage-quota-{provider}")) {
            Ok(Some(token)) if !token.trim().is_empty() => {
                fetch_provider(&client, provider, &token).await
            }
            Ok(_) => empty(provider, "needsAuth", "officialApi"),
            Err(_) => empty(provider, "error", "credentialStore"),
        };
        let mut cache = online_cache().lock().unwrap_or_else(|p| p.into_inner());
        if cache.len() >= 24 {
            cache.clear();
        }
        cache.insert(
            key,
            CacheEntry {
                at: Instant::now(),
                value: snapshot,
            },
        );
    }
    Ok(read_quotas(root, sources))
}
async fn fetch_provider(client: &reqwest::Client, provider: &str, token: &str) -> QuotaSnapshot {
    let request = match provider {
        "claude" => client
            .get("https://api.anthropic.com/api/oauth/usage")
            .bearer_auth(token)
            .header("anthropic-beta", "oauth-2025-04-20"),
        "copilot" => client
            .get("https://api.github.com/copilot_internal/user")
            .header("Authorization", format!("token {token}"))
            .header("X-Github-Api-Version", "2025-04-01"),
        "deepseek" => client
            .get("https://api.deepseek.com/user/balance")
            .bearer_auth(token),
        "openrouter" => client
            .get("https://openrouter.ai/api/v1/key")
            .bearer_auth(token),
        "kimi" => client
            .get("https://api.kimi.com/coding/v1/usages")
            .bearer_auth(token),
        _ => return empty(provider, "unsupported", "none"),
    };
    let response = match request.header("Accept", "application/json").send().await {
        Ok(response) => response,
        Err(_) => return empty(provider, "error", "officialApi"),
    };
    if !response.status().is_success() {
        return empty(
            provider,
            match response.status().as_u16() {
                401 | 403 => "needsAuth",
                429 => "rateLimited",
                404 => "unsupported",
                _ => "error",
            },
            "officialApi",
        );
    }
    let body = match bounded_body(response).await {
        Ok(body) => body,
        Err(_) => return empty(provider, "error", "officialApi"),
    };
    let Ok(value) = serde_json::from_slice::<Value>(&body) else {
        return empty(provider, "error", "officialApi");
    };
    let now = Utc::now().to_rfc3339();
    let result = match provider {
        "claude" => parse_claude(&value, &now),
        "copilot" => parse_copilot(&value, &now),
        "deepseek" => parse_deepseek(&value, &now),
        "openrouter" => parse_openrouter(&value, &now),
        "kimi" => parse_kimi(&value, &now),
        _ => empty(provider, "unsupported", "none"),
    };
    age_snapshot(result, Utc::now().timestamp())
}
async fn bounded_body(mut response: reqwest::Response) -> Result<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|n| n > MAX_BODY_BYTES as u64)
    {
        return Err("响应过大".into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "无法读取额度响应")? {
        if body.len() + chunk.len() > MAX_BODY_BYTES {
            return Err("响应过大".into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}
fn parse_claude(value: &Value, at: &str) -> QuotaSnapshot {
    let mut result = empty("claude", "noData", "officialApi");
    for (id, label) in [
        ("five_hour", "5h"),
        ("seven_day", "weekly"),
        ("seven_day_sonnet", "Sonnet weekly"),
        ("seven_day_opus", "Opus weekly"),
    ] {
        let window = &value[id];
        let Some(used) = nonnegative(&window["utilization"]) else {
            continue;
        };
        result.windows.push(QuotaWindow {
            id: id.into(),
            label: label.into(),
            remaining_percent: Some((100.0 - used).clamp(0.0, 100.0)),
            reset_at: iso(&window["resets_at"]),
            unit: "percent".into(),
            status: "ok".into(),
            ..Default::default()
        });
    }
    if !result.windows.is_empty() {
        result.status = "ok".into();
        result.updated_at = Some(at.into());
    }
    result
}
fn parse_copilot(value: &Value, at: &str) -> QuotaSnapshot {
    let mut result = empty("copilot", "noData", "officialApi");
    result.plan = safe_label(&value["copilot_plan"]);
    let reset = iso(&value["quota_reset_date"]);
    for (id, label) in [
        ("premium_interactions", "Premium"),
        ("chat", "Chat"),
        ("completions", "Completions"),
    ] {
        let raw = &value["quota_snapshots"][id];
        let unlimited = raw["unlimited"].as_bool() == Some(true);
        let limit = nonnegative(&raw["entitlement"]);
        let remaining = nonnegative(&raw["remaining"]);
        // 0/0 is an API placeholder, not evidence of exhausted quota.
        if !unlimited && limit == Some(0.0) && remaining == Some(0.0) {
            continue;
        }
        let percent = nonnegative(&raw["percent_remaining"])
            .or_else(|| Some(100.0 * remaining? / limit.filter(|n| *n > 0.0)?));
        if !unlimited && percent.is_none() {
            continue;
        }
        result.windows.push(QuotaWindow {
            id: id.into(),
            label: label.into(),
            remaining_percent: if unlimited {
                None
            } else {
                percent.map(|n| n.clamp(0.0, 100.0))
            },
            reset_at: if unlimited { None } else { reset.clone() },
            unit: "count".into(),
            remaining: if unlimited { None } else { remaining },
            limit: if unlimited { None } else { limit },
            status: if unlimited { "unlimited" } else { "ok" }.into(),
            ..Default::default()
        });
    }
    if result.windows.is_empty() {
        for id in ["chat", "completions"] {
            let limit = nonnegative(&value["monthly_quotas"][id]).filter(|n| *n > 0.0);
            let remaining = nonnegative(&value["limited_user_quotas"][id]);
            if let (Some(limit), Some(remaining)) = (limit, remaining) {
                result.windows.push(QuotaWindow {
                    id: id.into(),
                    label: id.into(),
                    remaining_percent: Some((100.0 * remaining / limit).clamp(0.0, 100.0)),
                    reset_at: reset.clone(),
                    unit: "count".into(),
                    remaining: Some(remaining),
                    limit: Some(limit),
                    status: "ok".into(),
                    ..Default::default()
                });
            }
        }
    }
    if !result.windows.is_empty() {
        result.status = "ok".into();
        result.updated_at = Some(at.into());
    }
    result
}

fn finish(mut result: QuotaSnapshot, at: &str) -> QuotaSnapshot {
    if !result.windows.is_empty() {
        result.status = "ok".into();
        result.updated_at = Some(at.into());
    }
    result
}
fn parse_deepseek(value: &Value, at: &str) -> QuotaSnapshot {
    let mut result = empty("deepseek", "noData", "officialApi");
    if let Some(rows) = value["balance_infos"].as_array() {
        // Preserve separate currencies. Comparing CNY and USD magnitudes or summing
        // them would invent a balance; no exchange rate is inferred here.
        for row in rows.iter().take(8) {
            let Some(currency) = row["currency"]
                .as_str()
                .filter(|s| matches!(*s, "CNY" | "USD"))
            else {
                continue;
            };
            let Some(balance) = number(&row["total_balance"]) else {
                continue;
            };
            result.windows.push(QuotaWindow {
                id: format!("balance-{currency}"),
                label: "Balance".into(),
                unit: "currency".into(),
                currency: Some(currency.into()),
                remaining: Some(balance),
                status: "ok".into(),
                ..Default::default()
            });
        }
    }
    finish(result, at)
}
fn parse_openrouter(value: &Value, at: &str) -> QuotaSnapshot {
    let mut result = empty("openrouter", "noData", "officialApi");
    let data = &value["data"];
    let Some(limit) = nonnegative(&data["limit"]).filter(|n| *n > 0.0) else {
        return result;
    };
    let reset = data["limit_reset"].as_str().unwrap_or("");
    let (field, label) = match reset {
        "daily" => ("usage_daily", "Daily key limit"),
        "weekly" => ("usage_weekly", "Weekly key limit"),
        "monthly" => ("usage_monthly", "Monthly key limit"),
        _ => ("usage", "API key limit"),
    };
    // Server remaining is authoritative. The fallback uses the matching reset
    // period, and needs the BYOK counter when that spend counts toward the cap.
    let remaining = number(&data["limit_remaining"]).or_else(|| {
        let used = nonnegative(&data[field])?;
        let byok = if data["include_byok_in_limit"] == true {
            nonnegative(&data[format!("byok_{field}")])?
        } else {
            0.0
        };
        Some((limit - used - byok).max(0.0))
    });
    if let Some(remaining) = remaining {
        result.windows.push(QuotaWindow {
            id: "keyLimit".into(),
            label: label.into(),
            remaining_percent: Some((100.0 * remaining / limit).clamp(0.0, 100.0)),
            unit: "currency".into(),
            currency: Some("USD".into()),
            remaining: Some(remaining),
            limit: Some(limit),
            status: "ok".into(),
            ..Default::default()
        });
    }
    finish(result, at)
}
fn kimi_detail(detail: &Value, id: &str, label: &str) -> Option<QuotaWindow> {
    let limit = nonnegative(&detail["limit"]).filter(|n| *n > 0.0);
    let used = nonnegative(&detail["used"]);
    let remaining = nonnegative(&detail["remaining"]).or_else(|| Some((limit? - used?).max(0.0)));
    let percent = match (used, limit) {
        (Some(used), Some(limit)) => Some(100.0 - 100.0 * used / limit),
        _ => Some(100.0 * remaining? / limit?),
    }?;
    Some(QuotaWindow {
        id: id.into(),
        label: label.into(),
        remaining_percent: Some(percent.clamp(0.0, 100.0)),
        reset_at: iso(&detail["resetTime"]).or_else(|| iso(&detail["reset_at"])),
        // Kimi's usage/limit are provider quota units, not proven request counts.
        unit: "percent".into(),
        status: "ok".into(),
        ..Default::default()
    })
}
fn parse_kimi(value: &Value, at: &str) -> QuotaSnapshot {
    let mut result = empty("kimi", "noData", "officialApi");
    let data = if value["data"].is_object() {
        &value["data"]
    } else {
        value
    };
    if let Some(window) = kimi_detail(&data["usage"], "weekly", "weekly") {
        result.windows.push(window);
    }
    if let Some(limits) = data["limits"].as_array() {
        for (index, raw) in limits.iter().take(8).enumerate() {
            let duration = number(&raw["window"]["duration"]);
            let unit = raw["window"]["timeUnit"].as_str().unwrap_or("");
            let minutes = duration.and_then(|n| match unit {
                "TIME_UNIT_MINUTE" => Some(n),
                "TIME_UNIT_HOUR" => Some(n * 60.0),
                "TIME_UNIT_DAY" => Some(n * 1440.0),
                _ => None,
            });
            let (id, label) = match minutes {
                Some(n) if n == 300.0 => ("5h".into(), "5h".into()),
                Some(n) if n == 10080.0 => ("weekly".into(), "weekly".into()),
                Some(n) => (format!("limit{index}"), format!("{n}m")),
                None => (format!("limit{index}"), "Usage limit".into()),
            };
            if result.windows.iter().any(|w| w.id == id) {
                continue;
            }
            if let Some(window) = kimi_detail(&raw["detail"], &id, &label) {
                result.windows.push(window);
            }
        }
    }
    // Current Code API ratios are fractions. A value >1 means exhausted, not
    // an already-scaled percentage. The monthly Code pool is part of total.
    for (key, id, label) in [
        ("limit_5h", "5h", "5h"),
        ("limit_month_total", "monthly", "monthly"),
    ] {
        if result.windows.iter().any(|w| w.id == id) {
            continue;
        }
        let raw = &data["usages"][key];
        let Some(ratio) = nonnegative(&raw["used_ratio"]) else {
            continue;
        };
        result.windows.push(QuotaWindow {
            id: id.into(),
            label: label.into(),
            remaining_percent: Some((100.0 - ratio * 100.0).clamp(0.0, 100.0)),
            reset_at: iso(&raw["reset_time"]),
            unit: "percent".into(),
            status: "ok".into(),
            ..Default::default()
        });
    }
    finish(result, at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn record(percent: f64, minutes: u64) -> Value {
        json!({"type":"event_msg","timestamp":"2026-12-06T04:21:02.477Z","payload":{"type":"token_count","rate_limits":{
            "primary":{"used_percent":percent,"window_minutes":minutes,"resets_at":1797074596},"plan_type":"pro"}}})
    }
    #[test]
    fn codex_primary_can_be_weekly_and_zero_remaining_is_real() {
        let (_, value) = parse_codex_record(&record(24.0, 10080)).unwrap();
        assert_eq!(value.windows[0].label, "weekly");
        assert_eq!(value.windows[0].remaining_percent, Some(76.0));
        assert_eq!(
            parse_codex_record(&record(100.0, 300)).unwrap().1.windows[0].remaining_percent,
            Some(0.0)
        );
    }
    #[test]
    fn missing_and_other_feature_quota_are_not_zero() {
        let mut value = record(0.0, 300);
        value["payload"]["rate_limits"]["primary"]["used_percent"] = Value::Null;
        assert!(parse_codex_record(&value).is_none());
        value = record(0.0, 300);
        value["payload"]["rate_limits"]["limit_id"] = json!("other_feature");
        assert!(parse_codex_record(&value).is_none());
    }
    #[test]
    fn bounded_tail_ignores_partial_lines_and_conversation_injection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rollout.jsonl");
        let mut file = File::create(&path).unwrap();
        file.write_all(&vec![b'x'; TAIL_BYTES as usize + 10])
            .unwrap();
        writeln!(file).unwrap();
        writeln!(file, "{}", record(24.0, 10080)).unwrap();
        let mut injection = record(99.0, 300);
        injection["type"] = json!("response_item");
        injection["timestamp"] = json!("2026-12-07T00:00:00Z");
        writeln!(file, "{injection}").unwrap();
        file.write_all(b"{\"type\":\"event_msg\"").unwrap();
        let (_, value) = read_codex_tail(&path).unwrap().unwrap();
        assert_eq!(value.windows[0].remaining_percent, Some(76.0));
    }
    #[test]
    fn claude_utilization_is_used_percent() {
        let result = parse_claude(
            &json!({"five_hour":{"utilization":31,"resets_at":"2026-12-10T00:00:00Z"},"seven_day":null}),
            "2026-12-06T00:00:00Z",
        );
        assert_eq!(result.windows.len(), 1);
        assert_eq!(result.windows[0].remaining_percent, Some(69.0));
        assert_eq!(
            parse_claude(&json!({}), "2026-12-06T00:00:00Z").status,
            "noData"
        );
    }
    #[test]
    fn copilot_missing_placeholder_and_unlimited_are_distinct() {
        assert_eq!(
            parse_copilot(
                &json!({"quota_snapshots":{"chat":{"entitlement":0,"remaining":0}}}),
                "now"
            )
            .status,
            "noData"
        );
        let value = parse_copilot(
            &json!({"quota_snapshots":{"premium_interactions":{"entitlement":300,"remaining":240},"chat":{"unlimited":true}},"quota_reset_date":"2026-12-31"}),
            "now",
        );
        assert_eq!(value.windows[0].remaining_percent, Some(80.0));
        assert_eq!(value.windows[1].status, "unlimited");
        assert_eq!(value.windows[1].remaining_percent, None);
        assert_eq!(
            value.windows[0].reset_at.as_deref(),
            Some("2026-12-31T00:00:00+00:00")
        );
    }
    #[test]
    fn expired_windows_are_stale_without_inventing_reset_balance() {
        let (_, value) = parse_codex_record(&record(24.0, 10080)).unwrap();
        let value = age_snapshot(value, 1797074597);
        assert_eq!(value.status, "stale");
        assert_eq!(value.windows[0].status, "stale");
        assert_eq!(value.windows[0].remaining_percent, Some(76.0));
    }
    #[test]
    fn config_rejects_urls_and_secrets_and_defaults_off() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            get_quota_config(dir.path()).unwrap(),
            QuotaConfig::default()
        );
        assert!(serde_json::from_value::<QuotaConfig>(
            json!({"url":"https://example.com","token":"private"})
        )
        .is_err());
    }
    #[test]
    fn deepseek_preserves_currency_and_does_not_invent_percentage() {
        let value = parse_deepseek(
            &json!({"balance_infos":[
                {"currency":"CNY","total_balance":"110.00","topped_up_balance":"100.00"},
                {"currency":"USD","total_balance":"0.00"}
            ]}),
            "2026-12-06T00:00:00Z",
        );
        assert_eq!(value.windows.len(), 2);
        assert_eq!(value.windows[0].remaining, Some(110.0));
        assert_eq!(value.windows[0].currency.as_deref(), Some("CNY"));
        assert_eq!(value.windows[0].remaining_percent, None);
        assert_eq!(value.windows[1].remaining, Some(0.0));
        assert!(value.windows[0].limit.is_none());
    }
    #[test]
    fn openrouter_uses_period_and_byok_and_server_remaining() {
        let mut data = json!({"data":{"limit":100,"usage":9999,"usage_weekly":20,"limit_reset":"weekly","include_byok_in_limit":true}});
        assert_eq!(parse_openrouter(&data, "now").status, "noData");
        data["data"]["byok_usage_weekly"] = json!(5);
        assert_eq!(
            parse_openrouter(&data, "now").windows[0].remaining,
            Some(75.0)
        );
        data["data"]["limit_remaining"] = json!(70);
        assert_eq!(
            parse_openrouter(&data, "now").windows[0].remaining,
            Some(70.0)
        );
        assert_eq!(
            parse_openrouter(&json!({"data":{"limit":null,"usage":123}}), "now").status,
            "noData"
        );
    }
    #[test]
    fn kimi_ratios_over_one_are_exhausted_and_code_subset_is_not_duplicate() {
        let value = parse_kimi(
            &json!({"usages":{
                "limit_5h":{"used_ratio":1.02},"limit_month_total":{"used_ratio":0.25},"limit_month_code":{"used_ratio":0.1}
            }}),
            "now",
        );
        assert_eq!(value.windows.len(), 2);
        assert_eq!(value.windows[0].remaining_percent, Some(0.0));
        assert_eq!(value.windows[1].remaining_percent, Some(75.0));
        let old = parse_kimi(
            &json!({"usage":{"used":20,"limit":100},"limits":[
                {"detail":{"used":50,"limit":100},"window":{"duration":300,"timeUnit":"TIME_UNIT_MINUTE"}}
            ]}),
            "now",
        );
        assert_eq!(old.windows[0].label, "weekly");
        assert_eq!(old.windows[0].remaining_percent, Some(80.0));
        assert_eq!(old.windows[1].label, "5h");
        assert_eq!(old.windows[1].remaining_percent, Some(50.0));
    }
    #[test]
    fn candidates_ignore_auth_files_and_read_no_more_than_recent_file_budget() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("auth.json"), "not read").unwrap();
        for index in 0..40 {
            fs::write(dir.path().join(format!("rollout-{index}.jsonl")), "").unwrap();
        }
        let paths = candidates(dir.path()).unwrap();
        assert_eq!(paths.len(), MAX_FILES);
        assert!(paths.iter().all(|(_, p)| p.extension().unwrap() == "jsonl"));
    }
    /// Explicit opt-in diagnostic; emits only the same quota metadata as summary.
    #[test]
    #[ignore = "requires DSC_QUOTA_PROBE_PATH pointing to an authorized Codex log source"]
    fn authorized_codex_log_probe() {
        let path =
            std::env::var_os("DSC_QUOTA_PROBE_PATH").expect("explicit authorized path required");
        let value = scan_codex(Path::new(&path));
        assert!(
            !value.windows.is_empty(),
            "no quota metadata in bounded scan"
        );
        println!("{}", serde_json::to_string(&value).unwrap());
    }
}
