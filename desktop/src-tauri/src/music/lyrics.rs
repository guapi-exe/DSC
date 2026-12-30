//! One lyric timeline per recording, shared by the desktop and the paired screen.
use super::*;
use crate::{app_settings::SettingsManager, store};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Debug)]
struct Cue {
    ms: i64,
    text: String,
    translation: Option<String>,
}
pub(super) struct Sheet {
    pub text: String,
    source: &'static str,
    cues: Vec<Cue>,
}
fn stamp(tag: &str) -> Option<i64> {
    let (m, s) = tag.split_once(':')?;
    let (s, f) = s.split_once(['.', ':']).unwrap_or((s, ""));
    if m.is_empty()
        || s.is_empty()
        || ![m, s, f]
            .iter()
            .all(|x| x.bytes().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let (m, s) = (m.parse::<u32>().ok()?, s.parse::<u32>().ok()?);
    if m > 1440 || s > 59 {
        return None;
    }
    let sub = f
        .bytes()
        .take(3)
        .zip([100, 10, 1])
        .map(|(d, k)| (d - b'0') as u32 * k)
        .sum::<u32>();
    Some((m * 60000 + s * 1000 + sub) as i64)
}
fn display(s: &str) -> String {
    s.trim().chars().take(256).collect()
}
impl Sheet {
    pub(super) fn parse(text: String, source: &'static str) -> Option<Self> {
        if text.is_empty()
            || text.len() > LIMIT
            || text.contains('\0')
            || json!(&text).to_string().len() > 86000
        {
            return None;
        }
        let mut offset = 0;
        let mut raw = Vec::new();
        for row in text.trim_start_matches('\u{feff}').split(['\n', '\r']) {
            let mut line = row.trim_start();
            let start = raw.len();
            while let Some((tag, tail)) = line.strip_prefix('[').and_then(|l| l.split_once(']')) {
                if let Some(ms) = stamp(tag) {
                    if raw.len() >= 768 {
                        break;
                    }
                    raw.push((ms, ""));
                } else if let Some(n) = tag
                    .strip_prefix("offset:")
                    .and_then(|n| n.parse::<i64>().ok())
                    .filter(|n| (-600000..=600000).contains(n))
                {
                    offset = n;
                } else {
                    break;
                }
                line = tail;
            }
            for (_, v) in &mut raw[start..] {
                *v = line.trim()
            }
            if raw.len() >= 768 {
                break;
            }
        }
        if !raw.iter().any(|(_, v)| !v.is_empty()) {
            return None;
        }
        raw.sort_by_key(|r| r.0);
        let mut cues: Vec<Cue> = Vec::new();
        for (ms, v) in raw {
            let ms = ms - offset;
            if let Some(c) = cues.last_mut().filter(|c| c.ms == ms) {
                if c.translation.is_none() && v != c.text && !v.is_empty() {
                    c.translation = Some(display(v))
                }
            } else {
                cues.push(Cue {
                    ms,
                    text: display(v),
                    translation: None,
                })
            }
        }
        Some(Self { text, source, cues })
    }

    // A provider might timestamp its no-lyrics notice. A lone label is not
    // a timeline. Hold an actual instrumental label only as a last resort.
    pub(super) fn synced(&self) -> bool {
        self.cues
            .iter()
            .filter(|c| !matches!(c.text.as_str(), "" | "/" | "//" | "…" | "..." | "-" | "--"))
            .nth(1)
            .is_some()
    }
    pub(super) fn instrumental(&self) -> bool {
        self.cues.iter().any(|c| {
            let label = c.text.trim();
            label.starts_with("纯音乐")
                || label.starts_with("純音樂")
                || label.starts_with("此歌曲为没有填词的纯音乐")
                || label.eq_ignore_ascii_case("instrumental")
        })
    }
    fn annotate(&self, s: &mut Value) {
        let ms = s["positionMs"].as_i64().unwrap_or(0);
        let i = self.cues.partition_point(|c| c.ms <= ms);
        if let Some(c) = i.checked_sub(1).and_then(|i| self.cues.get(i)) {
            s["lyric"] = json!(c.text);
            s["cueMs"] = json!(c.ms);
            if let Some(t) = &c.translation {
                s["translation"] = json!(t);
            }
        }
        if let Some(c) = self.cues.get(i) {
            s["nextLyric"] = json!(c.text);
            s["nextCueMs"] = json!(c.ms);
        }
    }
}

// Attach translations by timestamp, not row index. Translated files can
// omit credits/empty lines or use centiseconds instead of milliseconds.
pub(super) fn bilingual(original: &str, translated: &str, origin: &'static str) -> Option<Sheet> {
    let sheet = Sheet::parse(original.to_owned(), origin)?;
    let Some(other) = Sheet::parse(translated.to_owned(), origin) else {
        return Some(sheet);
    };
    let mut result = String::new();
    let mut next = 0;
    let mut count = 0;
    for (index, cue) in sheet.cues.iter().enumerate() {
        let ms = cue.ms.max(0);
        let time = format!("[{:02}:{:02}.{:03}]", ms / 60000, ms / 1000 % 60, ms % 1000);
        let mut append = |s: &str| {
            result.push_str(&time);
            result.push_str(s);
            result.push('\n');
            count += 1;
        };
        append(&cue.text);
        if let Some(text) = cue.translation.as_ref() {
            append(text);
            continue;
        }
        if cue.text.is_empty() {
            continue;
        }
        while next < other.cues.len() && other.cues[next].ms < cue.ms - 280 {
            next += 1;
        }
        let candidate = other.cues[next..]
            .iter()
            .enumerate()
            .take_while(|(_, t)| t.ms <= cue.ms + 280)
            .filter(|(_, t)| !matches!(t.text.as_str(), "" | "//" | "/") && t.text != cue.text)
            .min_by_key(|(_, t)| t.ms.abs_diff(cue.ms));
        if let Some((i, t)) = candidate {
            if sheet
                .cues
                .get(index + 1)
                .is_some_and(|c| c.ms.abs_diff(t.ms) < cue.ms.abs_diff(t.ms))
            {
                continue;
            }
            next += i + 1;
            append(&t.text);
        }
    }
    if count > 768 {
        return Some(sheet);
    }
    Sheet::parse(result, origin).or(Some(sheet))
}

fn decode(bytes: &[u8]) -> Option<String> {
    if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        if bytes.len() % 2 != 0 {
            return None;
        }
        let get = if bytes[0] == 0xff {
            u16::from_le_bytes
        } else {
            u16::from_be_bytes
        };
        String::from_utf16(
            &bytes[2..]
                .chunks_exact(2)
                .map(|c| get([c[0], c[1]]))
                .collect::<Vec<_>>(),
        )
        .ok()
    } else {
        std::str::from_utf8(bytes)
            .ok()
            .map(|s| s.trim_start_matches('\u{feff}').to_owned())
    }
}
fn read_file(path: &Path, source: &'static str) -> Option<Sheet> {
    let file = store::read_bounded(path, LIMIT).ok()?;
    Sheet::parse(decode(&file)?, source)
}
pub(super) fn norm(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '（' => '(',
            '）' => ')',
            _ => c,
        })
        .flat_map(char::to_lowercase)
        .filter(|c| !c.is_whitespace() && !"、，,；;＆&／/\\·-–—_".contains(*c))
        .collect()
}
fn find_in(folder: &Path, title: &str, artist: &str) -> Option<Sheet> {
    let artist = norm(artist);
    let mut names = Vec::new();
    for t in [title, catalog::short_title(title)] {
        let title = norm(t);
        if title.is_empty() {
            return None;
        }
        names.extend([
            format!("{artist}{title}"),
            format!("{title}{artist}"),
            title,
        ]);
    }
    let mut candidates = Vec::new();
    for dir in std::fs::read_dir(folder).ok()?.take(2048).flatten() {
        let path = dir.path();
        if !path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("lrc"))
        {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|x| x.to_str()) else {
            continue;
        };
        let stem = norm(stem);
        if let Some(i) = names.iter().position(|s| s == &stem) {
            candidates.push((i, path));
        }
    }
    candidates.sort();
    candidates
        .into_iter()
        .take(8)
        .find_map(|(_, path)| read_file(&path, "local"))
}

