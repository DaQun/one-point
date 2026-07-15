//! In-memory freeze-frame for the active screenshot session.
//!
//! Crop ground truth is always the full-resolution memory image.
//! Coordinates are normalized `[0,1]` only — no physical-pixel dual path.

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

    /// Crop from the in-memory freeze using normalized 0..1 coords only.
    ///
    /// Crop truth is always the memory frame (`geometry::norm_to_pixel` +
    /// `crop_rgba_image`); the display file path is never required or consulted.
    pub fn crop_normalized(
        &self,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shot::capture::{CaptureBounds, CapturedFrame};

    #[test]
    fn crop_normalized_writes_png() {
        let cache = ShotFrameCache::new();
        let bounds = CaptureBounds {
            left: 0,
            top: 0,
            width: 10,
            height: 10,
        };
        cache.begin(bounds);
        let mut img = image::RgbaImage::new(10, 10);
        for p in img.pixels_mut() {
            *p = image::Rgba([10, 20, 30, 255]);
        }
        // write a real temp display path via capture::write_rgba_to_temp_png
        let path = super::capture::write_rgba_to_temp_png(&img).unwrap();
        cache.replace(CapturedFrame {
            path,
            image: img,
            pixel_width: 10,
            pixel_height: 10,
        });
        let out = cache.crop_normalized(0.0, 0.0, 0.5, 0.5).unwrap();
        assert!(std::path::Path::new(&out).is_file());
    }
}
