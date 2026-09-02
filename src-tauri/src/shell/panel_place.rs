//! Pure placement math for the launcher panel (testable without a window).

/// Default panel size. Logical CSS pixels (same as pre-compact).
pub const PANEL_LOGICAL: (f64, f64) = (1280.0, 900.0);
pub const PANEL_MIN: (f64, f64) = (1000.0, 720.0);

const EDGE_PAD: u32 = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaceRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// First monitor whose bounds contain the cursor (physical pixels).
pub fn monitor_containing(
    monitors: &[MonitorRect],
    cursor_x: i32,
    cursor_y: i32,
) -> Option<MonitorRect> {
    monitors.iter().copied().find(|m| {
        let right = m.x.saturating_add(m.width as i32);
        let bottom = m.y.saturating_add(m.height as i32);
        cursor_x >= m.x && cursor_x < right && cursor_y >= m.y && cursor_y < bottom
    })
}

fn sane_scale(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

/// Logical CSS size that fits `mon` at `scale`.
pub fn clamped_logical(mon: MonitorRect, scale: f64, desired: (f64, f64)) -> (f64, f64) {
    let scale = sane_scale(scale);
    let pad = EDGE_PAD.max(1) as f64;
    let max_w = ((mon.width as f64 - pad) / scale).max(320.0);
    let max_h = ((mon.height as f64 - pad) / scale).max(240.0);
    (desired.0.min(max_w), desired.1.min(max_h))
}

/// Center a physical window of `width`×`height` on `mon`.
pub fn center_on_monitor(mon: MonitorRect, width: u32, height: u32) -> (i32, i32) {
    let x = mon.x + (mon.width as i32 - width as i32).max(0) / 2;
    let y = mon.y + (mon.height as i32 - height as i32).max(0) / 2;
    (x, y)
}

/// Center `logical` size on `mon` at `scale`, clamped to the monitor (physical px).
pub fn place_centered(mon: MonitorRect, scale: f64, logical: (f64, f64)) -> PlaceRect {
    let scale = sane_scale(scale);
    let (lw, lh) = clamped_logical(mon, scale, logical);
    let width = (lw * scale).round() as u32;
    let height = (lh * scale).round() as u32;
    let (x, y) = center_on_monitor(mon, width, height);
    PlaceRect {
        x,
        y,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_picks_secondary_monitor() {
        let mons = [
            MonitorRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            MonitorRect {
                x: 1920,
                y: 0,
                width: 1920,
                height: 1080,
            },
        ];
        let hit = monitor_containing(&mons, 2000, 100).unwrap();
        assert_eq!(hit.x, 1920);
        assert!(monitor_containing(&mons, -10, 10).is_none());
    }

    #[test]
    fn default_size_is_centered_on_monitor() {
        let mon = MonitorRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let p = place_centered(mon, 1.0, PANEL_LOGICAL);
        assert_eq!(p.width, 1280);
        assert_eq!(p.height, 900);
        assert_eq!(p.x, (1920 - 1280) / 2);
        assert_eq!(p.y, (1080 - 900) / 2);
    }

    #[test]
    fn clamps_to_short_monitor() {
        let mon = MonitorRect {
            x: 100,
            y: 200,
            width: 800,
            height: 500,
        };
        let p = place_centered(mon, 1.0, PANEL_LOGICAL);
        assert!(p.height <= 500 - EDGE_PAD);
        assert!(p.y >= 200);
        assert!(p.y + p.height as i32 <= 200 + 500);
    }

    #[test]
    fn high_dpi_small_monitor_clamps_logical() {
        let mon = MonitorRect {
            x: 1920,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let (lw, lh) = clamped_logical(mon, 1.75, PANEL_LOGICAL);
        assert!(lw <= (1920.0 - 40.0) / 1.75 + 0.01);
        assert!(lh <= (1080.0 - 40.0) / 1.75 + 0.01);
        assert!(lw < PANEL_LOGICAL.0);
        assert!(lh < PANEL_LOGICAL.1);
    }
}
