//! Share the board's pinned IANA rules with desktop previews and usage aggregation.
use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, Utc};
use chrono_tz::Tz;
use serde::Deserialize;
use std::{collections::HashMap, sync::OnceLock};

#[derive(Deserialize)]
struct Zone {
    city: String,
    rule: usize,
}
#[derive(Deserialize)]
struct Catalog {
    zones: HashMap<String, Zone>,
    rules: Vec<Vec<i64>>,
}
fn catalog() -> &'static Catalog {
    static DATA: OnceLock<Catalog> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../../../protocol/time-zones.json"))
            .expect("invalid bundled time zone catalog")
    })
}
pub fn supported(id: &str) -> bool {
    catalog().zones.contains_key(id)
}
pub fn city(id: &str) -> Option<&'static str> {
    Some(&catalog().zones.get(id)?.city)
}
fn rules(id: &str) -> Option<&'static [i64]> {
    let c = catalog();
    Some(&c.rules[c.zones.get(id)?.rule])
}
// Entries are alternating UTC minute and signed minutes east of UTC.
fn index(r: &[i64], minute: i64) -> usize {
    let (mut lo, mut hi) = (0, r.len() / 2);
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if r[2 * mid] <= minute { lo = mid; } else { hi = mid; }
    }
    2 * lo
}
pub fn window(id: &str, at: i64) -> Option<&'static [i64]> {
    let r = rules(id)?;
    let m = at.div_euclid(60);
    let span = 400 * 1440;
    Some(&r[index(r, m - span)..index(r, m + span) + 2])
}
pub fn local(utc: DateTime<Utc>, tz: Tz) -> DateTime<FixedOffset> {
    if (2020..2100).contains(&utc.year()) {
        if let Some(r) = rules(tz.name()) {
            let offset = r[index(r, utc.timestamp().div_euclid(60)) + 1];
            return utc.with_timezone(&FixedOffset::east_opt(offset as i32 * 60).unwrap());
        }
    }
    utc.with_timezone(&tz).fixed_offset()
}
// Some cities advance the clock at midnight. Find the earliest real instant
// on this date instead of assuming that 00:00 is representable locally.
pub fn day_start(date: NaiveDate, tz: Tz) -> i64 {
    let midnight = date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
    let (mut lo, mut hi) = (midnight - 86400, midnight + 86400);
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if local(DateTime::from_timestamp(mid, 0).unwrap(), tz).date_naive() < date {
            lo = mid;
        } else { hi = mid; }
    }
    hi
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_selectable_ids_resolve() {
        assert_eq!(catalog().zones.len(), 419);
        for id in catalog().zones.keys() {
            let tz = id.parse::<Tz>().unwrap_or_else(|_| panic!("unknown {id}"));
            assert_eq!(tz.name(), id);
            let r = rules(id).unwrap();
            assert!(!r.is_empty() && r.len() % 2 == 0);
            assert!((2..r.len()).step_by(2).all(|i| r[i] > r[i - 2]));
            assert!(r.iter().skip(1).step_by(2).all(|d| d.abs() <= 840));
        }
    }
    #[test]
    fn seasons_and_fractional_zones() {
        for (id, stamp, expected) in [
            ("America/New_York", "2026-01-02T00:00:00Z", "2026-01-01 19:00"),
            ("America/New_York", "2026-07-02T00:00:00Z", "2026-07-01 20:00"),
            ("Asia/Kathmandu", "2026-01-01T19:00:00Z", "2026-01-02 00:45"),
        ] {
            let tz = id.parse().unwrap();
            let t = local(stamp.parse().unwrap(), tz);
            assert_eq!(t.format("%Y-%m-%d %H:%M").to_string(), expected);
            let start = day_start(t.date_naive(), tz);
            assert_eq!(local(DateTime::from_timestamp(start, 0).unwrap(), tz).date_naive(), t.date_naive());
            assert!(local(DateTime::from_timestamp(start - 1, 0).unwrap(), tz).date_naive() < t.date_naive());
        }
    }
}
