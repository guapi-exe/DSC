//! Native file-dialog export. MCP deliberately has no arbitrary-path export tool.
use crate::{extensions, model::Result, store};
use std::{fs, path::Path};

fn within(target: &Path, root: &Path) -> bool {
    #[cfg(windows)]
    {
        let target = target.to_string_lossy().replace('/', "\\").to_lowercase();
        let root = root.to_string_lossy().replace('/', "\\").to_lowercase();
        target == root || target.starts_with(&(root.trim_end_matches('\\').to_owned() + "\\"))
    }
    #[cfg(not(windows))]
    {
        target.starts_with(root)
    }
}

pub fn export_file(root: &Path, id: &str, path: &Path, expected_revision: u64) -> Result<()> {
    if !path.is_absolute()
        || path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("json"))
            != Some(true)
    {
        return Err("请选择绝对路径的 .json 文件".into());
    }
    let workspace = extensions::get_workspace(root)?;
    if workspace.revision != expected_revision {
        return Err("扩展库已更新，请刷新列表后重新导出".into());
    }
    let package = &workspace
        .extensions
        .iter()
        .find(|entry| entry.package.id == id)
        .ok_or("找不到扩展包")?
        .package;
    let parent = path
        .parent()
        .ok_or("导出路径无效")?
        .canonicalize()
        .map_err(|_| "导出目录不存在")?;
    let internal = root.canonicalize().map_err(|_| "应用数据目录不存在")?;
    if within(&parent, &internal) {
        return Err("请将扩展包导出到应用数据目录以外".into());
    }
    let target = parent.join(path.file_name().ok_or("导出文件名无效")?);
    match fs::symlink_metadata(&target) {
        Ok(meta) => {
            #[cfg(windows)]
            let reparse = {
                use std::os::windows::fs::MetadataExt;
                meta.file_attributes() & 0x400 != 0
            };
            #[cfg(not(windows))]
            let reparse = false;
            if !meta.is_file() || meta.file_type().is_symlink() || reparse {
                return Err("导出目标必须为普通 JSON 文件".into());
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(_) => return Err("无法检查导出目标".into()),
    }
    // Compact encoding keeps our own export within the same 512 KiB import budget.
    let bytes = serde_json::to_vec(package).map_err(|_| "无法编码扩展包")?;
    if bytes.len() > extensions::MAX_PACKAGE_BYTES {
        return Err("扩展包超过 512 KiB 限制".into());
    }
    store::atomic_bytes(&target, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_round_trip_contains_only_package_and_preserves_registry() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("state");
        fs::create_dir(&root).unwrap();
        let package = extensions::template(
            extensions::ExtensionKind::DesktopPage,
            "export-page",
            "导出测试",
        )
        .unwrap();
        let ws =
            extensions::save_extension(&root, &package, 0, extensions::Origin::Desktop).unwrap();
        let before = fs::read(root.join("extensions.json")).unwrap();
        let dest = temp.path().join("export.dsc.json");
        export_file(&root, "export-page", &dest, ws.revision).unwrap();
        let actual: extensions::ExtensionPackage =
            serde_json::from_slice(&fs::read(&dest).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_value(actual).unwrap(),
            serde_json::to_value(package).unwrap()
        );
        assert_eq!(fs::read(root.join("extensions.json")).unwrap(), before);
        assert!(export_file(&root, "export-page", &dest, 0).is_err());
        assert!(export_file(&root, "missing-page", &dest, ws.revision).is_err());
        let value: serde_json::Value = serde_json::from_slice(&fs::read(&dest).unwrap()).unwrap();
        assert!(value.get("history").is_none() && value.get("revision").is_none());
    }

    #[test]
    fn export_rejects_internal_paths_and_non_json_without_overwriting() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("state");
        fs::create_dir(&root).unwrap();
        let package = extensions::template(
            extensions::ExtensionKind::DesktopPage,
            "export-page",
            "测试",
        )
        .unwrap();
        let ws =
            extensions::save_extension(&root, &package, 0, extensions::Origin::Desktop).unwrap();
        let before = fs::read(root.join("extensions.json")).unwrap();
        assert!(export_file(
            &root,
            "export-page",
            &root.join("extensions.json"),
            ws.revision
        )
        .is_err());
        assert_eq!(fs::read(root.join("extensions.json")).unwrap(), before);
        assert!(export_file(
            &root,
            "export-page",
            Path::new("relative.json"),
            ws.revision
        )
        .is_err());
        assert!(export_file(
            &root,
            "export-page",
            &temp.path().join("bad.exe"),
            ws.revision
        )
        .is_err());
        let directory = temp.path().join("directory.json");
        fs::create_dir(&directory).unwrap();
        assert!(export_file(&root, "export-page", &directory, ws.revision).is_err());
        assert!(!temp.path().join("bad.exe").exists());
    }
}
