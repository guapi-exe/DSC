//! Small, shareable blocks for older JSONL events. A busy source must never
//! fill the hot index and stop advancing all its cursors. Keep exact IDs and
//! per-event offsets so replay, changed time zones and hour queries stay exact.
use super::{
    scan::upsert,
    types::{Event, Tokens},
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{collections::BTreeMap, sync::Arc};

const BUCKET_MS: i64 = 900_000;
#[derive(Clone, Default, Debug)]
pub(super) struct Archive(Arc<Vec<Event>>);
impl Archive {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub(super) fn rows(&self) -> impl Iterator<Item = &Event> {
        self.0.iter()
    }
    pub(super) fn expire(&mut self, cutoff: i64) {
        if self.0.first().is_some_and(|r| r.timestamp < cutoff) {
            let first = self.0.partition_point(|r| r.timestamp < cutoff);
            self.0 = Arc::new(self.0[first..].to_vec());
        }
    }
    pub(super) fn merge(&mut self, mut rows: BTreeMap<String, Event>) {
        if rows.is_empty() {
            return;
        }
        for row in self.rows() {
            upsert(&mut rows, row.clone());
        }
        let mut merged: Vec<_> = rows.into_values().collect();
        merged.sort_unstable_by_key(|r| r.timestamp);
        self.0 = Arc::new(merged);
    }
}
// Share provider/model and the UTC quarter hour. JSON tuple encoding saves
// repeating field names and the 64-byte hash already used as the hot map key.
type Reading<'a> = (
    &'a str,
    i64,
    u64,
    u64,
    u64,
    u64,
    bool,
    u64,
    bool,
    Option<i64>,
);
type Row = (
    String,
    i64,
    u64,
    u64,
    u64,
    u64,
    bool,
    u64,
    bool,
    Option<i64>,
);
impl Serialize for Archive {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut groups: BTreeMap<(&str, &str, i64), Vec<Reading<'_>>> = BTreeMap::new();
        for r in self.rows() {
            let t = &r.tokens;
            groups
                .entry((&r.provider, &r.model, r.timestamp.div_euclid(BUCKET_MS)))
                .or_default()
                .push((
                    &r.key,
                    r.timestamp.rem_euclid(BUCKET_MS),
                    t.input,
                    t.output,
                    t.read,
                    t.write,
                    r.final_record,
                    r.requests,
                    r.session_aggregate,
                    r.observed_at,
                ));
        }
        s.collect_seq(groups)
    }
}
impl<'de> Deserialize<'de> for Archive {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut events = Vec::new();
        for ((provider, model, slot), rows) in
            Vec::<((String, String, i64), Vec<Row>)>::deserialize(d)?
        {
            if provider.len() > 640 || model.len() > 640 {
                return Err(serde::de::Error::custom("invalid labels"));
            }
            for (
                key,
                offset,
                input,
                output,
                read,
                write,
                final_record,
                requests,
                session_aggregate,
                observed_at,
            ) in rows
            {
                let timestamp = slot
                    .checked_mul(BUCKET_MS)
                    .and_then(|n| n.checked_add(offset))
                    .filter(|_| (0..BUCKET_MS).contains(&offset))
                    .ok_or_else(|| serde::de::Error::custom("invalid time slot"))?;
                events.push(Event {
                    key,
                    timestamp,
                    provider: provider.clone(),
                    model: model.clone(),
                    tokens: Tokens {
                        input,
                        output,
                        read,
                        write,
                    },
                    final_record,
                    requests,
                    session_aggregate,
                    observed_at,
                });
            }
        }
        events.sort_unstable_by_key(|r| r.timestamp);
        Ok(Self(Arc::new(events)))
    }
}