fn imported(root: &Path, key: &str) -> PathBuf {
    use sha2::{Digest, Sha256};
    root.join("lyrics")
        .join(format!("{:x}.lrc", Sha256::digest(key.as_bytes())))
}
fn local(root: &Path, key: &str, title: &str, artist: &str) -> Option<Sheet> {
    if let Some(sheet) = read_file(&imported(root, key), "import") {
        return Some(sheet);
    }
    let music = dirs::audio_dir()?;
    [
        "Lyrics",
        "",
        "QQMusic/Lyrics",
        "QQMusic/Lyric",
        "CloudMusic/Lyrics",
        "KuGou/Lyric",
    ]
    .iter()
    .find_map(|dir| find_in(&music.join(dir), title, artist))
}

// A small direct-mapped cache: one verified recording per bucket. A collision
// evicts only that bucket and never matches a different record. Keep it apart
// from user-imported .lrc files, and never cache negative responses.
#[derive(Clone)]
struct CacheKey {
    dir: PathBuf,
    digest: String,
}
impl CacheKey {
    fn new(root: &Path, title: &str, artist: &str, ms: u64) -> Option<Self> {
        use sha2::{Digest, Sha256};
        let title = norm(title);
        let artist = norm(artist);
        if title.is_empty() || artist.is_empty() || !(10000..=3600000).contains(&ms) {
            return None;
        }
        let id = format!("{}\0{}\0{}", title, artist, (ms + 500) / 1000);
        Some(Self {
            dir: root.join("lyrics-cache-v1"),
            digest: format!("{:x}", Sha256::digest(id.as_bytes())),
        })
    }
    fn path(&self) -> PathBuf {
        self.dir.join(format!("{}.lrc", &self.digest[..2]))
    }
    fn regular_dir(&self) -> bool {
        self.dir
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir() && !m.is_symlink())
    }
    fn read(&self) -> Option<Sheet> {
        if !self.regular_dir() {
            return None;
        }
        let path = self.path();
        let meta = path.symlink_metadata().ok()?;
        if !meta.is_file()
            || meta.modified().ok()?.elapsed().ok()? > Duration::from_secs(30 * 86400)
        {
            return None;
        }
        let bytes = store::read_bounded(&path, LIMIT + 80).ok()?;
        let (id, body) = std::str::from_utf8(&bytes).ok()?.split_once('\n')?;
        if id != self.digest {
            return None;
        }
        let sheet = Sheet::parse(body.to_owned(), "cache")?;
        (sheet.synced() && !sheet.instrumental()).then_some(sheet)
    }
    fn write(&self, sheet: &Sheet) {
        if !sheet.synced() || sheet.instrumental() {
            return;
        }
        if std::fs::create_dir_all(&self.dir).is_err() || !self.regular_dir() {
            return;
        }
        let record = format!("{}\n{}", self.digest, sheet.text);
        let _ = store::atomic_bytes(&self.path(), record.as_bytes());
    }
}

