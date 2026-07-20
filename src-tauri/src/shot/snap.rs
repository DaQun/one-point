//! Top-level window rects for WeChat-style hover snap.
//!
//! Rects are normalized 0..1 relative to the active monitor / freeze frame.
//! On Windows, `EnumWindows` supplies the real Z-order top → bottom.

use serde::Serialize;

use super::capture::CaptureBounds;

/// Normalized rect (0..1) relative to the active monitor / freeze image.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NormRectDto {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Map a physical rect (relative to monitor top-left) into normalized 0..1.
pub fn phys_to_norm(bounds: CaptureBounds, x: i32, y: i32, w: u32, h: u32) -> NormRectDto {
    let bw = bounds.width.max(1) as f64;
    let bh = bounds.height.max(1) as f64;
    let nx = (x as f64 / bw).clamp(0.0, 1.0);
    let ny = (y as f64 / bh).clamp(0.0, 1.0);
    let mut nw = (w as f64 / bw).clamp(0.0, 1.0);
    let mut nh = (h as f64 / bh).clamp(0.0, 1.0);
    if nx + nw > 1.0 {
        nw = 1.0 - nx;
    }
    if ny + nh > 1.0 {
        nh = 1.0 - ny;
    }
    NormRectDto {
        x: nx,
        y: ny,
        w: nw,
        h: nh,
    }
}

fn push_candidate(
    out: &mut Vec<NormRectDto>,
    bounds: CaptureBounds,
    window_left: i32,
    window_top: i32,
    window_right: i32,
    window_bottom: i32,
) {
    let mon_right = bounds.left.saturating_add(bounds.width as i32);
    let mon_bottom = bounds.top.saturating_add(bounds.height as i32);
    let left = window_left.max(bounds.left);
    let top = window_top.max(bounds.top);
    let right = window_right.min(mon_right);
    let bottom = window_bottom.min(mon_bottom);
    if right - left < 48 || bottom - top < 48 {
        return;
    }

    let rw = (right - left) as u32;
    let rh = (bottom - top) as u32;
    let mon_area = (bounds.width as u64)
        .saturating_mul(bounds.height as u64)
        .max(1);
    let area = (rw as u64).saturating_mul(rh as u64);
    if area as f64 / (mon_area as f64) < 0.005 {
        return;
    }

    let dto = phys_to_norm(bounds, left - bounds.left, top - bounds.top, rw, rh);
    if dto.w < 0.02 || dto.h < 0.02 {
        return;
    }

    let duplicate = out.iter().any(|existing| {
        (existing.x - dto.x).abs() < 0.01
            && (existing.y - dto.y).abs() < 0.01
            && (existing.w - dto.w).abs() < 0.01
            && (existing.h - dto.h).abs() < 0.01
    });
    if !duplicate {
        out.push(dto);
    }
}

#[cfg(windows)]
fn collect_snap_windows_platform(bounds: CaptureBounds) -> Vec<NormRectDto> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, TRUE};
    use windows_sys::Win32::Graphics::Dwm::{
        DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowLongW, GetWindowRect, GetWindowTextLengthW,
        GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_EXSTYLE,
        WS_EX_TOOLWINDOW,
    };

    unsafe extern "system" fn collect_hwnd(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let handles = &mut *(lparam as *mut Vec<HWND>);
        handles.push(hwnd);
        TRUE
    }

    fn wide_text(hwnd: HWND, class_name: bool) -> String {
        let mut buffer = vec![0u16; 512];
        let len = unsafe {
            if class_name {
                GetClassNameW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32)
            } else {
                let expected = GetWindowTextLengthW(hwnd).max(0) as usize;
                if expected + 1 > buffer.len() {
                    buffer.resize((expected + 1).min(4096), 0);
                }
                GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32)
            }
        };
        String::from_utf16_lossy(&buffer[..len.max(0) as usize])
    }

    let mut handles: Vec<HWND> = Vec::with_capacity(64);
    unsafe {
        EnumWindows(
            Some(collect_hwnd),
            (&mut handles as *mut Vec<HWND>) as LPARAM,
        );
    }

    let our_pid = std::process::id();
    let mut out = Vec::with_capacity(32);
    for hwnd in handles {
        if out.len() >= 80 {
            break;
        }

        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }

        let visible = unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 };
        if !visible {
            continue;
        }

        let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 };
        if ex_style & WS_EX_TOOLWINDOW != 0 {
            continue;
        }

        let mut cloaked = 0u32;
        let cloak_ok = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&mut cloaked as *mut u32).cast(),
                std::mem::size_of::<u32>() as u32,
            ) >= 0
        };
        if cloak_ok && cloaked != 0 {
            continue;
        }

        let title = wide_text(hwnd, false);
        let title_trim = title.trim();
        if title_trim.is_empty() {
            continue;
        }

        // Own process: allow the main launcher ("一点") as a snap target so users
        // can hover-select it when it is on the desktop. Skip the screenshot
        // overlay and any other internal chrome (e.g. "一点截图").
        if pid == our_pid && title_trim != "一点" {
            continue;
        }

        let class = wide_text(hwnd, true);
        if matches!(
            class.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "ApplicationManager_ImmersiveShellWindow"
        ) {
            continue;
        }

        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let dwm_rect_ok = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&mut rect as *mut RECT).cast(),
                std::mem::size_of::<RECT>() as u32,
            ) >= 0
        };
        if !dwm_rect_ok && unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
            continue;
        }
        if rect.right - rect.left < 48 || rect.bottom - rect.top < 48 {
            continue;
        }

        push_candidate(
            &mut out,
            bounds,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
        );
    }

    out
}

