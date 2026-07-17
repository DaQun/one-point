//! Region screenshot — freeze-first pipeline (ShareX / Snipaste / WeChat style).
//!
//! **Capture geometry sources:**
//! - Monitor list / cursor monitor / freeze frame → `xcap::Monitor`
//! - Window snap targets and real front-to-back order → Win32 `EnumWindows`
//! - Overlay chrome → Win32 (WDA exclude, topmost HWND)
//!
//! Coordinate contract with frontend:
//! - Selection is **normalized 0..1** relative to the freeze image / overlay.
//! - Crop maps norms × full-res freeze pixels (never CSS px / devicePixelRatio).
//!
//! Hard capture order (Scheme B — freeze before black flash):
//! 1. Enumerate snap windows via Win32 while desktop Z-order is still valid
//! 2. Keep main painted but WDA-exclude it (+ hide shot if any)
//! 3. **xcap::Monitor** freeze of cursor monitor — user still sees real desktop
//! 4. Show freeze overlay TOPMOST with freeze already in session
//! 5. Hide main under overlay (no lower-window flash)
//! 6. emit `screenshot-reset` so webview paints freeze immediately
//!
//! Capture failure: clear session, do not show broken overlay, restore main.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

use crate::shell::hotkeys;
use crate::shot::{
    self, capture, save, CaptureBounds, NormRectDto, ShotFrameCache, ShotSessionDto,
};
use crate::AppState;

static SCREENSHOT_TRANSITION: Mutex<()> = Mutex::new(());
static SCREENSHOT_STARTING: AtomicBool = AtomicBool::new(false);