struct Entry {
    cache: Option<CacheKey>,
    key: String,
    title: String,
    artist: String,
    duration: u64,
    player: String,
    attempts: u8,
    since: Instant,
    last_action: Option<Instant>,
    state: &'static str,
    sheet: Option<Arc<Sheet>>,
}
impl Entry {
    fn from(s: &Value) -> Self {
        let field = |k: &str| s[k].as_str().unwrap_or_default().to_owned();
        Self {
            cache: None,
            key: field("key"),
            title: field("title"),
            player: field("source"),
            attempts: 0,
            artist: field("artist"),
            duration: s["durationMs"].as_u64().unwrap_or_default(),
            since: Instant::now(),
            last_action: None,
            state: "checking",
            sheet: None,
        }
    }
    fn store(&mut self, sheet: Sheet) {
        self.sheet = Some(Arc::new(sheet));
        self.state = "ready";
    }
    fn can_search(&self) -> bool {
        !self.title.trim().is_empty() && !self.artist.trim().is_empty()
    }
    fn due(&self, manual: bool) -> bool {
        if self.sheet.is_some()
            || !self.can_search()
            || matches!(self.state, "checking" | "searching")
        {
            return false;
        }
        if manual {
            return true;
        }
        if self.since.elapsed() < Duration::from_millis(550) {
            return false;
        }
        self.wait().is_some_and(|delay| delay.is_zero())
    }
    fn wait(&self) -> Option<Duration> {
        let wait = match self.state {
            "none" | "busy" => 0,
            // Partial replies are not an outage. Retry dropped requests even on
            // long recordings without making a healthy empty result poll forever.
            "error" | "partial" if self.attempts == 1 => 2,
            "error" | "partial" if self.attempts == 2 => 10,
            "error" => 45,
            "partial" => 90,
            "missing" => 900,
            _ => return None,
        };
        Some(
            Duration::from_secs(wait)
                .saturating_sub(self.last_action.map_or(Duration::ZERO, |t| t.elapsed())),
        )
    }
    fn visible(&self, enabled: bool, known: bool, available: bool) -> &'static str {
        let auto = enabled && known && available;
        match self.state {
            "none" if !self.can_search() => "incomplete",
            "none" if !enabled => "disabled",
            "none" if !known => "manual",
            "none" if !available => "incomplete",
            "none" => "checking",
            // Older screens render 'retrying' as a service failure. The first
            // backoffs are part of one lookup; do not flash an error or a button.
            "error" | "partial" if auto && self.attempts < 3 => "searching",
            "partial" => "missing",
            other => other,
        }
    }
    fn schedule(&mut self, manual: bool) {
        if !self.due(manual) {
            return;
        }
        self.last_action = Some(Instant::now());
        self.attempts = if manual {
            1
        } else {
            self.attempts.saturating_add(1)
        };
        self.state = "searching";
        let (key, since, player, title, artist, ms) = (
            self.key.clone(),
            self.since,
            self.player.clone(),
            self.title.clone(),
            self.artist.clone(),
            self.duration,
        );
        tauri::async_runtime::spawn(async move {
            // Only the foreground recording can occupy the lookup slot. A stale
            // request gets dropped, including its socket, when playback changes.
            let current = || {
                BOOK.lock().ok().is_some_and(|book| {
                    book.front().is_some_and(|e| {
                        e.key == key
                            && e.since == since
                            && e.sheet.is_none()
                            && e.state == "searching"
                    })
                }) && (manual || enabled())
            };
            let mut work = std::pin::pin!(async {
                let _guard = SEARCH.lock().await;
                if !current() {
                    return None;
                }
                Some(catalog::find(&player, &title, &artist, ms).await)
            });
            let result = loop {
                if !current() {
                    break None;
                }
                if let Ok(done) = timeout(Duration::from_millis(220), work.as_mut()).await {
                    break done;
                }
            };
            let (sheet, state) = match result {
                Some(Ok(sheet)) => (Some(sheet), "ready"),
                Some(Err(catalog::Failure::Invalid | catalog::Failure::Missing)) => {
                    (None, "missing")
                }
                Some(Err(catalog::Failure::Partial)) => (None, "partial"),
                Some(Err(catalog::Failure::Unavailable)) => (None, "error"),
                None => (None, "none"),
            };
            complete(&key, since, sheet, state);
        });
    }
}
static BOOK: Mutex<VecDeque<Entry>> = Mutex::new(VecDeque::new());
static SEARCH: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static AUTO: OnceLock<std::sync::atomic::AtomicBool> = OnceLock::new();
fn preference(root: &Path) -> bool {
    let path = root.join("music-lyrics.json");
    store::read_bounded(&path, 1024)
        .ok()
        .and_then(|b| serde_json::from_slice::<bool>(&b).ok())
        .unwrap_or_else(|| matches!(path.try_exists(), Ok(false)))
}
fn setting(root: &Path) -> &'static std::sync::atomic::AtomicBool {
    AUTO.get_or_init(|| std::sync::atomic::AtomicBool::new(preference(root)))
}
fn enabled() -> bool {
    AUTO.get()
        .is_some_and(|v| v.load(std::sync::atomic::Ordering::Relaxed))
}
fn complete(key: &str, since: Instant, sheet: Option<Sheet>, status: &'static str) {
    if let Ok(mut entries) = BOOK.lock() {
        if let Some(e) = entries
            .iter_mut()
            .find(|e| e.key == key && e.since == since && e.sheet.is_none())
        {
            if let Some(sheet) = sheet {
                e.store(sheet);
                if status == "ready" {
                    if let (Some(cache), Some(timeline)) = (e.cache.clone(), e.sheet.clone()) {
                        tauri::async_runtime::spawn_blocking(move || cache.write(&timeline));
                    }
                }
            } else {
                if matches!(status, "missing" | "partial" | "error") {
                    e.last_action = Some(Instant::now());
                }
                if status == "none" {
                    e.attempts = 0;
                }
                e.state = status
            }
        }
    }
}

