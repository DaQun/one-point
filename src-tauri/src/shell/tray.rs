//! System tray icon and context menu for 浮光.

use tauri::{
    menu::{Menu, MenuItem},
    AppHandle, Emitter, Manager,
};

use crate::shell::hotkeys::{self, HotkeyManager};
use crate::AppState;

/// Attach menu + handlers to the tray created from `tauri.conf.json` (`id: main`).
pub fn setup_tray(app: &AppHandle) -> Result<(), String> {
    let show = MenuItem::with_id(app, "show_panel", "显示面板", true, None::<&str>)
        .map_err(|e| format!("tray menu item show: {e}"))?;
    let settings = MenuItem::with_id(app, "settings", "设置", true, None::<&str>)
        .map_err(|e| format!("tray menu item settings: {e}"))?;
    let reregister = MenuItem::with_id(app, "reregister", "重新注册热键", true, None::<&str>)
        .map_err(|e| format!("tray menu item reregister: {e}"))?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)
        .map_err(|e| format!("tray menu item quit: {e}"))?;

    let menu = Menu::with_items(app, &[&show, &settings, &reregister, &quit])
        .map_err(|e| format!("tray menu: {e}"))?;

    let tray = app
        .tray_by_id("main")
        .ok_or_else(|| "tray icon 'main' not found (check tauri.conf.json trayIcon)".to_string())?;

    tray.set_menu(Some(menu))
        .map_err(|e| format!("tray set_menu: {e}"))?;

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
        return;
    };
    let config = match state.config.lock() {
        Ok(g) => g.clone(),
        Err(e) => {
            eprintln!("tray reregister: lock poisoned: {e}");
            return;
        }
    };
    if let Err(e) = HotkeyManager::register_all(app, &config) {
        eprintln!("tray reregister failed: {e}");
    }
}
