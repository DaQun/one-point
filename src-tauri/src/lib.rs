pub mod commands;
pub mod core;

use std::sync::Mutex;

use crate::core::config_io;
use crate::core::model::AppConfig;

pub struct AppState {
    pub config: Mutex<AppConfig>,
}

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("你好, {}! 浮光已就绪。", name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let config = config_io::load_config().unwrap_or_else(|e| {
        eprintln!("failed to load config, using defaults: {e}");
        AppConfig::default_v1()
    });

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .manage(AppState {
            config: Mutex::new(config),
        })
        .invoke_handler(tauri::generate_handler![
            greet,
            commands::config_cmd::get_config,
            commands::config_cmd::save_config,
            commands::config_cmd::export_config,
            commands::config_cmd::import_config,
            commands::bind_cmd::set_binding,
            commands::bind_cmd::remove_binding,
            commands::bind_cmd::swap_bindings,
            commands::launch_cmd::execute_binding,
            commands::launch_cmd::execute_action,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
