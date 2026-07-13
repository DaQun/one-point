//! Tauri commands for Start Menu app search.

use crate::app_index::{self, AppEntry};

#[tauri::command]
pub fn search_apps(query: String) -> Result<Vec<AppEntry>, String> {
    let apps = app_index::ensure_index()?;
    Ok(app_index::filter_apps(&apps, &query))
}

#[tauri::command]
pub fn refresh_app_index() -> Result<usize, String> {
    let apps = app_index::refresh_index()?;
    Ok(apps.len())
}

/// Launch an app or shortcut path from search results.
#[tauri::command]
pub fn launch_app_path(path: String) -> Result<(), String> {
    let path = path.trim();
    if path.is_empty() {
        return Err("路径不能为空".into());
    }
    // Shell open handles .lnk / .exe / registered types on Windows.
    match std::process::Command::new(path).spawn() {
        Ok(_) => Ok(()),
        Err(_) => open::that(path).map_err(|e| format!("无法启动: {e}")),
    }
}
