use tauri::{AppHandle, Emitter, State};

use crate::core::model::{ActionId, Binding, BindingType};
use crate::shell::hotkeys;
use crate::AppState;

/// Navigate payload for frontend view routing.
#[derive(Clone, serde::Serialize)]
pub struct NavigatePayload {
    pub view: String,
}

fn action_view(action: &ActionId) -> &'static str {
    match action {
        ActionId::Clipboard => "clipboard",
        ActionId::Screenshot => "screenshot",
        ActionId::Draft => "draft",
    }
}

fn open_target(target: &str) -> Result<(), String> {
    open::that(target).map_err(|e| format!("无法打开: {e}"))
}

fn launch_app(path: &str) -> Result<(), String> {
    if !std::path::Path::new(path).exists() {
        return Err(format!("路径不存在: {path}"));
    }
    // Prefer process spawn for executables; fall back to shell open.
    match std::process::Command::new(path).spawn() {
        Ok(_) => Ok(()),
        Err(_) => open_target(path),
    }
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
            hotkeys::hide_panel(app);
            Ok(())
        }
        BindingType::Action => {
            let action = binding
                .action
                .as_ref()
                .ok_or_else(|| "内置操作不能为空".to_string())?;
            execute_action_inner(app, action)
        }
    }
}

fn execute_action_inner(app: &AppHandle, action: &ActionId) -> Result<(), String> {
    // Screenshot uses a dedicated fullscreen overlay window (not main view).
    if matches!(action, ActionId::Screenshot) {
        return crate::commands::shot_cmd::start_screenshot_inner(app);
    }

    let view = action_view(action);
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