fn lock_screenshot_transition() -> Result<MutexGuard<'static, ()>, String> {
    SCREENSHOT_TRANSITION
        .lock()
        .map_err(|e| format!("截图流程锁失败: {e}"))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ScreenshotReset {
    monitor_index: u32,
    freeze_path: String,
    /// Full physical pixel size of the freeze frame (crop ground truth).
    pixel_width: u32,
    pixel_height: u32,
    monitor_count: u32,
    /// Visible top-level windows on this monitor, normalized and front to back.
    snap_windows: Vec<NormRectDto>,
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

#[cfg(windows)]
fn native_window_matches_rect(win: &WebviewWindow, bounds: CaptureBounds) -> bool {
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

    let Ok(hwnd_raw) = win.hwnd() else {
        return false;
    };
    let hwnd = hwnd_raw.0 as HWND;
    if hwnd.is_null() {
        return false;
    }

    let mut client = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if unsafe { GetClientRect(hwnd, &mut client) } == 0 {
        return false;
    }
    let mut origin = POINT { x: 0, y: 0 };
    if unsafe { ClientToScreen(hwnd, &mut origin) } == 0 {
        return false;
    }

    let width = client.right.saturating_sub(client.left) as u32;
    let height = client.bottom.saturating_sub(client.top) as u32;
    (origin.x - bounds.left).abs() <= 1
        && (origin.y - bounds.top).abs() <= 1
        && width.abs_diff(bounds.width) <= 1
        && height.abs_diff(bounds.height) <= 1
}

#[cfg(not(windows))]
fn native_window_matches_rect(_win: &WebviewWindow, _bounds: CaptureBounds) -> bool {
    false
}

#[cfg(windows)]
#[allow(dead_code)]
fn set_window_physical_rect_exact(
    win: &WebviewWindow,
    bounds: CaptureBounds,
) -> Result<(), String> {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE};

    let hwnd_raw = win
        .hwnd()
        .map_err(|e| format!("读取截图窗口句柄失败: {e}"))?;
    let hwnd = hwnd_raw.0 as HWND;
    if hwnd.is_null() {
        return Err("截图窗口句柄无效".into());
    }

    let ok = unsafe {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            bounds.left,
            bounds.top,
            bounds.width as i32,
            bounds.height as i32,
            SWP_NOACTIVATE,
        )
    };
    if ok == 0 {
        return Err("Win32 调整截图窗口位置失败".into());
    }
    if !native_window_matches_rect(win, bounds) {
        return Err(format!(
            "截图窗口未贴合显示器边界：期望 {}x{}@({}, {})",
            bounds.width, bounds.height, bounds.left, bounds.top
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
#[allow(dead_code)]
fn set_window_physical_rect_exact(
    _win: &WebviewWindow,
    _bounds: CaptureBounds,
) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
fn set_window_client_rect_exact(win: &WebviewWindow, bounds: CaptureBounds) -> Result<(), String> {
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowRect, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE,
    };

    let hwnd_raw = win
        .hwnd()
        .map_err(|e| format!("read screenshot window handle failed: {e}"))?;
    let hwnd = hwnd_raw.0 as HWND;
    if hwnd.is_null() {
        return Err("invalid screenshot window handle".into());
    }

    let mut outer_left = bounds.left;
    let mut outer_top = bounds.top;
    let mut outer_width = bounds.width as i32;
    let mut outer_height = bounds.height as i32;

    for _ in 0..3 {
        let ok = unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                outer_left,
                outer_top,
                outer_width.max(1),
                outer_height.max(1),
                SWP_NOACTIVATE,
            )
        };
        if ok == 0 {
            return Err("Win32 SetWindowPos failed".into());
        }
        if native_window_matches_rect(win, bounds) {
            return Ok(());
        }

        let mut window = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let mut client = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let mut client_origin = POINT { x: 0, y: 0 };
        let measured = unsafe {
            GetWindowRect(hwnd, &mut window) != 0
                && GetClientRect(hwnd, &mut client) != 0
                && ClientToScreen(hwnd, &mut client_origin) != 0
        };
        if !measured {
            break;
        }

        let window_width = window.right.saturating_sub(window.left);
        let window_height = window.bottom.saturating_sub(window.top);
        let client_width = client.right.saturating_sub(client.left);
        let client_height = client.bottom.saturating_sub(client.top);

        outer_left = window.left + (bounds.left - client_origin.x);
        outer_top = window.top + (bounds.top - client_origin.y);
        outer_width = window_width + (bounds.width as i32 - client_width);
        outer_height = window_height + (bounds.height as i32 - client_height);
    }

    if !native_window_matches_rect(win, bounds) {
        return Err(format!(
            "screenshot client rect did not match monitor: expected {}x{}@({}, {})",
            bounds.width, bounds.height, bounds.left, bounds.top
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
fn set_window_client_rect_exact(
    _win: &WebviewWindow,
    _bounds: CaptureBounds,
) -> Result<(), String> {
    Ok(())
}

/// Place the screenshot webview on the same physical rect as xcap monitor geometry.
fn prepare_screenshot_monitor(app: &AppHandle, monitor_index: u32) -> Result<(), String> {
    let bounds = shot::monitor_bounds_at_index(monitor_index)?;
    let shot = app
        .get_webview_window("screenshot")
        .ok_or_else(|| "截图窗口未创建".to_string())?;

    if native_window_matches_rect(&shot, bounds) {
        return Ok(());
    }

    let _ = shot.set_fullscreen(false);
    shot.set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(
        bounds.left,
        bounds.top,
    )))
    .map_err(|e| format!("移动截图窗口失败: {e}"))?;
    set_window_client_rect_exact(&shot, bounds)?;
    shot.set_size(tauri::Size::Physical(tauri::PhysicalSize::new(
        bounds.width,
        bounds.height,
    )))
    .map_err(|e| format!("调整截图窗口大小失败: {e}"))?;
    set_window_client_rect_exact(&shot, bounds)?;
    Ok(())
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

fn monitor_count() -> u32 {
    shot::xcap_monitor_count()
}

/// Force screenshot overlay to HWND_TOPMOST + foreground so hiding main does not
/// hand activation to the next z-order app (which causes a visible flash).
#[cfg(windows)]
fn force_overlay_topmost_foreground(shot: &WebviewWindow) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
        SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_SHOWWINDOW, SW_SHOWNA,
    };

    let Ok(hwnd_raw) = shot.hwnd() else {
        return;
    };
    let hwnd = hwnd_raw.0 as HWND;
    if hwnd.is_null() {
        return;
    }

    unsafe {
        // Show without activating first, pin TOPMOST, then claim foreground.
        ShowWindow(hwnd, SW_SHOWNA);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOACTIVATE,
        );

        let fg = GetForegroundWindow();
        if fg == hwnd {
            return;
        }

        let mut fg_pid: u32 = 0;
        let fg_tid = GetWindowThreadProcessId(fg, &mut fg_pid);
        let cur_tid = GetCurrentThreadId();
        let attached = !fg.is_null() && fg_tid != 0 && fg_tid != cur_tid;
        if attached {
            let _ = AttachThreadInput(fg_tid, cur_tid, 1);
        }

        BringWindowToTop(hwnd);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
        let _ = SetForegroundWindow(hwnd);

        if attached {
            let _ = AttachThreadInput(fg_tid, cur_tid, 0);
        }
    }
}

#[cfg(not(windows))]
fn force_overlay_topmost_foreground(_shot: &WebviewWindow) {}

