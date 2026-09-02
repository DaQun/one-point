pub mod app_index;
pub mod clip;
pub mod commands;
pub mod core;
pub mod shell;
pub mod shot;

use std::sync::Mutex;

use tauri::Manager;
use tauri_plugin_dialog::MessageDialogKind;
use tauri_plugin_global_shortcut::ShortcutState;

use crate::clip::watcher::{start_watcher, ClipRuntime};
use crate::core::config_io;
use crate::core::favorite_io;
use crate::core::model::{AppConfig, RecentLaunchStore};
use crate::core::recent_io;
use crate::shell::hotkeys::{self, HotkeyManager};
use crate::shell::tray::TrayState;
use crate::shell::{single_instance, tray};
use crate::shot::ShotFrameCache;

pub struct AppState {
    pub config: Mutex<AppConfig>,
    pub recent: Mutex<RecentLaunchStore>,
    pub favorites: Mutex<RecentLaunchStore>,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let config = config_io::load_config().unwrap_or_else(|e| {
        eprintln!("[OnePoint/一点] 加载配置失败，使用默认配置: {e}");
        AppConfig::default_v1()
    });
    let recent = recent_io::load_recent_launches().unwrap_or_else(|e| {
        eprintln!("[OnePoint/一点] 加载最近记录失败，使用空记录: {e}");
        RecentLaunchStore::default()
    });
    let favorites = favorite_io::load_favorites().unwrap_or_else(|e| {
        eprintln!("[OnePoint/一点] 加载收藏失败，使用空收藏: {e}");
        RecentLaunchStore::default()
    });

