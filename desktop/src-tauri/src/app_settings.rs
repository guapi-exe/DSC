use crate::{model::Result, store};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::ManagerExt;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ApplicationPreferences {
    pub schema_version: u32,
    pub start_hidden: bool,
    pub close_to_tray: bool,
    pub autostart_enabled: bool,
    pub low_power_mode: bool,
    pub collection_enabled: bool,
    pub background_refresh_seconds: u64,
    pub updates: crate::desktop_update::Preferences,
}
impl Default for ApplicationPreferences {
    fn default() -> Self {
        Self {
            schema_version: 1,
            start_hidden: true,
            close_to_tray: true,
            autostart_enabled: false,
            low_power_mode: true,
            collection_enabled: true,
            background_refresh_seconds: 120,
            updates: Default::default(),
        }
    }
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationSettings {
    pub preferences: ApplicationPreferences,
    pub autostart_actual: bool,
    pub autostart_error: Option<String>,
    pub window_visible: bool,
    pub tray_available: bool,
}
#[cfg(windows)]
type Snapshot = crate::startup::StartupSnapshot;
#[cfg(not(windows))]
type Snapshot = bool;
fn startup_snapshot(_previous: bool) -> Result<Snapshot> {
    #[cfg(windows)]
    {
        crate::startup::snapshot()
    }
    #[cfg(not(windows))]
    {
        Ok(_previous)
    }
}
fn update_startup(_app: &AppHandle, enabled: bool) -> Result<()> {
    #[cfg(windows)]
    {
        crate::startup::set_enabled(enabled)
    }
    #[cfg(not(windows))]
    {
        let manager = _app.autolaunch();
        (if enabled {
            manager.enable()
        } else {
            manager.disable()
        })
        .map_err(|e| e.to_string())
    }
}
fn restore_startup(_app: &AppHandle, snapshot: &Snapshot) -> Result<()> {
    #[cfg(windows)]
    {
        crate::startup::restore(snapshot)
    }
    #[cfg(not(windows))]
    {
        update_startup(_app, *snapshot)
    }
}
pub struct SettingsManager {
    pub data_dir: PathBuf,
    preferences: Mutex<ApplicationPreferences>,
    startup_error: Mutex<Option<String>>,
}
pub fn namespace_hash(path: &Path) -> String {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    let canonical = crate::data_root::normalize(path, &std::env::current_dir().unwrap_or_default())
        .unwrap_or(absolute);
    // Resolve existing ancestors for the identity only. MCP paths must keep
    // their portable spelling when a new data directory has not been created.
    let canonical = canonical.ancestors().find_map(|ancestor| {
        let mut existing = std::fs::canonicalize(ancestor).ok()?;
        for part in canonical.strip_prefix(ancestor).ok()?.components() {
            existing.push(part.as_os_str());
        }
        Some(existing)
    }).unwrap_or(canonical);
    let key = canonical.to_string_lossy().to_string();
    #[cfg(windows)]
    let key = key
        .trim_start_matches(r"\\?\")
        .replace('/', r"\")
        .to_lowercase();
    format!("{:x}", Sha256::digest(key.as_bytes()))
}
pub fn autostart_name() -> String {
    crate::startup::names().1
}
fn validate(p: &ApplicationPreferences) -> Result<()> {
    if p.schema_version != 1 || !(30..=3600).contains(&p.background_refresh_seconds) {
        return Err("后台采集间隔必须为 30–3600 秒".into());
    }
    Ok(())
}
impl SettingsManager {
    pub fn open(dir: &Path) -> Result<Self> {
        let path = dir.join("application.json");
        let preferences = if path.exists() {
            serde_json::from_slice(&store::read_bounded(&path, 16384)?)
                .map_err(|_| "应用偏好配置损坏；原文件已保留".to_string())?
        } else {
            ApplicationPreferences::default()
        };
        validate(&preferences)?;
        Ok(Self {
            data_dir: dir.into(),
            preferences: Mutex::new(preferences),
            startup_error: Mutex::new(None),
        })
    }
    pub fn reconcile_startup(&self) -> Result<()> {
        let result = crate::startup::migrate_legacy().map(|_| ());
        if let Ok(mut error) = self.startup_error.lock() {
            *error = result.as_ref().err().cloned();
        }
        result
    }
    pub fn initialize_startup(&self, app: &AppHandle) {
        if self.reconcile_startup().is_err() {
            return;
        }
        // Windows uses the per-user NSIS hook, not an arbitrary launch of the binary.
        #[cfg(not(windows))]
        if !cfg!(debug_assertions)
            && crate::data_root::override_dir().is_none()
            && std::env::var_os("T113_DESK_TEST_MODE").is_none()
            && !self.data_dir.join("application.json").exists()
            && !self.data_dir.ends_with("user-data")
        {
            let mut prefs = self.preferences();
            prefs.autostart_enabled = true;
            if let Err(e) = self.save(app, prefs) {
                if let Ok(mut error) = self.startup_error.lock() {
                    *error = Some(e);
                }
            }
        }
        #[cfg(windows)]
        let _ = app;
    }
    pub fn preferences(&self) -> ApplicationPreferences {
        self.preferences
            .lock()
            .map(|p| p.clone())
            .unwrap_or_default()
    }
    pub fn status(&self, app: &AppHandle) -> ApplicationSettings {
        let actual = app.autolaunch().is_enabled();
        let mut preferences = self.preferences();
        // Reflect actual OS state even after a user changes login items outside DSC.
        if let Ok(enabled) = actual.as_ref() {
            preferences.autostart_enabled = *enabled;
        }
        ApplicationSettings {
            preferences,
            autostart_actual: actual.as_ref().copied().unwrap_or(false),
            autostart_error: actual
                .err()
                .map(|e| e.to_string())
                .or_else(|| self.startup_error.lock().ok().and_then(|v| v.clone())),
            window_visible: app
                .get_webview_window("main")
                .is_some_and(|w| w.is_visible().unwrap_or(false)),
            tray_available: app.tray_by_id("main-tray").is_some(),
        }
    }
    pub fn save(
        &self,
        app: &AppHandle,
        next: ApplicationPreferences,
    ) -> Result<ApplicationSettings> {
        validate(&next)?;
        if next.autostart_enabled {
            self.reconcile_startup()?;
        }
        let mut guard = self
            .preferences
            .lock()
            .map_err(|_| "应用偏好状态忙".to_string())?;
        let previous = app
            .autolaunch()
            .is_enabled()
            .map_err(|e| format!("无法读取开机启动状态：{e}"))?;
        let startup_backup = if previous != next.autostart_enabled {
            self.reconcile_startup()?;
            Some(startup_snapshot(previous)?)
        } else {
            None
        };
        if previous != next.autostart_enabled {
            update_startup(app, next.autostart_enabled)?;
            let verified = app.autolaunch().is_enabled().map_err(|e| e.to_string());
            if verified.as_ref().ok() != Some(&next.autostart_enabled) {
                let rollback = restore_startup(
                    app,
                    startup_backup
                        .as_ref()
                        .expect("changed startup has snapshot"),
                );
                let cause = verified
                    .err()
                    .unwrap_or_else(|| "系统未接受该启动设置".into());
                return Err(match rollback {
                    Ok(()) => cause,
                    Err(e) => format!("{cause}；启动项回滚失败：{e}"),
                });
            }
        }
        let write_result = store::atomic_json(&self.data_dir.join("application.json"), &next);
        if let Err(error) = write_result {
            let rollback = match startup_backup.as_ref() {
                Some(snapshot) => restore_startup(app, snapshot),
                None => Ok(()),
            };
            return Err(match rollback {
                Ok(()) => error,
                Err(e) => format!("{error}；开机启动回滚失败：{e}"),
            });
        }
        *guard = next;
        drop(guard);
        Ok(self.status(app))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn namespace_is_stable_before_and_after_directory_creation() {
        let dir = tempfile::tempdir().unwrap();
        let unresolved = dir.path().join("unused/../selected");
        let before = namespace_hash(&unresolved);
        std::fs::create_dir_all(dir.path().join("selected")).unwrap();
        assert_eq!(before, namespace_hash(&dir.path().join("selected")));
    }
    #[test]
    fn defaults_are_hidden_without_autostart() {
        let dir = tempfile::tempdir().unwrap();
        let manager = SettingsManager::open(dir.path()).unwrap();
        let p = manager.preferences();
        assert!(p.start_hidden && p.close_to_tray && p.low_power_mode);
        assert!(!p.autostart_enabled);
        assert!(!dir.path().join("application.json").exists());
    }
    #[test]
    fn invalid_preferences_preserve_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("application.json");
        std::fs::write(&path, b"{\"backgroundRefreshSeconds\":5}").unwrap();
        assert!(SettingsManager::open(dir.path()).is_err());
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"{\"backgroundRefreshSeconds\":5}"
        );
    }
}
