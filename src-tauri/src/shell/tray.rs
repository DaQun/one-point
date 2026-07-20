//! System tray icon and context menu for 一点.
//!
//! IMPORTANT: The returned `TrayIcon` must be kept alive (stored in app state).
//! Dropping it removes the tray and/or breaks click handlers on Windows.

use std::sync::Mutex;

use tauri::{
    image::Image,
    menu::{Menu, MenuItem},
    tray::{MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State,
};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

use crate::shell::hotkeys::{self, HotkeyManager};
use crate::AppState;

/// Keeps the tray icon alive for the process lifetime.
pub struct TrayState {
    pub icon: Mutex<Option<TrayIcon>>,
}

/// Create tray icon + menu, and store the icon in `TrayState` so it is not dropped.
pub fn setup_tray(app: &AppHandle) -> Result<(), String> {
    hotkeys::debug_log("setup_tray start");

    let show = MenuItem::with_id(app, "show_panel", "显示面板", true, None::<&str>)
        .map_err(|e| format!("创建托盘菜单项失败（显示面板）: {e}"))?;
    let settings = MenuItem::with_id(app, "settings", "设置", true, None::<&str>)
        .map_err(|e| format!("创建托盘菜单项失败（设置）: {e}"))?;
    let reregister = MenuItem::with_id(app, "reregister", "重新注册热键", true, None::<&str>)
        .map_err(|e| format!("创建托盘菜单项失败（重注册热键）: {e}"))?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)
        .map_err(|e| format!("创建托盘菜单项失败（退出）: {e}"))?;

    let menu = Menu::with_items(app, &[&show, &settings, &reregister, &quit])
        .map_err(|e| format!("创建托盘菜单失败: {e}"))?;

    let icon = load_tray_icon(app)?;

    let tray = TrayIconBuilder::with_id("main")
        .icon(icon)
        .tooltip("一点 — 左键打开面板")
        .menu(&menu)
        // Left click opens panel; right click still opens the menu on Windows.
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let id = event.id().as_ref().to_string();
            hotkeys::debug_log(&format!("tray menu event id={id}"));
            match id.as_str() {
                "show_panel" => {
                    hotkeys::show_panel(app);
                }
                "settings" => {
                    show_settings(app);
                }
                "reregister" => {
                    reregister_from_state(app);
                }
                "quit" => {
                    app.exit(0);
                }
                other => {
                    hotkeys::debug_log(&format!("unknown menu id={other}"));
                }
            }
        })
        .on_tray_icon_event(|tray, event| {
            let should_show = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            );
            if should_show {
                hotkeys::debug_log(&format!("tray icon event → show_panel ({event:?})"));
                let app = tray.app_handle().clone();
                hotkeys::show_panel(&app);
            }
        })
        .build(app)
        .map_err(|e| format!("创建托盘图标失败: {e}"))?;

    let _ = tray.set_visible(true);
    let _ = tray.set_icon_as_template(false);

    // CRITICAL: keep TrayIcon alive — Drop removes handlers / icon.
    if let Some(state) = app.try_state::<TrayState>() {
        *state.icon.lock().map_err(|e| e.to_string())? = Some(tray);
    } else {
        // Should have been managed before setup; fall back to leak so handlers survive.
        hotkeys::debug_log("TrayState missing — leaking tray icon to keep handlers alive");
        std::mem::forget(tray);
    }

    hotkeys::debug_log("setup_tray ok");
    Ok(())
}

fn load_tray_icon(_app: &AppHandle) -> Result<Image<'static>, String> {
    // Use a solid high-contrast tray icon (old 32x32.png is mostly transparent
    // and effectively invisible on light Windows taskbars).
    const ICON_PNG: &[u8] = include_bytes!("../../icons/tray-32.png");
    Image::from_bytes(ICON_PNG).map_err(|e| format!("解析内置托盘图标失败: {e}"))
}

fn show_settings(app: &AppHandle) {
    hotkeys::show_panel(app);
    let _ = app.emit("navigate", serde_json::json!({ "view": "settings" }));
}

fn reregister_from_state(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        hotkeys::debug_log("托盘重注册失败：AppState 不可用");
        return;
    };
    let config = match state.config.lock() {
        Ok(g) => g.clone(),
        Err(e) => {
            let msg = format!("配置锁失败，无法重注册热键: {e}");
            hotkeys::debug_log(&msg);
            show_tray_message(app, MessageDialogKind::Error, &msg);
            return;
        }
    };
    match HotkeyManager::register_all(app, &config) {
        Ok(()) => {
            show_tray_message(
                app,
                MessageDialogKind::Info,
                "热键已重新注册。若仍无效，请检查是否与输入法或其他软件冲突。",
            );
        }
        Err(e) => {
            show_tray_message(app, MessageDialogKind::Error, &e);
        }
    }
}

fn show_tray_message(app: &AppHandle, kind: MessageDialogKind, message: &str) {
    app.dialog()
        .message(message)
        .title("一点")
        .kind(kind)
        .show(|_| {});
}

/// Optional accessor (for future use).
#[allow(dead_code)]
pub fn tray_icon(state: State<'_, TrayState>) -> bool {
    state.icon.lock().map(|g| g.is_some()).unwrap_or(false)
}
