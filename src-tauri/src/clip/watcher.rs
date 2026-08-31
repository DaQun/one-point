//! Clipboard change watcher (poll GetClipboardSequenceNumber) + capture helpers.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};

use super::store::{default_clip_dir, ClipStore};
use crate::AppState;

static CLIPBOARD_IO_LOCK: Mutex<()> = Mutex::new(());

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

        // Keep limit in sync with config when possible, and read the ignore list.
        let mut ignore_apps: Vec<String> = Vec::new();
        if let Some(app_state) = app.try_state::<AppState>() {
            if let Ok(cfg) = app_state.config.lock() {
                ignore_apps = cfg.settings.clipboard_ignore_apps.clone();
                if let Ok(mut store) = runtime.store.lock() {
                    store.set_limit(cfg.settings.clipboard_limit as usize);
                }
            }
        }

        // Skip clipboard changes originating from ignored apps (password managers, RDP).
        if !ignore_apps.is_empty() {
            if let Some(name) = foreground_process_name() {
                if ignore_apps
                    .iter()
                    .any(|a| a.trim().eq_ignore_ascii_case(&name))
                {
                    continue;
                }
            }
        }

        match capture_clipboard_into_store(&runtime) {
            Ok(true) => {
                if let Err(e) = app.emit("clipboard-updated", ()) {
                    eprintln!("[OnePoint/一点] emit clipboard-updated failed: {e}");
                }
            }
            Ok(false) => {}
            Err(e) => {
                eprintln!("[OnePoint/一点] clipboard capture failed — 剪贴板捕获失败: {e}");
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

/// Lowercase exe file name of the process owning the foreground window.
#[cfg(windows)]
pub fn foreground_process_name() -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };

    // SAFETY: standard foreground-window → pid → image path query; handle closed on all paths.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return None;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok == 0 || len == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let name = path.rsplit(['\\', '/']).next()?.to_ascii_lowercase();
        if name.is_empty() {
            None
        } else {
            Some(name)
        }
    }
}

#[cfg(not(windows))]
pub fn foreground_process_name() -> Option<String> {
    None
}

fn read_text() -> Option<String> {
    let _guard = CLIPBOARD_IO_LOCK.lock().ok()?;
    let mut cb = arboard::Clipboard::new().ok()?;
    cb.get_text().ok()
}

fn read_image_png() -> Option<Vec<u8>> {
    let _guard = CLIPBOARD_IO_LOCK.lock().ok()?;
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
    let _guard = CLIPBOARD_IO_LOCK.lock().ok()?;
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
    let _guard = CLIPBOARD_IO_LOCK
        .lock()
        .map_err(|e| format!("剪贴板锁失败: {e}"))?;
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

    let _guard = CLIPBOARD_IO_LOCK
        .lock()
        .map_err(|e| format!("剪贴板锁失败: {e}"))?;

    #[cfg(windows)]
    {
        return set_clipboard_image_windows(rgba.as_raw(), w, h);
    }

    #[cfg(not(windows))]
    {
        let mut cb = arboard::Clipboard::new().map_err(|e| format!("打开剪贴板失败: {e}"))?;
        cb.set_image(arboard::ImageData {
            width: w as usize,
            height: h as usize,
            bytes: rgba.into_raw().into(),
        })
        .map_err(|e| format!("写入图片失败: {e}"))
    }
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

    let _guard = CLIPBOARD_IO_LOCK
        .lock()
        .map_err(|e| format!("剪贴板锁失败: {e}"))?;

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

#[cfg(windows)]
fn set_clipboard_image_windows(rgba: &[u8], width: u32, height: u32) -> Result<(), String> {
    use std::ptr;
    use windows_sys::Win32::Foundation::{GlobalFree, HANDLE};
    use windows_sys::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_RGB};
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
    };

    const CF_DIB: u32 = 8;
    const OPEN_ATTEMPTS: usize = 12;

    let width_i32 = i32::try_from(width).map_err(|_| "图片宽度过大".to_string())?;
    let height_i32 = i32::try_from(height).map_err(|_| "图片高度过大".to_string())?;
    let pixel_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "图片尺寸过大".to_string())?;
    if rgba.len() != pixel_len {
        return Err("图片像素数据不完整".into());
    }

    let header_size = std::mem::size_of::<BITMAPINFOHEADER>();
    let allocation_size = header_size
        .checked_add(pixel_len)
        .ok_or_else(|| "图片尺寸过大".to_string())?;

    // Clipboard access is process-global and can be briefly occupied by another app.
    let mut opened = false;
    for attempt in 0..OPEN_ATTEMPTS {
        if unsafe { OpenClipboard(ptr::null_mut()) } != 0 {
            opened = true;
            break;
        }
        if attempt + 1 < OPEN_ATTEMPTS {
            thread::sleep(Duration::from_millis(8));
        }
    }
    if !opened {
        return Err(format!(
            "打开剪贴板失败: {}",
            std::io::Error::last_os_error()
        ));
    }

    struct ClipboardCloseGuard;
    impl Drop for ClipboardCloseGuard {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }
    let clipboard_guard = ClipboardCloseGuard;

    if unsafe { EmptyClipboard() } == 0 {
        return Err(format!(
            "清空剪贴板失败: {}",
            std::io::Error::last_os_error()
        ));
    }

    let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, allocation_size) };
    if hmem.is_null() {
        return Err("分配剪贴板内存失败".into());
    }

    let memory = unsafe { GlobalLock(hmem) as *mut u8 };
    if memory.is_null() {
        unsafe {
            GlobalFree(hmem);
        }
        return Err("锁定剪贴板内存失败".into());
    }

    let header = BITMAPINFOHEADER {
        biSize: header_size as u32,
        biWidth: width_i32,
        // Positive height stores rows bottom-up, as required by CF_DIB.
        biHeight: height_i32,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: pixel_len as u32,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };

    unsafe {
        ptr::copy_nonoverlapping(
            (&header as *const BITMAPINFOHEADER).cast::<u8>(),
            memory,
            header_size,
        );
        let pixels = memory.add(header_size);
        let row_bytes = width as usize * 4;
        for dest_y in 0..height as usize {
            let source_y = height as usize - 1 - dest_y;
            let source_row = &rgba[source_y * row_bytes..(source_y + 1) * row_bytes];
            let dest_row = pixels.add(dest_y * row_bytes);
            for x in 0..width as usize {
                let source = x * 4;
                let dest = dest_row.add(source);
                *dest = source_row[source + 2];
                *dest.add(1) = source_row[source + 1];
                *dest.add(2) = source_row[source];
                *dest.add(3) = 0xff;
            }
        }
        GlobalUnlock(hmem);
    }

    if unsafe { SetClipboardData(CF_DIB, hmem as HANDLE) }.is_null() {
        let error = std::io::Error::last_os_error();
        drop(clipboard_guard);
        unsafe {
            GlobalFree(hmem);
        }
        return Err(format!("写入图片失败: {error}"));
    }

    // SetClipboardData owns hmem after success.
    Ok(())
}
