//! Region screenshot — freeze-first pipeline (ShareX / Snipaste style).
//!
//! Coordinate contract with frontend:
//! - Selection is **normalized 0..1** relative to the freeze image / overlay.
//! - Crop maps norms × full-res freeze pixels (never CSS px / devicePixelRatio).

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
    /// Top-level windows on this monitor, **normalized 0..1** rects.
    snap_windows: Vec<NormRectDto>,
}

/// Normalized rect (0..1) relative to the active monitor / freeze image.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NormRectDto {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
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

fn freeze_or_retry(frame_cache: &ShotFrameCache, bounds: CaptureBounds) -> (String, u32, u32) {
    match capture::capture_monitor_bounds_frame(bounds) {
        Ok(frame) => {
            let path = frame.path.clone();
            let pw = frame.pixel_width;
            let ph = frame.pixel_height;
            frame_cache.replace(frame);
            (path, pw, ph)
        }
        Err(e) => {
            eprintln!("[FuGuang/浮光] 冻结截图失败: {e}");
            dwm_flush();
            match capture::capture_monitor_bounds_frame(bounds) {
                Ok(frame) => {
                    let path = frame.path.clone();
                    let pw = frame.pixel_width;
                    let ph = frame.pixel_height;
                    frame_cache.replace(frame);
                    (path, pw, ph)
                }
                Err(retry_error) => {
                    eprintln!("[FuGuang/浮光] 冻结截图重试失败，将使用实时捕获: {retry_error}");
                    (
                        String::new(),
                        bounds.width.max(1),
                        bounds.height.max(1),
                    )
                }
            }
        }
    }
}

fn emit_screenshot_reset(shot: &WebviewWindow, reset: ScreenshotReset) {
    let _ = shot.emit("screenshot-reset", reset);
}

fn collect_snap_windows(app: &AppHandle, bounds: CaptureBounds) -> Vec<NormRectDto> {
    #[cfg(windows)]
    {
        collect_snap_windows_win(app, bounds)
    }
    #[cfg(not(windows))]
    {
        let _ = (app, bounds);
        Vec::new()
    }
}

#[cfg(windows)]
fn phys_to_norm(bounds: CaptureBounds, x: i32, y: i32, w: u32, h: u32) -> NormRectDto {
    let bw = bounds.width.max(1) as f64;
    let bh = bounds.height.max(1) as f64;
    NormRectDto {
        x: (x as f64 / bw).clamp(0.0, 1.0),
        y: (y as f64 / bh).clamp(0.0, 1.0),
        w: (w as f64 / bw).clamp(0.0, 1.0),
        h: (h as f64 / bh).clamp(0.0, 1.0),
    }
}

