use super::{events, Change, Kind, Session, DAY};
use serde_json::Value;
use std::{
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};
const TAIL: u64 = 512 * 1024;
const MAX_LINE: usize = 96 * 1024;
const MAX_WINDOW: u64 = 2 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Cursor {
    pub session: Session,
    pub len: u64,
    pub modified: u128,
    line: Vec<u8>,
    skip: bool,
}
fn timestamp(v: &Value) -> Option<i64> {
    if let Some(n) = v.as_i64() {
        return Some(if n < 10_000_000_000 {
            n.saturating_mul(1000)
        } else {
            n
        });
    }
    chrono::DateTime::parse_from_rfc3339(v.as_str()?)
        .ok()
        .map(|x| x.timestamp_millis())
}
fn parse_row(session: &mut Session, file: &str, kind: &Kind, v: &Value, now: i64) {
    let Some(at) = timestamp(&v["timestamp"]).or_else(|| timestamp(&v["createdAt"])) else {
        return;
    };
    if at < now - DAY || at > now + 3000 {
        return;
    }
    if let Some(event) = events::change(kind, v) {
        session.accept(file, kind, event, at.min(now));
    }
}
fn parse_lines(state: &mut Cursor, file: &str, kind: &Kind, bytes: &[u8], now: i64) {
    for part in bytes.split_inclusive(|b| *b == b'\n') {
        if state.line.len() + part.len() > MAX_LINE {
            state.skip = true;
        }
        if !state.skip {
            state.line.extend_from_slice(part);
        }
        if part.last() != Some(&b'\n') {
            continue;
        }
        if !state.skip {
            let line = &state.line;
            if let Ok(v) = serde_json::from_slice::<Value>(line) {
                parse_row(&mut state.session, file, kind, &v, now);
            }
        }
        state.skip = false;
        state.line.clear();
    }
    if state.line.capacity() > 8192 && state.line.is_empty() {
        state.line = Vec::new();
    }
}
fn read_at(f: &mut fs::File, at: u64, n: u64) -> io::Result<Vec<u8>> {
    f.seek(SeekFrom::Start(at))?;
    let mut bytes = Vec::with_capacity(n as usize);
    f.take(n).read_to_end(&mut bytes)?;
    Ok(bytes)
}
// A single context record can exceed 10 MiB. On a cold open only, search
// backwards for a turn boundary in bounded chunks. Don't decode tool output.
fn seed_codex(
    f: &mut fs::File,
    state: &mut Cursor,
    key: &str,
    offset: u64,
    now: i64,
    budget: &mut u64,
) -> io::Result<()> {
    let mut end = offset;
    let mut pending = Vec::new();
    let mut stop = false;
    let mut chunks = 0;
    while end > 0 && chunks < 64 && !stop && *budget > 0 {
        let size = end.min(1024 * 1024).min(*budget);
        let start = end - size;
        let bytes = read_at(f, start, size)?;
        *budget -= size;
        chunks += 1;
        let mut cut = None;
        for line in bytes.rsplit(|b| *b == b'\n') {
            if line.len() > MAX_LINE {
                continue;
            }
            let Ok(prefix) = std::str::from_utf8(&line[..line.len().min(240)])
                .or_else(|_| std::str::from_utf8(line))
            else {
                continue;
            };
            if ![
                "task_started",
                "turn_started",
                "task_complete",
                "turn_complete",
                "turn_aborted",
                "user_message",
                "\"role\":\"user\"",
                "request_user_input",
            ]
            .iter()
            .any(|x| prefix.contains(x))
            {
                continue;
            }
            let Ok(v) = serde_json::from_slice::<Value>(line) else {
                continue;
            };
            if matches!(
                events::change(&Kind::Codex, &v),
                Some(Change::Start(_) | Change::Stop(_))
            ) {
                stop = true;
            }
            if pending.len() < 30 || stop {
                pending.push(v);
            }
            if stop {
                break;
            }
        }
        if start > 0 {
            cut = bytes
                .iter()
                .position(|b| *b == b'\n')
                .filter(|n| *n > 0 && *n < MAX_LINE);
        }
        end = start + cut.unwrap_or(0) as u64;
        if end >= offset || end >= start + size {
            break;
        }
    }
    for v in pending.iter().rev() {
        parse_row(&mut state.session, key, &Kind::Codex, v, now);
    }
    Ok(())
}
pub(super) fn stat(path: &Path) -> io::Result<(u64, u128)> {
    let m = fs::symlink_metadata(path)?;
    if !m.is_file() || m.is_symlink() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok((
        m.len(),
        m.modified()?
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    ))
}
impl Cursor {
    pub fn read(
        &mut self,
        path: &Path,
        key: &str,
        kind: &Kind,
        now: i64,
        budget: &mut u64,
    ) -> io::Result<()> {
        let (len, stamp) = stat(path)?;
        if self.len == len && self.modified == stamp {
            return Ok(());
        }
        let mut f = crate::store::open_regular(path)?;
        if path.extension().is_some_and(|x| x == "json") && *kind == Kind::Gemini {
            if len > 8 * 1024 * 1024 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let root: Value = serde_json::from_slice(&read_at(&mut f, 0, len)?)
                .map_err(|_| io::ErrorKind::InvalidData)?;
            let rows = root["messages"]
                .as_array()
                .ok_or(io::ErrorKind::InvalidData)?;
            let mut session = Session::default();
            for row in rows.iter().skip(rows.len().saturating_sub(64)) {
                parse_row(&mut session, key, kind, row, now);
            }
            self.session = session;
            self.len = len;
            self.modified = stamp;
            return Ok(());
        }
        let reset = self.modified == 0 || self.len >= len;
        if reset {
            *self = Self::default();
        }
        let backfill = self.len == 0 || len - self.len > MAX_WINDOW;
        let start = if backfill {
            len.saturating_sub(TAIL)
        } else {
            self.len
        };
        if reset && start > 0 && *kind == Kind::Codex {
            let head = read_at(&mut f, 0, start.min(128 * 1024))?;
            let first = head.split(|c| *c == b'\n').next().unwrap_or_default();
            if let Ok(v) = serde_json::from_slice::<Value>(first) {
                self.session.child = matches!(events::change(kind, &v), Some(Change::Subagent));
            }
        }
        if start != self.len && !self.session.child {
            self.line.clear();
            self.skip = read_at(&mut f, start - 1, 1)? != b"\n";
            if *kind == Kind::Codex {
                seed_codex(&mut f, self, key, start, now, budget)?;
            }
        }
        if !self.session.child {
            let bytes = read_at(&mut f, start, len - start)?;
            if bytes.len() as u64 != len - start {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            parse_lines(self, key, kind, &bytes, now);
        }
        self.len = len;
        self.modified = stamp;
        Ok(())
    }
}
