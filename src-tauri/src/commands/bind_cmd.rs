use tauri::{AppHandle, State};

use crate::core::config_io;
use crate::core::model::{validate_binding, Binding};
use crate::shell::hotkeys::HotkeyManager;
use crate::AppState;

#[tauri::command]
pub fn set_binding(
    app: AppHandle,
    state: State<'_, AppState>,
    binding: Binding,
) -> Result<(), String> {
    validate_binding(&binding)?;
    let cfg = {
        let mut guard = state.config.lock().map_err(|e| e.to_string())?;
        guard.upsert_binding(binding);
        config_io::save_config(&guard)?;
        guard.clone()
    };
    HotkeyManager::register_all(&app, &cfg)
}

#[tauri::command]
pub fn remove_binding(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
) -> Result<(), String> {
    let cfg = {
        let mut guard = state.config.lock().map_err(|e| e.to_string())?;
        guard.remove_binding(&key);
        config_io::save_config(&guard)?;
        guard.clone()
    };
    HotkeyManager::register_all(&app, &cfg)
}

#[tauri::command]
pub fn swap_bindings(
    app: AppHandle,
    state: State<'_, AppState>,
    key_a: String,
    key_b: String,
) -> Result<(), String> {
    let cfg = {
        let mut guard = state.config.lock().map_err(|e| e.to_string())?;
        guard.swap_bindings(&key_a, &key_b);
        config_io::save_config(&guard)?;
        guard.clone()
    };
    HotkeyManager::register_all(&app, &cfg)
}
