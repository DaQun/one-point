//! Clipboard change watcher (poll GetClipboardSequenceNumber) + capture helpers.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};

use super::store::{ClipStore, default_clip_dir};
use crate::AppState;

/// Shared clipboard runtime: store, pause, and self-copy echo suppression.
pub struct ClipRuntime {
    pub store: Mutex<ClipStore>,
    pub paused: AtomicBool,
    /// When true, the next clipboard change is ignored (our own `copy_clip_to_clipboard`).
    pub ignore_next: AtomicBool,
}

impl ClipRuntime {
    pub fn open_default(limit: usize) -> Result<Self, String> {
        Self::open_at(default_clip_dir(), limit)
    }

    pub fn open_at(dir: impl AsRef<std::path::Path>, limit: usize) -> Result<Self, String> {
        let store = ClipStore::open(dir, limit)?;
        Ok(Self {
            store: Mutex::new(store),
            paused: AtomicBool::new(false),
            ignore_next: AtomicBool::new(false),
        })
    }

    pub fn set_ignore_next(&self) {
        self.ignore_next.store(true, Ordering::SeqCst);
    }
}

/// Start background poll loop; emits `clipboard-updated` when a new item is stored.
pub fn start_watcher(app: AppHandle) {
    thread::Builder::new()
        .name("clip-watcher".into())
        .spawn(move || watcher_loop(app))
        .expect("spawn clip-watcher");
}

fn watcher_loop(app: AppHandle) {
    let mut last_seq = clipboard_sequence_number();
    // Skip whatever is already on the clipboard at startup (do not flood history).
    loop {
        thread::sleep(Duration::from_millis(400));
        let seq = clipboard_sequence_number();
        if seq == last_seq {
            continue;
        }
        last_seq = seq;

        let Some(runtime) = app.try_state::<ClipRuntime>() else {
            continue;
        };

        // Always consume ignore_next on seq change so a self-write while paused
        // (or a failed-then-cleared flag edge) does not drop the next real change.
        let ignore = runtime.ignore_next.swap(false, Ordering::SeqCst);
        if runtime.paused.load(Ordering::SeqCst) || ignore {
            continue;
        }

        // Keep limit in sync with config when possible.
        if let Some(app_state) = app.try_state::<AppState>() {
            if let Ok(cfg) = app_state.config.lock() {
                if let Ok(mut store) = runtime.store.lock() {
                    store.set_limit(cfg.settings.clipboard_limit as usize);
                }
            }
        }

        match capture_clipboard_into_store(&runtime) {
            Ok(true) => {
                if let Err(e) = app.emit("clipboard-updated", ()) {
                    eprintln!("[FuGuang/浮光] emit clipboard-updated failed: {e}");
                }
            }
            Ok(false) => {}
            Err(e) => {
                eprintln!("[FuGuang/浮光] clipboard capture failed — 剪贴板捕获失败: {e}");
            }
        }
    }
}

/// Read system clipboard and push into store. Returns true if a new item was added.
pub fn capture_clipboard_into_store(runtime: &ClipRuntime) -> Result<bool, String> {
    // Priority: file list > image > text (typical multi-format clipboard).
    if let Some(paths) = read_file_list() {
        if !paths.is_empty() {
            let mut store = runtime
                .store
                .lock()
                .map_err(|e| format!("剪贴锁失败: {e}"))?;
            return store.push_files(&paths);
        }
    }

    if let Some(png) = read_image_png() {
        let mut store = runtime
            .store
            .lock()
            .map_err(|e| format!("剪贴锁失败: {e}"))?;
        return store.push_image_png_bytes(&png);
    }

    if let Some(text) = read_text() {
        let text = text.trim_end_matches('\0');
        if text.is_empty() {
            return Ok(false);
        }
        let mut store = runtime
            .store
            .lock()
            .map_err(|e| format!("剪贴锁失败: {e}"))?;
        return store.push_text(text);
    }

    Ok(false)
}

fn clipboard_sequence_number() -> u32 {
    #[cfg(windows)]
    {
        // SAFETY: GetClipboardSequenceNumber is a simple user32 query.
        unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() }
    }
    #[cfg(not(windows))]
    {
        0
    }
}

fn read_text() -> Option<String> {
    let mut cb = arboard::Clipboard::new().ok()?;
    cb.get_text().ok()
}

fn read_image_png() -> Option<Vec<u8>> {
    let mut cb = arboard::Clipboard::new().ok()?;
    let img = cb.get_image().ok()?;
    let width = img.width.try_into().ok()?;
    let height = img.height.try_into().ok()?;
    let rgba = image::RgbaImage::from_raw(width, height, img.bytes.into_owned())?;
    let mut buf = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut buf);
    use image::ImageEncoder;
    encoder
        .write_image(
            rgba.as_raw(),
            width,
            height,
            image::ExtendedColorType::Rgba8,
        )
        .ok()?;
    Some(buf)
}