/// Reveal the already-preloaded overlay without changing foreground activation.
#[cfg(windows)]
fn show_overlay_topmost_noactivate(shot: &WebviewWindow) -> Result<(), String> {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_SHOWWINDOW, SW_SHOWNA,
    };

    let hwnd_raw = shot
        .hwnd()
        .map_err(|e| format!("读取截图窗口句柄失败: {e}"))?;
    let hwnd = hwnd_raw.0 as HWND;
    if hwnd.is_null() {
        return Err("截图窗口句柄无效".into());
    }

    unsafe {
        ShowWindow(hwnd, SW_SHOWNA);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOACTIVATE,
        );
    }
    Ok(())
}

#[cfg(not(windows))]
fn show_overlay_topmost_noactivate(shot: &WebviewWindow) -> Result<(), String> {
    shot.show().map_err(|e| format!("显示截图窗口失败: {e}"))
}

/// Hide the reusable screenshot window and verify the operation completed.
///
/// The native call is a fallback for cases where the topmost WebView window
/// ignores a framework hide request during a compositor transition.
fn hide_screenshot_overlay(shot: &WebviewWindow) -> Result<(), String> {
    // Keep the WebView tree hidden across reuse. The next freeze image releases
    // this guard from img.onload, so an old screenshot can never flash on reopen.
    let _ = shot.eval(
        r#"try{var root=document.getElementById('root');if(root){root.style.visibility='hidden';}}catch(e){}"#,
    );

    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
        if let Ok(hwnd_raw) = shot.hwnd() {
            let hwnd = hwnd_raw.0 as HWND;
            if !hwnd.is_null() {
                unsafe {
                    ShowWindow(hwnd, SW_HIDE);
                }
            }
        }
    }

    let hide_error = shot.hide().err();
    match shot.is_visible() {
        Ok(false) => Ok(()),
        Ok(true) => Err(hide_error
            .map(|e| format!("隐藏截图窗口失败: {e}"))
            .unwrap_or_else(|| "隐藏截图窗口失败：窗口仍然可见".to_string())),
        Err(e) => {
            if let Some(hide_error) = hide_error {
                Err(format!("隐藏截图窗口失败: {hide_error}; 状态检查失败: {e}"))
            } else {
                Err(format!("检查截图窗口状态失败: {e}"))
            }
        }
    }
}

/// Hide main under an already-shown topmost cover without activating other apps.
fn hide_main_under_cover(app: &AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        set_exclude_from_capture(&main, false);
        let _ = main.set_always_on_top(false);
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::HWND;
            use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
            if let Ok(hwnd_raw) = main.hwnd() {
                let hwnd = hwnd_raw.0 as HWND;
                if !hwnd.is_null() {
                    unsafe {
                        ShowWindow(hwnd, SW_HIDE);
                    }
                }
            }
        }
        let _ = main.hide();
    }
    // Keep summon-toggle state in sync (we hid main ourselves).
    hotkeys::mark_panel_closed();
}

/// Reveal a preloaded full-screen freeze, then hide main under it.
fn present_cover_and_hide_main(
    app: &AppHandle,
    shot: &WebviewWindow,
    monitor_index: u32,
) -> Result<(), String> {
    prepare_screenshot_monitor(app, monitor_index)?;
    #[cfg(windows)]
    {
        let _ = shot.set_background_color(Some(tauri::window::Color(0, 0, 0, 255)));
    }
    let _ = shot.set_always_on_top(true);
    show_overlay_topmost_noactivate(shot)?;
    // Let DWM commit the already-loaded freeze before removing main.
    dwm_flush();
    hide_main_under_cover(app);
    // Claim input once, after the freeze fully covers the desktop.
    force_overlay_topmost_foreground(shot);
    let _ = shot.set_focus();
    Ok(())
}

/// Exclude the cover from GDI capture (user still sees the cover; grab sees desktop under it).
fn prepare_cover_for_capture(shot: &WebviewWindow) {
    set_exclude_from_capture(shot, true);
    dwm_flush();
    std::thread::sleep(Duration::from_millis(16));
}

fn clear_exclude_on_app_windows(app: &AppHandle, shot: Option<&WebviewWindow>) {
    if let Some(shot) = shot {
        set_exclude_from_capture(shot, false);
    }
    if let Some(main) = app.get_webview_window("main") {
        set_exclude_from_capture(&main, false);
    }
}

/// Capture monitor via **xcap** without mutating the active session.
fn capture_freeze(monitor_index: u32) -> Result<capture::CapturedFrame, String> {
    match capture::capture_monitor_index_frame(monitor_index) {
        Ok(frame) => {
            if frame.path.trim().is_empty() {
                return Err("冻结截图失败：未生成预览路径".into());
            }
            Ok(frame)
        }
        Err(e) => {
            eprintln!("[FuGuang/浮光] 冻结截图失败: {e}");
            Err(e)
        }
    }
}

