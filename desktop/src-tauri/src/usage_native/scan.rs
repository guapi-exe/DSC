use super::{
    parser::{self, Line},
    types::*,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
const MAX_FILES: usize = 2048;
pub(super) const MAX_EVENTS: usize = 100000;
const HISTORY_VERSION: u32 = 1;
pub(super) const CODEX_VERSION: u32 = 2;
const MAX_LINE: usize = 1024 * 1024;
const MAX_JSON: u64 = 16 * 1024 * 1024;
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct FileCache {
    pub offset: u64,
    pub length: u64,
    pub modified: u128,
    pub prefix_len: usize,
    pub prefix: String,
    pub tail: String,
    pub state: ParseState,
    pub events: BTreeMap<String, Event>,
    #[serde(default, skip_serializing_if = "super::archive::Archive::is_empty")]
    pub archive: super::archive::Archive,
    pub discarding: bool,
    pub malformed: u64,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub pending_keys: BTreeSet<String>,
    #[serde(default)]
    pub history_version: u32,
    #[serde(default)]
    pub history_complete: bool,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct SourceCache {
    pub fingerprint: String,
    pub files: BTreeMap<String, FileCache>,
    pub status: SourceStatus,
    pub sql: BTreeMap<String, (i64, String)>,
    #[serde(default)]
    pub next_file: usize,
    #[serde(default)]
    pub history_version: u32,
    #[serde(default)]
    pub history_complete: bool,
}
impl FileCache {
    pub(super) fn rows(&self) -> impl Iterator<Item = &Event> {
        self.archive.rows().chain(self.events.values())
    }
}

// Only append-only sources can be compacted. A snapshot/SQL source may
// remove or replace a row in place. Its deletion semantics stay unchanged.
fn compact_logs(cache: &mut SourceCache, kind: &SourceKind) {
    if matches!(kind, SourceKind::Hermes | SourceKind::Opencode | SourceKind::Gemini | SourceKind::Cline | SourceKind::Roo) { return; }
    let count = cache.files.values().map(|f| f.events.len()).sum::<usize>();
    if count < MAX_EVENTS * 3 / 4 { return; }
    let mut stamps: Vec<_> = cache.files.values().flat_map(|f| f.events.values().map(|e| e.timestamp)).collect();
    let pivot = *stamps.select_nth_unstable(count - MAX_EVENTS / 4).1;
    for file in cache.files.values_mut() {
        if !file.pending_keys.is_empty() { continue; }
        let old = file.events.extract_if(.., |_,e| e.timestamp <= pivot).collect();
        file.archive.merge(old);
    }
}
pub(super) struct Budget {
    pub remaining: u64,
    pub started: Instant,
    pub partial: bool,
}
impl Budget {
    pub fn new() -> Self {
        Self {
            remaining: 32 * 1024 * 1024,
            started: Instant::now(),
            partial: false,
        }
    }
    pub fn exhausted(&mut self) -> bool {
        let b = self.remaining == 0 || self.started.elapsed() > Duration::from_secs(3);
        self.partial |= b;
        b
    }
}
fn reparse(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}
fn eligible(path: &Path, kind: &SourceKind) -> bool {
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if ["auth", "credential", "secret", "config", "history"]
        .iter()
        .any(|s| name.to_ascii_lowercase().contains(s))
    {
        return false;
    }
    match kind {
        SourceKind::Codex => name.starts_with("rollout-") && name.ends_with(".jsonl"),
        SourceKind::Gemini => {
            name.starts_with("session-") && (name.ends_with(".json") || name.ends_with(".jsonl"))
        }
        SourceKind::Claude | SourceKind::Pi | SourceKind::Omp => name.ends_with(".jsonl"),
        SourceKind::Opencode => name.ends_with(".db"),
        SourceKind::Hermes => name == "state.db",
        SourceKind::Openclaw => {
            name.ends_with(".jsonl") && path.components().any(|p| p.as_os_str() == "sessions")
        }
        SourceKind::Qwen => {
            name.ends_with(".jsonl") && path.components().any(|p| p.as_os_str() == "chats")
        }
        SourceKind::Kimi => name == "wire.jsonl",
        SourceKind::Copilot => name == "events.jsonl",
        SourceKind::Cline | SourceKind::Roo => name == "ui_messages.json",
    }
}
pub(super) fn discover(root: &Path, kind: &SourceKind, budget: &mut Budget) -> Result<Vec<PathBuf>, String> {
    let meta = fs::symlink_metadata(root).map_err(|_| "来源路径不存在或不可读".to_string())?;
    if reparse(&meta) {
        return Err("不跟随符号链接或重解析点".into());
    }
    if meta.is_file() {
        return if eligible(root, kind) {
            Ok(vec![root.to_owned()])
        } else {
            Err("请选择该工具的会话目录或受支持的日志文件".into())
        };
    }
    if matches!(kind, SourceKind::Opencode | SourceKind::Hermes) {
        return Err("数据库来源需指定 opencode.db 或 Hermes state.db 文件".into());
    }
    let mut stack = vec![(root.to_owned(), 0)];
    let mut files = vec![];
    let mut entries = 0;
    while let Some((dir, depth)) = stack.pop() {
        if budget.exhausted() {
            break;
        }
        let list = fs::read_dir(dir).map_err(|_| "无法列出会话目录".to_string())?;
        for entry in list {
            entries += 1;
            if entries > 12000 || files.len() >= MAX_FILES {
                budget.partial = true;
                order_files(&mut files, kind);
                return Ok(files);
            }
            let entry = entry.map_err(|_| "无法读取会话目录项".to_string())?;
            let p = entry.path();
            let m = fs::symlink_metadata(&p).map_err(|_| "无法读取会话文件信息".to_string())?;
            if reparse(&m) {
                continue;
            }
            if m.is_dir() && depth < 6 {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if [
                    "auth",
                    "credentials",
                    "secrets",
                    "cookies",
                    ".git",
                    "node_modules",
                ]
                .contains(&name.as_str())
                {
                    continue;
                }
                if *kind == SourceKind::Openclaw
                    && root.file_name().is_some_and(|n| n == "agents")
                    && depth == 1
                    && name != "sessions"
                {
                    continue;
                }
                stack.push((p, depth + 1));
            } else if m.is_file() && eligible(&p, kind) {
                files.push(p);
            }
        }
    }
    order_files(&mut files, kind);
    Ok(files)
}
fn order_files(files: &mut [PathBuf], kind: &SourceKind) {
    files.sort();
    // Codex uses YYYY/MM/DD/rollout-<timestamp> paths. A cold index should
    // provide recent usage before spending its bounded budget on old sessions.
    // Keep deterministic ordering so the existing round-robin cursor is fair.
    if *kind == SourceKind::Codex {
        files.reverse();
    }
}
fn modified(meta: &fs::Metadata) -> u128 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}
fn digest_at(file: &mut File, offset: u64, len: usize) -> Result<String, String> {
    file.seek(SeekFrom::Start(offset))
        .map_err(|_| "日志定位失败")?;
    let mut b = vec![0; len];
    file.read_exact(&mut b).map_err(|_| "日志读取中发生变化")?;
    Ok(parser::hash(b))
}
pub(super) fn upsert(map: &mut BTreeMap<String, Event>, event: Event) {
    let replace = map
        .get(&event.key)
        .map(|old| {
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
        map.insert(event.key.clone(), event);
    }
}
// Compact Codex JSONL interleaves multi-megabyte tool output and images with
// small accounting events. Only skip known, non-metering envelope types. Other
// encodings (including whitespace and reordered fields) still use serde.
fn codex_body(line: &[u8]) -> bool {
    let head = &line[..line.len().min(384)];
    if !head.starts_with(br#"{"timestamp":""#) {
        return false;
    }
    const KIND: &[u8] = br#","type":""#;
    let Some(kind) = memchr::memmem::find(head, KIND) else {
        return false;
    };
    let body = &head[kind + KIND.len()..];
    if body.starts_with(b"response_item\"")
        || body.starts_with(b"compacted\"")
        || body.starts_with(b"world_state\"")
        || body.starts_with(b"inter_agent_communication_metadata\"")
    {
        return true;
    }
    if let Some(event) = body.strip_prefix(br#"event_msg","payload":{"type":""#) {
        return event.contains(&b'"')
            && !event.starts_with(b"token_count\"")
            && !event.starts_with(b"token_usage_record\"");
    }
    false
}

// A growing file may still have gigabytes of historical rows ahead of its
// cursor. Stable response IDs allow a bounded read of the newest usage now;
// the sequential parser will replace (not add to) the same event later.
fn codex_recent(
    file: &mut File,
    cache: &mut FileCache,
    cutoff: i64,
    limit: usize,
    length: u64,
) -> Result<(), String> {
    const WINDOW: u64 = 2 * 1024 * 1024;
    if cache.offset == 0
        || cache.events.len() >= limit
        || length.saturating_sub(cache.offset) < WINDOW
    {
        return Ok(());
    }
    file.seek(SeekFrom::Start(length - WINDOW))
        .map_err(|_| "日志定位失败")?;
    let mut tail = vec![0; WINDOW as usize];
    file.read_exact(&mut tail)
        .map_err(|_| "日志读取中发生变化")?;
    let mut state = cache.state.clone();
    let mut start = None;
    for end in memchr::memchr_iter(b'\n', &tail) {
        if let Some(i) = start {
            let row: &[u8] = &tail[i..end];
            if row.len() <= MAX_LINE
                && memchr::memmem::find(&row[..row.len().min(256)], b"token_usage_record").is_some()
            {
                if let Ok(line) = serde_json::from_slice::<Line>(row) {
                    if !line.payload.response_id.is_empty()
                        && (line.kind == "token_usage_record"
                            || line.payload.kind == "token_usage_record")
                    {
                        if let Some(e) = parser::parse(line, &SourceKind::Codex, &mut state) {
                            if e.timestamp >= cutoff {
                                upsert(&mut cache.events, e);
                                if cache.events.len() >= limit {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
        start = Some(end + 1);
    }
    Ok(())
}

fn scan_jsonl(
    path: &Path,
    kind: &SourceKind,
    cache: &mut FileCache,
    budget: &mut Budget,
    cutoff: i64,
    event_limit: usize,
) -> Result<(), String> {
    let mut file = File::open(path).map_err(|_| "无法打开会话文件")?;
    let meta = file.metadata().map_err(|_| "无法读取日志信息")?;
    let changed = cache.offset > meta.len()
        || (cache.offset > 0
            && (digest_at(&mut file, 0, cache.prefix_len)? != cache.prefix
                || digest_at(
                    &mut file,
                    cache.offset.saturating_sub(128),
                    cache.offset.min(128) as usize,
                )? != cache.tail))
        || (meta.len() == cache.length && modified(&meta) != cache.modified);
    if changed {
        *cache = FileCache {
            history_version: cache.history_version,
            ..Default::default()
        };
    }
    cache.history_complete = false;
    if cache.state.session.is_empty() {
        cache.state.session = parser::hash(path.to_string_lossy().as_bytes());
    }
    file.seek(SeekFrom::Start(cache.offset))
        .map_err(|_| "日志定位失败")?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let codex = *kind == SourceKind::Codex;
    let mut line = Vec::new();
    let mut consumed = 0u64;
    loop {
        if budget.exhausted() || cache.events.len() >= event_limit {
            budget.partial = true;
            break;
        }
        let bytes = reader.fill_buf().map_err(|_| "会话日志读取失败")?;
        if bytes.is_empty() {
            cache.history_complete = consumed == 0 && !cache.discarding;
            break;
        }
        let available = bytes.len().min(budget.remaining as usize);
        if available == 0 {
            budget.partial = true;
            break;
        }
        let newline = memchr::memchr(b'\n', &bytes[..available]);
        let n = newline.map(|i| i + 1).unwrap_or(available);
        if !cache.discarding {
            if codex
                && ((line.is_empty() && codex_body(&bytes[..n]))
                    || (line.len() <= 384 && !line.is_empty() && codex_body(&line)))
            {
                line.clear();
                cache.discarding = true;
            } else if line.len() + n > MAX_LINE {
                line.clear();
                cache.discarding = true;
                cache.malformed += 1;
            } else {
                line.extend_from_slice(&bytes[..n]);
            }
        }
        reader.consume(n);
        budget.remaining -= n as u64;
        consumed += n as u64;
        if newline.is_some() {
            cache.offset += consumed;
            consumed = 0;
            if cache.discarding {
                cache.discarding = false;
            } else if !line.iter().all(u8::is_ascii_whitespace) {
                match super::adapters::jsonl(&line, kind, &mut cache.state) {
                    Ok(events) => {
                        for event in events {
                            if event.timestamp >= cutoff {
                                cache.pending_keys.remove(&event.key);
                                upsert(&mut cache.events, event);
                            }
                        }
                    }
                    Err(_) => cache.malformed += 1,
                }
            }
            line.clear();
        }
    }
    if cache.history_complete {
        for key in std::mem::take(&mut cache.pending_keys) {
            cache.events.remove(&key);
        }
    }
    // Never consume an unterminated normal line: the writer may append its remainder later.
    if cache.discarding {
        cache.offset += consumed;
    }
    let mut file = reader.into_inner();
    if codex && !cache.history_complete && cache.length != meta.len() && cache.offset > 0 {
        codex_recent(&mut file, cache, cutoff, event_limit, meta.len())?;
    }
    cache.length = meta.len();
    cache.modified = modified(&meta);
    cache.prefix_len = cache.offset.min(256) as usize;
    cache.prefix = digest_at(&mut file, 0, cache.prefix_len)?;
    cache.tail = digest_at(
        &mut file,
        cache.offset.saturating_sub(128),
        cache.offset.min(128) as usize,
    )?;
    Ok(())
}
fn scan_ui_json(
    path: &Path,
    kind: &SourceKind,
    cache: &mut FileCache,
    budget: &mut Budget,
    cutoff: i64,
    event_limit: usize,
) -> Result<(), String> {
    let file = File::open(path).map_err(|_| "无法打开编辑器用量摘要")?;
    let meta = file.metadata().map_err(|_| "无法读取编辑器摘要信息")?;
    if meta.len() > MAX_JSON {
        return Err("编辑器摘要超过 16 MiB 上限，保留上次统计".into());
    }
    if cache.length == meta.len() && cache.modified == modified(&meta) && cache.history_complete {
        return Ok(());
    }
    if meta.len() > budget.remaining {
        budget.partial = true;
        return Ok(());
    }
    let mut bytes = Vec::new();
    file.take(MAX_JSON + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "无法读取编辑器摘要")?;
    if bytes.len() as u64 > MAX_JSON {
        return Err("编辑器摘要写入中超过上限".into());
    }
    budget.remaining = budget.remaining.saturating_sub(bytes.len() as u64);
    let identity = parser::hash(path.to_string_lossy().as_bytes());
    let parsed = super::adapters::ui_records(&bytes, kind, &identity)
        .map_err(|_| "编辑器摘要尚未写完或格式不支持")?;
    let mut events = BTreeMap::new();
    for event in parsed {
        if event.timestamp >= cutoff {
            upsert(&mut events, event);
        }
        if events.len() > event_limit {
            return Err("编辑器摘要超过事件上限".into());
        }
    }
    cache.events = events;
    cache.pending_keys.clear();
    cache.history_complete = true;
    cache.length = meta.len();
    cache.modified = modified(&meta);
    Ok(())
}
fn scan_gemini_json(
    path: &Path,
    cache: &mut FileCache,
    budget: &mut Budget,
    cutoff: i64,
    event_limit: usize,
) -> Result<(), String> {
    let file = File::open(path).map_err(|_| "无法打开 Gemini 会话")?;
    let meta = file.metadata().map_err(|_| "无法读取 Gemini 会话信息")?;
    if meta.len() > MAX_JSON {
        return Err("Gemini JSON 超过 16 MiB 安全上限，保留上次统计".into());
    }
    if cache.length == meta.len() && cache.modified == modified(&meta) && cache.history_complete {
        return Ok(());
    }
    if meta.len() > budget.remaining {
        budget.partial = true;
        return Ok(());
    }
    budget.remaining -= meta.len();
    let record: Line = serde_json::from_reader(BufReader::new(file))
        .map_err(|_| "Gemini 会话尚未写完或格式不支持，保留上次统计")?;
    let mut state = ParseState {
        session: record.session_id,
        ..Default::default()
    };
    let mut events = BTreeMap::new();
    for msg in record.messages {
        if let Some(event) = parser::parse(msg, &SourceKind::Gemini, &mut state) {
            if event.timestamp >= cutoff {
                upsert(&mut events, event);
            }
        }
        if events.len() > event_limit {
            return Err("Gemini 会话记录超过缓存上限".into());
        }
    }
    cache.events = events;
    cache.pending_keys.clear();
    cache.history_complete = true;
    cache.length = meta.len();
    cache.modified = modified(&meta);
    Ok(())
}
fn scan_sql(
    path: &Path,
    cache: &mut SourceCache,
    budget: &mut Budget,
    cutoff: i64,
) -> Result<(), String> {
    use rusqlite::{Connection, OpenFlags};
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| "无法只读打开 OpenCode 数据库")?;
    conn.busy_timeout(Duration::from_millis(100))
        .map_err(|_| "无法设置数据库超时")?;
    let mut found = false;
    for table in ["message", "session_message"] {
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
                [table],
                |r| r.get(0),
            )
            .map_err(|_| "无法检查 OpenCode 表")?;
        if !exists {
            continue;
        }
        found = true;
        let cursor = cache
            .sql
            .entry(table.into())
            .or_insert((cutoff, String::new()))
            .clone();
        let kind = if table == "message" {
            "json_extract(data,'$.role')"
        } else {
            "type"
        };
        // Select only accounting metadata. Message bodies never leave SQLite.
        let sql=format!("SELECT id,time_updated,json_object('type',{kind},'modelID',COALESCE(json_extract(data,'$.modelID'),json_extract(data,'$.model.id'),CASE WHEN json_type(data,'$.model')='text' THEN json_extract(data,'$.model') END,'unknown'),'providerID',COALESCE(json_extract(data,'$.providerID'),json_extract(data,'$.model.providerID'),'opencode'),'time',COALESCE(json_extract(data,'$.time'),json('{{}}')),'tokens',json_extract(data,'$.tokens')) FROM {table} WHERE (time_updated>?1 OR (time_updated=?1 AND id>?2)) AND {kind} IN ('assistant','compaction') ORDER BY time_updated,id LIMIT 5000");
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|_| "OpenCode 数据库字段版本不支持")?;
        let rows = stmt
            .query_map(rusqlite::params![cursor.0, cursor.1], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(|_| "OpenCode 查询失败")?;
        let key = format!("db:{table}");
        let total_events = cache
            .files
            .values()
            .map(|file| file.events.len())
            .sum::<usize>();
        let existing_events = cache
            .files
            .get(&key)
            .map(|file| file.events.len())
            .unwrap_or(0);
        let event_limit = MAX_EVENTS.saturating_sub(total_events - existing_events);
        let file = cache.files.entry(key).or_default();
        let mut count = 0;
        for row in rows {
            if budget.exhausted() || file.events.len() >= event_limit {
                budget.partial = true;
                break;
            }
            let (id, updated, json) = row.map_err(|_| "OpenCode 读取失败")?;
            if json.len() > MAX_LINE {
                return Err("OpenCode 用量元数据超过上限".into());
            }
            budget.remaining = budget.remaining.saturating_sub(json.len() as u64);
            if let Ok(mut line) = serde_json::from_str::<Line>(&json) {
                line.id = id.clone();
                if let Some(event) = parser::parse(line, &SourceKind::Opencode, &mut file.state) {
                    if event.timestamp >= cutoff {
                        upsert(&mut file.events, event);
                    }
                }
            }
            cache.sql.insert(table.into(), (updated, id));
            count += 1;
        }
        if count == 5000 {
            budget.partial = true;
        }
    }
    if !found {
        return Err("未找到受支持的 OpenCode 用量表".into());
    }
    Ok(())
}
pub(super) fn refresh(
    source: &UsageSource,
    cache: &mut SourceCache,
    cutoff: i64,
) -> Result<(), String> {
    let mut budget = Budget::new();
    if source.kind == SourceKind::Codex {
        budget.remaining = 512 * 1024 * 1024;
    }
    refresh_budget(source, cache, cutoff, budget)
}
pub(super) fn refresh_budget(
    source: &UsageSource,
    cache: &mut SourceCache,
    cutoff: i64,
    mut budget: Budget,
) -> Result<(), String> {
    let version = if source.kind == SourceKind::Codex {
        CODEX_VERSION
    } else {
        HISTORY_VERSION
    };
    if cache.history_version < version {
        // Older indexes consumed logs using a 91-day cutoff. Rewind cursors once,
        // retaining verified events until the bounded rescan fills in history.
        cache.history_version = version;
        cache.history_complete = false;
        cache.next_file = 0;
        cache.sql.clear();
    }
    for file in cache.files.values_mut() {
        file.events.retain(|_, e| e.timestamp >= cutoff);
        file.archive.expire(cutoff);
    }
    compact_logs(cache, &source.kind);
    let mut files = discover(Path::new(&source.path), &source.kind, &mut budget)?;
    let file_count = files.len();
    let start = if file_count > 0 {
        cache.next_file % file_count
    } else {
        0
    };
    files.rotate_left(start);
    let mut processed = 0;
    let mut errors = 0;
    if source.kind == SourceKind::Hermes {
        super::hermes::scan(&files[0], cache, &mut budget, cutoff)?;
        processed = 1;
    } else if source.kind == SourceKind::Opencode {
        scan_sql(&files[0], cache, &mut budget, cutoff)?;
        processed = 1;
    } else {
        for path in files {
            if budget.exhausted() {
                break;
            }
            if cache.files.values().map(|f| f.events.len()).sum::<usize>() >= MAX_EVENTS {
                budget.partial = true;
                break;
            }
            let key = parser::hash(path.to_string_lossy().as_bytes());
            if cache.files.len() >= MAX_FILES && !cache.files.contains_key(&key) {
                budget.partial = true;
                break;
            }
            let total_events = cache
                .files
                .values()
                .map(|file| file.events.len())
                .sum::<usize>();
            let existing_events = cache
                .files
                .get(&key)
                .map(|file| file.events.len())
                .unwrap_or(0);
            let event_limit = MAX_EVENTS.saturating_sub(total_events - existing_events);
            let file = cache.files.entry(key).or_default();
            if file.history_version < version {
                let retained = std::mem::take(&mut file.events);
                let pending_keys = retained.keys().cloned().collect();
                *file = FileCache {
                    pending_keys,
                    events: retained,
                    history_version: version,
                    ..Default::default()
                };
            }
            let result = if matches!(source.kind, SourceKind::Cline | SourceKind::Roo) {
                scan_ui_json(&path, &source.kind, file, &mut budget, cutoff, event_limit)
            } else if source.kind == SourceKind::Gemini
                && path.extension().is_some_and(|s| s == "json")
            {
                scan_gemini_json(&path, file, &mut budget, cutoff, event_limit)
            } else {
                scan_jsonl(&path, &source.kind, file, &mut budget, cutoff, event_limit)
            };
            processed += 1;
            if result.is_err() {
                errors += 1;
            }
        }
    }
    if file_count > 0 {
        cache.next_file = (start + processed) % file_count;
    }
    compact_logs(cache, &source.kind);
    cache.history_complete = !budget.partial
        && errors == 0
        && (matches!(source.kind, SourceKind::Opencode | SourceKind::Hermes)
            || cache
                .files
                .values()
                .all(|file| file.history_version == version && file.history_complete));
    cache.status.files_scanned = processed;
    cache.status.last_scan_at = Some(chrono::Utc::now().to_rfc3339());
    let bad = cache.files.values().map(|f| f.malformed).sum::<u64>();
    let capped = cache.files.values().map(|f| f.events.len()).sum::<usize>() >= MAX_EVENTS;
    let no_data = cache.files.values().all(|f| f.events.is_empty() && f.archive.is_empty());
    cache.status.status = if errors > 0 || budget.partial || bad > 0 || !cache.history_complete {
        "stale"
    } else if no_data {
        "noData"
    } else {
        "ready"
    }
    .into();
    cache.status.warning = if errors > 0 {
        Some(format!("{errors} 个文件未能完整读取；保留已有统计"))
    } else if capped {
        Some(
            "该来源的明细已达到安全上限，仅展示已采集的历史"
                .into(),
        )
    } else if budget.partial || !cache.history_complete {
        let remaining: u64 = cache
            .files
            .values()
            .map(|f| f.length.saturating_sub(f.offset))
            .sum();
        if remaining > 0 {
            Some(format!(
                "正在补齐历史，已发现日志中还有 {} MiB 待读",
                remaining.div_ceil(1024 * 1024)
            ))
        } else {
            Some("仍有记录待读取，已保留已验证的用量".into())
        }
    } else if bad > 0 {
        Some(format!("已跳过 {bad} 条损坏或超长记录；不会读取正文内容"))
    } else if no_data {
        Some("没有找到当前适配格式的计量记录；日志可能尚未产生或版本格式尚不支持".into())
    } else {
        None
    };
    cache.status.last_event_at = cache
        .files
        .values()
        .flat_map(FileCache::rows)
        .map(|e| e.timestamp)
        .max()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|t| t.to_rfc3339());
    Ok(())
}
