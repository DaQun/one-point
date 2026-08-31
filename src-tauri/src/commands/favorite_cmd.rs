use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Emitter, State};

use crate::core::model::{ActionId, BindingType, RecentLaunch, RecentLaunchKind};
use crate::core::{favorite_io, recent_io};
use crate::{commands::launch_cmd, AppState};

fn lock_err(e: impl std::fmt::Display) -> String {
    format!("收藏夹锁失败: {e}")
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn open_target(target: &str) -> Result<(), String> {
    if target.trim().is_empty() {
        return Err("目标不能为空".into());
    }
    match Command::new(target).spawn() {
        Ok(_) => Ok(()),
        Err(_) => open::that(target).map_err(|e| format!("无法打开: {e}")),
    }
}

fn record_recent(app: &AppHandle, state: &AppState, mut item: RecentLaunch) {
    item.launched_at = now_ms();
    let _ = recent_io::record_recent_launch(state, item);
    let _ = app.emit("recent_launches_changed", ());
}

#[tauri::command]
pub fn get_favorites(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<RecentLaunch>, String> {
    let limit = limit.unwrap_or(4).clamp(1, 12);
    let mut items = {
        let guard = state.favorites.lock().map_err(lock_err)?;
        favorite_io::list_favorites(&guard, limit)
    };

    if let Ok(config) = state.config.lock() {
        for item in &mut items {
            if item.kind != RecentLaunchKind::Binding {
                continue;
            }
            let Some(key) = item.key.as_deref() else {
                continue;
            };
            let Some(binding) = config.binding_for_key(key) else {
                continue;
            };
            let pinned_at = item.launched_at;
            *item = recent_io::binding_recent_launch(binding);
            item.launched_at = pinned_at;
        }
    }

    Ok(items)
}

#[tauri::command]
pub fn toggle_home_favorite(
    app: AppHandle,
    state: State<'_, AppState>,
    item: RecentLaunch,
) -> Result<bool, String> {
    let is_on = {
        let mut guard = state.favorites.lock().map_err(lock_err)?;
        let is_on = favorite_io::toggle_favorite(&mut guard, item);
        favorite_io::save_favorites(&guard)?;
        is_on
    };
    let _ = app.emit("favorites_changed", ());
    Ok(is_on)
}

#[tauri::command]
pub fn toggle_home_favorite_binding(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
) -> Result<bool, String> {
    let item = {
        let guard = state.config.lock().map_err(lock_err)?;
        let binding = guard
            .binding_for_key(&key)
            .cloned()
            .ok_or_else(|| format!("未找到键位绑定: {key}"))?;
        recent_io::binding_recent_launch(&binding)
    };
    toggle_home_favorite(app, state, item)
}

#[tauri::command]
pub fn launch_home_favorite(
    app: AppHandle,
    state: State<'_, AppState>,
    item: RecentLaunch,
) -> Result<(), String> {
    launch_recent_item(&app, &state, item)
}

pub(crate) fn launch_recent_item(
    app: &AppHandle,
    state: &AppState,
    item: RecentLaunch,
) -> Result<(), String> {
    if item.kind == RecentLaunchKind::Binding {
        if let Some(key) = item.key.as_deref() {
            let current = {
                let guard = state.config.lock().map_err(lock_err)?;
                guard.binding_for_key(key).cloned()
            };
            if let Some(binding) = current {
                return launch_cmd::run_binding(app, &binding);
            }
        }
    }

    match item.kind {
        RecentLaunchKind::App => {
            let path = item
                .path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "应用路径为空".to_string())?;
            crate::shell::app_toggle::launch_or_toggle(path)?;
            record_recent(app, state, item);
            Ok(())
        }
        RecentLaunchKind::Binding => match item.binding_type {
            Some(BindingType::App) => {
                let path = item
                    .path
                    .as_deref()
                    .or(Some(item.detail.as_str()))
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "路径为空".to_string())?;
                crate::shell::app_toggle::launch_or_toggle(path)?;
                record_recent(app, state, item);
                Ok(())
            }
            Some(BindingType::Folder) => {
                let path = item
                    .path
                    .as_deref()
                    .or(Some(item.detail.as_str()))
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "路径为空".to_string())?;
                open_target(path)?;
                record_recent(app, state, item);
                Ok(())
            }
            Some(BindingType::Url) => {
                let url = item.detail.trim();
                if url.is_empty() {
                    return Err("URL 为空".into());
                }
                open::that(url).map_err(|e| format!("无法打开: {e}"))?;
                record_recent(app, state, item);
                Ok(())
            }
            Some(BindingType::Action) => {
                let action: ActionId = item
                    .action
                    .ok_or_else(|| "内置操作为空".to_string())?;
                launch_cmd::execute_action(app.clone(), action)?;
                record_recent(app, state, item);
                Ok(())
            }
            None => Err("收藏项类型无效".into()),
        },
    }
}
