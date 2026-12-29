use crate::model::Result;
use std::path::PathBuf;

/// Paths persisted outside this process must survive an AppImage unmount.
/// An ordinary executable may inherit APPIMAGE from its parent.
pub(crate) fn launch_executable() -> Result<PathBuf> {
    #[cfg(target_os = "linux")]
    if matches!(
        tauri::utils::platform::bundle_type(),
        Some(tauri::utils::config::BundleType::AppImage)
    ) {
        return std::env::var_os("APPIMAGE")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute() && path.is_file())
            .ok_or_else(|| "请从已保存的 DSC AppImage 重新打开应用".into());
    }
    std::env::current_exe().map_err(|e| e.to_string())
}

pub fn override_dir() -> Option<PathBuf> {
    choose_override(
        std::env::var_os("DSC_DATA_DIR"),
        std::env::var_os("T113_DESK_DATA_DIR"),
    )
}
pub fn root() -> Result<PathBuf> {
    if let Some(path) = override_dir() {
        if path.as_os_str().is_empty() {
            return Err("DSC_DATA_DIR/T113_DESK_DATA_DIR 不能为空".into());
        }
        return normalize(&path, &std::env::current_dir().map_err(|e| e.to_string())?);
    }
    if let Some(path) = portable_root(&std::env::current_exe().map_err(|e| e.to_string())?)? {
        return Ok(path);
    }
    // Matches Tauri's AppDirectory::Data; retain the pre-DSC identifier and data location.
    dirs::data_dir()
        .map(|p| p.join("io.t113.desk"))
        .ok_or_else(|| "无法找到应用数据目录".into())
}

// Portable releases opt in with a versioned marker. No path from the marker
// is executed or interpreted; user data always stays in its sibling directory.
fn portable_root(executable: &std::path::Path) -> Result<Option<PathBuf>> {
    let parent = executable.parent().ok_or("无法确定应用目录")?;
    let marker = parent.join(".dsc-portable");
    if !marker.exists() {
        return Ok(None);
    }
    let bytes = std::fs::read(&marker).map_err(|_| "无法读取便携模式标记")?;
    if bytes != b"DSC_PORTABLE_V1\n" {
        return Err("便携模式标记无效，请重新解压完整应用".into());
    }
    Ok(Some(parent.join("user-data")))
}

fn choose_override(
    dsc: Option<std::ffi::OsString>,
    legacy: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    dsc.or(legacy).map(PathBuf::from)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_marker_is_versioned_and_never_supplies_an_arbitrary_path() {
        let directory = tempfile::tempdir().unwrap();
        let exe = directory.path().join("dsc.exe");
        assert_eq!(portable_root(&exe).unwrap(), None);
        let marker = directory.path().join(".dsc-portable");
        std::fs::write(&marker, b"DSC_PORTABLE_V1\n").unwrap();
        assert_eq!(
            portable_root(&exe).unwrap(),
            Some(directory.path().join("user-data"))
        );
        std::fs::write(&marker, b"../../other-user-data").unwrap();
        assert!(portable_root(&exe).is_err());
        std::fs::write(&marker, b"DSC_PORTABLE_V2\n").unwrap();
        assert!(portable_root(&exe).is_err());
    }
    #[test]
    fn aliases_and_explicit_precedence() {
        assert_eq!(
            choose_override(Some("D:/dsc-only".into()), None),
            Some(PathBuf::from("D:/dsc-only"))
        );
        assert_eq!(
            choose_override(None, Some("D:/legacy".into())),
            Some(PathBuf::from("D:/legacy"))
        );
        assert_eq!(
            choose_override(Some("D:/dsc".into()), Some("D:/legacy".into())),
            Some(PathBuf::from("D:/dsc"))
        );
        assert_eq!(choose_override(None, None), None);
    }
}

pub(crate) fn normalize(path: &std::path::Path, base: &std::path::Path) -> Result<PathBuf> {
    use std::path::Component;
    if path.as_os_str().is_empty() {
        return Err("数据目录不能为空".into());
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    };
    if let Ok(canonical) = std::fs::canonicalize(&absolute) {
        return Ok(canonical);
    }
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    if !normalized.is_absolute() {
        return Err("无法解析绝对数据目录".into());
    }
    Ok(normalized)
}
