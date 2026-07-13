//! Global hotkey registration via Tauri 2 `global-shortcut` plugin.
//!
//! Approach: register summon + per-binding direct combos at setup / re-register.
//! A single plugin handler dispatches on press by matching against live `AppConfig`.

use std::fs::OpenOptions;
use std::io::Write;

use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};

use crate::commands::launch_cmd;
use crate::core::hotkey_parse::{combo_string, parse_hotkey};
use crate::core::model::{ActionId, AppConfig, BindingType};
use crate::AppState;

fn register_error(combo: &str) -> String {
    format!("热键注册失败：{combo}。可能与输入法或其他软件冲突，请在设置中修改。")
}

fn to_shortcut(mods: Modifiers, code: Code) -> Shortcut {
    let mods_opt = if mods.is_empty() { None } else { Some(mods) };
    Shortcut::new(mods_opt, code)
}

/// Append a line to %APPDATA%\\FuGuang\\tray-debug.log (best-effort).
pub fn debug_log(msg: &str) {
    let line = format!("{:?} {}\n", std::time::SystemTime::now(), msg);
    eprintln!("[FuGuang/浮光] {msg}");
    if let Ok(appdata) = std::env::var("APPDATA") {
        let path = std::path::Path::new(&appdata)
            .join("FuGuang")
            .join("tray-debug.log");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = f.write_all(line.as_bytes());
        }
    }
}

fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
    if let Some(w) = app.get_webview_window("main") {
        return Some(w);
    }
    app.webview_windows()
        .into_iter()
        .find(|(label, _)| label.as_str() != "screenshot")
        .map(|(_, w)| w)
}

/// Clicking the window × must hide, not destroy — otherwise tray can no longer show it.
pub fn install_main_close_to_hide(app: &AppHandle) {
    let Some(main) = app.get_webview_window("main") else {
        debug_log("install_main_close_to_hide: main missing at setup");
        return;
    };
    let window = main.clone();
    main.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = window.hide();
            debug_log("main CloseRequested → hide (not destroy)");
        }
    });
    debug_log("install_main_close_to_hide ok");
}

/// Recreate the main webview if the user closed it (destroyed) earlier.
fn ensure_main_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    if let Some(w) = app.get_webview_window("main") {
        return Ok(w);
    }

    debug_log("main missing — recreating WebviewWindow");
    let always = panel_always_on_top(app);
    let w = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("浮光")
        .inner_size(1280.0, 900.0)
        .min_inner_size(1000.0, 720.0)
        .resizable(true)
        .decorations(false)
        .always_on_top(always)
        .visible(true)
        .center()
        .build()
        .map_err(|e| format!("重建 main 窗口失败: {e}"))?;

    // Re-bind close → hide for the new instance.
    let window = w.clone();
    w.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = window.hide();
            debug_log("recreated main CloseRequested → hide");
        }
    });

    debug_log("main window recreated");
    Ok(w)
}

/// Show main window, focus, and navigate frontend to panel view.
pub fn show_panel(app: &AppHandle) {
    debug_log("show_panel() entered");
    let app_clone = app.clone();
    // Tray / menu callbacks may not run on the UI thread on Windows.
    if let Err(e) = app.run_on_main_thread(move || {
        show_panel_impl(&app_clone);
    }) {
        debug_log(&format!(
            "run_on_main_thread failed ({e}), calling impl directly"
        ));
        show_panel_impl(app);
    }
}

/// Whether the main panel should stay above other windows while visible.
pub fn panel_always_on_top(app: &AppHandle) -> bool {
    app.try_state::<AppState>()
        .and_then(|s| {
            s.config
                .lock()
                .ok()
                .map(|c| c.settings.panel_always_on_top)
        })
        .unwrap_or(true)
}

/// Apply always-on-top flag from config to the main window (e.g. after settings change).
pub fn apply_panel_always_on_top(app: &AppHandle) {
    let always = panel_always_on_top(app);
    if let Some(w) = main_window(app) {
        let _ = w.set_always_on_top(always);
        debug_log(&format!("apply_panel_always_on_top={always}"));
    }
}

fn show_panel_impl(app: &AppHandle) {
    let labels: Vec<String> = app.webview_windows().keys().cloned().collect();
    debug_log(&format!("webview labels: {labels:?}"));

    let w = match ensure_main_window(app) {
        Ok(w) => w,
        Err(e) => {
            debug_log(&format!("show_panel_impl: {e}"));
            return;
        }
    };

    debug_log(&format!("showing window label={}", w.label()));

    let always = panel_always_on_top(app);
    let _ = w.unminimize();
    if let Err(e) = w.show() {
        debug_log(&format!("window.show error: {e}"));
    }
    let _ = w.set_always_on_top(always);

    #[cfg(windows)]
    force_foreground_windows(&w, always);

    if let Err(e) = w.set_focus() {
        debug_log(&format!("window.set_focus error: {e}"));
    }

    if let Err(e) = app.emit("navigate", serde_json::json!({ "view": "panel" })) {
        debug_log(&format!("emit navigate error: {e}"));
    }
    debug_log("show_panel_impl done");
}

