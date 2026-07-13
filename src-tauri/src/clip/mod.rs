//! Clipboard history: store, watcher, paste-back, and system clipboard I/O.

pub mod paste;
pub mod store;
pub mod watcher;

pub use paste::{PasteResult, paste_to_previous_app};
pub use store::{ClipItem, ClipKind, ClipStore, default_clip_dir};
pub use watcher::{ClipRuntime, start_watcher};
