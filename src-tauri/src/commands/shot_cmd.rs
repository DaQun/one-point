//! Tauri commands for region screenshot.

use tauri::{AppHandle, Emitter, Manager, State};

use crate::shot::{self, capture, save};
use crate::AppState;

/// Show fullscreen screenshot window and hide main launcher.
#[tauri::command]
pub fn start_screenshot(app: AppHandle) -> Result<(), String> {
    start_screenshot_inner(&app)
}

pub fn start_screenshot_inner(app: &AppHandle) -> Result<(), String> {
    // Hide main so it is not in the capture / does not steal focus.
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.hide();
    }

    let shot = app
        .get_webview_window("screenshot")
        .ok_or_else(|| "截图窗口未创建".to_string())?;

    // Ensure fullscreen / topmost for the overlay.
    let _ = shot.set_always_on_top(true);
    let _ = shot.set_fullscreen(true);
    shot.show().map_err(|e| format!("显示截图窗口失败: {e}"))?;
    shot.set_focus()
        .map_err(|e| format!("聚焦截图窗口失败: {e}"))?;
    // Window is reused (hide/show); React state must return to select mode.
    // Prefer explicit event over focus/show listeners so capture_region re-show
    // does not wipe preview after a successful capture.
    let _ = app.emit("screenshot-reset", ());
    Ok(())
}

/// Hide screenshot window (cancel without capture).
#[tauri::command]
pub fn cancel_screenshot(app: AppHandle) -> Result<(), String> {
    cancel_screenshot_inner(&app)
}

pub fn cancel_screenshot_inner(app: &AppHandle) -> Result<(), String> {
    if let Some(shot) = app.get_webview_window("screenshot") {
        let _ = shot.set_fullscreen(false);
        let _ = shot.hide();
    }
    Ok(())
}

/// Capture physical-pixel region relative to monitor origin → temp PNG path.
///
/// `x,y,w,h` must be physical pixels (frontend should multiply CSS coords by
/// `devicePixelRatio`). V1: `monitor_index` 0 = primary / first enumerated.
///
/// Hides the overlay briefly so GDI BitBlt does not include our mask window.
#[tauri::command]
pub fn capture_region(
    app: AppHandle,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    monitor_index: Option<u32>,
) -> Result<String, String> {
    let shot = app.get_webview_window("screenshot");
    if let Some(ref win) = shot {
        let _ = win.hide();
    }
    // Allow compositor to drop our fullscreen overlay from the frame buffer.
    std::thread::sleep(std::time::Duration::from_millis(50));

    let result =
        capture::capture_region_to_temp_png(x, y, w, h, monitor_index.unwrap_or(0));

    if let Some(ref win) = shot {
        let _ = win.show();
        let _ = win.set_focus();
    }
    result
}

/// Save temp PNG into config dir or optional `dest_dir`. Returns final path.
#[tauri::command]
pub fn save_screenshot(
    state: State<'_, AppState>,
    temp_path: String,
    dest_dir: Option<String>,
) -> Result<String, String> {
    let config = state
        .config
        .lock()
        .map_err(|e| format!("配置锁失败: {e}"))?
        .clone();
    save::save_screenshot(&temp_path, dest_dir.as_deref(), &config)
}

/// Copy image file (PNG) onto the system clipboard as a bitmap.
#[tauri::command]
pub fn copy_image_file_to_clipboard(path: String) -> Result<(), String> {
    shot::copy_image_file_to_clipboard(&path)
}

/// Write PNG bytes from the annotate canvas to a temp file; returns absolute path.
#[tauri::command]
pub fn write_temp_png(bytes: Vec<u8>) -> Result<String, String> {
    shot::write_temp_png(&bytes)
}

/// Close overlay after successful copy/save (same as cancel for window state).
#[tauri::command]
pub fn finish_screenshot(app: AppHandle) -> Result<(), String> {
    cancel_screenshot_inner(&app)
}
