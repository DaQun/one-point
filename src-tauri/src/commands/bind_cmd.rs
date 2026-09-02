use tauri::{AppHandle, State};

use crate::core::config_io;
use crate::core::hotkey_parse::combo_string;
use crate::core::model::{validate_binding, Binding, BindingType};
use crate::shell::hotkeys::{self, HotkeyAttempt, HotkeyManager};
use crate::AppState;

fn lock_err(e: impl std::fmt::Display) -> String {
    format!("配置锁失败: {e}")
}

/// Why `combo` has no keyboard shortcut yet, if the OS refused it. The binding is
/// saved either way — registration is best-effort so one occupied key cannot
/// disable every other hotkey.
fn unregistered_note(attempts: &[HotkeyAttempt], combo: &str) -> Option<String> {
    attempts.iter().find(|a| a.combo == combo && !a.ok).map(|a| {
        if a.is_reserved() {
            format!(
                "{} 是系统快捷键，已保存绑定但未注册全局直达，以免复制/粘贴等失灵。可从面板点击使用，或在设置中把直达修饰键改成 Alt。",
                a.combo
            )
        } else {
            format!(
                "{} 未能注册（{}）；绑定已保存，可从面板点击使用。",
                a.combo,
                a.note.as_deref().unwrap_or("可能被其他程序占用")
            )
        }
    })
}

#[tauri::command]
pub fn set_binding(
    app: AppHandle,
    state: State<'_, AppState>,
    binding: Binding,
) -> Result<Option<String>, String> {
    validate_binding(&binding)?;
    let old_config = state.config.lock().map_err(lock_err)?.clone();
    let cfg = {
        let mut guard = state.config.lock().map_err(lock_err)?;
        guard.upsert_binding(binding.clone());
        config_io::save_config(&guard)?;
        guard.clone()
    };
    let attempts = HotkeyManager::register_all_or_restore(&app, &cfg, &old_config)?;
    hotkeys::log_unregistered(&attempts);
    if binding.binding_type == BindingType::Url {
        if let Some(url) = binding.url.clone() {
            std::thread::spawn(move || {
                let _ = crate::app_index::favicon::icon_png_path(&url);
            });
        }
    }
    Ok(unregistered_note(
        &attempts,
        &combo_string(&cfg.hotkeys.direct_modifier, &binding.key),
    ))
}

#[tauri::command]
pub fn remove_binding(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
) -> Result<(), String> {
    let old_config = state.config.lock().map_err(lock_err)?.clone();
    let cfg = {
        let mut guard = state.config.lock().map_err(lock_err)?;
        guard.remove_binding(&key);
        config_io::save_config(&guard)?;
        guard.clone()
    };
    HotkeyManager::register_all_or_restore(&app, &cfg, &old_config)
        .map(|attempts| hotkeys::log_unregistered(&attempts))
}

#[tauri::command]
pub fn swap_bindings(
    app: AppHandle,
    state: State<'_, AppState>,
    key_a: String,
    key_b: String,
) -> Result<Option<String>, String> {
    let old_config = state.config.lock().map_err(lock_err)?.clone();
    let cfg = {
        let mut guard = state.config.lock().map_err(lock_err)?;
        guard.swap_bindings(&key_a, &key_b);
        config_io::save_config(&guard)?;
        guard.clone()
    };
    let attempts = HotkeyManager::register_all_or_restore(&app, &cfg, &old_config)?;
    hotkeys::log_unregistered(&attempts);
    Ok(unregistered_note(
        &attempts,
        &combo_string(&cfg.hotkeys.direct_modifier, &key_a),
    )
    .or_else(|| {
        unregistered_note(
            &attempts,
            &combo_string(&cfg.hotkeys.direct_modifier, &key_b),
        )
    }))
}
