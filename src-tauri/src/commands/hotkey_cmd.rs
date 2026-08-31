use tauri::{AppHandle, State};

use crate::core::config_io;
use crate::core::hotkey_parse::parse_hotkey;
use crate::shell::hotkeys::{self, HotkeyManager};
use crate::AppState;

fn lock_err(e: impl std::fmt::Display) -> String {
    format!("配置锁失败: {e}")
}

/// Re-register all hotkeys from the current in-memory config.
#[tauri::command]
pub fn reregister_hotkeys(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let config = state.config.lock().map_err(lock_err)?.clone();
    HotkeyManager::register_all(&app, &config)
}

/// Temporarily clear OS hotkey registrations (e.g. while settings is recording keys).
#[tauri::command]
pub fn unregister_all_hotkeys(app: AppHandle) -> Result<(), String> {
    HotkeyManager::unregister_all(&app);
    Ok(())
}

/// Update summon / direct_modifier, re-register, and persist.
///
/// On registration failure: restore previous config in memory, re-register old
/// set, do not write the new hotkeys to disk.
#[tauri::command]
pub fn set_hotkeys(
    app: AppHandle,
    state: State<'_, AppState>,
    summon: String,
    direct_modifier: String,
) -> Result<(), String> {
    // Validate parse early so we don't thrash registration.
    let _ = parse_hotkey(&summon).map_err(|e| format!("唤起热键无效: {e}"))?;
    // direct_modifier alone is not a full hotkey; validate by combining with a sample key.
    let sample = format!("{}+A", direct_modifier.trim());
    let _ = parse_hotkey(&sample).map_err(|e| format!("直达修饰键无效: {e}"))?;

    let old_config = state.config.lock().map_err(lock_err)?.clone();

    {
        let mut guard = state.config.lock().map_err(lock_err)?;
        guard.hotkeys.summon = summon;
        guard.hotkeys.direct_modifier = direct_modifier;
    }

    let new_config = state.config.lock().map_err(lock_err)?.clone();

    if let Err(e) = HotkeyManager::register_all(&app, &new_config) {
        // Roll back memory + re-apply previous registrations.
        {
            let mut guard = state.config.lock().map_err(lock_err)?;
            *guard = old_config.clone();
        }
        if let Err(restore_err) = HotkeyManager::register_all(&app, &old_config) {
            return Err(format!("{e}；且恢复原热键注册失败：{restore_err}"));
        }
        return Err(e);
    }

    config_io::save_config(&new_config)?;
    Ok(())
}

/// Hide the main launcher panel (Esc / blur from frontend).
#[tauri::command]
pub fn hide_panel(app: AppHandle) -> Result<(), String> {
    hotkeys::hide_panel(&app);
    Ok(())
}

/// Show + focus panel and emit navigate to panel view.
#[tauri::command]
pub fn show_panel(app: AppHandle) -> Result<(), String> {
    hotkeys::show_panel(&app);
    Ok(())
}

/// Apply `settings.panel_always_on_top` to the main window immediately.
#[tauri::command]
pub fn apply_panel_always_on_top(app: AppHandle) -> Result<(), String> {
    hotkeys::apply_panel_always_on_top(&app);
    Ok(())
}

/// Re-place the panel on the monitor under the cursor.
#[tauri::command]
pub fn apply_panel_layout(app: AppHandle) -> Result<(), String> {
    hotkeys::apply_panel_layout(&app);
    Ok(())
}
