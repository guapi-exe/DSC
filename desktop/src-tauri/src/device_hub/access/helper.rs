//! The existing single-instance transport forwards only an explicit local alert.
//! This capability is per screen, unrelated to pairing, and rotates on enable.
use super::super::{check_id, prefs, store, sync, Backend, Result};
use ring::rand::{SecureRandom, SystemRandom};
use std::{path::PathBuf, time::Instant};

fn key_file(b: &Backend, device: &str) -> Result<PathBuf> {
    sync::file(b, device, "desk-helper")
}

pub(super) fn rotate(b: &Backend, id: &str, enabled: bool) -> Result<String> {
    let file = key_file(b, id)?;
    let mut key = String::new();
    if enabled {
        let mut random = [0u8; 16];
        SystemRandom::new()
            .fill(&mut random)
            .map_err(|_| "无法生成脚本提醒口令")?;
        for n in random {
            key.push_str(&format!("{n:02x}"));
        }
    }
    store::atomic_json(&file, &key)?;
    Ok(key)
}

pub(super) fn key(b: &Backend, id: &str) -> Result<String> {
    let data = store::read_bounded(&key_file(b, id)?, 64)?;
    serde_json::from_slice::<String>(&data)
        .ok()
        .filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| "请关闭再开启脚本提醒以生成新命令".into())
}

fn shell(path: &str, secret: &str, windows: bool) -> String {
    let prefix = if windows { "& " } else { "" };
    let quote = if windows { "''" } else { "'\\''" };
    let path = path.replace('\'', quote);
    format!("{prefix}'{path}' --background --dsc-notice {secret} '任务已完成'")
}

pub(super) fn template(b: &Backend, device: &str) -> Result<String> {
    check_id(&b.snapshot()?, device)?;
    if !prefs(b, device)?.helper {
        return Err("请先开启脚本提醒".into());
    }
    let token = key(b, device)?;
    let exe = crate::data_root::launch_executable()?;
    let path = exe
        .to_str()
        .filter(|s| !s.chars().any(char::is_control))
        .ok_or("程序路径无法用于脚本")?;
    #[cfg(windows)]
    let path = path
        .strip_prefix(r"\\?\")
        .filter(|s| !s.starts_with("UNC"))
        .unwrap_or(path);
    Ok(shell(path, &token, cfg!(windows)))
}

pub(super) fn parse<'a>(args: &'a [String], token: &str) -> Option<&'a str> {
    let [_, background, flag, key, text] = args else {
        return None;
    };
    if background != "--background" || flag != "--dsc-notice" || token.is_empty() || key != token {
        return None;
    }
    let text = text.trim();
    if text.is_empty()
        || text.starts_with("--")
        || text.len() > 200
        || text.chars().any(char::is_control)
    {
        return None;
    }
    Some(text)
}

#[derive(Default)]
pub(super) struct Inbox {
    pub(super) key: String,
    last: Option<Instant>,
    pending: Option<(Instant, String)>,
}
impl Inbox {
    pub(super) fn accept(&mut self, args: &[String], now: Instant) {
        let Some(text) = parse(args, &self.key) else {
            return;
        };
        if self
            .last
            .is_some_and(|t| now.duration_since(t).as_secs() < 1)
        {
            return;
        }
        self.last = Some(now);
        self.pending = Some((now, text.to_string()));
    }
    pub(super) fn take(&mut self, now: Instant) -> Option<String> {
        self.pending
            .take()
            .filter(|(t, _)| now.duration_since(*t).as_secs() < 8)
            .map(|(_, s)| s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn quotes_native_paths_for_shortcuts_and_powershell() {
        assert_eq!(
            shell("/Users/O'Brien/DSC", "code", false),
            "'/Users/O'\\''Brien/DSC' --background --dsc-notice code '任务已完成'"
        );
        assert_eq!(
            shell("D:/O'Brien/DSC.exe", "code", true),
            "& 'D:/O''Brien/DSC.exe' --background --dsc-notice code '任务已完成'"
        );
    }
    #[test]
    fn alert_requires_current_key_and_bounded_single_line_text() {
        let mut args = ["dsc", "--background", "--dsc-notice", "a", "任务已完成"].map(String::from);
        assert_eq!(parse(&args, "a"), Some("任务已完成"));
        assert_eq!(parse(&args, "b"), None);
        assert_eq!(parse(&args[..4], "a"), None);
        for text in ["", "a\nb", "--show", &"中".repeat(80)] {
            args[4] = text.into();
            assert!(parse(&args, "a").is_none());
        }
    }
    #[test]
    fn limits_bursts_and_never_replays_old_alerts() {
        let start = Instant::now();
        let mut inbox = Inbox {
            key: "k".into(),
            ..Default::default()
        };
        let mut args = ["dsc", "--background", "--dsc-notice", "k", "first"].map(String::from);
        inbox.accept(&args, start);
        args[4] = "second".into();
        inbox.accept(&args, start);
        assert_eq!(inbox.take(start).as_deref(), Some("first"));
        assert!(inbox.take(start).is_none());
        inbox.accept(&args, start + Duration::from_secs(2));
        assert!(inbox.take(start + Duration::from_secs(11)).is_none());
    }
}
