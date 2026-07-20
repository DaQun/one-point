//! Region screenshot (Windows V1): freeze / window list via **xcap**,
//! normalized crop, save, clipboard. Win32 only for overlay HWND chrome.

pub mod capture;
pub mod geometry;
pub mod monitor;
pub mod save;
pub mod session;
pub mod snap;

pub use capture::{
    capture_monitor_bounds_frame, capture_monitor_index_frame, capture_virtual_desktop_frame,
    cleanup_old_temp_shots, crop_rgba_image, write_rgba_to_temp_png, write_temp_png, CaptureBounds,
    CapturedFrame,
};
pub use monitor::{
    bounds_at_index as monitor_bounds_at_index, index_at_cursor, list_monitors,
    monitor_count as xcap_monitor_count, virtual_desktop_bounds,
};
pub use save::{copy_image_file_to_clipboard, default_screenshot_dir, save_screenshot};
pub use session::{ShotFrameCache, ShotSessionDto};
pub use snap::{collect_snap_windows, NormRectDto};
