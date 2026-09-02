//! Extract Windows shell icons for apps (.exe / .lnk / files) as PNG.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::Cursor;
use std::path::{Path, PathBuf};

use crate::core::config_io;

/// Return a cached PNG path for the file's shell icon, extracting on first use.
/// Size is the square icon edge in pixels (logical shell size; we render at 32).
pub fn icon_png_path(file_path: &str) -> Result<PathBuf, String> {
    let file_path = file_path.trim();
    if file_path.is_empty() {
        return Err("路径为空".into());
    }
    if !Path::new(file_path).exists() {
        return Err("文件不存在".into());
    }

    let cache = icon_cache_dir();
    fs::create_dir_all(&cache).map_err(|e| format!("创建图标缓存目录失败: {e}"))?;

    let key = path_cache_key(file_path);
    let out = cache.join(format!("{key}.png"));
    if out.is_file() {
        return Ok(out);
    }

    let png = extract_shell_icon_png(file_path, 32)?;
    fs::write(&out, &png).map_err(|e| format!("写入图标缓存失败: {e}"))?;
    Ok(out)
}

pub(crate) fn icon_cache_dir() -> PathBuf {
    config_io::config_dir().join("icons")
}

fn path_cache_key(path: &str) -> String {
    let mut h = DefaultHasher::new();
    path.to_lowercase().hash(&mut h);
    // Also hash mtime so icon updates when the file changes.
    if let Ok(meta) = fs::metadata(path) {
        if let Ok(modified) = meta.modified() {
            modified.hash(&mut h);
        }
        meta.len().hash(&mut h);
    }
    format!("{:016x}", h.finish())
}

#[cfg(windows)]
fn extract_shell_icon_png(path: &str, size: i32) -> Result<Vec<u8>, String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    use image::codecs::png::PngEncoder;
    use image::{ExtendedColorType, ImageEncoder};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
        SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
    };
    use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL, HICON};

    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut sfi: SHFILEINFOW = unsafe { std::mem::zeroed() };
    let flags = SHGFI_ICON | SHGFI_LARGEICON;
    let ok = unsafe {
        SHGetFileInfoW(
            wide.as_ptr(),
            0,
            &mut sfi,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            flags,
        )
    };
    if ok == 0 || sfi.hIcon.is_null() {
        return Err("无法获取文件图标".into());
    }
    let hicon: HICON = sfi.hIcon;

    let result = (|| unsafe {
        let hdc_screen = GetDC(0 as HWND);
        if hdc_screen.is_null() {
            return Err("GetDC failed".into());
        }
        let hdc = CreateCompatibleDC(hdc_screen);
        if hdc.is_null() {
            ReleaseDC(0 as HWND, hdc_screen);
            return Err("CreateCompatibleDC failed".into());
        }

        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB as u32,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };

        let mut bits: *mut core::ffi::c_void = ptr::null_mut();
        let hbmp = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        if hbmp.is_null() || bits.is_null() {
            DeleteDC(hdc);
            ReleaseDC(0 as HWND, hdc_screen);
            return Err("CreateDIBSection failed".into());
        }

        let old = SelectObject(hdc, hbmp as HGDIOBJ);
        // Transparent-ish clear (0 alpha)
        let pixel_bytes = (size * size * 4) as usize;
        let raw = std::slice::from_raw_parts_mut(bits as *mut u8, pixel_bytes);
        raw.fill(0);

        let drawn = DrawIconEx(hdc, 0, 0, hicon, size, size, 0, ptr::null_mut(), DI_NORMAL);
        if drawn == 0 {
            SelectObject(hdc, old);
            DeleteObject(hbmp as HGDIOBJ);
            DeleteDC(hdc);
            ReleaseDC(0 as HWND, hdc_screen);
            return Err("DrawIconEx failed".into());
        }

        // BGRA (Windows) → RGBA (image)
        let mut rgba = Vec::with_capacity(pixel_bytes);
        for px in raw.chunks_exact(4) {
            rgba.push(px[2]); // R
            rgba.push(px[1]); // G
            rgba.push(px[0]); // B
                              // If alpha is 0 but color is non-black, force opaque (some icons lack alpha).
            let a = if px[3] == 0 && (px[0] != 0 || px[1] != 0 || px[2] != 0) {
                255
            } else {
                px[3]
            };
            rgba.push(a);
        }

        SelectObject(hdc, old);
        DeleteObject(hbmp as HGDIOBJ);
        DeleteDC(hdc);
        ReleaseDC(0 as HWND, hdc_screen);

        let mut png = Vec::new();
        {
            let encoder = PngEncoder::new(Cursor::new(&mut png));
            encoder
                .write_image(&rgba, size as u32, size as u32, ExtendedColorType::Rgba8)
                .map_err(|e| format!("PNG encode failed: {e}"))?;
        }
        Ok(png)
    })();

    unsafe {
        DestroyIcon(hicon);
    }
    result
}

#[cfg(not(windows))]
fn extract_shell_icon_png(_path: &str, _size: i32) -> Result<Vec<u8>, String> {
    Err("仅支持 Windows".into())
}
