//! Live turns are distinct from usage deltas: billing events never finish tasks.
//! Keep cursors and display-safe metadata in memory, never in the usage index.
mod events;
mod files;
mod opencode;
#[cfg(test)]
mod tests;
use super::{parser::hash, SourceKind as Kind, UsageSource};
use events::Change;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Instant,
};
const DAY: i64 = 86_400_000;
const ACTIVE_MS: i64 = 180_000;
const MAX_ROWS: usize = 12;
const MAX_FILES: usize = 32;
const MASK: &str = "未显示标题";

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum Phase {
    Running,
    Waiting,
    Done,
    Failed,
    Stopped,
    Unknown,
}
impl Phase {
    fn active(self) -> bool {
        matches!(self, Self::Running | Self::Waiting)
    }
    fn key(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Waiting => "input",
            Self::Done => "done",
            Self::Failed => "error",
            Self::Stopped => "stopped",
            Self::Unknown => "unknown",
        }
    }
}
fn name(kind: &Kind) -> &'static str {
    match kind {
        Kind::Codex => "Codex",
        Kind::Claude => "Claude Code",
        Kind::Gemini => "Gemini CLI",
        Kind::Copilot => "Copilot CLI",
        Kind::Opencode => "OpenCode",
        _ => "",
    }
}
fn safe_title(input: &str) -> String {
    // No tool parameters, role blocks, multi-line text, paths or credentials.
    let raw = input.trim();
    let raw =
        if raw.starts_with("# Files mentioned by the user") || raw.starts_with("## My request:") {
            raw.rsplit_once("## My request:")
                .map_or("", |(_, text)| text.trim())
        } else {
            raw
        };
    let mut first = raw
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .trim_matches(&['*', '#', ' '][..]);
    // Strip a standalone drive path prefix only. If the path might contain
    // spaces or is embedded in free text, keep the conservative mask below.
    if let Some((prefix, rest)) = first.split_once(char::is_whitespace) {
        if prefix.as_bytes().get(1..3) == Some(b":\\")
            && prefix.as_bytes()[0].is_ascii_alphabetic()
            && rest
                .trim_start()
                .starts_with(|c: char| ('\u{4e00}'..='\u{9fff}').contains(&c))
        {
            first = rest.trim_start();
        }
    }
    if first.is_empty()
        || first.starts_with('<')
        || first.starts_with('[')
        || first.starts_with('{')
        || first.starts_with("Files mentioned")
        || first.starts_with("AGENTS.md")
    {
        return String::new();
    }
    let lower = first.chars().take(240).collect::<String>().to_lowercase();
    if [
        "password",
        "token=",
        "token:",
        "access_token",
        "api key",
        "api_key",
        "apikey",
        "api-key",
        "authorization",
        "secret",
        "bearer ",
        "sk-",
        "ghp_",
        "github_pat_",
        "-----begin",
        "ssh-",
        "cookie",
        "验证码",
        "密码",
        "访问码",
        "令牌",
        "密钥",
        "私钥",
        "口令",
        "配对码",
        "@",
        "http:",
        "https:",
        "www.",
        "/",
        "\\",
        "=",
        "\u{202e}",
    ]
    .iter()
    .any(|k| lower.contains(k))
        || lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|x| x.len() >= 24 || x.len() >= 6 && x.bytes().all(|b| b.is_ascii_digit()))
    {
        return MASK.into();
    }
    let clean:String=first.chars().filter(|c|!c.is_control()&&!matches!(*c,'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')).take(41).collect();
    if clean.chars().count() > 40 {
        format!("{}…", clean.chars().take(39).collect::<String>())
    } else {
        clean
    }
}
fn tag(text: impl AsRef<[u8]>) -> String {
    hash(text)[..16].into()
}
#[derive(Clone, Debug)]
struct Task {
    id: String,
    agent: &'static str,
    title: String,
    step: &'static str,
    phase: Phase,
    start: i64,
    last: i64,
    transition: i64,
    pending: Option<(String, bool)>,
    attributed: bool,
}
impl Task {
    fn new(file: &str, agent: &'static str, turn: &str, at: i64) -> Self {
        Self {
            id: tag(format!("{file}:{turn}")),
            agent,
            title: String::new(),
            step: "处理中",
            phase: Phase::Running,
            start: at,
            last: at,
            transition: at,
            pending: None,
            attributed: false,
        }
    }
    fn display_title(&self, titles: bool) -> String {
        if !titles || self.title.is_empty() || self.title == MASK {
            format!("任务 · {}", &self.id[..5])
        } else {
            self.title.clone()
        }
    }
    fn phase_at(&self, now: i64) -> Phase {
        if self.phase == Phase::Running && now - self.last > ACTIVE_MS {
            Phase::Unknown
        } else {
            self.phase
        }
    }
    fn row(&self, now: i64, titles: bool) -> Value {
        let phase = self.phase_at(now);
        json!({"id":self.id,"agent":self.agent,"title":self.display_title(titles),"phase":phase.key(),
            "step":if phase==Phase::Unknown{"等待新事件"}else{self.step},"start":self.start/1000,"last":self.last/1000,"changed":self.transition/1000})
    }
}

