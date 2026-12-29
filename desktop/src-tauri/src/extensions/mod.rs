//! DSC data-only extension registry, shared safely by GUI and explicit MCP processes.
mod preview;
mod schema;
mod sidebar;
pub use sidebar::{Sidebar, sidebar_schema, set_sidebar, workspace_stamp};
#[cfg(test)]
mod tests;
use crate::{
    dashboard,
    model::{self, CardManifest, CardScene, Result},
    store,
};
pub use schema::{package_schema, template};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions, TryLockError},
    path::Path,
    time::{Duration, Instant},
};
pub const MAX_PACKAGES: usize = 64;
pub const MAX_PACKAGE_BYTES: usize = 512 * 1024;
pub const MAX_WORKSPACE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_HISTORY: usize = 8;
const MAX_REVISION: u64 = 9_007_199_254_740_991;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ExtensionKind {
    #[serde(rename = "desktop.page")]
    DesktopPage,
    #[serde(rename = "device.card")]
    DeviceCard,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Desktop,
    Mcp,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceCard {
    pub manifest: CardManifest,
    pub source: String,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub modules: crate::card_modules::Modules,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionPackage {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub kind: ExtensionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar: Option<Sidebar>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<dashboard::Board>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<DeviceCard>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstalledExtension {
    pub package: ExtensionPackage,
    pub enabled: bool,
    pub created_at: String,
    pub updated_at: String,
    pub origin: Origin,
    // Persisted by storage_bytes, omitted from GUI workspace responses.
    #[serde(default, skip_serializing)]
    history: Vec<ExtensionSnapshot>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ExtensionSnapshot {
    snapshot_id: String,
    captured_at: String,
    captured_revision: u64,
    package: ExtensionPackage,
    updated_at: String,
    origin: Origin,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionHistoryEntry {
    pub snapshot_id: String,
    pub captured_at: String,
    pub name: String,
    pub version: String,
    pub kind: ExtensionKind,
    pub updated_at: String,
    pub origin: Origin,
}
#[derive(Clone, Debug, Serialize)]
pub struct ExtensionHistory {
    pub id: String,
    pub revision: u64,
    pub snapshots: Vec<ExtensionHistoryEntry>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionWorkspace {
    pub schema_version: u32,
    pub revision: u64,
    pub extensions: Vec<InstalledExtension>,
}
impl Default for ExtensionWorkspace {
    fn default() -> Self {
        Self {
            schema_version: 1,
            revision: 0,
            extensions: vec![],
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionValidation {
    pub ok: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub required_capabilities: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionPreview {
    pub ok: bool,
    pub kind: ExtensionKind,
    pub validation: ExtensionValidation,
    pub sample: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<dashboard::Board>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene: Option<CardScene>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub svg: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExtensionCapability {
    pub id: String,
    pub label: String,
    pub target: String,
    pub description: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionLimits {
    pub max_packages: usize,
    pub max_package_bytes: usize,
    pub max_workspace_bytes: usize,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionCapabilities {
    pub schema_version: u32,
    pub package_kinds: Vec<ExtensionKind>,
    pub capabilities: Vec<ExtensionCapability>,
    pub limits: ExtensionLimits,
}
pub fn capabilities() -> ExtensionCapabilities {
    let mut items = vec![];
    for (id, label, description) in [
        (
            "desktop.page",
            "桌面页面",
            "受校验的十二列数据绑定页面，不执行 JavaScript",
        ),
        (
            "desktop.usage",
            "用量统计",
            "仅已有本机用量汇总，缺失值保持未知",
        ),
        (
            "desktop.device",
            "设备状态",
            "只读已有设备状态，未连接时不伪造值",
        ),
        ("desktop.sidebar", "侧栏入口", "在内置栏目后添加页面及快捷入口，可热更新和回滚"),
        ("desktop.audio", "音频电平", "只读设备电平/频谱，不录制音频"),
        ("desktop.clock", "时钟", "按用户时区显示时间"),
        ("desktop.text", "文字", "普通文本，不解析 HTML"),
    ] {
        items.push(ExtensionCapability {
            id: id.into(),
            label: label.into(),
            target: "desktop".into(),
            description: description.into(),
        });
    }
    items.push(ExtensionCapability {
        id: "device.card".into(),
        label: "设备卡片".into(),
        target: "device".into(),
        description: "Lua 沙箱生成场景；安装及同步由用户显式执行".into(),
    });
    for permission in [
        "clock",
        "ai.usage",
        "conversations.summary",
        "stocks.quote",
        "audio.level",
        "system.info",
        "storage.state",
    ] {
        items.push(ExtensionCapability {
            id: format!("device.{permission}"),
            label: permission.into(),
            target: "device".into(),
            description: "仅在 manifest 声明后提供的受限上下文".into(),
        });
    }
    ExtensionCapabilities {
        schema_version: 1,
        package_kinds: vec![ExtensionKind::DesktopPage, ExtensionKind::DeviceCard],
        capabilities: items,
        limits: ExtensionLimits {
            max_packages: MAX_PACKAGES,
            max_package_bytes: MAX_PACKAGE_BYTES,
            max_workspace_bytes: MAX_WORKSPACE_BYTES,
        },
    }
}
fn bounded_text(value: &str, max: usize) -> bool {
    value.chars().count() <= max
        && !value
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
}
fn structural_validation(extension: &ExtensionPackage) -> ExtensionValidation {
    let mut errors = vec![];
    let mut warnings = vec![];
    let mut required = vec![];
    if serde_json::to_vec(extension)
        .map(|s| s.len() > MAX_PACKAGE_BYTES)
        .unwrap_or(true)
    {
        errors.push("扩展包超过 512 KiB 限制".into());
    }
    if extension.schema_version != 1 || !store::valid_id(&extension.id) {
        errors.push(
            "扩展 schemaVersion 或 ID 无效；ID 为 2–48 位小写字母、数字和连字符，以字母开头".into(),
        );
    }
    if extension.name.trim().is_empty()
        || !bounded_text(&extension.name, 64)
        || extension.version.trim().is_empty()
        || !bounded_text(&extension.version, 32)
        || !bounded_text(&extension.description, 512)
    {
        errors.push("扩展名称、版本或描述无效".into());
    }
    if extension.icon.as_ref().is_some_and(|s| {
        s.is_empty() || s.len() > 40 || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }) {
        errors.push("图标必须为简单名称，不能包含 URL、路径或标记".into());
    }
    if let Some(sidebar) = &extension.sidebar {
        required.push("desktop.sidebar".into());
        if extension.kind != ExtensionKind::DesktopPage || !sidebar.valid() {
            errors.push("侧栏只适用于桌面页面，请检查名称、位置、图标及快捷入口".into());
        }
    }
    match extension.kind {
        ExtensionKind::DesktopPage => {
            required.push("desktop.page".into());
            match (&extension.page, &extension.card) {
                (Some(page), None) => {
                    let ws = dashboard::Workspace {
                        schema_version: 1,
                        revision: 0,
                        active_board_id: page.id.clone(),
                        boards: vec![page.clone()],
                    };
                    if let Err(e) = dashboard::validate(&ws) {
                        errors.push(e);
                    }
                    for w in &page.widgets {
                        required.push(format!("desktop.{}", w.binding.source));
                    }
                    if page.widgets.is_empty() {
                        warnings.push("页面没有组件；启用后将显示空页面".into());
                    }
                }
                _ => errors.push("desktop.page 必须且只能包含 page".into()),
            }
        }
        ExtensionKind::DeviceCard => {
            required.push("device.card".into());
            match (&extension.card, &extension.page) {
                (Some(card), None) => {
                    if let Err(e) = store::validate_manifest(&card.manifest) {
                        errors.push(e);
                    }
                    if let Err(e) = crate::card_modules::bundle(&card.source, &card.modules) {
                        errors.push(e);
                    }
                    if store::BUILTINS.contains(&card.manifest.id.as_str()) {
                        errors.push("设备扩展不能使用内置卡片 ID".into());
                    }
                    for p in &card.manifest.permissions {
                        required.push(format!("device.{p}"));
                    }
                    warnings.push(
                        "启用扩展不代表已安装到卡片库或同步到设备；需要显式安装和同步".into(),
                    );
                }
                _ => errors.push("device.card 必须且只能包含 card".into()),
            }
        }
    }
    required.sort();
    required.dedup();
    ExtensionValidation {
        ok: errors.is_empty(),
        errors,
        warnings,
        required_capabilities: required,
    }
}
pub fn validate_extension(extension: &ExtensionPackage) -> ExtensionValidation {
    let mut result = structural_validation(extension);
    if result.ok && extension.kind == ExtensionKind::DeviceCard {
        let card = extension.card.as_ref().unwrap();
        let check = |surface| preview::card_scene(card, "dark", 640, 480, surface);
        if card.manifest.surfaces.is_empty() {
            if let Err(e) = check(None) { result.errors.push(e); }
        } else {
            for surface in &card.manifest.surfaces {
                if let Err(e) = check(Some(surface)) { result.errors.push(format!("{surface}: {e}")); }
            }
        }
        result.ok = result.errors.is_empty();
    }
    result
}
pub fn preview_extension(
    extension: &ExtensionPackage,
    theme: Option<&str>,
    width: Option<u32>,
    height: Option<u32>,
) -> Result<ExtensionPreview> {
    preview_surface(extension, theme, width, height, None)
}
pub fn preview_surface(
    extension: &ExtensionPackage,
    theme: Option<&str>,
    width: Option<u32>,
    height: Option<u32>,
    surface: Option<&str>,
) -> Result<ExtensionPreview> {
    if let Some(s) = surface {
        if extension.kind != ExtensionKind::DeviceCard || !matches!(s, "preview" | "detail") {
            return Err("仅设备卡片可以指定 preview 或 detail".into());
        }
    }
    let theme = theme.unwrap_or("light");
    let width = width.unwrap_or(960);
    let height = height.unwrap_or(640);
    if !["light", "dark"].contains(&theme)
        || !(64..=2048).contains(&width)
        || !(64..=2048).contains(&height)
    {
        return Err("预览主题或尺寸无效".into());
    }
    let mut validation = structural_validation(extension);
    let mut result = ExtensionPreview {
        ok: false,
        kind: extension.kind.clone(),
        validation: validation.clone(),
        sample: true,
        page: None,
        scene: None,
        svg: None,
    };
    if !validation.ok {
        return Ok(result);
    }
    match extension.kind {
        ExtensionKind::DesktopPage => {
            let page = extension.page.as_ref().unwrap();
            result.svg = Some(preview::page_svg(page, theme, width, height));
            result.page = Some(page.clone());
        }
        ExtensionKind::DeviceCard => {
            match preview::card_scene(extension.card.as_ref().unwrap(), theme, width, height, surface) {
                Ok(scene) => {
                    result.svg = Some(preview::scene_svg(&scene));
                    result.scene = Some(scene);
                }
                Err(e) => {
                    validation.ok = false;
                    validation.errors.push(e);
                }
            }
        }
    }
    result.ok = validation.ok;
    result.validation = validation;
    Ok(result)
}
fn reject_link(path: &Path) -> Result<()> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        let mut link = meta.file_type().is_symlink();
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            link |= meta.file_attributes() & 0x400 != 0;
        }
        if link {
            return Err("扩展存储不接受符号链接或重解析文件".into());
        }
    }
    Ok(())
}
fn lock(root: &Path) -> Result<File> {
    fs::create_dir_all(root).map_err(|_| "无法创建扩展存储目录")?;
    let path = root.join("extensions.lock");
    reject_link(&path)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|_| "无法打开扩展存储锁")?;
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if start.elapsed() < Duration::from_millis(500) => {
                std::thread::sleep(Duration::from_millis(10))
            }
            Err(TryLockError::WouldBlock) => {
                return Err("扩展存储正被其他进程使用，请稍后重试".into())
            }
            Err(TryLockError::Error(_)) => return Err("无法锁定扩展存储".into()),
        }
    }
}
fn read_locked(root: &Path) -> Result<ExtensionWorkspace> {
    let file = root.join("extensions.json");
    reject_link(&file)?;
    if !file.exists() {
        return Ok(ExtensionWorkspace::default());
    }
    let bytes = store::read_bounded(&file, MAX_WORKSPACE_BYTES)?;
    let ws: ExtensionWorkspace =
        serde_json::from_slice(&bytes).map_err(|_| "扩展存储格式无效；原文件已保留")?;
    if ws.schema_version != 1 || ws.revision > MAX_REVISION || ws.extensions.len() > MAX_PACKAGES {
        return Err("扩展存储版本、修订或容量无效".into());
    }
    let mut ids = HashSet::new();
    for item in &ws.extensions {
        if !ids.insert(&item.package.id)
            || !structural_validation(&item.package).ok
            || chrono::DateTime::parse_from_rfc3339(&item.created_at).is_err()
            || chrono::DateTime::parse_from_rfc3339(&item.updated_at).is_err()
        {
            return Err("扩展存储包含无效记录；原文件已保留".into());
        }
        let mut snapshot_ids = HashSet::new();
        if item.history.len() > MAX_HISTORY
            || item.history.iter().any(|s| {
                s.package.id != item.package.id
                    || !structural_validation(&s.package).ok
                    || s.captured_revision > ws.revision
                    || s.captured_revision == 0
                    || s.snapshot_id != format!("r{}-{}", s.captured_revision, item.package.id)
                    || !snapshot_ids.insert(&s.snapshot_id)
                    || chrono::DateTime::parse_from_rfc3339(&s.captured_at).is_err()
                    || chrono::DateTime::parse_from_rfc3339(&s.updated_at).is_err()
            })
        {
            return Err("扩展历史包含无效记录；原文件已保留".into());
        }
    }
    Ok(ws)
}
pub fn get_workspace(root: &Path) -> Result<ExtensionWorkspace> {
    let _lock = lock(root)?;
    read_locked(root)
}
fn storage_bytes(ws: &ExtensionWorkspace) -> Result<Vec<u8>> {
    let mut value = serde_json::to_value(ws).map_err(|_| "无法序列化扩展存储")?;
    for (index, item) in ws.extensions.iter().enumerate() {
        if !item.history.is_empty() {
            value["extensions"][index]["history"] =
                serde_json::to_value(&item.history).map_err(|_| "无法序列化扩展历史")?;
        }
    }
    serde_json::to_vec(&value).map_err(|_| "无法序列化扩展存储".into())
}
// Retain newest eight per package, then evict globally oldest capture revision
// until the atomic document fits. Never evict a current package.
fn trim_history_to_fit(ws: &mut ExtensionWorkspace, limit: usize) -> Result<Vec<u8>> {
    let bytes = storage_bytes(ws)?;
    if bytes.len() <= limit {
        return Ok(bytes);
    }
    let mut remaining = bytes.len();
    let mut oldest: Vec<_> = ws
        .extensions
        .iter()
        .enumerate()
        .flat_map(|(i, item)| {
            item.history
                .iter()
                .map(move |s| (s.captured_revision, i, s.snapshot_id.clone()))
        })
        .collect();
    oldest.sort();
    for (_, i, id) in oldest {
        let item = &mut ws.extensions[i];
        let j = item
            .history
            .iter()
            .position(|s| s.snapshot_id == id)
            .ok_or("扩展历史索引无效")?;
        let size = serde_json::to_vec(&item.history[j])
            .map_err(|_| "无法序列化扩展历史")?
            .len();
        // Exact JSON removal: comma for multi-item array; otherwise the entire history property.
        remaining = remaining.saturating_sub(size + if item.history.len() == 1 { 13 } else { 1 });
        item.history.remove(j);
        if remaining <= limit {
            return storage_bytes(ws);
        }
    }
    Err("扩展当前内容超过 8 MiB 限制，原文件未修改".into())
}
fn capture(item: &mut InstalledExtension, revision: u64, timestamp: &str) {
    item.history.push(ExtensionSnapshot {
        snapshot_id: format!("r{revision}-{}", item.package.id),
        captured_at: timestamp.into(),
        captured_revision: revision,
        package: item.package.clone(),
        updated_at: item.updated_at.clone(),
        origin: item.origin.clone(),
    });
    if item.history.len() > MAX_HISTORY {
        item.history.remove(0);
    }
}
pub fn get_history(root: &Path, id: &str) -> Result<ExtensionHistory> {
    let ws = get_workspace(root)?;
    let item = ws
        .extensions
        .iter()
        .find(|i| i.package.id == id)
        .ok_or("找不到扩展")?;
    let mut snapshots: Vec<_> = item
        .history
        .iter()
        .map(|s| ExtensionHistoryEntry {
            snapshot_id: s.snapshot_id.clone(),
            captured_at: s.captured_at.clone(),
            name: s.package.name.clone(),
            version: s.package.version.clone(),
            kind: s.package.kind.clone(),
            updated_at: s.updated_at.clone(),
            origin: s.origin.clone(),
        })
        .collect();
    snapshots.reverse();
    Ok(ExtensionHistory {
        id: id.into(),
        revision: ws.revision,
        snapshots,
    })
}
pub fn get_snapshot(root: &Path, id: &str, snapshot_id: &str) -> Result<ExtensionPackage> {
    let ws = get_workspace(root)?;
    ws.extensions
        .iter()
        .find(|i| i.package.id == id)
        .and_then(|i| i.history.iter().find(|s| s.snapshot_id == snapshot_id))
        .map(|s| s.package.clone())
        .ok_or_else(|| "找不到扩展历史快照".into())
}
pub fn restore_extension(
    root: &Path,
    id: &str,
    snapshot_id: &str,
    expected_revision: u64,
    origin: Origin,
) -> Result<ExtensionWorkspace> {
    mutate(root, expected_revision, |ws| {
        let next_revision = ws.revision + 1;
        let item = ws
            .extensions
            .iter_mut()
            .find(|i| i.package.id == id)
            .ok_or("找不到扩展")?;
        let package = item
            .history
            .iter()
            .find(|s| s.snapshot_id == snapshot_id)
            .map(|s| s.package.clone())
            .ok_or("找不到扩展历史快照")?;
        let validation = validate_extension(&package);
        if !validation.ok {
            return Err(validation.errors.join("；"));
        }
        let timestamp = model::now();
        capture(item, next_revision, &timestamp);
        item.package = package;
        item.updated_at = timestamp;
        item.origin = origin;
        Ok(())
    })
}
fn mutate(
    root: &Path,
    expected: u64,
    change: impl FnOnce(&mut ExtensionWorkspace) -> Result<()>,
) -> Result<ExtensionWorkspace> {
    let _lock = lock(root)?;
    let mut ws = read_locked(root)?;
    if expected != ws.revision {
        return Err("扩展修订冲突，请重新读取后再保存".into());
    }
    change(&mut ws)?;
    ws.revision = ws
        .revision
        .checked_add(1)
        .filter(|r| *r <= MAX_REVISION)
        .ok_or("扩展修订已达上限")?;
    let bytes = trim_history_to_fit(&mut ws, MAX_WORKSPACE_BYTES)?;
    store::atomic_bytes(&root.join("extensions.json"), &bytes)?;
    Ok(ws)
}
pub fn save_extension(
    root: &Path,
    extension: &ExtensionPackage,
    expected_revision: u64,
    origin: Origin,
) -> Result<ExtensionWorkspace> {
    let validation = validate_extension(extension);
    if !validation.ok {
        return Err(validation.errors.join("；"));
    }
    mutate(root, expected_revision, |ws| {
        let timestamp = model::now();
        let next_revision = ws.revision + 1;
        if let Some(item) = ws
            .extensions
            .iter_mut()
            .find(|item| item.package.id == extension.id)
        {
            if serde_json::to_value(&item.package).ok() != serde_json::to_value(extension).ok() {
                capture(item, next_revision, &timestamp);
            }
            item.package = extension.clone();
            item.updated_at = timestamp;
            item.origin = origin;
        } else {
            if ws.extensions.len() >= MAX_PACKAGES {
                return Err("最多安装 64 个扩展".into());
            }
            ws.extensions.push(InstalledExtension {
                package: extension.clone(),
                enabled: false,
                created_at: timestamp.clone(),
                updated_at: timestamp,
                origin,
                history: vec![],
            });
        }
        Ok(())
    })
}
pub fn set_enabled(
    root: &Path,
    id: &str,
    enabled: bool,
    expected_revision: u64,
) -> Result<ExtensionWorkspace> {
    mutate(root, expected_revision, |ws| {
        let item = ws
            .extensions
            .iter_mut()
            .find(|item| item.package.id == id)
            .ok_or("找不到扩展")?;
        if enabled {
            let validation = validate_extension(&item.package);
            if !validation.ok {
                return Err(validation.errors.join("；"));
            }
        }
        item.enabled = enabled;
        item.updated_at = model::now();
        Ok(())
    })
}
pub fn remove_extension(
    root: &Path,
    id: &str,
    expected_revision: u64,
) -> Result<ExtensionWorkspace> {
    mutate(root, expected_revision, |ws| {
        let i = ws
            .extensions
            .iter()
            .position(|item| item.package.id == id)
            .ok_or("找不到扩展")?;
        ws.extensions.remove(i);
        Ok(())
    })
}