#[cfg(windows)]
fn collect_snap_windows_win(app: &AppHandle, bounds: CaptureBounds) -> Vec<NormRectDto> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowLongW, GetWindowRect, GetWindowTextLengthW, IsIconic,
        IsWindowVisible, GWL_EXSTYLE, GWL_STYLE, WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TRANSPARENT, WS_VISIBLE,
    };

    struct EnumState {
        bounds: CaptureBounds,
        skip: Vec<isize>,
        out: Vec<NormRectDto>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let state = &mut *(lparam as *mut EnumState);
        if state.out.len() >= 64 {
            return 0;
        }
        if hwnd.is_null() {
            return 1;
        }
        if state.skip.contains(&(hwnd as isize)) {
            return 1;
        }
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        if style & WS_CHILD != 0 || style & WS_VISIBLE == 0 {
            return 1;
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TRANSPARENT != 0 {
            return 1;
        }
        if ex & WS_EX_NOACTIVATE != 0 && ex & WS_EX_TOOLWINDOW != 0 {
            return 1;
        }
        if ex & WS_EX_TOOLWINDOW != 0 && GetWindowTextLengthW(hwnd) == 0 {
            return 1;
        }

        let mut class_buf = [0u16; 64];
        let class_len = GetClassNameW(hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32);
        if class_len > 0 {
            let class = String::from_utf16_lossy(&class_buf[..class_len as usize]);
            if matches!(
                class.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return 1;
            }
        }

        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return 1;
        }
        let left = rect.left.max(state.bounds.left);
        let top = rect.top.max(state.bounds.top);
        let right = rect
            .right
            .min(state.bounds.left.saturating_add(state.bounds.width as i32));
        let bottom = rect
            .bottom
            .min(state.bounds.top.saturating_add(state.bounds.height as i32));
        if right - left < 8 || bottom - top < 8 {
            return 1;
        }
        let rw = (right - left) as u32;
        let rh = (bottom - top) as u32;
        if rw >= state.bounds.width.saturating_sub(2) && rh >= state.bounds.height.saturating_sub(2)
        {
            return 1;
        }

        state.out.push(phys_to_norm(
            state.bounds,
            left - state.bounds.left,
            top - state.bounds.top,
            rw,
            rh,
        ));
        1
    }

    let skip: Vec<isize> = ["main", "screenshot"]
        .iter()
        .filter_map(|label| {
            app.get_webview_window(label)
                .and_then(|w| w.hwnd().ok())
                .map(|h| h.0 as isize)
        })
        .collect();

    let mut state = EnumState {
        bounds,
        skip,
        out: Vec::with_capacity(32),
    };
    unsafe {
        EnumWindows(Some(enum_proc), &mut state as *mut EnumState as LPARAM);
    }
    state.out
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
    let main = app.get_webview_window("main");

    // Hard-hide our windows before GDI freeze.
    let _ = shot.hide();
    if let Some(ref m) = main {
        set_exclude_from_capture(m, false);
        let _ = m.hide();
    }
    set_exclude_from_capture(&shot, false);
    dwm_flush();
    std::thread::sleep(Duration::from_millis(16));

    let (freeze_path, pixel_width, pixel_height) = freeze_or_retry(&frame_cache, monitor_bounds);
    let snap_windows = collect_snap_windows(app, monitor_bounds);

    prepare_screenshot_monitor(app, monitor_index)?;
    let _ = shot.set_always_on_top(true);

    set_exclude_from_capture(&shot, true);
    shot.show().map_err(|e| format!("显示截图窗口失败: {e}"))?;
    let _ = shot.set_focus();

    emit_screenshot_reset(
        &shot,
        ScreenshotReset {
            monitor_index,
            freeze_path,
            pixel_width,
            pixel_height,
            monitor_count: monitor_count(app),
            snap_windows,
        },
    );

    if let Some(ref m) = main {
        set_exclude_from_capture(m, false);
    }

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

    let _ = shot.hide();
    set_exclude_from_capture(&shot, false);
    dwm_flush();
    std::thread::sleep(Duration::from_millis(16));

    let (freeze_path, pixel_width, pixel_height) = freeze_or_retry(&frame_cache, monitor_bounds);
    let snap_windows = collect_snap_windows(&app, monitor_bounds);

    prepare_screenshot_monitor(&app, monitor_index)?;
    let _ = shot.set_always_on_top(true);
    set_exclude_from_capture(&shot, true);
    shot.show().map_err(|e| format!("显示截图窗口失败: {e}"))?;
    let _ = shot.set_focus();
    emit_screenshot_reset(
        &shot,
        ScreenshotReset {
            monitor_index,
            freeze_path,
            pixel_width,
            pixel_height,
            monitor_count: monitor_count(&app),
            snap_windows,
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

fn json_string(obj: &serde_json::Map<String, serde_json::Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(v) = obj.get(*key) {
            if let Some(s) = v.as_str() {
                let t = s.trim();
                if !t.is_empty() {
                    return Some(t.to_string());
                }
            }
        }
    }
    None
}

/// Parse selection from a flexible JSON object.
/// Prefers normalized `nx/ny/nw/nh`; also accepts `x/y/w/h`, `normX…`, `regionX…`.
fn parse_region_payload(payload: &serde_json::Value) -> Result<(String, f64, f64, f64, f64), String> {
    let obj = payload
        .as_object()
        .ok_or_else(|| format!("截图参数无效（需要对象）: {payload}"))?;

    let freeze_path = json_string(obj, &["freezePath", "freeze_path", "path"]).unwrap_or_default();

    let x = json_f64(obj, &["nx", "normX", "norm_x", "regionX", "region_x", "x"]);
    let y = json_f64(obj, &["ny", "normY", "norm_y", "regionY", "region_y", "y"]);
    let w = json_f64(obj, &["nw", "normW", "norm_w", "regionW", "region_w", "w", "width"]);
    let h = json_f64(obj, &["nh", "normH", "norm_h", "regionH", "region_h", "h", "height"]);

    let (x, y, w, h) = match (x, y, w, h) {
        (Some(x), Some(y), Some(w), Some(h)) => (x, y, w, h),
        _ => {
            return Err(format!(
                "截图参数无效（缺坐标）payload={payload}"
            ));
        }
    };

    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() {
        return Err(format!("截图参数无效（非数字）x={x} y={y} w={w} h={h}"));
    }
    if w <= 0.0 || h <= 0.0 {
        return Err(format!("选区太小 w={w} h={h}（payload={payload}）"));
    }

    Ok((freeze_path, x, y, w, h))
}

/// Crop freeze frame.
///
/// Frontend must call: `invoke("crop_screenshot_region", { payload: { freezePath, nx, ny, nw, nh } })`.
/// Values are normalized 0..1; if any component is clearly > 1 they are treated as
/// physical pixels of the freeze image (auto fallback).
#[tauri::command]
pub fn crop_screenshot_region(
    frame_cache: State<'_, ShotFrameCache>,
    payload: serde_json::Value,
) -> Result<String, String> {
    eprintln!("[FuGuang/浮光] crop_screenshot_region raw={payload}");
    let (path_in, x, y, w, h) = parse_region_payload(&payload)?;
    let path = if path_in.is_empty() {
        frame_cache.freeze_path().unwrap_or_default()
    } else {
        path_in
    };
    if path.is_empty() && frame_cache.freeze_path().is_none() {
        return Err("冻结路径为空".into());
    }
    frame_cache.crop_normalized(&path, x, y, w, h)
}

/// Live capture fallback removed (screenshot rewrite Task 2).
/// Kept as a registered command stub so old frontends get a clear error.
#[tauri::command]
pub fn capture_region(
    _app: AppHandle,
    _frame_cache: State<'_, ShotFrameCache>,
    _payload: serde_json::Value,
) -> Result<String, String> {
    Err("实时区域捕获已移除，请使用冻结截图流程".into())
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
