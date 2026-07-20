//! Toggle / activate external apps on Windows.
//!
//! Behavior for app bindings (and search launch):
//! - If a matching top-level window is already the foreground window → minimize it
//! - Else if the app is running → restore + bring a main window to front
//! - Else → spawn / shell-open the path

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::app_index;
use crate::shell::hotkeys;

/// Launch or toggle an application at `path`.
///
/// On non-Windows platforms this always launches (no window enum).
pub fn launch_or_toggle(path: &str) -> Result<(), String> {
    let path = path.trim();
    if path.is_empty() {
        return Err("路径不能为空".into());
    }

    let resolved = app_index::normalize_launch_path(path);
    let match_path = if resolved.is_empty() {
        path.to_string()
    } else {
        resolved
    };

    #[cfg(windows)]
    {
        match try_toggle_or_activate(&match_path) {
            ToggleResult::Minimized | ToggleResult::Activated => {
                hotkeys::debug_log(&format!(
                    "app_toggle: handled running app for `{match_path}`"
                ));
                return Ok(());
            }
            ToggleResult::NotRunning => {
                hotkeys::debug_log(&format!(
                    "app_toggle: not running, launching `{match_path}`"
                ));
            }
        }
    }

    spawn_or_open(path, &match_path)
}

fn spawn_or_open(original: &str, resolved: &str) -> Result<(), String> {
    // Prefer resolved exe when it exists; fall back to original (.lnk shell open).
    let candidates = [resolved, original];
    for c in candidates {
        if c.is_empty() {
            continue;
        }
        let p = Path::new(c);
        if !p.exists() && c.contains(['\\', '/']) {
            continue;
        }
        // Bare names (notepad) or existing files.
        if !c.contains(['\\', '/']) {
            let status = Command::new("cmd")
                .args(["/C", "start", "", c])
                .spawn()
                .map_err(|e| format!("无法打开: {e}"))?;
            let _ = status;
            return Ok(());
        }
        if p.exists() {
            match Command::new(c).spawn() {
                Ok(_) => return Ok(()),
                Err(_) => {
                    return open::that(c).map_err(|e| format!("无法打开: {e}"));
                }
            }
        }
    }
    // Last resort: shell-open original path.
    if Path::new(original).exists() || !original.contains(['\\', '/']) {
        return open::that(original).map_err(|e| format!("无法打开: {e}"));
    }
    Err(format!("路径不存在: {original}"))
}

#[cfg(windows)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToggleResult {
    Minimized,
    Activated,
    NotRunning,
}

#[cfg(windows)]
fn try_toggle_or_activate(target_path: &str) -> ToggleResult {
    let target_norm = normalize_path_key(target_path);
    let target_name = file_name_key(target_path);
    if target_name.is_empty() {
        return ToggleResult::NotRunning;
    }

    // Skip obvious non-process launchables (still open via shell).
    let ext = Path::new(target_path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(ext.as_str(), "lnk" | "url" | "bat" | "cmd" | "ps1") {
        // Still try name match for resolved paths only; .lnk without resolve can't match.
        if ext == "lnk" {
            return ToggleResult::NotRunning;
        }
    }

    let windows = collect_matching_windows(&target_norm, &target_name);
    if windows.is_empty() {
        return ToggleResult::NotRunning;
    }

    let fg = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    let fg_is_ours = !fg.is_null()
        && windows.iter().any(|w| w.hwnd == fg)
        && unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsIconic(fg) == 0 }
        && unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(fg) != 0 };

    if fg_is_ours {
        // Only minimize the foreground window. Bulk-minimizing every HWND of
        // Electron apps (Feishu/Lark) can leave them unresponsive to clicks.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::ShowWindowAsync(
                fg,
                windows_sys::Win32::UI::WindowsAndMessaging::SW_MINIMIZE,
            );
        }
        hotkeys::debug_log(&format!(
            "app_toggle: minimized foreground hwnd={fg:?} for `{target_name}`"
        ));
        return ToggleResult::Minimized;
    }

    // Prefer a real UI surface: visible + titled, then minimized, then any.
    let best = windows
        .iter()
        .find(|w| w.visible && !w.minimized && w.has_title)
        .or_else(|| windows.iter().find(|w| w.visible && !w.minimized))
        .or_else(|| windows.iter().find(|w| w.minimized && w.has_title))
        .or_else(|| windows.iter().find(|w| w.minimized))
        .or_else(|| windows.iter().find(|w| w.visible && w.has_title))
        .or_else(|| windows.iter().find(|w| w.visible))
        .unwrap_or(&windows[0]);

    activate_window(best.hwnd);
    hotkeys::debug_log(&format!(
        "app_toggle: activated hwnd={:?} for `{target_name}`",
        best.hwnd
    ));
    ToggleResult::Activated
}

#[cfg(windows)]
#[derive(Clone, Copy)]
struct MatchWindow {
    hwnd: windows_sys::Win32::Foundation::HWND,
    visible: bool,
    minimized: bool,
    has_title: bool,
}

