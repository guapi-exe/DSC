//! Anonymous, timed text only. Never read player accounts, cookies or audio URLs.
use super::{
    lyrics::{self, Sheet},
    network, valid_lyrics, LIMIT,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::Client;
use serde_json::{json, Value};
use std::{sync::OnceLock, time::Duration};
use tokio::time::timeout;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Qq,
    Cloud,
    LrcLib,
}

// A service can be unavailable, have no matching recording, or supply a
// validated timestamp sheet. Don't turn a timeout into a permanent miss.
type Lookup = Result<Option<Sheet>, ()>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Failure {
    Invalid,
    Missing,
    Partial,
    Unavailable,
}
impl From<Failure> for String {
    fn from(reason: Failure) -> Self {
        match reason {
            Failure::Invalid => "缺少歌名或歌手",
            Failure::Missing | Failure::Partial => "未找到此版本的同步歌词",
            Failure::Unavailable => "暂时无法连接歌词源",
        }
        .into()
    }
}

#[derive(Default)]
struct Results {
    answered: u8,
    failed: u8,
    instrumental: Option<Sheet>,
}
impl Results {
    fn accept(&mut self, result: Lookup) -> Option<Sheet> {
        match result {
            Err(()) => self.failed += 1,
            Ok(sheet) => {
                self.answered += 1;
                if let Some(sheet) = sheet {
                    if sheet.synced() && !sheet.instrumental() {
                        return Some(sheet);
                    }
                    if self.instrumental.is_none() && sheet.instrumental() {
                        self.instrumental = Some(sheet);
                    }
                }
            }
        }
        None
    }
    fn finish(self) -> Result<Sheet, Failure> {
        self.instrumental.ok_or(if self.answered == 0 {
            Failure::Unavailable
        } else if self.failed > 0 {
            Failure::Partial
        } else {
            Failure::Missing
        })
    }
}

fn order(player: &str, song: &str, artist: &str) -> [Source; 3] {
    use Source::*;
    let asian = |c: char| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}');
    match player {
        "QQ 音乐" | "QQ音乐" | "酷狗音乐" | "酷我音乐" => [Qq, Cloud, LrcLib],
        "网易云音乐" | "YesPlayMusic" => [Cloud, Qq, LrcLib],
        _ if song.chars().chain(artist.chars()).any(asian) => [Qq, Cloud, LrcLib],
        _ => [LrcLib, Cloud, Qq],
    }
}

// QQ Music may append a film/TV caption at the end of the name. Only
// remove an identifiable credit, never a version tag or arbitrary subtitle.
pub(super) fn short_title(title: &str) -> &str {
    let title = title.trim();
    for (open, close) in [('（', '）'), ('(', ')'), ('【', '】'), ('[', ']')] {
        let Some((main, tail)) = title.strip_suffix(close).and_then(|s| s.rsplit_once(open)) else {
            continue;
        };
        let desc = tail.trim().to_lowercase();
        if main.trim().is_empty() || desc.is_empty() || desc.contains(['(', ')', '（', '）']) {
            continue;
        }
        if [
            "live",
            "remix",
            "cover",
            "version",
            "instrumental",
            "acoustic",
            "ver.",
            "现场",
            "現場",
            "翻唱",
            "伴奏",
            "纯音乐",
            "混音",
            "重制",
            "重製",
            "完整版",
            "剪辑",
            "剪輯",
            "tv size",
            "short",
            "demo",
        ]
        .iter()
        .any(|tag| desc.contains(tag))
        {
            continue;
        }
        if [
            "挿入歌",
            "挿入曲",
            "插入歌",
            "插曲",
            "主题曲",
            "主題曲",
            "主題歌",
            "片頭曲",
            "片头曲",
            "片尾曲",
            "宣传曲",
            "宣傳曲",
            "推广曲",
            "推广歌曲",
            "opテーマ",
            "edテーマ",
            "エンディングテーマ",
            "オープニングテーマ",
            "soundtrack",
            " ost",
        ]
        .iter()
        .any(|tag| desc.contains(tag))
            || desc == "ost"
        {
            return main.trim_end();
        }
    }
    title
}

