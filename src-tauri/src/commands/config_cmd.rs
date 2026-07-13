use tauri::State;

use crate::core::config_io;
use crate::core::model::AppConfig;
use crate::AppState;

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> Result<AppConfig, String> {
    Ok(state.config.lock().map_err(|e| e.to_string())?.clone())
}

#[tauri::command]
pub fn save_config(state: State<'_, AppState>, config: AppConfig) -> Result<(), String> {
    config_io::save_config(&config)?;
    let mut guard = state.config.lock().map_err(|e| e.to_string())?;
    *guard = config;
    Ok(())
}

#[tauri::command]
pub fn export_config(state: State<'_, AppState>) -> Result<String, String> {
    let guard = state.config.lock().map_err(|e| e.to_string())?;
    config_io::export_config_json(&guard)
}

#[tauri::command]
pub fn import_config(state: State<'_, AppState>, json: String) -> Result<AppConfig, String> {
    let cfg = config_io::import_config_json(&json)?;
    config_io::save_config(&cfg)?;
    let mut guard = state.config.lock().map_err(|e| e.to_string())?;
    *guard = cfg.clone();
    Ok(cfg)
}
