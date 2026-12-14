//! Data-only dashboard documents. Rendering and data queries have separate registries.
use crate::{model::Result, store};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, path::{Path, PathBuf}, sync::atomic::{AtomicU64, Ordering}, time::{SystemTime, UNIX_EPOCH}};

const MAX_BYTES: usize = 512 * 1024;
const KINDS: &[&str] = &["metric", "trend", "table", "breakdown", "text", "clock", "audio"];
const USAGE_METRICS: &[&str] = &["requests", "inputTokens", "outputTokens", "cacheReadTokens", "cacheWriteTokens", "totalTokens", "costUsd"];
const DEVICE_METRICS: &[&str] = &["cpuPercent", "memoryUsedMb", "memoryTotalMb", "temperatureC", "uptimeSeconds"];
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Filter {
    pub from: Option<String>, pub to: Option<String>, pub providers: Vec<String>,
    pub models: Vec<String>, pub granularity: String,
    #[serde(default)] pub tools: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Layout { pub x: u16, pub y: u16, pub w: u16, pub h: u16 }
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub metric: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub tool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub to: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WidgetOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")] pub style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub group_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub rows: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub show_seconds: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub color: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Widget {
    pub id: String, pub kind: String, pub title: String, pub layout: Layout,
    pub binding: Binding, pub options: WidgetOptions,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Board {
    pub id: String, pub name: String, pub description: String, pub columns: u16,
    pub filter: Filter, pub widgets: Vec<Widget>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Workspace {
    pub schema_version: u32, pub revision: u64, pub active_board_id: String, pub boards: Vec<Board>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Export { schema_version: u32, board: Board }

pub struct DashboardStore { file: PathBuf, state: Workspace }
impl DashboardStore {
    pub fn open(root: &Path) -> Result<Self> {
        fs::create_dir_all(root).map_err(|_| "无法创建工作区目录")?;
        let file = root.join("dashboards.json");
        let state = if file.exists() {
            serde_json::from_slice(&store::read_bounded(&file, MAX_BYTES)?)
                .map_err(|_| "仪表盘文件格式无效；原文件已保留")?
        } else { defaults()? };
        validate(&state)?;
        let this = Self { file, state };
        if !this.file.exists() { this.persist(&this.state)?; }
        Ok(this)
    }
    pub fn view(&self) -> Workspace { self.state.clone() }
    fn persist(&self, value: &Workspace) -> Result<()> {
        let data = serde_json::to_vec(value).map_err(|_| "无法序列化仪表盘")?;
        if data.len() > MAX_BYTES { return Err("仪表盘配置超过 512 KiB 限制".into()); }
        store::atomic_bytes(&self.file, &data)
    }
    pub fn save(&mut self, mut workspace: Workspace, expected_revision: u64) -> Result<Workspace> {
        if expected_revision != self.state.revision || workspace.revision != expected_revision {
            return Err("仪表盘已在其他操作中更新，请重新载入后再保存".into());
        }
        validate(&workspace)?;
        workspace.revision = self.state.revision.checked_add(1).ok_or("仪表盘版本计数已满")?;
        self.persist(&workspace)?;
        self.state = workspace;
        Ok(self.view())
    }
    pub fn reset(&mut self) -> Result<Workspace> {
        let mut next = defaults()?;
        next.revision = self.state.revision;
        self.save(next, self.state.revision)
    }
    pub fn import(&mut self, text: &str, expected_revision: u64) -> Result<Workspace> {
        if text.len() > MAX_BYTES { return Err("导入文件超过 512 KiB 限制".into()); }
        let mut document: Export = serde_json::from_str(text)
            .map_err(|_| "仅支持 schemaVersion=1 的仪表盘 JSON 数据文件")?;
        if document.schema_version != 1 { return Err("不支持此仪表盘文件版本".into()); }
        validate_board(&document.board)?;
        let mut next = self.view();
        if next.boards.len() >= 20 { return Err("最多保存 20 个仪表盘".into()); }
        document.board.id = new_id("board");
        for widget in &mut document.board.widgets { widget.id = new_id("widget"); }
        next.active_board_id = document.board.id.clone();
        next.boards.push(document.board);
        self.save(next, expected_revision)
    }
    pub fn export_json(&self, id: &str) -> Result<String> {
        let board = self.state.boards.iter().find(|b| b.id == id).ok_or("找不到仪表盘")?;
        serde_json::to_string_pretty(&Export { schema_version: 1, board: board.clone() })
            .map_err(|_| "无法导出仪表盘".to_string())
            .and_then(|text| if text.len() <= MAX_BYTES { Ok(text) } else { Err("导出内容超过限制".into()) })
    }
    pub fn export_file(&self, id: &str, path: &Path) -> Result<String> {
        if !path.is_absolute() || path.extension().and_then(|e| e.to_str()).map(|s| s.eq_ignore_ascii_case("json")) != Some(true) {
            return Err("请选择绝对路径的 .json 文件".into());
        }
        // Protect internal persistence even if a caller supplies a path by hand.
        let target_parent = path.parent().ok_or("无效导出目录")?.canonicalize().map_err(|_| "导出目录不存在")?;
        let internal_parent = self.file.parent().ok_or("工作区路径无效")?.canonicalize().map_err(|_| "工作区目录不存在")?;
        if within(&target_parent, &internal_parent) { return Err("请将仪表盘导出到应用数据目录以外".into()); }
        store::atomic_bytes(path, self.export_json(id)?.as_bytes())?;
        Ok(path.to_string_lossy().into_owned())
    }
}

fn within(target: &Path, root: &Path) -> bool {
    #[cfg(windows)]
    {
        let target = target.to_string_lossy().replace('/', "\\").to_lowercase();
        let root = root.to_string_lossy().replace('/', "\\").to_lowercase();
        target == root || target.starts_with(&(root.trim_end_matches('\\').to_owned() + "\\"))
    }
    #[cfg(not(windows))]
    { target.starts_with(root) }
}

fn new_id(prefix: &str) -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    format!("{prefix}-{nanos:x}-{:x}", NEXT_ID.fetch_add(1, Ordering::Relaxed))
}
fn defaults() -> Result<Workspace> {
    serde_json::from_str(include_str!("../../../protocol/dashboard-default.json"))
        .map_err(|_| "内置仪表盘模板无效".into())
}
fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
fn text_ok(value: &str, max: usize) -> bool {
    value.chars().count() <= max && !value.contains('\0')
}
fn date(value: &Option<String>) -> Result<Option<NaiveDate>> {
    match value {
        None => Ok(None),
        Some(value) if value.len() == 10 => NaiveDate::parse_from_str(value, "%Y-%m-%d")
            .map(Some).map_err(|_| "日期需为 YYYY-MM-DD".into()),
        _ => Err("日期需为 YYYY-MM-DD".into()),
    }
}
fn dates(from: &Option<String>, to: &Option<String>) -> Result<()> {
    if let (Some(from), Some(to)) = (date(from)?, date(to)?) {
        if from > to { return Err("开始日期不能晚于结束日期".into()); }
    }
    Ok(())
}
fn choice(value: &Option<String>, choices: &[&str]) -> bool {
    value.as_deref().map(|v| choices.contains(&v)).unwrap_or(true)
}
fn validate_filter(filter: &Filter) -> Result<()> {
    dates(&filter.from, &filter.to)?;
    if !["day", "hour"].contains(&filter.granularity.as_str()) || filter.providers.len() > 16 || filter.models.len() > 64 || filter.tools.len() > 16 {
        return Err("统计筛选条件无效".into());
    }
    if filter.providers.iter().chain(filter.models.iter()).chain(filter.tools.iter()).any(|s| !text_ok(s, 160)) { return Err("筛选名称过长".into()); }
    Ok(())
}
fn validate_widget(widget: &Widget) -> Result<()> {
    if !id_ok(&widget.id) || !KINDS.contains(&widget.kind.as_str()) || !text_ok(&widget.title, 80) { return Err("组件 ID、类型或标题无效".into()); }
    let p = &widget.layout;
    if p.x >= 12 || p.y >= 200 || p.w == 0 || p.w > 12 || p.h == 0 || p.h > 12 || p.x + p.w > 12 || p.y + p.h > 200 {
        return Err("组件布局超出 12 列 / 200 行范围".into());
    }
    let b = &widget.binding;
    if !["usage", "device", "audio", "clock", "text"].contains(&b.source.as_str()) { return Err("未知组件数据源".into()); }
    if b.provider.iter().chain(b.model.iter()).chain(b.tool.iter()).any(|v| !text_ok(v, 160)) { return Err("组件筛选名称过长".into()); }
    dates(&b.from, &b.to)?;
    if b.source != "usage" && (b.provider.as_ref().is_some_and(|s| !s.is_empty()) || b.model.as_ref().is_some_and(|s| !s.is_empty()) || b.tool.as_ref().is_some_and(|s| !s.is_empty()) || b.from.is_some() || b.to.is_some()) {
        return Err("只有用量组件支持工具、模型和日期筛选".into());
    }
    let metric = b.metric.as_deref();
    let metric_ok = match b.source.as_str() {
        "usage" => metric.is_some_and(|m| USAGE_METRICS.contains(&m)),
        "device" => metric.is_some_and(|m| DEVICE_METRICS.contains(&m)),
        "audio" => metric.is_some_and(|m| ["rms", "peak"].contains(&m)),
        _ => false,
    };
    match widget.kind.as_str() {
        "metric" if !metric_ok => return Err("该数据源不支持所选指标".into()),
        "trend" if b.source != "usage" || !metric_ok => return Err("趋势图需要有效用量指标".into()),
        "table" | "breakdown" if b.source != "usage" => return Err("此组件需要用量数据源".into()),
        "clock" if b.source != "clock" => return Err("时钟组件数据源无效".into()),
        "text" if b.source != "text" => return Err("文本组件数据源无效".into()),
        "audio" if b.source != "audio" => return Err("拾音组件数据源无效".into()),
        _ => {},
    }
    let o = &widget.options;
    if !choice(&o.style, &["line", "bar"]) || !choice(&o.group_by, &["model", "provider", "tool"])
        || !choice(&o.format, &["auto", "number", "tokens", "usd", "percent"])
        || o.rows.is_some_and(|v| v == 0 || v > 50) || o.text.as_ref().is_some_and(|v| !text_ok(v, 4096))
        || o.color.as_ref().is_some_and(|v| !store::color(v)) {
        return Err("组件显示选项无效".into());
    }
    Ok(())
}
fn overlaps(a: &Layout, b: &Layout) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}
fn validate_board(board: &Board) -> Result<()> {
    if !id_ok(&board.id) || board.name.trim().is_empty() || !text_ok(&board.name, 64) || !text_ok(&board.description, 240)
        || board.columns != 12 || board.widgets.len() > 32 {
        return Err("仪表盘名称、列数或组件数量无效".into());
    }
    validate_filter(&board.filter)?;
    let mut ids = HashSet::new();
    for (i, widget) in board.widgets.iter().enumerate() {
        validate_widget(widget)?;
        if !ids.insert(&widget.id) { return Err("组件 ID 重复".into()); }
        if board.widgets[..i].iter().any(|old| overlaps(&old.layout, &widget.layout)) { return Err("组件布局重叠，请重新排布".into()); }
    }
    Ok(())
}
pub fn validate(workspace: &Workspace) -> Result<()> {
    if workspace.schema_version != 1 || workspace.boards.is_empty() || workspace.boards.len() > 20 {
        return Err("仪表盘工作区版本或数量无效".into());
    }
    let mut ids = HashSet::new();
    for board in &workspace.boards {
        validate_board(board)?;
        if !ids.insert(&board.id) { return Err("仪表盘 ID 重复".into()); }
    }
    if !ids.contains(&workspace.active_board_id) { return Err("当前仪表盘不存在".into()); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_and_persistence_are_valid() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = DashboardStore::open(dir.path()).unwrap();
        let mut w = store.view();
        assert_eq!(w.boards.len(), 2);
        w.boards[0].name = "工作统计".into();
        assert_eq!(store.save(w, 0).unwrap().revision, 1);
        assert_eq!(DashboardStore::open(dir.path()).unwrap().view().boards[0].name, "工作统计");
    }
    #[test]
    fn invalid_geometry_and_stale_editor_never_replace_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = DashboardStore::open(dir.path()).unwrap();
        let initial = store.view();
        let before = fs::read(&store.file).unwrap();
        let mut bad = initial.clone();
        bad.boards[0].widgets[1].layout.x = 0;
        assert!(store.save(bad, 0).unwrap_err().contains("重叠"));
        assert_eq!(fs::read(&store.file).unwrap(), before);
        store.save(initial.clone(), 0).unwrap();
        let after = fs::read(&store.file).unwrap();
        assert!(store.save(initial, 0).unwrap_err().contains("其他操作"));
        assert_eq!(fs::read(&store.file).unwrap(), after);
    }
    #[test]
    fn import_is_data_only_atomic_and_regenerates_identity() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = DashboardStore::open(dir.path()).unwrap();
        let text = store.export_json("ai-overview").unwrap();
        let imported = store.import(&text, 0).unwrap();
        assert_eq!(imported.boards.len(), 3);
        assert_ne!(imported.active_board_id, "ai-overview");
        assert_ne!(imported.boards[0].widgets[0].id, imported.boards[2].widgets[0].id);
        let before = fs::read(&store.file).unwrap();
        let mut malicious: serde_json::Value = serde_json::from_str(&text).unwrap();
        malicious["board"]["widgets"][0]["script"] = "fetch('https://example.invalid')".into();
        assert!(store.import(&malicious.to_string(), 1).is_err());
        assert!(store.import(&" ".repeat(MAX_BYTES + 1), 1).is_err());
        assert_eq!(fs::read(&store.file).unwrap(), before);
    }
    #[test]
    fn source_binding_and_options_are_checked() {
        let mut w = defaults().unwrap();
        w.boards[0].widgets[0].binding.source = "device".into();
        assert!(validate(&w).is_err());
        let mut w = defaults().unwrap();
        w.boards[0].widgets[0].options.color = Some("url(https://example.invalid)".into());
        assert!(validate(&w).is_err());
        let mut w = defaults().unwrap();
        w.boards[0].widgets[0].binding.from = Some("2026-12-03".into());
        w.boards[0].widgets[0].binding.to = Some("2026-12-01".into());
        assert!(validate(&w).is_err());
    }
    #[test]
    fn export_roundtrip_is_independent_of_usage_and_protects_store() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let store = DashboardStore::open(dir.path()).unwrap();
        let path = out.path().join("layout.json");
        store.export_file("ai-overview", &path).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert!(value.get("board").is_some());
        assert!(value.get("usage").is_none());
        assert!(value.get("credentials").is_none());
        assert!(store.export_file("ai-overview", &store.file).is_err());
        let nested = dir.path().join("native-usage");
        fs::create_dir_all(&nested).unwrap();
        let canary = nested.join("config.json");
        fs::write(&canary, b"preserve").unwrap();
        assert!(store.export_file("ai-overview", &canary).is_err());
        assert_eq!(fs::read(canary).unwrap(), b"preserve");
    }
}
