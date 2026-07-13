//! Scan Windows Start Menu Programs for `.lnk` / `.exe` entries.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::{build_keywords, AppEntry};

/// Recursively scan Start Menu Programs roots for launchable entries.
pub fn scan_apps() -> Vec<AppEntry> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for root in start_menu_roots() {
        if !root.is_dir() {
            continue;
        }
        walk_dir(&root, &mut seen, &mut out);
    }

    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

fn start_menu_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        roots.push(
            PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Ok(program_data) = std::env::var("ProgramData") {
        roots.push(
            PathBuf::from(program_data)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    roots
}

fn walk_dir(dir: &Path, seen: &mut HashSet<String>, out: &mut Vec<AppEntry>) {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            // Skip installer/uninstaller-ish noise folders lightly by name later if needed.
            walk_dir(&path, seen, out);
            continue;
        }
        if let Some(app) = entry_from_path(&path) {
            let key = format!("{}|{}", app.name.to_lowercase(), app.path.to_lowercase());
            if seen.insert(key) {
                out.push(app);
            }
        }
    }
}

fn entry_from_path(path: &Path) -> Option<AppEntry> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())?;

    if ext != "lnk" && ext != "exe" {
        return None;
    }

    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown")
        .to_string();

    // Skip common uninstall shortcuts.
    let lower = name.to_lowercase();
    if lower.contains("uninstall")
        || lower.contains("卸载")
        || lower.starts_with("unins")
    {
        return None;
    }

    // Prefer resolved .lnk target when possible; otherwise keep the .lnk path
    // (Windows shell open handles shortcuts).
    let launch_path = if ext == "lnk" {
        resolve_lnk_target(path).unwrap_or_else(|| path.to_string_lossy().into_owned())
    } else {
        path.to_string_lossy().into_owned()
    };

    let keywords = build_keywords(&name);

    Some(AppEntry {
        name,
        path: launch_path,
        keywords,
    })
}

/// Minimal Shell Link local-path extraction (ANSI/Unicode LinkInfo).
/// Returns None if the file is not a parseable shell link or has no local path.
fn resolve_lnk_target(lnk: &Path) -> Option<String> {
    let data = fs::read(lnk).ok()?;
    if data.len() < 0x4c {
        return None;
    }
    // Header: must start with size 0x4C
    let header_size = u32::from_le_bytes(data[0..4].try_into().ok()?);
    if header_size != 0x4c {
        return None;
    }
    // LinkFlags at offset 0x14
    let flags = u32::from_le_bytes(data[0x14..0x18].try_into().ok()?);
    let has_link_target_id_list = flags & 0x01 != 0;
    let has_link_info = flags & 0x02 != 0;
    if !has_link_info {
        return None;
    }

    let mut offset = header_size as usize;
    if has_link_target_id_list {
        if data.len() < offset + 2 {
            return None;
        }
        let id_list_size = u16::from_le_bytes(data[offset..offset + 2].try_into().ok()?) as usize;
        offset = offset.checked_add(2)?.checked_add(id_list_size)?;
    }

    if data.len() < offset + 0x1c {
        return None;
    }
    let link_info_size =
        u32::from_le_bytes(data[offset..offset + 4].try_into().ok()?) as usize;
    if link_info_size < 0x1c || data.len() < offset + link_info_size {
        return None;
    }
    let link_info = &data[offset..offset + link_info_size];
    let link_info_flags = u32::from_le_bytes(link_info[0x08..0x0c].try_into().ok()?);
    let volume_id_and_local_base_path = link_info_flags & 0x01 != 0;
    if !volume_id_and_local_base_path {
        return None;
    }

    let local_base_path_offset =
        u32::from_le_bytes(link_info[0x10..0x14].try_into().ok()?) as usize;
    if local_base_path_offset == 0 || local_base_path_offset >= link_info.len() {
        return None;
    }

    // Prefer Unicode local base path if present (LinkInfo header >= 0x24).
    let link_info_header_size =
        u32::from_le_bytes(link_info[0x04..0x08].try_into().ok()?) as usize;
    if link_info_header_size >= 0x24 {
        let uni_off =
            u32::from_le_bytes(link_info[0x1c..0x20].try_into().ok()?) as usize;
        if uni_off > 0 && uni_off < link_info.len() {
            if let Some(s) = read_utf16z(&link_info[uni_off..]) {
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
    }

    read_cstring(&link_info[local_base_path_offset..])
}

fn read_cstring(bytes: &[u8]) -> Option<String> {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let s = String::from_utf8_lossy(&bytes[..end]).into_owned();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn read_utf16z(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 2 {
        return None;
    }
    let mut u16s = Vec::new();
    let mut i = 0;
    while i + 1 < bytes.len() {
        let u = u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        if u == 0 {
            break;
        }
        u16s.push(u);
        i += 2;
    }
    let s = String::from_utf16_lossy(&u16s);
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_menu_roots_nonempty_on_windows() {
        let roots = start_menu_roots();
        // On CI/dev Windows APPDATA/ProgramData should exist.
        assert!(!roots.is_empty() || cfg!(not(windows)));
    }
}