struct Match {
    title: String,
    short: String,
    artist: String,
    duration: u64,
}
impl Match {
    fn new(title: &str, artist: &str, ms: u64) -> Self {
        Self {
            title: lyrics::norm(title),
            short: lyrics::norm(short_title(title)),
            artist: lyrics::norm(artist),
            duration: ms,
        }
    }
    fn rank(&self, title: &str, artist: &str, ms: u64) -> Option<(bool, u64)> {
        if self.short.is_empty()
            || self.artist.is_empty()
            || lyrics::norm(artist) != self.artist
            || ms == 0
        {
            return None;
        }
        let alias = self.title != lyrics::norm(title);
        if alias && (self.duration == 0 || self.short != lyrics::norm(short_title(title))) {
            return None;
        }
        let diff = ms.abs_diff(self.duration);
        if self.duration > 0 && diff > 3000 {
            return None;
        }
        Some((alias, diff))
    }
}

pub(super) fn pick_lyrics(entries: &Value, title: &str, artist: &str, ms: u64) -> Option<String> {
    let wanted = Match::new(title, artist, ms);
    entries
        .as_array()?
        .iter()
        .take(64)
        .filter_map(|row| {
            let score = wanted.rank(
                row["trackName"].as_str()?,
                row["artistName"].as_str()?,
                (row["duration"].as_f64()? * 1000.).round() as u64,
            )?;
            let lrc = row["syncedLyrics"].as_str()?;
            valid_lyrics(lrc).then_some((score, lrc))
        })
        .min_by_key(|x| x.0)
        .map(|(_, text)| text.to_owned())
}

fn candidate<'a>(rows: &'a [Value], wanted: &Match, source: Source) -> Option<&'a Value> {
    let (name, singers, field, scale) = match source {
        Source::Qq => ("songname", "singer", "interval", 1000),
        Source::Cloud => ("name", "artists", "duration", 1),
        Source::LrcLib => return None,
    };
    rows.iter()
        .take(24)
        .filter_map(|r| {
            let artists = r[singers].as_array()?;
            if artists.is_empty() || artists.len() > 32 {
                return None;
            }
            let names = artists
                .iter()
                .map(|a| a["name"].as_str())
                .collect::<Option<Vec<_>>>()?
                .join(" / ");
            let score = wanted.rank(
                r[name].as_str()?,
                &names,
                r[field].as_u64()?.checked_mul(scale)?,
            )?;
            Some((score, r))
        })
        .min_by_key(|x| x.0)
        .map(|(_, r)| r)
}

fn client() -> Result<&'static Client, ()> {
    static HTTP: OnceLock<Client> = OnceLock::new();
    if let Some(c) = HTTP.get() {
        return Ok(c);
    }
    let c = Client::builder()
        .user_agent(concat!(
            "DSC/",
            env!("CARGO_PKG_VERSION"),
            " (https://github.com/guapi-exe/DSC)"
        ))
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_millis(3200))
        .timeout(Duration::from_secs(6))
        .build()
        .map_err(|_| ())?;
    Ok(HTTP.get_or_init(|| c))
}
async fn get(url: &'static str, params: &[(&str, &str)], limit: usize) -> Result<Value, ()> {
    let response = client()?
        .get(url)
        .query(params)
        .send()
        .await
        .map_err(|_| ())?;
    network::json_response(response, limit)
        .await
        .map_err(|_| ())
}
fn text(value: &Value) -> Option<String> {
    let s = value.as_str()?.trim();
    if s.is_empty() || s.len() > LIMIT * 2 {
        return None;
    }
    if s.starts_with(['[', '\u{feff}']) {
        return Some(s.to_owned());
    }
    let bytes = STANDARD.decode(s).ok()?;
    if bytes.len() > LIMIT {
        return None;
    }
    String::from_utf8(bytes).ok()
}
fn read_sheet(src: Source, doc: &Value) -> Lookup {
    let (original, translation, origin) = match src {
        Source::Qq => {
            if doc["code"] != 0 || doc["req"]["code"] != 0 {
                return Err(());
            }
            let data = doc["req"]["data"].as_object().ok_or(())?;
            (data.get("lyric"), data.get("trans"), "qq")
        }
        Source::Cloud => {
            if doc["code"] != 200 {
                return Err(());
            }
            (
                doc.pointer("/lrc/lyric"),
                doc.pointer("/tlyric/lyric"),
                "netease",
            )
        }
        Source::LrcLib => return Err(()),
    };
    let Some(words) = original.and_then(text) else {
        return Ok(None);
    };
    let trans = translation.and_then(text).unwrap_or_default();
    Ok(lyrics::bilingual(&words, &trans, origin))
}

