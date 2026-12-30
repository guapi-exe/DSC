//! System playback tap shared between the open Music panel and one paired DSC.
//! PCM is never saved; the speaker switch is scoped to this connection.
use super::{json, timeout, Duration, Instant, Levels, Mutex, OnceLock, Value};
use std::sync::Arc;
use tokio::{io::AsyncWriteExt, sync::broadcast};
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
#[cfg(unix)]
#[path = "unix.rs"]
mod platform;
#[path = "spectrum.rs"]
mod spectrum;
const BLOCK: usize = 960 * 2;
const LEASE: Duration = Duration::from_secs(4);
struct Chunk {
    bands: Levels,
    audio: Option<Box<[i16; BLOCK]>>,
    stamp: Instant,
    ticket: u64,
}
struct Bus {
    tx: broadcast::Sender<Arc<Chunk>>,
    worker: bool,
    blocked: bool,
    lease: Instant,
    ready: bool,
    last: Option<Instant>,
    levels: Levels,
    target: String,
    capable: bool,
    allowed: bool,
    speaking: bool,
    active: bool,
    wanted: bool,
    ticket: u64,
    epoch: u64,
    output: Option<tauri::async_runtime::JoinHandle<()>>,
    device_seen: Option<Instant>,
    link: Option<Instant>,
}
fn bus() -> &'static Mutex<Bus> {
    static BUS: OnceLock<Mutex<Bus>> = OnceLock::new();
    BUS.get_or_init(|| Mutex::new(Bus::new()))
}
impl Bus {
    fn new() -> Self {
        Self {
            tx: broadcast::channel(5).0,
            worker: false,
            blocked: false,
            lease: Instant::now(),
            ready: false,
            last: None,
            levels: [[0; 24]; 2],
            target: String::new(),
            capable: false,
            allowed: false,
            speaking: false,
            active: false,
            wanted: false,
            ticket: 0,
            epoch: 0,
            output: None,
            device_seen: None,
            link: None,
        }
    }
    fn recent(&self) -> bool {
        self.device_seen.is_some_and(|t| t.elapsed() < LEASE)
    }
    fn audible(&self) -> bool {
        self.ready
            && self
                .last
                .is_some_and(|t| t.elapsed() < Duration::from_millis(260))
    }
    fn may_send_audio(&self) -> bool {
        self.allowed && self.speaking && self.recent()
    }
    fn disable(&mut self) {
        self.allowed = false;
        self.speaking = false;
        self.active = false;
        self.wanted = false;
        self.ticket = 0;
    }
    fn revoke(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.hide_card();
        self.target.clear();
    }
    fn hide_card(&mut self) {
        if let Some(job) = self.output.take() {
            job.abort();
        }
        self.disable();
        self.link = None;
        self.capable = false;
        self.device_seen = None;
    }
    fn renew(&mut self) {
        if self.blocked {
            return;
        }
        self.lease = Instant::now() + LEASE;
        if !self.worker {
            self.worker = std::thread::Builder::new()
                .name("dsc-output".into())
                .spawn(|| loop {
                    let mut tap = Feed::new();
                    platform::capture(&mut tap);
                    if let Ok(mut b) = bus().lock() {
                        b.ready = false;
                        b.levels = [[0; 24]; 2];
                        b.last = None;
                    }
                    for _ in 0..15 {
                        let Ok(mut b) = bus().lock() else { return };
                        if b.blocked || Instant::now() >= b.lease {
                            b.worker = false;
                            return;
                        }
                        drop(b);
                        std::thread::sleep(Duration::from_millis(100));
                    }
                })
                .is_ok();
        }
    }
    #[cfg(any(unix, test))]
    fn capture_denied(&mut self) {
        self.blocked = true;
        self.ready = false;
        self.last = None;
        self.levels = [[0; 24]; 2];
        self.link = None;
        if let Some(job) = self.output.take() {
            job.abort();
        }
        // Invalidate even an in-flight board acknowledgement on the same link.
        let next = (self.ticket % 0x7fff_ffff) + 1;
        self.disable();
        self.ticket = next;
    }
}
struct Feed {
    pcm: [i16; BLOCK],
    filled: usize,
    analyzer: spectrum::Analyzer,
    last: Instant,
    idle_sent: bool,
}
impl Feed {
    fn new() -> Self {
        Self {
            pcm: [0; BLOCK],
            filled: 0,
            analyzer: spectrum::Analyzer::new(),
            last: Instant::now(),
            idle_sent: false,
        }
    }
    fn running(&self) -> bool {
        bus()
            .lock()
            .is_ok_and(|b| !b.blocked && Instant::now() < b.lease)
    }
    #[cfg(unix)]
    fn denied(&self) {
        if let Ok(mut b) = bus().lock() {
            b.capture_denied();
        }
    }
    fn ready(&self) {
        if let Ok(mut b) = bus().lock() {
            b.ready = true;
        }
    }
    #[cfg(windows)]
    fn silence(&mut self, mut frames: usize) {
        while frames > 0 {
            let n = frames.min(BLOCK / 2);
            self.push(&[0; BLOCK][..n * 2]);
            frames -= n;
        }
    }
    fn idle(&mut self) {
        // A stopped render endpoint produces no silent packets. Clear partial
        // blocks and the FFT window so the next track never starts with a tail.
        if self.last.elapsed() > Duration::from_millis(105)
            && (!self.idle_sent || self.last.elapsed() > Duration::from_millis(450))
        {
            self.filled = 0;
            self.pcm.fill(0);
            if !self.idle_sent {
                self.analyzer = spectrum::Analyzer::new();
            }
            self.idle_sent = true;
            self.publish();
        }
    }
    fn push(&mut self, mut samples: &[i16]) {
        self.idle_sent = false;
        while !samples.is_empty() {
            let n = samples.len().min(BLOCK - self.filled);
            self.pcm[self.filled..self.filled + n].copy_from_slice(&samples[..n]);
            self.filled += n;
            samples = &samples[n..];
            if self.filled == BLOCK {
                self.filled = 0;
                self.publish();
            }
        }
    }
    fn publish(&mut self) {
        let levels = self.analyzer.analyze(&self.pcm);
        self.last = Instant::now();
        let Ok(mut b) = bus().lock() else { return };
        let signal = self.pcm.iter().any(|v| v.unsigned_abs() > 12);
        if signal {
            b.last = Some(self.last);
        }
        b.levels = levels;
        if b.tx.receiver_count() > 0 {
            let audio = (b.may_send_audio() && b.audible()).then(|| Box::new(self.pcm));
            let _ = b.tx.send(Arc::new(Chunk {
                bands: levels,
                audio,
                stamp: self.last,
                ticket: b.ticket,
            }));
        }
    }
}

