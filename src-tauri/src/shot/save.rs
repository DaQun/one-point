//! Save screenshot PNG to configured / default directory and copy to clipboard.

use std::path::{Path, PathBuf};

use crate::core::model::AppConfig;

/// Default save directory: config `screenshot_dir` if set, else `Pictures/浮光截图`.
pub fn default_screenshot_dir(config: &AppConfig) -> PathBuf {
    let custom = config.settings.screenshot_dir.trim();
    if !custom.is_empty() {
        return PathBuf::from(custom);
    }
    pictures_dir().join("浮光截图")
}

fn pictures_dir() -> PathBuf {
    // Prefer USERPROFILE\Pictures (standard on Chinese/English Windows).
    if let Ok(home) = std::env::var("USERPROFILE") {
        let p = PathBuf::from(home).join("Pictures");
        if p.is_dir() || !p.exists() {
            return p;
        }
    }
    if let Ok(public) = std::env::var("PUBLIC") {
        return PathBuf::from(public).join("Pictures");
    }
    std::env::temp_dir().join("FuGuang-screenshots")
}

/// Copy `temp_path` into `dest_dir` (or default) as `浮光-YYYYMMDD-HHMMSS.png`.
/// Returns the absolute destination path.
pub fn save_screenshot(
    temp_path: &str,
    dest_dir: Option<&str>,
    config: &AppConfig,
) -> Result<String, String> {
    let src = Path::new(temp_path);
    if !src.is_file() {
        return Err(format!("临时截图不存在: {temp_path}"));
    }

    let dir = match dest_dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => default_screenshot_dir(config),
    };
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建截图目录失败: {e}"))?;

    let name = timestamped_name();
    let dest = unique_path(dir.join(name));
    std::fs::copy(src, &dest).map_err(|e| format!("保存截图失败: {e}"))?;
    Ok(dest.to_string_lossy().into_owned())
}

fn timestamped_name() -> String {
    // YYYYMMDD-HHMMSS from local time (Windows) for readable Chinese filenames.
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;
        let mut st = SYSTEMTIME {
            wYear: 0,
            wMonth: 0,
            wDayOfWeek: 0,
            wDay: 0,
            wHour: 0,
            wMinute: 0,
            wSecond: 0,
            wMilliseconds: 0,
        };
        unsafe { GetLocalTime(&mut st) };
        return format!(
            "浮光-{:04}{:02}{:02}-{:02}{:02}{:02}.png",
            st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
        );
    }
    #[cfg(not(windows))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        format!("浮光-{secs}.png")
    }
}

fn unique_path(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("浮光");
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("png");
    let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
    for i in 1..1000 {
        let candidate = parent.join(format!("{stem}-{i}.{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!("{stem}-{}.{}", std::process::id(), ext))
}

/// Load PNG/image file and place bitmap on the system clipboard.
pub fn copy_image_file_to_clipboard(path: &str) -> Result<(), String> {
    crate::clip::watcher::set_clipboard_image_from_png_path(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::AppConfig;
    use std::io::Write;

    #[test]
    fn default_dir_uses_config_when_set() {
        let mut c = AppConfig::default_v1();
        c.settings.screenshot_dir = r"D:\shots".into();
        assert_eq!(default_screenshot_dir(&c), PathBuf::from(r"D:\shots"));
    }

    #[test]
    fn default_dir_falls_back_to_pictures() {
        let c = AppConfig::default_v1();
        let d = default_screenshot_dir(&c);
        assert!(
            d.ends_with("浮光截图"),
            "expected …/浮光截图, got {}",
            d.display()
        );
    }

    #[test]
    fn save_copies_to_dest() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("temp.png");
        // Minimal valid 1x1 PNG
        let img = image::RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 255]));
        img.save(&src).unwrap();

        let mut c = AppConfig::default_v1();
        c.settings.screenshot_dir = dir.path().join("out").to_string_lossy().into();

        let saved = save_screenshot(src.to_str().unwrap(), None, &c).unwrap();
        assert!(Path::new(&saved).is_file());
        assert!(saved.contains("浮光"));
    }

    #[test]
    fn unique_path_avoids_collision() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("浮光-test.png");
        std::fs::File::create(&p).unwrap().write_all(b"x").unwrap();
        let u = unique_path(p.clone());
        assert_ne!(u, p);
        assert!(!u.exists() || u != p);
    }
}