async fn query(source: Source, title: &str, artist: &str, ms: u64) -> Lookup {
    let search = short_title(title);
    let kw = format!("{search} {artist}");
    let wanted = Match::new(title, artist, ms);
    let data = match source {
        Source::Qq => {
            let results = get(
                "https://c.y.qq.com/soso/fcgi-bin/client_search_cp",
                &[("w", &kw), ("p", "1"), ("n", "12"), ("format", "json")],
                1024 * 1024,
            )
            .await?;
            if results["code"] != 0 {
                return Err(());
            }
            let rows = results["data"]["song"]["list"].as_array().ok_or(())?;
            let Some(row) = candidate(rows, &wanted, source) else {
                return Ok(None);
            };
            let id = row["songid"].as_u64().filter(|n| *n > 0).ok_or(())?;
            let mid = row["songmid"]
                .as_str()
                .filter(|s| {
                    !s.is_empty() && s.len() <= 48 && s.bytes().all(|x| x.is_ascii_alphanumeric())
                })
                .ok_or(())?;
            let request = json!({"comm":{"ct":19,"cv":0,"format":"json"},"req":{
                "module":"music.musichallSong.PlayLyricInfo","method":"GetPlayLyricInfo",
                "param":{"songID":id,"songMID":mid,"crypt":0,"qrc":0,"trans":1,"roma":0}}});
            get(
                "https://u.y.qq.com/cgi-bin/musicu.fcg",
                &[("data", &request.to_string())],
                512 * 1024,
            )
            .await?
        }
        Source::Cloud => {
            let results = get(
                "https://music.163.com/api/search/get/web",
                &[("s", &kw), ("type", "1"), ("limit", "12"), ("offset", "0")],
                1024 * 1024,
            )
            .await?;
            if results["code"] != 200 {
                return Err(());
            }
            if results["result"]["songCount"] == 0 {
                return Ok(None);
            }
            let rows = results["result"]["songs"].as_array().ok_or(())?;
            let Some(row) = candidate(rows, &wanted, source) else {
                return Ok(None);
            };
            let id = row["id"].as_u64().filter(|n| *n > 0).ok_or(())?;
            get(
                "https://music.163.com/api/song/lyric",
                &[("id", &id.to_string()), ("lv", "-1"), ("tv", "-1")],
                512 * 1024,
            )
            .await?
        }
        Source::LrcLib => {
            let list = get(
                "https://lrclib.net/api/search",
                &[("track_name", search), ("artist_name", artist)],
                2 * 1024 * 1024,
            )
            .await?;
            if !list.is_array() {
                return Err(());
            }
            return Ok(
                pick_lyrics(&list, title, artist, ms).and_then(|s| Sheet::parse(s, "lrclib"))
            );
        }
    };
    read_sheet(source, &data)
}

