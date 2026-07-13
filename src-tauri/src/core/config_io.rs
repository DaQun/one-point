use std::fs;
use std::path::PathBuf;

use crate::core::model::AppConfig;

/// `%APPDATA%\FuGuang` on Windows; falls back to `./FuGuang` if APPDATA is unset.
pub fn config_dir() -> PathBuf {
    std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("FuGuang")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

/// Load config from disk. If missing, write `default_v1` and return it.
pub fn load_config() -> Result<AppConfig, String> {
    let path = config_path();
    if !path.exists() {
        let cfg = AppConfig::default_v1();
        save_config(&cfg)?;
        return Ok(cfg);
    }
    let content = fs::read_to_string(&path).map_err(|e| format!("read config: {e}"))?;
    import_config_json(&content)
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let dir = config_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("create config dir: {e}"))?;
    let json = export_config_json(cfg)?;
    fs::write(config_path(), json).map_err(|e| format!("write config: {e}"))
}

pub fn export_config_json(cfg: &AppConfig) -> Result<String, String> {
    serde_json::to_string_pretty(cfg).map_err(|e| format!("serialize config: {e}"))
}

/// Parse config JSON. Requires `version >= 1`. Unknown fields are ignored by serde.
pub fn import_config_json(json: &str) -> Result<AppConfig, String> {
    let cfg: AppConfig =
        serde_json::from_str(json).map_err(|e| format!("invalid config json: {e}"))?;
    if cfg.version < 1 {
        return Err(format!(
            "config version must be >= 1, got {}",
            cfg.version
        ));
    }
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::{Binding, BindingType};

    #[test]
    fn import_rejects_invalid_json() {
        assert!(import_config_json("not-json").is_err());
    }

    #[test]
    fn import_rejects_missing_version() {
        let json = r#"{
            "hotkeys": { "summon": "Ctrl+Space", "direct_modifier": "Ctrl" },
            "theme": "system",
            "bindings": [],
            "settings": {
                "clipboard_limit": 100,
                "screenshot_dir": "",
                "launch_on_startup": false
            }
        }"#;
        assert!(import_config_json(json).is_err());
    }

    #[test]
    fn import_rejects_version_zero() {
        let json = r#"{
            "version": 0,
            "hotkeys": { "summon": "Ctrl+Space", "direct_modifier": "Ctrl" },
            "theme": "system",
            "bindings": [],
            "settings": {
                "clipboard_limit": 100,
                "screenshot_dir": "",
                "launch_on_startup": false
            }
        }"#;
        assert!(import_config_json(json).is_err());
    }

    #[test]
    fn import_roundtrip_preserves_bindings() {
        let mut c = AppConfig::default_v1();
        c.upsert_binding(Binding {
            key: "G".into(),
            binding_type: BindingType::Url,
            path: None,
            url: Some("https://fg.vkr.me".into()),
            action: None,
            title: "浮光".into(),
        });
        let json = export_config_json(&c).unwrap();
        let back = import_config_json(&json).unwrap();
        assert_eq!(
            back.binding_for_key("G").unwrap().url.as_deref(),
            Some("https://fg.vkr.me")
        );
    }

    #[test]
    fn import_ignores_unknown_fields() {
        let json = r#"{
            "version": 1,
            "hotkeys": { "summon": "Ctrl+Space", "direct_modifier": "Ctrl" },
            "theme": "system",
            "bindings": [],
            "settings": {
                "clipboard_limit": 100,
                "screenshot_dir": "",
                "launch_on_startup": false
            },
            "future_field": true
        }"#;
        let cfg = import_config_json(json).unwrap();
        assert_eq!(cfg.version, 1);
    }
}
