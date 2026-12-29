//! The tray can run without a webview. Keep discovery, staging and trust decisions here.
mod source;
use crate::{app_settings::SettingsManager, model::Result, store};
use serde::{Deserialize, Serialize};
use source::{Package, Platform, RELEASES};
use std::{path::PathBuf, process::Command, sync::Mutex, time::Duration};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::UpdaterExt;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Route {
    #[default]
    Auto,
    Accelerated,
    Direct,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Preferences {
    pub enabled: bool,
    pub download: bool,
    pub preview: bool,
    pub route: Route,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: true,
            download: true,
            preview: !env!("CARGO_PKG_VERSION_PRE").is_empty(),
            route: Route::Auto,
        }
    }
}
#[derive(Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    current: String,
    full: bool,
    version: Option<String>,
    checked_at: Option<i64>,
    phase: &'static str,
    received: u64,
    total: u64,
    via: Option<String>,
    ready: bool,
    can_install: bool,
    error: Option<String>,
}
#[derive(Clone)]
struct Staged {
    package: Package,
    hash: String,
    path: PathBuf,
    signature: Option<String>,
}
#[derive(Default)]
struct Inner {
    status: Status,
    staged: Option<Staged>,
}
#[derive(Default)]
struct Service {
    inner: Mutex<Inner>,
    gate: tokio::sync::Mutex<()>,
    wake: tokio::sync::Notify,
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

fn platform(app: &AppHandle) -> Platform {
    let full = cfg!(windows)
        && app
            .path()
            .resource_dir()
            .is_ok_and(|d| d.join("streaming/DSC-streaming.exe").is_file());
    Platform::current(
        full,
        has_signing_key(app.config())
            && !std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join(".dsc-portable").exists()))
                .unwrap_or(false),
    )
}
fn prefs(app: &AppHandle) -> Preferences {
    app.state::<SettingsManager>().preferences().updates
}
fn modify(app: &AppHandle, f: impl FnOnce(&mut Inner)) -> Status {
    let svc = app.state::<Service>();
    let status = {
        let mut m = svc.inner.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut m);
        m.status.clone()
    };
    let _ = app.emit("desktop-update", &status);
    status
}
#[tauri::command]
pub fn desktop_update_status(app: AppHandle) -> Status {
    app.state::<Service>()
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .status
        .clone()
}
fn signed_update(
    app: &AppHandle,
    pkg: &Package,
    sig: &str,
) -> Result<tauri_plugin_updater::Update> {
    if !pkg.signed || !platform(app).can_sign {
        return Err("此版本需手动安装".into());
    }
    let meta = serde_json::json!({"version":pkg.version,"url":pkg.url(),"signature":sig});
    app.updater_builder()
        .build()
        .and_then(|u| u.restore_update(meta))
        .map_err(|_| "无法读取已签名的更新")?
        .filter(|u| u.version == pkg.version && u.download_url.as_str() == pkg.url())
        .ok_or_else(|| "目标版本不符合更新要求".into())
}
fn verify(
    app: &AppHandle,
    s: &Staged,
    bytes: &[u8],
) -> Result<Option<tauri_plugin_updater::Update>> {
    if !s.package.valid(bytes, &s.hash) {
        return Err("文件摘要不一致，请重新下载".into());
    }
    let Some(sig) = &s.signature else {
        return Ok(None);
    };
    let update = signed_update(app, &s.package, sig)?;
    update
        .verify(bytes)
        .map_err(|_| "更新签名或版本不匹配，已停止安装")?;
    Ok(Some(update))
}
async fn stage(app: &AppHandle, pkg: Package, p: Preferences) -> Result<Staged> {
    let hash = pkg.official_hash().await?;
    let signature = if pkg.signed {
        Some(pkg.signature(p.route).await?)
    } else {
        None
    };
    let folder = app.state::<SettingsManager>().data_dir.join("updates");
    std::fs::create_dir_all(&folder).map_err(|_| "无法创建更新目录")?;
    let s = Staged {
        path: folder.join(&pkg.file),
        package: pkg,
        hash,
        signature,
    };
    if let Ok(bytes) = store::read_bounded(&s.path, s.package.size as usize) {
        if verify(app, &s, &bytes).is_ok() {
            return Ok(s);
        }
    }
    let bytes = s
        .package
        .download(p.route, &s.hash, |received, via| {
            if prefs(app) != p {
                return false;
            }
            modify(app, |m| {
                m.status.received = received;
                m.status.via = Some(via.into());
            });
            true
        })
        .await?;
    if p != prefs(app) {
        return Err("更新选项已变化".into());
    }
    modify(app, |m| m.status.phase = "verifying");
    verify(app, &s, &bytes)?;
    store::atomic_bytes(&s.path, &bytes)?;
    Ok(s)
}
fn tooltip(app: &AppHandle, v: Option<&str>) {
    if let Some(tray) = app.tray_by_id("main-tray") {
        let text = v
            .map(|v| format!("DSC · 发现新版本 {v}"))
            .unwrap_or_else(|| "DSC · 后台运行".into());
        let _ = tray.set_tooltip(Some(text));
    }
}
async fn lookup(app: &AppHandle, p: Preferences, download: bool) -> Result<()> {
    let pkg = source::latest(&app.package_info().version, p, platform(app)).await?;
    if prefs(app) != p {
        return Ok(());
    }
    let previous = app
        .state::<Service>()
        .inner
        .lock()
        .map_err(|_| "更新状态不可用")?
        .staged
        .clone();
    let cached = previous.as_ref().is_some_and(|s| {
        Some(&s.package) == pkg.as_ref()
            && store::read_bounded(&s.path, s.package.size as usize)
                .is_ok_and(|b| verify(app, s, &b).is_ok())
    });
    if prefs(app) != p {
        return Ok(());
    }
    modify(app, |m| {
        m.status.checked_at = Some(chrono::Utc::now().timestamp_millis());
        m.status.version = pkg.as_ref().map(|x| x.version.clone());
        m.status.total = pkg.as_ref().map_or(0, |x| x.size);
        m.status.can_install = pkg.as_ref().is_some_and(|x| x.signed);
        m.status.received = 0;
        m.status.via = None;
        m.status.ready = cached;
        if !cached {
            m.staged = None;
        }
    });
    tooltip(app, pkg.as_ref().map(|x| x.version.as_str()));
    if let Some(pkg) = pkg.filter(|_| download && !cached) {
        modify(app, |m| m.status.phase = "downloading");
        let staged = stage(app, pkg, p).await?;
        if prefs(app) == p {
            modify(app, |m| {
                m.status.ready = true;
                m.status.received = m.status.total;
                m.staged = Some(staged);
            });
        }
    }
    Ok(())
}
async fn check(app: &AppHandle, manual: Option<bool>) -> Result<Status> {
    let svc = app.state::<Service>();
    let _guard = svc.gate.try_lock().map_err(|_| "已有更新任务正在运行")?;
    let p = prefs(app);
    if manual.is_none() && !p.enabled {
        return Ok(desktop_update_status(app.clone()));
    }
    modify(app, |m| {
        m.status.phase = "checking";
        m.status.error = None;
    });
    let result = lookup(app, p, manual.unwrap_or(p.download)).await;
    Ok(modify(app, |m| {
        m.status.phase = "idle";
        if p == prefs(app) {
            m.status.error = result.err();
        }
    }))
}
#[tauri::command]
pub async fn check_desktop_update(app: AppHandle, download: Option<bool>) -> Result<Status> {
    check(&app, Some(download.unwrap_or(false))).await
}
#[tauri::command]
pub async fn install_desktop_update(app: AppHandle, version: String) -> Result<()> {
    let svc = app.state::<Service>();
    let _guard = svc.gate.try_lock().map_err(|_| "请等待当前更新任务完成")?;
    let s = svc
        .inner
        .lock()
        .map_err(|_| "更新状态不可用")?
        .staged
        .clone()
        .filter(|s| s.package.version == version)
        .ok_or("可用版本发生变化，请重新检查")?;
    modify(&app, |m| {
        m.status.phase = "verifying";
        m.status.error = None;
    });
    let result = (|| {
        let file = store::open_regular(&s.path).map_err(|_| "无法读取更新文件")?;
        let bytes = store::read_bounded_file(&file, s.package.size as usize)?;
        match verify(&app, &s, &bytes)? {
            Some(update) => {
                modify(&app, |m| m.status.phase = "installing");
                update
                    .install(&bytes)
                    .map_err(|_| "更新安装未完成，请稍后重试")?;
                app.request_restart();
                Ok(())
            }
            None => {
                #[cfg(target_os = "linux")]
                if s.package.file.ends_with(".AppImage") {
                    enable_manual_appimage(&s.path, &file, &bytes)?;
                }
                open(s.path.parent().ok_or("无法获取下载目录")?.as_os_str())
            }
        }
    })();
    modify(&app, |m| {
        m.status.phase = "idle";
        if result.is_err() {
            m.status.ready = false;
            m.staged = None;
        }
    });
    result
}
// Unattended downloads remain private, non-executable files. Only on the
// user's explicit manual update action, after verification, enable owner
// execution on that exact file descriptor, never on an alias or replacement.
#[cfg(target_os = "linux")]
fn enable_manual_appimage(
    path: &std::path::Path,
    file: &std::fs::File,
    bytes: &[u8],
) -> Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let meta = file.metadata().map_err(|_| "无法读取更新文件属性")?;
    let entry = std::fs::symlink_metadata(path).map_err(|_| "无法确认更新文件路径")?;
    if !bytes.starts_with(b"\x7fELF")
        || !entry.is_file()
        || meta.nlink() != 1
        || (entry.dev(), entry.ino()) != (meta.dev(), meta.ino())
    {
        return Err("AppImage 文件类型或路径已变化，请重新下载".into());
    }
    file.set_permissions(std::fs::Permissions::from_mode(
        (meta.mode() & 0o600) | 0o100,
    ))
    .map_err(|_| "无法设置 AppImage 执行权限".into())
}
#[cfg(all(test, target_os = "linux"))]
#[test]
fn manual_appimage_enables_only_the_verified_private_file() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("DSC 更新.AppImage");
    let link = temp.path().join("alias");
    let bytes = b"\x7fELF synthetic test fixture";
    store::atomic_bytes(&path, bytes).unwrap();
    let file = store::open_regular(&path).unwrap();
    let mode = || file.metadata().unwrap().permissions().mode() & 0o777;
    assert_eq!(mode() & 0o111, 0);
    assert!(enable_manual_appimage(&path, &file, b"invalid").is_err());
    symlink(&path, &link).unwrap();
    assert!(enable_manual_appimage(&link, &file, bytes).is_err());
    std::fs::remove_file(&link).unwrap();
    std::fs::hard_link(&path, &link).unwrap();
    assert!(enable_manual_appimage(&path, &file, bytes).is_err());
    std::fs::remove_file(&link).unwrap();
    assert_eq!(mode() & 0o111, 0);
    enable_manual_appimage(&path, &file, bytes).unwrap();
    assert_eq!(mode() & 0o177, 0o100);
    store::atomic_bytes(&path, b"different file").unwrap();
    assert!(enable_manual_appimage(&path, &file, bytes).is_err());
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o111,
        0
    );
}
#[tauri::command]
pub fn open_desktop_releases() -> Result<()> {
    open(std::ffi::OsStr::new(RELEASES))
}
fn open(target: &std::ffi::OsStr) -> Result<()> {
    #[cfg(windows)]
    let mut cmd = Command::new("explorer.exe");
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("/usr/bin/open");
    #[cfg(target_os = "linux")]
    let mut cmd = Command::new("xdg-open");
    #[cfg(target_os = "linux")]
    if std::env::var_os("APPIMAGE").is_some() || std::env::var_os("APPDIR").is_some() {
        // Launch the host browser/file manager with its own libraries.
        for key in [
            "APPIMAGE",
            "APPDIR",
            "LD_LIBRARY_PATH",
            "LD_PRELOAD",
            "GI_TYPELIB_PATH",
        ] {
            cmd.env_remove(key);
        }
    }
    let child = cmd
        .arg(target)
        .spawn()
        .map_err(|_| "无法打开发布页或下载目录")?;
    #[cfg(unix)]
    tauri::async_runtime::spawn_blocking(move || {
        let mut child = child;
        let _ = child.wait();
    });
    #[cfg(not(unix))]
    drop(child);
    Ok(())
}

