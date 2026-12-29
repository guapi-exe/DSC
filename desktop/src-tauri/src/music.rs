//! Playback metadata and lyrics use the paired API. A separate bounded feed
//! carries spectrum and (only after explicit user approval) playback samples.
pub mod live;
use crate::{network, streaming::StreamingTarget};
use serde_json::{json, Value};
use std::{
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tauri::{Emitter, Manager};
use tokio::time::timeout;

static LOCAL: Mutex<Option<(Value, Instant)>> = Mutex::new(None);
static CURRENT: Mutex<Option<(Value, Instant)>> = Mutex::new(None);
const LIMIT: usize = 65536;
type Levels = [[u8; 24]; 2];
static LEVELS: Mutex<Option<(String, Levels, Instant)>> = Mutex::new(None);

// This small latest-only mailbox never has to copy cover art or lyrics.
#[tauri::command]
pub fn music_levels(key: String, levels: Levels) {
    if key.len() <= 80 && key.starts_with("dsc-") {
        if let Ok(mut slot) = LEVELS.lock() {
            *slot = Some((key, levels, Instant::now()));
        }
    }
}

fn with_levels(song: &mut Value) {
    if song["playing"] != true || song["meter"] != true {
        return;
    }
    if let Ok(slot) = LEVELS.lock() {
        if let Some((key, levels, at)) = slot.as_ref() {
            if song["key"] == key.as_str() && at.elapsed() < Duration::from_millis(400) {
                song["levels"] = json!(levels);
            }
        }
    }
}

fn valid_lyrics(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= LIMIT
        && !s.contains('\0')
        && s.lines().any(|l| {
            let Some((m, sec)) = l
                .trim_start_matches('\u{feff}')
                .trim_start()
                .strip_prefix('[')
                .and_then(|s| s.split_once(':'))
            else {
                return false;
            };
            m.parse::<u16>().is_ok()
                && sec
                    .split(']')
                    .next()
                    .and_then(|v| v.parse::<f64>().ok())
                    .is_some_and(|n| (0.0..60.0).contains(&n))
        })
}
fn clean(v: &Value, max: usize) -> bool {
    v.as_str()
        .is_some_and(|s| s.len() <= max && !s.contains('\0'))
}
// Cover and lyrics are deltas. Keep them tied to their track even when a
// pause/seek arrives while the preceding exchange is in flight.
fn merge_sample(s: &mut Value, previous: Option<&Value>) -> Result<(), String> {
    if !clean(&s["key"], 80)
        || !s["key"].as_str().unwrap_or("").starts_with("dsc-")
        || !clean(&s["title"], 768)
        || !clean(&s["artist"], 768)
        || s["durationMs"].as_u64().unwrap_or(u64::MAX) > 86400000
        || s["positionMs"].as_u64().unwrap_or(u64::MAX) > 86400000
        || s.get("kbps").is_some_and(|v| !matches!(v.as_u64(), Some(0..=100000)))
        || s.get("levels").is_some()
        || s.get("lrc")
            .is_some_and(|v| !clean(v, LIMIT) || v.to_string().len() > 86000)
        || s.get("cover").is_some_and(|v| {
            !clean(v, 42000)
                || !v.as_str().unwrap_or("").starts_with("/9j/")
                || !matches!(s["coverRev"].as_u64(), Some(1..=2147483647))
        })
        || s.get("cover").is_some() != s.get("coverRev").is_some()
        || s.to_string().len() > 134000
    {
        return Err("音乐数据无效或过大".into());
    }
    if let Some(old) = previous.filter(|v| v["key"] == s["key"]) {
        for field in ["lrc", "cover", "coverRev"] {
            if s.get(field).is_none() && old.get(field).is_some() {
                s[field] = old[field].clone();
            }
        }
    }
    Ok(())
}
#[tauri::command]
pub fn music_local(mut sample: Option<Value>) -> Result<(), String> {
    let mut slot = LOCAL.lock().map_err(|_| "音乐状态不可用")?;
    if let Some(s) = &mut sample {
        merge_sample(s, slot.as_ref().map(|p| &p.0))?;
    }
    if sample.as_ref().is_none_or(|s| s["playing"] != true) {
        if let Ok(mut levels) = LEVELS.lock() {
            *levels = None;
        }
    }
    *slot = sample.map(|v| (v, Instant::now()));
    Ok(())
}
// Never let a large lyric file and a cover share the same 96 KiB request.
fn add_extras(
    song: &mut Value,
    lrc: Option<&str>,
    cover: Option<&Value>,
    acknowledged: Option<u64>,
) {
    if let Some(text) = lrc {
        song["lrc"] = json!(text);
    }
    if let Some(jpeg) = cover.filter(|_| song["coverRev"].as_u64() != acknowledged) {
        if song.to_string().len() + jpeg.as_str().map_or(0, str::len) < 94000 {
            song["cover"] = jpeg.clone();
        }
    }
}
fn advance(s: &mut Value, age: Duration) {
    if s["playing"] == true && s["durationMs"].as_u64().unwrap_or(0) > 0 {
        let end = s["durationMs"]
            .as_u64()
            .filter(|&n| n > 0)
            .unwrap_or(86400000);
        let pos = s["positionMs"].as_u64().unwrap_or(0);
        s["positionMs"] = json!((pos + age.as_millis() as u64).min(end));
    }
}
fn local() -> Option<Value> {
    let (mut s, at) = LOCAL.lock().ok()?.clone()?;
    advance(&mut s, at.elapsed());
    Some(s)
}
pub fn preview() -> Option<Value> {
    let (mut s, at) = CURRENT.lock().ok()?.clone()?;
    if at.elapsed() > Duration::from_secs(6) {
        return None;
    }
    advance(&mut s, at.elapsed());
    s["remote"] = json!(true);
    s["connected"] = json!(true);
    Some(s)
}

#[cfg(windows)]
mod system {
    use super::*;
    use sha2::{Digest, Sha256};
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    static MANAGER: OnceLock<Manager> = OnceLock::new();
    async fn read() -> Option<(Session, Value)> {
        if MANAGER.get().is_none() {
            let _ = MANAGER.set(Manager::RequestAsync().ok()?.await.ok()?);
        }
        let session = MANAGER.get()?.GetCurrentSession().ok()?;
        let properties = session.TryGetMediaPropertiesAsync().ok()?.await.ok()?;
        let title = properties.Title().ok()?.to_string();
        let artist = properties.Artist().unwrap_or_default().to_string();
        if title.trim().is_empty() {
            return None;
        }
        let app = session.SourceAppUserModelId().ok()?.to_string();
        let album = properties.AlbumTitle().unwrap_or_default().to_string();
        let info = session.GetPlaybackInfo().ok()?;
        let controls = info.Controls().ok()?;
        let play = info.PlaybackStatus().ok()? == Status::Playing;
        let mut length = 0;
        let mut pos = 0;
        if let Ok(t) = session.GetTimelineProperties() {
            length = (t.EndTime().unwrap_or_default().Duration / 10000).clamp(0, 86400000);
            pos = (t.Position().unwrap_or_default().Duration / 10000).max(0);
            if play && length > 0 {
                if let Ok(stamp) = t.LastUpdatedTime() {
                    let utc = chrono::Utc::now().timestamp_millis();
                    let elapsed = utc - (stamp.UniversalTime / 10000 - 11644473600000);
                    let rate = info.PlaybackRate().and_then(|r| r.Value()).unwrap_or(1.0);
                    if (0..=length).contains(&elapsed) && rate > 0.0 && rate <= 4.0 {
                        pos += (elapsed as f64 * rate) as i64;
                    }
                }
            }
            pos = pos.min(length);
        }
        let key = format!(
            "{:x}",
            Sha256::digest(format!("{app}\0{artist}\0{album}\0{title}\0{length}"))
        );
        let toggle = controls.IsPlayPauseToggleEnabled().unwrap_or(false)
            || if play {
                controls.IsPauseEnabled().unwrap_or(false)
            } else {
                controls.IsPlayEnabled().unwrap_or(false)
            };
        Some((
            session,
            json!({"key":key,"title":title.chars().take(180).collect::<String>(),"artist":artist.chars().take(160).collect::<String>(),
            "durationMs":length,"positionMs":pos,"playing":play,"toggle":toggle,
            "previous":controls.IsPreviousEnabled().unwrap_or(false),"next":controls.IsNextEnabled().unwrap_or(false),
            "seek":length>0&&controls.IsPlaybackPositionEnabled().unwrap_or(false)}),
        ))
    }
    pub async fn sample() -> Option<Value> {
        read().await.map(|(_, v)| v)
    }
    pub async fn control(action: &str, reply: &Value, track: &Value) -> Option<bool> {
        let (s, current) = read().await?;
        if current["key"] != track["key"] || current[action] != true {
            return None;
        }
        let operation = match action {
            "toggle" => {
                if current["playing"] != track["playing"] {
                    return Some(true);
                }
                let c = s.GetPlaybackInfo().ok()?.Controls().ok()?;
                if c.IsPlayPauseToggleEnabled().unwrap_or(false) {
                    s.TryTogglePlayPauseAsync()
                } else if current["playing"] == true {
                    s.TryPauseAsync()
                } else {
                    s.TryPlayAsync()
                }
            }
            "next" => s.TrySkipNextAsync(),
            "previous" => s.TrySkipPreviousAsync(),
            "seek" => {
                let ms = reply["ms"].as_u64()?.min(current["durationMs"].as_u64()?);
                s.TryChangePlaybackPositionAsync((ms as i64) * 10000)
            }
            _ => return None,
        };
        operation.ok()?.await.ok()
    }
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "music/players.rs"]
mod system;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod system {
    use super::*;
    pub async fn sample() -> Option<Value> {
        None
    }
    pub async fn control(_: &str, _: &Value, _: &Value) -> Option<bool> {
        None
    }
}

// Only a deliberate foreground action may trigger the macOS Automation prompt.
#[tauri::command]
pub async fn music_authorize() -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        tauri::async_runtime::spawn_blocking(system::authorize)
            .await
            .map_err(|_| "无法检查播放器权限".to_string())?
    }
    #[cfg(not(target_os = "macos"))]
    Err("此系统无需单独授权播放器".into())
}

