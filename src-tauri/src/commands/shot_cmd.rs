//! Region screenshot — freeze-first pipeline (ShareX / Snipaste style).
//!
//! Coordinate contract with frontend:
//! - Selection is **normalized 0..1** relative to the freeze image / overlay.
//! - Crop maps norms × full-res freeze pixels (never CSS px / devicePixelRatio).
//!
//! Hard capture order (must not reorder):
//! hide → clear WDA → DwmFlush + sleep → GDI freeze → quality check →
//! session store → position/show overlay → emit `screenshot-reset`.
//! Capture failure after retry: clear session, do **not** show overlay, return `Err`.

use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

use crate::shot::{self, capture, save, CaptureBounds, ShotFrameCache};
use crate::AppState;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ScreenshotReset {
    monitor_index: u32,
    freeze_path: String,
    /// Full physical pixel size of the freeze frame (crop ground truth).
    pixel_width: u32,
    pixel_height: u32,
    monitor_count: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfoDto {
    pub index: u32,
    pub width: u32,
    pub height: u32,
    pub left: i32,
    pub top: i32,
}

fn prepare_screenshot_monitor(app: &AppHandle, monitor_index: u32) -> Result<(), String> {
    let monitors = app
        .available_monitors()
        .map_err(|e| format!("读取显示器列表失败: {e}"))?;
    let monitor = monitors
        .get(monitor_index as usize)
        .ok_or_else(|| format!("未找到显示器 {}", monitor_index + 1))?;
    let shot = app
        .get_webview_window("screenshot")
        .ok_or_else(|| "截图窗口未创建".to_string())?;
    let position = monitor.position();
    let size = monitor.size();

    let already_ok = shot
        .outer_position()
        .ok()
        .zip(shot.outer_size().ok())
        .map(|(pos, sz)| {
            (pos.x - position.x).abs() <= 1
                && (pos.y - position.y).abs() <= 1
                && sz.width == size.width
                && sz.height == size.height
        })
        .unwrap_or(false);
    if already_ok {
        return Ok(());
    }

    let _ = shot.set_fullscreen(false);
    shot.set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(
        position.x, position.y,
    )))
    .map_err(|e| format!("移动截图窗口失败: {e}"))?;
    shot.set_size(tauri::Size::Physical(tauri::PhysicalSize::new(
        size.width,
        size.height,
    )))
    .map_err(|e| format!("调整截图窗口大小失败: {e}"))?;
    Ok(())
}

fn monitor_index_at_cursor(app: &AppHandle) -> u32 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

        let mut cursor = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut cursor) } == 0 {
            return 0;
        }
        if let Ok(monitors) = app.available_monitors() {
            for (index, monitor) in monitors.iter().enumerate() {
                let position = monitor.position();
                let size = monitor.size();
                let within_x = i64::from(cursor.x) >= i64::from(position.x)
                    && i64::from(cursor.x) < i64::from(position.x) + i64::from(size.width);
                let within_y = i64::from(cursor.y) >= i64::from(position.y)
                    && i64::from(cursor.y) < i64::from(position.y) + i64::from(size.height);
                if within_x && within_y {
                    return index as u32;
                }
            }
        }
    }
    let _ = app;
    0
}

fn monitor_bounds_at_index(app: &AppHandle, monitor_index: u32) -> Result<CaptureBounds, String> {
    let monitors = app
        .available_monitors()
        .map_err(|e| format!("读取显示器列表失败: {e}"))?;
    let monitor = monitors
        .get(monitor_index as usize)
        .ok_or_else(|| format!("未找到显示器 {}", monitor_index + 1))?;
    let position = monitor.position();
    let size = monitor.size();
    Ok(CaptureBounds {
        left: position.x,
        top: position.y,
        width: size.width,
        height: size.height,
    })
}

#[cfg(windows)]
fn set_exclude_from_capture(win: &WebviewWindow, exclude: bool) {
    const WDA_NONE: u32 = 0;
    const WDA_EXCLUDEFROMCAPTURE: u32 = 0x0000_0011;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowDisplayAffinity;

    let Ok(hwnd) = win.hwnd() else {
        return;
    };
    let hwnd = hwnd.0 as HWND;
    if hwnd.is_null() {
        return;
    }
    unsafe {
        let _ = SetWindowDisplayAffinity(
            hwnd,
            if exclude {
                WDA_EXCLUDEFROMCAPTURE
            } else {
                WDA_NONE
            },
        );
    }
}

#[cfg(not(windows))]
fn set_exclude_from_capture(_win: &WebviewWindow, _exclude: bool) {}

#[cfg(windows)]
fn dwm_flush() {
    use windows_sys::Win32::Graphics::Dwm::DwmFlush;
    if unsafe { DwmFlush() } < 0 {
        std::thread::sleep(Duration::from_millis(16));
    }
}

