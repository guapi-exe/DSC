//! Playback metadata and lyrics use the paired API. A separate bounded feed
//! carries spectrum and (only after explicit user approval) playback samples.
pub mod live;
pub mod lyrics;
mod catalog;
#[cfg(test)]
use catalog::pick_lyrics;
static CURRENT_ART: Mutex<Option<(Value,u64,Value)>> = Mutex::new(None);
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
// Media services can briefly report no session during pause/resume. Hold the
// last actual observation for a bounded gap; a new song always wins instantly.
#[derive(Default)]
struct MediaSource(Option<(Value, Instant)>);
impl MediaSource {
    fn choose(&mut self, local: Option<Value>, os: Option<Value>, now: Instant) -> Option<Value> {
        if local.as_ref().is_some_and(|s| s["playing"] == true) {
            self.0 = None;
            return local;
        }
        if let Some(other) = os {
            let same = self.0.as_ref().is_some_and(|(s, _)| s["key"] == other["key"]);
            if local.is_none() || same || other["playing"] == true {
                self.0 = Some((other.clone(), now));
                return Some(other);
            }
        } else if let Some((song, seen)) = &self.0 {
            let age = now.saturating_duration_since(*seen);
            if age < Duration::from_millis(1900) {
                let mut held = song.clone();
                advance(&mut held, age);
                return Some(held);
            }
        }
        self.0 = None;
        local
    }
}
static SOURCE: Mutex<MediaSource> = Mutex::new(MediaSource(None));
async fn read_source(budget: Duration) -> Option<Value> {
    let local = local();
    let os = if local.as_ref().is_some_and(|s| s["playing"] == true) { None }
        else { timeout(budget, system::sample()).await.ok().flatten() };
    SOURCE.lock().ok()?.choose(local, os, Instant::now())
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
#[path = "music/smtc.rs"]
mod system;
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

#[tauri::command]
pub async fn music_lyrics(title: String, artist: String, ms: u64) -> Result<String, String> {
    catalog::find("", &title, &artist, ms).await.map(|sheet|sheet.text).map_err(String::from)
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
        let settings = app.state::<crate::app_settings::SettingsManager>();
        let mut last_sheet = None::<std::sync::Arc<lyrics::Sheet>>;
        let mut sent = false;
        let mut cover_ack = None;
        let mut failed = false;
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
            let origin = read_source(Duration::from_millis(950)).await;
            let mut song = origin.unwrap_or_else(|| json!({"key":""}));
            if !live.current() { break; }
            live.prepare(&mut song);
            let cover = song.as_object_mut().and_then(|m| m.remove("cover"));
            if song["key"] != key {
                key = song["key"].clone();
                renewed = None;
                requested = false;
                cover_ack = None;
                failed = false;
                sent = false;
                last_sheet = None;
                if let Ok(mut art) = CURRENT_ART.lock() { *art = None; }
            }
            if let (Some(data),Some(rev))=(cover.as_ref(),song["coverRev"].as_u64()) {
                if let Ok(mut art) = CURRENT_ART.lock() {
                    if !art.as_ref().is_some_and(|(_,old,_)| *old==rev) {
                        *art = Some((key.clone(),rev,data.clone()));
                    }
                }
            }
            let sheet = lyrics::resolve(&settings.data_dir,&mut song,false);
            if let Some(m)=song.as_object_mut() {m.remove("lrc");}
            if let Some(new)=&sheet {
                if last_sheet.as_ref().is_none_or(|old|!std::sync::Arc::ptr_eq(old,new)) {
                    sent=false;
                    if key.as_str().is_some_and(|k| k.starts_with("dsc-")) && song["lyricsSource"]!="player" {
                        let _ = app.emit("music-lyrics", json!({"key":key,"text":new.text}));
                    }
                }
            }
            let miss=matches!(song["lyricsState"].as_str(),Some("error"|"missing"));
            last_sheet=sheet;
            if requested {
                with_levels(&mut song);
            }
            if let Ok(mut slot) = CURRENT.lock() {
                *slot = Some((song.clone(), Instant::now()));
            }
            add_extras(
                &mut song,
                if sent { None } else { last_sheet.as_ref().map(|v| v.text.as_str()) },
                cover.as_ref(),
                cover_ack,
            );
            if !live.current() { break; }
            let offered = song.get("cover").is_some();
            song["metadataWhileHidden"] = json!(true);
            song["failed"] = json!(failed);
            song["noLyrics"] = json!(miss);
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
                if action == "lyrics" {
                    let _ = lyrics::request(key.as_str().unwrap_or_default());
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
            let interval = if reply["visible"] == false { 1150 } else if live.supported && song["capture"] == true { 380 } else if key == "" { 900 } else if requested && song.get("levels").is_some() { 85 } else { 320 };
            tokio::time::sleep(Duration::from_millis(interval)).await;
        }
        if let Ok(mut slot) = CURRENT.lock() {
            *slot = None;
        }
        if let Ok(mut art) = CURRENT_ART.lock() { *art = None; }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transient_missing_player_does_not_clear_a_paused_song() {
        let t = Instant::now();
        let mut source = MediaSource::default();
        let tick = |ms| t + Duration::from_millis(ms);
        let os = json!({"key":"OS", "playing":true, "positionMs":3000, "durationMs":60000});
        let local = Some(json!({"key":"dsc-other", "playing":false}));
        source.choose(local.clone(), Some(os.clone()), t);
        assert_eq!(source.choose(None, None, tick(200)).unwrap()["positionMs"], 3200);
        let mut paused = os;
        paused["playing"] = json!(false);
        assert_eq!(source.choose(local, Some(paused.clone()), tick(250)), Some(paused.clone()));
        assert_eq!(source.choose(None, None, tick(1400)), Some(paused));
        assert_eq!(source.choose(None, None, tick(2200)), None);
        let next = json!({"key":"another", "playing":true});
        assert_eq!(source.choose(None, Some(next.clone()), tick(2300)), Some(next));
    }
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
