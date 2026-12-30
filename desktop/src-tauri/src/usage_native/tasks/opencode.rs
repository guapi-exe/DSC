use super::{safe_title, tag, Kind, Phase, Task, DAY};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use std::{path::Path, time::Duration};

// Restrict SQL to metadata: no message text, tool arguments or tool results.
pub(super) fn read(path: &Path, now: i64) -> rusqlite::Result<Vec<Task>> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.busy_timeout(Duration::from_millis(80))?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; BEGIN")?;
    let mut sessions=db.prepare("SELECT id,substr(title,1,200) FROM session WHERE time_updated >= ?1 AND parent_id IS NULL AND time_archived IS NULL ORDER BY time_updated DESC LIMIT 12")?;
    let mut latest=db.prepare("SELECT id,time_created,time_updated,json_extract(data,'$.role'),json_extract(data,'$.finish'),json_extract(data,'$.parentID'),json_extract(data,'$.error.name') FROM message WHERE session_id=?1 ORDER BY time_created DESC,id DESC LIMIT 1")?;
    let mut pending=db.prepare("SELECT time_created FROM part WHERE message_id=?1 AND json_extract(data,'$.type')='tool' AND json_extract(data,'$.tool')='question' AND json_extract(data,'$.state.status')='running' ORDER BY id DESC LIMIT 1")?;
    let mut result = Vec::new();
    let mut rows = sessions.query([now - DAY])?;
    while let Some(r) = rows.next()? {
        let id = r.get::<_, String>(0)?;
        let mut stmt = latest.query([&id])?;
        let Some(m) = stmt.next()? else {
            continue;
        };
        let mid = m.get::<_, String>(0)?;
        let created = m.get::<_, i64>(1)?;
        let at = m.get::<_, i64>(2)?;
        if !(now - DAY..=now + 3000).contains(&at) {
            continue;
        }
        let role = m.get::<_, String>(3)?;
        let finish = m.get::<_, Option<String>>(4)?.unwrap_or_default();
        let parent = m
            .get::<_, Option<String>>(5)?
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| mid.clone());
        let error = m.get::<_, Option<String>>(6)?;
        let mut task = Task::new(
            &tag(id.as_bytes()),
            super::name(&Kind::Opencode),
            &parent,
            created,
        );
        task.start = db
            .query_row(
                "SELECT time_created FROM message WHERE id=?1 AND session_id=?2",
                [&parent, &id],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .unwrap_or(created);
        task.attributed = true;
        task.title = safe_title(&r.get::<_, String>(1)?);
        task.last = at;
        task.transition = at;
        if let Some(e) = error {
            (task.phase, task.step) = if e.contains("Abort") {
                (Phase::Stopped, "已中止")
            } else {
                (Phase::Failed, "执行失败")
            };
        } else if role == "assistant" && finish == "stop" {
            task.phase = Phase::Done;
            task.step = "已完成";
        } else if let Some(asked) = pending
            .query_row([&mid], |row| row.get::<_, i64>(0))
            .optional()?
        {
            task.phase = Phase::Waiting;
            task.step = "等待回答";
            task.transition = asked;
        } else if finish == "tool-calls" {
            task.step = "使用工具";
        }
        result.push(task);
    }
    Ok(result)
}
