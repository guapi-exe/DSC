//! Direct local usage accounting. No CC Switch runtime, credentials or network access.
mod adapters;
mod archive;
mod hermes;
mod parser;
pub mod quotas;
mod scan;
pub(crate) mod tasks;
mod types;
use crate::model::{
    UsageActivityYear, UsageDay, UsageHistory, UsageModel, UsageRate, UsageSeries, UsageSplit,
    UsageSummary, UsageTool, UsageWindow,
};
use chrono::{Datelike, Duration, NaiveDate, Utc};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    fs,
    io::{BufReader, BufWriter, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};
use types::Event;
pub use types::{
    ProviderUsage, SourceKind, SourceStatus, UsageBucket, UsageConfig, UsageFilter, UsageQuery,
    UsageSource, UsageTotals, UsageWorkspace,
};
static MUTATION: Mutex<()> = Mutex::new(());
#[cfg(test)]
static TEST_LOCK: Mutex<()> = Mutex::new(());
#[derive(Clone, Default, Serialize, Deserialize)]
struct Index {
    sources: BTreeMap<String, scan::SourceCache>,
    collected_at: Option<String>,
}
struct Snapshot {
    config: UsageConfig,
    index: Index,
}
static SNAPSHOTS: OnceLock<Mutex<VecDeque<(PathBuf, Arc<Snapshot>)>>> = OnceLock::new();
fn snapshots() -> &'static Mutex<VecDeque<(PathBuf, Arc<Snapshot>)>> {
    SNAPSHOTS.get_or_init(|| Mutex::new(VecDeque::new()))
}
fn publish(root: &Path, c: UsageConfig, i: Index) -> Arc<Snapshot> {
    let next = Arc::new(Snapshot {
        config: c,
        index: i,
    });
    let mut cache = snapshots().lock().unwrap_or_else(|p| p.into_inner());
    cache.retain(|(p, _)| p != root);
    cache.push_back((root.to_owned(), next.clone()));
    while cache.len() > 2 {
        cache.pop_front();
    }
    next
}
fn snapshot(root: &Path) -> Result<Arc<Snapshot>> {
    if let Some(s) = snapshots()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .find(|(p, _)| p == root)
        .map(|(_, s)| s.clone())
    {
        return Ok(s);
    }
    let c = config(root)?;
    let i = read(&directory(root).join("index.json"))?.unwrap_or_default();
    let mut cache = snapshots().lock().unwrap_or_else(|p| p.into_inner());
    if let Some((_, s)) = cache.iter().find(|(p, _)| p == root) {
        return Ok(s.clone());
    }
    let s = Arc::new(Snapshot {
        config: c,
        index: i,
    });
    cache.push_back((root.to_owned(), s.clone()));
    while cache.len() > 2 {
        cache.pop_front();
    }
    Ok(s)
}
type Result<T> = std::result::Result<T, String>;
fn directory(root: &Path) -> PathBuf {
    root.join("native-usage")
}
fn read<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match fs::metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("无法读取本机用量缓存".into()),
        Ok(m) => {
            if m.len() > 64 * 1024 * 1024 {
                return Err("本机用量缓存超过安全上限".into());
            }
            let file = fs::File::open(path).map_err(|_| "无法打开本机用量缓存")?;
            serde_json::from_reader(BufReader::with_capacity(64 * 1024, file))
                .map(Some)
                .map_err(|_| "本机用量缓存格式无效；原文件未修改".into())
        }
    }
}
fn write<T: Serialize>(path: &Path, data: &T) -> Result<()> {
    let parent = path.parent().ok_or("缓存路径无效")?;
    fs::create_dir_all(parent).map_err(|_| "无法创建用量缓存目录")?;
    let mut temp =
        tempfile::NamedTempFile::new_in(parent).map_err(|_| "无法创建用量缓存临时文件")?;
    {
        let mut writer = BufWriter::with_capacity(64 * 1024, &mut temp);
        serde_json::to_writer(&mut writer, data).map_err(|_| "无法序列化用量缓存")?;
        writer.flush().map_err(|_| "无法写入用量缓存")?;
    }
    if temp
        .as_file()
        .metadata()
        .map_err(|_| "无法读取缓存大小")?
        .len()
        > 64 * 1024 * 1024
    {
        return Err("本机用量缓存超过 64 MiB 安全上限；原缓存未修改".into());
    }
    temp.as_file().sync_all().map_err(|_| "无法同步用量缓存")?;
    temp.persist(path).map_err(|_| "无法替换用量缓存")?;
    Ok(())
}
// Only absolute overrides are valid. A GUI launcher can have an unrelated
// working directory and may not export HOME; dirs also checks the OS account.
fn source_root(override_dir: Option<std::ffi::OsString>, fallback: PathBuf) -> PathBuf {
    override_dir
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or(fallback)
}
fn candidate_path(path: &Path) -> String {
    if path.is_absolute() {
        path.to_str().unwrap_or_default().into()
    } else {
        String::new()
    }
}
fn defaults() -> UsageConfig {
    let home = dirs::home_dir().unwrap_or_default();
    let codex = source_root(std::env::var_os("CODEX_HOME"), home.join(".codex"));
    let claude = source_root(std::env::var_os("CLAUDE_CONFIG_DIR"), home.join(".claude"));
    let data = source_root(std::env::var_os("XDG_DATA_HOME"), home.join(".local/share"));
    let candidates = [
        (SourceKind::Codex, codex.join("sessions")),
        (SourceKind::Claude, claude.join("projects")),
        (SourceKind::Gemini, home.join(".gemini/tmp")),
        (SourceKind::Opencode, data.join("opencode/opencode.db")),
        (SourceKind::Pi, home.join(".pi/agent/sessions")),
    ];
    let testing = std::env::var("T113_DESK_TEST_MODE").as_deref() == Ok("1");
    UsageConfig {
        sources: candidates
            .into_iter()
            .map(|(kind, file)| {
                let path = candidate_path(&file);
                UsageSource {
                    id: kind.name().into(),
                    enabled: !testing && !path.is_empty() && file.exists(),
                    kind,
                    path,
                }
            })
            .collect(),
        time_zone: "Asia/Tokyo".into(),
        lookback_days: 30,
    }
}
fn config(root: &Path) -> Result<UsageConfig> {
    let mut config: UsageConfig =
        read(&directory(root).join("config.json"))?.unwrap_or_else(defaults);
    // New adapters appear as disabled candidates; never rewrite an existing
    // user's paths or enable a newly supported tool on their behalf.
    for source in additional_sources() {
        if config.sources.len() < 24
            && !config
                .sources
                .iter()
                .any(|s| s.kind == source.kind || s.id == source.id)
        {
            config.sources.push(source);
        }
    }
    Ok(config)
}
fn additional_sources() -> Vec<UsageSource> {
    let home = dirs::home_dir().unwrap_or_default();
    // RoamingAppData, Library/Application Support, or $XDG_CONFIG_HOME.
    let code = dirs::config_dir()
        .unwrap_or_default()
        .join("Code/User/globalStorage");
    [
        (SourceKind::Openclaw, home.join(".openclaw/agents")),
        (SourceKind::Omp, home.join(".omp/agent/sessions")),
        (SourceKind::Qwen, home.join(".qwen/projects")),
        (SourceKind::Kimi, home.join(".kimi/sessions")),
        (SourceKind::Cline, code.join("saoudrizwan.claude-dev/tasks")),
        (
            SourceKind::Roo,
            code.join("rooveterinaryinc.roo-cline/tasks"),
        ),
        (SourceKind::Hermes, home.join(".hermes/state.db")),
        (SourceKind::Copilot, home.join(".copilot/session-state")),
    ]
    .into_iter()
    .map(|(kind, path)| UsageSource {
        id: kind.name().into(),
        kind,
        enabled: false,
        path: candidate_path(&path),
    })
    .collect()
}
pub fn configured_sources(root: &Path) -> Result<Vec<UsageSource>> {
    Ok(config(root)?.sources)
}
fn fingerprint(s: &UsageSource) -> String {
    parser::hash(format!("{}:{}", s.kind.name(), s.path))
}
fn validate(c: &UsageConfig) -> Result<()> {
    if !(7..=365).contains(&c.lookback_days) {
        return Err("统计窗口应为 7～365 天".into());
    }
    c.time_zone
        .parse::<chrono_tz::Tz>()
        .map_err(|_| "统计时区无效")?;
    if c.sources.len() > 24 {
        return Err("最多配置 24 个本地用量来源".into());
    }
    let mut ids = HashSet::new();
    let mut paths = HashSet::new();
    for s in &c.sources {
        if s.id.is_empty()
            || s.id.len() > 64
            || !s
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            || !ids.insert(&s.id)
        {
            return Err("来源 ID 无效或重复".into());
        }
        if s.path.len() > 4096
            || s.path.contains('\0')
            || (!s.path.is_empty() && !Path::new(&s.path).is_absolute())
        {
            return Err("来源路径需为本机绝对路径".into());
        }
        if !s.path.is_empty() && Path::new(&s.path).parent().is_none() {
            return Err("不能将整个磁盘或共享根目录作为会话来源".into());
        }
        if s.enabled && s.path.is_empty() {
            return Err("启用的来源必须配置路径".into());
        }
        let key = if cfg!(target_os = "linux") {
            s.path.clone()
        } else {
            s.path.to_ascii_lowercase()
        };
        if s.enabled && !paths.insert((s.kind.name(), key)) {
            return Err("同一工具路径不能重复启用".into());
        }
    }
    Ok(())
}
pub fn get_usage_workspace(root: &Path) -> Result<UsageWorkspace> {
    let s = snapshot(root)?;
    workspace(s.config.clone(), &s.index)
}
pub fn save_usage_config(root: &Path, c: UsageConfig) -> Result<UsageWorkspace> {
    let _guard = MUTATION
        .try_lock()
        .map_err(|_| "用量刷新正在进行，请稍后保存")?;
    validate(&c)?;
    let old = snapshot(root)?;
    write(&directory(root).join("config.json"), &c)?;
    let s = publish(root, c, old.index.clone());
    workspace(s.config.clone(), &s.index)
}
pub fn refresh_native_usage(root: &Path) -> Result<UsageWorkspace> {
    let s = refresh_index(root, true)?;
    workspace(s.config.clone(), &s.index)
}
// The visible rate tile only needs recent deltas. Reuse the incremental cursors;
// leave disk checkpoints, full history and network quotas on their usual cadence.
pub fn visible_rate(root: &Path) -> Result<Option<UsageRate>> {
    let prior = snapshot(root)?;
    let fresh = prior.index.collected_at.as_deref()
        .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
        .is_some_and(|t| (0..12).contains(&(Utc::now().timestamp()-t.timestamp())));
    let s = if fresh { prior } else { refresh_index(root, false)? };
    if incomplete(&status(&s.config,&s.index)) { return Ok(None); }
    let rows = events(&s.config,&s.index);
    Ok(rate_at(s.index.collected_at.as_deref(),Utc::now(),rows.values().map(|(e,_)| *e)))
}
fn refresh_index(root: &Path, persist: bool) -> Result<Arc<Snapshot>> {
    let _guard = MUTATION.try_lock().map_err(|_| "用量刷新正在进行")?;
    let old = snapshot(root)?;
    let c = old.config.clone();
    validate(&c)?;
    let mut i = old.index.clone();
    let cutoff = (Utc::now() - Duration::days(366)).timestamp_millis();
    i.sources
        .retain(|id, _| c.sources.iter().any(|s| &s.id == id));
    for source in &c.sources {
        let cache = i.sources.entry(source.id.clone()).or_default();
        let fp = fingerprint(source);
        if cache.fingerprint != fp {
            *cache = scan::SourceCache::default();
            cache.fingerprint = fp;
        }
        cache.status.id = source.id.clone();
        if !source.enabled {
            cache.status.status = "disabled".into();
            continue;
        }
        if let Err(error) = scan::refresh(source, cache, cutoff) {
            cache.status.status = if cache.files.values().any(|f| f.rows().next().is_some()) {
                "stale"
            } else {
                "error"
            }
            .into();
            cache.status.warning = Some(error);
            cache.status.last_scan_at = Some(Utc::now().to_rfc3339());
        }
    }
    i.collected_at = Some(Utc::now().to_rfc3339());
    if persist {
        write(&directory(root).join("config.json"), &c)?;
        write(&directory(root).join("index.json"), &i)?;
    }
    Ok(publish(root, c, i))
}
// Only run extra slices for logs that can actually advance. An unfinished
// final line, a disabled source or an empty directory must not cause a loop.
pub fn catchup_pending(root: &Path) -> bool {
    let Ok(s) = snapshot(root) else { return false };
    s.config
        .sources
        .iter()
        .filter(|src| src.enabled && src.kind == SourceKind::Codex)
        .any(|src| {
            s.index.sources.get(&src.id).is_some_and(|c| {
                !c.history_complete
                    && c.files.values().any(|f| {
                        f.history_version < scan::CODEX_VERSION
                            || f.length.saturating_sub(f.offset) > 1024 * 1024
                    })
                    && (c.files.values().all(|f|f.pending_keys.is_empty()) || c.files.values().map(|f| f.events.len()).sum::<usize>() < scan::MAX_EVENTS)
            })
        })
}
fn incomplete(s: &[SourceStatus]) -> bool {
    // An installed tool with an empty session directory provides no events.
    // Preserve noData on its row but do not hide live rates of ready sources.
    !s.iter().any(|v| v.status == "ready")
        || s.iter().any(|v| {
            v.status == "stale"
                || v.status == "error"
                || (v.status == "noData" && v.files_scanned > 0)
        })
}
fn status(c: &UsageConfig, i: &Index) -> Vec<SourceStatus> {
    c.sources
        .iter()
        .map(|s| {
            if !s.enabled {
                SourceStatus {
                    id: s.id.clone(),
                    status: "disabled".into(),
                    ..Default::default()
                }
            } else if let Some(cache) = i
                .sources
                .get(&s.id)
                .filter(|x| x.fingerprint == fingerprint(s))
            {
                let mut status = cache.status.clone();
                if !cache.history_complete {
                    status.status = "stale".into();
                    if status.warning.is_none() {
                        status.warning = Some("一年历史尚未完整回填；已有统计已保留".into());
                    }
                }
                let old = status
                    .last_scan_at
                    .as_ref()
                    .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                    .is_none_or(|t| Utc::now().signed_duration_since(t).num_minutes() > 10);
                if status.status == "ready" && old {
                    status.status = "stale".into();
                    status.warning = Some("缓存超过 10 分钟未刷新".into());
                }
                status
            } else {
                SourceStatus {
                    id: s.id.clone(),
                    status: "stale".into(),
                    warning: Some("来源尚未扫描".into()),
                    ..Default::default()
                }
            }
        })
        .collect()
}
fn events<'a>(c: &UsageConfig, i: &'a Index) -> BTreeMap<&'a str, (&'a Event, &'static str)> {
    let mut all: BTreeMap<&str, (&Event, &'static str)> = BTreeMap::new();
    for s in &c.sources {
        if !s.enabled {
            continue;
        }
        if let Some(cache) = i
            .sources
            .get(&s.id)
            .filter(|x| x.fingerprint == fingerprint(s))
        {
            for file in cache.files.values() {
                for event in file.rows() {
                    let replace = all
                        .get(event.key.as_str())
                        .map(|(old, _)| {
                            (event.session_aggregate
                                && old.session_aggregate
                                && event.observed_at.unwrap_or(event.timestamp)
                                    >= old.observed_at.unwrap_or(old.timestamp))
                                || (!event.session_aggregate
                                    && (event.final_record && !old.final_record
                                        || (event.final_record == old.final_record
                                            && event.tokens.total() >= old.tokens.total())))
                        })
                        .unwrap_or(true);
                    if replace {
                        all.insert(event.key.as_str(), (event, s.kind.name()));
                    }
                }
            }
        }
    }
    all
}
fn analysis(c: &UsageConfig, i: &Index, filter: UsageFilter) -> Result<UsageQuery> {
    let tz = c
        .time_zone
        .parse::<chrono_tz::Tz>()
        .map_err(|_| "统计时区无效")?;
    let today = crate::zones::local(Utc::now(), tz).date_naive();
    let date = |s: &Option<String>, fallback: NaiveDate| -> Result<NaiveDate> {
        match s {
            Some(v) => {
                NaiveDate::parse_from_str(v, "%Y-%m-%d").map_err(|_| "日期需为 YYYY-MM-DD".into())
            }
            None => Ok(fallback),
        }
    };
    let from = date(
        &filter.from,
        today - Duration::days(c.lookback_days as i64 - 1),
    )?;
    let to = date(&filter.to, today)?;
    if to < from || (to - from).num_days() > 364 || from < today - Duration::days(364) || to > today
    {
        return Err("日期范围需位于最近 365 天内，且开始不晚于结束".into());
    }
    if !["day", "hour"].contains(&filter.granularity.as_str())
        || filter.providers.len() > 128
        || filter.models.len() > 256
        || filter.tools.len() > 16
    {
        return Err("统计筛选无效".into());
    }
    let states = status(c, i);
    let freshness = if !c.sources.iter().any(|s| s.enabled) {
        "unconfigured"
    } else if incomplete(&states) {
        "cached"
    } else {
        "current"
    };
    let mut warnings = vec![
        "本地日志统计，不是账户余额、订阅剩余额度或服务商账单。未核定价格，费用显示未知。".into(),
    ];
    warnings.extend(accounting_notices(c));
    for s in &states {
        if let Some(w) = &s.warning {
            warnings.push(format!("{}：{w}", s.id));
        }
    }
    let mut totals = UsageTotals::default();
    let mut series: BTreeMap<String, UsageTotals> = BTreeMap::new();
    let mut models: BTreeMap<(String, String, String), UsageTotals> = BTreeMap::new();
    let mut providers: BTreeMap<String, UsageTotals> = BTreeMap::new();
    let mut tools: BTreeMap<String, UsageTotals> = BTreeMap::new();
    let mut latest = None;
    for (event, tool) in events(c, i).values() {
        let Some(dt) = chrono::DateTime::from_timestamp_millis(event.timestamp) else {
            continue;
        };
        let local = crate::zones::local(dt, tz);
        if local.date_naive() < from
            || local.date_naive() > to
            || (!filter.providers.is_empty() && !filter.providers.contains(&event.provider))
            || (!filter.models.is_empty() && !filter.models.contains(&event.model))
            || (!filter.tools.is_empty()
                && !filter.tools.iter().any(|value| value.as_str() == *tool))
        {
            continue;
        }
        latest = Some(
            latest
                .map(|x: i64| x.max(event.timestamp))
                .unwrap_or(event.timestamp),
        );
        totals.add_event(event);
        let at = if filter.granularity == "hour" {
            local.format("%Y-%m-%dT%H:00:00%:z").to_string()
        } else {
            local.format("%Y-%m-%d").to_string()
        };
        series.entry(at).or_default().add_event(event);
        models
            .entry((
                tool.to_string(),
                event.provider.clone(),
                event.model.clone(),
            ))
            .or_default()
            .add_event(event);
        tools.entry(tool.to_string()).or_default().add_event(event);
        providers
            .entry(event.provider.clone())
            .or_default()
            .add_event(event);
    }
    Ok(UsageQuery {
        filter,
        time_zone: c.time_zone.clone(),
        collected_at: i.collected_at.clone(),
        source_last_event_at: latest
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|t| t.to_rfc3339()),
        freshness: freshness.into(),
        totals,
        series: series
            .into_iter()
            .map(|(at, totals)| UsageBucket { at, totals })
            .collect(),
        by_model: models
            .into_iter()
            .map(|((tool, provider, model), totals)| ProviderUsage {
                tool: Some(tool),
                provider,
                model,
                totals,
            })
            .collect(),
        by_provider: providers
            .into_iter()
            .map(|(provider, totals)| ProviderUsage {
                tool: None,
                provider,
                model: String::new(),
                totals,
            })
            .collect(),
        by_tool: tools
            .into_iter()
            .map(|(tool, totals)| ProviderUsage {
                tool: Some(tool),
                provider: String::new(),
                model: String::new(),
                totals,
            })
            .collect(),
        warnings,
    })
}
pub fn query_usage(root: &Path, filter: UsageFilter) -> Result<UsageQuery> {
    let s = snapshot(root)?;
    analysis(&s.config, &s.index, filter)
}
fn token_split(t: &UsageTotals) -> UsageSplit {
    UsageSplit {
        input_tokens: t.input_tokens,
        output_tokens: t.output_tokens,
        cache_read_tokens: t.cache_read_tokens,
        cache_write_tokens: t.cache_write_tokens,
    }
}
fn accounting_notices(config: &UsageConfig) -> Vec<String> {
    let mut notes = Vec::new();
    if config
        .sources
        .iter()
        .any(|s| s.enabled && matches!(s.kind, SourceKind::Hermes | SourceKind::Copilot))
    {
        notes.push("Hermes/Copilot 为持久化会话累计快照：按会话或模型首次计量时间归属日期，不是逐调用时间线；已知 API 请求数单独累计，不计入实时速率。".into());
    }
    if config
        .sources
        .iter()
        .any(|s| s.enabled && matches!(s.kind, SourceKind::Cline | SourceKind::Roo))
    {
        notes.push("Cline/Roo 仅统计 ui_messages 中请求计量记录；缺失模型显示 unknown，删除/压缩后的聚合摘要及父任务转存子任务用量不重复计入。".into());
    }
    if config
        .sources
        .iter()
        .any(|s| s.enabled && s.kind == SourceKind::Openclaw)
    {
        notes.push("OpenClaw 当前读取 sessions 下未压缩 JSONL；新版本 SQLite 热记录和压缩归档尚未接入，代理调用与原始 CLI 同时统计可能存在跨工具重叠。".into());
    }
    notes
}
fn days(q: &UsageQuery) -> Vec<UsageDay> {
    q.series
        .iter()
        .map(|r| UsageDay {
            date: r.at.clone(),
            requests: r.totals.requests,
            total_tokens: r.totals.total_tokens,
            cost_usd: r.totals.cost_usd.clone(),
            split: Some(token_split(&r.totals)),
        })
        .collect()
}
fn models(q: &UsageQuery) -> Vec<UsageModel> {
    let mut map: BTreeMap<String, UsageTotals> = BTreeMap::new();
    for r in &q.by_model {
        let t = map.entry(r.model.clone()).or_default();
        let v = &r.totals;
        t.requests = t.requests.saturating_add(v.requests);
        t.input_tokens = t.input_tokens.saturating_add(v.input_tokens);
        t.output_tokens = t.output_tokens.saturating_add(v.output_tokens);
        t.cache_read_tokens = t.cache_read_tokens.saturating_add(v.cache_read_tokens);
        t.cache_write_tokens = t.cache_write_tokens.saturating_add(v.cache_write_tokens);
        t.total_tokens = t.total_tokens.saturating_add(v.total_tokens);
    }
    let mut rows: Vec<_> = map
        .into_iter()
        .map(|(model, t)| UsageModel {
            model,
            requests: t.requests,
            total_tokens: t.total_tokens,
            cost_usd: t.cost_usd.clone(),
            split: Some(token_split(&t)),
        })
        .collect();
    rows.sort_by(|a, b| {
        b.total_tokens
            .cmp(&a.total_tokens)
            .then(a.model.cmp(&b.model))
    });
    rows
}
fn tools(q: &UsageQuery) -> Vec<UsageTool> {
    let mut rows: Vec<_> = q
        .by_tool
        .iter()
        .map(|r| UsageTool {
            tool: r.tool.clone().unwrap_or_else(|| "unknown".into()),
            requests: r.totals.requests,
            total_tokens: r.totals.total_tokens,
            split: token_split(&r.totals),
        })
        .collect();
    rows.sort_by(|a, b| {
        b.total_tokens
            .cmp(&a.total_tokens)
            .then(a.tool.cmp(&b.tool))
    });
    rows
}
#[derive(Default)]
struct DailyTotals {
    totals: UsageTotals,
    models: BTreeMap<(String, String, String), UsageTotals>,
    tools: BTreeMap<String, UsageTotals>,
    latest: Option<i64>,
}
fn merge_totals(to: &mut UsageTotals, from: &UsageTotals) {
    to.requests = to.requests.saturating_add(from.requests);
    to.input_tokens = to.input_tokens.saturating_add(from.input_tokens);
    to.output_tokens = to.output_tokens.saturating_add(from.output_tokens);
    to.cache_read_tokens = to.cache_read_tokens.saturating_add(from.cache_read_tokens);
    to.cache_write_tokens = to
        .cache_write_tokens
        .saturating_add(from.cache_write_tokens);
    to.total_tokens = to.total_tokens.saturating_add(from.total_tokens);
}
fn range_query(
    c: &UsageConfig,
    i: &Index,
    daily: &BTreeMap<NaiveDate, DailyTotals>,
    from: NaiveDate,
    to: NaiveDate,
    freshness: &str,
) -> UsageQuery {
    let mut totals = UsageTotals::default();
    let mut series = Vec::new();
    let mut model_totals = BTreeMap::<(String, String, String), UsageTotals>::new();
    let mut tool_totals = BTreeMap::<String, UsageTotals>::new();
    let mut latest = None;
    for (date, day) in daily.range(from..=to) {
        merge_totals(&mut totals, &day.totals);
        series.push(UsageBucket {
            at: date.to_string(),
            totals: day.totals.clone(),
        });
        for (key, value) in &day.models {
            merge_totals(model_totals.entry(key.clone()).or_default(), value);
        }
        for (key, value) in &day.tools {
            merge_totals(tool_totals.entry(key.clone()).or_default(), value);
        }
        latest = latest.max(day.latest);
    }
    let mut provider_totals = BTreeMap::<String, UsageTotals>::new();
    for ((_, provider, _), value) in &model_totals {
        merge_totals(provider_totals.entry(provider.clone()).or_default(), value);
    }
    UsageQuery {
        filter: UsageFilter {
            from: Some(from.to_string()),
            to: Some(to.to_string()),
            granularity: "day".into(),
            ..Default::default()
        },
        time_zone: c.time_zone.clone(),
        collected_at: i.collected_at.clone(),
        source_last_event_at: latest
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|d| d.to_rfc3339()),
        freshness: freshness.into(),
        totals,
        series,
        by_model: model_totals
            .into_iter()
            .map(|((tool, provider, model), totals)| ProviderUsage {
                tool: Some(tool),
                provider,
                model,
                totals,
            })
            .collect(),
        by_tool: tool_totals
            .into_iter()
            .map(|(tool, totals)| ProviderUsage {
                tool: Some(tool),
                totals,
                ..Default::default()
            })
            .collect(),
        by_provider: provider_totals
            .into_iter()
            .map(|(provider, totals)| ProviderUsage {
                provider,
                totals,
                ..Default::default()
            })
            .collect(),
        warnings: Vec::new(),
    }
}
fn trend_series(
    daily: &BTreeMap<NaiveDate, DailyTotals>,
    from: NaiveDate,
    to: NaiveDate,
    complete: bool,
    by_tool: bool,
) -> Vec<UsageSeries> {
    let len = (to - from).num_days() as usize + 1;
    let mut groups = BTreeMap::<String, Vec<Option<u64>>>::new();
    for (date, day) in daily.range(from..=to) {
        let index = (*date - from).num_days() as usize;
        let mut add = |key: &str, count: u64| {
            let row = groups
                .entry(key.to_owned())
                .or_insert_with(|| vec![if complete { Some(0) } else { None }; len]);
            row[index] = Some(row[index].unwrap_or(0).saturating_add(count));
        };
        if by_tool {
            for (tool, value) in &day.tools {
                add(tool, value.total_tokens);
            }
        } else {
            for ((_, _, model), value) in &day.models {
                add(model, value.total_tokens);
            }
        }
    }
    let mut rows: Vec<_> = groups
        .into_iter()
        .map(|(key, values)| UsageSeries {
            label: key.clone(),
            key,
            values,
        })
        .collect();
    rows.sort_by(|a, b| {
        b.values
            .iter()
            .flatten()
            .sum::<u64>()
            .cmp(&a.values.iter().flatten().sum::<u64>())
            .then(a.key.cmp(&b.key))
    });
    // Dense per-model arrays are capped for the device's 4 MiB Lua heap.
    if rows.len() > 6 {
        let mut other = UsageSeries {
            key: "__other__".into(),
            label: "其他".into(),
            values: vec![if complete { Some(0) } else { None }; len],
        };
        for row in rows.drain(5..) {
            for (target, value) in other.values.iter_mut().zip(row.values) {
                if let Some(value) = value {
                    *target = Some(target.unwrap_or(0).saturating_add(value));
                }
            }
        }
        rows.push(other);
    }
    rows
}
fn activity_year(
    daily: &BTreeMap<NaiveDate, DailyTotals>,
    today: NaiveDate,
    complete: bool,
    coverage: &str,
) -> UsageActivityYear {
    let from = NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap();
    let to = NaiveDate::from_ymd_opt(today.year(), 12, 31).unwrap();
    let values = (0..=(to - from).num_days())
        .map(|offset| {
            let date = from + Duration::days(offset);
            if date > today {
                None
            } else {
                daily
                    .get(&date)
                    .map(|day| day.totals.total_tokens)
                    .or(if complete { Some(0) } else { None })
            }
        })
        .collect();
    UsageActivityYear {
        year: today.year(),
        from: from.to_string(),
        to: to.to_string(),
        values,
        coverage: coverage.into(),
    }
}
// All clients age the same one-second buckets, independent of page-open time.
fn rate_at<'a>(collected: Option<&str>, now: chrono::DateTime<Utc>, rows: impl Iterator<Item=&'a Event>) -> Option<UsageRate> {
    let at = chrono::DateTime::parse_from_rfc3339(collected?).ok()?;
    let end = at.timestamp();
    if !(0..60).contains(&(now.timestamp() - end)) { return None; }
    let mut seconds = BTreeMap::<i64, UsageTotals>::new();
    let mut recent = UsageTotals::default();
    for e in rows {
        let stamp = e.timestamp.div_euclid(1000);
        if !e.session_aggregate && stamp > now.timestamp() - 60 && e.timestamp <= at.timestamp_millis() {
            recent.add_event(e);
            seconds.entry(stamp).or_default().add_event(e);
        }
    }
    Some(UsageRate {
        tokens_per_minute: recent.total_tokens,
        output_tokens_per_minute: Some(recent.output_tokens),
        requests_per_minute: recent.requests,
        window_seconds: 60,
        updated_at: at.to_rfc3339(),
        updated_at_epoch: end,
        samples: seconds.into_iter().map(|(t,v)| (t,v.total_tokens,v.output_tokens,v.requests)).collect(),
    })
}
fn workspace(c: UsageConfig, i: &Index) -> Result<UsageWorkspace> {
    let tz = c
        .time_zone
        .parse::<chrono_tz::Tz>()
        .map_err(|_| "统计时区无效")?;
    let now = Utc::now();
    let today = crate::zones::local(now, tz).date_naive();
    let source_status = status(&c, i);
    let collection_warnings = source_status
        .iter()
        .filter(|s| {
            s.status != "noData"
                || s.files_scanned > 0
                || !source_status.iter().any(|x| x.status == "ready")
        })
        .filter_map(|s| s.warning.as_ref().map(|w| format!("{}：{w}", s.id)))
        .collect::<Vec<_>>();
    let coverage = if !c.sources.iter().any(|s| s.enabled) {
        "unknown"
    } else if incomplete(&source_status) {
        "partial"
    } else {
        "complete"
    };
    let freshness = if coverage == "unknown" {
        "unconfigured"
    } else if coverage == "partial" {
        "cached"
    } else {
        "current"
    };
    let mut daily = BTreeMap::<NaiveDate, DailyTotals>::new();
    let records = events(&c, i);
    // Deduplicate and parse timestamps once for all windows and both history views.
    for (event, tool) in records.values() {
        let Some(timestamp) = chrono::DateTime::from_timestamp_millis(event.timestamp) else {
            continue;
        };
        let date = crate::zones::local(timestamp, tz).date_naive();
        if date > today || date < today - Duration::days(365) {
            continue;
        }
        let day = daily.entry(date).or_default();
        day.totals.add_event(event);
        day.models
            .entry((
                tool.to_string(),
                event.provider.clone(),
                event.model.clone(),
            ))
            .or_default()
            .add_event(event);
        day.tools
            .entry(tool.to_string())
            .or_default()
            .add_event(event);
        day.latest = Some(day.latest.unwrap_or(i64::MIN).max(event.timestamp));
    }
    let mut q = range_query(
        &c,
        i,
        &daily,
        today - Duration::days(c.lookback_days as i64 - 1),
        today,
        freshness,
    );
    q.warnings.push("本地日志统计，不是账户余额、订阅剩余额度或服务商账单。未核定价格，费用显示未知。历史范围为最近 365 天可收录的本机日志。".into());
    q.warnings.extend(accounting_notices(&c));
    q.warnings.extend(collection_warnings.clone());
    let mut windows = Vec::new();
    for count in [1, 7, 30, 90, 365] {
        let from = today - Duration::days(count - 1);
        let window = range_query(&c, i, &daily, from, today, freshness);
        windows.push(UsageWindow {
            period: if count == 1 {
                "today".into()
            } else {
                format!("{count}d")
            },
            from: from.to_string(),
            to: today.to_string(),
            requests: window.totals.requests,
            total_tokens: window.totals.total_tokens,
            split: token_split(&window.totals),
            cost_usd: window.totals.cost_usd.clone(),
            daily: days(&window),
            models: models(&window),
            tools: tools(&window),
        });
    }
    let history_from = today - Duration::days(364);
    let annual = range_query(&c, i, &daily, history_from, today, freshness);
    let history = UsageHistory {
        from: history_from.to_string(),
        to: today.to_string(),
        coverage: coverage.into(),
        daily: days(&annual),
        tool_series: trend_series(&daily, history_from, today, coverage == "complete", true),
        model_series: trend_series(&daily, history_from, today, coverage == "complete", false),
    };
    let activity_year = activity_year(&daily, today, coverage == "complete", coverage);
    let rate = if q.freshness == "current" {
        rate_at(i.collected_at.as_deref(),now,records.values().map(|(e,_)| *e))
    } else { None };
    let t = &q.totals;
    let summary = UsageSummary {
        source: "t113-native".into(),
        scope: "local-session-records".into(),
        collected_at: q.collected_at.clone(),
        source_last_event_at: q.source_last_event_at.clone(),
        freshness: q.freshness.clone(),
        period: format!("{}d", c.lookback_days),
        time_zone: c.time_zone.clone(),
        requests: t.requests,
        input_tokens: t.input_tokens,
        output_tokens: t.output_tokens,
        cache_read_tokens: t.cache_read_tokens,
        cache_write_tokens: t.cache_write_tokens,
        total_tokens: t.total_tokens,
        cost_usd: None,
        estimated_cost: false,
        models: models(&q),
        daily: days(&q),
        tools: tools(&q),
        windows,
        rate,
        quotas: vec![],
        history: Some(history),
        activity_year: Some(activity_year),
        warnings: q.warnings,
        coverage: Some(coverage.into()),
        collection_warnings,
    };
    Ok(UsageWorkspace {
        sources: status(&c, i),
        config: c,
        summary,
        providers: q.by_model,
    })
}
#[cfg(test)]
mod adapter_tests;
#[cfg(test)]
mod tests;
