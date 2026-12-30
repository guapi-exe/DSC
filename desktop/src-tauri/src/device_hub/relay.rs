use super::*;
use crate::{network, streaming::StreamingTarget};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    time::{Duration, Instant},
};
use tauri::Manager;
#[derive(Default)]
pub(crate) struct Relay {
    started: HashSet<String>,
    attempts: HashMap<String, (Instant, u8)>,
    owner: String,
    beat: Option<Instant>,
    resume_attempt: Option<Instant>,
    session: String,
    observed: Option<(String, Options)>,
    worker: Option<tauri::async_runtime::JoinHandle<Vec<Notice>>>,
    events: VecDeque<Notice>,
    watch: std::sync::Arc<std::sync::Mutex<Watch>>,
    last: Option<Instant>,
    epoch: u64,
    last_notice: Option<Instant>,
    tasks: super::task_link::Link,
}
type Notice = (&'static str, String);
pub(super) async fn deliver(t: &StreamingTarget, mut v: Value) -> bool {
    let Ok(base) = network::device_url(&t.address) else {
        return false;
    };
    v["deviceId"] = json!(&t.device_id);
    matches!(tokio::time::timeout(Duration::from_secs(2),network::request(&base,&t.token,Method::POST,"/v1/desk-hub",Some(v))).await,Ok(Ok(x)) if x["ok"]==true)
}
impl Relay {
    fn can_resume(&self, id: &str, smart: bool, status: &Value) -> bool {
        smart && self.session == id && self.beat.is_some() && !self.owner.is_empty()
            && status["mode"] == "cards" && status["hubActive"] == false
            && status["hubReady"] == true && status["hubResumable"] == true
    }
    fn forget_session(&mut self) {
        self.beat = None;
        self.resume_attempt = None;
        self.session.clear();
        self.owner.clear();
    }
    pub(crate) async fn tick(
        &mut self,
        app: &tauri::AppHandle,
        b: &Backend,
        t: &StreamingTarget,
        status: &Value,
    ) -> Option<String> {
        if status["hubVersion"] != 1 {
            access::disconnect();
            return None;
        }
        let id = &t.device_id;
        let prefs = prefs(b, id).ok()?;
        let manager = app.state::<StreamingState>();
        if !prefs.smart {
            self.started.remove(id);
            self.attempts.remove(id);
        }
        if !self.session.is_empty() && self.session != *id {
            self.forget_session();
        }
        if self.session == *id && self.beat.is_some() {
            // A timeout and an explicit return both show cards. Only the former
            // permits the previous owner to re-enter, once the old sender exits.
            if self.can_resume(id, prefs.smart, status) {
                if let Ok(m) = manager.0.try_lock() {
                    if m.hub_cancelled(id) { self.forget_session(); }
                }
                if self.beat.is_some() && self.resume_attempt.is_none_or(|at| at.elapsed() >= Duration::from_secs(8)) {
                    let lane = manager.0.try_lock().ok().and_then(|m| m.hub_lane(t, status["system"]["usbConnected"] == true));
                    if let Some(lane) = lane.filter(|name| t.capabilities.iter().any(|c| c == &format!("mode.{name}"))) {
                        self.resume_attempt = Some(Instant::now());
                        if deliver(t, json!({"action":"resume","owner":self.owner,"mode":lane})).await {
                            self.beat = Some(Instant::now());
                            self.resume_attempt = None;
                            return Some(lane.into());
                        }
                    }
                }
            } else if status["mode"] == "cards" || status["hubActive"] != true {
                self.forget_session();
            } else if !prefs.smart {
                if deliver(t, json!({"action":"leave","owner":self.owner})).await {
                    self.forget_session();
                    return Some("cards".into());
                }
            } else if self.beat.is_some_and(|at| at.elapsed() >= Duration::from_secs(6)) {
                let running = manager.0.try_lock().ok().filter(|m| m.hub_running(id)).map(|m|m.hub_receiving(id));
                if let Some(receiving) = running {
                    if deliver(t, json!({"action":"alive","owner":self.owner,"receiving":receiving})).await {
                        self.beat = Some(Instant::now());
                    }
                }
            }
        }
        if prefs.smart && !self.started.contains(id) {
            // A manually active screen belongs to the user. Never adopt that session.
            if status["mode"] != "cards" {
                self.started.insert(id.clone());
            } else if status["hubReady"] == true
                && self
                    .attempts
                    .get(id)
                    .is_none_or(|(at, n)| *n < 3 && at.elapsed() >= Duration::from_secs(15))
            {
                // A missing sender or a temporary USB failure must not block notifications.
                let lane = manager
                    .0
                    .try_lock()
                    .ok()
                    .and_then(|m| m.hub_lane(t, status["system"]["usbConnected"] == true));
                if let Some(lane) =
                    lane.filter(|name| t.capabilities.iter().any(|c| c == &format!("mode.{name}")))
                {
                    self.owner = format!(
                        "host-{}-{}",
                        std::process::id(),
                        chrono::Utc::now().timestamp_micros()
                    );
                    let attempt = self
                        .attempts
                        .entry(id.clone())
                        .or_insert((Instant::now(), 0));
                    *attempt = (Instant::now(), attempt.1 + 1);
                    if deliver(t, json!({"action":"enter","owner":self.owner,"mode":lane})).await {
                        self.started.insert(id.clone());
                        self.beat = Some(Instant::now());
                        self.session = id.clone();
                        return Some(lane.into());
                    }
                }
            }
        }
        let (epoch, message) = access::pulse(b, id, prefs);
        if self.epoch != epoch || self
            .observed
            .as_ref()
            .is_none_or(|(prev, opts)| prev != id || *opts != prefs)
        {
            self.epoch = epoch;
            self.observed = Some((id.clone(), prefs));
            self.worker = None;
            self.events.clear();
            self.watch = Default::default();
            self.tasks = Default::default();
            self.last = None;
        }
        if let Some(message) = message {
            self.events.push_back(message);
            self.events.truncate(8);
        }
        let available=self.last_notice.is_none_or(|t|t.elapsed()>=Duration::from_millis(850));
        if self.tasks.tick(b,t,status,prefs,available).await { self.last_notice=Some(Instant::now()); }
        let watch_enabled = (cfg!(windows) && prefs.computer) || prefs.printing || prefs.downloads;
        if !watch_enabled && self.events.is_empty() {
            return None;
        }
        if self
            .worker
            .as_ref()
            .is_some_and(|w| w.inner().is_finished())
        {
            if let Some(w) = self.worker.take() {
                if let Ok(events) = w.await {
                    self.events.extend(events);
                    self.events.truncate(8);
                }
            }
        }
        if watch_enabled && self.worker.is_none()
            && self
                .last
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(4))
        {
            let printers = if prefs.printing {
                app.state::<PrinterManager>().hub_states().await
            } else {
                vec![]
            };
            let watch = self.watch.clone();
            self.last = Some(Instant::now());
            self.worker = Some(tauri::async_runtime::spawn_blocking(move || {
                watch
                    .lock()
                    .map(|mut w| w.collect(prefs, printers))
                    .unwrap_or_default()
            }));
        }
        if self.last_notice.is_some_and(|t|t.elapsed() < Duration::from_millis(850)) {
            return None;
        }
        if let Some((title, message)) = self.events.pop_front() {
            self.last_notice = Some(Instant::now());
            let _ = deliver(
                t,
                json!({"action":"notice","title":title,"message":message}),
            )
            .await;
        }
        None
    }
}
#[derive(Default)]
struct Watch {
    printing: HashSet<String>,
    downloads: HashMap<PathBuf, (u64, bool)>,
    #[cfg(windows)]
    toasts: HashSet<(i64, u32)>,
    initialized: bool,
    after: i64,
}
impl Watch {
    fn collect(&mut self, prefs: Options, printers: Vec<(String, String)>) -> Vec<Notice> {
        let mut events = Vec::new();
        let now = chrono::Utc::now();
        for (id, state) in printers {
            match state.as_str() {
                "printing" | "paused" => {
                    self.printing.insert(id);
                }
                "complete" if self.printing.remove(&id) => {
                    events.push(("打印完成", "电脑上的打印任务已完成".into()))
                }
                "idle" | "error" => {
                    self.printing.remove(&id);
                }
                _ => (),
            }
        }
        if prefs.downloads {
            if let Some(dir) = dirs::download_dir() {
                if self.downloads(&dir) {
                    events.push(("下载完成", "下载文件夹有新文件".into()))
                }
            }
        }
        #[cfg(windows)]
        if prefs.computer {
            let mut ids = HashSet::new();
            for (time, id, app) in access::toasts() {
                ids.insert((time, id));
                if self.initialized
                    && time >= self.after - 1500
                    && !self.toasts.contains(&(time, id))
                    && events.len() < 5
                {
                    events.push(("电脑通知", format!("{app} 有一条新通知")))
                }
            }
            self.toasts = ids;
        }
        self.initialized = true;
        self.after = now.timestamp_millis();
        events
    }
    fn downloads(&mut self, dir: &Path) -> bool {
        let Ok(entries) = fs::read_dir(dir) else {
            return false;
        };
        let mut next = HashMap::new();
        let mut done = false;
        for e in entries.flatten().take(4096) {
            let file = e.path();
            let name = e.file_name().to_string_lossy().to_lowercase();
            if name.starts_with('.')
                || [
                    ".crdownload",
                    ".part",
                    ".tmp",
                    ".download",
                    ".aria2",
                    ".downloading",
                ]
                .iter()
                .any(|s| name.ends_with(s))
            {
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_file() || meta.is_symlink() {
                continue;
            }
            let length = meta.len();
            let mut pending = self.initialized;
            if let Some(&(before, old)) = self.downloads.get(&file) {
                pending = old;
                if old && before == length && length > 0 {
                    done = true;
                    pending = false
                }
            }
            next.insert(file, (length, pending));
        }
        self.downloads = next;
        done
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wake_requires_this_computers_previous_smart_session_and_explicit_screen_permission() {
        let mut r=Relay::default();
        let mut status=json!({"mode":"cards","hubReady":true,"hubActive":false,"hubResumable":true});
        assert!(!r.can_resume("a",true,&status));
        r.session="a".into();r.owner="previous-session".into();r.beat=Some(Instant::now());
        assert!(r.can_resume("a",true,&status));
        assert!(!r.can_resume("b",true,&status));
        assert!(!r.can_resume("a",false,&status));
        status["hubResumable"]=Value::Null;
        assert!(!r.can_resume("a",true,&status));
        status["hubResumable"]=json!(true);status["hubReady"]=json!(false);
        assert!(!r.can_resume("a",true,&status));
        r.forget_session();status["hubReady"]=json!(true);
        assert!(!r.can_resume("a",true,&status));
    }
    #[test]
    fn new_downloads_only_after_they_stop_growing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let mut watch = Watch::default();
        fs::write(path.join("old"), b"before").unwrap();
        assert!(!watch.downloads(path));
        watch.initialized = true;
        fs::write(path.join("new.part"), b"step1").unwrap();
        assert!(!watch.downloads(path));
        assert!(!watch.downloads(path));
        fs::rename(path.join("new.part"), path.join("new")).unwrap();
        assert!(!watch.downloads(path));
        fs::write(path.join("new"), b"step1+step2").unwrap();
        assert!(!watch.downloads(path));
        assert!(watch.downloads(path));
        assert!(!watch.downloads(path));
    }
    #[test]
    fn printer_requires_a_live_job_and_notifies_once() {
        let mut w = Watch::default();
        let mut count = |status: &str| {
            w.collect(
                Options {
                    printing: true,
                    ..Default::default()
                },
                vec![("machine".into(), status.into())],
            )
            .len()
        };
        assert_eq!(
            ["complete", "printing", "paused", "complete", "complete"].map(&mut count),
            [0, 0, 0, 1, 0]
        );
    }
}