// Both consumers poll this. Only the first schedules I/O; subsequent ticks just
// seek in the compact timeline. Keep new tracks from spamming network requests.
pub(super) fn resolve(root: &Path, s: &mut Value, desktop: bool) -> Option<Arc<Sheet>> {
    setting(root);
    let key = s["key"]
        .as_str()
        .filter(|k| !k.is_empty() && k.len() <= 80)?;
    let mut entries = BOOK.lock().ok()?;
    let cached = entries
        .iter()
        .position(|e| e.key == key)
        .and_then(|i| entries.remove(i));
    // Some players publish metadata in stages, reusing their session key.
    let field = |name: &str| s[name].as_str().unwrap_or_default().trim();
    let ms = s["durationMs"].as_u64().unwrap_or_default();
    let mut e = if let Some(mut e) = cached.filter(|e| {
        (field("title").is_empty() || field("title") == e.title.trim())
            && (field("artist").is_empty() || field("artist") == e.artist.trim())
            && (ms == 0 || e.duration == 0 || ms.abs_diff(e.duration) <= 3000)
    }) {
        if ms > 0 {
            if ms != e.duration {
                e.cache = CacheKey::new(root, &e.title, &e.artist, ms);
            }
            e.duration = ms;
        }
        if e.player.is_empty() {
            e.player = field("source").to_string();
        }
        e
    } else {
        let mut e = Entry::from(s);
        e.cache = CacheKey::new(root, &e.title, &e.artist, e.duration);
        let cache = e.cache.clone();
        if e.title.is_empty() {
            return None;
        }
        let (root, key, title, artist, since) = (
            root.to_owned(),
            e.key.clone(),
            e.title.clone(),
            e.artist.clone(),
            e.since,
        );
        tauri::async_runtime::spawn_blocking(move || {
            let sheet =
                local(&root, &key, &title, &artist).or_else(|| cache.and_then(|c| c.read()));
            complete(&key, since, sheet, "none")
        });
        e
    };
    if let Some(lrc) = s["lrc"].as_str().filter(|t| {
        !t.is_empty()
            && e.sheet
                .as_ref()
                .is_none_or(|a| a.source != "import" && a.text != *t)
    }) {
        if let Some(sheet) = Sheet::parse(lrc.to_owned(), "player") {
            e.store(sheet);
        }
    }
    let known = s["musicTrack"] == true || key.starts_with("dsc-");
    let available = e.can_search() && (10000..=3600000).contains(&e.duration);
    let auto = enabled() && known && available;
    if auto {
        e.schedule(false);
    }
    let sheet = e.sheet.clone();
    let visible = e.visible(enabled(), known, available);
    if let Some(map) = s.as_object_mut() {
        for name in [
            "lyricsSource",
            "lyric",
            "translation",
            "nextLyric",
            "cueMs",
            "nextCueMs",
        ] {
            map.remove(name);
        }
    }
    s["lyricsState"] = json!(visible);
    if let Some(sheet) = sheet.as_ref() {
        s["lyricsSource"] = json!(sheet.source);
        if desktop {
            sheet.annotate(s)
        }
    }
    entries.push_front(e);
    entries.truncate(8);
    sheet
}
pub(super) fn request(key: &str) -> Result<(), String> {
    let mut entries = BOOK.lock().map_err(|_| "歌词暂不可用")?;
    let e = entries
        .front_mut()
        .filter(|e| e.key == key)
        .ok_or("歌曲已切换")?;
    if !e.can_search() {
        return Err("缺少歌名或歌手，可导入 LRC".into());
    }
    if e.state == "checking" {
        return Err("正在读取本地歌词".into());
    }
    e.schedule(true);
    Ok(())
}