#[cfg(windows)]
fn force_foreground_windows(w: &WebviewWindow, always_on_top: bool) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
        SetWindowPos, ShowWindow, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE,
        SWP_SHOWWINDOW, SW_RESTORE, SW_SHOW,
    };

    let Ok(hwnd_raw) = w.hwnd() else {
        debug_log("force_foreground: hwnd() failed");
        return;
    };
    let hwnd = hwnd_raw.0 as HWND;
    let z = if always_on_top {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };

    unsafe {
        let fg = GetForegroundWindow();
        let mut fg_pid: u32 = 0;
        let fg_tid = GetWindowThreadProcessId(fg, &mut fg_pid);
        let cur_tid = GetCurrentThreadId();
        let attached = fg_tid != 0 && fg_tid != cur_tid;
        if attached {
            AttachThreadInput(fg_tid, cur_tid, 1);
        }

        ShowWindow(hwnd, SW_RESTORE);
        ShowWindow(hwnd, SW_SHOW);
        // Keep size/position; only adjust Z-order and visibility.
        SetWindowPos(
            hwnd,
            z,
            0,
            0,
            0,
            0,
            SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE,
        );
        BringWindowToTop(hwnd);
        let ok = SetForegroundWindow(hwnd);
        debug_log(&format!(
            "force_foreground hwnd={hwnd:?} always_on_top={always_on_top} SetForegroundWindow={ok}"
        ));

        if attached {
            AttachThreadInput(fg_tid, cur_tid, 0);
        }
    }
}

/// Hide main launcher panel.
pub fn hide_panel(app: &AppHandle) {
    if let Some(w) = main_window(app) {
        let _ = w.set_always_on_top(false);
        let _ = w.hide();
    }
}

/// Show+focus main window without forcing panel view (for action UIs).
fn show_main(app: &AppHandle) {
    if let Some(w) = main_window(app) {
        let always = panel_always_on_top(app);
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_always_on_top(always);
        #[cfg(windows)]
        force_foreground_windows(&w, always);
        let _ = w.set_focus();
    }
}

pub struct HotkeyManager;

impl HotkeyManager {
    /// Unregister every shortcut owned by this app.
    pub fn unregister_all(app: &AppHandle) {
        if let Err(e) = app.global_shortcut().unregister_all() {
            eprintln!("[FuGuang/浮光] 注销热键失败: {e}");
        }
    }

    /// Register summon + direct binding shortcuts from config.
    pub fn register_all(app: &AppHandle, config: &AppConfig) -> Result<(), String> {
        Self::unregister_all(app);

        let (summon_mods, summon_code) = parse_hotkey(&config.hotkeys.summon)
            .map_err(|e| format!("唤起热键无效（{}）: {e}", config.hotkeys.summon))?;
        let summon_sc = to_shortcut(summon_mods, summon_code);

        app.global_shortcut()
            .register(summon_sc)
            .map_err(|_| register_error(&config.hotkeys.summon))?;

        for binding in &config.bindings {
            let combo = combo_string(&config.hotkeys.direct_modifier, &binding.key);
            let (mods, code) = match parse_hotkey(&combo) {
                Ok(v) => v,
                Err(e) => {
                    Self::unregister_all(app);
                    return Err(format!("直达热键无效（{combo}）: {e}"));
                }
            };

            if mods == summon_mods && code == summon_code {
                continue;
            }

            let sc = to_shortcut(mods, code);
            if app.global_shortcut().register(sc).is_err() {
                Self::unregister_all(app);
                return Err(register_error(&combo));
            }
        }

        Ok(())
    }

    /// Register hotkeys for `new_config`. On failure, attempt to re-register `old_config`.
    pub fn register_all_or_restore(
        app: &AppHandle,
        new_config: &AppConfig,
        old_config: &AppConfig,
    ) -> Result<(), String> {
        if let Err(e) = Self::register_all(app, new_config) {
            return match Self::register_all(app, old_config) {
                Ok(()) => Err(format!(
                    "{e}；已临时恢复原热键注册（配置已保存）。请解决冲突后重新注册热键。"
                )),
                Err(restore_err) => Err(format!(
                    "{e}；且恢复原热键注册失败：{restore_err}。配置已保存，请解决冲突后重新注册热键。"
                )),
            };
        }
        Ok(())
    }
}

/// Plugin press handler: summon → panel; direct key → execute binding.
pub fn on_shortcut(app: &AppHandle, shortcut: &Shortcut) {
    let config = match app.try_state::<AppState>() {
        Some(state) => match state.config.lock() {
            Ok(guard) => guard.clone(),
            Err(_) => return,
        },
        None => return,
    };

    if let Ok((m, c)) = parse_hotkey(&config.hotkeys.summon) {
        if shortcut.matches(&m, c) {
            show_panel(app);
            return;
        }
    }

    for binding in &config.bindings {
        let combo = combo_string(&config.hotkeys.direct_modifier, &binding.key);
        let Ok((m, c)) = parse_hotkey(&combo) else {
            continue;
        };
        if !shortcut.matches(&m, c) {
            continue;
        }

        if binding.binding_type == BindingType::Action
            && !matches!(binding.action, Some(ActionId::Screenshot))
        {
            show_main(app);
        }

        if let Err(e) = launch_cmd::run_binding(app, binding) {
            eprintln!("[FuGuang/浮光] 直达热键执行失败（{combo}）: {e}");
        }
        return;
    }
}
