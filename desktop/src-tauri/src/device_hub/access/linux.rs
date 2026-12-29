//! A dedicated, opt-in observer in the user's desktop session. No system bus,
//! unfiltered fallback, notification history or registration as a daemon.
use super::Result;
use dbus::{blocking::Connection, Message, MessageType};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const PATH: &str = "/org/freedesktop/Notifications";
const SERVICE: &str = "org.freedesktop.Notifications";
const RULE: &str = concat!(
    "type='method_call',path='/org/freedesktop/Notifications',",
    "interface='org.freedesktop.Notifications',member='Notify'",
);
const TIMEOUT: Duration = Duration::from_millis(800);
static AVAILABLE: AtomicBool = AtomicBool::new(false);
pub(super) fn allowed() -> bool {
    AVAILABLE.load(Ordering::Acquire)
}

fn subscribe() -> Result<Connection> {
    let conn = Connection::new_session().map_err(|_| "未找到桌面会话总线，可改用脚本提醒")?;
    let proxy = conn.with_proxy("org.freedesktop.DBus", "/org/freedesktop/DBus", TIMEOUT);
    let (running,): (bool,) = proxy
        .method_call("org.freedesktop.DBus", "NameHasOwner", (SERVICE,))
        .map_err(|_| "无法检查桌面通知服务，可改用脚本提醒")?;
    if !running {
        return Err("桌面通知服务尚未运行，先发送一条桌面通知，或改用脚本提醒".into());
    }
    let _: () = proxy
        .method_call(
            "org.freedesktop.DBus.Monitoring",
            "BecomeMonitor",
            (vec![RULE], 0u32),
        )
        .map_err(|_| "当前桌面会话不允许通知监听，请改用脚本提醒")?;
    Ok(conn)
}

pub(super) fn probe() -> Result<bool> {
    // The temporary connection is dropped immediately, including on failure.
    let result = subscribe().map(|_| true);
    AVAILABLE.store(result.is_ok(), Ordering::Release);
    result
}

fn source(m: &Message) -> Option<String> {
    if m.msg_type() != MessageType::MethodCall
        || m.path().as_deref() != Some(PATH)
        || m.interface().as_deref() != Some(SERVICE)
        || m.member().as_deref() != Some("Notify")
    {
        return None;
    }
    // The bus delivers the entire method call. Decode only app_name and
    // replaces_id. Never log the message or retain the body, hints or actions.
    let (name, replaces): (&str, u32) = m.read2().ok()?;
    if replaces != 0 || name.len() > 256 {
        return None;
    }
    super::label(name)
}

pub(super) fn start(epoch: u64) -> bool {
    std::thread::Builder::new()
        .name("dsc-notifications".into())
        .spawn(move || {
            let result = subscribe();
            if !super::monitor_event(epoch, None, Instant::now()) {
                return;
            }
            AVAILABLE.store(result.is_ok(), Ordering::Release);
            if let Ok(connection) = result {
                loop {
                    let Ok(event) = connection
                        .channel()
                        .blocking_pop_message(Duration::from_millis(400))
                    else {
                        break;
                    };
                    let name = event.as_ref().and_then(source);
                    if !super::monitor_event(epoch, name, Instant::now()) {
                        return;
                    }
                }
            }
            if super::monitor_failed(epoch) {
                AVAILABLE.store(false, Ordering::Release);
            }
        })
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignores_updates_and_never_exports_notification_body() {
        let call = |app: &str, n: u32| {
            Message::new_method_call(SERVICE, PATH, SERVICE, "Notify")
                .unwrap()
                .append3(app, n, "icon")
                .append2("Sensitive title", "Private text")
        };
        assert_eq!(source(&call("Mail", 0)).as_deref(), Some("Mail"));
        for msg in [
            call("Mail", 42),
            call("DSC", 0),
            call("  ", 0),
            Message::new_signal(PATH, SERVICE, "Notify")
                .unwrap()
                .append2("Mail", 0u32),
            Message::new_method_call(SERVICE, PATH, SERVICE, "CloseNotification")
                .unwrap()
                .append2("Mail", 0u32),
        ] {
            assert!(source(&msg).is_none());
        }
    }
}