pub(super) fn automatic(root: &Path) -> bool {
    setting(root).load(std::sync::atomic::Ordering::Relaxed)
}

#[tauri::command]
pub async fn music_auto_lyrics(
    settings: tauri::State<'_, SettingsManager>,
    enabled: bool,
) -> Result<(), String> {
    let root = &settings.data_dir;
    store::atomic_json(&root.join("music-lyrics.json"), &enabled)?;
    let was = setting(root).swap(enabled, std::sync::atomic::Ordering::Relaxed);
    if enabled && !was {
        if let Ok(mut entries) = BOOK.lock() {
            for entry in entries
                .iter_mut()
                .filter(|e| matches!(e.state, "error" | "partial" | "missing"))
            {
                entry.last_action = None;
                entry.attempts = 0;
                entry.state = "none";
            }
        }
    }
    Ok(())
}

// The local queue can play without a paired screen or an open spectrum view.
// Reuse the track book; never wake audio capture just to get the timeline.
#[tauri::command]
pub fn music_queue_lyrics(
    settings: tauri::State<'_, SettingsManager>,
    key: String,
) -> Result<Value, String> {
    let Some(mut song) = super::local().filter(|s| s["key"] == key && s["playing"] == true) else {
        return Ok(json!({"state":"idle"}));
    };
    if let Some(m) = song.as_object_mut() {
        m.remove("cover");
    }
    let sheet = resolve(&settings.data_dir, &mut song, false);
    // A local queue may have no paired screen polling on its behalf.
    let retry_in_ms = if sheet.is_none() && enabled() && song["lyricsState"] != "incomplete" {
        BOOK.lock().ok().and_then(|entries| {
            entries
                .front()
                .filter(|e| e.key == key && matches!(e.state, "error" | "partial"))
                .and_then(Entry::wait)
                .map(|d| d.as_millis() as u64 + 50)
        })
    } else {
        None
    };
    Ok(
        json!({"state":song["lyricsState"], "text":sheet.as_deref().map(|v|v.text.as_str()),"retryInMs":retry_in_ms}),
    )
}

