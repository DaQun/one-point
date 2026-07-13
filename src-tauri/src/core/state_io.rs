//! App runtime state under `%APPDATA%\FuGuang\state.json` (not user config).

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::core::config_io::config_dir;

/// Lightweight UI / first-run flags (separate from `config.json`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct AppUiState {
    /// When true, the first-run Ctrl+Space / IME hint has been dismissed.
    #[serde(default)]
    pub first_run_seen: bool,
}

impl Default for AppUiState {
    fn default() -> Self {
        Self {
            first_run_seen: false,
        }
    }
}

pub fn state_path() -> PathBuf {
    config_dir().join("state.json")
}

/// Load state; missing file → defaults (first_run_seen = false).
pub fn load_state() -> AppUiState {
    let path = state_path();
    if !path.exists() {
        return AppUiState::default();
    }
    match fs::read_to_string(&path) {
        Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
        Err(e) => {
            eprintln!("read state.json: {e}");
            AppUiState::default()
        }
    }
}

pub fn save_state(state: &AppUiState) -> Result<(), String> {
    let dir = config_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("create state dir: {e}"))?;
    let json =
        serde_json::to_string_pretty(state).map_err(|e| format!("serialize state: {e}"))?;
    fs::write(state_path(), json).map_err(|e| format!("write state: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_first_run_not_seen() {
        let s = AppUiState::default();
        assert!(!s.first_run_seen);
    }

    #[test]
    fn deserialize_empty_object() {
        let s: AppUiState = serde_json::from_str("{}").unwrap();
        assert!(!s.first_run_seen);
    }

    #[test]
    fn roundtrip_first_run_seen() {
        let s = AppUiState {
            first_run_seen: true,
        };
        let json = serde_json::to_string(&s).unwrap();
        let back: AppUiState = serde_json::from_str(&json).unwrap();
        assert!(back.first_run_seen);
    }
}