fn file_lyrics(song: &Value) -> Option<String> {
    use std::io::Read;
    let folder = dirs::audio_dir()?.join("Lyrics");
    let title = song["title"].as_str()?;
    let artist = song["artist"].as_str()?;
    for name in [format!("{artist} - {title}.lrc"), format!("{title}.lrc")] {
        if name.contains(['/', '\\', ':', '\0']) || name.starts_with('.') || name.len() > 240 {
            continue;
        }
        let p = folder.join(name);
        if !p
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= LIMIT as u64)
        {
            continue;
        }
        let mut lrc = String::new();
        if std::fs::File::open(p)
            .ok()?
            .take((LIMIT + 1) as u64)
            .read_to_string(&mut lrc)
            .is_ok()
            && valid_lyrics(&lrc)
        {
            return Some(lrc);
        }
    }
    None
}
fn pick_lyrics(entries: &Value, title: &str, artist: &str, ms: u64) -> Option<String> {
    let norm = |s: &str| s.trim().to_lowercase();
    entries
        .as_array()?
        .iter()
        .filter_map(|row| {
            if norm(row["trackName"].as_str()?) != norm(title)
                || norm(row["artistName"].as_str()?) != norm(artist)
            {
                return None;
            }
            let diff = (row["duration"].as_f64()? * 1000. - ms as f64).abs() as u64;
            let lrc = row["syncedLyrics"].as_str()?;
            if (ms != 0 && diff > 3000) || !valid_lyrics(lrc) {
                return None;
            }
            Some((diff, lrc))
        })
        .min_by_key(|x| x.0)
        .map(|(_, text)| text.to_owned())
}
#[tauri::command]
pub async fn music_lyrics(title: String, artist: String, ms: u64) -> Result<String, String> {
    if title.trim().is_empty()
        || artist.trim().is_empty()
        || title.len() > 768
        || artist.len() > 768
        || ms > 86400000
    {
        return Err("缺少歌名或歌手".into());
    }
    let client = reqwest::Client::builder()
        .user_agent(concat!(
            "DSC/",
            env!("CARGO_PKG_VERSION"),
            " (https://github.com/guapi-exe/DSC)"
        ))
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(7))
        .build()
        .map_err(|_| "网络不可用")?;
    let r = client
        .get("https://lrclib.net/api/search")
        .query(&[("track_name", &title), ("artist_name", &artist)])
        .send()
        .await
        .map_err(|_| "歌词服务暂不可用")?;
    let list = network::json_response(r, 2 * 1024 * 1024).await?;
    pick_lyrics(&list, &title, &artist, ms).ok_or_else(|| "未匹配到同步歌词".into())
}
async fn control(app: &tauri::AppHandle, action: &str, reply: &Value, song: &Value) -> bool {
    if !matches!(action, "previous" | "next" | "toggle" | "seek") || song[action] != true {
        return false;
    }
    if action == "seek"
        && reply["ms"]
            .as_u64()
            .is_none_or(|n| n > song["durationMs"].as_u64().unwrap_or(0))
    {
        return false;
    }
    if song["key"].as_str().is_some_and(|s| s.starts_with("dsc-")) {
        if local().is_none_or(|v| {
            v["key"] != song["key"] || (action == "toggle" && v["playing"] != song["playing"])
        }) {
            return false;
        }
        return app
            .emit(
                "music-control",
                json!({"key":song["key"],"action":action,"ms":reply["ms"]}),
            )
            .is_ok();
    }
    matches!(
        timeout(Duration::from_secs(2), system::control(action, reply, song)).await,
        Ok(Some(true))
    )
}
#[derive(Default)]
pub struct Relay(tokio::sync::Mutex<()>);
pub fn start(app: tauri::AppHandle, target: StreamingTarget) {
    tauri::async_runtime::spawn(async move {
        let relay = app.state::<Relay>();
        let Ok(_guard) = relay.0.try_lock() else {
            return;
        };
        let Ok(base) = network::device_url(&target.address) else {
            return;
        };
        let mut live = live::Link::new();
        let mut key = Value::Null;
        let mut lrc = None;
        let mut sent = false;
        let mut cover_ack = None;
        let mut failed = false;
        let mut search: Option<tauri::async_runtime::JoinHandle<Result<String, String>>> = None;
        let mut miss = false;
        let mut renewed = None::<Instant>;
        let mut requested = false;
        loop {
            if app
                .state::<crate::ShutdownState>()
                .requested
                .load(std::sync::atomic::Ordering::SeqCst)
            {
                break;
            }
            let owner = app.state::<crate::Backend>();
            if !owner.lock().is_ok_and(|s| {
                let state = &s.persisted.state;
                state.device.connected
                    && !state.demo_mode
                    && state.device.id == target.device_id
                    && state.device.address == target.address
            }) {
                break;
            }
            let mut origin = local();
            if origin.as_ref().is_none_or(|s| s["playing"] != true) {
                if let Ok(Some(os)) = timeout(Duration::from_millis(950), system::sample()).await {
                    if origin.is_none() || os["playing"] == true { origin = Some(os); }
                }
            }
            let mut song = origin.unwrap_or_else(|| json!({"key":""}));
            if !live.current() { break; }
            live.prepare(&mut song);
            let cover = song.as_object_mut().and_then(|m| m.remove("cover"));
            let supplied = song
                .as_object_mut()
                .and_then(|m| m.remove("lrc"))
                .and_then(|v| v.as_str().filter(|s| valid_lyrics(s)).map(String::from));
            if song["key"] != key {
                key = song["key"].clone();
                renewed = None;
                requested = false;
                cover_ack = None;
                search = None;
                miss = false;
                failed = false;
                sent = false;
                let meta = song.clone();
                lrc = if key == "" {
                    None
                } else if supplied.is_some() {
                    supplied
                } else {
                    tauri::async_runtime::spawn_blocking(move || file_lyrics(&meta))
                        .await
                        .ok()
                        .flatten()
                };
            } else if supplied.is_some() && supplied != lrc {
                lrc = supplied;
                sent = false;
                search = None;
            }
            if let Some(pending) = search.as_mut() {
                if let Ok(result) = timeout(Duration::from_millis(2), pending).await {
                    lrc = result.ok().and_then(Result::ok);
                    sent = false;
                    miss = lrc.is_none();
                    search = None;
                    if let Some(ref text) = lrc {
                        if key.as_str().is_some_and(|k| k.starts_with("dsc-")) {
                            let _ = app.emit("music-lyrics", json!({"key":key,"text":text}));
                        }
                    }
                }
            }
            if requested {
                with_levels(&mut song);
            }
            if let Ok(mut slot) = CURRENT.lock() {
                *slot = Some((song.clone(), Instant::now()));
            }
            add_extras(
                &mut song,
                if sent { None } else { lrc.as_deref() },
                cover.as_ref(),
                cover_ack,
            );
            if !live.current() { break; }
            let offered = song.get("cover").is_some();
            song["failed"] = json!(failed);
            song["noLyrics"] = json!(miss);
            miss = false;
            failed = false;
            let request = network::request(
                &base,
                &target.token,
                reqwest::Method::PUT,
                "/v1/music",
                Some(song.clone()),
            );
            let Ok(Ok(reply)) = timeout(Duration::from_millis(1250), request).await else {
                break;
            };
            if !live.current() || reply["key"] != key {
                break;
            }
            live.accept(&reply, &base, &target);
            sent = reply["hasLyrics"] == true;
            // Legacy firmware has no cover acknowledgement: only try once.
            if reply.get("coverRev").is_some() {
                cover_ack = reply["coverRev"].as_u64();
            } else if offered {
                cover_ack = song["coverRev"].as_u64();
            }
            if let Some(action) = reply["action"].as_str() {
                if action == "lyrics" && lrc.is_none() {
                    if search.is_none() {
                        search = Some(tauri::async_runtime::spawn(music_lyrics(
                            song["title"].as_str().unwrap_or_default().into(),
                            song["artist"].as_str().unwrap_or_default().into(),
                            song["durationMs"].as_u64().unwrap_or(0),
                        )));
                    }
                } else {
                    failed = !control(&app, action, &reply, &song).await;
                }
            }
            // Legacy receivers keep their normal polling cadence. Never enqueue
            // requests when a Wi-Fi exchange takes longer than a meter tick.
            requested = reply["meter"] == true && song["playing"] == true && song["meter"] == true;
            if requested && renewed.is_none_or(|at| at.elapsed() >= Duration::from_millis(800)) {
                let _ = app.emit("music-meter", &key);
                renewed = Some(Instant::now());
            }
            let interval = if live.supported && song["capture"] == true { 380 } else if key == "" { 900 } else if requested && song.get("levels").is_some() { 85 } else { 320 };
            tokio::time::sleep(Duration::from_millis(interval)).await;
        }
        if let Ok(mut slot) = CURRENT.lock() {
            *slot = None;
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn meter_is_scoped_to_the_playing_track() {
        let mut song = json!({"key":"dsc-a","playing":true,"meter":true});
        music_levels("dsc-a".into(), [[205; 24], [12; 24]]);
        with_levels(&mut song);
        assert_eq!(song["levels"][0][0], 205);
        assert_eq!(song["levels"][1][0], 12);
        song.as_object_mut().unwrap().remove("levels");
        song["playing"] = json!(false);
        with_levels(&mut song);
        assert!(song.get("levels").is_none());
        song["playing"] = json!(true);
        song["key"] = json!("dsc-b");
        with_levels(&mut song);
        assert!(song.get("levels").is_none());
    }
    #[test]
    fn cover_and_lyrics_are_bounded_and_scoped_to_one_song() {
        let mut basic = json!({"key":"dsc-1","title":"Song","artist":"Band","durationMs":220000,"positionMs":121});
        let mut first = basic.clone();
        first["cover"] = json!(format!("/9j/{}", "A".repeat(40000)));
        first["coverRev"] = json!(4);
        first["lrc"] = json!("[00:00]x".repeat(8000));
        merge_sample(&mut first, None).unwrap();
        merge_sample(&mut basic, Some(&first)).unwrap();
        assert_eq!(first, basic);
        let mut next = json!({"key":"dsc-2","title":"New song","artist":"Band","durationMs":220000,"positionMs":0});
        merge_sample(&mut next, Some(&first)).unwrap();
        assert!(next.get("cover").is_none() && next.get("lrc").is_none());
        let mut frame = json!({"coverRev":4});
        add_extras(&mut frame, first["lrc"].as_str(), first.get("cover"), None);
        assert!(frame.get("cover").is_none() && frame.get("lrc").is_some());
        frame.as_object_mut().unwrap().remove("lrc");
        add_extras(&mut frame, None, first.get("cover"), Some(0));
        assert_eq!(frame["cover"], first["cover"]);
        frame.as_object_mut().unwrap().remove("cover");
        add_extras(&mut frame, None, first.get("cover"), Some(4));
        assert!(frame.get("cover").is_none());
    }
    #[test]
    fn matching_needs_artist_title_and_compatible_duration() {
        let rows = json!([
            {"trackName":"Wind", "artistName":"Other", "duration":187, "syncedLyrics":"[00:02]Wrong artist"},
            {"trackName":"Wind", "artistName":"DSC", "duration":216, "syncedLyrics":"[00:00]Live"},
            {"trackName":"Wind", "artistName":"DSC", "duration":187, "syncedLyrics":"[ar:DSC]"},
            {"trackName":"Wind", "artistName":"DSC", "duration":186, "syncedLyrics":"[00:04.2]Correct"}
        ]);
        assert_eq!(
            pick_lyrics(&rows, "wind", " DSC ", 187000).as_deref(),
            Some("[00:04.2]Correct")
        );
        assert_eq!(pick_lyrics(&rows, "wind", "DSC", 192000), None);
    }
    #[test]
    fn time_stops_at_end_and_does_not_run_while_paused_or_unknown() {
        let mut s = json!({"playing":true,"positionMs":800,"durationMs":1000});
        advance(&mut s, Duration::from_millis(500));
        assert_eq!(s["positionMs"], 1000);
        s["positionMs"] = json!(0);
        s["playing"] = json!(false);
        advance(&mut s, Duration::from_secs(2));
        assert_eq!(s["positionMs"], 0);
        s["durationMs"] = json!(0);
        s["playing"] = json!(true);
        advance(&mut s, Duration::from_secs(2));
        assert_eq!(s["positionMs"], 0);
    }
}
