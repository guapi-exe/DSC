use super::*;
use sha2::{Digest, Sha256};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
static MANAGER: OnceLock<Manager> = OnceLock::new();
use base64::Engine as _;
use windows::Graphics::Imaging::*;
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties as Properties;
use windows::Media::MediaPlaybackType;
use windows::Storage::Streams::*;

struct Artwork {
    key: String,
    at: Instant,
    value: Option<(u32, String)>,
}
static ART: Mutex<Option<Artwork>> = Mutex::new(None);

// The thumbnail can be a large, non-JPEG stream. Decode to a small square
// off the transport loop and stay below the firmware's 42,000 base64 bytes.
fn thumbnail(prop: Properties) -> Option<(u32, String)> {
    let input = prop.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    if !(16..=8 * 1024 * 1024).contains(&input.Size().ok()?) {
        return None;
    }
    let decoder = BitmapDecoder::CreateAsync(&input).ok()?.join().ok()?;
    let (w, h) = (decoder.PixelWidth().ok()?, decoder.PixelHeight().ok()?);
    let min = w.min(h);
    if min < 8 || w.max(h) > 4096 || w.max(h) > min * 5 {
        return None;
    }
    for side in [256u32, 176, 128] {
        let side = side.min(min);
        let (width, height) = (side * w / min, side * h / min);
        let transform = BitmapTransform::new().ok()?;
        transform.SetScaledWidth(width).ok()?;
        transform.SetScaledHeight(height).ok()?;
        transform
            .SetBounds(BitmapBounds {
                X: (width - side) / 2,
                Y: (height - side) / 2,
                Width: side,
                Height: side,
            })
            .ok()?;
        transform
            .SetInterpolationMode(BitmapInterpolationMode::Fant)
            .ok()?;
        let pixels = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Ignore,
                &transform,
                ExifOrientationMode::IgnoreExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )
            .ok()?
            .join()
            .ok()?
            .DetachPixelData()
            .ok()?;
        if pixels.len() != (side * side * 4) as usize {
            return None;
        }
        let stream = InMemoryRandomAccessStream::new().ok()?;
        let encoder = BitmapEncoder::CreateAsync(BitmapEncoder::JpegEncoderId().ok()?, &stream)
            .ok()?
            .join()
            .ok()?;
        encoder
            .SetPixelData(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Ignore,
                side,
                side,
                96.0,
                96.0,
                &pixels,
            )
            .ok()?;
        encoder.FlushAsync().ok()?.join().ok()?;
        let n = u32::try_from(stream.Size().ok()?).ok()?;
        if !(16..=31500).contains(&n) {
            continue;
        }
        stream.Seek(0).ok()?;
        let buf = stream
            .ReadAsync(&Buffer::Create(n).ok()?, n, InputStreamOptions::None)
            .ok()?
            .join()
            .ok()?;
        let mut bytes = vec![0u8; n as usize];
        DataReader::FromBuffer(&buf)
            .ok()?
            .ReadBytes(&mut bytes)
            .ok()?;
        let rev =
            (u32::from_le_bytes(Sha256::digest(&bytes)[..4].try_into().ok()?) & 0x7fffffff).max(1);
        return Some((
            rev,
            base64::engine::general_purpose::STANDARD.encode(&bytes),
        ));
    }
    None
}

fn attach_art(song: &mut Value, properties: Properties) {
    let Some(key) = song["key"].as_str() else {
        return;
    };
    let Ok(mut slot) = ART.lock() else { return };
    if let Some(old) = slot.as_ref().filter(|a| a.key == key) {
        if let Some((rev, data)) = &old.value {
            song["coverRev"] = json!(rev);
            song["cover"] = json!(data);
            return;
        }
        if old.at.elapsed() < Duration::from_secs(12) {
            return;
        }
    }
    let key = key.to_owned();
    let at = Instant::now();
    *slot = Some(Artwork {
        key: key.clone(),
        at,
        value: None,
    });
    drop(slot);
    tauri::async_runtime::spawn_blocking(move || {
        let value = thumbnail(properties);
        if let Ok(mut slot) = ART.lock() {
            if let Some(old) = slot.as_mut().filter(|a| a.key == key && a.at == at) {
                old.value = value;
            }
        }
    });
}