#[derive(Default)]
struct Session {
    child: bool,
    turn: String,
    task: Option<Task>,
    previous: VecDeque<Task>,
}
impl Session {
    fn begin(&mut self, file: &str, agent: &'static str, turn: &str, at: i64) {
        self.turn = turn.to_owned();
        if let Some(old) = self.task.replace(Task::new(file, agent, turn, at)) {
            if !old.phase.active() && old.attributed {
                self.previous.push_front(old);
                self.previous.truncate(3);
            }
        }
    }
    fn accept(&mut self, file: &str, kind: &Kind, event: Change<'_>, at: i64) {
        use Change::*;
        if self.child {
            return;
        }
        let agent = name(kind);
        if matches!(event, Subagent) {
            self.child = true;
            self.task = None;
            self.previous.clear();
            return;
        }
        if self.task.as_ref().is_some_and(|x| at < x.last) {
            return;
        }
        if let Start(id) = event {
            let turn = if id.is_empty() {
                at.to_string()
            } else {
                tag(id)
            };
            if self.turn != turn {
                self.begin(file, agent, &turn, at)
            }
            self.task.as_mut().unwrap().attributed = true;
            return;
        }
        if let User(prompt) = event {
            let title = safe_title(prompt);
            if title.is_empty() {
                return;
            }
            if self
                .task
                .as_ref()
                .is_some_and(|t| t.phase == Phase::Waiting)
            {
                self.resume(at);
                return;
            }
            if self.task.as_ref().is_none_or(|t| {
                !t.phase.active() || *kind != Kind::Codex && !t.title.is_empty() && t.title != title
            }) {
                self.begin(file, agent, &at.to_string(), at);
            }
            let t = self.task.as_mut().unwrap();
            if t.title.is_empty() || t.title == MASK {
                t.title = title;
            }
            t.last = at;
            t.attributed = true;
            return;
        }
        if self.task.is_none() {
            if !matches!(event, Wait(..) | Working(..) | Stop(..)) {
                return;
            }
            self.begin(file, agent, &at.to_string(), at);
        }
        let t = self.task.as_mut().unwrap();
        if let Title(s) = event {
            let title = safe_title(s);
            if !title.is_empty() {
                t.title = title;
            }
            return;
        }
        if !t.phase.active() {
            return;
        }
        match event {
            Working(step) => {
                if t.phase == Phase::Running {
                    t.last = at;
                    if step != "处理中" {
                        t.step = step;
                    }
                }
            }
            Wait(id, step, async_reply) => {
                let request = if id.is_empty() {
                    String::new()
                } else {
                    tag(id)
                };
                if t.pending.as_ref().is_some_and(|(prev, _)| prev == &request) {
                    return;
                }
                t.phase = Phase::Waiting;
                t.pending = Some((request, async_reply));
                t.step = step;
                t.transition = at;
                t.last = at;
                t.attributed = true;
            }
            Reply(id) => {
                if t.pending.as_ref().is_some_and(|(prev, asynchronous)| {
                    id.is_empty() || (!asynchronous && (prev.is_empty() || *prev == tag(id)))
                }) {
                    self.resume(at);
                }
            }
            Stop(phase) => {
                t.step = match phase {
                    Phase::Stopped => "已中止",
                    Phase::Failed => "执行失败",
                    _ => "已完成",
                };
                t.last = at;
                t.transition = at;
                t.pending = None;
                t.phase = phase;
            }
            _ => {}
        }
    }
    fn resume(&mut self, at: i64) {
        if let Some(t) = &mut self.task {
            t.last = at;
            t.transition = at;
            t.phase = Phase::Running;
            t.step = "继续处理";
            t.pending = None;
        }
    }
}