// Volume spikes, notification sounds and the audio tail after pausing are
// independent of the selected media session. Only synthesize playback when
// the OS and the local player both have no track to present.
fn select_source(song: &mut Value, audible: bool) {
    if audible && !song["key"].as_str().is_some_and(|k| !k.is_empty()) {
        *song = json!({"key":"", "playing":true});
    }
}
// User action only. A denied or explicitly stopped capture must not be
// restarted by a background device poll, even if OS permission remains set.
#[tauri::command]
pub async fn music_capture_access(app: tauri::AppHandle) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        let (tx, rx) = tokio::sync::oneshot::channel();
        app.run_on_main_thread(move || {
            let _ = tx.send(platform::access(true));
        })
        .map_err(|_| "无法请求系统音频权限")?;
        match rx.await.map_err(|_| "系统授权窗口已关闭")? {
            1 => (),
            0 => return Err(
                "请到「系统设置 → 隐私与安全性 → 屏幕与系统音频录制」允许 DSC，然后重新打开应用。"
                    .into(),
            ),
            _ => return Err("系统音频采集需要 macOS 13 或更高版本。".into()),
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
    #[cfg(unix)]
    {
        bus().lock().map_err(|_| "无法读取播放状态")?.blocked = false;
        Ok("正在重新连接电脑输出…".into())
    }
    #[cfg(not(unix))]
    Err("此系统无需单独授权电脑输出".into())
}

