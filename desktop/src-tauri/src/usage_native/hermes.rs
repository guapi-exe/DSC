//! Read-only session/model accounting snapshots. Never selects message or credential columns.
use super::{
    parser,
    scan::{upsert, Budget, SourceCache},
    types::*,
};
use rusqlite::{Connection, OpenFlags};
use std::{collections::BTreeSet, path::Path, time::Duration};
type Result<T> = std::result::Result<T, String>;
fn columns(conn: &Connection, table: &str) -> Result<BTreeSet<String>> {
    let mut statement = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|_| "Hermes 表结构不可读")?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|_| "Hermes 表结构不可读")?;
    rows.collect::<std::result::Result<_, _>>()
        .map_err(|_| "Hermes 表结构不可读".into())
}
fn col(columns: &BTreeSet<String>, name: &str, fallback: &str) -> String {
    if columns.contains(name) {
        format!("u.{name}")
    } else {
        fallback.into()
    }
}
fn selection(
    columns: &BTreeSet<String>,
    origin: &str,
    id: &str,
    started: &str,
    ordinal: &str,
) -> String {
    let first = col(columns, "first_seen", started);
    let last = col(
        columns,
        "last_seen",
        &col(columns, "last_activity_at", &first),
    );
    format!("SELECT {ordinal} AS scan_cursor,substr({id},1,256),substr(COALESCE({},'unknown'),1,160),substr(COALESCE({},'hermes'),1,160),CAST(COALESCE({first},{started})*1000 AS INTEGER),CAST(COALESCE({last},{first},{started})*1000 AS INTEGER),COALESCE(u.input_tokens,0),COALESCE(u.output_tokens,0),COALESCE({},0),COALESCE({},0),COALESCE({},0) FROM {origin} WHERE {started}>=?2",
        col(columns,"model","'unknown'"),col(columns,"billing_provider","'hermes'"),col(columns,"cache_read_tokens","0"),col(columns,"cache_write_tokens","0"),col(columns,"api_call_count","0"))
}
pub(super) fn scan(
    path: &Path,
    cache: &mut SourceCache,
    budget: &mut Budget,
    cutoff: i64,
) -> Result<()> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| "无法只读打开 Hermes state.db")?;
    conn.busy_timeout(Duration::from_millis(100))
        .map_err(|_| "无法设置 Hermes 数据库超时")?;
    let sessions = columns(&conn, "sessions")?;
    if !sessions.contains("id") || !sessions.contains("started_at") {
        return Err("Hermes 会话表版本不支持".into());
    }
    let model_columns = columns(&conn, "session_model_usage")?;
    let model_table = !model_columns.is_empty();
    let columns = if model_table {
        &model_columns
    } else {
        &sessions
    };
    if !columns.contains("input_tokens") || !columns.contains("output_tokens") {
        return Err("Hermes 数据库未记录可用 token 计数".into());
    }
    let origin = if model_table {
        "session_model_usage u JOIN sessions s ON s.id=u.session_id"
    } else {
        "sessions u"
    };
    let id = if model_table { "u.session_id" } else { "u.id" };
    let started = if model_table {
        "s.started_at"
    } else {
        "u.started_at"
    };
    let mut select = selection(
        columns,
        origin,
        id,
        started,
        if model_table {
            "u.rowid*2"
        } else {
            "u.rowid*2+1"
        },
    );
    // Historical sessions may predate the per-model table. Use their session
    // totals only when no per-model row exists for that same session.
    if model_table && sessions.contains("input_tokens") && sessions.contains("output_tokens") {
        let fallback = selection(
            &sessions,
            "sessions u",
            "u.id",
            "u.started_at",
            "u.rowid*2+1",
        );
        select=format!("{select} UNION ALL {fallback} AND NOT EXISTS(SELECT 1 FROM session_model_usage m WHERE m.session_id=u.id)");
    }
    let sql =
        format!("SELECT * FROM ({select}) WHERE scan_cursor>?1 ORDER BY scan_cursor LIMIT 5000");
    let cursor = cache.sql.get("hermes:rowid").map(|p| p.0).unwrap_or(0);
    let file = cache.files.entry("db:hermes".into()).or_default();
    if cursor == 0 {
        file.pending_keys = file.events.keys().cloned().collect();
    }
    let mut statement = conn
        .prepare(&sql)
        .map_err(|_| "Hermes 数据库计量表版本不支持")?;
    let rows = statement
        .query_map(rusqlite::params![cursor, cutoff as f64 / 1000.0], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, u64>(6)?,
                row.get::<_, u64>(7)?,
                row.get::<_, u64>(8)?,
                row.get::<_, u64>(9)?,
                row.get::<_, u64>(10)?,
            ))
        })
        .map_err(|_| "Hermes 计量查询失败")?;
    let mut count = 0;
    let mut complete = true;
    for row in rows {
        if budget.exhausted() {
            complete = false;
            break;
        }
        let (rowid, id, model, provider, at, observed, input, output, read, write, requests) =
            row.map_err(|_| "Hermes 计量元数据无效")?;
        budget.remaining = budget
            .remaining
            .saturating_sub((id.len() + model.len() + provider.len() + 128) as u64);
        let key = parser::hash(format!("hermes:{id}:{rowid}"));
        if file.events.len() >= 100000 && !file.events.contains_key(&key) {
            budget.partial = true;
            complete = false;
            break;
        }
        file.pending_keys.remove(&key);
        // Hermes canonical counters already exclude cache buckets from input;
        // reasoning_tokens is part of output and must not be added again.
        if let Some(mut event) = parser::event(
            &SourceKind::Hermes,
            format!("{id}:{rowid}"),
            at,
            &provider,
            &model,
            Tokens {
                input,
                output,
                read,
                write,
            },
            true,
        ) {
            event.requests = requests;
            event.session_aggregate = true;
            event.observed_at = Some(observed);
            upsert(&mut file.events, event);
        } else {
            file.events.remove(&key);
        }
        cache
            .sql
            .insert("hermes:rowid".into(), (rowid, String::new()));
        count += 1;
    }
    if count == 5000 {
        complete = false;
        budget.partial = true;
    }
    if complete {
        for key in std::mem::take(&mut file.pending_keys) {
            file.events.remove(&key);
        }
        cache.sql.insert("hermes:rowid".into(), (0, String::new()));
    }
    file.history_complete = complete;
    Ok(())
}