#[cfg(not(windows))]
fn collect_snap_windows_platform(bounds: CaptureBounds) -> Vec<NormRectDto> {
    let windows = match xcap::Window::all() {
        Ok(w) => w,
        Err(e) => {
            eprintln!("[OnePoint/一点] xcap Window::all failed: {e}");
            return Vec::new();
        }
    };

    let our_pid = std::process::id();
    let mut out: Vec<NormRectDto> = Vec::with_capacity(32);

    for win in windows {
        if out.len() >= 80 {
            break;
        }

        if win.is_minimized().unwrap_or(true) {
            continue;
        }

        let title = win.title().unwrap_or_default();
        let app = win.app_name().unwrap_or_default();
        if title.trim().is_empty() && app.trim().is_empty() {
            continue;
        }
        // Own process: only the main launcher is a valid snap target.
        if win.pid().ok() == Some(our_pid) && title.trim() != "一点" {
            continue;
        }
        let app_l = app.to_ascii_lowercase();
        if app_l.contains("dwm")
            || app_l.contains("shell experience")
            || app_l.contains("windows input experience")
            || app_l.contains("textinputhost")
            || app_l.contains("searchhost")
            || app_l.contains("startmenuexperiencehost")
        {
            continue;
        }

        let Ok(wx) = win.x() else { continue };
        let Ok(wy) = win.y() else { continue };
        let Ok(ww) = win.width() else { continue };
        let Ok(wh) = win.height() else { continue };
        if ww < 48 || wh < 48 {
            continue;
        }

        push_candidate(
            &mut out,
            bounds,
            wx,
            wy,
            wx.saturating_add(ww as i32),
            wy.saturating_add(wh as i32),
        );
    }

    out
}

/// Collect visible top-level windows intersecting `bounds`, front to back.
pub fn collect_snap_windows(bounds: CaptureBounds) -> Vec<NormRectDto> {
    let out = collect_snap_windows_platform(bounds);
    for (i, r) in out.iter().take(6).enumerate() {
        eprintln!(
            "[OnePoint/一点] snap[{i}] x={:.3} y={:.3} w={:.3} h={:.3} area={:.3}",
            r.x,
            r.y,
            r.w,
            r.h,
            r.w * r.h
        );
    }
    eprintln!(
        "[OnePoint/一点] snap_windows count={} (z-order) for monitor {}x{}@({},{})",
        out.len(),
        bounds.width,
        bounds.height,
        bounds.left,
        bounds.top
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phys_to_norm_full_monitor() {
        let b = CaptureBounds {
            left: 0,
            top: 0,
            width: 1920,
            height: 1080,
        };
        let r = phys_to_norm(b, 0, 0, 1920, 1080);
        assert!((r.x - 0.0).abs() < 1e-9);
        assert!((r.y - 0.0).abs() < 1e-9);
        assert!((r.w - 1.0).abs() < 1e-9);
        assert!((r.h - 1.0).abs() < 1e-9);
    }

    #[test]
    fn phys_to_norm_quarter() {
        let b = CaptureBounds {
            left: 100,
            top: 50,
            width: 1000,
            height: 1000,
        };
        let r = phys_to_norm(b, 0, 0, 500, 500);
        assert!((r.w - 0.5).abs() < 1e-9);
        assert!((r.h - 0.5).abs() < 1e-9);
    }

    #[test]
    fn phys_to_norm_clamps_overflow() {
        let b = CaptureBounds {
            left: 0,
            top: 0,
            width: 100,
            height: 100,
        };
        let r = phys_to_norm(b, 80, 80, 50, 50);
        assert!(r.x + r.w <= 1.0 + 1e-9);
        assert!(r.y + r.h <= 1.0 + 1e-9);
    }
}
