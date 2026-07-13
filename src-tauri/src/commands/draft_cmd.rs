//! Draft cells persistence under `%APPDATA%\FuGuang\draft.json`.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::core::config_io::config_dir;
use crate::core::expr;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DraftData {
    #[serde(default)]
    pub cells: Vec<String>,
}

impl Default for DraftData {
    fn default() -> Self {
        Self {
            cells: vec![String::new()],
        }
    }
}

pub fn draft_path() -> PathBuf {
    config_dir().join("draft.json")
}

fn load_draft_inner() -> DraftData {
    let path = draft_path();
    if !path.exists() {
        return DraftData::default();
    }
    match fs::read_to_string(&path) {
        Ok(content) => match serde_json::from_str::<DraftData>(&content) {
            Ok(mut data) => {
                if data.cells.is_empty() {
                    data.cells.push(String::new());
                }
                data
            }
            Err(e) => {
                eprintln!("[FuGuang/浮光] 解析 draft.json 失败: {e}");
                DraftData::default()
            }
        },
        Err(e) => {
            eprintln!("[FuGuang/浮光] 读取 draft.json 失败: {e}");
            DraftData::default()
        }
    }
}

fn save_draft_inner(cells: Vec<String>) -> Result<(), String> {
    let dir = config_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建草稿目录失败: {e}"))?;
    let data = DraftData { cells };
    let json =
        serde_json::to_string_pretty(&data).map_err(|e| format!("序列化草稿失败: {e}"))?;
    fs::write(draft_path(), json).map_err(|e| format!("写入草稿失败: {e}"))
}

#[tauri::command]
pub fn get_draft() -> Result<DraftData, String> {
    Ok(load_draft_inner())
}

#[tauri::command]
pub fn save_draft(cells: Vec<String>) -> Result<(), String> {
    save_draft_inner(cells)
}

/// Evaluate a draft cell expression for the UI (same rules as unit-tested core).
#[tauri::command]
pub fn eval_simple_expr(input: String) -> Option<String> {
    expr::eval_simple_expr(&input)
}

/// Copy text to the system clipboard (for Enter on a draft cell).
#[tauri::command]
pub fn copy_draft_text(text: String) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("打开剪贴板失败: {e}"))?;
    cb.set_text(text)
        .map_err(|e| format!("写入剪贴板失败: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_has_one_empty_cell() {
        let d = DraftData::default();
        assert_eq!(d.cells.len(), 1);
        assert_eq!(d.cells[0], "");
    }

    #[test]
    fn serde_roundtrip() {
        let d = DraftData {
            cells: vec!["1+2".into(), "hello".into()],
        };
        let json = serde_json::to_string(&d).unwrap();
        let back: DraftData = serde_json::from_str(&json).unwrap();
        assert_eq!(back, d);
    }
}
