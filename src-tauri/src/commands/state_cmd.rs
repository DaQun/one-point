use crate::core::state_io;

/// Whether the first-run hotkey/IME banner has already been dismissed.
#[tauri::command]
pub fn get_first_run_seen() -> Result<bool, String> {
    Ok(state_io::load_state().first_run_seen)
}

/// Persist first-run dismissal (typically `true` after user closes the banner).
#[tauri::command]
pub fn set_first_run_seen(seen: bool) -> Result<(), String> {
    let mut state = state_io::load_state();
    state.first_run_seen = seen;
    state_io::save_state(&state)
}