pub(super) async fn find(
    player: &str,
    title: &str,
    artist: &str,
    ms: u64,
) -> Result<Sheet, Failure> {
    let (title, artist) = (title.trim(), artist.trim());
    if title.is_empty()
        || artist.is_empty()
        || title.len() > 768
        || artist.len() > 768
        || ms > 86400000
    {
        return Err(Failure::Invalid);
    }
    // Start with the player's own provider. If it stalls, let alternatives
    // run without waiting for the complete search + lyric request budget.
    // Dropping the stream also cancels its requests on track change.
    use futures_util::{stream::FuturesUnordered, StreamExt};
    let mut running = FuturesUnordered::new();
    let mut results = Results::default();
    for (index, source) in order(player, title, artist).into_iter().enumerate() {
        running.push(async move {
            if index != 0 {
                tokio::time::sleep(Duration::from_millis(950 * index as u64)).await;
            }
            timeout(Duration::from_secs(8), query(source, title, artist, ms))
                .await
                .unwrap_or(Err(()))
        });
    }
    while let Some(result) = running.next().await {
        if let Some(sheet) = results.accept(result) {
            return Ok(sheet);
        }
    }
    results.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_total_outage_is_a_service_error() {
        for (outcomes, expected) in [
            ([false, false, false], Failure::Unavailable),
            ([false, true, false], Failure::Partial),
            ([true, true, false], Failure::Partial),
            ([true, true, true], Failure::Missing),
        ] {
            let mut replies = Results::default();
            for ok in outcomes {
                assert!(replies
                    .accept(if ok { Ok(None) } else { Err(()) })
                    .is_none());
            }
            assert_eq!(replies.finish().err(), Some(expected));
        }
        let mut results = Results::default();
        assert!(results.accept(Err(())).is_none());
        let label = Sheet::parse("[00:00]纯音乐，请欣赏\n[00:01]标题".into(), "qq").unwrap();
        assert!(results.accept(Ok(Some(label))).is_none());
        let real = Sheet::parse("[00:01]甲\n[00:02]乙".into(), "netease").unwrap();
        assert!(results.accept(Ok(Some(real))).unwrap().synced());
    }

    #[test]
    fn picks_matching_recording_and_preserves_versions() {
        let title = "Touch the Sky（『仮面ライダーマイス』挿入歌）";
        let wanted = Match::new(title, "坂巻有紗", 189000);
        assert_eq!(short_title(title), "Touch the Sky");
        assert_eq!(order("QQ音乐", title, "坂巻有紗")[0], Source::Qq);
        assert!(wanted.rank("Touch the Sky", "坂巻有紗", 189533).is_some());
        for name in [
            "Touch the Sky (Remix)",
            "Touch the Sky（Live）",
            "Touch the Sky (TV Size)",
        ] {
            assert!(wanted.rank(name, "坂巻有紗", 189000).is_none());
        }
        let rows = json!([{"name":"Touch the Sky","artists":[{"name":"坂巻有紗"}],"duration":56566},{"name":"Touch the Sky","artists":[{"name":"Other"}],"duration":189000},{"name":"Touch the Sky","artists":[{"name":"坂巻有紗"}],"duration":189533}]);
        assert_eq!(
            candidate(rows.as_array().unwrap(), &wanted, Source::Cloud).unwrap()["duration"],
            189533
        );
    }
    #[test]
    fn accepts_timed_text_only() {
        let encoded = STANDARD.encode("[00:01.20]test");
        let doc =
            json!({"code":0,"req":{"code":0,"data":{"lyric":encoded,"trans":"[00:01.21]译"}}});
        assert!(read_sheet(Source::Qq, &doc)
            .unwrap()
            .unwrap()
            .text
            .contains("[00:01.200]译"));
        assert!(
            read_sheet(Source::Cloud, &json!({"code":200,"nolyric":true}))
                .unwrap()
                .is_none()
        );
        assert!(read_sheet(Source::Qq, &json!({"code":-1})).is_err());
    }
}
