//! Clipboard history: store, watcher, and system clipboard I/O.

pub mod store;
pub mod watcher;

pub use store::{ClipItem, ClipKind, ClipStore, default_clip_dir};
pub use watcher::{ClipRuntime, start_watcher};
