use tauri::{AppHandle, State};

use crate::core::config_io;
use crate::core::model::AppConfig;
use crate::shell::hotkeys::HotkeyManager;
use crate::shell::startup;
use crate::AppState;

fn lock_err(e: impl std::fmt::Display) -> String {
    format!("配置锁失败: {e}")
}

/// Only allow config import/export paths that end with `.json` (case-insensitive).
fn ensure_json_config_path(path: &str) -> Result<(), String> {
    let ok = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("json"))
        .unwrap_or(false);
    if !ok {
        return Err("仅允许读写 .json 配置文件".to_string());
    }
    Ok(())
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
    let old_config = state.config.lock().map_err(lock_err)?.clone();
    config_io::save_config(&config)?;
    {
        let mut guard = state.config.lock().map_err(lock_err)?;
        *guard = config.clone();
    }
    // Config already saved; on register fail restore previous OS shortcuts.
    HotkeyManager::register_all_or_restore(&app, &config, &old_config)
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
    let old_config = state.config.lock().map_err(lock_err)?.clone();
    let cfg = config_io::import_config_json(&json)?;
    config_io::save_config(&cfg)?;
    {
        let mut guard = state.config.lock().map_err(lock_err)?;
        *guard = cfg.clone();
    }
    // Config already saved; on register fail restore previous OS shortcuts.
    HotkeyManager::register_all_or_restore(&app, &cfg, &old_config)?;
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

/// Write text (settings export after dialog path pick). Path must end with `.json`.
#[tauri::command]
pub fn write_text_file(path: String, contents: String) -> Result<(), String> {
    ensure_json_config_path(&path)?;
    if let Some(parent) = std::path::Path::new(&path).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
        }
    }
    std::fs::write(&path, contents).map_err(|e| format!("写入失败: {e}"))
}

/// Read UTF-8 text (settings import after dialog path pick). Path must end with `.json`.
#[tauri::command]
pub fn read_text_file(path: String) -> Result<String, String> {
    ensure_json_config_path(&path)?;
    std::fs::read_to_string(&path).map_err(|e| format!("读取失败: {e}"))
}

#[cfg(test)]
mod tests {
    use super::ensure_json_config_path;

    #[test]
    fn json_path_allowed() {
        assert!(ensure_json_config_path(r"C:\Users\me\浮光配置.json").is_ok());
        assert!(ensure_json_config_path("export.JSON").is_ok());
        assert!(ensure_json_config_path("/tmp/fugang-config.json").is_ok());
    }

    #[test]
    fn non_json_path_rejected() {
        assert!(ensure_json_config_path(r"C:\Windows\System32\cmd.exe").is_err());
        assert!(ensure_json_config_path("notes.txt").is_err());
        assert!(ensure_json_config_path("no-extension").is_err());
    }
}
