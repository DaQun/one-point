//! Region capture via Win32 GDI (physical pixels).
//!
//! Coordinates are physical pixels relative to the chosen monitor's top-left.
//! V1 focuses on the primary monitor; `monitor_index` selects among
//! `EnumDisplayMonitors` order (0 = first / typically primary).

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use image::RgbaImage;

/// Capture a rectangle and write a temporary PNG. Returns the absolute path.
pub fn capture_region_to_temp_png(
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    monitor_index: u32,
) -> Result<String, String> {
    if width == 0 || height == 0 {
        return Err("选区宽高必须大于 0".into());
    }
    // Guard absurd sizes (e.g. bad DPI math).
    if width > 16384 || height > 16384 {
        return Err("选区过大".into());
    }

    let mon = monitor_rect(monitor_index)?;
    // Relative → virtual-screen absolute; clamp inside monitor.
    let abs_x = mon.left.saturating_add(x);
    let abs_y = mon.top.saturating_add(y);
    let max_w = (mon.right - abs_x).max(0) as u32;
    let max_h = (mon.bottom - abs_y).max(0) as u32;
    let w = width.min(max_w);
    let h = height.min(max_h);
    if w == 0 || h == 0 {
        return Err("选区超出屏幕范围".into());
    }

    let rgba = capture_gdi(abs_x, abs_y, w, h)?;
    let path = temp_png_path()?;
    rgba
        .save(&path)
        .map_err(|e| format!("写入临时截图失败: {e}"))?;
    Ok(path.to_string_lossy().into_owned())
}

/// Temp PNG path under `%TEMP%/FuGuang-screenshots/shot-{ms}.png`.
pub fn temp_png_path() -> Result<PathBuf, String> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join("FuGuang-screenshots");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建临时目录失败: {e}"))?;
    Ok(dir.join(format!("shot-{ts}.png")))
}

/// Write PNG bytes to a new temp file; returns absolute path.
pub fn write_temp_png(bytes: &[u8]) -> Result<String, String> {
    if bytes.is_empty() {
        return Err("PNG 数据为空".into());
    }
    // Basic PNG signature check (optional but catches toBlob mistakes).
    if bytes.len() < 8 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
        return Err("无效的 PNG 数据".into());
    }
    let path = temp_png_path()?;
    std::fs::write(&path, bytes).map_err(|e| format!("写入临时 PNG 失败: {e}"))?;
    Ok(path.to_string_lossy().into_owned())
}

#[derive(Clone, Copy, Debug)]
struct MonitorRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[cfg(windows)]
fn monitor_rect(index: u32) -> Result<MonitorRect, String> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
    };

    struct State {
        target: u32,
        current: u32,
        found: Option<MonitorRect>,
    }

    unsafe extern "system" fn enum_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _prc: *mut RECT,
        lparam: isize,
    ) -> i32 {
        let state = &mut *(lparam as *mut State);
        if state.current == state.target {
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                rcMonitor: RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
                rcWork: RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
                dwFlags: 0,
            };
            if GetMonitorInfoW(hmon, &mut mi) != 0 {
                state.found = Some(MonitorRect {
                    left: mi.rcMonitor.left,
                    top: mi.rcMonitor.top,
                    right: mi.rcMonitor.right,
                    bottom: mi.rcMonitor.bottom,
                });
            }
            return 0; // stop
        }
        state.current += 1;
        1 // continue
    }

    let mut state = State {
        target: index,
        current: 0,
        found: None,
    };
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(enum_proc),
            &mut state as *mut State as isize,
        );
    }
    state
        .found
        .ok_or_else(|| format!("未找到显示器 index={index}"))
}

#[cfg(not(windows))]
fn monitor_rect(_index: u32) -> Result<MonitorRect, String> {
    Err("截图仅支持 Windows".into())
}

#[cfg(windows)]
fn capture_gdi(x: i32, y: i32, width: u32, height: u32) -> Result<RgbaImage, String> {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        HBITMAP, HDC, HGDIOBJ, SRCCOPY,
    };

    let w = width as i32;
    let h = height as i32;

    unsafe {
        let hdc_screen: HDC = GetDC(0 as HWND);
        if hdc_screen.is_null() {
            return Err("GetDC 失败".into());
        }

        let hdc_mem: HDC = CreateCompatibleDC(hdc_screen);
        if hdc_mem.is_null() {
            ReleaseDC(0 as HWND, hdc_screen);
            return Err("CreateCompatibleDC 失败".into());
        }

        let hbm: HBITMAP = CreateCompatibleBitmap(hdc_screen, w, h);
        if hbm.is_null() {
            DeleteDC(hdc_mem);
            ReleaseDC(0 as HWND, hdc_screen);
            return Err("CreateCompatibleBitmap 失败".into());
        }

        let old: HGDIOBJ = SelectObject(hdc_mem, hbm as HGDIOBJ);
        let blt_ok = BitBlt(hdc_mem, 0, 0, w, h, hdc_screen, x, y, SRCCOPY);
        if blt_ok == 0 {
            SelectObject(hdc_mem, old);
            DeleteObject(hbm as HGDIOBJ);
            DeleteDC(hdc_mem);
            ReleaseDC(0 as HWND, hdc_screen);
            return Err("BitBlt 捕获失败".into());
        }

        // Top-down 32bpp BGRA via negative biHeight.
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [std::mem::zeroed()],
        };

        let pixel_count = (width as usize).saturating_mul(height as usize);
        let mut bgra = vec![0u8; pixel_count.saturating_mul(4)];
        let lines = GetDIBits(
            hdc_mem,
            hbm,
            0,
            height,
            bgra.as_mut_ptr() as *mut _,
            &mut bmi,
            DIB_RGB_COLORS,
        );

        SelectObject(hdc_mem, old);
        DeleteObject(hbm as HGDIOBJ);
        DeleteDC(hdc_mem);
        ReleaseDC(0 as HWND, hdc_screen);

        if lines == 0 {
            return Err("GetDIBits 失败".into());
        }

        // BGRA → RGBA
        let mut rgba = Vec::with_capacity(bgra.len());
        for chunk in bgra.chunks_exact(4) {
            rgba.push(chunk[2]); // R
            rgba.push(chunk[1]); // G
            rgba.push(chunk[0]); // B
            rgba.push(255); // A (screen bits often 0x00 in alpha)
        }

        RgbaImage::from_raw(width, height, rgba).ok_or_else(|| "构造图像缓冲失败".to_string())
    }
}

#[cfg(not(windows))]
fn capture_gdi(_x: i32, _y: i32, _width: u32, _height: u32) -> Result<RgbaImage, String> {
    Err("截图仅支持 Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_zero_size() {
        let err = capture_region_to_temp_png(0, 0, 0, 10, 0).unwrap_err();
        assert!(err.contains("宽高") || err.contains("0"));
    }

    #[test]
    fn rejects_huge_size() {
        let err = capture_region_to_temp_png(0, 0, 20000, 10, 0).unwrap_err();
        assert!(err.contains("过大"));
    }
}
