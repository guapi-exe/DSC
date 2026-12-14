//! Read-only CC Switch adapter. No config/provider/credential columns are selected.
//! Reference: farion1231/cc-switch services/{sql_helpers,usage_stats}.rs, inspected 2026-12-01.
use crate::model::*;
use chrono::{DateTime, Datelike, TimeZone, Utc};
use rusqlite::{Connection, OpenFlags};
use rust_decimal::Decimal;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    str::FromStr,
    time::Duration,
};

#[derive(Clone, Debug)]
struct Row {
    id: String,
    app: String,
    model: String,
    requested: String,
    pricing: String,
    source: String,
    session: Option<String>,
    input: u64,
    output: u64,
    read: u64,
    write: u64,
    semantics: i64,
    cost: Option<String>,
    status: i64,
    timestamp: i64,
    requests: u64,
}
impl Row {
    fn fresh(&self) -> u64 {
        if self.semantics == 2 {
            return self.input;
        }
        if ["codex", "gemini", "grokbuild", "agy"].contains(&self.app.as_str()) {
            if self.semantics == 1 && self.input >= self.read.saturating_add(self.write) {
                return self.input - self.read - self.write;
            }
            if self.semantics == 0 && self.input >= self.read {
                return self.input - self.read;
            }
        }
        self.input
    }
    fn total(&self) -> u64 {
        self.fresh()
            .saturating_add(self.output)
            .saturating_add(self.read)
            .saturating_add(self.write)
    }
}
fn columns(conn: &Connection, table: &str) -> Result<HashSet<String>> {
    let sql = format!("PRAGMA table_info({table})");
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|_| "无法检查统计表".to_string())?;
    let iter = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .map_err(|_| "无法检查统计字段".to_string())?;
    iter.collect::<std::result::Result<HashSet<_>, _>>()
        .map_err(|_| "统计表字段无效".into())
}
fn select(columns: &HashSet<String>, name: &str, fallback: &str) -> String {
    if columns.contains(name) {
        format!("COALESCE({name},{fallback})")
    } else {
        fallback.into()
    }
}
fn nonnegative(row: &rusqlite::Row<'_>, i: usize) -> rusqlite::Result<u64> {
    let n: i64 = row.get(i)?;
    Ok(n.max(0) as u64)
}
fn model_tail(s: &str) -> String {
    s.trim()
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}
fn duplicate(session: &Row, proxy: &Row) -> bool {
    if proxy.source != "proxy"
        || !(200..300).contains(&proxy.status)
        || (session.app != proxy.app && !(session.app == "claude" && proxy.app == "claude-desktop"))
        || session.timestamp.abs_diff(proxy.timestamp) > 600
    {
        return false;
    }
    if session.input != proxy.input || session.output != proxy.output || session.read != proxy.read
    {
        return false;
    }
    let writes_match = session.write == proxy.write
        || (session.write == 0
            && ["codex_session", "gemini_session", "opencode_session"]
                .contains(&session.source.as_str()))
        || (session.source == "codex_session" && proxy.write == 0 && proxy.semantics == 0);
    if !writes_match {
        return false;
    }
    let a = model_tail(&session.model);
    let b = model_tail(&proxy.model);
    let requested = model_tail(&proxy.requested);
    (!a.is_empty() && a == b)
        || a == "unknown"
        || b == "unknown"
        || (((session.app == "codex" && session.source == "codex_session")
            || (session.app == "claude"
                && session.source == "session_log"
                && !proxy.id.starts_with("session:")))
            && !requested.is_empty()
            && requested != "unknown"
            && a == requested)
}
#[derive(Default)]
struct Totals {
    requests: u64,
    input: u64,
    output: u64,
    read: u64,
    write: u64,
    cost: Decimal,
    missing: bool,
}
impl Totals {
    fn add(&mut self, row: &Row, price_known: bool) {
        self.requests = self.requests.saturating_add(row.requests);
        self.input = self.input.saturating_add(row.fresh());
        self.output = self.output.saturating_add(row.output);
        self.read = self.read.saturating_add(row.read);
        self.write = self.write.saturating_add(row.write);
        match row
            .cost
            .as_deref()
            .and_then(|s| Decimal::from_str(s).ok())
            .filter(|n| *n >= Decimal::ZERO)
        {
            Some(value) if value > Decimal::ZERO || row.total() == 0 || price_known => {
                self.cost += value
            }
            _ => self.missing = true,
        }
    }
    fn total(&self) -> u64 {
        self.input
            .saturating_add(self.output)
            .saturating_add(self.read)
            .saturating_add(self.write)
    }
    fn money(&self) -> Option<String> {
        if self.missing {
            None
        } else {
            Some(self.cost.normalize().to_string())
        }
    }
}
pub fn read(
    path: &Path,
    time_zone: &str,
    previews: bool,
) -> Result<(UsageSummary, Vec<ConversationSummary>)> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| "无法只读打开 CC Switch 数据库".to_string())?;
    conn.busy_timeout(Duration::from_millis(800))
        .map_err(|_| "无法设置数据库读取超时".to_string())?;
    conn.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; BEGIN DEFERRED;")
        .map_err(|_| "数据库忙或无法建立只读快照".to_string())?;
    let result = read_connection(&conn, time_zone, previews, Utc::now().timestamp());
    let _ = conn.execute_batch("ROLLBACK;");
    result
}
fn read_connection(
    conn: &Connection,
    time_zone: &str,
    previews: bool,
    now_ts: i64,
) -> Result<(UsageSummary, Vec<ConversationSummary>)> {
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|_| "无法读取 CC Switch schema 版本".to_string())?;
    if version > 29 {
        return Err(format!("CC Switch schema {version} 尚未验证；保留上次缓存"));
    }
    let cols = columns(conn, "proxy_request_logs")?;
    for required in [
        "request_id",
        "app_type",
        "model",
        "input_tokens",
        "output_tokens",
        "created_at",
    ] {
        if !cols.contains(required) {
            return Err(format!("CC Switch 统计表缺少 {required}"));
        }
    }
    let tz: chrono_tz::Tz = time_zone.parse().map_err(|_| "时区无效".to_string())?;
    let local = Utc
        .timestamp_opt(now_ts, 0)
        .single()
        .ok_or("时间无效")?
        .with_timezone(&tz);
    let date = local.date_naive() - chrono::Duration::days(6);
    let start = tz
        .with_ymd_and_hms(date.year(), date.month(), date.day(), 0, 0, 0)
        .earliest()
        .ok_or("无法计算时区日界")?
        .timestamp();
    let expressions = [
        "request_id",
        "app_type",
        "model",
        "request_model",
        "pricing_model",
        "data_source",
        "session_id",
        "input_tokens",
        "output_tokens",
        "cache_read_tokens",
        "cache_creation_tokens",
        "input_token_semantics",
        "total_cost_usd",
        "status_code",
        "created_at",
    ];
    let defaults = [
        "''",
        "''",
        "'unknown'",
        "''",
        "''",
        "'proxy'",
        "NULL",
        "0",
        "0",
        "0",
        "0",
        "0",
        "NULL",
        "200",
        "0",
    ];
    let projection = expressions
        .iter()
        .zip(defaults)
        .map(|(c, d)| select(&cols, c, d))
        .collect::<Vec<_>>()
        .join(",");
    let mut stmt=conn.prepare(&format!("SELECT {projection} FROM proxy_request_logs WHERE created_at>=?1 AND created_at<=?2 ORDER BY created_at LIMIT 200001")).map_err(|_|"无法准备统计查询".to_string())?;
    let rows = stmt
        .query_map([start - 600, now_ts + 600], |r| {
            Ok(Row {
                id: r.get(0)?,
                app: r.get(1)?,
                model: r.get(2)?,
                requested: r.get(3)?,
                pricing: r.get(4)?,
                source: r.get(5)?,
                session: r.get(6)?,
                input: nonnegative(r, 7)?,
                output: nonnegative(r, 8)?,
                read: nonnegative(r, 9)?,
                write: nonnegative(r, 10)?,
                semantics: r.get(11)?,
                cost: r.get(12)?,
                status: r.get(13)?,
                timestamp: r.get(14)?,
                requests: 1,
            })
        })
        .map_err(|_| "无法读取统计记录".to_string())?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| "CC Switch 统计记录类型不兼容".to_string())?;
    if rows.len() > 200000 {
        return Err("单次统计超过 20 万条，请缩小来源数据库或等待日聚合".into());
    }
    let mut prices = HashSet::new();
    if columns(conn, "model_pricing")?.contains("model_id") {
        let mut p = conn
            .prepare("SELECT model_id FROM model_pricing LIMIT 20000")
            .map_err(|_| "无法读取模型定价覆盖范围".to_string())?;
        for id in p
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|_| "无法读取模型定价".to_string())?
        {
            if let Ok(id) = id {
                prices.insert(id);
            }
        }
    }
    let mut index: HashMap<(String, u64, u64, u64, i64), Vec<usize>> = HashMap::new();
    for (i, r) in rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.source == "proxy" && (200..300).contains(&r.status))
    {
        let app = if r.app == "claude-desktop" {
            "claude"
        } else {
            &r.app
        };
        index
            .entry((
                app.into(),
                r.input,
                r.output,
                r.read,
                r.timestamp.div_euclid(600),
            ))
            .or_default()
            .push(i);
    }
    let mut total = Totals::default();
    let mut models: BTreeMap<String, Totals> = BTreeMap::new();
    let mut daily: BTreeMap<String, Totals> = BTreeMap::new();
    let mut sessions: HashMap<(String, String), ConversationSummary> = HashMap::new();
    let mut latest = None;
    let mut excluded = 0u64;
    for row in &rows {
        if row.timestamp < start || row.timestamp > now_ts {
            continue;
        }
        if [
            "session_log",
            "codex_session",
            "gemini_session",
            "opencode_session",
        ]
        .contains(&row.source.as_str())
        {
            let bucket = row.timestamp.div_euclid(600);
            let matched = (bucket - 1..=bucket + 1).any(|b| {
                index
                    .get(&(row.app.clone(), row.input, row.output, row.read, b))
                    .is_some_and(|v| v.iter().any(|i| duplicate(row, &rows[*i])))
            });
            if matched {
                excluded += 1;
                continue;
            }
        }
        let model = if row.pricing.is_empty() {
            &row.model
        } else {
            &row.pricing
        };
        let known = prices.contains(model);
        total.add(row, known);
        models.entry(model.clone()).or_default().add(row, known);
        if let Some(dt) = DateTime::from_timestamp(row.timestamp, 0) {
            daily
                .entry(dt.with_timezone(&tz).format("%Y-%m-%d").to_string())
                .or_default()
                .add(row, known);
        }
        latest = Some(latest.map_or(row.timestamp, |t: i64| t.max(row.timestamp)));
        if let Some(id) = row.session.as_ref().filter(|id| !id.is_empty()) {
            let key = (row.app.clone(), id.clone());
            let time = DateTime::from_timestamp(row.timestamp, 0)
                .map(|d| d.to_rfc3339())
                .unwrap_or_default();
            let entry = sessions.entry(key).or_insert_with(|| {
                let digest = Sha256::digest(format!("{}:{id}", row.app));
                ConversationSummary {
                    id: format!("{:x}", digest)[..20].into(),
                    app: row.app.clone(),
                    title: format!("{} 会话", row.app),
                    preview: None,
                    model: Some(row.model.clone()),
                    updated_at: time.clone(),
                    total_tokens: Some(0),
                }
            });
            entry.total_tokens = Some(entry.total_tokens.unwrap_or(0).saturating_add(row.total()));
            if time > entry.updated_at {
                entry.updated_at = time;
                entry.model = Some(row.model.clone());
            }
        }
    }
    let mut rollup_count = 0usize;
    let rollcols = columns(conn, "usage_daily_rollups")?;
    if !rollcols.is_empty() {
        for required in [
            "date",
            "app_type",
            "model",
            "request_count",
            "input_tokens",
            "output_tokens",
        ] {
            if !rollcols.contains(required) {
                return Err("日聚合表结构不兼容".into());
            }
        }
        let names = [
            "date",
            "app_type",
            "model",
            "pricing_model",
            "request_count",
            "input_tokens",
            "output_tokens",
            "cache_read_tokens",
            "cache_creation_tokens",
            "input_token_semantics",
            "total_cost_usd",
        ];
        let defaults = [
            "''",
            "''",
            "'unknown'",
            "''",
            "0",
            "0",
            "0",
            "0",
            "0",
            "0",
            "NULL",
        ];
        let sql = format!(
            "SELECT {} FROM usage_daily_rollups WHERE date>=?1 AND date<=?2 LIMIT 20001",
            names
                .iter()
                .zip(defaults)
                .map(|(c, d)| select(&rollcols, c, d))
                .collect::<Vec<_>>()
                .join(",")
        );
        let mut query = conn
            .prepare(&sql)
            .map_err(|_| "无法读取历史日聚合".to_string())?;
        let data = query
            .query_map(
                [
                    date.format("%Y-%m-%d").to_string(),
                    (local.date_naive() - chrono::Duration::days(1))
                        .format("%Y-%m-%d")
                        .to_string(),
                ],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        Row {
                            id: String::new(),
                            app: r.get(1)?,
                            model: r.get(2)?,
                            pricing: r.get(3)?,
                            requested: String::new(),
                            source: "rollup".into(),
                            session: None,
                            requests: nonnegative(r, 4)?,
                            input: nonnegative(r, 5)?,
                            output: nonnegative(r, 6)?,
                            read: nonnegative(r, 7)?,
                            write: nonnegative(r, 8)?,
                            semantics: r.get(9)?,
                            cost: r.get(10)?,
                            status: 200,
                            timestamp: 0,
                        },
                    ))
                },
            )
            .map_err(|_| "无法查询日聚合".to_string())?;
        for (i, item) in data.enumerate() {
            if i >= 20000 {
                return Err("日聚合超过读取限制".into());
            }
            rollup_count += 1;
            let (day, row) = item.map_err(|_| "日聚合数据不兼容".to_string())?;
            let model = if row.pricing.is_empty() {
                &row.model
            } else {
                &row.pricing
            };
            let known = prices.contains(model);
            total.add(&row, known);
            models.entry(model.clone()).or_default().add(&row, known);
            daily.entry(day).or_default().add(&row, known);
        }
    }
    let mut warnings = vec![
        format!("CC Switch schema {version}；仅本机记录，非账户完整用量或余额"),
        "费用为配置价格估算；读取时间不代表 CC Switch 刚完成扫描".into(),
    ];
    if rollup_count > 0 {
        warnings.push("历史日聚合保留源 PC 的本地日界，无法重新按其他时区拆分".into());
    }
    if version < 13 {
        warnings.push("旧版缓存语义按兼容规则解释".into());
    }
    if excluded > 0 {
        warnings.push(format!("已排除 {excluded} 条与代理重合的会话记录"));
    }
    if total.missing {
        warnings.push("部分记录缺少可确认定价，费用显示未知".into());
    }
    if previews {
        warnings.push("统计数据库不含会话正文；当前只提供会话元数据".into());
    }
    let usage = UsageSummary {
        source: "cc-switch-sqlite".into(),
        scope: "local-records".into(),
        collected_at: if total.requests == 0 {
            None
        } else {
            Some(crate::model::now())
        },
        source_last_event_at: latest
            .and_then(|t| DateTime::from_timestamp(t, 0).map(|d| d.to_rfc3339())),
        freshness: if total.requests == 0 {
            "unconfigured"
        } else {
            "current"
        }
        .into(),
        period: "7d".into(),
        time_zone: time_zone.into(),
        requests: total.requests,
        input_tokens: total.input,
        output_tokens: total.output,
        cache_read_tokens: total.read,
        cache_write_tokens: total.write,
        total_tokens: total.total(),
        cost_usd: if total.requests == 0 {
            None
        } else {
            total.money()
        },
        estimated_cost: true,
        models: models
            .into_iter()
            .map(|(model, t)| UsageModel {
                model,
                requests: t.requests,
                total_tokens: t.total(),
                cost_usd: t.money(),
                split: Some(crate::model::UsageSplit { input_tokens:t.input, output_tokens:t.output, cache_read_tokens:t.read, cache_write_tokens:t.write }),
            })
            .collect(),
        daily: daily
            .into_iter()
            .map(|(date, t)| UsageDay {
                date,
                requests: t.requests,
                total_tokens: t.total(),
                cost_usd: t.money(),
                split: Some(crate::model::UsageSplit { input_tokens:t.input, output_tokens:t.output, cache_read_tokens:t.read, cache_write_tokens:t.write }),
            })
            .collect(),
        warnings, coverage:None, collection_warnings:vec![], tools:vec![], windows:vec![], rate:None, history:None, activity_year:None, quotas:vec![],
    };
    let mut conversations: Vec<_> = sessions.into_values().collect();
    conversations.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    conversations.truncate(20);
    Ok((usage, conversations))
}
pub fn apply_failure(data: &mut DataSnapshot, message: String) {
    if data.usage.collected_at.is_some() {
        data.usage.freshness = "cached".into();
    } else {
        data.usage.freshness = "error".into();
    }
    data.usage.warnings = vec![message];
}
#[cfg(test)]
mod tests {
    use super::*;
    fn row(app: &str, sem: i64) -> Row {
        Row {
            id: "p1".into(),
            app: app.into(),
            model: "m".into(),
            requested: String::new(),
            pricing: String::new(),
            source: "proxy".into(),
            session: None,
            input: 100,
            output: 10,
            read: 30,
            write: 20,
            semantics: sem,
            cost: None,
            status: 200,
            timestamp: 1000,
            requests: 1,
        }
    }
    #[test]
    fn token_semantics_are_normalized() {
        assert_eq!(row("claude", 0).total(), 160);
        assert_eq!(row("codex", 0).total(), 130);
        assert_eq!(row("codex", 1).total(), 110);
        assert_eq!(row("codex", 2).total(), 160);
    }
    #[test]
    fn proxy_session_dedup_respects_time_model_and_status() {
        let p = row("codex", 1);
        let mut s = p.clone();
        s.source = "codex_session".into();
        assert!(duplicate(&s, &p));
        s.timestamp = 1601;
        assert!(!duplicate(&s, &p));
        s.timestamp = 1001;
        s.model = "different".into();
        assert!(!duplicate(&s, &p));
        let mut mapped = p.clone();
        mapped.requested = "different".into();
        assert!(duplicate(&s, &mapped));
        mapped.status = 500;
        assert!(!duplicate(&s, &mapped));
    }
    #[test]
    fn sqlite_read_keeps_source_unchanged_and_omits_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cc.db");
        let c = Connection::open(&path).unwrap();
        c.execute_batch("PRAGMA user_version=13;CREATE TABLE proxy_request_logs(request_id TEXT,app_type TEXT,model TEXT,input_tokens INTEGER,output_tokens INTEGER,cache_read_tokens INTEGER,cache_creation_tokens INTEGER,input_token_semantics INTEGER,created_at INTEGER,total_cost_usd TEXT,data_source TEXT,status_code INTEGER,session_id TEXT);CREATE TABLE providers(settings_config TEXT);INSERT INTO providers VALUES('secret-sentinel');").unwrap();
        let now = Utc::now().timestamp();
        c.execute("INSERT INTO proxy_request_logs VALUES('p','codex','model',100,10,30,20,1,?1,'0.25','proxy',200,'session')",[now]).unwrap();
        c.execute("INSERT INTO proxy_request_logs VALUES('s','codex','model',100,10,30,20,1,?1,'0.25','codex_session',200,'session')",[now]).unwrap();
        drop(c);
        let before = std::fs::read(&path).unwrap();
        let (u, c) = read(&path, "Asia/Tokyo", false).unwrap();
        assert_eq!(u.requests, 1);
        assert_eq!(u.total_tokens, 110);
        assert_eq!(u.cost_usd.as_deref(), Some("0.25"));
        assert!(c[0].preview.is_none());
        assert!(!serde_json::to_string(&u)
            .unwrap()
            .contains("secret-sentinel"));
        assert_eq!(before, std::fs::read(&path).unwrap());
    }
    #[test]
    fn legacy_schema_and_empty_database_have_explicit_state() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA user_version=8;CREATE TABLE proxy_request_logs(request_id TEXT,app_type TEXT,model TEXT,input_tokens INTEGER,output_tokens INTEGER,created_at INTEGER);").unwrap();
        let now = Utc::now().timestamp();
        let (u, _) = read_connection(&c, "Asia/Tokyo", false, now).unwrap();
        assert_eq!(u.freshness, "unconfigured");
        assert!(u.cost_usd.is_none());
        assert!(u.collected_at.is_none());
        c.execute(
            "INSERT INTO proxy_request_logs VALUES('p','claude','unknown',10,2,?1)",
            [now],
        )
        .unwrap();
        let (u, _) = read_connection(&c, "Asia/Tokyo", false, now).unwrap();
        assert_eq!(u.total_tokens, 12);
        assert_eq!(u.cost_usd, None);
        c.execute_batch("PRAGMA user_version=999").unwrap();
        assert!(read_connection(&c, "Asia/Tokyo", false, now)
            .unwrap_err()
            .contains("尚未验证"));
    }
    #[test]
    fn rollup_is_added_without_double_subtracting_fresh_input() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA user_version=13;CREATE TABLE proxy_request_logs(request_id TEXT,app_type TEXT,model TEXT,input_tokens INTEGER,output_tokens INTEGER,created_at INTEGER);CREATE TABLE usage_daily_rollups(date TEXT,app_type TEXT,model TEXT,request_count INTEGER,input_tokens INTEGER,output_tokens INTEGER,cache_read_tokens INTEGER,cache_creation_tokens INTEGER,input_token_semantics INTEGER,total_cost_usd TEXT);").unwrap();
        let now = Utc::now().timestamp();
        let date = (Utc::now()
            .with_timezone(&chrono_tz::Asia::Tokyo)
            .date_naive()
            - chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();
        c.execute(
            "INSERT INTO usage_daily_rollups VALUES(?1,'codex','m',2,50,10,30,20,2,'0.4')",
            [date],
        )
        .unwrap();
        let (u, _) = read_connection(&c, "Asia/Tokyo", false, now).unwrap();
        assert_eq!(u.requests, 2);
        assert_eq!(u.total_tokens, 110);
        assert_eq!(u.cost_usd.as_deref(), Some("0.4"));
        assert!(u.warnings.iter().any(|w| w.contains("日界")));
    }
    #[test]
    fn failures_preserve_last_good_cache() {
        let mut d = DataSnapshot::default();
        d.usage.collected_at = Some("previous".into());
        d.usage.total_tokens = 77;
        apply_failure(&mut d, "offline".into());
        assert_eq!(d.usage.total_tokens, 77);
        assert_eq!(d.usage.collected_at.as_deref(), Some("previous"));
        assert_eq!(d.usage.freshness, "cached");
    }
    #[test]
    fn missing_pricing_is_not_zero_balance() {
        let mut t = Totals::default();
        t.add(&row("codex", 1), false);
        assert_eq!(t.money(), None);
    }
}
