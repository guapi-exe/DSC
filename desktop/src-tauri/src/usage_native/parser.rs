//! Metadata-only deserialization: content, prompts, tools, auth and summaries are ignored.
use super::types::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub(super) fn hash(s: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(s.as_ref()))
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Counters {
    #[serde(alias = "input_tokens")]
    pub input: u64,
    #[serde(alias = "output_tokens")]
    pub output: u64,
    #[serde(
        alias = "cached_input_tokens",
        alias = "cache_read_input_tokens",
        alias = "cacheRead"
    )]
    pub cached: u64,
    #[serde(
        alias = "cache_write_input_tokens",
        alias = "cache_creation_input_tokens",
        alias = "cacheWrite"
    )]
    pub write: u64,
    pub thoughts: u64,
    pub reasoning: u64,
    pub cache: Cache,
    pub orchestration: Orchestration,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Orchestration {
    pub input: u64,
    pub output: u64,
    #[serde(rename = "cacheRead")]
    pub cached: u64,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Cache {
    pub read: u64,
    pub write: u64,
}
impl Counters {
    fn exclusive(&self) -> Tokens {
        Tokens {
            input: self.input,
            output: self.output,
            read: self.cached,
            write: self.write,
        }
    }
    fn inclusive(&self) -> Tokens {
        let read = self.cached.min(self.input);
        let write = self.write.min(self.input - read);
        Tokens {
            input: self.input - read - write,
            output: self.output,
            read,
            write,
        }
    }
}
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub(super) enum Stamp {
    Text(String),
    Number(i64),
}
impl Stamp {
    pub fn millis(&self) -> Option<i64> {
        match self {
            Self::Text(s) => chrono::DateTime::parse_from_rfc3339(s)
                .ok()
                .map(|x| x.timestamp_millis()),
            Self::Number(n) => Some(*n),
        }
    }
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Info {
    pub total_token_usage: Option<Counters>,
    pub last_token_usage: Option<Counters>,
    pub model: String,
    pub model_name: String,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Payload {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
    pub model: String,
    pub model_provider: String,
    pub forked_from_id: Option<String>,
    pub timestamp: Option<Stamp>,
    pub info: Option<Info>,
    pub usage: Option<Counters>,
    pub response_id: String,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Message {
    pub id: String,
    pub role: String,
    pub model: String,
    pub provider: String,
    pub usage: Option<Counters>,
    pub timestamp: Option<Stamp>,
    pub stop_reason: Option<String>,
    #[serde(rename = "stopReason")]
    pub pi_stop_reason: Option<String>,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Time {
    pub created: Option<i64>,
    pub completed: Option<i64>,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Line {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
    pub timestamp: Option<Stamp>,
    #[serde(rename = "sessionId")]
    pub session_id: String,
    pub payload: Payload,
    pub message: Message,
    pub model: String,
    pub provider: String,
    pub usage: Option<Counters>,
    pub tokens: Option<Counters>,
    pub messages: Vec<Line>,
    pub role: String,
    #[serde(rename = "modelID")]
    pub model_id: String,
    #[serde(rename = "providerID")]
    pub provider_id: String,
    pub time: Time,
}
pub(super) fn label(s: &str, fallback: &str) -> String {
    if s.is_empty() {
        fallback.into()
    } else {
        s.chars().filter(|c| !c.is_control()).take(160).collect()
    }
}
pub(super) fn event(
    kind: &SourceKind,
    key: String,
    ts: i64,
    provider: &str,
    model: &str,
    tokens: Tokens,
    final_record: bool,
) -> Option<Event> {
    if tokens.total() == 0 {
        return None;
    }
    Some(Event {
        key: hash(format!("{}:{key}", kind.name())),
        timestamp: ts,
        provider: label(provider, kind.name()),
        model: label(model, "unknown"),
        tokens,
        final_record,
        requests: 1,
        session_aggregate: false,
        observed_at: None,
    })
}
pub(super) fn parse(line: Line, kind: &SourceKind, state: &mut ParseState) -> Option<Event> {
    if !line.session_id.is_empty() {
        state.session = line.session_id.clone();
    }
    match kind {
        SourceKind::Codex => {
            let p = line.payload;
            if line.kind == "session_meta" {
                state.session = p.id;
                if !p.model_provider.is_empty() {
                    state.provider = p.model_provider;
                }
                if p.forked_from_id.is_some() {
                    state.fork_after = p
                        .timestamp
                        .as_ref()
                        .and_then(Stamp::millis)
                        .or_else(|| line.timestamp.as_ref().and_then(Stamp::millis));
                }
                return None;
            }
            if line.kind == "turn_context" {
                state.model = p.model;
                return None;
            }
            let ts = line.timestamp.as_ref()?.millis()?;
            if state.fork_after.is_some_and(|cutoff| ts < cutoff) {
                return None;
            }
            if line.kind == "token_usage_record" || p.kind == "token_usage_record" {
                let t = p.usage?.inclusive();
                state.record_usage = Some(t.clone());
                if !p.model.is_empty() {
                    state.model = p.model;
                }
                let key = if p.response_id.is_empty() {
                    format!("{}:{ts}:record:{t:?}", state.session)
                } else {
                    p.response_id
                };
                return event(kind, key, ts, &state.provider, &state.model, t, true);
            }
            if line.kind != "event_msg" || p.kind != "token_count" {
                return None;
            }
            let info = p.info?;
            if !info.model.is_empty() {
                state.model = info.model;
            } else if !info.model_name.is_empty() {
                state.model = info.model_name;
            } else if !p.model.is_empty() {
                state.model = p.model;
            }
            let total = info.total_token_usage.map(|t| t.inclusive());
            let last = info.last_token_usage.map(|t| t.inclusive());
            let signature = format!("{total:?}|{last:?}");
            if total.is_some() && signature == state.signature {
                return None;
            }
            state.signature = signature.clone();
            // A first cumulative counter (or a reset) spans an unknown interval.
            // Retain its historical contribution but never bill it as a live request.
            let baseline = last.is_none() && !matches!((&total,&state.cumulative),
                (Some(next),Some(prev)) if next.total() >= prev.total());
            let t = if let Some(last) = last {
                last
            } else if let Some(ref total) = total {
                match &state.cumulative {
                    Some(old) if total.total() >= old.total() => total.delta(old),
                    Some(_) => total.clone(),
                    None if state.fork_after.is_some() => {
                        state.cumulative = Some(total.clone());
                        return None;
                    }
                    None => total.clone(),
                }
            } else {
                return None;
            };
            state.cumulative = total;
            if state.record_usage.take().as_ref() == Some(&t) {
                return None;
            }
            event(
                kind,
                format!("{}:{ts}:{signature}", state.session),
                ts,
                &state.provider,
                &state.model,
                t,
                true,
            ).map(|mut e| { e.session_aggregate = baseline; e })
        }
        SourceKind::Claude => {
            if line.kind != "assistant" || line.message.id.is_empty() {
                return None;
            }
            let m = line.message;
            event(
                kind,
                m.id,
                line.timestamp.as_ref()?.millis()?,
                "claude",
                &m.model,
                m.usage?.exclusive(),
                m.stop_reason.is_some(),
            )
        }
        SourceKind::Pi => {
            if line.kind == "session" {
                state.session = line.id;
                return None;
            }
            let ts = line
                .timestamp
                .as_ref()
                .or(line.message.timestamp.as_ref())?
                .millis()?;
            if line.kind == "message" && line.message.role == "assistant" {
                let m = line.message;
                let key = format!("{}:{ts}", line.id);
                if line.id.is_empty() {
                    return None;
                }
                event(
                    kind,
                    key,
                    ts,
                    &m.provider,
                    &m.model,
                    m.usage?.exclusive(),
                    m.pi_stop_reason.is_some(),
                )
            } else if line.kind == "usage" && !line.id.is_empty() {
                event(
                    kind,
                    format!("{}:{ts}", line.id),
                    ts,
                    &line.provider,
                    &line.model,
                    line.usage?.exclusive(),
                    true,
                )
            } else {
                None
            }
        }
        SourceKind::Gemini => {
            if line.kind != "gemini" || line.id.is_empty() {
                return None;
            }
            let raw = line.tokens?;
            let mut t = raw.inclusive();
            t.output = t.output.saturating_add(raw.thoughts);
            event(
                kind,
                format!("{}:{}", state.session, line.id),
                line.timestamp.as_ref()?.millis()?,
                "gemini",
                &line.model,
                t,
                true,
            )
        }
        SourceKind::Opencode => {
            if !["assistant", "compaction"].contains(&line.kind.as_str())
                && line.role != "assistant"
            {
                return None;
            }
            let raw = line.tokens?;
            let t = Tokens {
                input: raw.input,
                output: raw.output.saturating_add(raw.reasoning),
                read: raw.cache.read,
                write: raw.cache.write,
            };
            event(
                kind,
                line.id,
                line.time.created?,
                &line.provider_id,
                &line.model_id,
                t,
                line.time.completed.is_some(),
            )
        }
        // Additional formats have separate, metadata-only DTOs in adapters.rs.
        _ => None,
    }
}
