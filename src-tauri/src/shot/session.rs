//! In-memory freeze-frame for the active screenshot session.
//!
//! Crop uses full-resolution pixels. Task 3 will harden the session API; this
//! implementation is the compile-time companion for the capture rewrite and the
//! existing `shot_cmd` call sites.

use std::sync::Mutex;

use image::RgbaImage;

use super::capture::{self, CaptureBounds, CapturedFrame};
use super::geometry;

struct FrozenFrame {
    /// Display asset path (JPEG/PNG) shown in the webview.
    path: String,
    /// Full physical-resolution freeze (crop ground truth).
    image: RgbaImage,
}

/// State for the reusable `screenshot` webview window.
pub struct ShotFrameCache {
    frame: Mutex<Option<FrozenFrame>>,
    bounds: Mutex<Option<CaptureBounds>>,
}

impl ShotFrameCache {
    pub fn new() -> Self {
        Self {
            frame: Mutex::new(None),
            bounds: Mutex::new(None),
        }
    }

    /// Clear previous pixels and record monitor bounds for this session.
    pub fn begin(&self, bounds: CaptureBounds) {
        if let Ok(mut slot) = self.frame.lock() {
            *slot = None;
        }
        if let Ok(mut slot) = self.bounds.lock() {
            *slot = Some(bounds);
        }
    }

    pub fn replace(&self, frame: CapturedFrame) {
        if let Ok(mut slot) = self.frame.lock() {
            *slot = Some(FrozenFrame {
                path: frame.path,
                image: frame.image,
            });
        }
    }

    pub fn clear(&self) {
        if let Ok(mut slot) = self.frame.lock() {
            *slot = None;
        }
        if let Ok(mut slot) = self.bounds.lock() {
            *slot = None;
        }
    }

    pub fn bounds(&self) -> Option<CaptureBounds> {
        self.bounds.lock().ok().and_then(|g| *g)
    }

    pub fn freeze_path(&self) -> Option<String> {
        self.frame
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|f| f.path.clone()))
    }

    pub fn pixel_size(&self) -> Option<(u32, u32)> {
        self.frame
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|f| (f.image.width(), f.image.height())))
    }

    /// Crop from the in-memory freeze using normalized 0..1 coords.
    ///
    /// `path` is accepted for call-site compatibility; crop truth is always the
    /// memory frame, not the display file.
    pub fn crop_normalized(
        &self,
        _path: &str,
        nx: f64,
        ny: f64,
        nw: f64,
        nh: f64,
    ) -> Result<String, String> {
        let guard = self
            .frame
            .lock()
            .map_err(|e| format!("会话锁失败: {e}"))?;
        let frame = guard
            .as_ref()
            .ok_or_else(|| "冻结画面已失效，请重新截图".to_string())?;

        let img_w = frame.image.width();
        let img_h = frame.image.height();

        // Auto-detect physical pixels vs normalized fractions (legacy cmd path).
        let (nx, ny, nw, nh) = if nx.abs() > 1.5 || ny.abs() > 1.5 || nw.abs() > 1.5 || nh.abs() > 1.5
        {
            let bw = img_w.max(1) as f64;
            let bh = img_h.max(1) as f64;
            (nx / bw, ny / bh, nw / bw, nh / bh)
        } else {
            (nx, ny, nw, nh)
        };

        let rect = geometry::norm_to_pixel(nx, ny, nw, nh, img_w, img_h)?;
        let cropped = capture::crop_rgba_image(
            &frame.image,
            rect.x as i32,
            rect.y as i32,
            rect.width,
            rect.height,
        )?;
        capture::write_rgba_to_temp_png(&cropped)
    }
}

impl Default for ShotFrameCache {
    fn default() -> Self {
        Self::new()
    }
}
