use tauri::{AppHandle, State};

use crate::core::config_io;
use crate::core::model::{validate_binding, Binding};
use crate::shell::hotkeys::HotkeyManager;
use crate::AppState;

fn lock_err(e: impl std::fmt::Display) -> String {
    format!("配置锁失败: {e}")
}

#[tauri::command]
pub fn set_binding(
    app: AppHandle,
    state: State<'_, AppState>,
    binding: Binding,
) -> Result<(), String> {
    validate_binding(&binding)?;
    let old_config = state.config.lock().map_err(lock_err)?.clone();
    let cfg = {
        let mut guard = state.config.lock().map_err(lock_err)?;
        guard.upsert_binding(binding);
        config_io::save_config(&guard)?;
        guard.clone()
    };
    // Config already saved; on register fail restore previous OS shortcuts.
    HotkeyManager::register_all_or_restore(&app, &cfg, &old_config)
}

#[tauri::command]
pub fn remove_binding(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
) -> Result<(), String> {
    let old_config = state.config.lock().map_err(lock_err)?.clone();
    let cfg = {
        let mut guard = state.config.lock().map_err(lock_err)?;
        guard.remove_binding(&key);
        config_io::save_config(&guard)?;
        guard.clone()
    };
    HotkeyManager::register_all_or_restore(&app, &cfg, &old_config)
}

#[tauri::command]
pub fn swap_bindings(
    app: AppHandle,
    state: State<'_, AppState>,
    key_a: String,
    key_b: String,
) -> Result<(), String> {
    let old_config = state.config.lock().map_err(lock_err)?.clone();
    let cfg = {
        let mut guard = state.config.lock().map_err(lock_err)?;
        guard.swap_bindings(&key_a, &key_b);
        config_io::save_config(&guard)?;
        guard.clone()
    };
    HotkeyManager::register_all_or_restore(&app, &cfg, &old_config)
}