fn emit_screenshot_reset(app: &AppHandle, shot: &WebviewWindow, reset: ScreenshotReset) {
    // Emit to the screenshot window AND app-wide so the frontend never misses it.
    if let Err(e) = shot.emit("screenshot-reset", &reset) {
        eprintln!("[FuGuang/浮光] shot.emit screenshot-reset failed: {e}");
    }
    if let Err(e) = app.emit("screenshot-reset", &reset) {
        eprintln!("[FuGuang/浮光] app.emit screenshot-reset failed: {e}");
    }
}

/// Hover-only green box via WebView `eval` (reliable even when React is slow).
/// **pointer-events:none** — clicks/drags stay with React.
/// Stores `__fugangLastHoverSnap` = the exact rect currently painted (green box).
/// React **must** commit that rect on click so painted box === selected box.
/// Teardown removes the entire DOM so no residual 2×4 stamp can remain.
fn inject_native_snap_layer(shot: &WebviewWindow, reset: &ScreenshotReset) {
    let snaps_json = match serde_json::to_string(&reset.snap_windows) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[FuGuang/浮光] snap json serialize failed: {e}");
            return;
        }
    };
    let n = reset.snap_windows.len();

    let script = format!(
        r#"(function(){{
  try {{
    if (window.__fugangSnapLocked) return;
    var snaps = {snaps_json};
    window.__fugangSnapList = snaps;
    window.__fugangLastHoverSnap = null;

    if (window.__fugangSnapMove) {{
      window.removeEventListener('mousemove', window.__fugangSnapMove, true);
      window.__fugangSnapMove = null;
    }}
    var old = document.getElementById('fugang-native-snap');
    if (old) old.remove();
    var oldBox = document.getElementById('fugang-native-snap-box');
    if (oldBox) oldBox.remove();
    var oldChip = document.getElementById('fugang-native-snap-chip');
    if (oldChip) oldChip.remove();

    var root = document.createElement('div');
    root.id = 'fugang-native-snap';
    root.style.cssText = 'position:fixed;inset:0;z-index:2147483000;pointer-events:none;background:transparent;';

    var box = document.createElement('div');
    box.id = 'fugang-native-snap-box';
    box.style.cssText = 'position:absolute;box-sizing:border-box;display:none;left:0;top:0;width:0;height:0;border:3px solid #00ff6a;background:rgba(0,255,106,0.08);box-shadow:0 0 0 9999px rgba(0,0,0,0.55),0 0 16px rgba(0,255,106,0.55);pointer-events:none;';
    root.appendChild(box);

    var chip = document.createElement('div');
    chip.id = 'fugang-native-snap-chip';
    chip.style.cssText = 'position:absolute;display:none;padding:3px 8px;border-radius:3px;background:rgba(0,0,0,0.78);color:#fff;font:12px/1.3 system-ui,sans-serif;pointer-events:none;white-space:nowrap;';
    root.appendChild(chip);

    function hit(nx, ny) {{
      for (var i = 0; i < snaps.length; i++) {{
        var r = snaps[i];
        if (!r || r.w < 0.02 || r.h < 0.02) continue;
        if (nx >= r.x && ny >= r.y && nx <= r.x + r.w && ny <= r.y + r.h) return r;
      }}
      return null;
    }}
    window.__fugangHitSnap = hit;

    var lastKey = '';
    function paint(r) {{
      if (!r || r.w < 0.02 || r.h < 0.02) {{
        window.__fugangLastHoverSnap = null;
        box.style.display = 'none';
        box.style.left = '0';
        box.style.top = '0';
        box.style.width = '0';
        box.style.height = '0';
        box.style.border = 'none';
        box.style.boxShadow = 'none';
        chip.style.display = 'none';
        chip.textContent = '';
        lastKey = '';
        return;
      }}
      var iw = Math.max(1, window.innerWidth || 1);
      var ih = Math.max(1, window.innerHeight || 1);
      if (r.w * iw < 16 || r.h * ih < 16) {{
        paint(null);
        return;
      }}
      // Exact rect currently shown as the green box — React selects THIS on click.
      window.__fugangLastHoverSnap = {{ x: r.x, y: r.y, w: r.w, h: r.h }};
      var key = r.x + ',' + r.y + ',' + r.w + ',' + r.h;
      if (key === lastKey) return;
      lastKey = key;
      box.style.border = '3px solid #00ff6a';
      box.style.boxShadow = '0 0 0 9999px rgba(0,0,0,0.55),0 0 16px rgba(0,255,106,0.55)';
      box.style.display = 'block';
      box.style.left = (r.x * 100) + '%';
      box.style.top = (r.y * 100) + '%';
      box.style.width = (r.w * 100) + '%';
      box.style.height = (r.h * 100) + '%';
      var pw = Math.max(1, Math.round(r.w * iw));
      var ph = Math.max(1, Math.round(r.h * ih));
      chip.textContent = pw + ' × ' + ph + ' · 单击选取';
      chip.style.display = 'block';
      var chipTop = r.y * 100;
      if (chipTop < 3) chipTop = (r.y + r.h) * 100 + 0.4;
      else chipTop = r.y * 100 - 2.4;
      chip.style.left = (r.x * 100) + '%';
      chip.style.top = chipTop + '%';
    }}

    function normFromClient(cx, cy) {{
      var w = Math.max(window.innerWidth, 1);
      var h = Math.max(window.innerHeight, 1);
      return {{ x: Math.min(1, Math.max(0, cx / w)), y: Math.min(1, Math.max(0, cy / h)) }};
    }}

    function teardown() {{
      window.__fugangSnapLocked = true;
      window.__fugangLastHoverSnap = null;
      window.__fugangHitSnap = null;
      lastKey = '';
      try {{
        // Remove nodes entirely — a 0×0 box with residual border paints as 2×4 at cursor.
        if (box && box.parentNode) box.parentNode.removeChild(box);
        if (chip && chip.parentNode) chip.parentNode.removeChild(chip);
        if (root && root.parentNode) root.parentNode.removeChild(root);
      }} catch (e) {{}}
      if (window.__fugangSnapMove) {{
        window.removeEventListener('mousemove', window.__fugangSnapMove, true);
        window.__fugangSnapMove = null;
      }}
      try {{
        var el = document.getElementById('fugang-native-snap');
        if (el) el.remove();
        var b2 = document.getElementById('fugang-native-snap-box');
        if (b2) b2.remove();
        var c2 = document.getElementById('fugang-native-snap-chip');
        if (c2) c2.remove();
        document.body && document.body.classList.add('shot-selected');
      }} catch (e2) {{}}
    }}
    window.__fugangSnapTeardown = teardown;

    function onMove(ev) {{
      if (window.__fugangSnapLocked) return;
      window.__fugangLastX = ev.clientX;
      window.__fugangLastY = ev.clientY;
      var p = normFromClient(ev.clientX, ev.clientY);
      paint(hit(p.x, p.y));
    }}
    window.__fugangSnapMove = onMove;
    window.addEventListener('mousemove', onMove, true);

    (document.body || document.documentElement).appendChild(root);
    try {{
      var cx = window.__fugangLastX, cy = window.__fugangLastY;
      if (typeof cx === 'number' && typeof cy === 'number') {{
        var p0 = normFromClient(cx, cy);
        paint(hit(p0.x, p0.y));
      }}
    }} catch (e) {{}}
    console.info('[FuGuang/浮光] native snap hover paint', snaps.length);
  }} catch (err) {{
    console.error('[FuGuang/浮光] native snap inject failed', err);
  }}
}})();"#
    );

    if let Err(e) = shot.eval(&script) {
        eprintln!("[FuGuang/浮光] shot.eval native snap failed: {e}");
    } else {
        eprintln!("[FuGuang/浮光] native snap hover paint ok (n={n})");
    }
}

