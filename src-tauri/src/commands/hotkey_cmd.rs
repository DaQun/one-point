use serde::Serialize;
use tauri::{AppHandle, State};

use crate::core::config_io;
use crate::core::hotkey_parse::{combo_string, parse_hotkey};
use crate::shell::hotkeys::{self, HotkeyManager};
use crate::AppState;

fn lock_err(e: impl std::fmt::Display) -> String {
    format!("配置锁失败: {e}")
}

/// Re-register all hotkeys from the current in-memory config.
#[tauri::command]
pub fn reregister_hotkeys(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let config = state.config.lock().map_err(lock_err)?.clone();
    HotkeyManager::register_all(&app, &config)
}

#[derive(Debug, Clone, Serialize)]
pub struct HotkeyCheckItem {
    pub combo: String,
    /// "summon" | "direct"
    pub kind: String,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct HotkeyCheckReport {
    pub items: Vec<HotkeyCheckItem>,
    pub conflicts: usize,
}

/// Probe every configured hotkey by briefly registering it against the OS.
///
/// All app shortcuts are unregistered for the probe (otherwise probing our own
/// registrations would always fail) and restored from the live config after.
/// A probe failure means the combo is held by another program.
#[tauri::command]
pub fn detect_hotkey_conflicts(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<HotkeyCheckReport, String> {
    use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers};

    let config = state.config.lock().map_err(lock_err)?.clone();

    let mut probes: Vec<(String, String)> = Vec::new();
    let (summon_mods, summon_code) = parse_hotkey(&config.hotkeys.summon)
        .map_err(|e| format!("唤起热键无效（{}）: {e}", config.hotkeys.summon))?;
    probes.push((config.hotkeys.summon.clone(), "summon".into()));
    let mut seen: Vec<(Modifiers, Code)> = vec![(summon_mods, summon_code)];
    for binding in &config.bindings {
        let combo = combo_string(&config.hotkeys.direct_modifier, &binding.key);
        let Ok((m, c)) = parse_hotkey(&combo) else {
            continue;
        };
        if seen.iter().any(|s| hotkeys::same_combo(*s, (m, c))) {
            continue;
        }
        seen.push((m, c));
        probes.push((combo, "direct".into()));
    }

    HotkeyManager::unregister_all(&app);

    let mut items = Vec::with_capacity(probes.len());
    let mut conflicts = 0usize;
    for (combo, kind) in &probes {
        let ok = match parse_hotkey(combo) {
            Ok((m, c)) => app.global_shortcut().register(hotkeys::to_shortcut(m, c)).is_ok(),
            Err(_) => false,
        };
        if !ok {
            conflicts += 1;
        }
        items.push(HotkeyCheckItem {
            combo: combo.clone(),
            kind: kind.clone(),
            ok,
        });
    }

    HotkeyManager::unregister_all(&app);
    if let Err(e) = HotkeyManager::register_all(&app, &config) {
        eprintln!("[OnePoint/一点] 冲突检测后恢复热键失败: {e}");
    }

    Ok(HotkeyCheckReport { items, conflicts })
}

/// Temporarily clear OS hotkey registrations (e.g. while settings is recording keys).
#[tauri::command]
pub fn unregister_all_hotkeys(app: AppHandle) -> Result<(), String> {
    HotkeyManager::unregister_all(&app);
    Ok(())
}

/// Update summon / direct_modifier, re-register, and persist.
///
/// On registration failure: restore previous config in memory, re-register old
/// set, do not write the new hotkeys to disk.
#[tauri::command]
pub fn set_hotkeys(
    app: AppHandle,
    state: State<'_, AppState>,
    summon: String,
    direct_modifier: String,
) -> Result<(), String> {
    // Validate parse early so we don't thrash registration.
    let _ = parse_hotkey(&summon).map_err(|e| format!("唤起热键无效: {e}"))?;
    // direct_modifier alone is not a full hotkey; validate by combining with a sample key.
    let sample = format!("{}+A", direct_modifier.trim());
    let _ = parse_hotkey(&sample).map_err(|e| format!("直达修饰键无效: {e}"))?;

    let old_config = state.config.lock().map_err(lock_err)?.clone();

    {
        let mut guard = state.config.lock().map_err(lock_err)?;
        guard.hotkeys.summon = summon;
        guard.hotkeys.direct_modifier = direct_modifier;
    }

    let new_config = state.config.lock().map_err(lock_err)?.clone();

    if let Err(e) = HotkeyManager::register_all(&app, &new_config) {
        // Roll back memory + re-apply previous registrations.
        {
            let mut guard = state.config.lock().map_err(lock_err)?;
            *guard = old_config.clone();
        }
        if let Err(restore_err) = HotkeyManager::register_all(&app, &old_config) {
            return Err(format!("{e}；且恢复原热键注册失败：{restore_err}"));
        }
        return Err(e);
    }

    config_io::save_config(&new_config)?;
    Ok(())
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
