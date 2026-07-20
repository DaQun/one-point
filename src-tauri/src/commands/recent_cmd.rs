use tauri::State;

use crate::core::model::{RecentLaunch, RecentLaunchKind};
use crate::{core::recent_io, AppState};

fn lock_err(e: impl std::fmt::Display) -> String {
    format!("最近记录锁失败: {e}")
}

#[tauri::command]
pub fn get_recent_launches(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<RecentLaunch>, String> {
    let limit = limit.unwrap_or(5).clamp(1, 8);
    let mut items = {
        let guard = state.recent.lock().map_err(lock_err)?;
        recent_io::recent_items(&guard, 8)
    };

    if let Ok(config) = state.config.lock() {
        items = items
            .into_iter()
            .filter_map(|item| {
                if item.kind == RecentLaunchKind::App {
                    return Some(item);
                }
                let launched_at = item.launched_at;
                let key = item.key.as_deref()?;
                let binding = config.binding_for_key(key)?;
                let mut current = recent_io::binding_recent_launch(binding);
                current.launched_at = launched_at;
                Some(current)
            })
            .collect();
    }

    items.truncate(limit);
    Ok(items)
}
