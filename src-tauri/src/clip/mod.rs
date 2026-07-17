//! Clipboard history: store, watcher, paste-back, and system clipboard I/O.

pub mod paste;
pub mod store;
pub mod watcher;

pub use paste::{paste_to_previous_app, PasteResult};
pub use store::{default_clip_dir, ClipItem, ClipKind, ClipStore};
pub use watcher::{start_watcher, ClipRuntime};
