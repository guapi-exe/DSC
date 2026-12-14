//! Narrow migration of the owned legacy startup entry. Never enumerate or delete unrelated entries.
use crate::model::Result;
use std::path::Path;

pub fn names() -> (String, String) {
    match crate::data_root::override_dir() {
        Some(path) => {
            let hash = crate::app_settings::namespace_hash(&path);
            (format!("T113 Desk Test {hash}"), format!("DSC Test {hash}"))
        }
        None => ("T113 Desk".into(), "DSC".into()),
    }
}
fn command_path(command: &str) -> Option<std::path::PathBuf> {
    let command = command.trim();
    let (path, args) = if let Some(rest) = command.strip_prefix('"') {
        let end = rest.find('"')?;
        (&rest[..end], rest[end + 1..].trim())
    } else {
        let path = command.strip_suffix(" --background")?;
        (path.trim(), "--background")
    };
    if args != "--background"
        || !path.to_ascii_lowercase().ends_with(".exe")
        || path.contains(['\r', '\n', '\0'])
        || path.starts_with("\\\\")
        || !Path::new(path).is_absolute()
    {
        return None;
    }
    Some(path.into())
}
fn same_path(a: &Path, b: &Path) -> bool {
    crate::app_settings::namespace_hash(a) == crate::app_settings::namespace_hash(b)
}

