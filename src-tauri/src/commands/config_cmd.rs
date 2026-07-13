use tauri::{AppHandle, State};

use crate::core::config_io;
use crate::core::model::AppConfig;
use crate::shell::hotkeys::HotkeyManager;
use crate::shell::startup;
use crate::AppState;

fn lock_err(e: impl std::fmt::Display) -> String {
    format!("配置锁失败: {e}")
}

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> Result<AppConfig, String> {
    Ok(state.config.lock().map_err(lock_err)?.clone())
}

#[tauri::command]
pub fn save_config(
    app: AppHandle,
    state: State<'_, AppState>,
    config: AppConfig,
) -> Result<(), String> {
    config_io::save_config(&config)?;
    {
        let mut guard = state.config.lock().map_err(lock_err)?;
        *guard = config.clone();
    }
    HotkeyManager::register_all(&app, &config)
}

#[tauri::command]
pub fn export_config(state: State<'_, AppState>) -> Result<String, String> {
    let guard = state.config.lock().map_err(lock_err)?;
    config_io::export_config_json(&guard)
}

#[tauri::command]
pub fn import_config(
    app: AppHandle,
    state: State<'_, AppState>,
    json: String,
) -> Result<AppConfig, String> {
    let cfg = config_io::import_config_json(&json)?;
    config_io::save_config(&cfg)?;
    {
        let mut guard = state.config.lock().map_err(lock_err)?;
        *guard = cfg.clone();
    }
    HotkeyManager::register_all(&app, &cfg)?;
    // Keep OS Run key in sync with imported preference (best-effort).
    if let Err(e) = startup::set_launch_on_startup(cfg.settings.launch_on_startup) {
        eprintln!("[FuGuang/浮光] 导入配置后同步开机启动失败: {e}");
    }
    Ok(cfg)
}

/// Read whether HKCU Run value `FuGuang` is present.
#[tauri::command]
pub fn get_launch_on_startup() -> Result<bool, String> {
    startup::is_launch_on_startup()
}

/// Write/delete HKCU Run `FuGuang` and persist `settings.launch_on_startup`.
#[tauri::command]
pub fn set_launch_on_startup(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), String> {
    startup::set_launch_on_startup(enabled)?;
    let mut guard = state.config.lock().map_err(lock_err)?;
    guard.settings.launch_on_startup = enabled;
    let cfg = guard.clone();
    drop(guard);
    config_io::save_config(&cfg)
}

/// Write arbitrary text (used by settings export after dialog path pick).
#[tauri::command]
pub fn write_text_file(path: String, contents: String) -> Result<(), String> {
    if let Some(parent) = std::path::Path::new(&path).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
        }
    }
    std::fs::write(&path, contents).map_err(|e| format!("写入失败: {e}"))
}

/// Read file as UTF-8 text (used by settings import after dialog path pick).
#[tauri::command]
pub fn read_text_file(path: String) -> Result<String, String> {
    std::fs::read_to_string(&path).map_err(|e| format!("读取失败: {e}"))
}
