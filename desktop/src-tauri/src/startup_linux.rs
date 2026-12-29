//! Per-user XDG login item. Keep the previous launcher's filename, but quote
//! paths (including AppImages), respect the session config root and Hidden flag.
use crate::model::Result;
use std::path::Path;

fn entry(name: &str, exe: &Path) -> Result<String> {
    let path = exe
        .to_str()
        .filter(|s| exe.is_absolute() && !s.chars().any(char::is_control))
        .ok_or("DSC 程序路径无法写入启动项")?;
    // Desktop Entry unescapes string values first, then parses the Exec quotes.
    // Percent is a field-code introducer, not a shell expansion.
    let mut quoted = String::new();
    for c in path.chars() {
        match c {
            '\\' => quoted.push_str("\\\\\\\\"),
            '"' | '`' | '$' => {
                quoted.push_str("\\\\");
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    Ok(format!("[Desktop Entry]\nType=Application\nName={name}\nExec=\"{quoted}\" --background\nStartupNotify=false\nTerminal=false\nX-DSC-Managed=true\n"))
}

fn status(text: &str, name: &str) -> Result<bool> {
    let mut section = false;
    let (mut title, mut managed, mut background, mut active) = (false, false, false, true);
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line == "[Desktop Entry]";
            continue;
        }
        if !section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match (key.trim(), value.trim()) {
            ("Name", n) => title = n == name,
            ("X-DSC-Managed", "true") => managed = true,
            ("Comment", comment) if comment == format!("{name} startup script") => managed = true,
            ("Exec", arg) => background = arg.ends_with(" --background"),
            ("Hidden", "true") | ("X-GNOME-Autostart-enabled", "false") => active = false,
            _ => (),
        }
    }
    if title && managed && background {
        Ok(active)
    } else {
        Err("发现同名启动项，无法确认属于 DSC，请在系统启动设置中核对。".into())
    }
}
#[cfg(target_os = "linux")]
mod native {
    use super::super::autostart_name;
    use super::*;
    use crate::data_root::launch_executable;
    use std::{fs, io::Write, path::PathBuf};

    pub(crate) type Snapshot = Option<String>;

    fn location() -> Result<PathBuf> {
        let root = dirs::config_dir()
            .filter(|p| p.is_absolute())
            .ok_or("无法找到桌面配置目录")?;
        Ok(root
            .join("autostart")
            .join(format!("{}.desktop", autostart_name())))
    }

    fn inspect() -> Result<(Snapshot, bool)> {
        let path = location()?;
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((None, false)),
            Ok(info) if info.is_file() => (),
            _ => return Err("无法核对启动项，已保留原文件".into()),
        }
        let text = String::from_utf8(crate::store::read_bounded(&path, 16384)?)
            .map_err(|_| "启动项格式无效，已保留原文件")?;
        let enabled = status(&text, &autostart_name())?;
        Ok((Some(text), enabled))
    }
    pub(crate) fn snapshot() -> Result<Snapshot> {
        Ok(inspect()?.0)
    }
    pub(crate) fn enabled() -> Result<bool> {
        Ok(inspect()?.1)
    }

    pub(crate) fn restore(previous: &Snapshot) -> Result<()> {
        let path = location()?;
        let current = snapshot()?;
        if previous == &current {
            return Ok(());
        }
        if let Some(text) = previous {
            let folder = path.parent().ok_or("启动项目录无效")?;
            fs::create_dir_all(folder).map_err(|_| "无法创建启动项目录")?;
            let mut tmp = tempfile::NamedTempFile::new_in(folder).map_err(|_| "无法创建启动项")?;
            tmp.write_all(text.as_bytes())
                .map_err(|_| "无法写入启动项")?;
            if snapshot()? != current {
                return Err("系统启动设置已发生变化，请重试".into());
            }
            if current.is_none() {
                tmp.persist_noclobber(path)
            } else {
                tmp.persist(path)
            }
            .map_err(|_| "无法保存启动项")?;
        } else {
            fs::remove_file(path).map_err(|_| "无法删除 DSC 启动项")?;
        }
        Ok(())
    }
    pub(crate) fn set_enabled(enable: bool) -> Result<()> {
        if !enable {
            return restore(&None);
        }
        restore(&Some(entry(&autostart_name(), &launch_executable()?)?))
    }
}
#[cfg(target_os = "linux")]
pub(super) use native::{enabled, restore, set_enabled, snapshot, Snapshot};
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn login_item_quotes_paths_and_preserves_explicit_system_disable() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("My Apps/DSC 100% $v.AppImage");
        let login = entry("DSC", &path).unwrap();
        assert!(login.contains(r#"My Apps/DSC 100%% \\$v.AppImage" --background"#));
        assert_eq!(status(&login, "DSC"), Ok(true));
        for flag in ["Hidden=true", "X-GNOME-Autostart-enabled=false"] {
            assert_eq!(status(&format!("{login}{flag}\n"), "DSC"), Ok(false));
        }
        assert!(entry("DSC", Path::new("launch/current")).is_err());
        assert!(entry(
            "DSC",
            Path::new(&format!("{}\nExec=/other", path.display()))
        )
        .is_err());
    }
    #[test]
    fn known_legacy_entry_only() {
        let old = "[Desktop Entry]\nType=Application\nName=DSC\nComment=DSC startup script\nExec=/opt/DSC --background\nTerminal=false";
        assert_eq!(status(old, "DSC"), Ok(true));
        assert!(status(&old.replace("Comment=DSC", "Comment=Other"), "DSC").is_err());
        assert!(status(&old.replace(" --background", " --other"), "DSC").is_err());
        assert!(status(old, "DSC Test 7").is_err());
    }
}