/// Enumerate visible top-level windows on the freeze monitor in real Z-order.
fn collect_snap_for_monitor(bounds: CaptureBounds) -> Vec<NormRectDto> {
    shot::collect_snap_windows(bounds)
}

/// Frontend can pull snap targets reliably (does not depend on event race).
#[tauri::command]
pub fn list_snap_windows(
    frame_cache: State<'_, ShotFrameCache>,
) -> Result<Vec<NormRectDto>, String> {
    Ok(frame_cache.snap_windows())
}

/// Full session snapshot for the screenshot webview (poll this — events can race hide/show).
#[tauri::command]
pub fn get_shot_session(frame_cache: State<'_, ShotFrameCache>) -> Result<ShotSessionDto, String> {
    Ok(frame_cache.session_dto())
}

#[tauri::command]
pub fn mark_screenshot_ready(
    frame_cache: State<'_, ShotFrameCache>,
    freeze_path: String,
) -> Result<bool, String> {
    let freeze_path = freeze_path.trim();
    if freeze_path.is_empty() {
        return Err("缺少冻结画面路径".to_string());
    }
    Ok(frame_cache.mark_ready(freeze_path))
}

/// Freeze monitor → show overlay → emit freeze → keep launcher hidden.
#[tauri::command]
pub fn start_screenshot(app: AppHandle) -> Result<(), String> {
    start_screenshot_background(&app)
}

