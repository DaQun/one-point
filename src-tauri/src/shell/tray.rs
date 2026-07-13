//! System tray icon and context menu for 浮光.

use tauri::{
    image::Image,
    menu::{Menu, MenuItem},
    tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager,
};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

use crate::shell::hotkeys::{self, HotkeyManager};
use crate::AppState;

/// Create (or re-bind) the tray icon with menu. Always builds the icon in code so
/// release builds don't depend solely on conf-created tray + PNG quirks on Windows.
pub fn setup_tray(app: &AppHandle) -> Result<(), String> {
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
        .tooltip("浮光")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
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
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            // Windows tray often delivers only Down (not Up). Accept any left click.
            let should_show = match &event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => true,
                _ => false,
            };
            if should_show {
                let app = tray.app_handle().clone();
                eprintln!("[FuGuang/浮光] 托盘左键 → 显示面板");
                hotkeys::show_panel(&app);
            }
        })
        .build(app)
        .map_err(|e| format!("创建托盘图标失败: {e}"))?;

    let _ = tray.set_visible(true);
    let _ = tray.set_icon_as_template(false);

    Ok(())
}

fn load_tray_icon(_app: &AppHandle) -> Result<Image<'static>, String> {
    // Compile-time embed so release exe never loses the icon file.
    // Prefer 32x32 for clear Windows tray rendering.
    const ICON_PNG: &[u8] = include_bytes!("../../icons/32x32.png");
    Image::from_bytes(ICON_PNG).map_err(|e| format!("解析内置托盘图标失败: {e}"))
}

fn show_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.set_focus();
    }
    let _ = app.emit("navigate", serde_json::json!({ "view": "settings" }));
}

fn reregister_from_state(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        eprintln!("[FuGuang/浮光] 托盘重注册失败：应用状态不可用");
        return;
    };
    let config = match state.config.lock() {
        Ok(g) => g.clone(),
        Err(e) => {
            let msg = format!("配置锁失败，无法重注册热键: {e}");
            eprintln!("[FuGuang/浮光] {msg}");
            show_tray_message(app, MessageDialogKind::Error, &msg);
            return;
        }
    };
    match HotkeyManager::register_all(app, &config) {
        Ok(()) => {
            eprintln!("[FuGuang/浮光] 热键已从托盘重新注册");
            show_tray_message(
                app,
                MessageDialogKind::Info,
                "热键已重新注册。若仍无效，请检查是否与输入法或其他软件冲突。",
            );
        }
        Err(e) => {
            eprintln!("[FuGuang/浮光] 托盘重注册热键失败: {e}");
            show_tray_message(app, MessageDialogKind::Error, &e);
        }
    }
}

fn show_tray_message(app: &AppHandle, kind: MessageDialogKind, message: &str) {
    app.dialog()
        .message(message)
        .title("浮光")
        .kind(kind)
        .show(|_| {});
}