#[cfg(not(windows))]
fn dwm_flush() {
    std::thread::sleep(Duration::from_millis(16));
}

fn monitor_count(app: &AppHandle) -> u32 {
    app.available_monitors()
        .map(|m| m.len() as u32)
        .unwrap_or(1)
        .max(1)
}

/// Hide app windows, clear WDA, flush compositor, sleep one frame.
fn hide_and_prepare_for_capture(app: &AppHandle, shot: &WebviewWindow) {
    let _ = shot.hide();
    set_exclude_from_capture(shot, false);
    if let Some(main) = app.get_webview_window("main") {
        set_exclude_from_capture(&main, false);
        let _ = main.hide();
    }
    dwm_flush();
    std::thread::sleep(Duration::from_millis(24));
}

/// Capture monitor bounds into session. On failure: clear session and return Chinese Err.
/// Capture layer already retries ROP once; no empty-path soft success.
fn freeze_into_session(
    frame_cache: &ShotFrameCache,
    bounds: CaptureBounds,
) -> Result<(String, u32, u32), String> {
    match capture::capture_monitor_bounds_frame(bounds) {
        Ok(frame) => {
            let path = frame.path.clone();
            let pw = frame.pixel_width;
            let ph = frame.pixel_height;
            if path.trim().is_empty() {
                frame_cache.clear();
                return Err("冻结截图失败：未生成预览路径".into());
            }
            frame_cache.replace(frame);
            Ok((path, pw, ph))
        }
        Err(e) => {
            eprintln!("[FuGuang/浮光] 冻结截图失败: {e}");
            frame_cache.clear();
            Err(e)
        }
    }
}

fn emit_screenshot_reset(shot: &WebviewWindow, reset: ScreenshotReset) {
    let _ = shot.emit("screenshot-reset", reset);
}

/// Freeze monitor → show overlay → emit freeze → keep launcher hidden.
#[tauri::command]
pub fn start_screenshot(app: AppHandle) -> Result<(), String> {
    start_screenshot_inner(&app)
}

pub fn start_screenshot_inner(app: &AppHandle) -> Result<(), String> {
    let t0 = std::time::Instant::now();
    let monitor_index = monitor_index_at_cursor(app);
    let monitor_bounds = monitor_bounds_at_index(app, monitor_index)?;
    let frame_cache = app.state::<ShotFrameCache>();
    frame_cache.begin(monitor_bounds);
    let shot = app
        .get_webview_window("screenshot")
        .ok_or_else(|| "截图窗口未创建".to_string())?;

    hide_and_prepare_for_capture(app, &shot);

    let (freeze_path, pixel_width, pixel_height) =
        match freeze_into_session(&frame_cache, monitor_bounds) {
            Ok(v) => v,
            Err(e) => {
                // Session already cleared; restore UI so user is not stuck on empty desktop.
                abort_screenshot_restore_main(app);
                return Err(e);
            }
        };

    if let Err(e) = prepare_screenshot_monitor(app, monitor_index) {
        abort_screenshot_restore_main(app);
        return Err(e);
    }
    let _ = shot.set_always_on_top(true);
    if let Err(e) = shot.show() {
        abort_screenshot_restore_main(app);
        return Err(format!("显示截图窗口失败: {e}"));
    }
    let _ = shot.set_focus();

    emit_screenshot_reset(
        &shot,
        ScreenshotReset {
            monitor_index,
            freeze_path,
            pixel_width,
            pixel_height,
            monitor_count: monitor_count(app),
        },
    );

    eprintln!("[FuGuang/浮光] start_screenshot done in {:?}", t0.elapsed());
    Ok(())
}

#[tauri::command]
pub fn switch_screenshot_monitor(
    app: AppHandle,
    frame_cache: State<'_, ShotFrameCache>,
    monitor_index: u32,
) -> Result<(), String> {
    let monitor_bounds = monitor_bounds_at_index(&app, monitor_index)?;
    frame_cache.begin(monitor_bounds);
    let shot = app
        .get_webview_window("screenshot")
        .ok_or_else(|| "截图窗口未创建".to_string())?;

    // hide shot → clear affinity → flush/sleep → capture → replace → show → emit
    let _ = shot.hide();
    set_exclude_from_capture(&shot, false);
    if let Some(main) = app.get_webview_window("main") {
        set_exclude_from_capture(&main, false);
    }
    dwm_flush();
    std::thread::sleep(Duration::from_millis(24));

    let (freeze_path, pixel_width, pixel_height) =
        match freeze_into_session(&frame_cache, monitor_bounds) {
            Ok(v) => v,
            Err(e) => {
                // Session already cleared; cancel teardown + re-show main (no hidden UI).
                abort_screenshot_restore_main(&app);
                return Err(e);
            }
        };

    if let Err(e) = prepare_screenshot_monitor(&app, monitor_index) {
        abort_screenshot_restore_main(&app);
        return Err(e);
    }
    let _ = shot.set_always_on_top(true);
    if let Err(e) = shot.show() {
        abort_screenshot_restore_main(&app);
        return Err(format!("显示截图窗口失败: {e}"));
    }
    let _ = shot.set_focus();
    emit_screenshot_reset(
        &shot,
        ScreenshotReset {
            monitor_index,
            freeze_path,
            pixel_width,
            pixel_height,
            monitor_count: monitor_count(&app),
        },
    );
    Ok(())
}

