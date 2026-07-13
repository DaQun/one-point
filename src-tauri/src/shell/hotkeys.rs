//! Global hotkey registration via Tauri 2 `global-shortcut` plugin.
//!
//! Approach: register summon + per-binding direct combos at setup / re-register.
//! A single plugin handler dispatches on press by matching against live `AppConfig`.

use tauri::{AppHandle, Emitter, Manager};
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

/// Show main window, focus, and navigate frontend to panel view.
///
/// Windows tray clicks often fail to transfer foreground; we unminimize,
/// pin always-on-top, then focus so the panel is actually visible.
pub fn show_panel(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_always_on_top(true);
        let _ = w.set_focus();
        let _ = app.emit("navigate", serde_json::json!({ "view": "panel" }));
    } else {
        eprintln!("[FuGuang/浮光] show_panel: 未找到 main 窗口");
    }
}

/// Hide main launcher panel.
pub fn hide_panel(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_always_on_top(false);
        let _ = w.hide();
    }
}

/// Show+focus main window without forcing panel view (for action UIs).
fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_always_on_top(true);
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
    ///
    /// Skips a direct combo that parses equal to summon (avoid double-bind).
    /// On any registration failure, unregisters everything already registered
    /// in this attempt and returns a Chinese error.
    pub fn register_all(app: &AppHandle, config: &AppConfig) -> Result<(), String> {
        // Start clean so we never leave a half-registered set from a prior attempt.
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

            // Skip if identical to summon.
            if mods == summon_mods && code == summon_code {
                continue;
            }

            let sc = to_shortcut(mods, code);
            if let Err(_) = app.global_shortcut().register(sc) {
                Self::unregister_all(app);
                return Err(register_error(&combo));
            }
        }

        Ok(())
    }

    /// Register hotkeys for `new_config`. On failure, attempt to re-register
    /// `old_config` so callers that already saved the new config to memory/disk
    /// do not leave the OS with zero shortcuts.
    ///
    /// Memory is expected to already hold `new_config`; only OS registrations
    /// fall back to `old_config`. User should fix conflicts and re-register.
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

    // Summon first.
    if let Ok((m, c)) = parse_hotkey(&config.hotkeys.summon) {
        if shortcut.matches(m, c) {
            show_panel(app);
            return;
        }
    }

    // Direct bindings.
    for binding in &config.bindings {
        let combo = combo_string(&config.hotkeys.direct_modifier, &binding.key);
        let Ok((m, c)) = parse_hotkey(&combo) else {
            continue;
        };
        if !shortcut.matches(m, c) {
            continue;
        }

        // Action bindings need UI — show window first (no panel navigate).
        // Screenshot opens its own fullscreen overlay; do not flash main.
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


