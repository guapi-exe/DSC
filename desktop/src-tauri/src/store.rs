use crate::model::*;
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub const MAX_SOURCE: usize = 128 * 1024;
pub const BUILTINS: &[&str] = &[
    "clock",
    "calendar",
    "github",
    "servers",
    "smart-home",
    "smart-slot",
    "ai-usage",
    "ai-tasks",
    "system",
    "pc-monitor",
    "music",
    "weather",
    "notes",
    "printers",
];
pub(crate) fn retired_builtin(id: &str) -> bool {
    matches!(id, "audio" | "conversations" | "stocks" | "pocket")
}

// Only project the settings sent to a device. A local built-in may not exist on
// older firmware; losing that resource locally would also lose its preferences.
pub(crate) fn filter_card_refs(
    fields: &mut Object,
    cards: &[InstalledCard],
    available: impl Fn(&str) -> bool,
) {
    let known = |id: &str| available(id) && cards.iter().any(|c| c.manifest.id == id);
    let enabled = |id: &str| available(id) && cards.iter().any(|c| c.manifest.id == id && c.enabled);
    if let Some(order) = fields.get_mut("cardOrder").and_then(|v| v.as_array_mut()) {
        order.retain(|v| v.as_str().is_none_or(known));
    }
    if let Some(spans) = fields.get_mut("cardSpans").and_then(|v| v.as_object_mut()) {
        spans.retain(|id, _| known(id));
    }
    if let Some(grid) = fields.get_mut("gridLayout") {
        for key in ["landscape", "portrait"] {
            if let Some(items) = grid.get_mut(key).and_then(|v| v.as_object_mut()) {
                items.retain(|id, _| known(id));
            }
        }
    }
    if fields.get("activeCardId").and_then(|v| v.as_str()).is_some_and(|id| !enabled(id)) {
        let next = fields.get("cardOrder").and_then(|v| v.as_array())
            .and_then(|ids| ids.iter().filter_map(|v| v.as_str()).find(|id| enabled(id)))
            .or_else(|| cards.iter().find(|c| c.enabled && available(&c.manifest.id)).map(|c| c.manifest.id.as_str()));
        if let Some(id) = next {
            fields.insert("activeCardId".into(), id.to_owned().into());
        } else {
            fields.remove("activeCardId");
        }
    }
}

pub(crate) fn migrate_builtin_cards(p: &mut Persisted) {
    p.state.cards.retain(|c| !c.builtin || !retired_builtin(&c.manifest.id));
    filter_card_refs(&mut p.pending_setting_patch, &p.state.cards, |_| true);
}

