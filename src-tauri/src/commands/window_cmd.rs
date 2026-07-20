use tauri::{AppHandle, Manager};

#[tauri::command]
pub fn drag_main_window(app: AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window not found".to_string())?;

    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SendMessageW, HTCAPTION, WM_NCLBUTTONDOWN,
        };

        let hwnd_raw = window
            .hwnd()
            .map_err(|error| format!("failed to get main window hwnd: {error}"))?;
        let hwnd = hwnd_raw.0 as HWND;
        if hwnd.is_null() {
            return Err("main window hwnd is null".into());
        }

        unsafe {
            ReleaseCapture();
            SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as WPARAM, 0 as LPARAM);
        }
        Ok(())
    }

    #[cfg(not(windows))]
    {
        window
            .start_dragging()
            .map_err(|error| format!("failed to drag window: {error}"))
    }
}
