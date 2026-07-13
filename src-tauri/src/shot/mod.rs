//! Region screenshot: capture, save, and clipboard helpers.

pub mod capture;
pub mod save;

pub use capture::{capture_region_to_temp_png, write_temp_png};
pub use save::{copy_image_file_to_clipboard, default_screenshot_dir, save_screenshot};
