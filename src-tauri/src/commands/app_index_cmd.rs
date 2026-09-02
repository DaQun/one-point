//! Tauri commands for app index and unified search.

use crate::app_index::search::{ClipNeedle, SearchHit, SearchKind};
use crate::app_index::{self, AppEntry};
use crate::clip::store::ClipKind;
use crate::clip::watcher::ClipRuntime;
use crate::commands::favorite_cmd;
use crate::core::model::{BindingType, RecentLaunch, RecentLaunchKind};
use crate::core::recent_io;
use crate::shell::hotkeys;
use crate::shell::open_detached;
use crate::AppState;
use tauri::{AppHandle, Emitter, State};

/// Search Start Menu apps. Optional `limit` (default 10, max 100).
/// Used by the bind wizard app picker.
#[tauri::command]
pub fn search_apps(query: String, limit: Option<usize>) -> Result<Vec<AppEntry>, String> {
    let apps = app_index::ensure_index()?;
    let limit = limit.unwrap_or(10);
    Ok(app_index::filter_apps_limit(&apps, &query, limit))
}

/// Unified search: apps, key bindings, recents, favorites, built-in actions, clipboard text.
#[tauri::command]
pub fn unified_search(
    state: State<'_, AppState>,
    runtime: State<'_, ClipRuntime>,
    query: String,
    limit: Option<usize>,
) -> Result<Vec<SearchHit>, String> {
    let apps = app_index::ensure_index()?;
    let bindings = {
        let guard = state
            .config
            .lock()
            .map_err(|e| format!("配置锁失败: {e}"))?;
        guard.bindings.clone()
    };
    let recents = {
        let guard = state
            .recent
            .lock()
            .map_err(|e| format!("最近记录锁失败: {e}"))?;
        guard.items.clone()
    };
    let favorites = {
        let guard = state
            .favorites
            .lock()
            .map_err(|e| format!("收藏夹锁失败: {e}"))?;
        guard.items.clone()
    };
    let clips: Vec<ClipNeedle> = {
        let store = runtime
            .store
            .lock()
            .map_err(|e| format!("剪贴锁失败: {e}"))?;
        store
            .list_all()
            .iter()
            .map(|c| {
                let title = match c.kind {
                    ClipKind::Text => c.text.clone().unwrap_or_default(),
                    ClipKind::Image => c
                        .image_path
                        .as_deref()
                        .and_then(|p| std::path::Path::new(p).file_name())
                        .and_then(|n| n.to_str())
                        .unwrap_or("图片")
                        .to_string(),
                    ClipKind::File => c
                        .file_paths
                        .as_ref()
                        .and_then(|p| p.first())
                        .cloned()
                        .or_else(|| c.text.clone())
                        .unwrap_or_else(|| "文件".into()),
                };
                let extra = match c.kind {
                    ClipKind::File => c
                        .file_paths
                        .as_ref()
                        .map(|p| p.join(" "))
                        .unwrap_or_default(),
                    _ => String::new(),
                };
                ClipNeedle {
                    id: c.id.clone(),
                    title,
                    extra,
                }
            })
            .collect()
    };

    Ok(app_index::unified_search(
        app_index::UnifiedSearchSource {
            apps: &apps,
            bindings: &bindings,
            recents: &recents,
            favorites: &favorites,
            clips: &clips,
        },
        &query,
        limit.unwrap_or(24),
    ))
}

/// Run a unified-search hit (apps / bindings / actions / recents / favorites).
/// Clipboard hits should use `paste_clip` instead.
#[tauri::command]
pub fn execute_search_hit(
    app: AppHandle,
    state: State<'_, AppState>,
    hit: SearchHit,
) -> Result<(), String> {
    if hit.kind == SearchKind::Clip {
        return Err("剪贴项请使用贴回".into());
    }

    if let Some(key) = hit.key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return crate::commands::launch_cmd::execute_binding(app, state, key.to_string());
    }

    if let Some(action) = hit.action {
        if hit.path.is_none() && hit.url.is_none() {
            crate::commands::launch_cmd::execute_action(app.clone(), action)?;
            let item = RecentLaunch {
                kind: RecentLaunchKind::Binding,
                title: hit.title,
                detail: hit.subtitle,
                key: None,
                path: None,
                binding_type: Some(BindingType::Action),
                action: Some(action),
                launched_at: 0,
            };
            let _ = recent_io::record_recent_launch(&state, item);
            let _ = app.emit("recent_launches_changed", ());
            return Ok(());
        }
    }

    if let Some(url) = hit
        .url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            if hit.binding_type == Some(BindingType::Url) {
                Some(hit.subtitle.trim()).filter(|s| !s.is_empty())
            } else {
                None
            }
        })
    {
        let item = hit_to_recent(&hit);
        open_detached::open_detached(url)?;
        let _ = recent_io::record_recent_launch(&state, item);
        let _ = app.emit("recent_launches_changed", ());
        hotkeys::hide_panel(&app);
        return Ok(());
    }

    if hit.binding_type == Some(BindingType::Folder) {
        favorite_cmd::launch_recent_item(&app, &state, hit_to_recent(&hit))?;
        hotkeys::hide_panel(&app);
        return Ok(());
    }

    let path = hit
        .path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "无法启动该结果".to_string())?;
    crate::shell::app_toggle::launch_or_toggle(path)?;
    let _ = recent_io::record_recent_launch(
        &state,
        recent_io::app_recent_launch(Some(hit.title.as_str()), path),
    );
    let _ = app.emit("recent_launches_changed", ());
    hotkeys::hide_panel(&app);
    Ok(())
}

fn hit_to_recent(hit: &SearchHit) -> RecentLaunch {
    let kind = if hit
        .key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .is_some()
        || hit.action.is_some()
        || matches!(
            hit.binding_type,
            Some(BindingType::Url | BindingType::Folder | BindingType::Action)
        ) {
        RecentLaunchKind::Binding
    } else {
        RecentLaunchKind::App
    };
    RecentLaunch {
        kind,
        title: hit.title.clone(),
        detail: hit
            .url
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| hit.subtitle.clone()),
        key: hit.key.clone(),
        path: hit.path.clone(),
        binding_type: hit.binding_type,
        action: hit.action,
        launched_at: 0,
    }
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

/// Fetch (and cache) a webpage favicon as PNG; returns absolute PNG path.
#[tauri::command]
pub fn get_url_icon(url: String) -> Result<String, String> {
    let png = app_index::favicon::icon_png_path(&url)?;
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
