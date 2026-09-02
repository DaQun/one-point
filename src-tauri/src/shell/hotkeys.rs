//! Global hotkey registration via Tauri 2 `global-shortcut` plugin.
//!
//! Approach: register summon + per-binding direct combos at setup / re-register.
//! A single plugin handler dispatches on press by matching against live `AppConfig`.

use std::fs::OpenOptions;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};

use crate::commands::launch_cmd;
use crate::core::config_io;
use crate::core::hotkey_parse::{
    combo_string, is_reserved_direct_combo, is_reserved_summon_combo, parse_hotkey,
};
use crate::core::model::{ActionId, AppConfig, BindingType};
use crate::AppState;

pub fn register_error(combo: &str) -> String {
    format!("热键注册失败：{combo}。可能与输入法或其他软件冲突，请在设置中修改。")
}

/// One combo the registration pass tried, and whether the OS accepted it.
#[derive(Debug, Clone, Serialize)]
pub struct HotkeyAttempt {
    pub combo: String,
    /// "summon" | "direct"
    pub kind: String,
    pub ok: bool,
    /// Why the combo did not take effect; `None` when it is live.
    pub note: Option<String>,
    /// "ok" | "occupied" | "reserved" | "invalid"
    #[serde(default)]
    pub reason: String,
}

impl HotkeyAttempt {
    fn accepted(combo: String, kind: &str) -> Self {
        Self {
            combo,
            kind: kind.into(),
            ok: true,
            note: None,
            reason: "ok".into(),
        }
    }

    fn occupied(combo: String, kind: &str) -> Self {
        Self {
            combo,
            kind: kind.into(),
            ok: false,
            note: Some("被其他程序占用".into()),
            reason: "occupied".into(),
        }
    }

    fn invalid(combo: String, kind: &str, err: String) -> Self {
        Self {
            combo,
            kind: kind.into(),
            ok: false,
            note: Some(format!("组合无效：{err}")),
            reason: "invalid".into(),
        }
    }

    fn reserved(combo: String, kind: &str) -> Self {
        Self {
            combo,
            kind: kind.into(),
            ok: false,
            note: Some("系统保留，未注册以免占用复制/粘贴等快捷键".into()),
            reason: "reserved".into(),
        }
    }

    pub fn is_reserved(&self) -> bool {
        self.reason == "reserved"
    }

    /// Occupied or invalid — unlike reserved skips, these are unexpected failures.
    pub fn is_blocking(&self) -> bool {
        !self.ok && self.reason != "reserved"
    }
}

/// Combos that did not take effect, phrased for a user-facing dialog.
/// Reserved system shortcuts are skipped on purpose and do not prompt.
pub fn unregistered_summary(attempts: &[HotkeyAttempt]) -> Option<String> {
    let lost: Vec<&HotkeyAttempt> = attempts.iter().filter(|a| a.is_blocking()).collect();
    if lost.is_empty() {
        return None;
    }
    let combos = lost
        .iter()
        .map(|a| a.combo.as_str())
        .collect::<Vec<_>>()
        .join("、");
    let mut msg = format!(
        "{combos} 未能注册（可能被其他程序占用），其余热键已生效。可在 设置 → 热键 中改键。"
    );
    if lost.iter().any(|a| a.kind == "summon") {
        msg.push_str("唤起键也未能注册：可先用托盘图标打开面板。");
    }
    Some(msg)
}

/// Record the combos that did not take effect for callers with no UI to report to.
pub fn log_unregistered(attempts: &[HotkeyAttempt]) {
    for a in attempts.iter().filter(|a| !a.ok) {
        debug_log(&format!(
            "热键未生效（{}）: {}",
            a.combo,
            a.note.as_deref().unwrap_or("未知原因")
        ));
    }
}

pub(crate) fn to_shortcut(mods: Modifiers, code: Code) -> Shortcut {
    let mods_opt = if mods.is_empty() { None } else { Some(mods) };
    Shortcut::new(mods_opt, code)
}