#[cfg(windows)]
fn product_name(path: &Path) -> Option<String> {
    use std::{ffi::c_void, os::windows::ffi::OsStrExt};
    #[link(name = "version")]
    extern "system" {
        fn GetFileVersionInfoSizeW(name: *const u16, handle: *mut u32) -> u32;
        fn GetFileVersionInfoW(name: *const u16, handle: u32, len: u32, data: *mut c_void) -> i32;
        fn VerQueryValueW(
            data: *const c_void,
            block: *const u16,
            value: *mut *mut c_void,
            len: *mut u32,
        ) -> i32;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let size = GetFileVersionInfoSizeW(wide.as_ptr(), std::ptr::null_mut());
        if size == 0 || size > 1024 * 1024 {
            return None;
        }
        let mut bytes = vec![0u32; (size as usize + 3) / 4];
        let base = bytes.as_mut_ptr() as *mut c_void;
        if GetFileVersionInfoW(wide.as_ptr(), 0, size, base) == 0 {
            return None;
        }
        let key: Vec<u16> = "\\VarFileInfo\\Translation"
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let mut ptr = std::ptr::null_mut();
        let mut length = 0;
        if VerQueryValueW(base, key.as_ptr(), &mut ptr, &mut length) == 0
            || ptr.is_null()
            || length < 4
        {
            return None;
        }
        let mut languages = Vec::new();
        for i in 0..(length as usize / 4).min(8) {
            languages.push((
                (ptr as *const u16).add(i * 2).read_unaligned(),
                (ptr as *const u16).add(i * 2 + 1).read_unaligned(),
            ));
        }
        for (language, codepage) in languages {
            let key: Vec<u16> =
                format!("\\StringFileInfo\\{language:04x}{codepage:04x}\\ProductName")
                    .encode_utf16()
                    .chain(Some(0))
                    .collect();
            if VerQueryValueW(base, key.as_ptr(), &mut ptr, &mut length) != 0
                && !ptr.is_null()
                && length > 0
                && length < 256
            {
                let values: Vec<u16> = (0..length as usize)
                    .map(|i| (ptr as *const u16).add(i).read_unaligned())
                    .take_while(|v| *v != 0)
                    .collect();
                return Some(String::from_utf16_lossy(&values));
            }
        }
    }
    None
}
#[cfg(not(windows))]
fn product_name(_path: &Path) -> Option<String> {
    None
}
fn owned(command: &str, current: &Path) -> bool {
    let Some(path) = command_path(command) else {
        return false;
    };
    if same_path(&path, current) {
        return true;
    }
    let filename = path
        .file_name()
        .map(|v| v.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !["t113-desk.exe", "dsc.exe"].contains(&filename.as_str()) {
        return false;
    }
    matches!(
        product_name(&path).as_deref(),
        Some("T113 Desk") | Some("DSC")
    )
}
trait Entries {
    fn get(&self, name: &str) -> Result<Option<String>>;
    fn set(&self, name: &str, value: &str) -> Result<()>;
    fn remove(&self, name: &str) -> Result<()>;
}
fn migrate(
    entries: &impl Entries,
    old: &str,
    new: &str,
    current: &Path,
    verify: impl Fn(&str, &Path) -> bool,
) -> Result<bool> {
    let Some(legacy) = entries.get(old)? else {
        return Ok(false);
    };
    if !verify(&legacy, current) {
        return Err(
            "发现旧启动项，但无法确认其可执行文件属于 DSC/T113 Desk；已保留原项，未新增启动项"
                .into(),
        );
    }
    let previous = entries.get(new)?;
    if previous.as_ref().is_some_and(|v| !verify(v, current)) {
        return Err("DSC 启动项指向无法确认的程序；未覆盖该项或删除旧项".into());
    }
    let desired = format!("\"{}\" --background", current.display());
    if entries.get(new)? != previous {
        return Err("启动项在迁移期间已变化，未覆盖".into());
    }
    entries.set(new, &desired)?;
    let removal = if entries.get(old)?.as_deref() == Some(legacy.as_str()) {
        entries.remove(old)
    } else {
        Err("旧启动项在迁移期间已变化，未删除".into())
    };
    if let Err(error) = removal {
        let rollback = match previous {
            Some(ref value) => entries.set(new, value),
            None => entries.remove(new),
        };
        return Err(match rollback {
            Ok(()) => error,
            Err(e) => format!("{error}；启动项回滚失败：{e}"),
        });
    }
    if entries.get(old)?.is_some() || entries.get(new)?.as_deref() != Some(desired.as_str()) {
        return Err("启动项迁移核对失败，请检查 DSC 应用设置".into());
    }
    Ok(true)
}
#[cfg(windows)]
struct RunEntries(winreg::RegKey);
#[cfg(windows)]
impl Entries for RunEntries {
    fn get(&self, name: &str) -> Result<Option<String>> {
        match self.0.get_value(name) {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("读取启动项失败：{e}")),
        }
    }
    fn set(&self, name: &str, value: &str) -> Result<()> {
        self.0
            .set_value(name, &value)
            .map_err(|e| format!("更新启动项失败：{e}"))
    }
    fn remove(&self, name: &str) -> Result<()> {
        match self.0.delete_value(name) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("删除旧启动项失败：{e}")),
        }
    }
}
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
#[cfg(windows)]
fn machine_entry_guard(old: &str, new: &str) -> Result<()> {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
    match RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(RUN_KEY) {
        Ok(k) => {
            let entries = RunEntries(k);
            if entries.get(old)?.is_some() || entries.get(new)?.is_some() {
                return Err("存在系统级 DSC/T113 Desk 启动项；请先在 Windows 启动设置中核对，DSC 不会新增重复的用户启动项或修改系统项".into());
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("无法核对系统启动项：{e}")),
    }
    Ok(())
}
#[cfg(windows)]
fn approval(name: &str) -> Result<Option<winreg::RegValue<'static>>> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let k = match RegKey::predef(HKEY_CURRENT_USER).open_subkey(APPROVED_KEY) {
        Ok(k) => k,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    match k.get_raw_value(name) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
#[cfg(windows)]
fn restore_approval(name: &str, value: Option<&winreg::RegValue<'_>>) -> Result<()> {
    use winreg::{
        enums::{HKEY_CURRENT_USER, KEY_SET_VALUE},
        RegKey,
    };
    if let Some(value) = value {
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(APPROVED_KEY)
            .map_err(|e| e.to_string())?;
        return k.set_raw_value(name, value).map_err(|e| e.to_string());
    }
    match RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(APPROVED_KEY, KEY_SET_VALUE) {
        Ok(k) => match k.delete_value(name) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}
pub fn migrate_legacy() -> Result<bool> {
    #[cfg(windows)]
    {
        use winreg::{
            enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE},
            RegKey,
        };
        let (old, new) = names();
        machine_entry_guard(&old, &new)?;
        let read = match RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN_KEY) {
            Ok(k) => RunEntries(k),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.to_string()),
        };
        let current = std::env::current_exe().map_err(|e| e.to_string())?;
        let new_value = read.get(&new)?;
        if new_value
            .as_ref()
            .is_some_and(|value| !owned(value, &current))
        {
            return Err("DSC 启动项指向无法确认的程序，已保留且不会覆盖或删除".into());
        }
        let legacy = read.get(&old)?;
        if legacy.as_ref().is_some_and(|value| !owned(value, &current)) {
            return Err("旧 T113 Desk 启动项路径无法确认，已保留；请在应用设置中核对".into());
        }
        if legacy.is_none() {
            let desired = format!("\"{}\" --background", current.display());
            if new_value.as_ref().is_some_and(|value| *value != desired) {
                let entries = RunEntries(
                    RegKey::predef(HKEY_CURRENT_USER)
                        .open_subkey_with_flags(RUN_KEY, KEY_READ | KEY_SET_VALUE)
                        .map_err(|e| e.to_string())?,
                );
                entries.set(&new, &desired)?;
                return Ok(true);
            }
            return Ok(false);
        }
        let entries = RunEntries(
            RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey_with_flags(RUN_KEY, KEY_READ | KEY_SET_VALUE)
                .map_err(|e| e.to_string())?,
        );
        let old_approval = approval(&old)?;
        let previous_approval = approval(&new)?;
        // Carry Task Manager's opaque disabled/enabled state before the new Run entry exists.
        if new_value.is_none() {
            restore_approval(&new, old_approval.as_ref())?;
        }
        match migrate(&entries, &old, &new, &current, owned) {
            Ok(v) => {
                restore_approval(&old, None)?;
                Ok(v)
            }
            Err(e) => {
                if new_value.is_none() {
                    restore_approval(&new, previous_approval.as_ref())
                        .map_err(|r| format!("{e}；启动批准状态回滚失败：{r}"))?;
                }
                Err(e)
            }
        }
    }
    #[cfg(not(windows))]
    {
        Ok(false)
    }
}
#[cfg(windows)]
pub struct StartupSnapshot {
    run: Option<String>,
    approved: Option<winreg::RegValue<'static>>,
}

