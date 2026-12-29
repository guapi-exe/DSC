//! Automation is separate from the ScreenCaptureKit playback tap.
use super::{Command, Track, Value};

#[link(name = "AppKit", kind = "framework")]
#[link(name = "ScriptingBridge", kind = "framework")]
#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn dsc_player_consent() -> i32;
    fn dsc_player_read(index: i32, buffer: *mut u8, capacity: usize) -> usize;
    fn dsc_player_control(index: i32, pid: i32, command: i32, ms: u64) -> i32;
}

pub(crate) fn authorize() -> Result<String, String> {
    static REQUEST: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = REQUEST.try_lock().map_err(|_| "正在等待播放器授权")?;
    // Never invoked by polling. The prompt can remain open while the user decides.
    match unsafe { dsc_player_consent() } {
        0 => Err("请先打开“音乐”或 Spotify，再允许 DSC 读取播放器".into()),
        1 => Ok("已允许读取“音乐”".into()),
        2 => Ok("已允许读取 Spotify".into()),
        3 => Ok("已允许读取“音乐”和 Spotify".into()),
        _ => Err(
            "未获得播放器权限，请在系统设置 → 隐私与安全性 → 自动化中允许 DSC 控制播放器".into(),
        ),
    }
}

fn read_one(index: i32) -> Option<Track> {
    let mut bytes = [0u8; 8192];
    // The native side copies a bounded UTF-8 record; no pointers outlive this call.
    let len = unsafe { dsc_player_read(index, bytes.as_mut_ptr(), bytes.len()) };
    decode(index, bytes.get(..len)?)
}

fn decode(index: i32, bytes: &[u8]) -> Option<Track> {
    let t: Value = serde_json::from_slice(bytes).ok()?;
    Some(Track {
        owner: t["pid"].as_i64()?.to_string(),
        id: t["id"].as_str()?.into(),
        source: if index == 0 { "Apple Music" } else { "Spotify" }.into(),
        title: t["title"].as_str()?.into(),
        artist: t["artist"].as_str()?.into(),
        album: t["album"].as_str()?.into(),
        duration: t["duration"].as_u64()?,
        position: t["position"].as_u64(),
        playing: t["playing"].as_bool()?,
        toggle: t["toggle"] == true,
        previous: t["previous"] == true,
        next: t["next"] == true,
        seek: t["seek"] == true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_and_spotify_use_milliseconds_and_reject_partial_records() {
        let mut raw = serde_json::json!({
            "pid": 891, "id":"private:track:id", "title":"测试", "artist":"", "album":"",
            "playing":true, "toggle":true, "seek":true, "duration":70500,"position":6150
        });
        let record = raw.to_string();
        assert!(decode(0, &record.as_bytes()[..record.len() - 1]).is_none());
        let music = decode(0, record.as_bytes()).unwrap().public().unwrap();
        assert_eq!(music["source"], "Apple Music");
        assert_eq!(music["durationMs"], 70500);
        assert_eq!(music["positionMs"], 6150);
        assert_eq!(music["seek"], true);
        assert!(!music.to_string().contains("private:track:id"));
        raw["position"] = Value::Null;
        let spotify = decode(1, raw.to_string().as_bytes())
            .unwrap()
            .public()
            .unwrap();
        assert_eq!(spotify["source"], "Spotify");
        assert_eq!(spotify["seek"], false);
        assert_eq!(spotify["previous"], false);
    }
}

#[derive(Default)]
pub(super) struct Backend {
    last: i32,
}
impl Backend {
    pub(super) fn read(&mut self) -> Option<Track> {
        let mut paused = None;
        for index in [self.last, 1 - self.last] {
            let Some(track) = read_one(index) else {
                continue;
            };
            if track.playing {
                self.last = index;
                return Some(track);
            }
            if paused.is_none() {
                paused = Some((index, track));
            }
        }
        let (index, t) = paused?;
        self.last = index;
        Some(t)
    }
    pub(super) fn send(&self, t: &Track, cmd: Command) -> Option<bool> {
        let pid = t.owner.parse().ok()?;
        let (action, ms) = match cmd {
            Command::Play => (1, 0),
            Command::Pause => (2, 0),
            Command::Next => (3, 0),
            Command::Previous => (4, 0),
            Command::Seek(ms) => (5, ms),
            Command::AlreadyDone => return Some(true),
        };
        Some(unsafe { dsc_player_control(self.last, pid, action, ms) } == 1)
    }
}
