//! Application index: scan, cache, rank, and unified search.

pub mod icon;
pub mod scan;
pub mod search;

use std::fs;
use std::path::Path;
use std::sync::Mutex;

use pinyin::ToPinyin;
use serde::{Deserialize, Serialize};

pub use scan::resolve_lnk_target;
pub use search::{
    unified_search, ClipNeedle, SearchHit, SearchKind, UnifiedSearchSource,
};

use crate::core::config_io;

/// Normalize a bound path for launch / process matching.
/// Resolves `.lnk` targets when possible; otherwise returns the trimmed path.
pub fn normalize_launch_path(path: &str) -> String {
    let path = path.trim();
    if path.is_empty() {
        return String::new();
    }
    let p = Path::new(path);
    let is_lnk = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("lnk"))
        .unwrap_or(false);
    if is_lnk {
        if let Some(target) = resolve_lnk_target(p) {
            return target;
        }
    }
    path.to_string()
}

/// One searchable Start Menu / desktop / Store entry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppEntry {
    pub name: String,
    pub path: String,
    /// Extra match tokens (pinyin full/initials, compact name, word initials).
    pub keywords: String,
}

static APP_INDEX: Mutex<Option<Vec<AppEntry>>> = Mutex::new(None);

fn cache_path() -> std::path::PathBuf {
    // v2: pinyin crate keywords + extra scan sources. Ignore the old cache file.
    config_io::config_dir().join("app_index.v2.json")
}

/// Case-insensitive ranked match on name, path, and keywords.
/// Empty / whitespace query returns the first `limit` entries (browse list).
pub fn filter_apps(apps: &[AppEntry], query: &str) -> Vec<AppEntry> {
    filter_apps_limit(apps, query, 10)
}

/// Same as [`filter_apps`], with an explicit result limit.
pub fn filter_apps_limit(apps: &[AppEntry], query: &str, limit: usize) -> Vec<AppEntry> {
    let limit = limit.clamp(1, 100);
    let q = query.trim();
    if q.is_empty() {
        return apps.iter().take(limit).cloned().collect();
    }
    let mut scored: Vec<(i32, &AppEntry)> = apps
        .iter()
        .filter_map(|a| {
            search::score_fields(&a.name, &a.keywords, &a.path, q).map(|s| (s, a))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, a)| a.clone())
        .collect()
}

/// Load index from memory, then disk cache, else scan.
pub fn ensure_index() -> Result<Vec<AppEntry>, String> {
    {
        let guard = APP_INDEX.lock().map_err(|e| e.to_string())?;
        if let Some(ref apps) = *guard {
            return Ok(apps.clone());
        }
    }

    if let Some(apps) = load_disk_cache() {
        let mut guard = APP_INDEX.lock().map_err(|e| e.to_string())?;
        *guard = Some(apps.clone());
        return Ok(apps);
    }

    refresh_index()
}

/// Rescan Start Menu / Desktop / Store / custom dirs, update memory + disk cache.
pub fn refresh_index() -> Result<Vec<AppEntry>, String> {
    let extra = crate::core::config_io::load_config()
        .map(|c| c.settings.search_scan_dirs.clone())
        .unwrap_or_default();
    let apps = scan::scan_apps(&extra);
    save_disk_cache(&apps);
    {
        let mut guard = APP_INDEX.lock().map_err(|e| e.to_string())?;
        *guard = Some(apps.clone());
    }
    Ok(apps)
}

fn load_disk_cache() -> Option<Vec<AppEntry>> {
    let path = cache_path();
    let content = fs::read_to_string(path).ok()?;
    serde_json::from_str(&content).ok()
}

fn save_disk_cache(apps: &[AppEntry]) {
    let dir = config_io::config_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    if let Ok(json) = serde_json::to_string(apps) {
        let _ = fs::write(cache_path(), json);
    }
}

