//! System tray icon and context menu for 浮光.

use tauri::{
    menu::{Menu, MenuItem},
    AppHandle, Emitter, Manager,
};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

use crate::shell::hotkeys::{self, HotkeyManager};
use crate::AppState;

/// Attach menu + handlers to the tray created from `tauri.conf.json` (`id: main`).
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

    let tray = app
        .tray_by_id("main")
        .ok_or_else(|| "未找到托盘图标 main（请检查 tauri.conf.json trayIcon）".to_string())?;

    tray.set_menu(Some(menu))
        .map_err(|e| format!("设置托盘菜单失败: {e}"))?;

    tray.on_menu_event(|app, event| match event.id().as_ref() {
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
    });

    Ok(())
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
    // Non-blocking so the tray event loop is not stalled.
    app.dialog()
        .message(message)
        .title("浮光")
        .kind(kind)
        .show(|_| {});
}
