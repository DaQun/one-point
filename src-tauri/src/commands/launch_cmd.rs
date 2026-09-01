use std::process::Command;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::core::model::{ActionId, Binding, BindingType};
use crate::core::recent_io;
use crate::shell::app_toggle;
use crate::shell::hotkeys;
use crate::AppState;

/// Navigate payload for frontend view routing.
#[derive(Clone, serde::Serialize)]
pub struct NavigatePayload {
    pub view: String,
}

fn action_view(action: &ActionId) -> Option<&'static str> {
    match action {
        ActionId::Clipboard => Some("clipboard"),
        ActionId::Screenshot | ActionId::ScreenshotDelay => Some("screenshot"),
        ActionId::Draft => Some("draft"),
        _ => None,
    }
}

/// Resolve external open target for system / settings actions.
fn action_open_target(action: &ActionId) -> Option<&'static str> {
    match action {
        ActionId::SettingsHome => Some("ms-settings:"),
        ActionId::SettingsNetwork => Some("ms-settings:network"),
        ActionId::SettingsWifi => Some("ms-settings:network-wifi"),
        ActionId::SettingsEthernet => Some("ms-settings:network-ethernet"),
        ActionId::SettingsBluetooth => Some("ms-settings:bluetooth"),
        ActionId::SettingsDisplay => Some("ms-settings:display"),
        ActionId::SettingsSound => Some("ms-settings:sound"),
        ActionId::SettingsApps => Some("ms-settings:appsfeatures"),
        ActionId::SettingsAbout => Some("ms-settings:about"),
        ActionId::SettingsUpdate => Some("ms-settings:windowsupdate"),
        // `ms-settings:powersleep` is documented, but some Windows builds return
        // a system "File system error" dialog for that page. Classic Power Options
        // is less pretty but far more reliable as a launcher target.
        ActionId::SettingsPower => Some("powercfg.cpl"),
        ActionId::SettingsPersonalization => Some("ms-settings:personalization"),
        ActionId::SettingsPrivacy => Some("ms-settings:privacy"),
        ActionId::SettingsTime => Some("ms-settings:dateandtime"),
        ActionId::SettingsStorage => Some("ms-settings:storagesense"),
        ActionId::TaskManager => Some("taskmgr"),
        ActionId::RecycleBin => Some("shell:RecycleBinFolder"),
        ActionId::Calculator => Some("calc"),
        ActionId::Notepad => Some("notepad"),
        ActionId::ControlPanel => Some("control"),
        ActionId::Explorer => Some("explorer"),
        ActionId::Clipboard | ActionId::Screenshot | ActionId::ScreenshotDelay | ActionId::Draft => None,
    }
}

fn open_target(target: &str) -> Result<(), String> {
    // Prefer shell `start` for URI schemes (ms-settings:) and bare app names.
    if target.contains(':') || !target.contains(['\\', '/']) {
        let status = Command::new("cmd")
            .args(["/C", "start", "", target])
            .spawn()
            .map_err(|e| format!("无法打开: {e}"))?;
        let _ = status; // detached
        return Ok(());
    }
    open::that(target).map_err(|e| format!("无法打开: {e}"))
}

fn launch_app(path: &str) -> Result<(), String> {
    // Toggle if already running (foreground → minimize; background → activate).
    // Falls back to spawn / shell-open when no matching process window exists.
    app_toggle::launch_or_toggle(path)
}

/// Run a binding (app / folder / url / action). Used by commands and hotkeys.
///
/// External launches (app/folder/url) hide the launcher so focus can return to
/// the target. Actions that need UI keep or open main (screenshot uses overlay).
pub fn run_binding(app: &AppHandle, binding: &Binding) -> Result<(), String> {
    match binding.binding_type {
        BindingType::App => {
            let path = binding
                .path
                .as_ref()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "路径不能为空".to_string())?;
            launch_app(path)?;
            if let Some(state) = app.try_state::<AppState>() {
                let _ = recent_io::record_recent_launch(
                    &state,
                    recent_io::binding_recent_launch(binding),
                );
                let _ = app.emit("recent_launches_changed", ());
            }
            hotkeys::hide_panel(app);
            Ok(())
        }
        BindingType::Folder => {
            let path = binding
                .path
                .as_ref()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "路径不能为空".to_string())?;
            if !std::path::Path::new(path).exists() {
                return Err(format!("路径不存在: {path}"));
            }
            open_target(path)?;
            if let Some(state) = app.try_state::<AppState>() {
                let _ = recent_io::record_recent_launch(
                    &state,
                    recent_io::binding_recent_launch(binding),
                );
                let _ = app.emit("recent_launches_changed", ());
            }
            hotkeys::hide_panel(app);
            Ok(())
        }
        BindingType::Url => {
            let url = binding
                .url
                .as_ref()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "URL 不能为空".to_string())?;
            open_target(url)?;
            if let Some(state) = app.try_state::<AppState>() {
                let _ = recent_io::record_recent_launch(
                    &state,
                    recent_io::binding_recent_launch(binding),
                );
                let _ = app.emit("recent_launches_changed", ());
            }
            hotkeys::hide_panel(app);
            Ok(())
        }
        BindingType::Action => {
            let action = binding
                .action
                .as_ref()
                .ok_or_else(|| "内置操作不能为空".to_string())?;
            let result = execute_action_inner(app, action);
            if result.is_ok() {
                if let Some(state) = app.try_state::<AppState>() {
                    let _ = recent_io::record_recent_launch(
                        &state,
                        recent_io::binding_recent_launch(binding),
                    );
                    let _ = app.emit("recent_launches_changed", ());
                }
            }
            result
        }
    }
}

fn execute_action_inner(app: &AppHandle, action: &ActionId) -> Result<(), String> {
    // Screenshot uses a dedicated fullscreen overlay window (not main view).
    if matches!(action, ActionId::Screenshot | ActionId::ScreenshotDelay) {
        let delay_secs = u64::from(matches!(action, ActionId::ScreenshotDelay)) * 3;
        return crate::commands::shot_cmd::start_screenshot_background(app, delay_secs);
    }

    // External system / Settings shortcuts: open target and hide launcher.
    if let Some(target) = action_open_target(action) {
        open_target(target)?;
        hotkeys::hide_panel(app);
        return Ok(());
    }

    let view = action_view(action).ok_or_else(|| format!("未知内置操作: {action:?}"))?;
    app.emit(
        "navigate",
        NavigatePayload {
            view: view.to_string(),
        },
    )
    .map_err(|e| format!("发送导航事件失败: {e}"))
}

#[tauri::command]
pub fn execute_binding(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
) -> Result<(), String> {
    let binding = {
        let guard = state
            .config
            .lock()
            .map_err(|e| format!("配置锁失败: {e}"))?;
        guard
            .binding_for_key(&key)
            .cloned()
            .ok_or_else(|| format!("未找到键位绑定: {key}"))?
    };
    run_binding(&app, &binding)
}

#[tauri::command]
pub fn execute_action(app: AppHandle, action: ActionId) -> Result<(), String> {
    execute_action_inner(&app, &action)
}