#[tauri::command]
pub async fn music_output(settings:tauri::State<'_,crate::app_settings::SettingsManager>,cover_rev:Option<u64>) -> Result<Value, String> {
    let state = {
        let mut b = bus().lock().map_err(|_| "无法读取播放状态")?;
        b.renew();
        let linked = b.recent() && b.capable;
        json!({"capture":b.ready,"captureBlocked":b.blocked,"sound":b.audible(),"connected":linked,
            "linked":linked&&b.link.is_some_and(|t| t.elapsed()<Duration::from_secs(2)),
            "speakerAllowed":linked&&b.allowed,"speaker":linked&&b.allowed&&b.speaking,"speakerActive":linked&&b.active,
            "requested":linked&&b.wanted&&!b.allowed,"id":if linked{b.target.as_str()}else{""}})
    };
    let mut song = super::preview();
    if song.is_none() {
        song = super::read_source(Duration::from_millis(500)).await;
    }
    // Only the current/next cue and changed artwork cross the UI bridge.
    let mut s = song.unwrap_or(Value::Null);
    select_source(&mut s, state["sound"] == true);
    let mut result = state;
    let root=&settings.data_dir;
    super::lyrics::resolve(root,&mut s,true);
    result["autoLyrics"]=json!(super::lyrics::automatic(root));
    if let Some(rev)=s["coverRev"].as_u64().filter(|r|Some(*r)!=cover_rev) {
        if let Some(data)=s.get("cover") {result["cover"]=data.clone()}
        else if let Ok(art)=super::CURRENT_ART.lock() {
            if let Some((_,_,data))=art.as_ref().filter(|(key,id,_)|*key==s["key"] && *id==rev){result["cover"]=data.clone()}
        }
    }
    for k in [
        "album","coverRev","lyricsState","lyricsSource","lyric","translation","nextLyric","cueMs","nextCueMs",
        "title",
        "artist",
        "playing",
        "source",
        "durationMs",
        "positionMs",
        "kbps",
        "key",
        "toggle",
        "next",
        "previous",
    ] {
        if let Some(v) = s.get(k) {
            result[k] = v.clone();
        }
    }
    Ok(result)
}
#[tauri::command]
pub fn music_bands() -> Levels {
    bus()
        .lock()
        .map(|b| if b.audible() { b.levels } else { [[0; 24]; 2] })
        .unwrap_or_default()
}
#[tauri::command]
pub fn music_speaker(id: String, enabled: bool) -> Result<(), String> {
    let mut b = bus().lock().map_err(|_| "音箱状态不可用")?;
    if b.target != id || id.is_empty() || !b.recent() || !b.capable {
        return Err("请先打开已配对屏幕上的音乐卡片".into());
    }
    if enabled && !b.ready {
        return Err("电脑播放设备尚未就绪".into());
    }
    b.ticket = (b.ticket % 0x7fff_ffff) + 1;
    b.allowed = enabled;
    b.wanted = enabled;
    // Wait for the board to confirm the new ticket before sending any PCM.
    b.speaking = false;
    b.active = false;
    Ok(())
}
#[tauri::command]
pub async fn music_transport(action: String, key: String) -> Result<(), String> {
    if !matches!(action.as_str(), "previous" | "next" | "toggle")
        || key.is_empty()
        || key.starts_with("dsc-")
    {
        return Err("此播放源不支持这项操作".into());
    }
    if let Ok(Some(song)) = timeout(Duration::from_millis(800), super::system::sample()).await {
        if song["key"] == key
            && song[&action] == true
            && matches!(
                timeout(
                    Duration::from_secs(2),
                    super::system::control(&action, &Value::Null, &song)
                )
                .await,
                Ok(Some(true))
            )
        {
            return Ok(());
        }
    }
    Err("播放器已切换或未接受操作".into())
}
// Revoke on device identity changes as well as on ordinary relay shutdown.
// A slow metadata response must never grant a fresh lease on an old session.
pub(crate) fn disconnect() {
    if let Ok(mut b) = bus().lock() {
        b.revoke();
    }
    if let Ok(mut source) = super::SOURCE.lock() { source.0 = None; }
    if let Ok(mut slot) = super::CURRENT.lock() {
        *slot = None;
    }
}
pub(super) struct Link {
    pub supported: bool,
    epoch: u64,
}
impl Drop for Link {
    fn drop(&mut self) {
        if let Ok(mut b) = bus().lock() {
            if b.epoch == self.epoch {
                b.revoke();
            }
        }
    }
}
impl Link {
    pub(super) fn new() -> Self {
        Self {
            supported: false,
            epoch: bus().lock().map(|b| b.epoch).unwrap_or_default(),
        }
    }
    pub(super) fn current(&self) -> bool {
        bus().lock().is_ok_and(|b| b.epoch == self.epoch)
    }
    pub(super) fn prepare(&self, song: &mut Value) {
        if !self.supported {
            return;
        }
        let Ok(b) = bus().lock() else { return };
        if b.epoch != self.epoch {
            return;
        }
        select_source(song, b.audible());
        song["capture"] = json!(b.ready);
        song["speakerAllowed"] = json!(b.allowed && b.recent());
        song["outputTicket"] = json!(b.ticket);
    }
    pub(super) fn accept(
        &mut self,
        reply: &Value,
        base: &url::Url,
        target: &super::StreamingTarget,
    ) {
        if reply["visible"] == false {
            // The card left the visible deck. Keep the metadata relay, but
            // release the capture lease and drop queued audio immediately.
            if let Ok(mut b) = bus().lock() {
                if b.epoch == self.epoch { b.hide_card(); }
            }
            self.supported = false;
            return;
        }
        if reply["rhythm"] != 1 {
            return;
        }
        self.supported = true;
        let Ok(mut b) = bus().lock() else { return };
        if b.epoch != self.epoch {
            return;
        }
        if !b.recent() || b.target != target.device_id {
            b.disable();
        }
        b.renew();
        b.target.clone_from(&target.device_id);
        b.device_seen = Some(Instant::now());
        b.capable = true;
        if reply["outputTicket"].as_u64() == Some(b.ticket) {
            b.speaking = b.allowed && reply["speaker"] == true;
            b.active = b.speaking && reply["speakerActive"] == true;
            b.wanted = reply["speakerRequested"] == true;
        }
        if b.output.is_none() && b.ready {
            let Ok(url) = base.join("/v1/music/live") else {
                return;
            };
            let token = target.token.clone();
            let epoch = self.epoch;
            b.output = Some(tauri::async_runtime::spawn(async move {
                let Ok(client) = reqwest::Client::builder()
                    .http1_only()
                    .tcp_nodelay(true)
                    .no_proxy()
                    .redirect(reqwest::redirect::Policy::none())
                    .build()
                else {
                    return;
                };
                loop {
                    if bus()
                        .lock()
                        .is_ok_and(|b| b.epoch == epoch && b.recent() && b.ready)
                    {
                        let _ = stream(&client, &url, &token, epoch).await;
                    }
                    tokio::time::sleep(Duration::from_millis(330)).await;
                }
            }));
        }
    }
}
// Audio never enters the HTTP/JSON metadata queue. A late write tears the
// connection down, including any partial packet; no backlog or recording.
fn encode(chunk: &Chunk, audio: bool, out: &mut [u8; 3896]) -> usize {
    out[..4].copy_from_slice(b"DR\x01\x00");
    out[4..8].copy_from_slice(&(chunk.ticket as u32).to_le_bytes());
    out[8..32].copy_from_slice(&chunk.bands[0]);
    out[32..56].copy_from_slice(&chunk.bands[1]);
    if let Some(samples) = chunk.audio.as_deref().filter(|_| audio) {
        out[3] = 1;
        for (bytes, v) in out[56..].chunks_exact_mut(2).zip(samples) {
            bytes.copy_from_slice(&v.to_le_bytes());
        }
        out.len()
    } else {
        56
    }
}
async fn stream(client: &reqwest::Client, url: &url::Url, token: &str, epoch: u64) -> Option<()> {
    let response = timeout(
        Duration::from_millis(1400),
        client
            .get(url.clone())
            .bearer_auth(token)
            .header("Connection", "Upgrade")
            .header("Upgrade", "DSC-Rhythm/1")
            .send(),
    )
    .await
    .ok()?
    .ok()?;
    if response.status() != reqwest::StatusCode::SWITCHING_PROTOCOLS
        || response.headers().get("Upgrade")? != "DSC-Rhythm/1"
    {
        return None;
    }
    let mut io = timeout(Duration::from_secs(1), response.upgrade())
        .await
        .ok()?
        .ok()?;
    let mut rx = bus().lock().ok()?.tx.subscribe();
    let mut packet = [0u8; 3896];
    let mut quiet = None::<Instant>;
    loop {
        let chunk = match timeout(Duration::from_millis(1300), rx.recv()).await.ok()? {
            Ok(c) => c,
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(_) => return None,
        };
        if chunk.stamp.elapsed() > Duration::from_millis(95) {
            continue;
        }
        let audio = {
            let b = bus().lock().ok()?;
            if b.epoch != epoch || !b.recent() || !b.ready {
                return None;
            }
            if b.ticket != chunk.ticket {
                continue;
            }
            b.may_send_audio()
        };
        if chunk.audio.is_none() && chunk.bands == [[0; 24]; 2] {
            if quiet.is_some_and(|q| q.elapsed() < Duration::from_millis(370)) {
                continue;
            }
            quiet = Some(Instant::now());
        } else {
            quiet = None;
        }
        let n = encode(&chunk, audio, &mut packet);
        timeout(Duration::from_millis(160), io.write_all(&packet[..n]))
            .await
            .ok()?
            .ok()?;
        if let Ok(mut b) = bus().lock() {
            if b.epoch != epoch {
                return None;
            }
            b.link = Some(Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stopped_capture_rejects_background_renewal_and_stale_pcm() {
        let mut b = Bus::new();
        let now = Instant::now();
        b.device_seen = Some(now);
        b.link = Some(now);
        b.last = Some(now);
        b.ticket = 12;
        b.allowed = true;
        b.active = true;
        b.speaking = true;
        b.ready = true;
        b.levels[1][5] = 235;
        assert!(b.audible() && b.may_send_audio());
        let lease = b.lease;
        b.capture_denied();
        b.renew();
        assert!(!b.worker && b.blocked && b.lease == lease);
        assert!(!b.audible() && !b.may_send_audio() && !b.active);
        assert!(b.ticket != 12 && b.link.is_none() && b.levels == [[0; 24]; 2]);
        // Recovering the OS grant alone never reauthorizes a paired speaker.
        b.blocked = false;
        b.ready = true;
        assert!(!b.allowed && !b.speaking && !b.may_send_audio());
    }
    #[test]
    fn pause_keeps_timeline_despite_audio_tail_or_notification() {
        for key in ["dsc-1", "system-session"] {
            let mut s = json!({"key":key, "title":"Paused", "playing":false, "lrc":"example", "positionMs":100, "coverRev":9});
            let expected = s.clone();
            for audible in [true, false, true] {
                select_source(&mut s, audible);
                assert_eq!(s, expected);
            }
        }
        let mut fallback = json!({"key":""});
        select_source(&mut fallback, true);
        assert_eq!(fallback, json!({"key":"", "playing":true}));
    }
    #[test]
    fn hidden_card_releases_audio_but_keeps_the_relay_epoch() {
        let mut b = Bus::new();
        b.epoch = 15; b.device_seen = Some(Instant::now());
        b.allowed = true; b.speaking = true; b.ticket = 8;
        assert!(b.may_send_audio());
        b.hide_card();
        assert!(!b.may_send_audio() && !b.recent() && !b.allowed && b.ticket == 0);
        assert_eq!(b.epoch, 15);
        b.revoke();
        assert_ne!(b.epoch, 15);
    }
    #[test]
    fn disconnect_and_fast_reconnect_discard_late_ack() {
        let mut old = Link::new();
        let base = url::Url::parse("http://127.0.0.1").unwrap();
        let target = super::super::StreamingTarget {
            device_id: "screen".into(),
            address: base.to_string(),
            token: String::new(),
            capabilities: vec![],
        };
        {
            let mut b = bus().lock().unwrap();
            b.capable = true;
            b.target.clone_from(&target.device_id);
            b.device_seen = Some(Instant::now());
            b.allowed = true;
            b.speaking = true;
            b.ticket = 1;
            assert!(b.may_send_audio());
        }
        disconnect();
        let new = Link::new();
        assert!(new.current());
        assert!(!old.current());
        old.accept(
            &json!({"rhythm":1,"outputTicket":1,"speaker":true}),
            &base,
            &target,
        );
        drop(old);
        assert!(new.current());
        let b = bus().lock().unwrap();
        assert!(!b.may_send_audio() && !b.recent() && !b.capable && b.target.is_empty());
    }
    #[test]
    fn no_pcm_without_consent_even_if_already_queued() {
        let mut packet = [0; 3896];
        let mut bands = [[0; 24]; 2];
        bands[0][5] = 77;
        bands[1][16] = 162;
        let chunk = Chunk {
            bands,
            ticket: 0x12345678,
            audio: Some(Box::new([0x7abc; BLOCK])),
            stamp: Instant::now(),
        };
        assert_eq!(encode(&chunk, true, &mut packet), 3896);
        assert_eq!(&packet[..8], b"DR\x01\x01\x78\x56\x34\x12");
        assert_eq!(&packet[56..58], &[0xbc, 0x7a]);
        assert_eq!(encode(&chunk, false, &mut packet), 56);
        assert_eq!(packet[3], 0);
        assert_eq!(packet[13], 77);
        assert_eq!(packet[48], 162);
    }
    #[test]
    #[ignore = "Requires a real logged-in audio session; reports only block counts and peaks"]
    fn capture_output() {
        let mut rx = {
            let mut b = bus().lock().unwrap();
            b.renew();
            b.tx.subscribe()
        };
        let start = Instant::now();
        let mut ready = false;
        let mut blocks = 0;
        let mut peaks = [0u8; 2];
        while start.elapsed() < Duration::from_secs(3) {
            if let Ok(b) = bus().lock() {
                ready |= b.ready;
            }
            if let Ok(block) = rx.try_recv() {
                assert!(block.audio.is_none());
                blocks += 1;
                for (p, band) in peaks.iter_mut().zip(&block.bands) {
                    *p = (*p).max(*band.iter().max().unwrap());
                }
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        eprintln!("render ready={ready} buffers={blocks} channel peaks={peaks:?}");
        assert!(ready && blocks > 0);
    }
}