/// Append a line to the OnePoint app data debug log (best-effort).
pub fn debug_log(msg: &str) {
    let line = format!("{:?} {}\n", std::time::SystemTime::now(), msg);
    eprintln!("[OnePoint/一点] {msg}");
    let path = config_io::config_dir().join("tray-debug.log");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(line.as_bytes());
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

/// Hide a webview on Windows. Tauri `hide()` alone often leaves the HWND mapped.
fn hide_webview_window(w: &WebviewWindow) {
    let _ = w.set_always_on_top(false);
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
        if let Ok(hwnd_raw) = w.hwnd() {
            let hwnd = hwnd_raw.0 as HWND;
            if !hwnd.is_null() {
                unsafe {
                    ShowWindow(hwnd, SW_HIDE);
                }
            }
        }
    }
    if let Err(e) = w.hide() {
        debug_log(&format!("hide_webview_window hide() error: {e}"));
    }
    let vis = w.is_visible().ok();
    debug_log(&format!("hide_webview_window visible_after={vis:?}"));
}

fn attach_main_window_events(_app: &AppHandle, main: &WebviewWindow) {
    let window = main.clone();
    main.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            hide_webview_window(&window);
            PANEL_OPEN.store(false, Ordering::SeqCst);
            debug_log("main CloseRequested → hide (not destroy)");
        }
    });
}

/// Clicking the window × must hide, not destroy — otherwise tray can no longer show it.
pub fn install_main_close_to_hide(app: &AppHandle) {
    let Some(main) = app.get_webview_window("main") else {
        debug_log("install_main_close_to_hide: main missing at setup");
        return;
    };
    attach_main_window_events(app, &main);
    debug_log("install_main_close_to_hide ok");
}

/// Recreate the main webview if the user closed it (destroyed) earlier.
fn ensure_main_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    if let Some(w) = app.get_webview_window("main") {
        return Ok(w);
    }

    debug_log("main missing — recreating WebviewWindow");
    let always = panel_always_on_top(app);
    let (lw, lh) = crate::shell::panel_place::PANEL_LOGICAL;
    let (mw, mh) = crate::shell::panel_place::PANEL_MIN;
    let w = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("一点")
        .inner_size(lw, lh)
        .min_inner_size(mw, mh)
        .resizable(true)
        .decorations(false)
        .always_on_top(always)
        // Hidden: the caller re-places then shows; a visible build would flash
        // centered on the primary monitor before jumping to the cursor's screen.
        .visible(false)
        .center()
        .build()
        .map_err(|e| format!("重建 main 窗口失败: {e}"))?;

    attach_main_window_events(app, &w);
    debug_log("main window recreated");
    Ok(w)
}

/// Intended panel visibility (source of truth for toggle, avoids focus races).
static PANEL_OPEN: AtomicBool = AtomicBool::new(false);
/// Last summon-toggle time (ms since epoch) for debounce.
static LAST_TOGGLE_MS: AtomicU64 = AtomicU64::new(0);
/// Re-entrancy guard: only one show/hide transition at a time.
static PANEL_BUSY: AtomicBool = AtomicBool::new(false);

const TOGGLE_DEBOUNCE_MS: u64 = 280;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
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
        .and_then(|s| s.config.lock().ok().map(|c| c.settings.panel_always_on_top))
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

fn cursor_physical(app: &AppHandle) -> Option<(i32, i32)> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            if GetCursorPos(&mut pt) != 0 {
                return Some((pt.x, pt.y));
            }
        }
    }
    let _ = app;
    None
}

fn resolve_cursor_monitor(
    app: &AppHandle,
) -> Option<(crate::shell::panel_place::MonitorRect, f64)> {
    use crate::shell::panel_place::{monitor_containing, MonitorRect};

    let list = app.available_monitors().ok()?;
    let monitors: Vec<(MonitorRect, f64)> = list
        .iter()
        .map(|m| {
            let p = m.position();
            let s = m.size();
            (
                MonitorRect {
                    x: p.x,
                    y: p.y,
                    width: s.width,
                    height: s.height,
                },
                m.scale_factor(),
            )
        })
        .collect();

    if let Some((cx, cy)) = cursor_physical(app) {
        let rects: Vec<MonitorRect> = monitors.iter().map(|(r, _)| *r).collect();
        if let Some(hit) = monitor_containing(&rects, cx, cy) {
            if let Some((_, scale)) = monitors.iter().find(|(r, _)| r.x == hit.x && r.y == hit.y) {
                return Some((hit, *scale));
            }
        }
    }

    if let Ok(Some(m)) = app.primary_monitor() {
        let p = m.position();
        let s = m.size();
        return Some((
            MonitorRect {
                x: p.x,
                y: p.y,
                width: s.width,
                height: s.height,
            },
            m.scale_factor(),
        ));
    }

    monitors.first().copied()
}

