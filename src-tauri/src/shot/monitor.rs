//! Display enumeration and targeting via **xcap::Monitor** only.
//!
//! All screenshot monitor geometry (list / cursor hit / bounds / freeze target)
//! comes from xcap so freeze pixels and overlay placement share one source.

use super::capture::CaptureBounds;

/// One physical monitor as reported by xcap (stable index order = `Monitor::all()`).
#[derive(Debug, Clone, Copy)]
pub struct MonitorDesc {
    pub index: u32,
    pub bounds: CaptureBounds,
}

pub(crate) fn monitor_to_bounds(m: &xcap::Monitor) -> Result<CaptureBounds, String> {
    let left = m.x().map_err(|e| format!("读取显示器 x 失败: {e}"))?;
    let top = m.y().map_err(|e| format!("读取显示器 y 失败: {e}"))?;
    let width = m
        .width()
        .map_err(|e| format!("读取显示器宽度失败: {e}"))?
        .max(1);
    let height = m
        .height()
        .map_err(|e| format!("读取显示器高度失败: {e}"))?
        .max(1);
    Ok(CaptureBounds {
        left,
        top,
        width,
        height,
    })
}

pub(crate) fn enclosing_bounds(monitors: &[CaptureBounds]) -> Result<CaptureBounds, String> {
    let first = monitors
        .first()
        .copied()
        .ok_or_else(|| "未找到任何显示器".to_string())?;
    let mut left = i64::from(first.left);
    let mut top = i64::from(first.top);
    let mut right = left + i64::from(first.width);
    let mut bottom = top + i64::from(first.height);

    for bounds in &monitors[1..] {
        let x = i64::from(bounds.left);
        let y = i64::from(bounds.top);
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + i64::from(bounds.width));
        bottom = bottom.max(y + i64::from(bounds.height));
    }

    let width = u32::try_from(right - left).map_err(|_| "虚拟桌面宽度无效".to_string())?;
    let height = u32::try_from(bottom - top).map_err(|_| "虚拟桌面高度无效".to_string())?;
    if width == 0 || height == 0 {
        return Err("虚拟桌面尺寸无效".into());
    }

    Ok(CaptureBounds {
        left: i32::try_from(left).map_err(|_| "虚拟桌面横坐标无效".to_string())?,
        top: i32::try_from(top).map_err(|_| "虚拟桌面纵坐标无效".to_string())?,
        width,
        height,
    })
}

/// All monitors in xcap order (index 0..n-1).
pub fn list_monitors() -> Result<Vec<MonitorDesc>, String> {
    let monitors = xcap::Monitor::all().map_err(|e| format!("枚举显示器失败 (xcap): {e}"))?;
    if monitors.is_empty() {
        return Err("未找到任何显示器".into());
    }
    let mut out = Vec::with_capacity(monitors.len());
    for (i, m) in monitors.iter().enumerate() {
        out.push(MonitorDesc {
            index: i as u32,
            bounds: monitor_to_bounds(m)?,
        });
    }
    Ok(out)
}

pub fn monitor_count() -> u32 {
    list_monitors().map(|m| m.len() as u32).unwrap_or(1).max(1)
}

/// Bounding physical rectangle containing every display in the virtual desktop.
pub fn virtual_desktop_bounds() -> Result<CaptureBounds, String> {
    let monitors = list_monitors()?;
    let bounds: Vec<_> = monitors.into_iter().map(|monitor| monitor.bounds).collect();
    enclosing_bounds(&bounds)
}

pub fn bounds_at_index(index: u32) -> Result<CaptureBounds, String> {
    let list = list_monitors()?;
    list.get(index as usize)
        .map(|d| d.bounds)
        .ok_or_else(|| format!("未找到显示器 {}", index + 1))
}

/// Cursor physical position (Win32). Used only to pick which xcap monitor.
fn cursor_pos() -> Option<(i32, i32)> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut p = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut p) } != 0 {
            return Some((p.x, p.y));
        }
        None
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Index of the monitor under the cursor, using **xcap::Monitor::from_point** first.
pub fn index_at_cursor() -> u32 {
    let Some((cx, cy)) = cursor_pos() else {
        return 0;
    };

    // Preferred: xcap's own from_point (matches capture target).
    if let Ok(hit) = xcap::Monitor::from_point(cx, cy) {
        if let Ok(all) = xcap::Monitor::all() {
            let hx = hit.x().ok();
            let hy = hit.y().ok();
            let hw = hit.width().ok();
            let hh = hit.height().ok();
            for (i, m) in all.iter().enumerate() {
                if m.x().ok() == hx
                    && m.y().ok() == hy
                    && m.width().ok() == hw
                    && m.height().ok() == hh
                {
                    return i as u32;
                }
            }
        }
    }

    // Fallback: point-in-rect over xcap list.
    if let Ok(list) = list_monitors() {
        for d in &list {
            let b = d.bounds;
            let within_x = cx >= b.left && (cx as i64) < i64::from(b.left) + i64::from(b.width);
            let within_y = cy >= b.top && (cy as i64) < i64::from(b.top) + i64::from(b.height);
            if within_x && within_y {
                return d.index;
            }
        }
    }
    0
}

/// Resolve the xcap `Monitor` for a stable list index.
pub fn xcap_monitor_at_index(index: u32) -> Result<xcap::Monitor, String> {
    let monitors = xcap::Monitor::all().map_err(|e| format!("枚举显示器失败 (xcap): {e}"))?;
    monitors
        .into_iter()
        .nth(index as usize)
        .ok_or_else(|| format!("未找到显示器 {}", index + 1))
}

/// Resolve xcap monitor by physical bounds (center point → from_point, else nearest).
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enclosing_bounds_supports_negative_monitor_positions() {
        let bounds = enclosing_bounds(&[
            CaptureBounds {
                left: -1920,
                top: 0,
                width: 1920,
                height: 1080,
            },
            CaptureBounds {
                left: 0,
                top: -240,
                width: 2560,
                height: 1440,
            },
        ])
        .unwrap();

        assert_eq!(
            bounds,
            CaptureBounds {
                left: -1920,
                top: -240,
                width: 4480,
                height: 1440,
            }
        );
    }

    #[test]
    fn enclosing_bounds_rejects_empty_input() {
        assert!(enclosing_bounds(&[]).is_err());
    }
}

pub fn xcap_monitor_for_bounds(bounds: CaptureBounds) -> Result<xcap::Monitor, String> {
    let cx = bounds.left.saturating_add((bounds.width / 2) as i32);
    let cy = bounds.top.saturating_add((bounds.height / 2) as i32);
    if let Ok(m) = xcap::Monitor::from_point(cx, cy) {
        return Ok(m);
    }
    let monitors = xcap::Monitor::all().map_err(|e| format!("枚举显示器失败 (xcap): {e}"))?;
    let mut best: Option<(i64, xcap::Monitor)> = None;
    for m in monitors {
        let mx = m.x().unwrap_or(i32::MIN) as i64;
        let my = m.y().unwrap_or(i32::MIN) as i64;
        let mw = m.width().unwrap_or(0) as i64;
        let mh = m.height().unwrap_or(0) as i64;
        let score = (mx - bounds.left as i64).abs()
            + (my - bounds.top as i64).abs()
            + (mw - bounds.width as i64).abs()
            + (mh - bounds.height as i64).abs();
        match &best {
            None => best = Some((score, m)),
            Some((s, _)) if score < *s => best = Some((score, m)),
            _ => {}
        }
    }
    best.map(|(_, m)| m).ok_or_else(|| "未匹配到显示器".into())
}
