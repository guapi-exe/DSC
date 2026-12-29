use crate::{
    app_settings::SettingsManager,
    model::Result,
    theme::{self, ThemeManager},
};
use std::sync::atomic::Ordering;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, WebviewWindowBuilder,
};

pub fn show(app: &AppHandle) -> Result<()> {
    let manager = app.state::<ThemeManager>();
    manager.show_requested.store(true, Ordering::SeqCst);
    if app.get_webview_window("main").is_some() {
        if manager.ready.load(Ordering::SeqCst) {
            return theme::reveal(app);
        }
        return Ok(());
    }
    manager.ready.store(false, Ordering::SeqCst);
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .ok_or("窗口配置缺失")?;
    // Size the webview in logical pixels. On compact desktops allow enough
    // room for the native title bar and keep the whole window in the work area.
    let mut config = config.clone();
    if let Ok(Some(monitor)) = app.primary_monitor() {
        let area = monitor.work_area().size.to_logical::<f64>(monitor.scale_factor());
        let available_w = (area.width - 28.).max(1.);
        let available_h = (area.height - 58.).max(1.);
        let fit = (available_w / config.width).min(available_h / config.height).min(1.);
        let min_width = config.min_width.unwrap_or_default().min(available_w);
        let min_height = config.min_height.unwrap_or_default().min(available_h);
        config.width = (config.width * fit).round().max(min_width);
        config.height = (config.height * fit).round().max(min_height);
        config.min_width = Some(min_width);
        config.min_height = Some(min_height);
    }
    let window = WebviewWindowBuilder::from_config(app, &config)
        .map_err(|e| e.to_string())?
        .visible(false)
        .theme(manager.native_theme()?)
        .background_color(theme::background(manager.view()?.resolved_theme))
        .initialization_script(manager.initialization_script()?)
        .build()
        .map_err(|e| e.to_string())?;
    manager.apply(app)?;
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(12)).await;
        if !handle.state::<ThemeManager>().ready.load(Ordering::SeqCst)
            && !window.is_visible().unwrap_or(false)
        {
            use tauri_plugin_dialog::DialogExt;
            handle
                .dialog()
                .message("DSC 界面尚未完成初始化。请稍候；若持续无法打开，请从托盘退出后重试。")
                .title("DSC")
                .show(|_| {});
        }
    });
    Ok(())
}
pub fn hide(app: &AppHandle) -> Result<()> {
    app.state::<ThemeManager>()
        .show_requested
        .store(false, Ordering::SeqCst);
    if let Some(window) = app.get_webview_window("main") {
        let _ = app.emit_to("main", "t113-visibility", false);
        window.hide().map_err(|e| e.to_string())?;
    }
    Ok(())
}

// GTK can allocate an indicator without any panel to display it. A missing
// host must take the normal no-tray path so the window stays accessible.
#[cfg(target_os = "linux")]
fn tray_host() -> bool {
    use dbus::blocking::{stdintf::org_freedesktop_dbus::Properties, Connection};
    const WATCHER: &str = "org.kde.StatusNotifierWatcher";
    let Ok(bus) = Connection::new_session() else {
        return false;
    };
    let timeout = std::time::Duration::from_millis(300);
    let owner: std::result::Result<(bool,), _> = bus
        .with_proxy("org.freedesktop.DBus", "/org/freedesktop/DBus", timeout)
        .method_call("org.freedesktop.DBus", "NameHasOwner", (WATCHER,));
    if !matches!(owner, Ok((true,))) {
        return false;
    }
    bus.with_proxy(WATCHER, "/StatusNotifierWatcher", timeout)
        .get::<bool>(WATCHER, "IsStatusNotifierHostRegistered")
        .unwrap_or(false)
}

pub fn init(app: &AppHandle) -> Result<()> {
    #[cfg(target_os = "linux")]
    if !tray_host() {
        return Err("当前桌面未提供状态图标区域，DSC 将使用主窗口".into());
    }
    let show = MenuItem::with_id(app, "show", "打开 DSC", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let hide_item = MenuItem::with_id(app, "hide", "隐藏窗口", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let pause = MenuItem::with_id(app, "pause", "暂停 / 恢复后台采集", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let quit =
        MenuItem::with_id(app, "quit", "退出", true, None::<&str>).map_err(|e| e.to_string())?;
    let menu =
        Menu::with_items(app, &[&show, &hide_item, &pause, &quit]).map_err(|e| e.to_string())?;
    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("DSC · 后台运行")
        .menu(&menu)
        .show_menu_on_left_click(!cfg!(windows))
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => {
                let _ = self::show(app);
            }
            "hide" => {
                let _ = hide(app);
            }
            "pause" => {
                let manager = app.state::<SettingsManager>();
                let mut p = manager.status(app).preferences;
                p.collection_enabled = !p.collection_enabled;
                match manager.save(app, p) {
                    Ok(state) => {
                        let _ = app.emit("application-settings-changed", state);
                    }
                    Err(e) => {
                        eprintln!("{e}");
                    }
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if cfg!(windows)
                && matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                )
            {
                let _ = self::show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app).map_err(|e| e.to_string())?;
    Ok(())
}
