//! Original metadata-only adapters; upstream schemas and limits are documented in NATIVE-USAGE.md.
use super::{
    parser::{self, Stamp},
    types::*,
};
use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;

pub(super) fn jsonl(
    bytes: &[u8],
    kind: &SourceKind,
    state: &mut ParseState,
) -> Result<Vec<Event>, serde_json::Error> {
    match kind {
        SourceKind::Openclaw | SourceKind::Omp => {
            let mut value: parser::Line = serde_json::from_slice(bytes)?;
            if *kind == SourceKind::Omp {
                // OMP reports provider-side orchestration outside its normal
                // conversation buckets. Its totalTokens includes these too.
                for usage in [&mut value.message.usage, &mut value.usage]
                    .into_iter()
                    .flatten()
                {
                    usage.input = usage.input.saturating_add(usage.orchestration.input);
                    usage.output = usage.output.saturating_add(usage.orchestration.output);
                    usage.cached = usage.cached.saturating_add(usage.orchestration.cached);
                }
            }
            if value.kind == "message" && value.id.is_empty() {
                if let Some(at) = value.timestamp.as_ref().and_then(Stamp::millis) {
                    value.id = parser::hash(format!("{}:{at}", state.session));
                }
            }
            let event = parser::parse(value, &SourceKind::Pi, state).map(|mut event| {
                event.key = parser::hash(format!("{}:{}", kind.name(), event.key));
                if event.provider == "pi" {
                    event.provider = kind.name().into();
                }
                event
            });
            Ok(event.into_iter().collect())
        }
        SourceKind::Qwen => Ok(qwen(serde_json::from_slice(bytes)?, state)
            .into_iter()
            .collect()),
        SourceKind::Kimi => Ok(kimi(serde_json::from_slice(bytes)?, state)
            .into_iter()
            .collect()),
        SourceKind::Copilot => Ok(copilot(serde_json::from_slice(bytes)?, state)),
        _ => Ok(parser::parse(serde_json::from_slice(bytes)?, kind, state)
            .into_iter()
            .collect()),
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct QwenUsage {
    prompt_token_count: u64,
    candidates_token_count: u64,
    cached_content_token_count: u64,
    thoughts_token_count: u64,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct QwenRecord {
    #[serde(rename = "type")]
    kind: String,
    uuid: String,
    session_id: String,
    timestamp: Option<Stamp>,
    model: String,
    usage_metadata: Option<QwenUsage>,
}
fn qwen(value: QwenRecord, state: &mut ParseState) -> Option<Event> {
    if !value.session_id.is_empty() {
        state.session = value.session_id;
    }
    if value.kind != "assistant" || value.uuid.is_empty() {
        return None;
    }
    let usage = value.usage_metadata?;
    let read = usage
        .cached_content_token_count
        .min(usage.prompt_token_count);
    parser::event(
        &SourceKind::Qwen,
        format!("{}:{}", state.session, value.uuid),
        value.timestamp.as_ref()?.millis()?,
        "qwen",
        &value.model,
        Tokens {
            input: usage.prompt_token_count - read,
            output: usage
                .candidates_token_count
                .saturating_add(usage.thoughts_token_count),
            read,
            write: 0,
        },
        true,
    )
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct KimiUsage {
    input_other: u64,
    output: u64,
    input_cache_read: u64,
    input_cache_creation: u64,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct KimiPayload {
    token_usage: Option<KimiUsage>,
    message_id: Option<String>,
    n: Option<u64>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct KimiEnvelope {
    #[serde(rename = "type")]
    kind: String,
    payload: KimiPayload,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct KimiRecord {
    timestamp: Option<f64>,
    message: KimiEnvelope,
}
fn kimi(value: KimiRecord, state: &mut ParseState) -> Option<Event> {
    let payload = value.message.payload;
    match value.message.kind.as_str() {
        "TurnBegin" => {
            state.turn = state.turn.saturating_add(1);
            state.step = 0;
            return None;
        }
        "StepBegin" => {
            state.step = payload.n.unwrap_or_else(|| state.step.saturating_add(1));
            return None;
        }
        "StatusUpdate" => {}
        _ => return None,
    }
    let usage = payload.token_usage?;
    let stamp = value
        .timestamp
        .filter(|n| n.is_finite() && *n > 0.0 && *n < 10_000_000_000.0)?;
    let at = (stamp * 1000.0).round() as i64;
    let identity = payload
        .message_id
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if state.turn > 0 || state.step > 0 {
                format!("turn{}:step{}", state.turn, state.step)
            } else {
                format!("at{at}")
            }
        });
    // context_tokens/context_usage describe context occupancy, not billed use.
    parser::event(
        &SourceKind::Kimi,
        format!("{}:{identity}", state.session),
        at,
        "kimi",
        "unknown",
        Tokens {
            input: usage.input_other,
            output: usage.output,
            read: usage.input_cache_read,
            write: usage.input_cache_creation,
        },
        true,
    )
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct CopilotUsage {
    input_tokens: u64,
    output_tokens: u64,
    cache_read_tokens: u64,
    cache_write_tokens: u64,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Requests {
    count: u64,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct CopilotMetric {
    usage: CopilotUsage,
    requests: Requests,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Provider {
    id: String,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ProviderMetric {
    model_id: Option<String>,
    provider: Option<Provider>,
    metrics: CopilotMetric,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct AccountingSnapshot {
    model_metrics: BTreeMap<String, CopilotMetric>,
    provider_model_metrics: Vec<ProviderMetric>,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct CopilotData {
    session_id: String,
    model_metrics: BTreeMap<String, CopilotMetric>,
    provider_model_metrics: Vec<ProviderMetric>,
    accounting_snapshot: Option<AccountingSnapshot>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct CopilotRecord {
    #[serde(rename = "type")]
    kind: String,
    timestamp: Option<Stamp>,
    data: CopilotData,
}
fn copilot(value: CopilotRecord, state: &mut ParseState) -> Vec<Event> {
    let Some(at) = value.timestamp.as_ref().and_then(Stamp::millis) else {
        return vec![];
    };
    if value.kind == "session.start" {
        if !value.data.session_id.is_empty() {
            state.session = value.data.session_id;
        }
        state.session_started = Some(state.session_started.map_or(at, |old| old.min(at)));
        return vec![];
    }
    if !["session.usage_checkpoint", "session.shutdown"].contains(&value.kind.as_str()) {
        return vec![];
    }
    let data = value.data;
    let snapshot = data
        .accounting_snapshot
        .filter(|s| !s.model_metrics.is_empty() || !s.provider_model_metrics.is_empty())
        .unwrap_or(AccountingSnapshot {
            model_metrics: data.model_metrics,
            provider_model_metrics: data.provider_model_metrics,
        });
    let metrics: Vec<_> = if !snapshot.provider_model_metrics.is_empty() {
        snapshot
            .provider_model_metrics
            .into_iter()
            .take(128)
            .map(|m| {
                (
                    m.model_id.unwrap_or_else(|| "unknown".into()),
                    m.provider.map(|p| p.id).unwrap_or_else(|| "copilot".into()),
                    m.metrics,
                )
            })
            .collect()
    } else {
        snapshot
            .model_metrics
            .into_iter()
            .take(128)
            .map(|(name, m)| (name, "copilot".into(), m))
            .collect()
    };
    if metrics.is_empty() {
        return vec![];
    }
    let started = *state.session_started.get_or_insert(at);
    metrics
        .into_iter()
        .filter_map(|(model, provider, metric)| {
            let usage = metric.usage;
            let read = usage.cache_read_tokens.min(usage.input_tokens);
            let write = usage.cache_write_tokens.min(usage.input_tokens - read);
            let mut event = parser::event(
                &SourceKind::Copilot,
                format!("{}:{provider}:{model}", state.session),
                started,
                &provider,
                &model,
                Tokens {
                    input: usage.input_tokens - read - write,
                    output: usage.output_tokens,
                    read,
                    write,
                },
                true,
            )?;
            event.requests = metric.requests.count;
            event.session_aggregate = true;
            event.observed_at = Some(at);
            Some(event)
        })
        .collect()
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct UiUsage {
    tokens_in: Option<u64>,
    tokens_out: Option<u64>,
    cache_writes: Option<u64>,
    cache_reads: Option<u64>,
}
// The nested text may contain prompts and request credentials. Deserialize only
// the four accounting fields; never retain the raw text in an event or cache.
fn usage_text<'de, D: Deserializer<'de>>(d: D) -> Result<Option<UiUsage>, D::Error> {
    struct Visitor;
    impl<'de> serde::de::Visitor<'de> for Visitor {
        type Value = Option<UiUsage>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("an optional JSON accounting string")
        }
        fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Self::Value, E> {
            Ok(serde_json::from_str::<UiUsage>(v).ok())
        }
        fn visit_string<E: serde::de::Error>(self, v: String) -> Result<Self::Value, E> {
            self.visit_str(&v)
        }
    }
    d.deserialize_any(Visitor)
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct UiModel {
    model_id: String,
    provider_id: String,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct UiRecord {
    ts: i64,
    #[serde(rename = "type")]
    kind: String,
    say: String,
    partial: bool,
    model_info: Option<UiModel>,
    #[serde(rename = "text", deserialize_with = "usage_text")]
    usage: Option<UiUsage>,
}
pub(super) fn ui_records(
    bytes: &[u8],
    kind: &SourceKind,
    identity: &str,
) -> Result<Vec<Event>, serde_json::Error> {
    let rows: Vec<UiRecord> = serde_json::from_slice(bytes)?;
    let mut current = None;
    let mut events = Vec::new();
    for row in rows {
        if row.kind != "say" {
            continue;
        }
        if row.say == "api_req_started" {
            current = Some(row.ts);
        }
        if !["api_req_started", "api_req_finished"].contains(&row.say.as_str()) {
            continue;
        }
        let Some(usage) = row.usage else {
            continue;
        };
        if usage.tokens_in.is_none()
            && usage.tokens_out.is_none()
            && usage.cache_reads.is_none()
            && usage.cache_writes.is_none()
        {
            continue;
        }
        let at = if row.say == "api_req_finished" {
            current.unwrap_or(row.ts)
        } else {
            row.ts
        };
        let model = row.model_info.unwrap_or_default();
        let mut input = usage.tokens_in.unwrap_or(0);
        let mut read = usage.cache_reads.unwrap_or(0);
        let mut write = usage.cache_writes.unwrap_or(0);
        // Roo writes costResult.totalInputTokens for both Anthropic and OpenAI;
        // unlike Cline's separate buckets, this is already cache-inclusive.
        if *kind == SourceKind::Roo {
            read = read.min(input);
            write = write.min(input - read);
            input -= read + write;
        }
        if let Some(event) = parser::event(
            kind,
            format!("{identity}:{at}"),
            at,
            &model.provider_id,
            &model.model_id,
            Tokens {
                input,
                output: usage.tokens_out.unwrap_or(0),
                read,
                write,
            },
            !row.partial,
        ) {
            events.push(event);
        }
    }
    Ok(events)
}
