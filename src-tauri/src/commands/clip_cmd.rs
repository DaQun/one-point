//! Tauri commands for clipboard history.

use std::sync::atomic::Ordering;

use tauri::{AppHandle, Manager, State};

use crate::clip::paste::{self, PasteResult};
use crate::clip::store::{ClipItem, ClipKind};
use crate::clip::watcher::{self, ClipRuntime};
use crate::shell::hotkeys;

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
pub fn is_clip_paused(runtime: State<'_, ClipRuntime>) -> Result<bool, String> {
    Ok(runtime.paused.load(Ordering::SeqCst))
}

#[tauri::command]
pub fn copy_clip_to_clipboard(
    runtime: State<'_, ClipRuntime>,
    id: String,
) -> Result<(), String> {
    write_clip_to_system(&runtime, &id)
}

/// Copy item to system clipboard, hide panel, restore previous app, SendInput Ctrl+V.
/// On paste failure still returns Ok with `mode: "copied_only"`.
#[tauri::command]
pub fn paste_clip(
    app: AppHandle,
    runtime: State<'_, ClipRuntime>,
    id: String,
) -> Result<PasteResult, String> {
    // 1) Put content on system clipboard first (hard failure → Err).
    write_clip_to_system(&runtime, &id)?;

    // 2) Capture our HWND so paste logic can skip our window in Z-order.
    let our_hwnd = main_window_hwnd(&app);

    // 3) Hide launcher so the previous app can take focus.
    hotkeys::hide_panel(&app);

    // 4) Activate previous HWND + Ctrl+V; fallback message when input fails.
    Ok(paste::paste_to_previous_app(our_hwnd))
}

fn write_clip_to_system(runtime: &ClipRuntime, id: &str) -> Result<(), String> {
    let item = {
        let store = runtime
            .store
            .lock()
            .map_err(|e| format!("剪贴锁失败: {e}"))?;
        store
            .get(id)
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

fn main_window_hwnd(app: &AppHandle) -> Option<isize> {
    let window = app.get_webview_window("main")?;
    window.hwnd().ok().map(|h| h.0 as isize)
}
