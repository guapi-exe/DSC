//! Only the signed, native updater can install a desktop release. Builds without
//! a public key offer the upstream releases page instead of executing a download.
use crate::model::Result;
use serde::Serialize;
use std::{process::Command, time::Duration};
use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt;

const RELEASES: &str = "https://github.com/guapi-exe/DSC/releases";
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopUpdate {
    current: String,
    version: Option<String>,
    can_install: bool,
}
pub(crate) fn has_signing_key(config: &tauri::Config) -> bool {
    let key = config
        .plugins
        .0
        .get("updater")
        .and_then(|v| v.get("pubkey"))
        .and_then(|v| v.as_str());
    key.is_some_and(|k| !k.trim().is_empty())
}
fn configured(app: &AppHandle) -> bool {
    has_signing_key(app.config())
        && (!cfg!(target_os = "linux") || std::env::var_os("APPIMAGE").is_some())
}
async fn candidate(app: &AppHandle) -> Result<Option<tauri_plugin_updater::Update>> {
    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(90))
        .build()
        .map_err(|_| "更新配置不可用".to_string())?;
    let update = updater
        .check()
        .await
        .map_err(|_| "无法读取正式版更新清单，请稍后重试或查看发布页".to_string())?;
    if let Some(item) = &update {
        if !item
            .download_url
            .as_str()
            .starts_with("https://github.com/guapi-exe/DSC/releases/download/v")
            || item.signature.is_empty()
        {
            return Err("更新地址或签名不符合发布配置".into());
        }
    }
    Ok(update)
}
#[tauri::command]
pub async fn check_desktop_update(app: AppHandle) -> Result<DesktopUpdate> {
    let can_install = configured(&app);
    let current = app.package_info().version.to_string();
    let version = if can_install {
        candidate(&app).await?.map(|item| item.version)
    } else {
        None
    };
    Ok(DesktopUpdate {
        current,
        version,
        can_install,
    })
}
#[tauri::command]
pub async fn install_desktop_update(app: AppHandle, version: String) -> Result<()> {
    if !configured(&app) {
        return Err("此安装方式请使用发布页更新".into());
    }
    let update = candidate(&app)
        .await?
        .filter(|u| u.version == version)
        .ok_or("可用版本发生变化，请重新检查")?;
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|_| "更新下载、签名校验或安装未完成".to_string())?;
    app.request_restart();
    Ok(())
}
#[tauri::command]
pub fn open_desktop_releases() -> Result<()> {
    #[cfg(windows)]
    let mut cmd = Command::new("explorer.exe");
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("open");
    #[cfg(target_os = "linux")]
    let mut cmd = Command::new("xdg-open");
    cmd.arg(RELEASES)
        .spawn()
        .map(|_| ())
        .map_err(|_| "无法打开 GitHub 发布页".into())
}
