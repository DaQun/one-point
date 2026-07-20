//! Tauri commands for Start Menu app search.

use crate::app_index::{self, AppEntry};
use crate::core::recent_io;
use crate::AppState;
use tauri::{AppHandle, Emitter, State};

/// Search Start Menu apps. Optional `limit` (default 10, max 100).
#[tauri::command]
pub fn search_apps(query: String, limit: Option<usize>) -> Result<Vec<AppEntry>, String> {
    let apps = app_index::ensure_index()?;
    let limit = limit.unwrap_or(10);
    Ok(app_index::filter_apps_limit(&apps, &query, limit))
}

#[tauri::command]
pub fn refresh_app_index() -> Result<usize, String> {
    let apps = app_index::refresh_index()?;
    Ok(apps.len())
}

/// Extract (and cache) the Windows shell icon for a file path; returns absolute PNG path.
#[tauri::command]
pub fn get_file_icon(path: String) -> Result<String, String> {
    let png = app_index::icon::icon_png_path(&path)?;
    Ok(png.to_string_lossy().into_owned())
}

/// Launch an app or shortcut path from search results.
/// Same toggle semantics as binding launch: minimize if focused, else activate/start.
#[tauri::command]
pub fn launch_app_path(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    name: Option<String>,
) -> Result<(), String> {
    let path = path.trim();
    if path.is_empty() {
        return Err("路径不能为空".into());
    }
    let result = crate::shell::app_toggle::launch_or_toggle(path);
    if result.is_ok() {
        let _ = recent_io::record_recent_launch(
            &state,
            recent_io::app_recent_launch(name.as_deref(), path),
        );
        let _ = app.emit("recent_launches_changed", ());
    }
    result
}
