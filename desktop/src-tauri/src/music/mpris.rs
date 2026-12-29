//! MPRIS over the logged-in user's session bus. Address the current unique
//! owner, never an activatable service name, so closed players stay closed.
use super::{Command, Duration, Instant, Track};
use dbus::{
    arg::{prop_cast, PropMap},
    blocking::{stdintf::org_freedesktop_dbus::Properties, Connection},
    Path,
};

const OBJECT: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const SERVICE: &str = "org.mpris.MediaPlayer2.";
const BUS: &str = "org.freedesktop.DBus";
const WAIT: Duration = Duration::from_millis(95);

fn parse(owner: &str, name: &str, data: &PropMap) -> Option<Track> {
    let playing = match data.get("PlaybackStatus")?.0.as_str()? {
        "Playing" => true,
        "Paused" => false,
        _ => return None,
    };
    let meta = prop_cast::<PropMap>(data, "Metadata")?;
    let id = meta
        .get("mpris:trackid")
        .and_then(|v| v.0.as_str())
        .unwrap_or_default();
    if id == "/org/mpris/MediaPlayer2/TrackList/NoTrack" {
        return None;
    }
    let title = meta.get("xesam:title")?.0.as_str()?.trim();
    if title.is_empty() {
        return None;
    }
    let artist = prop_cast::<Vec<String>>(meta, "xesam:artist")
        .map(|v| {
            v.iter()
                .take(6)
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join("、")
        })
        .or_else(|| meta.get("xesam:artist")?.0.as_str().map(str::to_owned))
        .unwrap_or_default();
    let ms = |props: &PropMap, key: &str| {
        u64::try_from(props.get(key)?.0.as_i64()?)
            .ok()
            .map(|us| us / 1000)
    };
    let can = |key: &str| prop_cast::<bool>(data, key).copied().unwrap_or(false);
    let control = can("CanControl");
    Some(Track {
        owner: owner.into(),
        id: id.into(),
        source: name.split('.').next()?.into(),
        title: title.into(),
        artist,
        album: meta
            .get("xesam:album")
            .and_then(|v| v.0.as_str())
            .unwrap_or_default()
            .into(),
        duration: ms(meta, "mpris:length").unwrap_or_default(),
        position: ms(data, "Position"),
        playing,
        toggle: control && can(if playing { "CanPause" } else { "CanPlay" }),
        next: control && can("CanGoNext"),
        previous: control && can("CanGoPrevious"),
        seek: control && can("CanSeek") && id.starts_with('/') && id != "/",
    })
}

#[derive(Default)]
pub(super) struct Backend {
    bus: Option<Connection>,
    last: String,
}

impl Backend {
    pub(super) fn read(&mut self) -> Option<Track> {
        let start = Instant::now();
        if self.bus.is_none() {
            self.bus = Connection::new_session().ok();
        }
        let conn = self.bus.as_ref()?;
        let registry = conn.with_proxy(BUS, "/org/freedesktop/DBus", WAIT);
        let Ok((names,)): Result<(Vec<String>,), _> = registry.method_call(BUS, "ListNames", ())
        else {
            self.bus = None;
            return None;
        };
        let mut names: Vec<_> = names
            .into_iter()
            .filter(|n| n.starts_with(SERVICE))
            .collect();
        names.sort_by(|a, b| (a != &self.last, a).cmp(&(b != &self.last, b)));
        let mut paused = None;
        for name in names.into_iter().take(12) {
            if start.elapsed() > Duration::from_millis(280) {
                break;
            }
            let Ok((owner,)): Result<(String,), _> =
                registry.method_call(BUS, "GetNameOwner", (name.as_str(),))
            else {
                continue;
            };
            if !owner.starts_with(':') {
                continue;
            }
            let proxy = conn.with_proxy(owner.as_str(), OBJECT, WAIT);
            let Ok(properties) = proxy.get_all(PLAYER) else {
                continue;
            };
            let Some(track) = parse(&owner, &name[SERVICE.len()..], &properties) else {
                continue;
            };
            if track.playing {
                self.last = name;
                return Some(track);
            }
            if paused.is_none() {
                paused = Some(track);
            }
        }
        paused
    }

    pub(super) fn send(&self, track: &Track, cmd: Command) -> Option<bool> {
        let proxy =
            self.bus
                .as_ref()?
                .with_proxy(track.owner.as_str(), OBJECT, Duration::from_millis(380));
        let result: Result<(), _> = match cmd {
            Command::Play => proxy.method_call(PLAYER, "Play", ()),
            Command::Pause => proxy.method_call(PLAYER, "Pause", ()),
            Command::Next => proxy.method_call(PLAYER, "Next", ()),
            Command::Previous => proxy.method_call(PLAYER, "Previous", ()),
            Command::Seek(ms) => proxy.method_call(
                PLAYER,
                "SetPosition",
                (Path::new(track.id.as_str()).ok()?, (ms * 1000) as i64),
            ),
            Command::AlreadyDone => return Some(true),
        };
        Some(result.is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbus::arg::{RefArg, Variant};
    fn val(v: impl RefArg + 'static) -> Variant<Box<dyn RefArg>> {
        Variant(Box::new(v))
    }
    #[test]
    fn reads_only_playable_metadata_and_respects_capabilities() {
        let meta = PropMap::from([
            ("xesam:title".into(), val("标题".to_owned())),
            (
                "xesam:artist".into(),
                val(vec!["甲".to_string(), "乙".into()]),
            ),
            (
                "mpris:trackid".into(),
                val(Path::new("/playlist/track/71").unwrap()),
            ),
            ("mpris:length".into(), val(192_000_300i64)),
        ]);
        let data = PropMap::from([
            ("Metadata".into(), val(meta)),
            ("PlaybackStatus".into(), val("Playing".to_owned())),
            ("CanControl".into(), val(true)),
            ("CanPause".into(), val(true)),
            ("CanSeek".into(), val(true)),
            ("Position".into(), val(31_999_000i64)),
        ]);
        // Exercise nested a{sv} variants and real object paths, without a session bus.
        let msg = dbus::Message::new_signal(OBJECT, PLAYER, "Test")
            .unwrap()
            .append1(data);
        let mut data: PropMap = msg.read1().unwrap();
        let t = parse(":1.17", "vlc.instance1", &data).unwrap();
        assert_eq!((t.duration, t.position), (192000, Some(31999)));
        assert_eq!(t.artist, "甲、乙");
        assert!(t.seek && t.toggle && !t.next);
        data.insert("CanControl".into(), val(false));
        let t = parse(":1.17", "vlc", &data).unwrap();
        assert!(!t.toggle && !t.seek);
        data.insert("PlaybackStatus".into(), val("Stopped".to_owned()));
        assert!(parse(":1.17", "vlc", &data).is_none());
    }
}
