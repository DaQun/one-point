//! Tauri commands for clipboard history.

use std::sync::atomic::Ordering;

use tauri::State;

use crate::clip::store::{ClipItem, ClipKind};
use crate::clip::watcher::{self, ClipRuntime};

#[tauri::command]
pub fn list_clips(
    runtime: State<'_, ClipRuntime>,
    filter: Option<String>,
    query: Option<String>,
) -> Result<Vec<ClipItem>, String> {
    let store = runtime
        .store
        .lock()
        .map_err(|e| format!("剪贴锁失败: {e}"))?;
    let filter = filter.unwrap_or_else(|| "all".into());
    let query = query.unwrap_or_default();
    Ok(store.list(&filter, &query))
}

#[tauri::command]
pub fn toggle_favorite(
    runtime: State<'_, ClipRuntime>,
    id: String,
) -> Result<bool, String> {
    let mut store = runtime
        .store
        .lock()
        .map_err(|e| format!("剪贴锁失败: {e}"))?;
    store.toggle_favorite(&id)
}

#[tauri::command]
pub fn delete_clip(runtime: State<'_, ClipRuntime>, id: String) -> Result<(), String> {
    let mut store = runtime
        .store
        .lock()
        .map_err(|e| format!("剪贴锁失败: {e}"))?;
    store.delete(&id)
}

#[tauri::command]
pub fn clear_clips(
    runtime: State<'_, ClipRuntime>,
    keep_favorites: Option<bool>,
) -> Result<(), String> {
    let mut store = runtime
        .store
        .lock()
        .map_err(|e| format!("剪贴锁失败: {e}"))?;
    store.clear(keep_favorites.unwrap_or(false))
}

#[tauri::command]
pub fn set_clip_paused(runtime: State<'_, ClipRuntime>, paused: bool) -> Result<(), String> {
    runtime.paused.store(paused, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
pub fn copy_clip_to_clipboard(
    runtime: State<'_, ClipRuntime>,
    id: String,
) -> Result<(), String> {
    let item = {
        let store = runtime
            .store
            .lock()
            .map_err(|e| format!("剪贴锁失败: {e}"))?;
        store
            .get(&id)
            .cloned()
            .ok_or_else(|| format!("未找到剪贴项: {id}"))?
    };

    // Write first; only suppress the watcher echo after a successful write so a
    // failed copy does not drop the next real clipboard change.
    let result = match item.kind {
        ClipKind::Text => {
            let text = item
                .text
                .as_deref()
                .ok_or_else(|| "文本内容为空".to_string())?;
            watcher::set_clipboard_text(text)
        }
        ClipKind::Image => {
            let path = item
                .image_path
                .as_deref()
                .ok_or_else(|| "图片路径为空".to_string())?;
            watcher::set_clipboard_image_from_png_path(path)
        }
        ClipKind::File => {
            let paths = item
                .file_paths
                .as_ref()
                .ok_or_else(|| "文件列表为空".to_string())?;
            watcher::set_clipboard_files(paths)
        }
    };
    if result.is_ok() {
        runtime.set_ignore_next();
    }
    result
}