fn player_name(app: &str) -> Option<&'static str> {
    let app = app.to_ascii_lowercase();
    [
        ("qqmusic", "QQ 音乐"),
        ("cloudmusic", "网易云音乐"),
        ("neteasemusic", "网易云音乐"),
        ("kugou", "酷狗音乐"),
        ("kuwo", "酷我音乐"),
        ("spotify", "Spotify"),
        ("applemusic", "Apple Music"),
        ("itunes", "iTunes"),
        ("foobar2000", "foobar2000"),
        ("musicbee", "MusicBee"),
        ("lx-music", "洛雪音乐"),
        ("aimp", "AIMP"),
        ("yesplaymusic", "YesPlayMusic"),
        ("zunemusic", "媒体播放器"),
        ("vlc.exe", "VLC"),
    ]
    .into_iter()
    .find_map(|(needle, name)| app.contains(needle).then_some(name))
}

fn priority(play: bool, known: bool, music: bool, current: bool) -> u8 {
    8 * u8::from(play) + 4 * u8::from(known) + 2 * u8::from(music) + u8::from(current)
}

async fn read() -> Option<(Session, Value)> {
    if MANAGER.get().is_none() {
        let _ = MANAGER.set(Manager::RequestAsync().ok()?.await.ok()?);
    }
    let manager = MANAGER.get()?;
    let current = manager.GetCurrentSession().ok();
    let mut sessions = Vec::new();
    if let Ok(list) = manager.GetSessions() {
        for i in 0..list.Size().unwrap_or(0).min(32) {
            if let Ok(session) = list.GetAt(i) {
                sessions.push(session)
            }
        }
    }
    if let Some(s) = current.as_ref().filter(|s| !sessions.contains(s)) {
        sessions.push(s.clone());
    }
    let mut ranked = Vec::new();
    for session in sessions {
        let Ok(info) = session.GetPlaybackInfo() else {
            continue;
        };
        let Ok(status) = info.PlaybackStatus() else {
            continue;
        };
        if !matches!(
            status,
            Status::Playing | Status::Paused | Status::Opened | Status::Changing
        ) {
            continue;
        }
        let Ok(app) = session.SourceAppUserModelId() else {
            continue;
        };
        let known = player_name(&app.to_string()).is_some();
        let music =
            info.PlaybackType().and_then(|v| v.Value()).ok() == Some(MediaPlaybackType::Music);
        let selected = current.as_ref() == Some(&session);
        let score = priority(status == Status::Playing, known, music, selected);
        ranked.push((score, session));
    }
    ranked.sort_by_key(|x| std::cmp::Reverse(x.0));
    for (_, s) in ranked.into_iter().take(4) {
        if let Ok(Some(track)) = timeout(Duration::from_millis(350), describe(s)).await {
            return Some(track);
        }
    }
    None
}

fn clean(text: &str, n: usize) -> String {
    text.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(n)
        .collect()
}
// Some QQ Music builds publish the low 32 bits of (duration_ms * 10_000)
// but a full-width position. Recover only a whole millisecond within an hour;
// this is unique because the tick residue repeats after 625 wraps. Deriving
// it without the playhead keeps the recording key stable on seeks and pauses.
fn duration_ms(player: Option<&str>, end: i64) -> i64 {
    const WRAP: i64 = 1_i64 << 32;
    const TICKS: i64 = 10_000;
    if player == Some("QQ 音乐")
        && (i64::from(i32::MIN)..WRAP).contains(&end)
        && end != 0
        && end % TICKS != 0
    {
        let low = end.rem_euclid(WRAP);
        for wraps in 0..=8 {
            let ticks = low + wraps * WRAP;
            if ticks % TICKS == 0 && ticks <= 3_600_000 * TICKS {
                return ticks / TICKS;
            }
        }
    }
    (end / TICKS).clamp(0, 86_400_000)
}