/// Set position and size in one Win32 call so the HWND does not jump
/// (park → center) and DPI is taken from the destination monitor.
fn set_bounds_physical(w: &WebviewWindow, x: i32, y: i32, width: u32, height: u32) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER,
        };
        if let Ok(hwnd_raw) = w.hwnd() {
            let hwnd = hwnd_raw.0 as HWND;
            if !hwnd.is_null() {
                unsafe {
                    SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        x,
                        y,
                        width as i32,
                        height as i32,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                }
                return;
            }
        }
    }
    let _ = w.set_size(tauri::Size::Physical(tauri::PhysicalSize::new(
        width, height,
    )));
    let _ = w.set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(
        x, y,
    )));
}

/// Place the panel on the monitor under the cursor (no-op when already there).
fn place_panel_on_active_monitor(app: &AppHandle, w: &WebviewWindow) {
    use crate::shell::panel_place::{clamped_logical, place_centered, PANEL_LOGICAL, PANEL_MIN};

    let Some((mon, scale)) = resolve_cursor_monitor(app) else {
        let _ = w.center();
        return;
    };

    let place = place_centered(mon, scale, PANEL_LOGICAL);

    // Fast path: already at the target bounds — touching the window would only
    // risk a reflow flash (e.g. same-monitor re-summon).
    if let (Ok(pos), Ok(size)) = (w.outer_position(), w.outer_size()) {
        let close = |a: i32, b: i32| (a - b).abs() <= 2;
        if close(pos.x, place.x)
            && close(pos.y, place.y)
            && close(size.width as i32, place.width as i32)
            && close(size.height as i32, place.height as i32)
        {
            debug_log("place_panel skipped (already at target bounds)");
            return;
        }
    }

    let scale_before = w.scale_factor().unwrap_or(scale);
    set_bounds_physical(w, place.x, place.y, place.width, place.height);

    // A cross-DPI move fires WM_DPICHANGED mid-flight and tao re-applies Windows'
    // suggested rect (stale position, own size math). Re-apply our exact bounds
    // once the new DPI has settled; invisible while the window is hidden.
    let scale_after = w.scale_factor().unwrap_or(scale);
    if (scale_after - scale_before).abs() > f64::EPSILON {
        set_bounds_physical(w, place.x, place.y, place.width, place.height);
    }

    // Min size after the move: Logical converts at the (now settled) destination
    // scale; setting it earlier uses the old monitor's scale and a stale physical
    // min can clamp the placement resize itself.
    let (lw, lh) = clamped_logical(mon, scale, PANEL_LOGICAL);
    let min_w = PANEL_MIN.0.min(lw);
    let min_h = PANEL_MIN.1.min(lh);
    let _ = w.set_min_size(Some(tauri::Size::Logical(tauri::LogicalSize::new(
        min_w, min_h,
    ))));

    debug_log(&format!(
        "place_panel monitor=({},{}) {}x{} scale={scale:.2} → window@({},{}) {}x{}",
        mon.x, mon.y, mon.width, mon.height, place.x, place.y, place.width, place.height
    ));
}

/// Re-place the panel on the monitor under the cursor (same size).
pub fn apply_panel_layout(app: &AppHandle) {
    if let Some(w) = main_window(app) {
        place_panel_on_active_monitor(app, &w);
    }
}

fn show_panel_impl(app: &AppHandle) {
    if PANEL_BUSY.swap(true, Ordering::SeqCst) {
        debug_log("show_panel_impl skipped (busy)");
        return;
    }
    let _guard = PanelBusyGuard;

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
    // Restore without showing at the old monitor, then place while still hidden.
    if w.is_minimized().ok().unwrap_or(false) {
        let _ = w.unminimize();
        let _ = w.hide();
    }
    place_panel_on_active_monitor(app, &w);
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
    if let Err(e) = app.emit("panel-shown", ()) {
        debug_log(&format!("emit panel-shown error: {e}"));
    }
    PANEL_OPEN.store(true, Ordering::SeqCst);
    // Debounce any immediate re-toggle (e.g. Alt+Space still held / double-fire on show).
    LAST_TOGGLE_MS.store(now_ms(), Ordering::SeqCst);
    debug_log("show_panel_impl done");
}

