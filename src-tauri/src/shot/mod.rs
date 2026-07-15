//! Region screenshot (Windows V1): freeze-frame GDI capture, normalized crop, save, clipboard.

pub mod capture;
pub mod geometry;
pub mod save;
pub mod session;

pub use capture::{
    capture_monitor_bounds_frame, capture_region_in_bounds_to_temp_png, crop_rgba_image,
    write_rgba_to_temp_png, write_temp_png, CaptureBounds, CapturedFrame,
};
pub use save::{copy_image_file_to_clipboard, default_screenshot_dir, save_screenshot};
pub use session::ShotFrameCache;
