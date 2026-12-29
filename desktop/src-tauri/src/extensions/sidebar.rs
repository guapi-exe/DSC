//! Extensions may add a sibling of a built-in section, never replace its route.
use super::*;
use serde_json::{json, Value};

const ANCHORS: &[&str] = &[
    "overview",
    "cards",
    "streaming",
    "usage",
    "clock",
    "music",
    "notes",
    "printers",
    "device-status",
    "settings",
];
const ICONS: &[&str] = &[
    "LayoutDashboard",
    "Printer3D",
    "Activity",
    "ChartColumn",
    "Clock3",
    "Music",
    "StickyNote",
    "Monitor",
    "Grid2X2",
    "Network",
    "Gamepad2",
    "Blocks",
    "CircuitBoard",
    "Workflow",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Sidebar {
    pub after: String,
    pub label: String,
    pub icon: String,
    #[serde(default)]
    pub order: u8,
    #[serde(default)]
    pub shortcuts: Vec<String>,
}
impl Sidebar {
    pub fn valid(&self) -> bool {
        ANCHORS.contains(&self.after.as_str()) && ICONS.contains(&self.icon.as_str())
            && self.shortcuts.len() <= 3
            && self.shortcuts.iter().enumerate().all(|(i, target)| ANCHORS.contains(&target.as_str()) && !self.shortcuts[..i].contains(target))
            && self.label.trim() == self.label && (1..=16).contains(&self.label.chars().count())
            && !self.label.chars().any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200b}'..='\u{200f}'))
    }
}
pub fn sidebar_schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["after","label","icon"],
        "properties":{"after":{"enum":ANCHORS},"icon":{"enum":ICONS},"label":{"type":"string","minLength":1,"maxLength":16},
        "order":{"type":"integer","minimum":0,"maximum":255,"default":0},
        "shortcuts":{"type":"array","items":{"enum":ANCHORS},"uniqueItems":true,"maxItems":3}}})
}
pub fn set_sidebar(
    root: &Path,
    id: &str,
    sidebar: Option<Sidebar>,
    expected: u64,
) -> Result<ExtensionWorkspace> {
    let ws = get_workspace(root)?;
    if expected != ws.revision {
        return Err("扩展修订冲突，请重新读取后再保存".into());
    }
    let mut package = ws
        .extensions
        .into_iter()
        .find(|item| item.package.id == id)
        .ok_or("找不到扩展")?
        .package;
    if package.kind != ExtensionKind::DesktopPage {
        return Err("只有桌面页面可以配置侧栏".into());
    }
    package.sidebar = sidebar;
    // save_extension rechecks the revision under the cross-process lock.
    save_extension(root, &package, expected, Origin::Mcp)
}

// Avoid deserializing the entire registry (up to 8 MiB) on every idle poll.
pub fn workspace_stamp(root: &Path) -> Result<String> {
    let path = root.join("extensions.json");
    reject_link(&path)?;
    match fs::metadata(path) {
        Ok(m) => {
            let t = m
                .modified()
                .ok()
                .and_then(|v| v.duration_since(std::time::UNIX_EPOCH).ok())
                .ok_or("无法读取扩展修改时间")?;
            Ok(format!("{}:{}", m.len(), t.as_nanos()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok("empty".into()),
        Err(_) => Err("无法检查扩展更新".into()),
    }
}