/// RAII clear for PANEL_BUSY.
struct PanelBusyGuard;
impl Drop for PanelBusyGuard {
    fn drop(&mut self) {
        PANEL_BUSY.store(false, Ordering::SeqCst);
    }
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
    if hwnd.is_null() {
        return;
    }
    let z = if always_on_top {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };

    unsafe {
        // Only ever thrash OUR panel window here — never foreign HWNDs.
        ShowWindow(hwnd, SW_RESTORE);
        ShowWindow(hwnd, SW_SHOW);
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

        let fg = GetForegroundWindow();
        if fg == hwnd {
            debug_log("force_foreground: already foreground (no attach)");
            return;
        }

        // Soft path first: hotkey / tray click usually already grants foreground
        // rights. Avoid AttachThreadInput against the previous app (Weixin /
        // Electron) — coupling queues can hang either side if detach races.
        let ok = SetForegroundWindow(hwnd);
        if ok != 0 || GetForegroundWindow() == hwnd {
            debug_log(&format!(
                "force_foreground hwnd={hwnd:?} always_on_top={always_on_top} soft ok"
            ));
            return;
        }

        // Hard path only when soft failed: attach briefly, then always detach.
        let mut fg_pid: u32 = 0;
        let fg_tid = GetWindowThreadProcessId(fg, &mut fg_pid);
        let cur_tid = GetCurrentThreadId();
        let attached = !fg.is_null() && fg_tid != 0 && fg_tid != cur_tid;
        if attached {
            let _ = AttachThreadInput(fg_tid, cur_tid, 1);
        }
        let ok2 = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(fg_tid, cur_tid, 0);
        }
        debug_log(&format!(
            "force_foreground hwnd={hwnd:?} always_on_top={always_on_top} attach ok={ok2}"
        ));
    }
}

/// Hide main launcher panel.
pub fn hide_panel(app: &AppHandle) {
    let app_clone = app.clone();
    if let Err(e) = app.run_on_main_thread(move || {
        hide_panel_impl(&app_clone);
    }) {
        debug_log(&format!(
            "hide_panel run_on_main_thread failed ({e}), calling impl directly"
        ));
        hide_panel_impl(app);
    }
}

/// Mark the launcher as closed without hiding (caller already hid `main`, e.g. screenshot cover).
pub fn mark_panel_closed() {
    PANEL_OPEN.store(false, Ordering::SeqCst);
    LAST_TOGGLE_MS.store(now_ms(), Ordering::SeqCst);
}

/// Mark the launcher as open without showing (caller already showed `main`).
pub fn mark_panel_open() {
    PANEL_OPEN.store(true, Ordering::SeqCst);
    LAST_TOGGLE_MS.store(now_ms(), Ordering::SeqCst);
}

fn hide_panel_impl(app: &AppHandle) {
    if PANEL_BUSY.swap(true, Ordering::SeqCst) {
        debug_log("hide_panel_impl skipped (busy)");
        return;
    }
    let _guard = PanelBusyGuard;

    if let Some(w) = main_window(app) {
        hide_webview_window(&w);
    }
    mark_panel_closed();
    debug_log("hide_panel_impl done");
}

/// Whether the panel should be treated as open for toggle purposes.
fn is_panel_open(app: &AppHandle) -> bool {
    if PANEL_OPEN.load(Ordering::SeqCst) {
        return true;
    }
    // Fallback: actual window state (e.g. after process state desync).
    main_window(app)
        .map(|w| w.is_visible().ok().unwrap_or(false) && !w.is_minimized().ok().unwrap_or(false))
        .unwrap_or(false)
}