fn read_file_list() -> Option<Vec<String>> {
    #[cfg(windows)]
    {
        read_hdrop_paths()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Write text to system clipboard.
pub fn set_clipboard_text(text: &str) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("打开剪贴板失败: {e}"))?;
    cb.set_text(text.to_string())
        .map_err(|e| format!("写入文本失败: {e}"))
}

/// Write PNG file to system clipboard as image.
pub fn set_clipboard_image_from_png_path(path: &str) -> Result<(), String> {
    let data = std::fs::read(path).map_err(|e| format!("读取图片失败: {e}"))?;
    let img = image::load_from_memory(&data).map_err(|e| format!("解码图片失败: {e}"))?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("打开剪贴板失败: {e}"))?;
    cb.set_image(arboard::ImageData {
        width: w as usize,
        height: h as usize,
        bytes: rgba.into_raw().into(),
    })
    .map_err(|e| format!("写入图片失败: {e}"))
}

/// Write file paths: prefer HDROP on Windows; fall back to joined text.
pub fn set_clipboard_files(paths: &[String]) -> Result<(), String> {
    #[cfg(windows)]
    {
        if set_hdrop_paths(paths).is_ok() {
            return Ok(());
        }
    }
    set_clipboard_text(&paths.join("\n"))
}

#[cfg(windows)]
fn read_hdrop_paths() -> Option<Vec<String>> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::ptr;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows_sys::Win32::System::Ole::CF_HDROP;
    use windows_sys::Win32::UI::Shell::{DragQueryFileW, HDROP};

    // SAFETY: classic OpenClipboard / CF_HDROP read sequence.
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP.into()) == 0 {
            return None;
        }
        if OpenClipboard(ptr::null_mut()) == 0 {
            return None;
        }
        let handle = GetClipboardData(CF_HDROP.into());
        if handle.is_null() {
            CloseClipboard();
            return None;
        }
        let hdrop = handle as HDROP;
        let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, ptr::null_mut(), 0);
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count {
            let len = DragQueryFileW(hdrop, i, ptr::null_mut(), 0) as usize;
            if len == 0 {
                continue;
            }
            let mut buf = vec![0u16; len + 1];
            let written = DragQueryFileW(hdrop, i, buf.as_mut_ptr(), (len + 1) as u32) as usize;
            if written == 0 {
                continue;
            }
            let os = OsString::from_wide(&buf[..written]);
            out.push(os.to_string_lossy().into_owned());
        }
        CloseClipboard();
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }
}

#[cfg(windows)]
fn set_hdrop_paths(paths: &[String]) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;
    use windows_sys::Win32::Foundation::{GlobalFree, HANDLE};
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
    };
    use windows_sys::Win32::System::Ole::CF_HDROP;

    // DROPFILES + double-null-terminated wide path list.
    #[repr(C)]
    struct DropFiles {
        p_files: u32,
        pt_x: i32,
        pt_y: i32,
        f_nc: i32,
        f_wide: i32,
    }

    let mut wide: Vec<u16> = Vec::new();
    for p in paths {
        wide.extend(OsStr::new(p).encode_wide());
        wide.push(0);
    }
    wide.push(0);

    let header_size = std::mem::size_of::<DropFiles>();
    let total = header_size + wide.len() * 2;

    // SAFETY: allocate HGLOBAL, fill DROPFILES; SetClipboardData transfers ownership
    // on success. All failure paths below must GlobalFree(hmem).
    unsafe {
        let hmem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total);
        if hmem.is_null() {
            return Err("分配剪贴板内存失败".into());
        }
        let ptr_mem = GlobalLock(hmem) as *mut u8;
        if ptr_mem.is_null() {
            GlobalFree(hmem);
            return Err("锁定剪贴板内存失败".into());
        }
        let drop = ptr_mem as *mut DropFiles;
        (*drop).p_files = header_size as u32;
        (*drop).pt_x = 0;
        (*drop).pt_y = 0;
        (*drop).f_nc = 0;
        (*drop).f_wide = 1;
        std::ptr::copy_nonoverlapping(
            wide.as_ptr() as *const u8,
            ptr_mem.add(header_size),
            wide.len() * 2,
        );
        GlobalUnlock(hmem);

        if OpenClipboard(ptr::null_mut()) == 0 {
            GlobalFree(hmem);
            return Err("打开剪贴板失败".into());
        }
        EmptyClipboard();
        if SetClipboardData(CF_HDROP.into(), hmem as HANDLE).is_null() {
            GlobalFree(hmem);
            CloseClipboard();
            return Err("设置文件列表失败".into());
        }
        // Ownership of hmem transferred to the clipboard — do not free.
        CloseClipboard();
    }
    Ok(())
}
