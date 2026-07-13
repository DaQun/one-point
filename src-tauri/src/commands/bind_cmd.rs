use tauri::State;

use crate::core::config_io;
use crate::core::model::{validate_binding, Binding};
use crate::AppState;

#[tauri::command]
pub fn set_binding(state: State<'_, AppState>, binding: Binding) -> Result<(), String> {
    validate_binding(&binding)?;
    let mut guard = state.config.lock().map_err(|e| e.to_string())?;
    guard.upsert_binding(binding);
    config_io::save_config(&guard)
}

#[tauri::command]
pub fn remove_binding(state: State<'_, AppState>, key: String) -> Result<(), String> {
    let mut guard = state.config.lock().map_err(|e| e.to_string())?;
    guard.remove_binding(&key);
    config_io::save_config(&guard)
}

#[tauri::command]
pub fn swap_bindings(
    state: State<'_, AppState>,
    key_a: String,
    key_b: String,
) -> Result<(), String> {
    let mut guard = state.config.lock().map_err(|e| e.to_string())?;
    guard.swap_bindings(&key_a, &key_b);
    config_io::save_config(&guard)
}