#[derive(Default)]
pub(crate) struct Tracker {
    sources: Vec<(String, Kind, PathBuf)>,
    paths: Vec<(PathBuf, Kind)>,
    cursors: HashMap<PathBuf, files::Cursor>,
    dbs: HashMap<PathBuf, ((u128, u128), Vec<Task>)>,
    last_discovery: i64,
    last_poll: i64,
    unavailable: bool,
    announced: VecDeque<String>,
}
#[derive(Debug)]
pub(crate) struct Notification {
    pub task_id: String,
    pub key: String,
    pub title: &'static str,
    pub body: String,
    pub tone: &'static str,
    pub time: i64,
}
#[derive(Default)]
pub(crate) struct Update {
    pub board: Value,
    pub notices: Vec<Notification>,
}
// Scoped by the paired screen. Never expose a prior computer's snapshot to
// another device, drafts, third-party cards or the persistent state file.
static PREVIEW: Mutex<Option<(String, Instant, Value)>> = Mutex::new(None);
pub(crate) fn forget() {
    if let Ok(mut cache) = PREVIEW.lock() {
        *cache = None;
    }
}
pub(crate) fn publish(device: &str, snapshot: Value) {
    if let Ok(mut cache) = PREVIEW.lock() {
        *cache = Some((device.into(), Instant::now(), snapshot));
    }
}
pub(crate) fn preview(device: &str) -> Option<Value> {
    let cache = PREVIEW.lock().ok()?;
    let (id, stamp, value) = cache.as_ref()?;
    if device != id || stamp.elapsed().as_secs() >= 600 {
        return None;
    }
    let mut copy = value.clone();
    copy["age"] = json!(stamp.elapsed().as_secs());
    Some(copy)
}
impl Tracker {
    pub fn poll(&mut self, root: &Path, titles: bool, alerts: bool) -> Update {
        let Ok(sources) = super::configured_sources(root) else {
            *self = Self::default();
            return Update {
                board: json!({"status":"unavailable","items":[],"sources":[],"now":chrono::Utc::now().timestamp()}),
                ..Update::default()
            };
        };
        self.scan(
            sources,
            chrono::Utc::now().timestamp_millis(),
            titles,
            alerts,
        )
    }
    fn scan(&mut self, sources: Vec<UsageSource>, now: i64, titles: bool, alerts: bool) -> Update {
        let sources: Vec<_> = sources
            .into_iter()
            .filter(|s| s.enabled && !name(&s.kind).is_empty() && Path::new(&s.path).is_absolute())
            .map(|s| (s.id, s.kind, PathBuf::from(s.path)))
            .collect();
        if self.sources != sources {
            *self = Self {
                sources,
                ..Self::default()
            };
        }
        if self.last_discovery == 0 || !(0..8000).contains(&(now - self.last_discovery)) {
            let mut budget = super::scan::Budget::new();
            self.unavailable = false;
            self.paths.clear();
            for (_, kind, p) in &self.sources {
                match super::scan::discover(p, kind, &mut budget) {
                    Ok(paths) => self.paths.extend(
                        paths
                            .into_iter()
                            .filter(|p| !p.components().any(|c| c.as_os_str() == "subagents"))
                            .map(|p| (p, kind.clone())),
                    ),
                    Err(_) => self.unavailable = true,
                }
            }
            self.unavailable |= budget.partial;
            self.last_discovery = now;
        }
        let mut files = Vec::new();
        let mut tasks = Vec::new();
        let mut partial = self.unavailable;
        let mut seen = std::collections::HashSet::new();
        for (path, kind) in &self.paths {
            if !seen.insert(path) {
                continue;
            }
            let Ok((_, modified)) = files::stat(path) else {
                partial = true;
                continue;
            };
            if *kind == Kind::Opencode {
                let mut wal = path.as_os_str().to_owned();
                wal.push("-wal");
                let stamp = (modified, files::stat(Path::new(&wal)).map_or(0, |p| p.1));
                if self.dbs.get(path).is_none_or(|(s, _)| *s != stamp) {
                    match opencode::read(path, now) {
                        Ok(values) => {
                            self.dbs.insert(path.clone(), (stamp, values));
                        }
                        Err(_) => {
                            partial = true;
                            continue;
                        }
                    }
                }
                tasks.extend(self.dbs[path].1.iter().cloned());
            } else if modified / 1_000_000 >= (now - DAY) as u128 {
                files.push((modified, path, kind));
            }
        }
        files.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
        files.truncate(MAX_FILES);
        self.cursors.retain(|p, _| files.iter().any(|f| f.1 == p));
        let mut budget = 64 * 1024 * 1024;
        for (_, p, kind) in files {
            let c = self.cursors.entry(p.clone()).or_default();
            let key = tag(p.as_os_str().as_encoded_bytes());
            if c.read(p, &key, kind, now, &mut budget).is_err() {
                partial = true;
                continue;
            }
            tasks.extend(
                c.session
                    .task
                    .iter()
                    .chain(c.session.previous.iter())
                    .cloned(),
            );
        }
        tasks.retain(|t| t.last >= now - DAY && t.last <= now + 3000);
        tasks.sort_by_key(|t| {
            (
                match t.phase_at(now) {
                    Phase::Waiting => 0,
                    Phase::Running => 1,
                    Phase::Unknown => 3,
                    _ => 2,
                },
                std::cmp::Reverse(t.last),
            )
        });
        let mut ids = std::collections::HashSet::new();
        tasks.retain(|t| ids.insert(t.id.clone()));
        let mut notices = Vec::new();
        let armed = self.last_poll > 0 && (0..=30000).contains(&(now - self.last_poll));
        for t in &tasks {
            let (title, tone) = match t.phase {
                Phase::Done => ("AI 任务完成", "done"),
                Phase::Waiting => (
                    if t.step == "等待授权" {
                        "AI 等待授权"
                    } else {
                        "AI 等待输入"
                    },
                    "input",
                ),
                Phase::Failed => ("AI 任务失败", "error"),
                _ => continue,
            };
            let key = tag(format!(
                "{}:{}:{}",
                t.id,
                t.phase.key(),
                if t.phase == Phase::Waiting {
                    t.transition
                } else {
                    0
                }
            ));
            if self.announced.contains(&key) {
                continue;
            }
            self.announced.push_back(key.clone());
            if self.announced.len() > 512 {
                self.announced.pop_front();
            }
            if !alerts
                || !armed
                || !t.attributed
                || t.transition < self.last_poll - 12000
                || t.transition < now - 20000
                || t.transition > now + 3000
                || notices.len() >= 8
            {
                continue;
            }
            notices.push(Notification {
                task_id: t.id.clone(),
                key,
                title,
                tone,
                body: format!("{} · {}", t.agent, t.display_title(titles)),
                time: t.transition,
            });
        }
        self.last_poll = now;
        let mut labels = Vec::new();
        for (_, kind, _) in &self.sources {
            let label = name(kind);
            if !labels.contains(&label) {
                labels.push(label);
            }
        }
        let status = if labels.is_empty() {
            "disabled"
        } else if partial && self.paths.is_empty() {
            "unavailable"
        } else if partial {
            "partial"
        } else {
            "ok"
        };
        let rows: Vec<_> = tasks
            .iter()
            .take(MAX_ROWS)
            .map(|t| t.row(now, titles))
            .collect();
        Update {
            board: json!({"status":status,"sources":labels,"items":rows,"now":now/1000}),
            notices,
        }
    }
}
