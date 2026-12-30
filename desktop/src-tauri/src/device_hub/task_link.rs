//! Paired, transient task snapshots; the notification channel still works on
//! earlier firmware. Scanning is kept off the device/streaming event loop.
use super::{relay::deliver, Options};
use crate::{streaming::StreamingTarget, usage_native::tasks, Backend};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
#[derive(Default)]
pub(super) struct Link {
    tracker: Arc<Mutex<tasks::Tracker>>,
    worker: Option<tauri::async_runtime::JoinHandle<tasks::Update>>,
    notices: VecDeque<tasks::Notification>,
    poll: Option<Instant>,
    sent: Option<(Instant, Value)>,
    mode: Option<(String, bool, bool, bool)>,
}
impl Link {
    pub async fn tick(
        &mut self,
        b: &Backend,
        t: &StreamingTarget,
        status: &Value,
        options: Options,
        free: bool,
    ) -> bool {
        let enabled = status["agentTasks"] == true;
        let mode = (
            t.device_id.clone(),
            enabled,
            options.hide_task_titles,
            options.ai,
        );
        if self.mode.as_ref() != Some(&mode) {
            // Drop queued alerts and in-flight results collected for a different
            // screen or privacy setting, including already answered prompts.
            *self = Self {
                mode: Some(mode),
                ..Self::default()
            };
            tasks::forget();
        }
        if !options.ai && !enabled {
            return false;
        }
        if self
            .worker
            .as_ref()
            .is_some_and(|w| w.inner().is_finished())
        {
            if let Some(w) = self.worker.take() {
                if let Ok(u) = w.await {
                    self.notices.retain(|n| {
                        n.tone != "input"
                            || u.board["items"].as_array().is_some_and(|rows| {
                                rows.iter().any(|item| {
                                    item["id"] == n.task_id
                                        && item["phase"] == "input"
                                        && item["changed"] == n.time / 1000
                                })
                            })
                    });
                    self.notices.extend(u.notices);
                    self.notices.truncate(12);
                    if enabled {
                        tasks::publish(&t.device_id, u.board.clone());
                        let mut comparable = u.board.clone();
                        comparable["now"] = Value::Null;
                        let changed = self.sent.as_ref().is_none_or(|(at, last)| {
                            *last != comparable || at.elapsed() >= Duration::from_secs(12)
                        });
                        if changed && deliver(t, json!({"action":"tasks","snapshot":u.board})).await
                        {
                            self.sent = Some((Instant::now(), comparable));
                        }
                    }
                }
            }
        }
        if self.worker.is_none()
            && self
                .poll
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(1800))
        {
            let Ok(folder) = b.lock().and_then(|s| {
                s.file
                    .parent()
                    .map(|v| v.to_owned())
                    .ok_or_else(|| "应用目录不可用".to_owned())
            }) else {
                return false;
            };
            self.poll = Some(Instant::now());
            let tracker = self.tracker.clone();
            self.worker = Some(tauri::async_runtime::spawn_blocking(move || {
                tracker
                    .lock()
                    .map(|mut w| w.poll(&folder, !options.hide_task_titles, options.ai))
                    .unwrap_or_default()
            }));
        }
        if !free {
            return false;
        }
        let now = chrono::Utc::now().timestamp_millis();
        self.notices.retain(|a| now - a.time <= 30000);
        if let Some(a) = self.notices.front() {
            let sent=deliver(t,json!({"action":"notice","title":a.title,"message":a.body,"tone":a.tone,"eventId":a.key})).await;
            if sent || status["agentTasks"].is_null() {
                self.notices.pop_front();
            }
            return true;
        }
        false
    }
}