/// Toggle launcher panel: hide if open, otherwise show.
/// Debounced + serialized to prevent crash from rapid Alt+Space spam.
pub fn toggle_panel(app: &AppHandle) {
    let now = now_ms();
    let last = LAST_TOGGLE_MS.load(Ordering::SeqCst);
    if now.saturating_sub(last) < TOGGLE_DEBOUNCE_MS {
        debug_log("toggle_panel debounced");
        return;
    }
    LAST_TOGGLE_MS.store(now, Ordering::SeqCst);

    if PANEL_BUSY.load(Ordering::SeqCst) {
        debug_log("toggle_panel skipped (busy)");
        return;
    }

    if is_panel_open(app) {
        debug_log("toggle_panel → hide");
        hide_panel(app);
    } else {
        debug_log("toggle_panel → show");
        show_panel(app);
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
            eprintln!("[OnePoint/一点] 注销热键失败: {e}");
        }
    }

    /// Register summon + direct binding shortcuts, one combo at a time.
    ///
    /// Best-effort by design: a combo held by another program is reported in the
    /// returned attempts instead of aborting the pass — aborting would let one
    /// occupied key leave the user with no working hotkey at all. `Err` is reserved
    /// for a summon combo that cannot even be parsed, where nothing is usable.
    pub fn register_all(app: &AppHandle, config: &AppConfig) -> Result<Vec<HotkeyAttempt>, String> {
        Self::unregister_all(app);

        let (summon_mods, summon_code) = parse_hotkey(&config.hotkeys.summon)
            .map_err(|e| format!("唤起热键无效（{}）: {e}", config.hotkeys.summon))?;
        let summon_sc = to_shortcut(summon_mods, summon_code);
        let mut attempts = Vec::with_capacity(config.bindings.len() + 1);
        attempts.push(if is_reserved_summon_combo(summon_mods, summon_code) {
            HotkeyAttempt::reserved(config.hotkeys.summon.clone(), "summon")
        } else if app.global_shortcut().register(summon_sc).is_ok() {
            HotkeyAttempt::accepted(config.hotkeys.summon.clone(), "summon")
        } else {
            HotkeyAttempt::occupied(config.hotkeys.summon.clone(), "summon")
        });

        for binding in &config.bindings {
            let combo = combo_string(&config.hotkeys.direct_modifier, &binding.key);
            let (mods, code) = match parse_hotkey(&combo) {
                Ok(v) => v,
                Err(e) => {
                    attempts.push(HotkeyAttempt::invalid(combo, "direct", e));
                    continue;
                }
            };

            if mods == summon_mods && code == summon_code {
                continue;
            }

            if is_reserved_direct_combo(mods, code) {
                attempts.push(HotkeyAttempt::reserved(combo, "direct"));
                continue;
            }

            let sc = to_shortcut(mods, code);
            attempts.push(if app.global_shortcut().register(sc).is_ok() {
                HotkeyAttempt::accepted(combo, "direct")
            } else {
                HotkeyAttempt::occupied(combo, "direct")
            });
        }

        Ok(attempts)
    }

    /// Register hotkeys for `new_config`. Only an unparsable summon combo is fatal;
    /// in that case `old_config`'s registrations are put back.
    pub fn register_all_or_restore(
        app: &AppHandle,
        new_config: &AppConfig,
        old_config: &AppConfig,
    ) -> Result<Vec<HotkeyAttempt>, String> {
        match Self::register_all(app, new_config) {
            Ok(attempts) => Ok(attempts),
            Err(e) => match Self::register_all(app, old_config) {
                Ok(_) => Err(format!("{e}；已恢复原热键注册（配置已保存）。")),
                Err(restore_err) => Err(format!(
                    "{e}；且恢复原热键注册失败：{restore_err}。配置已保存，请解决冲突后重新注册热键。"
                )),
            },
        }
    }
}

/// Plugin press handler: summon → toggle panel; direct key → execute binding.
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
            toggle_panel(app);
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

        // Only in-app UI actions (clipboard / draft) need the main window shown first.
        // Screenshot has its own overlay; system shortcuts hide the panel after open.
        if binding.binding_type == BindingType::Action
            && matches!(
                binding.action,
                Some(ActionId::Clipboard) | Some(ActionId::Draft)
            )
        {
            show_main(app);
        }

        if let Err(e) = launch_cmd::run_binding(app, binding) {
            eprintln!("[OnePoint/一点] 直达热键执行失败（{combo}）: {e}");
        }
        return;
    }
}
