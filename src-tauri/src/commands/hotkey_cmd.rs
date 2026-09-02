use serde::Serialize;
use tauri::{AppHandle, State};

use crate::core::config_io;
use crate::core::hotkey_parse::{is_reserved_summon_combo, parse_hotkey};
use crate::shell::hotkeys::{self, HotkeyAttempt, HotkeyManager};
use crate::AppState;

fn lock_err(e: impl std::fmt::Display) -> String {
    format!("配置锁失败: {e}")
}

/// Per-combo outcome of a registration pass, shaped for the settings list.
#[derive(Debug, Clone, Serialize)]
pub struct HotkeyCheckItem {
    pub combo: String,
    /// "summon" | "direct"
    pub kind: String,
    pub ok: bool,
    /// Why the combo did not take effect; `None` when it is live.
    pub note: Option<String>,
    /// "ok" | "occupied" | "reserved" | "invalid"
    pub reason: String,
}

impl From<&HotkeyAttempt> for HotkeyCheckItem {
    fn from(a: &HotkeyAttempt) -> Self {
        Self {
            combo: a.combo.clone(),
            kind: a.kind.clone(),
            ok: a.ok,
            note: a.note.clone(),
            reason: a.reason.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct HotkeyCheckReport {
    pub items: Vec<HotkeyCheckItem>,
    pub conflicts: usize,
}

impl HotkeyCheckReport {
    fn from_attempts(attempts: &[HotkeyAttempt]) -> Self {
        Self {
            items: attempts.iter().map(HotkeyCheckItem::from).collect(),
            conflicts: attempts.iter().filter(|a| !a.ok).count(),
        }
    }
}

/// Re-register all hotkeys from the current in-memory config.
#[tauri::command]
pub fn reregister_hotkeys(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<HotkeyCheckReport, String> {
    let config = state.config.lock().map_err(lock_err)?.clone();
    let attempts = HotkeyManager::register_all(&app, &config)?;
    hotkeys::log_unregistered(&attempts);
    Ok(HotkeyCheckReport::from_attempts(&attempts))
}

/// Probe every configured hotkey by registering it against the OS.
///
/// A refused combo means another program holds it; the combos the OS accepts stay
/// registered, so probing leaves the app better off than it found it.
#[tauri::command]
pub fn detect_hotkey_conflicts(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<HotkeyCheckReport, String> {
    let config = state.config.lock().map_err(lock_err)?.clone();
    let attempts = HotkeyManager::register_all(&app, &config)?;
    hotkeys::log_unregistered(&attempts);
    Ok(HotkeyCheckReport::from_attempts(&attempts))
}

/// Temporarily clear OS hotkey registrations (e.g. while settings is recording keys).
#[tauri::command]
pub fn unregister_all_hotkeys(app: AppHandle) -> Result<(), String> {
    HotkeyManager::unregister_all(&app);
    Ok(())
}

/// Update summon / direct_modifier, re-register, and persist.
///
/// A direct key the OS refuses stays in the config and is reported — the rest of
/// the bindings still work. A refused *summon* key rolls the whole change back,
/// because without it the panel can no longer be opened from the keyboard.
#[tauri::command]
pub fn set_hotkeys(
    app: AppHandle,
    state: State<'_, AppState>,
    summon: String,
    direct_modifier: String,
) -> Result<HotkeyCheckReport, String> {
    // Validate parse early so we don't thrash registration.
    let (summon_mods, summon_code) =
        parse_hotkey(&summon).map_err(|e| format!("唤起热键无效: {e}"))?;
    if is_reserved_summon_combo(summon_mods, summon_code) {
        return Err(format!(
            "{summon} 是系统快捷键（复制/粘贴/锁屏等），不能作为唤起键，请换一个组合。"
        ));
    }
    // direct_modifier alone is not a full hotkey; validate by combining with a sample key.
    let sample = format!("{}+A", direct_modifier.trim());
    let _ = parse_hotkey(&sample).map_err(|e| format!("直达修饰键无效: {e}"))?;

    let mut new_config = state.config.lock().map_err(lock_err)?.clone();
    new_config.hotkeys.summon = summon.clone();
    new_config.hotkeys.direct_modifier = direct_modifier.clone();

    let attempts = HotkeyManager::register_all(&app, &new_config)?;

    if attempts.iter().any(|a| !a.ok && a.kind == "summon") {
        let live_config = state.config.lock().map_err(lock_err)?.clone();
        HotkeyManager::register_all(&app, &live_config)?;
        return Err(hotkeys::register_error(&summon));
    }

    {
        let mut guard = state.config.lock().map_err(lock_err)?;
        *guard = new_config.clone();
    }
    config_io::save_config(&new_config)?;
    hotkeys::log_unregistered(&attempts);
    Ok(HotkeyCheckReport::from_attempts(&attempts))
}

/// Hide the main launcher panel (Esc / blur from frontend).
#[tauri::command]
pub fn hide_panel(app: AppHandle) -> Result<(), String> {
    hotkeys::hide_panel(&app);
    Ok(())
}

/// Show + focus panel and emit navigate to panel view.
#[tauri::command]
pub fn show_panel(app: AppHandle) -> Result<(), String> {
    hotkeys::show_panel(&app);
    Ok(())
}

/// Apply `settings.panel_always_on_top` to the main window immediately.
#[tauri::command]
pub fn apply_panel_always_on_top(app: AppHandle) -> Result<(), String> {
    hotkeys::apply_panel_always_on_top(&app);
    Ok(())
}

/// Re-place the panel on the monitor under the cursor.
#[tauri::command]
pub fn apply_panel_layout(app: AppHandle) -> Result<(), String> {
    hotkeys::apply_panel_layout(&app);
    Ok(())
}
