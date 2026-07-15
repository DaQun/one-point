//! Region capture via Win32 GDI (physical pixels).
//!
//! Freeze whole monitor once (full-res in memory + compact display file).
//! Crop uses session memory only — no live region fallback.

use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ImageEncoder, RgbaImage};

const MAX_CAPTURE_DIMENSION: u32 = 16_384;
/// Longest edge for freeze *display* files. Crop still uses full-res memory.
const DISPLAY_MAX_EDGE: u32 = 1600;
const DISPLAY_JPEG_QUALITY: u8 = 70;
static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// A captured monitor frame for the active screenshot session.
///
/// `path` is a compact display JPEG for the WebView. `image` is always full
/// physical resolution so crop/export stay lossless relative to the GDI grab.
pub struct CapturedFrame {
    pub path: String,
    pub image: RgbaImage,
    pub pixel_width: u32,
    pub pixel_height: u32,
}

/// Physical monitor bounds (same source as Tauri window placement).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptureBounds {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

fn save_rgba_fast_png(img: &RgbaImage, path: &Path) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("创建临时截图失败: {e}"))?;
    let writer = BufWriter::new(file);
    let encoder = PngEncoder::new_with_quality(writer, CompressionType::Fast, FilterType::NoFilter);
    encoder
        .write_image(
            img.as_raw(),
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| format!("写入临时截图失败: {e}"))
}

fn save_rgba_display_jpeg(img: &RgbaImage, path: &Path) -> Result<(), String> {
    let display = fast_display_rgba(img);
    let (dw, dh) = display.dimensions();
    let pixels = rgba_to_rgb_vec(display.as_ref());

    let file = std::fs::File::create(path).map_err(|e| format!("创建临时预览失败: {e}"))?;
    let writer = BufWriter::with_capacity(256 * 1024, file);
    let encoder = JpegEncoder::new_with_quality(writer, DISPLAY_JPEG_QUALITY);
    encoder
        .write_image(&pixels, dw, dh, image::ExtendedColorType::Rgb8)
        .map_err(|e| format!("写入临时预览失败: {e}"))
}

/// Nearest-neighbor integer downscale so the long edge is <= DISPLAY_MAX_EDGE.
fn fast_display_rgba(img: &RgbaImage) -> std::borrow::Cow<'_, RgbaImage> {
    let (w, h) = img.dimensions();
    let long = w.max(h).max(1);
    if long <= DISPLAY_MAX_EDGE {
        return std::borrow::Cow::Borrowed(img);
    }
    let factor = ((long + DISPLAY_MAX_EDGE - 1) / DISPLAY_MAX_EDGE).max(2);
    let nw = (w / factor).max(1);
    let nh = (h / factor).max(1);
    let src = img.as_raw();
    let mut out = vec![0u8; (nw as usize) * (nh as usize) * 4];
    for y in 0..nh {
        let sy = (y * factor).min(h - 1) as usize;
        let src_row = sy * (w as usize) * 4;
        let dst_row = (y as usize) * (nw as usize) * 4;
        for x in 0..nw {
            let sx = (x * factor).min(w - 1) as usize;
            let si = src_row + sx * 4;
            let di = dst_row + (x as usize) * 4;
            out[di] = src[si];
            out[di + 1] = src[si + 1];
            out[di + 2] = src[si + 2];
            out[di + 3] = 255;
        }
    }
    std::borrow::Cow::Owned(
        RgbaImage::from_raw(nw, nh, out).expect("downscale buffer size matches dimensions"),
    )
}

fn rgba_to_rgb_vec(img: &RgbaImage) -> Vec<u8> {
    let raw = img.as_raw();
    let pixels = raw.len() / 4;
    let mut out = vec![0u8; pixels * 3];
    let mut di = 0;
    for chunk in raw.chunks_exact(4) {
        out[di] = chunk[0];
        out[di + 1] = chunk[1];
        out[di + 2] = chunk[2];
        di += 3;
    }
    out
}

fn validate_capture_dimensions(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err("选区宽高必须大于 0".into());
    }
    if width > MAX_CAPTURE_DIMENSION || height > MAX_CAPTURE_DIMENSION {
        return Err("选区过大".into());
    }
    Ok(())
}

