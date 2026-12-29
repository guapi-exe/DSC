//! System reminders emit only the source application. A separate opt-in
//! capability accepts one explicit short local message through the existing
//! single-instance callback, never a command, URL or paired-device token.
mod helper;
#[cfg(target_os = "linux")]
mod linux;
use super::Backend;
use crate::model::Result;
use std::{
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
#[cfg(windows)]
use windows::UI::Notifications::Management::{
    UserNotificationListener as Listener, UserNotificationListenerAccessStatus as Access,
};
#[cfg(windows)]
pub(super) fn allowed() -> bool {
    Listener::Current()
        .and_then(|l| l.GetAccessStatus())
        .is_ok_and(|x| x == Access::Allowed)
}
#[cfg(not(any(windows, target_os = "linux")))]
pub(super) fn allowed() -> bool {
    false
}
#[tauri::command]
pub(crate) async fn hub_permission(app: tauri::AppHandle) -> Result<bool> {
    #[cfg(windows)]
    {
        let (tx, rx) = tokio::sync::oneshot::channel();
        app.run_on_main_thread(move || {
            match Listener::Current().and_then(|l| l.RequestAccessAsync()) {
                Ok(request) => {
                    tauri::async_runtime::spawn(async move {
                        let _ = tx.send(request.await.is_ok_and(|s| s == Access::Allowed));
                    });
                }
                Err(_) => {
                    let _ = tx.send(false);
                }
            }
        })
        .map_err(|_| "无法请求通知权限")?;
        rx.await.map_err(|_| "系统授权窗口已关闭".to_string())
    }
    #[cfg(target_os = "linux")]
    {
        let _ = app;
        tauri::async_runtime::spawn_blocking(linux::probe)
            .await
            .map_err(|_| "无法检查通知权限".to_string())?
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = app;
        Ok(false)
    }
}
#[cfg(windows)]
pub(super) fn toasts() -> Vec<(i64, u32, String)> {
    use windows::UI::Notifications::NotificationKinds;
    let mut out = Vec::new();
    if !allowed() {
        return out;
    }
    if let Ok(rows) = Listener::Current()
        .and_then(|l| l.GetNotificationsAsync(NotificationKinds::Toast))
        .and_then(|job| job.join())
    {
        for n in rows.into_iter().take(128) {
            if let (Ok(time), Ok(id), Ok(app)) = (
                n.CreationTime(),
                n.Id(),
                n.AppInfo()
                    .and_then(|x| x.DisplayInfo())
                    .and_then(|x| x.DisplayName()),
            ) {
                if let Some(label) = label(&app.to_string()) {
                    out.push((time.UniversalTime / 10_000 - 11_644_473_600_000, id, label));
                }
            }
        }
    }
    out
}

#[cfg(target_os = "linux")]
pub(super) fn allowed() -> bool {
    linux::allowed()
}

#[cfg(any(windows, target_os = "linux"))]
fn label(name: &str) -> Option<String> {
    let name: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(36)
        .collect();
    (!name.trim().is_empty() && !name.eq_ignore_ascii_case("DSC")).then_some(name)
}

// A lease is refreshed only by a successful authenticated /v1/system poll.
// Expiry cancels monitoring even when network errors prevent the next tick.
const LEASE: Duration = Duration::from_secs(8);
#[derive(Default)]
struct Session {
    epoch: u64,
    device: String,
    seen: Option<Instant>,
    helper: helper::Inbox,
    #[cfg(target_os = "linux")]
    computer: bool,
    #[cfg(target_os = "linux")]
    running: bool,
    #[cfg(target_os = "linux")]
    retry: Option<Instant>,
    #[cfg(target_os = "linux")]
    notice: Option<(Instant, String)>,
}
impl Session {
    fn clear(&mut self) {
        *self = Self {
            epoch: self.epoch.wrapping_add(1),
            ..Default::default()
        };
    }
    fn active(&self, now: Instant) -> bool {
        self.seen.is_some_and(|at| now.duration_since(at) < LEASE)
    }
}
fn session() -> std::sync::MutexGuard<'static, Session> {
    static SESSION: OnceLock<Mutex<Session>> = OnceLock::new();
    SESSION
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}
pub(crate) fn disconnect() {
    session().clear();
}

pub(super) fn configured(
    b: &Backend,
    id: &str,
    old_computer: bool,
    computer: bool,
    old_helper: bool,
    helper: bool,
) -> Result<()> {
    if helper != old_helper {
        let key = helper::rotate(b, id, helper)?;
        let mut state = session();
        state.clear();
        if helper {
            // Enabling has just confirmed this paired screen is online. Accept
            // an immediate test, without waiting for the next two-second poll.
            state.device = id.into();
            state.helper.key = key;
            state.seen = Some(Instant::now());
        }
    } else if old_computer != computer {
        disconnect();
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn hub_helper_command(
    backend: tauri::State<'_, Backend>,
    device_id: String,
) -> Result<String> {
    let _guard = backend.device_gate.lock().await;
    helper::template(&backend, &device_id)
}

pub(crate) fn helper_args(_app: &tauri::AppHandle, args: &[String]) -> bool {
    if !args.iter().any(|arg| arg == "--dsc-notice") {
        return false;
    }
    let now = Instant::now();
    let mut state = session();
    if state.active(now) {
        state.helper.accept(args, now);
    }
    true
}

#[cfg(target_os = "linux")]
fn monitor_event(epoch: u64, source: Option<String>, now: Instant) -> bool {
    let mut s = session();
    if s.epoch != epoch || !s.computer {
        return false;
    }
    if !s.active(now) {
        s.clear();
        return false;
    }
    if let Some(source) = source {
        s.notice = Some((now, source));
    }
    true
}
#[cfg(target_os = "linux")]
fn monitor_failed(epoch: u64) -> bool {
    let mut s = session();
    if s.epoch != epoch {
        return false;
    }
    s.running = false;
    s.retry = Some(Instant::now() + Duration::from_secs(60));
    true
}

pub(super) fn pulse(
    b: &Backend,
    id: &str,
    options: super::Options,
) -> (u64, Option<(&'static str, String)>) {
    let mut state = session();
    let now = Instant::now();
    if !state.active(now) || state.device != id || !options.helper && !state.helper.key.is_empty() {
        state.clear();
        state.device = id.to_string();
        if options.helper {
            // Backend::change holds the store lock when ending a session.
            // Do not take it while holding this lock or revive a revoked key.
            let epoch = state.epoch;
            drop(state);
            let key = helper::key(b, id).unwrap_or_default();
            state = session();
            if state.epoch != epoch {
                return (state.epoch, None);
            }
            state.helper.key = key;
        }
    }
    state.seen = Some(now);
    let epoch = state.epoch;
    #[cfg(target_os = "linux")]
    {
        state.computer = options.computer;
        if state.computer && !state.running && state.retry.is_none_or(|t| now >= t) {
            state.running = linux::start(epoch);
            state.retry = Some(now + Duration::from_secs(60));
        }
    }
    if options.helper {
        if let Some(message) = state.helper.take(now) {
            return (epoch, Some(("脚本提醒", message)));
        }
    }
    #[cfg(target_os = "linux")]
    if state.computer {
        if let Some((_, app)) = state
            .notice
            .take()
            .filter(|(at, _)| now.duration_since(*at) < LEASE)
        {
            return (epoch, Some(("电脑通知", format!("{app} 有一条新通知"))));
        }
    }
    (epoch, None)
}
