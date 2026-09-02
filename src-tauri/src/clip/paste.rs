//! Paste-back: restore previous foreground app and send Ctrl+V (with copy-only fallback).

use std::thread;
use std::time::Duration;

use serde::Serialize;

/// Result of attempting one-click paste-back.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PasteResult {
    /// `"pasted"` when Ctrl+V was sent after copy; `"copied_only"` when only system clipboard was updated.
    pub mode: String,
    pub message: String,
}

impl PasteResult {
    pub fn pasted() -> Self {
        Self {
            mode: "pasted".into(),
            message: "已粘贴".into(),
        }
    }

    pub fn copied_only() -> Self {
        Self {
            mode: "copied_only".into(),
            message: "已复制，请手动粘贴".into(),
        }
    }
}

/// After content is on the system clipboard: hide our panel, activate the previous
/// foreground window, and send Ctrl+V. On any activation/input failure, return
/// `copied_only` (content is still on the clipboard).
pub fn paste_to_previous_app(our_hwnd: Option<isize>) -> PasteResult {
    #[cfg(windows)]
    {
        paste_to_previous_app_win(our_hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = our_hwnd;
        PasteResult::copied_only()
    }
}

#[cfg(windows)]
fn paste_to_previous_app_win(our_hwnd: Option<isize>) -> PasteResult {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, IsWindow, SetForegroundWindow,
    };

    // Prefer Z-order neighbor before we hide (focus may not have returned yet).
    let mut target = find_previous_top_level(our_hwnd);

    // Give the previous app a moment to take focus after we hide our window.
    thread::sleep(Duration::from_millis(80));

    unsafe {
        let fg = GetForegroundWindow();
        if !fg.is_null() {
            let is_ours = our_hwnd.map(|h| fg == h as HWND).unwrap_or(false);
            if !is_ours {
                target = fg as isize;
            }
        }
    }

    if target == 0 {
        return PasteResult::copied_only();
    }

    let hwnd = target as HWND;
    unsafe {
        if IsWindow(hwnd) == 0 {
            return PasteResult::copied_only();
        }
        if !force_foreground(hwnd) {
            // Still try SendInput — some hosts accept keys without foreground success.
            if SetForegroundWindow(hwnd) == 0 {
                return PasteResult::copied_only();
            }
        }
    }

    // Brief settle so the target app accepts input.
    thread::sleep(Duration::from_millis(40));

    // Verify the target really took foreground before sending keystrokes; retry once,
    // otherwise report copied_only instead of pasting into the wrong window.
    unsafe {
        if GetForegroundWindow() != hwnd {
            thread::sleep(Duration::from_millis(60));
            let _ = force_foreground(hwnd);
            thread::sleep(Duration::from_millis(40));
            if GetForegroundWindow() != hwnd {
                return PasteResult::copied_only();
            }
        }
    }

    if send_ctrl_v() {
        PasteResult::pasted()
    } else {
        PasteResult::copied_only()
    }
}

/// Walk Z-order from our window (or FG) to find the next visible top-level window.
#[cfg(windows)]
fn find_previous_top_level(our_hwnd: Option<isize>) -> isize {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindow, IsWindowVisible, GW_HWNDNEXT, GW_OWNER,
    };

    unsafe {
        let start: HWND = our_hwnd
            .map(|h| h as HWND)
            .filter(|h| !h.is_null())
            .unwrap_or_else(|| GetForegroundWindow());

        if start.is_null() {
            return 0;
        }

        let mut hwnd = GetWindow(start, GW_HWNDNEXT);
        let mut hops = 0;
        while !hwnd.is_null() && hops < 64 {
            hops += 1;
            let owned = GetWindow(hwnd, GW_OWNER);
            if owned.is_null() && IsWindowVisible(hwnd) != 0 {
                if our_hwnd.map(|h| hwnd != h as HWND).unwrap_or(true) {
                    return hwnd as isize;
                }
            }
            hwnd = GetWindow(hwnd, GW_HWNDNEXT);
        }

        // Fallback: current FG if it is not us.
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return 0;
        }
        if our_hwnd.map(|h| fg == h as HWND).unwrap_or(false) {
            return 0;
        }
        fg as isize
    }
}

/// Raise `hwnd` without coupling input queues.
///
/// `AttachThreadInput` against Weixin / Electron can hang either side and leave
/// the keyboard dead until reboot. Hotkey delivery already grants a brief
/// foreground-lock; if SetForegroundWindow still fails, the caller falls back
/// to copy-only instead of forcing the attach.
#[cfg(windows)]
fn force_foreground(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    unsafe { SetForegroundWindow(hwnd) != 0 }
}

/// Synthesize Ctrl+V via SendInput.
///
/// A partial `SendInput` (Ctrl down succeeded, later events failed) leaves Ctrl
/// stuck: every subsequent key is treated as a shortcut. Always pair downs with
/// ups, and on failure emit a best-effort KEYUP sweep.
#[cfg(windows)]
fn send_ctrl_v() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT, VK_V,
    };

    fn key_event(vk: VIRTUAL_KEY, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn send_events(inputs: &mut [INPUT]) -> bool {
        if inputs.is_empty() {
            return true;
        }
        unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_mut_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            ) == inputs.len() as u32
        }
    }

    fn key_is_down(vk: VIRTUAL_KEY) -> bool {
        unsafe { GetAsyncKeyState(vk as i32) < 0 }
    }

    fn release_paste_keys() {
        let mut release = [
            key_event(VK_V, true),
            key_event(VK_CONTROL, true),
            key_event(VK_MENU, true),
            key_event(VK_SHIFT, true),
            key_event(VK_LWIN, true),
            key_event(VK_RWIN, true),
        ];
        let _ = send_events(&mut release);
    }

    let ctrl_already_down = key_is_down(VK_CONTROL);
    let mut inputs: Vec<INPUT> = Vec::with_capacity(4);
    if !ctrl_already_down {
        inputs.push(key_event(VK_CONTROL, false));
    }
    inputs.push(key_event(VK_V, false));
    inputs.push(key_event(VK_V, true));
    if !ctrl_already_down {
        inputs.push(key_event(VK_CONTROL, true));
    }

    let ok = send_events(&mut inputs);
    if !ok {
        release_paste_keys();
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_result_modes() {
        let p = PasteResult::pasted();
        assert_eq!(p.mode, "pasted");
        let c = PasteResult::copied_only();
        assert_eq!(c.mode, "copied_only");
        assert!(c.message.contains("手动粘贴"));
    }

    #[test]
    fn paste_result_serializes_snake_fields() {
        let json = serde_json::to_string(&PasteResult::copied_only()).unwrap();
        assert!(json.contains("\"mode\":\"copied_only\""));
        assert!(json.contains("\"message\""));
    }
}
