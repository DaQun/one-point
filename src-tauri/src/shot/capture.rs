//! Region capture via **xcap** (Windows DXGI under the hood).
//!
//! Freeze whole monitor once (full-res in memory + compact display JPEG).
//! Crop uses session memory only — no live region fallback.

use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ImageEncoder, RgbaImage};

const MAX_CAPTURE_DIMENSION: u32 = 16_384;
/// Soft cap only for pathological multi-monitor virtual desktops.
const DISPLAY_MAX_EDGE: u32 = 8192;
const DISPLAY_JPEG_QUALITY: u8 = 95;
static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// A captured monitor frame for the active screenshot session.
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

fn paste_rgba(canvas: &mut RgbaImage, source: &RgbaImage, x: u32, y: u32) -> Result<(), String> {
    if x > canvas.width()
        || y > canvas.height()
        || source.width() > canvas.width().saturating_sub(x)
        || source.height() > canvas.height().saturating_sub(y)
    {
        return Err("显示器画面超出虚拟桌面范围".into());
    }

    for row in 0..source.height() {
        let dest_y = y + row;
        let dest_start = ((dest_y * canvas.width() + x) * 4) as usize;
        let src_start = (row * source.width() * 4) as usize;
        let len = (source.width() * 4) as usize;
        canvas.as_mut()[dest_start..dest_start + len]
            .copy_from_slice(&source.as_raw()[src_start..src_start + len]);
    }
    Ok(())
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

fn fast_display_rgba(img: &RgbaImage) -> std::borrow::Cow<'_, RgbaImage> {
    let (w, h) = img.dimensions();
    let long = w.max(h).max(1);
    if long <= DISPLAY_MAX_EDGE {
        return std::borrow::Cow::Borrowed(img);
    }
    let scale = DISPLAY_MAX_EDGE as f32 / long as f32;
    let nw = ((w as f32) * scale).round().max(1.0) as u32;
    let nh = ((h as f32) * scale).round().max(1.0) as u32;
    std::borrow::Cow::Owned(image::imageops::resize(
        img,
        nw,
        nh,
        image::imageops::FilterType::Triangle,
    ))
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
    let dir = std::env::temp_dir().join("OnePoint-screenshots");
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
                        || x.eq_ignore_ascii_case("json")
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

fn encode_captured_frame(
    image: RgbaImage,
    t0: std::time::Instant,
    t_cap: std::time::Duration,
) -> Result<CapturedFrame, String> {
    let pixel_width = image.width();
    let pixel_height = image.height();
    if pixel_width == 0 || pixel_height == 0 {
        return Err("xcap 返回空画面".into());
    }

    let (avg, min_v, max_v) = sample_luma_stats(image.as_raw());
    eprintln!(
        "[OnePoint/一点] capture_xcap {pixel_width}x{pixel_height} avg={avg} min={min_v} max={max_v}"
    );
    if looks_like_failed_capture(avg, min_v, max_v) {
        return Err("截取画面异常（可能为黑屏），请重试".into());
    }

    let t1 = std::time::Instant::now();
    let path = write_rgba_to_temp_display_jpeg(&image).or_else(|e| {
        eprintln!("[OnePoint/一点] 冻结预览 JPEG 失败，回退 PNG: {e}");
        write_rgba_to_temp_png(&image)
    })?;
    let t_enc = t1.elapsed();
    eprintln!(
        "[OnePoint/一点] freeze {pixel_width}x{pixel_height}: backend=xcap cap={t_cap:?} encode={t_enc:?} total={:?}",
        t0.elapsed()
    );

    Ok(CapturedFrame {
        path,
        image,
        pixel_width,
        pixel_height,
    })
}

/// Capture by stable **xcap** monitor index (`Monitor::all()` order).
pub fn capture_monitor_index_frame(index: u32) -> Result<CapturedFrame, String> {
    std::thread::spawn(|| cleanup_old_temp_shots(16));
    let t0 = std::time::Instant::now();
    let monitor = super::monitor::xcap_monitor_at_index(index)?;
    let mx = monitor.x().unwrap_or(0);
    let my = monitor.y().unwrap_or(0);
    let mw = monitor.width().unwrap_or(0);
    let mh = monitor.height().unwrap_or(0);
    eprintln!(
        "[OnePoint/一点] xcap capture index={index} ({},{},{}x{}) name={:?}",
        mx,
        my,
        mw,
        mh,
        monitor.name().ok()
    );
    validate_capture_dimensions(mw.max(1), mh.max(1))
        .map_err(|_| "显示器尺寸无效或过大".to_string())?;

    let image = monitor
        .capture_image()
        .map_err(|e| format!("xcap 截屏失败: {e}"))?;
    encode_captured_frame(image, t0, t0.elapsed())
}

/// Capture a monitor by physical bounds using **xcap** (bounds → from_point / nearest).
///
/// Display path is full-resolution JPEG; `image` stays full res for crop.
pub fn capture_monitor_bounds_frame(bounds: CaptureBounds) -> Result<CapturedFrame, String> {
    std::thread::spawn(|| cleanup_old_temp_shots(16));

    validate_capture_dimensions(bounds.width, bounds.height)
        .map_err(|_| "显示器尺寸无效或过大".to_string())?;

    let t0 = std::time::Instant::now();
    let monitor = super::monitor::xcap_monitor_for_bounds(bounds)?;
    let mx = monitor.x().unwrap_or(bounds.left);
    let my = monitor.y().unwrap_or(bounds.top);
    let mw = monitor.width().unwrap_or(bounds.width);
    let mh = monitor.height().unwrap_or(bounds.height);
    eprintln!(
        "[OnePoint/一点] xcap monitor match req=({},{},{}x{}) got=({},{},{}x{}) name={:?}",
        bounds.left,
        bounds.top,
        bounds.width,
        bounds.height,
        mx,
        my,
        mw,
        mh,
        monitor.name().ok()
    );

    let image = monitor
        .capture_image()
        .map_err(|e| format!("xcap 截屏失败: {e}"))?;
    encode_captured_frame(image, t0, t0.elapsed())
}

/// Capture every display and compose them into one virtual-desktop frame.
pub fn capture_virtual_desktop_frame() -> Result<(CaptureBounds, CapturedFrame), String> {
    std::thread::spawn(|| cleanup_old_temp_shots(16));
    let t0 = std::time::Instant::now();
    let monitors = xcap::Monitor::all().map_err(|e| format!("枚举显示器失败 (xcap): {e}"))?;
    if monitors.is_empty() {
        return Err("未找到任何显示器".into());
    }

    let mut monitor_bounds = Vec::with_capacity(monitors.len());
    for monitor in &monitors {
        monitor_bounds.push(super::monitor::monitor_to_bounds(monitor)?);
    }
    let virtual_bounds = super::monitor::enclosing_bounds(&monitor_bounds)?;
    validate_capture_dimensions(virtual_bounds.width, virtual_bounds.height)
        .map_err(|_| "虚拟桌面尺寸无效或过大".to_string())?;

    let mut canvas = RgbaImage::from_pixel(
        virtual_bounds.width,
        virtual_bounds.height,
        image::Rgba([0, 0, 0, 255]),
    );
    for (index, monitor) in monitors.into_iter().enumerate() {
        let bounds = monitor_bounds[index];
        eprintln!(
            "[OnePoint/一点] xcap capture virtual monitor#{index} ({},{},{}x{}) name={:?}",
            bounds.left,
            bounds.top,
            bounds.width,
            bounds.height,
            monitor.name().ok()
        );
        let image = monitor
            .capture_image()
            .map_err(|e| format!("xcap 截屏失败: {e}"))?;
        if image.width() != bounds.width || image.height() != bounds.height {
            return Err(format!(
                "显示器截图尺寸不匹配: expect {}x{}, got {}x{}",
                bounds.width,
                bounds.height,
                image.width(),
                image.height()
            ));
        }
        let dx = u32::try_from(i64::from(bounds.left) - i64::from(virtual_bounds.left))
            .map_err(|_| "显示器横坐标无效".to_string())?;
        let dy = u32::try_from(i64::from(bounds.top) - i64::from(virtual_bounds.top))
            .map_err(|_| "显示器纵坐标无效".to_string())?;
        paste_rgba(&mut canvas, &image, dx, dy)?;
    }

    let frame = encode_captured_frame(canvas, t0, t0.elapsed())?;
    Ok((virtual_bounds, frame))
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

/// Temp image path under `%TEMP%/OnePoint-screenshots/shot-{pid}-{ms}-{seq}.{ext}`.
pub fn temp_image_path(ext: &str) -> Result<PathBuf, String> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join("OnePoint-screenshots");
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
pub(crate) fn looks_like_failed_capture(avg: u64, min_v: u8, max_v: u8) -> bool {
    let range = max_v.saturating_sub(min_v);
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
    fn paste_rgba_places_monitor_at_virtual_offset() {
        let mut canvas = RgbaImage::from_pixel(4, 2, image::Rgba([0, 0, 0, 255]));
        let source = RgbaImage::from_pixel(2, 2, image::Rgba([200, 10, 20, 255]));

        paste_rgba(&mut canvas, &source, 2, 0).unwrap();

        assert_eq!(canvas.get_pixel(1, 1).0, [0, 0, 0, 255]);
        assert_eq!(canvas.get_pixel(2, 0).0, [200, 10, 20, 255]);
        assert_eq!(canvas.get_pixel(3, 1).0, [200, 10, 20, 255]);
    }

    #[test]
    fn paste_rgba_rejects_out_of_bounds_monitor() {
        let mut canvas = RgbaImage::new(4, 2);
        let source = RgbaImage::new(2, 2);

        assert!(paste_rgba(&mut canvas, &source, 3, 0).is_err());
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