    // Single-instance must be the first plugin so it can short-circuit second launches.
    tauri::Builder::default()
        .plugin(single_instance::plugin())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        hotkeys::on_shortcut(app, shortcut);
                    }
                })
                .build(),
        )
        .manage(AppState {
            config: Mutex::new(config.clone()),
            recent: Mutex::new(recent),
            favorites: Mutex::new(favorites),
        })
        .manage(TrayState {
            icon: Mutex::new(None),
        })
        .manage(ShotFrameCache::new())
        .manage({
            let limit = config.settings.clipboard_limit.max(1) as usize;
            match ClipRuntime::open_default(limit) {
                Ok(rt) => rt,
                Err(e) => {
                    eprintln!(
                        "[OnePoint/一点] clipboard store open failed — 剪贴历史打开失败: {e}"
                    );
                    let fallback = std::env::temp_dir().join("OnePoint-clipboard");
                    ClipRuntime::open_at(fallback, limit).unwrap_or_else(|e2| {
                        panic!("clipboard store fallback failed: {e2}");
                    })
                }
            }
        })
        .setup(|app| {
            let handle = app.handle().clone();

            // × 关闭 = 隐藏，禁止销毁 main（否则托盘再也打不开面板）
            hotkeys::install_main_close_to_hide(&handle);

            tray::apply_window_icon(&handle);

            match tray::setup_tray(&handle) {
                Ok(()) => {
                    eprintln!("[OnePoint/一点] 托盘图标已就绪（任务栏右下角 / ^ 隐藏图标区）");
                }
                Err(e) => {
                    // Visible failure: without tray the user may have no UI entry point.
                    eprintln!("[OnePoint/一点] tray setup failed — 系统托盘初始化失败: {e}");
                }
            }

            let cfg = {
                let state = handle.state::<AppState>();
                state
                    .config
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_else(|_| AppConfig::default_v1())
            };
            match HotkeyManager::register_all(&handle, &cfg) {
                Ok(attempts) => {
                    hotkeys::log_unregistered(&attempts);
                    let summon_lost = attempts
                        .iter()
                        .any(|a| a.is_blocking() && a.kind == "summon");
                    let lost = attempts.iter().filter(|a| a.is_blocking()).count();
                    if summon_lost {
                        // No keyboard way back into the panel — interrupt to explain.
                        if let Some(msg) = hotkeys::unregistered_summary(&attempts) {
                            tray::show_message(&handle, MessageDialogKind::Warning, &msg);
                        }
                    } else if lost > 0 {
                        // One optional direct key is not worth a dialog at every login.
                        tray::set_tooltip(
                            &handle,
                            &format!("一点 — {lost} 个热键被占用（设置 → 热键）"),
                        );
                    }
                }
                Err(e) => {
                    hotkeys::debug_log(&format!("启动时热键注册失败: {e}"));
                    tray::show_message(
                        &handle,
                        MessageDialogKind::Error,
                        &format!("{e}；可用托盘图标打开面板，并在设置中改键。"),
                    );
                }
            }

            // Apply always-on-top from config before first show.
            hotkeys::apply_panel_always_on_top(&handle);

            // Always show the panel once on startup so the user is not lost
            // when tray icons are hidden by Windows or hotkeys fail.
            hotkeys::show_panel(&handle);

            // Warm Start Menu app index in the background (memory + disk cache).
            std::thread::spawn(|| {
                if let Err(e) = crate::app_index::refresh_index() {
                    eprintln!("[OnePoint/一点] 应用索引刷新失败: {e}");
                }
            });

            // Warm URL binding favicons so the panel can show site icons promptly.
            let url_icons: Vec<String> = {
                let state = handle.state::<AppState>();
                state
                    .config
                    .lock()
                    .ok()
                    .map(|g| {
                        g.bindings
                            .iter()
                            .filter(|b| b.binding_type == crate::core::model::BindingType::Url)
                            .filter_map(|b| {
                                b.url
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(|s| s.to_string())
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            };
            std::thread::spawn(move || {
                crate::app_index::favicon::prefetch_urls(&url_icons);
            });

            // Clipboard history watcher (poll sequence number → store → emit).
            start_watcher(handle.clone());

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::config_cmd::get_config,
            commands::config_cmd::save_config,
            commands::config_cmd::export_config,
            commands::config_cmd::import_config,
            commands::config_cmd::get_launch_on_startup,
            commands::config_cmd::set_launch_on_startup,
            commands::config_cmd::write_text_file,
            commands::config_cmd::read_text_file,
            commands::bind_cmd::set_binding,
            commands::bind_cmd::remove_binding,
            commands::bind_cmd::swap_bindings,
            commands::launch_cmd::execute_binding,
            commands::launch_cmd::execute_action,
            commands::recent_cmd::get_recent_launches,
            commands::favorite_cmd::get_favorites,
            commands::favorite_cmd::toggle_home_favorite,
            commands::favorite_cmd::toggle_home_favorite_binding,
            commands::favorite_cmd::launch_home_favorite,
            commands::hotkey_cmd::reregister_hotkeys,
            commands::hotkey_cmd::unregister_all_hotkeys,
            commands::hotkey_cmd::set_hotkeys,
            commands::hotkey_cmd::detect_hotkey_conflicts,
            commands::hotkey_cmd::hide_panel,
            commands::hotkey_cmd::show_panel,
            commands::hotkey_cmd::apply_panel_always_on_top,
            commands::hotkey_cmd::apply_panel_layout,
            commands::state_cmd::get_first_run_seen,
            commands::state_cmd::set_first_run_seen,
            commands::app_index_cmd::search_apps,
            commands::app_index_cmd::unified_search,
            commands::app_index_cmd::execute_search_hit,
            commands::app_index_cmd::refresh_app_index,
            commands::app_index_cmd::get_file_icon,
            commands::app_index_cmd::get_url_icon,
            commands::app_index_cmd::launch_app_path,
            commands::clip_cmd::list_clips,
            commands::clip_cmd::toggle_favorite,
            commands::clip_cmd::delete_clip,
            commands::clip_cmd::clear_clips,
            commands::clip_cmd::set_clip_paused,
            commands::clip_cmd::is_clip_paused,
            commands::clip_cmd::copy_clip_to_clipboard,
            commands::clip_cmd::paste_clip,
            commands::clip_cmd::copy_clip_files,
            commands::clip_cmd::copy_text_to_clipboard,
            commands::clip_cmd::reveal_in_explorer,
            commands::shot_cmd::start_screenshot,
            commands::shot_cmd::list_snap_windows,
            commands::shot_cmd::get_shot_session,
            commands::shot_cmd::mark_screenshot_ready,
            commands::shot_cmd::cancel_screenshot,
            commands::shot_cmd::crop_screenshot_region,
            commands::shot_cmd::save_screenshot,
            commands::shot_cmd::copy_image_file_to_clipboard,
            commands::shot_cmd::write_temp_png,
            commands::shot_cmd::pin_screenshot,
            commands::shot_cmd::pin_image_path,
            commands::shot_cmd::close_pin,
            commands::shot_cmd::finish_screenshot,
            commands::draft_cmd::get_draft,
            commands::draft_cmd::save_draft,
            commands::draft_cmd::eval_simple_expr,
            commands::draft_cmd::copy_draft_text,
            commands::window_cmd::drag_main_window,
        ])
        .run(tauri::generate_context!())
        .expect("启动一点失败");
}