/// Write an RGBA image to a managed temporary PNG and return its path.
pub fn write_rgba_to_temp_png(img: &RgbaImage) -> Result<String, String> {
    let path = temp_image_path("png")?;
    save_rgba_fast_png(img, &path)?;
    Ok(path.to_string_lossy().into_owned())
}

fn write_rgba_to_temp_display_jpeg(img: &RgbaImage) -> Result<String, String> {
    let path = temp_image_path("jpg")?;
    save_rgba_display_jpeg(img, &path)?;
    Ok(path.to_string_lossy().into_owned())
}

/// Best-effort cleanup of old temp freeze/crop files.
pub fn cleanup_old_temp_shots(keep_newest: usize) {
    let dir = std::env::temp_dir().join("FuGuang-screenshots");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut files: Vec<_> = rd
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.path()
                .extension()
                .and_then(|x| x.to_str())
                .map(|x| {
                    x.eq_ignore_ascii_case("png")
                        || x.eq_ignore_ascii_case("jpg")
                        || x.eq_ignore_ascii_case("jpeg")
                })
                .unwrap_or(false)
        })
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            let modified = meta.modified().ok()?;
            Some((e.path(), modified))
        })
        .collect();
    if files.len() <= keep_newest {
        return;
    }
    files.sort_by(|a, b| b.1.cmp(&a.1));
    for (path, _) in files.into_iter().skip(keep_newest) {
        let _ = std::fs::remove_file(path);
    }
}

/// Capture a monitor by explicit physical bounds.
///
/// Display path is a (possibly downscaled) JPEG; `image` stays full resolution.
/// Pure-black / flat frames fail after ROP retry — never returned as `Ok`.
pub fn capture_monitor_bounds_frame(bounds: CaptureBounds) -> Result<CapturedFrame, String> {
    std::thread::spawn(|| cleanup_old_temp_shots(16));

    validate_capture_dimensions(bounds.width, bounds.height)
        .map_err(|_| "显示器尺寸无效或过大".to_string())?;

    let t0 = std::time::Instant::now();
    let image = capture_gdi(bounds.left, bounds.top, bounds.width, bounds.height)?;
    let t_gdi = t0.elapsed();
    let pixel_width = image.width();
    let pixel_height = image.height();

    let t1 = std::time::Instant::now();
    let path = write_rgba_to_temp_display_jpeg(&image).or_else(|e| {
        eprintln!("[FuGuang/浮光] 冻结预览 JPEG 失败，回退 PNG: {e}");
        write_rgba_to_temp_png(&image)
    })?;
    let t_enc = t1.elapsed();
    eprintln!(
        "[FuGuang/浮光] freeze {pixel_width}x{pixel_height}: gdi={t_gdi:?} encode={t_enc:?} total={:?}",
        t0.elapsed()
    );

    Ok(CapturedFrame {
        path,
        image,
        pixel_width,
        pixel_height,
    })
}

/// Crop an RGBA image; validates requested region against image bounds.
pub fn crop_rgba_image(
    img: &RgbaImage,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> Result<RgbaImage, String> {
    validate_capture_dimensions(width, height)?;
    let img_w = img.width();
    let img_h = img.height();

    if x < 0 || y < 0 {
        return Err("选区超出屏幕范围".into());
    }
    let x0 = x as u32;
    let y0 = y as u32;
    if x0 >= img_w || y0 >= img_h {
        return Err("选区超出屏幕范围".into());
    }
    if width > img_w - x0 || height > img_h - y0 {
        return Err("选区超出屏幕范围".into());
    }

    Ok(image::imageops::crop_imm(img, x0, y0, width, height).to_image())
}

/// Temp image path under `%TEMP%/FuGuang-screenshots/shot-{pid}-{ms}-{seq}.{ext}`.
pub fn temp_image_path(ext: &str) -> Result<PathBuf, String> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join("FuGuang-screenshots");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建临时目录失败: {e}"))?;
    let seq = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let ext = ext.trim_start_matches('.').to_ascii_lowercase();
    let ext = if ext.is_empty() { "png".into() } else { ext };
    Ok(dir.join(format!("shot-{}-{}-{seq}.{ext}", std::process::id(), ts)))
}

