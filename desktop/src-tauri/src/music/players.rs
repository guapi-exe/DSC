//! One playback source at a time, independent from the system output mix.
//! Never pass a bus name, object path, process ID or file URL to the screen.
use super::{json, Duration, Instant, Mutex, Value};
use sha2::{Digest, Sha256};

#[cfg(target_os = "linux")]
#[path = "mpris.rs"]
mod native;
#[cfg(target_os = "macos")]
#[path = "apple.rs"]
mod native;
#[cfg(target_os = "macos")]
pub(super) use native::authorize;

#[derive(Default)]
struct Track {
    owner: String,
    id: String,
    source: String,
    title: String,
    artist: String,
    album: String,
    duration: u64,
    position: Option<u64>,
    playing: bool,
    toggle: bool,
    next: bool,
    previous: bool,
    seek: bool,
}

fn label(s: &str, limit: usize) -> String {
    s.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(limit)
        .collect()
}

impl Track {
    fn public(&self) -> Option<Value> {
        let title = label(&self.title, 180);
        if title.trim().is_empty() || self.owner.is_empty() {
            return None;
        }
        let artist = label(&self.artist, 160);
        let source = label(&self.source, 48);
        let duration = self.duration.min(86_400_000);
        let position = self.position.unwrap_or(0).min(duration);
        let key = format!(
            "{:x}",
            Sha256::digest(format!(
                "{}\0{}\0{}\0{}\0{}\0{}",
                self.owner, self.id, artist, self.album, title, duration
            ))
        );
        Some(
            json!({"key":key, "source":source, "title":title, "artist":artist,
            "album":label(&self.album,160),"musicTrack":!artist.is_empty(),
            "durationMs":duration,"positionMs":position,"playing":self.playing,
            "toggle":self.toggle,"previous":self.previous,"next":self.next,
            "seek":self.seek && duration > 0 && self.position.is_some()}),
        )
    }
}

#[derive(Debug, PartialEq)]
enum Command {
    Play,
    Pause,
    Next,
    Previous,
    Seek(u64),
    AlreadyDone,
}

fn command(current: &Value, action: &str, requested: &Value, ms: Option<u64>) -> Option<Command> {
    if current["key"] != requested["key"] || current[action] != true {
        return None;
    }
    match action {
        "toggle" if current["playing"] != requested["playing"] => Some(Command::AlreadyDone),
        "toggle" if current["playing"] == true => Some(Command::Pause),
        "toggle" => Some(Command::Play),
        "next" => Some(Command::Next),
        "previous" => Some(Command::Previous),
        "seek" if ms? <= current["durationMs"].as_u64()? => Some(Command::Seek(ms?)),
        _ => None,
    }
}

#[derive(Default)]
struct State {
    backend: native::Backend,
    last: Option<(Instant, Option<Value>)>,
}

fn state() -> &'static Mutex<State> {
    static STATE: std::sync::OnceLock<Mutex<State>> = std::sync::OnceLock::new();
    STATE.get_or_init(Default::default)
}

pub async fn sample() -> Option<Value> {
    // Share one bounded read between the open panel and the paired relay.
    // Keep native IPC off the async runtime and never accumulate slow reads.
    let start = Instant::now();
    tauri::async_runtime::spawn_blocking(move || {
        let mut state = loop {
            match state().try_lock() {
                Ok(guard) => break guard,
                Err(std::sync::TryLockError::WouldBlock)
                    if start.elapsed() < Duration::from_millis(180) =>
                {
                    std::thread::sleep(Duration::from_millis(5));
                }
                _ => return None,
            }
        };
        if let Some((at, value)) = &state.last {
            if at.elapsed() < Duration::from_millis(220) {
                return value.clone();
            }
        }
        if start.elapsed() > Duration::from_millis(400) {
            return None;
        }
        let current = state.backend.read().and_then(|t| t.public());
        state.last = Some((Instant::now(), current.clone()));
        current
    })
    .await
    .ok()?
}

pub async fn control(action: &str, reply: &Value, track: &Value) -> Option<bool> {
    let start = Instant::now();
    let requested = track.clone();
    let action = action.to_owned();
    let ms = reply["ms"].as_u64();
    tauri::async_runtime::spawn_blocking(move || {
        let mut state = state().lock().ok()?;
        if start.elapsed() > Duration::from_millis(700) {
            return None;
        }
        state.last = None;
        let fresh = state.backend.read()?;
        let cmd = command(&fresh.public()?, &action, &requested, ms)?;
        if cmd == Command::AlreadyDone {
            return Some(true);
        }
        if start.elapsed() > Duration::from_millis(1500) {
            return None;
        }
        state.backend.send(&fresh, cmd)
    })
    .await
    .ok()?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_rejects_late_controls_and_does_not_export_identifiers() {
        let mut t = Track {
            owner: ":1.42".into(),
            id: "/player/track/17".into(),
            title: "  歌名\n".into(),
            playing: true,
            toggle: true,
            next: true,
            seek: true,
            duration: 35_000,
            position: Some(40_000),
            ..Default::default()
        };
        let song = t.public().unwrap();
        assert_eq!(song["title"], "歌名");
        assert_eq!(song["positionMs"], 35000);
        assert!(!song.to_string().contains("/player/track"));
        assert_eq!(command(&song, "previous", &song, None), None);
        assert_eq!(command(&song, "seek", &song, Some(35001)), None);
        assert_eq!(
            command(&song, "seek", &song, Some(0)),
            Some(Command::Seek(0))
        );
        t.playing = false;
        assert_eq!(
            command(&t.public().unwrap(), "toggle", &song, None),
            Some(Command::AlreadyDone)
        );
        t.owner = ":1.43".into();
        assert_eq!(command(&t.public().unwrap(), "next", &song, None), None);
    }
}