/// Start capture off the Windows/UI event thread so WebView image loading,
/// paint, and the preload-ready IPC can continue while xcap encodes the frame.
pub fn start_screenshot_background(app: &AppHandle) -> Result<(), String> {
    if SCREENSHOT_STARTING.swap(true, Ordering::AcqRel) {
        return Ok(());
    }
    let app = app.clone();
    std::thread::Builder::new()
        .name("fugang-screenshot".to_string())
        .spawn(move || {
            if let Err(error) = start_screenshot_inner(&app) {
                eprintln!("[FuGuang/浮光] screenshot background start failed: {error}");
            }
            SCREENSHOT_STARTING.store(false, Ordering::Release);
        })
        .map(|_| ())
        .map_err(|error| {
            SCREENSHOT_STARTING.store(false, Ordering::Release);
            format!("启动截图线程失败: {error}")
        })
}

pub fn start_screenshot_inner(app: &AppHandle) -> Result<(), String> {
    let _transition = lock_screenshot_transition()?;
    let t0 = std::time::Instant::now();
    // All geometry from xcap (same source as freeze + snap).
    let monitor_index = shot::index_at_cursor();
    let monitor_bounds = shot::monitor_bounds_at_index(monitor_index)?;
    let frame_cache = app.state::<ShotFrameCache>();
    let mcount = monitor_count();
    let shot = app
        .get_webview_window("screenshot")
        .ok_or_else(|| "截图窗口未创建".to_string())?;

    // 1) Snap targets while desktop Z-order is still real.
    let snap_windows = collect_snap_for_monitor(monitor_bounds);

    // 2) Hide shot (if any); exclude main from capture but KEEP it painted so
    //    the user still sees the real desktop during xcap freeze.
    let _ = shot.hide();
    if let Some(main) = app.get_webview_window("main") {
        set_exclude_from_capture(&main, true);
    }
    set_exclude_from_capture(&shot, true);
    dwm_flush();
    std::thread::sleep(Duration::from_millis(8));

    // 3) Freeze first via xcap::Monitor. No black cover yet → no flash of emptiness.
    let frame = match capture_freeze(monitor_index) {
        Ok(v) => v,
        Err(e) => {
            clear_exclude_on_app_windows(app, Some(&shot));
            abort_screenshot_restore_main_locked(app);
            return Err(e);
        }
    };
    let freeze_path = frame.path.clone();
    let pixel_width = frame.pixel_width;
    let pixel_height = frame.pixel_height;
    frame_cache.commit_session(
        monitor_bounds,
        monitor_index,
        mcount,
        snap_windows.clone(),
        frame,
    );

    // Sidecar JSON next to freeze — webview can fetch via convertFileSrc.
    let _ = frame_cache.write_snap_sidecar();

    // 4) Preload the freeze while the screenshot window is still hidden.
    if let Err(e) = prepare_screenshot_monitor(app, monitor_index) {
        clear_exclude_on_app_windows(app, Some(&shot));
        abort_screenshot_restore_main_locked(app);
        return Err(e);
    }
    set_exclude_from_capture(&shot, false);

    let reset = ScreenshotReset {
        monitor_index,
        freeze_path: freeze_path.clone(),
        pixel_width,
        pixel_height,
        monitor_count: mcount,
        snap_windows: snap_windows.clone(),
    };
    // 5) Reveal the native-black overlay before touching the hidden WebView.
    // Hidden WebView2 eval/event dispatch can stall for hundreds of milliseconds;
    // once visible, React loads the freeze while its opaque paint guard stays up.
    if let Err(e) = present_cover_and_hide_main(app, &shot, monitor_index) {
        clear_exclude_on_app_windows(app, Some(&shot));
        abort_screenshot_restore_main_locked(app);
        return Err(e);
    }
    // Clear previous session lock so hover works again on reopen.
    // Track last pointer so inject can paint green box immediately (no wait for move).
    let _ = shot.eval(
        r#"window.__fugangSnapLocked=false;window.__fugangSelectedSnap=null;window.__fugangLastHoverSnap=null;
try{document.body&&document.body.classList.remove('shot-selected');}catch(e){}
if(!window.__fugangTrackPtr){window.__fugangTrackPtr=function(e){window.__fugangLastX=e.clientX;window.__fugangLastY=e.clientY;};window.addEventListener('mousemove',window.__fugangTrackPtr,true);}"#,
    );
    eprintln!(
        "[FuGuang/浮光] emit visible screenshot-reset snaps={} freeze={}",
        snap_windows.len(),
        freeze_path
    );
    emit_screenshot_reset(app, &shot, reset.clone());
    // Visual-only hover box (does not block React drag / toolbar).
    inject_native_snap_layer(&shot, &reset);

    // Delayed re-emit only if React missed the first event AND user has not selected yet.
    // Do NOT reset selection UI on re-emit (frontend dedupes by freeze path).
    let app2 = app.clone();
    let shot2 = shot.clone();
    let reset2 = reset;
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(120));
        if app2.state::<ShotFrameCache>().freeze_path().as_deref()
            != Some(reset2.freeze_path.as_str())
        {
            return;
        }
        let locked = shot2
            .eval("if(window.__fugangSnapLocked){throw 'locked'}")
            .is_err();
        if locked {
            return;
        }
        emit_screenshot_reset(&app2, &shot2, reset2.clone());
        inject_native_snap_layer(&shot2, &reset2);
    });

    eprintln!("[FuGuang/浮光] start_screenshot done in {:?}", t0.elapsed());
    Ok(())
}

