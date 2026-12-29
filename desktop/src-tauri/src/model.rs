use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

pub type Object = Map<String, Value>;
pub type Result<T> = std::result::Result<T, String>;
pub fn now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardSetting {
    pub key: String,
    pub label: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardManifest {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub category: String,
    pub icon: String,
    pub accent: String,
    pub entry: String,
    pub refresh_ms: u64,
    pub permissions: Vec<String>,
    pub settings: Vec<CardSetting>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surfaces: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledCard {
    pub manifest: CardManifest,
    pub enabled: bool,
    pub builtin: bool,
    pub settings: Object,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub last_error: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SceneNode {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub x: f64,
    pub y: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_inset: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centered: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knob_radius: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_values: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_weekday: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_gap: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series: Option<Vec<SceneSeries>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket_size: Option<u32>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SceneSeries { pub label: String, pub color: String, pub values: Vec<f64> }
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SceneScroll {
    pub key: String, pub top: u32, pub height: u32, pub extent: u32, pub offset: u32,
    pub min_offset: u32, pub max_offset: u32, pub node_start: usize, pub node_end: usize,
    pub action_start: usize, pub action_end: usize,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardScene {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scroll: Option<SceneScroll>,
    pub width: u32,
    pub height: u32,
    pub background: String,
    pub nodes: Vec<SceneNode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<CardAction>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardAction {
    pub id: String, pub x: f64, pub y: f64, pub width: f64, pub height: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_selected: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub navigation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printer: Option<serde_json::Value>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSplit {
    pub input_tokens: u64, pub output_tokens: u64,
    pub cache_read_tokens: u64, pub cache_write_tokens: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageModel {
    pub model: String,
    pub requests: u64,
    pub total_tokens: u64,
    pub cost_usd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<UsageSplit>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageDay {
    pub date: String,
    pub requests: u64,
    pub total_tokens: u64,
    pub cost_usd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<UsageSplit>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageTool { pub tool: String, pub requests: u64, pub total_tokens: u64, pub split: UsageSplit }
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWindow {
    pub period: String, pub from: String, pub to: String, pub requests: u64,
    pub total_tokens: u64, pub split: UsageSplit, pub cost_usd: Option<String>,
    pub daily: Vec<UsageDay>, pub models: Vec<UsageModel>, pub tools: Vec<UsageTool>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageRate {
    pub tokens_per_minute: u64,
    pub requests_per_minute: u64,
    pub window_seconds: u32,
    pub updated_at: String,
    pub updated_at_epoch: i64,
    // Older snapshots only know the total including prompt and cache tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens_per_minute: Option<u64>,
    // UTC second, total tokens, generated tokens, requests. Never send log contents.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub samples: Vec<(i64,u64,u64,u64)>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSeries { pub key: String, pub label: String, pub values: Vec<Option<u64>> }
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageHistory {
    pub from: String, pub to: String, pub coverage: String, pub daily: Vec<UsageDay>,
    pub tool_series: Vec<UsageSeries>, pub model_series: Vec<UsageSeries>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageActivityYear {
    pub year: i32, pub from: String, pub to: String, pub coverage: String,
    pub values: Vec<Option<u64>>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    pub source: String,
    pub scope: String,
    pub collected_at: Option<String>,
    pub source_last_event_at: Option<String>,
    pub freshness: String,
    pub period: String,
    pub time_zone: String,
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub total_tokens: u64,
    pub cost_usd: Option<String>,
    pub estimated_cost: bool,
    pub models: Vec<UsageModel>,
    pub daily: Vec<UsageDay>,
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collection_warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<UsageTool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<UsageWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate: Option<UsageRate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<UsageHistory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity_year: Option<UsageActivityYear>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quotas: Vec<crate::usage_native::quotas::QuotaSnapshot>,
}
impl Default for UsageSummary {
    fn default() -> Self {
        Self {
            source: "cc-switch".into(),
            scope: "local-records".into(),
            collected_at: None,
            source_last_event_at: None,
            freshness: "unconfigured".into(),
            period: "7d".into(),
            time_zone: "Asia/Tokyo".into(),
            requests: 0,
            input_tokens: 0,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            total_tokens: 0,
            cost_usd: None,
            estimated_cost: true,
            models: vec![],
            daily: vec![],
            warnings: vec![],
            coverage: None, collection_warnings: vec![],
            tools: vec![], windows: vec![], rate: None, history: None, activity_year: None, quotas: vec![],
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSummary {
    pub id: String,
    pub app: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<u64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StockQuote {
    pub symbol: String,
    pub name: String,
    pub currency: String,
    pub price: Option<f64>,
    pub change_percent: Option<f64>,
    pub history: Vec<f64>,
    pub updated_at: Option<String>,
    pub freshness: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioLevel {
    pub available: bool,
    pub rms: f64,
    pub peak: f64,
    pub bands: Vec<f64>,
    pub updated_at: Option<String>,
    pub source: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub cpu_percent: Option<f64>,
    pub memory_used_mb: Option<f64>,
    pub memory_total_mb: Option<f64>,
    pub temperature_c: Option<f64>,
    pub uptime_seconds: Option<u64>,
    pub ip_address: Option<String>,
    pub cpu_frequency_mhz: Option<f64>,
    pub display_width: Option<u32>,
    pub display_height: Option<u32>,
    pub refresh_hz: Option<f64>,
    pub brightness_percent: Option<f64>,
    pub wifi_rssi_dbm: Option<f64>,
    pub wifi_frequency_mhz: Option<f64>,
    pub data_used_mi_b: Option<f64>,
    pub data_total_mi_b: Option<f64>,
    pub usb_connected: Option<bool>,
    pub cpu_history: Option<Vec<CpuSample>>,
    pub memory_history: Option<Vec<CpuSample>>,
    pub temperature_history: Option<Vec<TemperatureSample>>,
    pub network_name: Option<String>,
    pub connection_type: Option<String>,
    pub host_connected: Option<bool>,
    pub host_transport: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuSample { pub age_seconds: f64, pub percent: f64 }
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemperatureSample { pub age_seconds: f64, pub temperature_c: f64 }
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSnapshot {
    #[serde(default, skip_serializing_if="HashMap::is_empty")]
    pub card_status: HashMap<String,String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub demo: Option<bool>,
    pub schema_version: u32,
    pub received_at: Option<String>,
    pub usage: UsageSummary,
    pub conversations: Vec<ConversationSummary>,
    pub stocks: Vec<StockQuote>,
    pub audio: AudioLevel,
    pub system: SystemInfo,
}
impl Default for DataSnapshot {
    fn default() -> Self {
        Self {
            demo: None,
            card_status: HashMap::new(),
            schema_version: 1,
            received_at: None,
            usage: UsageSummary::default(),
            conversations: vec![],
            stocks: vec![],
            audio: AudioLevel {
                available: false,
                rms: 0.0,
                peak: 0.0,
                bands: vec![],
                updated_at: None,
                source: "device-microphone".into(),
            },
            system: SystemInfo::default(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SecondaryDisplaySettings {
    pub mode: String,
    pub profile: String,
    pub fps_limit: u32,
}
impl Default for SecondaryDisplaySettings {
    fn default() -> Self { Self { mode: "wired".into(), profile: "balanced".into(), fps_limit: 60 } }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScreenAppearance {
    #[serde(default)] pub accent: String,
    #[serde(default)] pub tint: String,
    #[serde(default)] pub wallpaper: String,
    #[serde(default="default_shade")] pub shade: u8,
    #[serde(default="default_radius")] pub radius: u8,
    #[serde(default="default_motion")] pub motion: String,
}
fn default_shade()->u8 {48}
fn default_radius()->u8 {20}
fn default_motion()->String {"fluid".into()}
impl Default for ScreenAppearance {
    fn default()->Self {Self {accent:String::new(), tint:String::new(), wallpaper:String::new(),
        shade:default_shade(), radius:default_radius(), motion:default_motion()}}
}
impl ScreenAppearance {
    pub fn valid(&self)->bool {
        let color=|s:&str| s.is_empty() || s.len()==7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit());
        color(&self.accent) && color(&self.tint) && self.shade<=100 && matches!(self.radius,10|20|30)
            && matches!(self.motion.as_str(),"fluid"|"quick"|"reduced")
            && (self.wallpaper.is_empty() || self.wallpaper.len()==64 && self.wallpaper.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)))
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomePlacement { pub cell: u8, pub size: String }

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GridLayout {
    pub landscape: std::collections::BTreeMap<String,HomePlacement>,
    pub portrait: std::collections::BTreeMap<String,HomePlacement>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceSettings {
    #[serde(default)]
    pub grid_layout: GridLayout,
    #[serde(default)] pub appearance: ScreenAppearance,
    #[serde(default)]
    pub idle_clock: crate::display::IdleClockSettings,
    #[serde(default)]
    pub idle_policy: crate::display::IdlePolicy,
    #[serde(default)]
    pub secondary_display: SecondaryDisplaySettings,
    pub mode: String,
    pub brightness: u32,
    #[serde(default)]
    pub speaker_volume: Option<u32>,
    pub rotation: u32,
    pub theme: String,
    pub layout: String,
    pub active_card_id: String,
    pub card_order: Vec<String>,
    #[serde(default)]
    pub card_spans: std::collections::BTreeMap<String,u8>,
    #[serde(default)]
    pub quiet_notifications: bool,
    pub carousel_enabled: bool,
    pub carousel_seconds: u32,
    pub fps_limit: u32,
    pub encoder_reversed: bool,
    pub show_status_bar: bool,
    pub time_zone: String,
}
impl Default for DeviceSettings {
    fn default() -> Self {
        Self {
            appearance: Default::default(),
            idle_clock: crate::display::IdleClockSettings::default(),
            idle_policy: crate::display::IdlePolicy::default(),
            secondary_display: SecondaryDisplaySettings::default(),
            mode: "cards".into(),
            brightness: 75,
            speaker_volume: None,
            rotation: 0,
            theme: "dark".into(),
            layout: "single".into(),
            active_card_id: "clock".into(),
            card_order: vec![],
            card_spans: Default::default(),
            grid_layout: Default::default(),
            quiet_notifications: false,
            carousel_enabled: false,
            carousel_seconds: 20,
            fps_limit: 20,
            encoder_reversed: false,
            show_status_bar: true,
            time_zone: "Asia/Tokyo".into(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub address: String,
    pub connected: bool,
    pub firmware_version: Option<String>,
    pub runtime_version: Option<String>,
    pub width: u32,
    pub height: u32,
    pub last_seen_at: Option<String>,
    pub capabilities: Vec<String>,
}
impl Default for DeviceInfo {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: "DSC 桌面屏".into(),
            address: String::new(),
            connected: false,
            firmware_version: None,
            runtime_version: None,
            width: 2048,
            height: 1536,
            last_seen_at: None,
            capabilities: vec![],
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IntegrationSettings {
    pub cc_switch_path: String,
    pub sync_interval_seconds: u32,
    pub include_conversation_previews: bool,
    pub stock_provider: String,
    pub stock_symbols: Vec<String>,
}
impl Default for IntegrationSettings {
    fn default() -> Self {
        Self {
            cc_switch_path: String::new(),
            sync_interval_seconds: 60,
            include_conversation_previews: false,
            stock_provider: "none".into(),
            stock_symbols: vec!["IBM".into()],
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    #[serde(default,skip_deserializing)]
    pub sync_warning: Option<String>,
    #[serde(default,skip_deserializing)]
    pub pending_settings: bool,
    pub app_version: String,
    pub device: DeviceInfo,
    pub settings: DeviceSettings,
    pub cards: Vec<InstalledCard>,
    pub data: DataSnapshot,
    pub integrations: IntegrationSettings,
    pub demo_mode: bool,
}
impl Default for AppState {
    fn default() -> Self {
        Self {
            app_version: env!("CARGO_PKG_VERSION").into(),
            sync_warning: None,
            pending_settings: false,
            device: DeviceInfo::default(),
            settings: DeviceSettings::default(),
            cards: vec![],
            data: DataSnapshot::default(),
            integrations: IntegrationSettings::default(),
            demo_mode: false,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardEvent {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Persisted {
    #[serde(default)]
    pub pending_setting_patch: Object,
    #[serde(default)]
    pub removed_card_ids: Vec<String>,
    pub state: AppState,
    #[serde(default)]
    pub card_states: HashMap<String, Object>,
    #[serde(default, skip_serializing_if="HashMap::is_empty")]
    pub card_versions: HashMap<String, crate::card_versions::History>,
}

pub fn card_context(
    state: &AppState,
    card: &InstalledCard,
    card_state: Object,
    width: u32,
    height: u32,
) -> Value {
    let permissions = &card.manifest.permissions;
    let mut data = serde_json::to_value(DataSnapshot::default()).unwrap_or_else(|_| json!({}));
    data["demo"] = serde_json::json!(state.demo_mode);
    if let Some(status) = state.data.card_status.get(&card.manifest.id) {
        data["cardStatus"] = json!({(card.manifest.id.as_str()):status});
    }
    let actual = serde_json::to_value(&state.data).unwrap_or_else(|_| json!({}));
    for (permission, key) in [
        ("ai.usage", "usage"),
        ("conversations.summary", "conversations"),
        ("stocks.quote", "stocks"),
        ("audio.level", "audio"),
        ("system.info", "system"),
    ] {
        if permissions.iter().any(|p| p == permission) {
            data[key] = actual[key].clone();
        }
    }
    let now = Utc::now();
    let tz = state.settings.time_zone.parse().unwrap_or(chrono_tz::UTC);
    json!({ "now": if permissions.iter().any(|p|p=="clock") { crate::zones::local(now, tz).to_rfc3339() } else { String::new() },
        "epochSeconds": if permissions.iter().any(|p|p=="clock") { now.timestamp() } else { 0 },
        "timeZoneCity": crate::zones::city(&state.settings.time_zone),
        "usageTimeOffsets": if permissions.iter().any(|p|p=="ai.usage") { crate::zones::window(&state.data.usage.time_zone, now.timestamp()) } else { None },
        "timeZone": state.settings.time_zone, "theme": state.settings.theme, "locale": "zh-CN", "width": width, "height": height, "settings": card.settings,
        "state": if permissions.iter().any(|p|p=="storage.state") { card_state } else { Object::new() },
        "data": data, "focused": state.settings.active_card_id == card.manifest.id,
        "surface": if width <= 1100 && height <= 700 {"preview"} else {"detail"}, "actionFocus": 0 })
}