pub fn temp_png_path() -> Result<PathBuf, String> {
    temp_image_path("png")
}

/// Write PNG bytes to a new temp file; returns absolute path.
pub fn write_temp_png(bytes: &[u8]) -> Result<String, String> {
    if bytes.is_empty() {
        return Err("PNG 数据为空".into());
    }
    if bytes.len() < 8 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
        return Err("无效的 PNG 数据".into());
    }
    let path = temp_png_path()?;
    std::fs::write(&path, bytes).map_err(|e| format!("写入临时 PNG 失败: {e}"))?;
    Ok(path.to_string_lossy().into_owned())
}

/// Heuristic: pure black / nearly flat frames are failed captures.
///
/// Used after GDI BitBlt to reject black-screen results instead of handing
/// them to the overlay as a successful freeze.
pub(crate) fn looks_like_failed_capture(avg: u64, min_v: u8, max_v: u8) -> bool {
    let range = max_v.saturating_sub(min_v);
    // Pure / near-black flat, low-contrast dark, or pure white flat.
    range < 8 || (max_v < 120 && range < 40) || (avg > 250 && range < 8)
}

fn sample_luma_stats(pixels: &[u8]) -> (u64, u8, u8) {
    let pixel_count = pixels.len() / 4;
    let sample_step = (pixel_count / 4096).max(1);
    let mut sum = 0u64;
    let mut samples = 0u64;
    let mut min_v = 255u8;
    let mut max_v = 0u8;
    let mut i = 0usize;
    while i < pixel_count {
        let o = i * 4;
        let v = pixels[o]
            .saturating_add(pixels[o + 1])
            .saturating_add(pixels[o + 2])
            / 3;
        sum += v as u64;
        samples += 1;
        min_v = min_v.min(v);
        max_v = max_v.max(v);
        i += sample_step;
    }
    let avg = if samples > 0 { sum / samples } else { 0 };
    (avg, min_v, max_v)
}

const QUALITY_FAIL_MSG: &str = "截取画面异常（可能为黑屏），请重试";

#[cfg(windows)]
fn capture_gdi(x: i32, y: i32, width: u32, height: u32) -> Result<RgbaImage, String> {
    // Hard order: SRCCOPY|CAPTUREBLT first, then quality sample; on failure retry SRCCOPY only.
    let first = capture_gdi_with_rop(x, y, width, height, true)?;
    let (avg, min_v, max_v) = sample_luma_stats(first.as_raw());
    eprintln!(
        "[FuGuang/浮光] capture_gdi {width}x{height} @({x},{y}) rop=CAPTUREBLT avg={avg} min={min_v} max={max_v}"
    );
    if !looks_like_failed_capture(avg, min_v, max_v) {
        return Ok(first);
    }

    eprintln!("[FuGuang/浮光] capture looks failed — retry SRCCOPY only");
    let retry = capture_gdi_with_rop(x, y, width, height, false)?;
    let (a2, mn2, mx2) = sample_luma_stats(retry.as_raw());
    eprintln!(
        "[FuGuang/浮光] capture_gdi retry rop=SRCCOPY avg={a2} min={mn2} max={mx2}"
    );
    if looks_like_failed_capture(a2, mn2, mx2) {
        return Err(QUALITY_FAIL_MSG.into());
    }
    Ok(retry)
}