#[tauri::command]
pub fn switch_screenshot_monitor(
    app: AppHandle,
    frame_cache: State<'_, ShotFrameCache>,
    monitor_index: u32,
) -> Result<(), String> {
    let _transition = lock_screenshot_transition()?;
    let previous_session = frame_cache.session_dto();
    let monitor_bounds = shot::monitor_bounds_at_index(monitor_index)?;
    let shot = app
        .get_webview_window("screenshot")
        .ok_or_else(|| "截图窗口未创建".to_string())?;

    let mcount = monitor_count();
    let snap_windows = collect_snap_for_monitor(monitor_bounds);

    // Capture destination while current cover may still sit on the previous monitor.
    // Exclude shot so the overlay itself is not in the new freeze.
    prepare_cover_for_capture(&shot);
    let frame = match capture_freeze(monitor_index) {
        Ok(v) => v,
        Err(e) => {
            clear_exclude_on_app_windows(&app, Some(&shot));
            // The old frame remains valid because commit happens only after capture.
            set_exclude_from_capture(&shot, false);
            return Err(e);
        }
    };
    let freeze_path = frame.path.clone();
    let pixel_width = frame.pixel_width;
    let pixel_height = frame.pixel_height;

    // Jump overlay to the new monitor and re-assert topmost.
    if let Err(e) = present_cover_and_hide_main(&app, &shot, monitor_index) {
        clear_exclude_on_app_windows(&app, Some(&shot));
        if previous_session.active {
            let _ = present_cover_and_hide_main(&app, &shot, previous_session.monitor_index);
        } else {
            abort_screenshot_restore_main_locked(&app);
        }
        return Err(e);
    }
    set_exclude_from_capture(&shot, false);

    // Only replace the old session after capture and overlay placement succeeded.
    frame_cache.commit_session(
        monitor_bounds,
        monitor_index,
        mcount,
        snap_windows.clone(),
        frame,
    );
    let _ = frame_cache.write_snap_sidecar();
    let reset = ScreenshotReset {
        monitor_index,
        freeze_path,
        pixel_width,
        pixel_height,
        monitor_count: mcount,
        snap_windows,
    };
    emit_screenshot_reset(&app, &shot, reset.clone());
    inject_native_snap_layer(&shot, &reset);
    Ok(())
}

#[tauri::command]
pub fn list_shot_monitors(_app: AppHandle) -> Result<Vec<MonitorInfoDto>, String> {
    // Same xcap order as freeze / cursor pick / overlay placement.
    Ok(shot::list_monitors()?
        .into_iter()
        .map(|d| MonitorInfoDto {
            index: d.index,
            width: d.bounds.width,
            height: d.bounds.height,
            left: d.bounds.left,
            top: d.bounds.top,
        })
        .collect())
}

#[tauri::command]
pub fn cancel_screenshot(app: AppHandle, freeze_path: Option<String>) -> Result<(), String> {
    let freeze_path = freeze_path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .ok_or_else(|| "缺少截图会话标识".to_string())?;
    cancel_screenshot_if_current(&app, Some(freeze_path))
}

pub fn cancel_screenshot_inner(app: &AppHandle) -> Result<(), String> {
    cancel_screenshot_if_current(app, None)?;
    Ok(())
}

fn cancel_screenshot_if_current(app: &AppHandle, freeze_path: Option<&str>) -> Result<(), String> {
    let _transition = lock_screenshot_transition()?;
    cancel_screenshot_if_current_locked(app, freeze_path)
}