#[tauri::command]
pub async fn music_track_lyrics(
    settings: tauri::State<'_, SettingsManager>,
    key: String,
    text: Option<String>,
) -> Result<(), String> {
    let Some(text) = text else {
        return request(&key);
    };
    let sheet = Sheet::parse(text, "import").ok_or("请使用含时间戳且不超过 64 KiB 的 LRC 文件")?;
    let since = {
        let entries = BOOK.lock().map_err(|_| "歌词暂不可用")?;
        entries
            .iter()
            .find(|e| e.key == key)
            .ok_or("歌曲已切换")?
            .since
    };
    let path = imported(&settings.data_dir, &key);
    std::fs::create_dir_all(path.parent().ok_or("未找到歌词目录")?)
        .map_err(|_| "无法创建歌词目录")?;
    store::atomic_bytes(&path, sheet.text.as_bytes())?;
    if let Some(e) = BOOK
        .lock()
        .map_err(|_| "歌词暂不可用")?
        .iter_mut()
        .find(|e| e.key == key && e.since == since)
    {
        e.store(sheet)
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seeks_and_merges_translations() {
        let sheet = Sheet::parse(
            "\u{feff}[offset:+200]\n[00:01:25][00:10.000]样例甲\n[00:01.25]A\n[00:08]样例乙".into(),
            "local",
        )
        .unwrap();
        for (at, want) in [
            (1050, "样例甲"),
            (9799, "样例乙"),
            (9800, "样例甲"),
            (1051, "样例甲"),
            (1049, ""),
        ] {
            let mut s = json!({"positionMs":at});
            sheet.annotate(&mut s);
            assert_eq!(s["lyric"].as_str().unwrap_or_default(), want);
            if at == 1051 {
                assert_eq!(s["translation"], "A");
                assert_eq!(s["nextLyric"], "样例乙")
            }
        }
        assert!(Sheet::parse("[00:75]invalid\n[ti:X]".into(), "local").is_none());
    }
    #[test]
    fn local_files_prefer_artist_and_handle_unicode() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("带空格.lrc"), "[00:01]Other").unwrap();
        let bytes = "\u{feff}[00:01]例"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        std::fs::write(d.path().join("带空格 - 甲、乙.LRC"), bytes).unwrap();
        assert_eq!(
            find_in(d.path(), "带 空 格", "甲 / 乙").unwrap().cues[0].text,
            "例"
        );
        assert!(find_in(d.path(), "../带空格", "甲").is_none());
    }

    #[test]
    fn preference_defaults_only_when_unset() {
        let root = tempfile::tempdir().unwrap();
        assert!(preference(root.path()));
        let p = root.path().join("music-lyrics.json");
        for (s, want) in [("false", false), ("true", true), ("?", false)] {
            std::fs::write(&p, s).unwrap();
            assert_eq!(preference(root.path()), want);
        }
    }
    #[test]
    fn replays_verified_cached_timing_but_rejects_other_versions() {
        let d = tempfile::tempdir().unwrap();
        let key = |title, artist, ms| CacheKey::new(d.path(), title, artist, ms).unwrap();
        let original = key("Sample song", "甲 / 乙", 189231);
        assert!(original.read().is_none());
        original.write(&Sheet::parse("[00:00]暂无歌词".into(), "qq").unwrap());
        assert!(!original.path().exists());
        original.write(&Sheet::parse("[00:01]甲\n[00:01]A\n[00:05]乙".into(), "qq").unwrap());
        let replay = key("Sample Song", "甲、乙", 189000).read().unwrap();
        let mut s = json!({"positionMs":2700});
        replay.annotate(&mut s);
        assert_eq!(s["translation"], "A");
        assert_eq!(s["nextCueMs"], 5000);
        for other in [
            key("Sample Song (live)", "甲、乙", 189000),
            key("Sample Song", "甲、乙", 198000),
            key("Sample Song", "甲", 189000),
        ] {
            // Put the original bytes in the wrong bucket on purpose.
            std::fs::write(other.path(), std::fs::read(original.path()).unwrap()).unwrap();
            assert!(other.read().is_none());
        }
        let file = std::fs::File::options()
            .write(true)
            .open(original.path())
            .unwrap();
        file.set_modified(std::time::SystemTime::now() - Duration::from_secs(31 * 86400))
            .unwrap();
        assert!(original.read().is_none());
    }
    #[test]
    fn transient_lookup_is_quiet_and_keeps_recovering() {
        let mut e = Entry::from(&json!({"title":"sample","artist":"artist","durationMs":189000}));
        e.since -= Duration::from_secs(5);
        for status in ["partial", "error"] {
            e.state = status;
            for attempt in 1..=2 {
                e.attempts = attempt;
                assert_eq!(e.visible(true, true, true), "searching");
            }
            e.attempts = 3;
            assert_eq!(
                e.visible(true, true, true),
                if status == "partial" {
                    "missing"
                } else {
                    "error"
                }
            );
            e.last_action = Some(Instant::now() - Duration::from_secs(91));
            assert!(e.due(false));
            e.last_action = Some(Instant::now());
            assert!(!e.due(false));
        }
    }
    #[test]
    fn backoff_while_searching_or_offline() {
        let mut e = Entry::from(&json!({"title":"sample","artist":"artist"}));
        e.state = "none";
        assert!(!e.due(false));
        e.since -= Duration::from_secs(1);
        assert!(e.due(false));
        e.state = "searching";
        assert!(!e.due(false) && !e.due(true));
        e.state = "error";
        e.attempts = 1;
        e.last_action = Some(Instant::now() - Duration::from_secs(1));
        assert!(!e.due(false) && e.due(true));
        e.last_action = Some(Instant::now() - Duration::from_secs(3));
        assert!(e.due(false));
        e.attempts = 2;
        assert!(!e.due(false));
        e.last_action = Some(Instant::now() - Duration::from_secs(16));
        assert!(e.due(false));
        e.attempts = 3;
        assert!(!e.due(false) && e.due(true));
        e.state = "missing";
        assert!(!e.due(false));
        e.last_action = Some(Instant::now() - Duration::from_secs(901));
        assert!(e.due(false));
    }
    #[test]
    fn aligns_translations_around_missing_rows() {
        let sheet = bilingual(
            "[00:01]甲
[00:12]乙
[00:15]丙
[00:18]丁",
            "[00:01]//
[00:12.08]B
[00:17.88]D",
            "qq",
        )
        .unwrap();
        assert_eq!(
            sheet
                .cues
                .iter()
                .map(|c| c.translation.as_deref())
                .collect::<Vec<_>>(),
            [None, Some("B"), None, Some("D")]
        );
        assert!(sheet.text.contains("[00:18.000]D"));
    }
    #[test]
    #[ignore = "Contacts public lyric text providers, no audio"]
    fn live_auto_timing() {
        let tmp = tempfile::tempdir().unwrap();
        tauri::async_runtime::block_on(async {
            let mut s = json!({"key":"fixture-qq-timing","source":"QQ 音乐","title":"Touch the Sky（『仮面ライダーマイス』挿入歌）","artist":"坂巻有紗","musicTrack":true,"durationMs":189000,"playing":true,"positionMs":25000});
            let mut prev = Value::Null;
            for _ in 0..155 {
                let sheet = resolve(tmp.path(), &mut s, true);
                if s["lyricsState"] != prev {
                    prev = s["lyricsState"].clone();
                    println!("auto={prev}");
                }
                if let Some(sheet) = sheet {
                    let count = sheet
                        .cues
                        .iter()
                        .filter(|c| c.translation.is_some())
                        .count();
                    println!(
                        "source={} original={} translated={} at25={} bilingual={}",
                        sheet.source,
                        sheet.cues.len(),
                        count,
                        s["lyric"].is_string(),
                        s["translation"].is_string()
                    );
                    assert!(
                        sheet.cues.len() > 20
                            && count > 20
                            && s["lyric"].is_string()
                            && s["translation"].is_string()
                    );
                    return;
                }
                tokio::time::sleep(Duration::from_millis(120)).await;
            }
            panic!("no synchronized sheet");
        });
    }

    #[test]
    fn single_line_notices_do_not_preempt_a_second_source() {
        for text in [
            "[00:00]暂无歌词",
            "[00:00]无歌词
[00:10]//
[00:31]",
            "[00:02]标签
[00:02]label",
        ] {
            let s = Sheet::parse(text.to_string(), "qq").unwrap();
            assert!(!s.synced() && !s.instrumental());
        }
        let instrument = Sheet::parse("[00:00]纯音乐，请欣赏".to_owned(), "netease").unwrap();
        assert!(instrument.instrumental() && !instrument.synced());
        assert!(Sheet::parse(
            "[00:00]甲
[00:02]乙"
                .to_owned(),
            "qq"
        )
        .unwrap()
        .synced());
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "Requires an active QQ Music session and network access; no media controls"]
    fn live_current_timing() {
        let tmp = tempfile::tempdir().unwrap();
        tauri::async_runtime::block_on(async {
            let mut s = super::super::system::sample().await.expect("no player");
            assert!(s["source"] == "QQ 音乐" && s["musicTrack"] == true);
            println!(
                "qq=true artist={} duration={} title_credit={} multiple={} playing={}",
                s["artist"].as_str().is_some_and(|x| !x.is_empty()),
                s["durationMs"].as_u64().unwrap_or(0) > 10000,
                s["title"]
                    .as_str()
                    .is_some_and(|x| catalog::short_title(x) != x),
                s["artist"]
                    .as_str()
                    .is_some_and(|x| x.contains(['、', '/', '&', ';'])),
                s["playing"] == true
            );
            let mut prev = Value::Null;
            for _ in 0..145 {
                let sheet = resolve(tmp.path(), &mut s, true);
                if s["lyricsState"] != prev {
                    prev = s["lyricsState"].clone();
                    println!("auto={prev}");
                }
                if let Some(sheet) = sheet {
                    println!(
                        "source={} original={} translated={} current={} instrumental={}",
                        sheet.source,
                        sheet.cues.len(),
                        sheet
                            .cues
                            .iter()
                            .filter(|c| c.translation.is_some())
                            .count(),
                        s["lyric"].is_string(),
                        sheet.instrumental()
                    );
                    assert!(sheet.synced() || sheet.instrumental());
                    return;
                }
                if prev == "missing" || prev == "incomplete" {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(125)).await;
            }
            panic!("no synchronized sheet");
        });
    }
}