#[cfg(windows)]
fn capture_gdi_with_rop(
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    use_capture_blt: bool,
) -> Result<RgbaImage, String> {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GdiFlush,
        GetDC, GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
    };

    const CAPTUREBLT: u32 = 0x4000_0000;
    let rop = if use_capture_blt {
        SRCCOPY | CAPTUREBLT
    } else {
        SRCCOPY
    };

    let w = width as i32;
    let h = height as i32;
    let pixel_count = (width as usize).saturating_mul(height as usize);

    unsafe {
        // GetDC(NULL) = virtual screen. Never GetDC(GetDesktopWindow()).
        let hdc_screen: HDC = GetDC(0 as HWND);
        if hdc_screen.is_null() {
            return Err("GetDC 失败".into());
        }

        let hdc_mem: HDC = CreateCompatibleDC(hdc_screen);
        if hdc_mem.is_null() {
            ReleaseDC(0 as HWND, hdc_screen);
            return Err("CreateCompatibleDC 失败".into());
        }

        let hbm: HBITMAP = CreateCompatibleBitmap(hdc_screen, w, h);
        if hbm.is_null() {
            DeleteDC(hdc_mem);
            ReleaseDC(0 as HWND, hdc_screen);
            return Err("CreateCompatibleBitmap 失败".into());
        }

        let old: HGDIOBJ = SelectObject(hdc_mem, hbm as HGDIOBJ);
        let blt_ok = BitBlt(hdc_mem, 0, 0, w, h, hdc_screen, x, y, rop);
        let _ = GdiFlush();

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [std::mem::zeroed()],
        };

        let mut bgra = vec![0u8; pixel_count.saturating_mul(4)];
        let lines = if blt_ok != 0 {
            GetDIBits(
                hdc_screen,
                hbm,
                0,
                height,
                bgra.as_mut_ptr() as *mut _,
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        SelectObject(hdc_mem, old);
        DeleteObject(hbm as HGDIOBJ);
        DeleteDC(hdc_mem);
        ReleaseDC(0 as HWND, hdc_screen);

        if blt_ok == 0 {
            return Err("BitBlt 捕获失败".into());
        }
        if lines == 0 {
            return Err("GetDIBits 失败".into());
        }

        // BGRA → RGBA, force opaque alpha.
        for chunk in bgra.chunks_exact_mut(4) {
            let b = chunk[0];
            chunk[0] = chunk[2];
            chunk[2] = b;
            chunk[3] = 255;
        }

        RgbaImage::from_raw(width, height, bgra).ok_or_else(|| "构造图像缓冲失败".to_string())
    }
}

#[cfg(not(windows))]
fn capture_gdi(_x: i32, _y: i32, _width: u32, _height: u32) -> Result<RgbaImage, String> {
    Err("截图仅支持 Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pure_black_is_failed() {
        assert!(looks_like_failed_capture(0, 0, 0));
    }

    #[test]
    fn normal_range_is_ok() {
        assert!(!looks_like_failed_capture(120, 10, 240));
    }

    #[test]
    fn low_contrast_dark_is_failed() {
        assert!(looks_like_failed_capture(40, 30, 50));
    }

    #[test]
    fn rejects_zero_size_dimensions() {
        let err = validate_capture_dimensions(0, 10).unwrap_err();
        assert!(err.contains("宽高") || err.contains("0"));
    }

    #[test]
    fn rejects_huge_dimensions() {
        let err = validate_capture_dimensions(20_000, 10).unwrap_err();
        assert!(err.contains("过大"));
    }

    #[test]
    fn crop_rgba_region() {
        let mut img = RgbaImage::from_pixel(20, 20, image::Rgba([10, 20, 30, 255]));
        for y in 5..9 {
            for x in 5..9 {
                img.put_pixel(x, y, image::Rgba([200, 100, 50, 255]));
            }
        }
        let cropped = crop_rgba_image(&img, 5, 5, 4, 4).unwrap();
        assert_eq!(cropped.dimensions(), (4, 4));
        assert_eq!(cropped.get_pixel(0, 0).0, [200, 100, 50, 255]);
    }

    #[test]
    fn crop_rejects_out_of_bounds() {
        let img = RgbaImage::from_pixel(10, 10, image::Rgba([1, 2, 3, 255]));
        let err = crop_rgba_image(&img, 8, 0, 4, 4).unwrap_err();
        assert!(err.contains("超出"));
    }

    #[test]
    fn crop_rejects_zero_size() {
        let img = RgbaImage::from_pixel(10, 10, image::Rgba([1, 2, 3, 255]));
        let err = crop_rgba_image(&img, 0, 0, 0, 4).unwrap_err();
        assert!(err.contains("宽高") || err.contains("0"));
    }

    #[test]
    fn temp_paths_are_unique() {
        let first = temp_png_path().unwrap();
        let second = temp_png_path().unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn write_temp_png_rejects_garbage() {
        let err = write_temp_png(b"not a png").unwrap_err();
        assert!(err.contains("无效") || err.contains("PNG"));
    }
}