pub fn changed(app: &AppHandle, previous: Preferences) {
    let p = prefs(app);
    if p != previous {
        modify(app, |m| {
            if p.preview != previous.preview {
                m.status.version = None;
                m.status.checked_at = None;
                m.status.ready = false;
                m.staged = None;
            }
            m.status.error = None;
        });
        if p.preview != previous.preview {
            tooltip(app, None)
        }
        app.state::<Service>().wake.notify_one();
    }
}
pub fn start(app: &AppHandle) {
    let mut service = Service::default();
    let status = &mut service.inner.get_mut().unwrap().status;
    status.current = app.package_info().version.to_string();
    status.phase = "idle";
    status.full = platform(app).id.ends_with("-full");
    app.manage(service);
    if std::env::var_os("T113_DESK_TEST_MODE").is_some() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let svc = app.state::<Service>();
        let mut delay = 12;
        loop {
            let _ = tokio::time::timeout(Duration::from_secs(delay), svc.wake.notified()).await;
            if app
                .state::<crate::ShutdownState>()
                .requested
                .load(std::sync::atomic::Ordering::Relaxed)
            {
                break;
            }
            if !prefs(&app).enabled {
                delay = 6 * 3600;
                continue;
            }
            delay = match check(&app, None).await {
                Ok(s) if s.error.is_none() => 6 * 3600,
                Ok(_) => 1800,
                Err(_) => 60,
            };
        }
    });
}
