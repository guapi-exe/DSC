use crate::model::UsageSummary;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Codex,
    Claude,
    Gemini,
    Opencode,
    Pi,
    Openclaw,
    Omp,
    Qwen,
    Kimi,
    Cline,
    Roo,
    Hermes,
    Copilot,
}
impl SourceKind {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Gemini => "gemini",
            Self::Opencode => "opencode",
            Self::Pi => "pi",
            Self::Openclaw => "openclaw",
            Self::Omp => "omp",
            Self::Qwen => "qwen",
            Self::Kimi => "kimi",
            Self::Cline => "cline",
            Self::Roo => "roo",
            Self::Hermes => "hermes",
            Self::Copilot => "copilot",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSource {
    pub id: String,
    pub kind: SourceKind,
    pub enabled: bool,
    pub path: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageConfig {
    pub sources: Vec<UsageSource>,
    pub time_zone: String,
    pub lookback_days: u32,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceStatus {
    pub id: String,
    pub status: String,
    pub last_scan_at: Option<String>,
    pub last_event_at: Option<String>,
    pub files_scanned: usize,
    pub warning: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderUsage {
    pub tool: Option<String>,
    pub provider: String,
    pub model: String,
    #[serde(flatten)]
    pub totals: UsageTotals,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageTotals {
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub total_tokens: u64,
    pub cost_usd: Option<String>,
    pub estimated_cost: bool,
}
impl UsageTotals {
    pub(super) fn add_event(&mut self, event: &Event) {
        let previous_requests = self.requests;
        self.add(&event.tokens);
        self.requests = previous_requests.saturating_add(event.requests);
    }
    pub(super) fn add(&mut self, t: &Tokens) {
        self.requests = self.requests.saturating_add(1);
        self.input_tokens = self.input_tokens.saturating_add(t.input);
        self.output_tokens = self.output_tokens.saturating_add(t.output);
        self.cache_read_tokens = self.cache_read_tokens.saturating_add(t.read);
        self.cache_write_tokens = self.cache_write_tokens.saturating_add(t.write);
        self.total_tokens = self.total_tokens.saturating_add(t.total());
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageFilter {
    #[serde(default)]
    pub tools: Vec<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub providers: Vec<String>,
    pub models: Vec<String>,
    pub granularity: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageBucket {
    pub at: String,
    #[serde(flatten)]
    pub totals: UsageTotals,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageQuery {
    pub filter: UsageFilter,
    pub time_zone: String,
    pub collected_at: Option<String>,
    pub source_last_event_at: Option<String>,
    pub freshness: String,
    pub totals: UsageTotals,
    pub series: Vec<UsageBucket>,
    pub by_model: Vec<ProviderUsage>,
    pub by_provider: Vec<ProviderUsage>,
    pub by_tool: Vec<ProviderUsage>,
    pub warnings: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWorkspace {
    pub config: UsageConfig,
    pub summary: UsageSummary,
    pub sources: Vec<SourceStatus>,
    pub providers: Vec<ProviderUsage>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Tokens {
    pub input: u64,
    pub output: u64,
    pub read: u64,
    pub write: u64,
}
impl Tokens {
    pub fn total(&self) -> u64 {
        self.input
            .saturating_add(self.output)
            .saturating_add(self.read)
            .saturating_add(self.write)
    }
    pub fn delta(&self, old: &Self) -> Self {
        Self {
            input: self.input.saturating_sub(old.input),
            output: self.output.saturating_sub(old.output),
            read: self.read.saturating_sub(old.read),
            write: self.write.saturating_sub(old.write),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Event {
    pub key: String,
    pub timestamp: i64,
    pub provider: String,
    pub model: String,
    pub tokens: Tokens,
    pub final_record: bool,
    #[serde(default = "one_request", skip_serializing_if = "is_one_request")]
    pub requests: u64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub session_aggregate: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at: Option<i64>,
}
fn is_one_request(value: &u64) -> bool {
    *value == 1
}
fn is_false(value: &bool) -> bool {
    !*value
}
fn one_request() -> u64 {
    1
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct ParseState {
    pub session: String,
    pub model: String,
    pub provider: String,
    pub cumulative: Option<Tokens>,
    pub signature: String,
    pub record_usage: Option<Tokens>,
    pub fork_after: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_started: Option<i64>,
    #[serde(default)]
    pub turn: u64,
    #[serde(default)]
    pub step: u64,
}