#[tauri::command]
pub fn list_shot_monitors(app: AppHandle) -> Result<Vec<MonitorInfoDto>, String> {
    let monitors = app
        .available_monitors()
        .map_err(|e| format!("读取显示器列表失败: {e}"))?;
    Ok(monitors
        .iter()
        .enumerate()
        .map(|(index, monitor)| {
            let position = monitor.position();
            let size = monitor.size();
            MonitorInfoDto {
                index: index as u32,
                width: size.width,
                height: size.height,
                left: position.x,
                top: position.y,
            }
        })
        .collect())
}

#[tauri::command]
pub fn cancel_screenshot(app: AppHandle) -> Result<(), String> {
    cancel_screenshot_inner(&app)
}

pub fn cancel_screenshot_inner(app: &AppHandle) -> Result<(), String> {
    app.state::<ShotFrameCache>().clear();
    if let Some(shot) = app.get_webview_window("screenshot") {
        set_exclude_from_capture(&shot, false);
        let _ = shot.hide();
    }
    if let Some(main) = app.get_webview_window("main") {
        set_exclude_from_capture(&main, false);
    }
    Ok(())
}

/// After hide for capture, if freeze/prepare/show fails: clear session, hide shot,
/// clear WDA, and best-effort re-show `main` so the user is not left on an empty desktop.
/// Does **not** show the screenshot overlay (no broken empty freeze).
fn abort_screenshot_restore_main(app: &AppHandle) {
    let _ = cancel_screenshot_inner(app);
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.show();
    }
}

/// Pull a number from a JSON object under any of the given keys.
fn json_f64(obj: &serde_json::Map<String, serde_json::Value>, keys: &[&str]) -> Option<f64> {
    for key in keys {
        if let Some(v) = obj.get(*key) {
            if let Some(n) = v.as_f64() {
                return Some(n);
            }
            if let Some(n) = v.as_i64() {
                return Some(n as f64);
            }
            if let Some(n) = v.as_u64() {
                return Some(n as f64);
            }
            if let Some(s) = v.as_str() {
                if let Ok(n) = s.parse::<f64>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

/// Parse selection from a flexible JSON object (normalized only; no freezePath).
fn parse_norm_payload(payload: &serde_json::Value) -> Result<(f64, f64, f64, f64), String> {
    let obj = payload
        .as_object()
        .ok_or_else(|| format!("截图参数无效（需要对象）: {payload}"))?;

    let x = json_f64(obj, &["nx", "normX", "norm_x", "x"]);
    let y = json_f64(obj, &["ny", "normY", "norm_y", "y"]);
    let w = json_f64(obj, &["nw", "normW", "norm_w", "w", "width"]);
    let h = json_f64(obj, &["nh", "normH", "norm_h", "h", "height"]);

    let (x, y, w, h) = match (x, y, w, h) {
        (Some(x), Some(y), Some(w), Some(h)) => (x, y, w, h),
        _ => {
            return Err(format!("截图参数无效（缺坐标）payload={payload}"));
        }
    };

    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() {
        return Err(format!("截图参数无效（非数字）x={x} y={y} w={w} h={h}"));
    }
    if w <= 0.0 || h <= 0.0 {
        return Err(format!("选区太小 w={w} h={h}（payload={payload}）"));
    }

    Ok((x, y, w, h))
}

/// Crop freeze frame from session memory (normalized 0..1 only).
///
/// Accepts either flat args via a JSON object payload `{ nx, ny, nw, nh }`
/// (current FE) or the same keys under aliases. No freezePath required.
#[tauri::command]
pub fn crop_screenshot_region(
    frame_cache: State<'_, ShotFrameCache>,
    payload: serde_json::Value,
) -> Result<String, String> {
    eprintln!("[FuGuang/浮光] crop_screenshot_region raw={payload}");
    let (x, y, w, h) = parse_norm_payload(&payload)?;
    frame_cache.crop_normalized(x, y, w, h)
}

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

#[tauri::command]
pub fn copy_image_file_to_clipboard(path: String) -> Result<(), String> {
    shot::copy_image_file_to_clipboard(&path)
}

#[tauri::command]
pub fn write_temp_png(bytes: Vec<u8>) -> Result<String, String> {
    shot::write_temp_png(&bytes)
}

#[tauri::command]
pub fn finish_screenshot(app: AppHandle) -> Result<(), String> {
    cancel_screenshot_inner(&app)
}
