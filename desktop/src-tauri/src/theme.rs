use crate::{model::Result, store};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};
use tauri::{AppHandle, Emitter, Manager, Theme, WebviewWindow};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AppearanceMode {
    #[default]
    System,
    Light,
    Dark,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AppearanceInput {
    pub theme: AppearanceMode,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SavedAppearance {
    schema_version: u32,
    theme: AppearanceMode,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceState {
    pub theme: AppearanceMode,
    pub resolved_theme: AppearanceMode,
    pub error: Option<String>,
}
pub struct ThemeManager {
    file: PathBuf,
    state: Mutex<AppearanceState>,
    save_gate: Mutex<()>,
    pub ready: AtomicBool,
    pub show_requested: AtomicBool,
}
impl ThemeManager {
    pub fn open(dir: &Path) -> Self {
        let file = dir.join("appearance.json");
        let read = if file.exists() {
            store::read_bounded(&file, 4096)
                .and_then(|b| {
                    serde_json::from_slice::<SavedAppearance>(&b)
                        .map_err(|_| "外观文件无效；已保留原文件并暂时跟随系统".into())
                })
                .and_then(|v| {
                    if v.schema_version == 1 {
                        Ok(v.theme)
                    } else {
                        Err("外观文件版本不支持；已保留原文件并暂时跟随系统".into())
                    }
                })
        } else {
            Ok(AppearanceMode::System)
        };
        let (theme, error) = match read {
            Ok(v) => (v, None),
            Err(e) => (AppearanceMode::System, Some(e)),
        };
        Self {
            file,
            state: Mutex::new(AppearanceState {
                theme,
                resolved_theme: if theme == AppearanceMode::Dark {
                    AppearanceMode::Dark
                } else {
                    AppearanceMode::Light
                },
                error,
            }),
            save_gate: Mutex::new(()),
            ready: AtomicBool::new(false),
            show_requested: AtomicBool::new(false),
        }
    }
    pub fn view(&self) -> Result<AppearanceState> {
        self.state
            .lock()
            .map(|s| s.clone())
            .map_err(|_| "外观状态忙".into())
    }
    pub fn native_theme(&self) -> Result<Option<Theme>> {
        Ok(match self.view()?.theme {
            AppearanceMode::System => None,
            AppearanceMode::Light => Some(Theme::Light),
            AppearanceMode::Dark => Some(Theme::Dark),
        })
    }
    pub fn refresh(&self, app: &AppHandle) -> Result<AppearanceState> {
        let mut state = self.state.lock().map_err(|_| "外观状态忙")?;
        state.resolved_theme = match state.theme {
            AppearanceMode::System => app
                .get_webview_window("main")
                .and_then(|w| w.theme().ok())
                .map(from_native)
                .unwrap_or(state.resolved_theme),
            explicit => explicit,
        };
        Ok(state.clone())
    }
    pub fn apply(&self, app: &AppHandle) -> Result<AppearanceState> {
        if let Some(window) = app.get_webview_window("main") {
            window
                .set_theme(self.native_theme()?)
                .map_err(|e| e.to_string())?;
        }
        let state = self.refresh(app)?;
        if let Some(window) = app.get_webview_window("main") {
            window
                .set_background_color(Some(background(state.resolved_theme)))
                .map_err(|e| e.to_string())?;
        }
        app.emit_to("main", "appearance-changed", &state)
            .map_err(|e| e.to_string())?;
        Ok(state)
    }
    pub fn save(&self, app: &AppHandle, input: AppearanceInput) -> Result<AppearanceState> {
        let _save = self.save_gate.lock().map_err(|_| "外观保存忙")?;
        let old = self.view()?;
        store::atomic_json(
            &self.file,
            &SavedAppearance {
                schema_version: 1,
                theme: input.theme,
            },
        )?;
        {
            let mut state = self.state.lock().map_err(|_| "外观状态忙")?;
            state.theme = input.theme;
            state.error = None;
        }
        match self.apply(app) {
            Ok(v) => Ok(v),
            Err(error) => {
                let rollback = store::atomic_json(
                    &self.file,
                    &SavedAppearance {
                        schema_version: 1,
                        theme: old.theme,
                    },
                );
                if let Ok(mut state) = self.state.lock() {
                    *state = old;
                }
                let _ = self.apply(app);
                Err(match rollback {
                    Ok(()) => error,
                    Err(e) => format!("{error}；外观文件回滚失败：{e}"),
                })
            }
        }
    }
    pub fn system_changed(&self, app: &AppHandle, theme: Theme) {
        let state = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            if state.theme != AppearanceMode::System {
                return;
            }
            state.resolved_theme = from_native(theme);
            state.clone()
        };
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.set_background_color(Some(background(state.resolved_theme)));
        }
        let _ = app.emit_to("main", "appearance-changed", state);
    }
    pub fn initialization_script(&self) -> Result<String> {
        let preference = serde_json::to_string(&self.view()?.theme).map_err(|e| e.to_string())?;
        Ok(format!(
            r#"(()=>{{const theme={preference};const resolvedTheme=theme==='system'?(matchMedia('(prefers-color-scheme: dark)').matches?'dark':'light'):theme;window.__DSC_APPEARANCE__={{theme,resolvedTheme}};const apply=()=>{{if(!document.documentElement)return false;document.documentElement.dataset.theme=resolvedTheme;document.documentElement.style.colorScheme=resolvedTheme;return true;}};if(!apply()){{const watch=new MutationObserver(()=>{{if(apply())watch.disconnect();}});watch.observe(document,{{childList:true,subtree:true}});}}}})();"#
        ))
    }
}
pub fn background(mode: AppearanceMode) -> tauri::webview::Color {
    if mode == AppearanceMode::Dark {
        tauri::webview::Color(34, 35, 32, 255)
    } else {
        tauri::webview::Color(248, 247, 243, 255)
    }
}
fn from_native(theme: Theme) -> AppearanceMode {
    if theme == Theme::Dark {
        AppearanceMode::Dark
    } else {
        AppearanceMode::Light
    }
}
pub fn reveal(app: &AppHandle) -> Result<()> {
    let manager = app.state::<ThemeManager>();
    manager.apply(app)?;
    if let Some(window) = app.get_webview_window("main") {
        window.show().map_err(|e| e.to_string())?;
        let _ = window.unminimize();
        let _ = window.set_focus();
        let _ = app.emit_to("main", "t113-visibility", true);
    }
    Ok(())
}
#[tauri::command]
pub async fn get_appearance(
    app: AppHandle,
    manager: tauri::State<'_, ThemeManager>,
) -> Result<AppearanceState> {
    manager.refresh(&app)
}
#[tauri::command]
pub async fn save_appearance(
    app: AppHandle,
    manager: tauri::State<'_, ThemeManager>,
    appearance: AppearanceInput,
) -> Result<AppearanceState> {
    manager.save(&app, appearance)
}
#[tauri::command]
pub async fn appearance_ready(
    app: AppHandle,
    window: WebviewWindow,
    manager: tauri::State<'_, ThemeManager>,
) -> Result<AppearanceState> {
    if window.label() != "main" {
        return Err("仅主窗口可完成外观初始化".into());
    }
    let was_ready = manager.ready.swap(true, Ordering::SeqCst);
    if !was_ready && manager.show_requested.load(Ordering::SeqCst) {
        reveal(&app)?;
    }
    manager.refresh(&app)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_and_legacy_preferences_stay_separate() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("application.json"), "legacy bytes").unwrap();
        let m = ThemeManager::open(d.path());
        assert_eq!(m.view().unwrap().theme, AppearanceMode::System);
        assert!(!m.file.exists());
        assert_eq!(
            std::fs::read(d.path().join("application.json")).unwrap(),
            b"legacy bytes"
        );
    }
    #[test]
    fn corrupt_appearance_is_preserved_and_falls_back() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("appearance.json");
        std::fs::write(&p, "broken").unwrap();
        let m = ThemeManager::open(d.path());
        assert_eq!(m.view().unwrap().theme, AppearanceMode::System);
        assert!(m.view().unwrap().error.is_some());
        assert_eq!(std::fs::read(p).unwrap(), b"broken");
    }
    #[test]
    fn input_is_enum_only() {
        assert!(serde_json::from_str::<AppearanceInput>(r#"{"theme":"dark"}"#).is_ok());
        assert!(serde_json::from_str::<AppearanceInput>(r#"{"theme":"<script>"}"#).is_err());
        assert!(serde_json::from_str::<AppearanceInput>(
            r#"{"theme":"dark","autostartEnabled":true}"#
        )
        .is_err());
    }
    #[test]
    fn explicit_preference_survives_reopen_and_bootstrap_is_data_only() {
        let d = tempfile::tempdir().unwrap();
        store::atomic_json(
            &d.path().join("appearance.json"),
            &SavedAppearance {
                schema_version: 1,
                theme: AppearanceMode::Dark,
            },
        )
        .unwrap();
        let m = ThemeManager::open(d.path());
        assert_eq!(m.view().unwrap().theme, AppearanceMode::Dark);
        let js = m.initialization_script().unwrap();
        assert!(js.contains("__DSC_APPEARANCE__"));
        assert!(js.contains("const theme=\"dark\""));
        assert!(!js.contains("autostart"));
    }
}