fn cancel_screenshot_if_current_locked(
    app: &AppHandle,
    freeze_path: Option<&str>,
) -> Result<(), String> {
    let frame_cache = app.state::<ShotFrameCache>();
    if !frame_cache.matches_freeze_path(freeze_path) {
        eprintln!("[FuGuang/浮光] ignore stale screenshot close expected={freeze_path:?}");
        return Ok(());
    }
    eprintln!("[FuGuang/浮光] screenshot close start expected={freeze_path:?}");
    if let Some(shot) = app.get_webview_window("screenshot") {
        set_exclude_from_capture(&shot, false);
        hide_screenshot_overlay(&shot)?;
        eprintln!("[FuGuang/浮光] screenshot overlay hidden");
    }
    if !frame_cache.clear_if_freeze_path(freeze_path) {
        return Err("截图会话在关闭过程中发生变化，请重试".to_string());
    }
    if let Some(main) = app.get_webview_window("main") {
        set_exclude_from_capture(&main, false);
    }
    Ok(())
}

/// If freeze/prepare/show fails: clear session, hide shot, clear WDA, and best-effort
/// re-show `main` so the user is not left on an empty desktop.
/// Does **not** show the screenshot overlay (no broken empty freeze).
fn abort_screenshot_restore_main_locked(app: &AppHandle) {
    let _ = cancel_screenshot_if_current_locked(app, None);
    if let Some(main) = app.get_webview_window("main") {
        let always = hotkeys::panel_always_on_top(app);
        let _ = main.set_always_on_top(always);
        let _ = main.show();
        let _ = main.set_focus();
        hotkeys::mark_panel_open();
    }
}

fn validate_norm_args(nx: f64, ny: f64, nw: f64, nh: f64) -> Result<(f64, f64, f64, f64), String> {
    if !nx.is_finite() || !ny.is_finite() || !nw.is_finite() || !nh.is_finite() {
        return Err(format!(
            "截图参数无效（非数字）nx={nx} ny={ny} nw={nw} nh={nh}"
        ));
    }
    if nw <= 0.0 || nh <= 0.0 {
        return Err(format!("选区太小 nw={nw} nh={nh}"));
    }
    Ok((nx, ny, nw, nh))
}

/// Crop freeze frame from session memory (normalized 0..1 only).
///
/// Preferred frontend call:
/// `invoke("crop_screenshot_region", { nx, ny, nw, nh })`
///
/// Also accepts legacy keys `{ x, y, w, h }` (and ignores `freezePath`) so
/// older bundled frontends still crop correctly after a backend-only update.
#[tauri::command]
pub fn crop_screenshot_region(
    frame_cache: State<'_, ShotFrameCache>,
    freeze_path: Option<String>,
    nx: Option<f64>,
    ny: Option<f64>,
    nw: Option<f64>,
    nh: Option<f64>,
    x: Option<f64>,
    y: Option<f64>,
    w: Option<f64>,
    h: Option<f64>,
) -> Result<String, String> {
    let nx = nx
        .or(x)
        .ok_or_else(|| "截图参数缺失：需要 nx（或旧版 x）".to_string())?;
    let ny = ny
        .or(y)
        .ok_or_else(|| "截图参数缺失：需要 ny（或旧版 y）".to_string())?;
    let nw = nw
        .or(w)
        .ok_or_else(|| "截图参数缺失：需要 nw（或旧版 w）".to_string())?;
    let nh = nh
        .or(h)
        .ok_or_else(|| "截图参数缺失：需要 nh（或旧版 h）".to_string())?;
    eprintln!(
        "[FuGuang/浮光] crop_screenshot_region freeze={freeze_path:?} nx={nx:.6} ny={ny:.6} nw={nw:.6} nh={nh:.6}"
    );
    let (cx, cy, cw, ch) = validate_norm_args(nx, ny, nw, nh)?;
    frame_cache.crop_normalized_for_path(freeze_path.as_deref(), cx, cy, cw, ch)
}

#[tauri::command]
pub fn save_screenshot(
    state: State<'_, AppState>,
    temp_path: String,
    dest_dir: Option<String>,
) -> Result<String, String> {
    let started = std::time::Instant::now();
    eprintln!("[FuGuang/浮光] save_screenshot start temp={temp_path} dest={dest_dir:?}");
    let config = state
        .config
        .lock()
        .map_err(|e| format!("配置锁失败: {e}"))?
        .clone();
    match save::save_screenshot(&temp_path, dest_dir.as_deref(), &config) {
        Ok(path) => {
            eprintln!(
                "[FuGuang/浮光] save_screenshot ok path={path} elapsed={:?}",
                started.elapsed()
            );
            Ok(path)
        }
        Err(error) => {
            eprintln!(
                "[FuGuang/浮光] save_screenshot failed elapsed={:?}: {error}",
                started.elapsed()
            );
            Err(error)
        }
    }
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
pub fn finish_screenshot(app: AppHandle, freeze_path: Option<String>) -> Result<(), String> {
    let freeze_path = freeze_path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .ok_or_else(|| "缺少截图会话标识".to_string())?;
    cancel_screenshot_if_current(&app, Some(freeze_path))
}
