use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::core::model::AppConfig;

const NEW_DIR_NAME: &str = "OnePoint";
const LEGACY_DIR_NAME: &str = "FuGuang";
static MIGRATION_ONCE: OnceLock<()> = OnceLock::new();

/// `%APPDATA%\OnePoint` on Windows; falls back to `./OnePoint` if APPDATA is unset.
///
/// The first call also best-effort migrates files from the legacy `FuGuang`
/// directory so existing user data keeps working after the rename.
pub fn config_dir() -> PathBuf {
    let dir = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(NEW_DIR_NAME);
    MIGRATION_ONCE.get_or_init(|| {
        let _ = migrate_legacy_dir(&dir);
    });
    dir
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

fn legacy_config_dir() -> PathBuf {
    std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(LEGACY_DIR_NAME)
}

fn migrate_legacy_dir(target: &Path) -> Result<(), String> {
    let legacy = legacy_config_dir();
    if legacy == target || !legacy.exists() {
        return Ok(());
    }
    fs::create_dir_all(target).map_err(|e| format!("创建配置目录失败: {e}"))?;
    copy_dir_contents(&legacy, target)
}

fn copy_dir_contents(src: &Path, dst: &Path) -> Result<(), String> {
    for entry in fs::read_dir(src).map_err(|e| format!("读取旧配置目录失败: {e}"))? {
        let entry = entry.map_err(|e| format!("读取旧配置目录项失败: {e}"))?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        let file_type = entry
            .file_type()
            .map_err(|e| format!("读取旧配置项类型失败: {e}"))?;

        if file_type.is_dir() {
            fs::create_dir_all(&dst_path).map_err(|e| format!("创建迁移目录失败: {e}"))?;
            copy_dir_contents(&src_path, &dst_path)?;
            continue;
        }

        if dst_path.exists() {
            continue;
        }
        fs::copy(&src_path, &dst_path).map_err(|e| format!("迁移旧配置失败: {e}"))?;
    }
    Ok(())
}

/// Load config from disk. If missing, write `default_v1` and return it.
pub fn load_config() -> Result<AppConfig, String> {
    let path = config_path();
    if !path.exists() {
        let cfg = AppConfig::default_v1();
        save_config(&cfg)?;
        return Ok(cfg);
    }
    let content = fs::read_to_string(&path).map_err(|e| format!("读取配置失败: {e}"))?;
    import_config_json(&content)
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let dir = config_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建配置目录失败: {e}"))?;
    let json = export_config_json(cfg)?;
    fs::write(config_path(), json).map_err(|e| format!("写入配置失败: {e}"))
}

pub fn export_config_json(cfg: &AppConfig) -> Result<String, String> {
    serde_json::to_string_pretty(cfg).map_err(|e| format!("序列化配置失败: {e}"))
}

/// Parse config JSON. Requires `version >= 1`. Unknown fields are ignored by serde.
///
/// Esc is reserved for closing the panel and is no longer bindable: any saved
/// `ESC` binding is dropped here so its global hotkey stops being registered.
pub fn import_config_json(json: &str) -> Result<AppConfig, String> {
    let mut cfg: AppConfig =
        serde_json::from_str(json).map_err(|e| format!("配置 JSON 无效: {e}"))?;
    if cfg.version < 1 {
        return Err(format!("配置版本必须 >= 1，当前为 {}", cfg.version));
    }
    cfg.bindings
        .retain(|b| !b.key.trim().eq_ignore_ascii_case("esc"));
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
            title: "一点".into(),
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

    #[test]
    fn import_drops_esc_binding() {
        let json = r#"{
            "version": 1,
            "hotkeys": { "summon": "Ctrl+Space", "direct_modifier": "Ctrl" },
            "theme": "system",
            "bindings": [
                { "key": "ESC", "type": "action", "action": "clipboard", "title": "剪贴" },
                { "key": "C", "type": "action", "action": "screenshot", "title": "截图" }
            ],
            "settings": {
                "clipboard_limit": 100,
                "screenshot_dir": "",
                "launch_on_startup": false
            }
        }"#;
        let cfg = import_config_json(json).unwrap();
        assert!(cfg.binding_for_key("ESC").is_none());
        assert!(cfg.binding_for_key("C").is_some());
    }
}