#[cfg(windows)]
struct EnumCtx {
    target_norm: String,
    target_name: String,
    found: Vec<MatchWindow>,
}

#[cfg(windows)]
fn collect_matching_windows(target_norm: &str, target_name: &str) -> Vec<MatchWindow> {
    use windows_sys::Win32::UI::WindowsAndMessaging::EnumWindows;

    let mut ctx = EnumCtx {
        target_norm: target_norm.to_string(),
        target_name: target_name.to_string(),
        found: Vec::new(),
    };

    unsafe {
        let _ = EnumWindows(Some(enum_windows_proc), &mut ctx as *mut _ as isize);
    }
    ctx.found
}

#[cfg(windows)]
unsafe extern "system" fn enum_windows_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::BOOL {
    use windows_sys::Win32::Foundation::TRUE;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, GW_OWNER, GWL_EXSTYLE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };

    let ctx = &mut *(lparam as *mut EnumCtx);

    // Top-level only (no owner).
    if !GetWindow(hwnd, GW_OWNER).is_null() {
        return TRUE;
    }

    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    let is_tool = (ex & WS_EX_TOOLWINDOW) != 0;
    let is_app = (ex & WS_EX_APPWINDOW) != 0;
    if is_tool && !is_app {
        return TRUE;
    }

    let visible = IsWindowVisible(hwnd) != 0;
    let minimized = IsIconic(hwnd) != 0;
    let title_len = GetWindowTextLengthW(hwnd);

    // Skip empty-title invisible non-minimized ghosts (helpers, message-only-ish).
    if !visible && !minimized && title_len == 0 && !is_app {
        return TRUE;
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 {
        return TRUE;
    }

    let Some(exe) = process_image_path(pid) else {
        return TRUE;
    };

    if !path_matches(&ctx.target_norm, &ctx.target_name, &exe) {
        return TRUE;
    }

    // Prefer windows that look like UI surfaces.
    if !visible && !minimized && title_len == 0 {
        return TRUE;
    }

    ctx.found.push(MatchWindow {
        hwnd,
        visible,
        minimized,
        has_title: title_len > 0,
    });
    TRUE
}

#[cfg(windows)]
fn process_image_path(pid: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = [0u16; 512];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(handle);
        if ok == 0 || size == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..size as usize]))
    }
}

#[cfg(windows)]
fn path_matches(target_norm: &str, target_name: &str, process_path: &str) -> bool {
    let proc_norm = normalize_path_key(process_path);
    if !target_norm.is_empty() && target_norm.eq_ignore_ascii_case(&proc_norm) {
        return true;
    }
    let proc_name = file_name_key(process_path);
    if target_name.is_empty() || proc_name.is_empty() {
        return false;
    }
    // Exact file name match (Feishu.exe ↔ Feishu.exe).
    if target_name.eq_ignore_ascii_case(&proc_name) {
        return true;
    }
    // Stem match: ignore extension differences.
    let t_stem = Path::new(target_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(target_name);
    let p_stem = Path::new(&proc_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&proc_name);
    t_stem.eq_ignore_ascii_case(p_stem)
}

/// Bring an external app window forward without touching its input queue.
///
/// Never use `AttachThreadInput` against third-party apps (Feishu/Electron): if
/// detach races or the target is mid-startup, their UI can stop accepting clicks.
/// Prefer async show + SetForegroundWindow; hotkey delivery already grants us
/// temporary foreground rights on Windows.
#[cfg(windows)]
fn activate_window(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, IsIconic, SetForegroundWindow, SetWindowPos, ShowWindowAsync,
        HWND_TOP, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_RESTORE, SW_SHOW,
    };

    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindowAsync(hwnd, SW_RESTORE);
        } else {
            ShowWindowAsync(hwnd, SW_SHOW);
        }

        // Z-order only — do not force TOPMOST on foreign apps.
        SetWindowPos(
            hwnd,
            HWND_TOP,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
        BringWindowToTop(hwnd);
        let ok = SetForegroundWindow(hwnd);
        hotkeys::debug_log(&format!(
            "app_toggle: SetForegroundWindow hwnd={hwnd:?} ok={ok}"
        ));
    }
}

fn normalize_path_key(path: &str) -> String {
    let p = path.trim().trim_matches('"');
    // Canonicalize when possible for stable compare.
    if let Ok(canon) = PathBuf::from(p).canonicalize() {
        return canon.to_string_lossy().trim_start_matches(r"\\?\").to_string();
    }
    p.replace('/', "\\")
}

fn file_name_key(path: &str) -> String {
    Path::new(path.trim().trim_matches('"'))
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_name_from_windows_path() {
        assert_eq!(
            file_name_key(r"C:\Program Files\Feishu\Feishu.exe"),
            "Feishu.exe"
        );
    }

    #[test]
    fn normalize_strips_quotes() {
        let k = normalize_path_key(r#""C:\App\foo.exe""#);
        assert!(k.contains("foo.exe") || k.contains("FOO.EXE") || k.ends_with("foo.exe"));
    }
}