/// Build match tokens: compact name, ASCII/pinyin initials, pinyin full spelling.
pub fn build_keywords(name: &str) -> String {
    let mut tokens = Vec::new();
    let compact = compact_name(name);
    if !compact.is_empty() {
        tokens.push(compact);
    }
    let initials = pinyin_and_word_initials(name);
    if !initials.is_empty() && !tokens.iter().any(|t| t == &initials) {
        tokens.push(initials);
    }
    let full = pinyin_full(name);
    if !full.is_empty() && !tokens.iter().any(|t| t == &full) {
        tokens.push(full);
    }
    tokens.join(" ")
}

fn compact_name(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_')
        .flat_map(|c| {
            if let Some(p) = c.to_pinyin() {
                p.plain().chars().collect::<Vec<_>>()
            } else {
                c.to_lowercase().collect::<Vec<_>>()
            }
        })
        .collect()
}

/// Han initials + first letter of each ASCII word. "微信" → wx, "Visual Studio Code" → vsc.
fn pinyin_and_word_initials(name: &str) -> String {
    let mut out = String::new();
    let mut in_ascii_word = false;
    for c in name.chars() {
        if let Some(p) = c.to_pinyin() {
            if let Some(ch) = p.plain().chars().next() {
                out.push(ch);
            }
            in_ascii_word = false;
        } else if c.is_ascii_alphabetic() {
            if !in_ascii_word {
                out.push(c.to_ascii_lowercase());
                in_ascii_word = true;
            }
        } else if c.is_ascii_digit() {
            out.push(c);
            in_ascii_word = false;
        } else {
            in_ascii_word = false;
        }
    }
    out
}

fn pinyin_full(name: &str) -> String {
    let mut out = String::new();
    let mut any_han = false;
    for c in name.chars() {
        if c.is_whitespace() || c == '-' || c == '_' {
            continue;
        }
        if let Some(p) = c.to_pinyin() {
            any_han = true;
            out.push_str(p.plain());
        } else if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        }
    }
    if any_han {
        out
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_matches_substring() {
        let apps = vec![AppEntry {
            name: "Visual Studio Code".into(),
            path: "C:/code.exe".into(),
            keywords: "visualstudiocode vsc".into(),
        }];
        let r = filter_apps(&apps, "code");
        assert_eq!(r.len(), 1);
    }

    #[test]
    fn search_matches_keywords() {
        let apps = vec![AppEntry {
            name: "微信".into(),
            path: "C:/WeChat.exe".into(),
            keywords: "微信 wx weixin".into(),
        }];
        let r = filter_apps(&apps, "wx");
        assert_eq!(r.len(), 1);
    }

    #[test]
    fn search_empty_returns_up_to_ten() {
        let apps: Vec<AppEntry> = (0..15)
            .map(|i| AppEntry {
                name: format!("App {i}"),
                path: format!("C:/{i}.exe"),
                keywords: String::new(),
            })
            .collect();
        let r = filter_apps(&apps, "  ");
        assert_eq!(r.len(), 10);
    }

    #[test]
    fn search_no_match() {
        let apps = vec![AppEntry {
            name: "Notepad".into(),
            path: "C:/n.exe".into(),
            keywords: String::new(),
        }];
        assert!(filter_apps(&apps, "zzz").is_empty());
    }

    #[test]
    fn pinyin_initials_and_full_for_weixin() {
        let k = build_keywords("微信");
        assert!(k.contains('w') && k.contains('x'), "initials in {k}");
        assert!(k.contains("weixin"), "full pinyin in {k}");
    }

    #[test]
    fn word_initials_for_english_name() {
        let k = build_keywords("Visual Studio Code");
        assert!(k.split_whitespace().any(|t| t == "vsc"), "got {k}");
    }

    #[test]
    fn prefix_ranks_above_contains() {
        let apps = vec![
            AppEntry {
                name: "Notes about Chrome".into(),
                path: "C:/n.exe".into(),
                keywords: String::new(),
            },
            AppEntry {
                name: "Chrome".into(),
                path: "C:/chrome.exe".into(),
                keywords: "chrome".into(),
            },
        ];
        let r = filter_apps(&apps, "chr");
        assert_eq!(r[0].name, "Chrome");
    }
}