pub struct Store {
    pub file: PathBuf,
    pub builtin_dir: PathBuf,
    pub persisted: Persisted,
}
impl Store {
    pub fn open(dir: &Path, builtin_dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir).map_err(|_| "无法创建应用数据目录".to_string())?;
        let file = dir.join("state.json");
        let mut persisted: Persisted = if file.exists() {
            let bytes = read_bounded(&file, 12 * 1024 * 1024)?;
            serde_json::from_slice(&bytes)
                .map_err(|_| "应用状态文件损坏；已保留原文件，请从备份恢复".to_string())?
        } else {
            Persisted::default()
        };
        persisted.state.device.connected = false;
        migrate_builtin_cards(&mut persisted);
        if persisted.state.data.usage.freshness == "current" {
            persisted.state.data.usage.freshness = "cached".into();
        }
        for stock in &mut persisted.state.data.stocks {
            if stock.freshness == "current" {
                stock.freshness = "cached".into();
            }
        }
        let mut seen = HashSet::new();
        for card in &persisted.state.cards {
            validate_manifest(&card.manifest)?;
            if !seen.insert(card.manifest.id.clone()) {
                return Err("状态中有重复卡片 ID".into());
            }
            validate_settings(&card.manifest, &card.settings)?;
            if let Some(source) = &card.source {
                validate_source(source)?;
            }
        }
        for id in BUILTINS {
            let folder = builtin_dir.join(id);
            if !folder.exists() {
                continue;
            }
            let manifest: CardManifest =
                serde_json::from_slice(&read_bounded(&folder.join("manifest.json"), 64 * 1024)?)
                    .map_err(|e| format!("内置卡片 {id} manifest 无效：{e}"))?;
            validate_manifest(&manifest)?;
            if manifest.id != *id {
                return Err(format!("内置卡片 {id} ID 不匹配"));
            }
            let source = String::from_utf8(read_bounded(&folder.join("card.lua"), MAX_SOURCE)?)
                .map_err(|_| "Lua 必须为 UTF-8".to_string())?;
            validate_source(&source)?;
            if let Some(card) = persisted
                .state
                .cards
                .iter_mut()
                .find(|c| c.manifest.id == *id)
            {
                crate::card_versions::startup(card, manifest, source, persisted.card_versions.entry(id.to_string()).or_default())?;
            } else {
                let settings = merge_defaults(&manifest, &Object::new());
                persisted.state.cards.push(InstalledCard {
                    manifest,
                    enabled: !crate::links::card(id),
                    builtin: true,
                    settings,
                    source: Some(source),
                    last_error: None,
                });
            }
        }
        persisted.state.app_version = env!("CARGO_PKG_VERSION").into();
        normalize_order(&mut persisted.state);
        crate::card_versions::bound(&mut persisted)?;
        let store = Self { file, builtin_dir:builtin_dir.to_path_buf(), persisted };
        store.save()?;
        Ok(store)
    }
    pub fn save(&self) -> Result<()> {
        atomic_json(&self.file, &self.persisted)
    }
    pub fn change(&mut self, f: impl FnOnce(&mut Persisted) -> Result<()>) -> Result<AppState> {
        let mut next = self.persisted.clone();
        f(&mut next)?;
        normalize_order(&mut next.state);
        crate::card_versions::record(&self.persisted.state, &mut next)?;
        atomic_json(&self.file, &next)?;
        self.persisted = next;
        Ok(self.persisted.state.clone())
    }
}
/// A Unix FIFO can block in open() itself, before a metadata or size check.
/// Inspect the opened descriptor too, so replacing a selected file is harmless.
pub(crate) fn open_regular(path: &Path) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}
pub fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let file = open_regular(path).map_err(|_| "无法读取指定文件".to_string())?;
    read_bounded_file(&file, limit)
}
pub(crate) fn read_bounded_file(file: &fs::File, limit: usize) -> Result<Vec<u8>> {
    use std::io::Read;
    if file
        .metadata()
        .map_err(|_| "无法读取文件信息".to_string())?
        .len()
        > limit as u64
    {
        return Err("文件超过允许大小".into());
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "读取文件失败".to_string())?;
    if bytes.len() > limit {
        return Err("文件超过允许大小".into());
    }
    Ok(bytes)
}
pub fn atomic_json(path: &Path, value: &impl serde::Serialize) -> Result<()> {
    let bytes = serde_json::to_vec(value).map_err(|_| "无法序列化状态".to_string())?;
    if bytes.len() > 12 * 1024 * 1024 {
        return Err("状态超过 12MiB 限制".into());
    }
    atomic_bytes(path, &bytes)
}
pub fn atomic_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().ok_or("无效保存目录")?;
    let mut tmp =
        tempfile::NamedTempFile::new_in(parent).map_err(|_| "无法创建临时文件".to_string())?;
    tmp.write_all(bytes)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|_| "写入状态失败，原文件未替换".to_string())?;
    tmp.persist(path)
        .map_err(|_| "原子替换文件失败，原文件未替换".to_string())?;
    Ok(())
}
pub fn valid_id(id: &str) -> bool {
    (2..=48).contains(&id.len())
        && id.as_bytes()[0].is_ascii_lowercase()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
pub fn color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}
pub fn validate_manifest(m: &CardManifest) -> Result<()> {
    if m.schema_version != 1
        || !valid_id(&m.id)
        || m.entry != "card.lua"
        || !(33..=86_400_000).contains(&m.refresh_ms)
    {
        return Err("卡片 schema、ID、入口或刷新间隔无效".into());
    }
    if m.name.is_empty()
        || m.name.chars().count() > 48
        || m.version.len() > 32
        || m.description.chars().count() > 512
        || m.author.chars().count() > 80
        || m.icon.len() > 32
        || !color(&m.accent)
    {
        return Err("卡片元数据长度或颜色无效".into());
    }
    if !["utility", "ai", "finance", "audio", "custom"].contains(&m.category.as_str())
        || m.settings.len() > 32
    {
        return Err("卡片类别或设置数量无效".into());
    }
    let allowed = [
        "clock",
        "clock.control",
        "notes.local",
        "printer.local",
        "ai.usage",
        "conversations.summary",
        "stocks.quote",
        "audio.level",
        "system.info",
        "storage.state",
    ];
    let mut surfaces = HashSet::new();
    if m.surfaces.len() > 2 || m.surfaces.iter().any(|s| !["preview", "detail"].contains(&s.as_str()) || !surfaces.insert(s)) {
        return Err("卡片界面只能声明 preview、detail，且不能重复".into());
    }
    let mut seen = HashSet::new();
    for p in &m.permissions {
        if !allowed.contains(&p.as_str()) || !seen.insert(p) || (p=="printer.local" && m.id!="printers") {
            return Err("卡片权限无效或重复".into());
        }
    }
    let mut keys = HashSet::new();
    for s in &m.settings {
        if s.key.is_empty()
            || s.key.len() > 64
            || !s
                .key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || !keys.insert(&s.key)
            || s.label.chars().count() > 80
        {
            return Err("设置字段无效或重复".into());
        }
        if !["string", "number", "boolean", "select"].contains(&s.kind.as_str()) {
            return Err("未知设置类型".into());
        }
        if s.min.is_some_and(|n| !n.is_finite())
            || s.max.is_some_and(|n| !n.is_finite())
            || s.min.zip(s.max).is_some_and(|(a, b)| a > b)
        {
            return Err("设置数值范围无效".into());
        }
        if let Some(options) = &s.options {
            if options.len() > 64 || options.iter().any(|s| s.len() > 1024) {
                return Err("选项过多或过长".into());
            }
        }
        if let Some(value) = &s.default {
            validate_setting(s, value)?;
        }
    }
    Ok(())
}
pub fn validate_source(source: &str) -> Result<()> {
    if source.is_empty()
        || source.len() > MAX_SOURCE
        || source.starts_with('\u{1b}')
        || source.contains('\0')
    {
        return Err("Lua 必须为不超过 128KiB 的 UTF-8 文本源码".into());
    }
    Ok(())
}
pub fn merge_defaults(m: &CardManifest, settings: &Object) -> Object {
    m.settings
        .iter()
        .filter_map(|s| {
            settings
                .get(&s.key)
                .cloned()
                .or_else(|| s.default.clone())
                .map(|v| (s.key.clone(), v))
        })
        .collect()
}
pub(crate) fn validate_setting(s: &CardSetting, value: &serde_json::Value) -> Result<()> {
    let ok = match s.kind.as_str() {
        "string" => value.as_str().is_some_and(|v| v.len() <= 4096),
        "boolean" => value.is_boolean(),
        "number" => value.as_f64().is_some_and(|v| {
            v.is_finite() && s.min.is_none_or(|min| v >= min) && s.max.is_none_or(|max| v <= max)
        }),
        "select" => value.as_str().is_some_and(|v| {
            s.options
                .as_ref()
                .is_some_and(|opts| opts.iter().any(|o| o == v))
        }),
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("设置 {} 的值无效", s.key))
    }
}
// Only dedicated Card Kit controls have these constraints. Ordinary script
// strings (including IDs that happen to resemble preference names) stay free.
pub(crate) fn valid_card_preference(s:&CardSetting, v:&serde_json::Value)->bool {
    let Some(text)=v.as_str() else {return false};
    match s.key.as_str() {
        "dscBackground"=>text.is_empty() || crate::card_photo::valid_digest(text),
        "dscOrder"=>{
            let default=s.default.as_ref().and_then(|v|v.as_str()).unwrap_or("");
            if text.len()>128 || text.len()!=default.len() {return false;}
            let mut a=text.split(',').collect::<Vec<_>>();
            let mut b=default.split(',').collect::<Vec<_>>();
            a.sort_unstable();b.sort_unstable();
            a==b && a.iter().all(|id|!id.is_empty()&&id.bytes().all(|b|b.is_ascii_digit()))
        }
        _=>false,
    }
}
pub fn validate_settings(m: &CardManifest, settings: &Object) -> Result<()> {
    for (key, value) in settings {
        let def = m
            .settings
            .iter()
            .find(|s| s.key == *key)
            .ok_or_else(|| format!("未知设置 {key}"))?;
        validate_setting(def, value)?;
        if def.kind=="string" && matches!(key.as_str(),"dscOrder"|"dscBackground")
            && m.settings.iter().any(|s|s.key=="dscDensity"&&s.kind=="select")
            && !valid_card_preference(def,value) {
            return Err(format!("设置 {key} 的值无效"));
        }
    }
    Ok(())
}
/// Apply a partial UI draft to a snapshot without persisting it. Unknown keys and
/// invalid nested values must fail before any network operation is attempted.
pub fn merge_device_settings(base: &DeviceSettings, patch: &serde_json::Value, cards: &[InstalledCard]) -> Result<DeviceSettings> {
    if !patch.is_object() || patch.to_string().len() > 16_384 {
        return Err("设备设置修改格式无效".into());
    }
    fn merge(base: &mut serde_json::Value, patch: &serde_json::Value) -> Result<()> {
        let object = base.as_object_mut().ok_or("设备设置结构无效")?;
        for (key, value) in patch.as_object().ok_or("设备设置修改格式无效")? {
            let target = object.get_mut(key).ok_or_else(|| format!("未知设备设置：{key}"))?;
            if matches!(key.as_str(),"cardSpans"|"landscape"|"portrait") { *target=value.clone(); } else if target.is_object() {
                merge(target, value)?;
            } else {
                *target = value.clone();
            }
        }
        Ok(())
    }
    let mut candidate = serde_json::to_value(base).map_err(|_| "设备设置无法读取")?;
    merge(&mut candidate, patch)?;
    let settings: DeviceSettings = serde_json::from_value(candidate).map_err(|_| "设备设置的值类型无效")?;
    validate_device_settings(&settings, cards)?;
    Ok(settings)
}
pub fn validate_device_settings(s: &DeviceSettings, cards: &[InstalledCard]) -> Result<()> {
    crate::display::validate(&s.idle_clock)?;
    s.idle_policy.validate()?;
    if !s.appearance.valid(){return Err("主题颜色、背景或动效配置无效".into())}
    if !["wired", "wireless"].contains(&s.secondary_display.mode.as_str())
        || !["quality", "balanced", "fast", "original"].contains(&s.secondary_display.profile.as_str())
        || ![30, 45, 60].contains(&s.secondary_display.fps_limit) {
        return Err("副屏模式、性能档位或帧率上限无效".into());
    }
    if !["cards", "wired", "wireless"].contains(&s.mode.as_str())
        || !(5..=100).contains(&s.brightness)
        || s.speaker_volume.is_some_and(|v|v>100)
        || ![0, 90, 180, 270].contains(&s.rotation)
        || !["dark", "light"].contains(&s.theme.as_str())
        || !["single", "grid"].contains(&s.layout.as_str())
        || !(2..=86400).contains(&s.carousel_seconds)
        || !(1..=60).contains(&s.fps_limit)
    {
        return Err("设备设置超出允许范围".into());
    }
    if !crate::zones::supported(&s.time_zone) {
        return Err("未知设备时区".into());
    }
    s.time_zone
        .parse::<chrono_tz::Tz>()
        .map_err(|_| "未知 IANA 时区".to_string())?;
    let mut seen = HashSet::new();
    if s.card_spans.len()>64 || s.card_spans.iter().any(|(id,n)| !valid_id(id)||!matches!(n,1|2|4)) {
        return Err("卡片尺寸无效".into());
    }
    for (portrait, items) in [(false,&s.grid_layout.landscape), (true,&s.grid_layout.portrait)] {
        if items.len()>64 || items.iter().any(|(id,p)| {
            !valid_id(id) || !match p.size.as_str() {
                "small" => !portrait, "wide" => p.cell%2==0,
                "tall" => !portrait && p.cell%4<2, "full" => p.cell%4==0, _=>false,
            }
        }) {return Err("桌面卡片位置或尺寸无效".into());}
    }
    for id in &s.card_order {
        if !seen.insert(id) || !cards.iter().any(|c| c.manifest.id == *id) {
            return Err("卡片顺序含重复或未知 ID".into());
        }
    }
    if !cards.is_empty()
        && !cards
            .iter()
            .any(|c| c.manifest.id == s.active_card_id && c.enabled)
    {
        return Err("活动卡片必须已安装并启用".into());
    }
    Ok(())
}
pub fn validate_integrations(s: &IntegrationSettings) -> Result<()> {
    if s.cc_switch_path.len() > 4096
        || !(15..=3600).contains(&s.sync_interval_seconds)
        || !["none", "alphavantage"].contains(&s.stock_provider.as_str())
        || s.stock_symbols.len() > 8
    {
        return Err("集成设置无效；同步间隔 15–3600 秒，股票最多 8 个".into());
    }
    if s.stock_symbols.iter().any(|s| {
        s.is_empty()
            || s.len() > 32
            || !s
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-:^".contains(&b))
    }) {
        return Err("股票代码格式无效".into());
    }
    Ok(())
}
pub fn set_enabled(state: &mut AppState, id: &str, enabled: bool) -> Result<()> {
    let target = state
        .cards
        .iter()
        .position(|c| c.manifest.id == id)
        .ok_or("找不到卡片")?;
    if !enabled
        && state.cards[target].enabled
        && state.cards.iter().filter(|c| c.enabled).count() <= 1
    {
        return Err("至少保留一张启用的卡片".into());
    }
    state.cards[target].enabled = enabled;
    Ok(())
}
pub fn normalize_order(state: &mut AppState) {
    if !state.cards.is_empty() && !state.cards.iter().any(|c| c.enabled) {
        let fallback = state.cards.iter().position(|c| c.manifest.id == "clock").unwrap_or(0);
        state.cards[fallback].enabled = true;
    }
    let ids: Vec<_> = state.cards.iter().map(|c| c.manifest.id.clone()).collect();
    let mut seen = HashSet::new();
    state
        .settings
        .card_order
        .retain(|id| ids.contains(id) && seen.insert(id.clone()));
    state.settings.card_spans.retain(|id,_| ids.contains(id));
    state.settings.grid_layout.landscape.retain(|id,_|ids.contains(id));
    state.settings.grid_layout.portrait.retain(|id,_|ids.contains(id));
    for id in ids {
        if !state.settings.card_order.contains(&id) {
            state.settings.card_order.push(id);
        }
    }
    if !state
        .cards
        .iter()
        .any(|c| c.enabled && c.manifest.id == state.settings.active_card_id)
    {
        state.settings.active_card_id = state
            .settings
            .card_order
            .iter()
            .find(|id| {
                state
                    .cards
                    .iter()
                    .any(|c| c.enabled && c.manifest.id == **id)
            })
            .cloned()
            .unwrap_or_default();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_draft_preserves_unspecified_values_and_validates_before_save() {
        let original = DeviceSettings::default();
        let before = serde_json::to_value(&original).unwrap();
        let next = merge_device_settings(&original, &serde_json::json!({
            "brightness": 64, "idleClock": {"brightness": 6}, "cardSpans":{"clock":2,"pc-monitor":4},"quietNotifications":true
        }), &[]).unwrap();
        let next_json = serde_json::to_value(next).unwrap();
        assert_eq!(next_json["brightness"], 64);
        assert_eq!(next_json["cardSpans"]["pc-monitor"], 4);
        assert_eq!(next_json["quietNotifications"], true);
        assert_eq!(next_json["idleClock"]["brightness"], 6);
        for (key, value) in before["idleClock"].as_object().unwrap() {
            if key != "brightness" { assert_eq!(&next_json["idleClock"][key], value); }
        }
        assert_eq!(next_json["secondaryDisplay"], before["secondaryDisplay"]);
        assert_eq!(serde_json::to_value(&original).unwrap(), before);
        for invalid in [
            serde_json::json!({"cardSpans":{"clock":3}}),
            serde_json::json!({"cardSpans":{"bad/id":1}}),
            serde_json::json!({"brightness": 0}),
            serde_json::json!({"brightness": "64"}),
            serde_json::json!({"idleClock": {"brightness": 101}}),
            serde_json::json!({"idleClock": {"unexpected": true}}),
            serde_json::json!({"unexpected": true}),
            serde_json::json!({"idleClock": null}),
            serde_json::json!([]),
        ] {
            assert!(merge_device_settings(&original, &invalid, &[]).is_err(), "{invalid}");
        }
    }
    #[test]
    fn secondary_display_migrates_and_preserves_device_telemetry() {
        let mut old = serde_json::to_value(DeviceSettings::default()).unwrap();
        old.as_object_mut().unwrap().remove("secondaryDisplay");
        let settings: DeviceSettings = serde_json::from_value(old).unwrap();
        assert_eq!(settings.secondary_display.profile, "balanced");
        assert_eq!(settings.secondary_display.fps_limit, 60);
        let telemetry: crate::model::SystemInfo = serde_json::from_value(serde_json::json!({
            "cpuFrequencyMhz":1008, "displayWidth":2048, "displayHeight":1536,
            "refreshHz":60.2, "brightnessPercent":60, "wifiFrequencyMhz":5180,
            "wifiRssiDbm":-47, "dataUsedMiB":8.1, "dataTotalMiB":13.9, "usbConnected":true
        })).unwrap();
        let serialized = serde_json::to_value(telemetry).unwrap();
        assert_eq!(serialized["dataUsedMiB"], 8.1);
        assert_eq!(serialized["usbConnected"], true);
        assert_eq!(serialized["cpuFrequencyMhz"], 1008.0);
    }
    #[test]
    fn bounded_reader_accepts_only_regular_files_within_budget() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("备份 01.json");
        fs::write(&file, b"1234").unwrap();
        assert_eq!(read_bounded(&file, 4).unwrap(), b"1234");
        assert!(read_bounded(&file, 3).is_err());
        assert!(read_bounded(temp.path(), 4096).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn card_and_settings_reject_unconnected_fifo_without_waiting_for_a_writer() {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("pending.zip");
        let name = CString::new(path.as_os_str().as_bytes()).unwrap();
        // SAFETY: name is a live, NUL-terminated path in a private directory.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        assert!(read_bounded(&path, 4096).is_err());
        assert!(crate::package::checked(&path, None).is_err());
    }
    #[test]
    fn atomic_persistence_round_trip_and_failed_update() {
        let d = tempfile::tempdir().unwrap();
        let mut s = Store::open(d.path(), &d.path().join("missing")).unwrap();
        s.change(|p| {
            p.state.settings.brightness = 42;
            Ok(())
        })
        .unwrap();
        assert_eq!(
            Store::open(d.path(), &d.path().join("missing"))
                .unwrap()
                .persisted
                .state
                .settings
                .brightness,
            42
        );
        assert!(s
            .change(|p| {
                p.state.settings.brightness = 10;
                Err("no".into())
            })
            .is_err());
        assert_eq!(s.persisted.state.settings.brightness, 42);
    }
    #[test]
    fn retired_cards_do_not_hide_music_or_leak_into_layouts() {
        use serde_json::json;
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../cards");
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(dir.path(), &root).unwrap();
        let p = &mut s.persisted;
        let mut legacy = p.state.cards.iter().find(|c| c.manifest.id == "music").unwrap().clone();
        assert_eq!(legacy.manifest.category, "audio");
        for id in ["pocket", "audio"] {
            legacy.manifest.id = id.into();
            p.state.cards.push(legacy.clone());
        }
        legacy.manifest.id = "stocks".into();
        legacy.builtin = false;
        p.state.cards.push(legacy);
        p.state.settings.active_card_id = "pocket".into();
        p.state.settings.card_order = vec!["pocket".into(), "music".into(), "clock".into()];
        p.card_states.insert("pocket".into(), Object::from_iter([("save".into(), json!(42))]));
        p.pending_setting_patch = json!({"activeCardId":"pocket", "cardOrder":["pocket","music","clock"],
            "cardSpans":{"pocket":2,"music":4}, "gridLayout":{"landscape":{"pocket":{},"music":{}},
            "portrait":{"audio":{},"clock":{}}}, "brightness":70}).as_object().unwrap().clone();
        s.save().unwrap();
        let p = Store::open(dir.path(), &root).unwrap().persisted;
        assert!(p.state.cards.iter().any(|c| !c.builtin && c.manifest.id == "stocks"));
        assert!(!p.state.cards.iter().any(|c| c.builtin && retired_builtin(&c.manifest.id)));
        assert!(!p.state.cards.iter().any(|c| crate::links::card(&c.manifest.id) && c.enabled));
        assert_eq!(p.state.settings.active_card_id, "music");
        assert_eq!(&p.state.settings.card_order[..2], &["music", "clock"]);
        assert_eq!(p.card_states["pocket"]["save"], 42);
        let mut patch = p.pending_setting_patch;
        assert_eq!(patch["activeCardId"], "music");
        assert_eq!(patch["cardOrder"], json!(["music", "clock"]));
        assert_eq!(patch["cardSpans"], json!({"music":4}));
        assert_eq!(patch["gridLayout"], json!({"landscape":{"music":{}},"portrait":{"clock":{}}}));
        filter_card_refs(&mut patch, &p.state.cards, |id| id == "clock");
        assert_eq!(patch["activeCardId"], "clock");
        assert_eq!(patch["cardOrder"], json!(["clock"]));
        assert_eq!(patch["brightness"], 70);
        assert_eq!(patch["gridLayout"]["landscape"], json!({}));
    }
    #[test]
    fn reopening_marks_cache_offline() {
        let d = tempfile::tempdir().unwrap();
        let mut s = Store::open(d.path(), d.path()).unwrap();
        s.change(|p| {
            p.state.device.connected = true;
            p.state.data.usage.freshness = "current".into();
            p.state.data.usage.total_tokens = 123;
            Ok(())
        })
        .unwrap();
        let s = Store::open(d.path(), d.path()).unwrap();
        assert!(!s.persisted.state.device.connected);
        assert_eq!(s.persisted.state.data.usage.freshness, "cached");
        assert_eq!(s.persisted.state.data.usage.total_tokens, 123);
    }
    #[test]
    fn device_constraints_and_last_enabled_card_are_enforced() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../cards");
        let dir = tempfile::tempdir().unwrap();
        let mut state = Store::open(dir.path(), &root).unwrap().persisted.state;
        for card in &mut state.cards {
            card.enabled = card.manifest.id == "clock";
        }
        assert!(set_enabled(&mut state, "clock", false).is_err());
        assert!(set_enabled(&mut state, "notes", true).is_ok());
        assert!(set_enabled(&mut state, "clock", false).is_ok());
        normalize_order(&mut state);
        state.settings.brightness = 4;
        assert!(validate_device_settings(&state.settings, &state.cards).is_err());
        state.settings.brightness = 5;
        state.settings.carousel_seconds = 86400;
        assert!(validate_device_settings(&state.settings, &state.cards).is_ok());
        state.settings.secondary_display.fps_limit = 59;
        assert!(validate_device_settings(&state.settings, &state.cards).is_err());
        state.settings.secondary_display.fps_limit = 45;
        state.settings.secondary_display.profile = "fast".into();
        assert!(validate_device_settings(&state.settings, &state.cards).is_ok());
        state.settings.time_zone = "Europe/Paris".into();
        assert!(validate_device_settings(&state.settings, &state.cards).is_ok());
        state.settings.time_zone = "Mars/Olympus".into();
        assert!(validate_device_settings(&state.settings, &state.cards).is_err());
    }
    #[test]
    fn malicious_ids_and_bytecode_rejected() {
        for id in ["../clock", "clock/evil", "Clock", "x", "C:\\foo"] {
            assert!(!valid_id(id));
        }
        assert!(validate_source("\u{1b}Lua").is_err());
    }
}