async fn describe(session: Session) -> Option<(Session, Value)> {
    let properties = session.TryGetMediaPropertiesAsync().ok()?.await.ok()?;
    let title = properties.Title().ok()?.to_string();
    let artist = properties.Artist().unwrap_or_default().to_string();
    let artist = [
        artist,
        properties.AlbumArtist().unwrap_or_default().to_string(),
        properties.Subtitle().unwrap_or_default().to_string(),
    ]
    .into_iter()
    .find(|s| !s.trim().is_empty())
    .unwrap_or_default();
    if clean(&title, 180).is_empty() {
        return None;
    }
    let app = session.SourceAppUserModelId().ok()?.to_string();
    let album = properties.AlbumTitle().unwrap_or_default().to_string();
    let info = session.GetPlaybackInfo().ok()?;
    let controls = info.Controls().ok()?;
    let play = info.PlaybackStatus().ok()? == Status::Playing;
    let name = player_name(&app);
    let mut length = 0;
    let mut pos = 0;
    if let Ok(t) = session.GetTimelineProperties() {
        length = duration_ms(name, t.EndTime().unwrap_or_default().Duration);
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
    let music = properties
        .PlaybackType()
        .and_then(|r| r.Value())
        .or_else(|_| info.PlaybackType().and_then(|r| r.Value()))
        .ok()
        == Some(MediaPlaybackType::Music);
    let mut song = json!({"key":key,"title":clean(&title,180),"artist":clean(&artist,160),"album":clean(&album,160),"source":name.unwrap_or("系统播放"),"musicTrack":music||name.is_some(),
        "durationMs":length,"positionMs":pos,"playing":play,"toggle":toggle,
        "previous":controls.IsPreviousEnabled().unwrap_or(false),"next":controls.IsNextEnabled().unwrap_or(false),
        "seek":length>0&&controls.IsPlaybackPositionEnabled().unwrap_or(false)});
    attach_art(&mut song, properties);
    Some((session, song))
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
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qq_music_wrapped_end_preserves_playhead_and_leaves_other_players_alone() {
        let qq = Some("QQ 音乐");
        // Live trace: Position 252651 ms, EndTime 46262704 ticks, runtime 434 s.
        assert_eq!(duration_ms(qq, 46_262_704), 434_123);
        assert_eq!(duration_ms(Some("VLC"), 46_262_704), 4626);
        assert_eq!(duration_ms(qq, 0), 0);
        assert_eq!(duration_ms(qq, -1), 0);
        assert_eq!(duration_ms(qq, 46_260_000), 4626);
        assert_eq!(duration_ms(qq, 1_890_001_234), 189_000);
        for ms in [
            189_000_i64,
            214_749,
            325_711,
            429_496,
            429_497,
            434_123,
            920_101,
            3_600_000,
        ] {
            let ticks = ms * 10_000;
            assert_eq!(duration_ms(qq, ticks), ms);
            assert_eq!(duration_ms(qq, i64::from(ticks as u32)), ms);
            assert_eq!(duration_ms(qq, i64::from(ticks as i32)), ms);
        }
    }
    #[test]
    fn playing_music_takes_precedence_over_transient_media() {
        assert!(priority(true, true, true, false) > priority(true, false, false, true));
        assert!(priority(true, false, false, false) > priority(false, true, true, true));
        assert!(priority(true, true, true, true) > priority(true, true, true, false));
    }
    #[test]
    #[ignore = "requires a logged-in Windows desktop and an active player with artwork"]
    fn live_now_playing() {
        tauri::async_runtime::block_on(async {
            let start = Instant::now();
            loop {
                let s = sample().await.expect("no SMTC session");
                if let Some(art) = s["cover"].as_str() {
                    assert!(art.len() <= 42000 && art.starts_with("/9j/"));
                    eprintln!("player={} title={} artist={} album={} jpeg64={} playing={} position={} duration={}",s["source"],s["title"].as_str().unwrap().chars().count(),s["artist"].as_str().unwrap().chars().count(),s["album"].as_str().unwrap().chars().count(),art.len(),s["playing"],s["positionMs"],s["durationMs"]);
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(6), "no artwork");
                tokio::time::sleep(Duration::from_millis(120)).await
            }
        });
    }
}