#[cfg(windows)]
pub fn snapshot() -> Result<StartupSnapshot> {
    #[cfg(windows)]
    {
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};
        let (old, new) = names();
        machine_entry_guard(&old, &new)?;
        let run = match RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN_KEY) {
            Ok(k) => RunEntries(k).get(&new)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.to_string()),
        };
        Ok(StartupSnapshot {
            run,
            approved: approval(&new)?,
        })
    }
}
#[cfg(windows)]
pub fn restore(snapshot: &StartupSnapshot) -> Result<()> {
    #[cfg(windows)]
    {
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};
        let (_, name) = names();
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(RUN_KEY)
            .map_err(|e| e.to_string())?;
        let entries = RunEntries(k);
        match snapshot.run.as_ref() {
            Some(v) => entries.set(&name, v)?,
            None => entries.remove(&name)?,
        };
        restore_approval(&name, snapshot.approved.as_ref())
    }
}
#[cfg(windows)]
pub fn set_enabled(enabled: bool) -> Result<()> {
    #[cfg(windows)]
    {
        use winreg::{
            enums::{HKEY_CURRENT_USER, REG_BINARY},
            RegKey,
        };
        migrate_legacy()?;
        let (_, name) = names();
        let before = snapshot()?;
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(RUN_KEY)
            .map_err(|e| e.to_string())?;
        let entries = RunEntries(k);
        let result = if enabled {
            let current = std::env::current_exe().map_err(|e| e.to_string())?;
            entries
                .set(&name, &format!("\"{}\" --background", current.display()))
                .and_then(|_| {
                    restore_approval(
                        &name,
                        Some(&winreg::RegValue {
                            bytes: vec![2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0].into(),
                            vtype: REG_BINARY,
                        }),
                    )
                })
        } else {
            entries
                .remove(&name)
                .and_then(|_| restore_approval(&name, None))
        };
        if let Err(e) = result {
            restore(&before).map_err(|r| format!("{e}；启动项回滚失败：{r}"))?;
            return Err(e);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::HashMap};
    #[derive(Default)]
    struct Memory {
        values: RefCell<HashMap<String, String>>,
        fail_remove: bool,
    }
    impl Entries for Memory {
        fn get(&self, n: &str) -> Result<Option<String>> {
            Ok(self.values.borrow().get(n).cloned())
        }
        fn set(&self, n: &str, v: &str) -> Result<()> {
            self.values.borrow_mut().insert(n.into(), v.into());
            Ok(())
        }
        fn remove(&self, n: &str) -> Result<()> {
            if self.fail_remove && n == "old" {
                return Err("fixture failure".into());
            }
            self.values.borrow_mut().remove(n);
            Ok(())
        }
    }
    #[test]
    fn owned_migration_has_only_one_entry_and_preserves_unrelated() {
        let s = Memory::default();
        s.set("old", "owned legacy").unwrap();
        s.set("unrelated", "keep bytes").unwrap();
        assert!(migrate(&s, "old", "new", Path::new("D:/DSC/dsc.exe"), |_, _| true).unwrap());
        assert!(s.get("old").unwrap().is_none());
        assert_eq!(
            s.get("new").unwrap().unwrap(),
            "\"D:/DSC/dsc.exe\" --background"
        );
        assert_eq!(s.get("unrelated").unwrap().unwrap(), "keep bytes");
    }
    #[test]
    fn unknown_legacy_never_creates_new() {
        let s = Memory::default();
        s.set("old", "unknown").unwrap();
        assert!(migrate(&s, "old", "new", Path::new("D:/DSC/dsc.exe"), |_, _| false).is_err());
        assert!(s.get("new").unwrap().is_none());
        assert_eq!(s.get("old").unwrap().as_deref(), Some("unknown"));
    }
    #[test]
    fn failed_delete_rolls_back_new_value() {
        let s = Memory {
            fail_remove: true,
            ..Default::default()
        };
        s.set("old", "owned").unwrap();
        assert!(migrate(&s, "old", "new", Path::new("D:/DSC/dsc.exe"), |_, _| true).is_err());
        assert!(s.get("new").unwrap().is_none());
        assert!(s.get("old").unwrap().is_some());
    }
    #[cfg(windows)]
    #[test]
    fn extra_arguments_and_network_paths_are_not_migrated() {
        assert!(command_path("\"D:/old/t113-desk.exe\" --background").is_some());
        assert!(command_path("\"D:/old/t113-desk.exe\" --background --other").is_none());
        assert!(command_path("\"\\\\server\\share\\t113-desk.exe\" --background").is_none());
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "Writes only disposable test-namespaced Windows Run entries; run explicitly"]
    fn isolated_windows_registry_migration() {
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};
        let d = tempfile::tempdir().unwrap();
        let olddir = d.path().join("old install");
        let newdir = d.path().join("new install");
        std::fs::create_dir_all(&olddir).unwrap();
        std::fs::create_dir_all(&newdir).unwrap();
        let oldexe = olddir.join("t113-desk.exe");
        let newexe = newdir.join("dsc.exe");
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../dist/T113-Desk-0.3.1-windows-x64/t113-desk.exe");
        std::fs::copy(fixture, &oldexe).unwrap();
        std::fs::copy(&oldexe, &newexe).unwrap();
        assert_eq!(product_name(&oldexe).as_deref(), Some("T113 Desk"));
        let hash = crate::app_settings::namespace_hash(d.path());
        let old = format!("T113 Desk Test {hash}");
        let new = format!("DSC Test {hash}");
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
            .unwrap();
        let entries = RunEntries(key);
        struct Cleanup<'a>(&'a RunEntries, String, String);
        impl Drop for Cleanup<'_> {
            fn drop(&mut self) {
                let _ = self.0.remove(&self.1);
                let _ = self.0.remove(&self.2);
            }
        }
        assert!(entries.get(&old).unwrap().is_none() && entries.get(&new).unwrap().is_none());
        let _cleanup = Cleanup(&entries, old.clone(), new.clone());
        entries
            .set(&old, &format!("\"{}\" --background", oldexe.display()))
            .unwrap();
        assert!(migrate(&entries, &old, &new, &newexe, owned).unwrap());
        assert!(entries.get(&old).unwrap().is_none());
        entries.remove(&new).unwrap();
        entries
            .set(&old, "\"C:/not-owned/unrelated.exe\" --background")
            .unwrap();
        assert!(migrate(&entries, &old, &new, &newexe, owned).is_err());
        assert!(entries.get(&old).unwrap().is_some());
        assert!(entries.get(&new).unwrap().is_none());
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "Requires TEST_MODE and disposable DSC_DATA_DIR; writes only test-namespaced entries"]
    fn isolated_windows_disabled_state_migration() {
        use winreg::{
            enums::{HKEY_CURRENT_USER, REG_BINARY},
            RegKey,
        };
        assert_eq!(std::env::var("T113_DESK_TEST_MODE").as_deref(), Ok("1"));
        let dir = crate::data_root::override_dir().expect("explicit disposable data dir");
        std::fs::create_dir_all(&dir).unwrap();
        let (old, new) = names();
        assert!(old.starts_with("T113 Desk Test ") && new.starts_with("DSC Test "));
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(RUN_KEY)
            .unwrap();
        let entries = RunEntries(key);
        assert!(entries.get(&old).unwrap().is_none() && entries.get(&new).unwrap().is_none());
        struct Cleanup<'a>(&'a RunEntries, String, String);
        impl Drop for Cleanup<'_> {
            fn drop(&mut self) {
                let _ = self.0.remove(&self.1);
                let _ = self.0.remove(&self.2);
                let _ = restore_approval(&self.1, None);
                let _ = restore_approval(&self.2, None);
            }
        }
        let _cleanup = Cleanup(&entries, old.clone(), new.clone());
        let oldexe = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../dist/T113-Desk-0.3.1-windows-x64/t113-desk.exe")
            .canonicalize()
            .unwrap();
        let oldpath = oldexe
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_string();
        entries
            .set(&old, &format!("{oldpath} --background"))
            .unwrap();
        let disabled = winreg::RegValue {
            bytes: vec![3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8].into(),
            vtype: REG_BINARY,
        };
        restore_approval(&old, Some(&disabled)).unwrap();
        assert!(migrate_legacy().unwrap());
        assert!(entries.get(&old).unwrap().is_none());
        assert_eq!(approval(&new).unwrap().unwrap().bytes, disabled.bytes);
        assert!(approval(&old).unwrap().is_none());
        let snapshot = snapshot().unwrap();
        set_enabled(true).unwrap();
        assert_eq!(approval(&new).unwrap().unwrap().bytes[0], 2);
        restore(&snapshot).unwrap();
        assert_eq!(approval(&new).unwrap().unwrap().bytes, disabled.bytes);
        set_enabled(false).unwrap();
        assert!(entries.get(&new).unwrap().is_none());
        assert!(approval(&new).unwrap().is_none());
    }
}
