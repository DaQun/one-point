//! Start Menu application index: scan, cache, and filter.

pub mod icon;
pub mod scan;

use std::fs;
use std::path::Path;
use std::sync::Mutex;

pub use scan::resolve_lnk_target;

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

use serde::{Deserialize, Serialize};

use crate::core::config_io;

/// One searchable Start Menu entry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppEntry {
    pub name: String,
    pub path: String,
    /// Extra match tokens (e.g. pinyin initials, aliases).
    pub keywords: String,
}

static APP_INDEX: Mutex<Option<Vec<AppEntry>>> = Mutex::new(None);

fn cache_path() -> std::path::PathBuf {
    config_io::config_dir().join("app_index.json")
}

/// Case-insensitive substring match on name, path, and keywords.
/// Empty / whitespace query returns the first `limit` entries (browse list).
pub fn filter_apps(apps: &[AppEntry], query: &str) -> Vec<AppEntry> {
    filter_apps_limit(apps, query, 10)
}

/// Same as [`filter_apps`], with an explicit result limit.
pub fn filter_apps_limit(apps: &[AppEntry], query: &str, limit: usize) -> Vec<AppEntry> {
    let limit = limit.clamp(1, 100);
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return apps.iter().take(limit).cloned().collect();
    }
    apps.iter()
        .filter(|a| {
            a.name.to_lowercase().contains(&q)
                || a.path.to_lowercase().contains(&q)
                || a.keywords.to_lowercase().contains(&q)
        })
        .take(limit)
        .cloned()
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

/// Rescan Start Menu, update memory + optional disk cache.
pub fn refresh_index() -> Result<Vec<AppEntry>, String> {
    let apps = scan::scan_apps();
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

/// Build pinyin-initial keywords for Chinese + keep ASCII alphanumerics.
pub fn build_keywords(name: &str) -> String {
    let initials = pinyin_initials(name);
    if initials.is_empty() {
        String::new()
    } else {
        initials
    }
}

fn pinyin_initials(s: &str) -> String {
    s.chars()
        .filter_map(|c| {
            if c.is_ascii_alphanumeric() {
                Some(c.to_ascii_lowercase())
            } else if c.is_ascii() {
                None
            } else {
                // Static map for common CJK; unknown Han → skip
                char_pinyin_initial(c)
            }
        })
        .collect()
}

/// Very small first-letter map for common UI / app name characters.
/// Falls back to None (skipped) for unmapped chars — full pinyin crate optional later.
fn char_pinyin_initial(c: char) -> Option<char> {
    // Ranges via common radical buckets would be huge; use a compact table of frequent app chars.
    const TABLE: &[(char, char)] = &[
        ('微', 'w'),
        ('信', 'x'),
        ('软', 'r'),
        ('件', 'j'),
        ('视', 's'),
        ('频', 'p'),
        ('音', 'y'),
        ('乐', 'l'),
        ('播', 'b'),
        ('放', 'f'),
        ('器', 'q'),
        ('浏', 'l'),
        ('览', 'l'),
        ('网', 'w'),
        ('页', 'y'),
        ('文', 'w'),
        ('档', 'd'),
        ('字', 'z'),
        ('处', 'c'),
        ('理', 'l'),
        ('办', 'b'),
        ('公', 'g'),
        ('电', 'd'),
        ('脑', 'n'),
        ('设', 's'),
        ('置', 'z'),
        ('系', 'x'),
        ('统', 't'),
        ('工', 'g'),
        ('具', 'j'),
        ('管', 'g'),
        ('理', 'l'),
        ('器', 'q'),
        ('图', 't'),
        ('片', 'p'),
        ('相', 'x'),
        ('册', 'c'),
        ('记', 'j'),
        ('事', 's'),
        ('本', 'b'),
        ('画', 'h'),
        ('图', 't'),
        ('计', 'j'),
        ('算', 's'),
        ('器', 'q'),
        ('邮', 'y'),
        ('件', 'j'),
        ('聊', 'l'),
        ('天', 't'),
        ('游', 'y'),
        ('戏', 'x'),
        ('店', 'd'),
        ('商', 's'),
        ('城', 'c'),
        ('支', 'z'),
        ('付', 'f'),
        ('宝', 'b'),
        ('支', 'z'),
        ('钉', 'd'),
        ('钉', 'd'),
        ('企', 'q'),
        ('业', 'y'),
        ('微', 'w'),
        ('腾', 't'),
        ('讯', 'x'),
        ('会', 'h'),
        ('议', 'y'),
        ('云', 'y'),
        ('盘', 'p'),
        ('百', 'b'),
        ('度', 'd'),
        ('网', 'w'),
        ('易', 'y'),
        ('云', 'y'),
        ('音', 'y'),
        ('乐', 'l'),
        ('阿', 'a'),
        ('里', 'l'),
        ('旺', 'w'),
        ('旺', 'w'),
        ('淘', 't'),
        ('宝', 'b'),
        ('京', 'j'),
        ('东', 'd'),
        ('拼', 'p'),
        ('多', 'd'),
        ('多', 'd'),
        ('截', 'j'),
        ('图', 't'),
        ('录', 'l'),
        ('屏', 'p'),
        ('输', 's'),
        ('入', 'r'),
        ('法', 'f'),
        ('搜', 's'),
        ('狗', 'g'),
        ('拼', 'p'),
        ('音', 'y'),
        ('五', 'w'),
        ('笔', 'b'),
        ('谷', 'g'),
        ('歌', 'g'),
        ('浏', 'l'),
        ('览', 'l'),
        ('器', 'q'),
        ('火', 'h'),
        ('狐', 'h'),
        ('边', 'b'),
        ('缘', 'y'),
        ('安', 'a'),
        ('装', 'z'),
        ('卸', 'x'),
        ('载', 'z'),
        ('更', 'g'),
        ('新', 'x'),
        ('升', 's'),
        ('级', 'j'),
        ('帮', 'b'),
        ('助', 'z'),
        ('关', 'g'),
        ('于', 'y'),
        ('退', 't'),
        ('出', 'c'),
        ('设', 's'),
        ('备', 'b'),
        ('驱', 'q'),
        ('动', 'd'),
        ('印', 'y'),
        ('刷', 's'),
        ('扫', 's'),
        ('描', 'm'),
        ('仪', 'y'),
        ('相', 'x'),
        ('机', 'j'),
        ('摄', 's'),
        ('像', 'x'),
        ('头', 't'),
        ('耳', 'e'),
        ('机', 'j'),
        ('键', 'j'),
        ('盘', 'p'),
        ('鼠', 's'),
        ('标', 'b'),
        ('写', 'x'),
        ('字', 'z'),
        ('板', 'b'),
        ('绘', 'h'),
        ('图', 't'),
        ('编', 'b'),
        ('辑', 'j'),
        ('视', 's'),
        ('觉', 'j'),
        ('工', 'g'),
        ('作', 'z'),
        ('室', 's'),
        ('开', 'k'),
        ('发', 'f'),
        ('者', 'z'),
        ('工', 'g'),
        ('具', 'j'),
        ('终', 'z'),
        ('端', 'd'),
        ('命', 'm'),
        ('令', 'l'),
        ('行', 'x'),
        ('电', 'd'),
        ('子', 'z'),
        ('邮', 'y'),
        ('件', 'j'),
        ('日', 'r'),
        ('历', 'l'),
        ('时', 's'),
        ('钟', 'z'),
        ('天', 't'),
        ('气', 'q'),
        ('地', 'd'),
        ('图', 't'),
        ('导', 'd'),
        ('航', 'h'),
        ('翻', 'f'),
        ('译', 'y'),
        ('词', 'c'),
        ('典', 'd'),
        ('百', 'b'),
        ('科', 'k'),
        ('知', 'z'),
        ('道', 'd'),
        ('学', 'x'),
        ('习', 'x'),
        ('课', 'k'),
        ('堂', 't'),
        ('阅', 'y'),
        ('读', 'd'),
        ('小', 'x'),
        ('说', 's'),
        ('漫', 'm'),
        ('画', 'h'),
        ('动', 'd'),
        ('画', 'h'),
        ('影', 'y'),
        ('视', 's'),
        ('剧', 'j'),
        ('直', 'z'),
        ('播', 'b'),
        ('社', 's'),
        ('交', 'j'),
        ('朋', 'p'),
        ('友', 'y'),
        ('圈', 'q'),
        ('群', 'q'),
        ('组', 'z'),
        ('团', 't'),
        ('队', 'd'),
        ('协', 'x'),
        ('同', 't'),
        ('办', 'b'),
        ('公', 'g'),
        ('表', 'b'),
        ('格', 'g'),
        ('幻', 'h'),
        ('灯', 'd'),
        ('片', 'p'),
        ('演', 'y'),
        ('示', 's'),
        ('文', 'w'),
        ('稿', 'g'),
        ('备', 'b'),
        ('忘', 'w'),
        ('录', 'l'),
        ('待', 'd'),
        ('办', 'b'),
        ('任', 'r'),
        ('务', 'w'),
        ('项', 'x'),
        ('目', 'm'),
        ('代', 'd'),
        ('码', 'm'),
        ('编', 'b'),
        ('程', 'c'),
        ('脚', 'j'),
        ('本', 'b'),
        ('数', 's'),
        ('据', 'j'),
        ('库', 'k'),
        ('服', 'f'),
        ('务', 'w'),
        ('器', 'q'),
        ('虚', 'x'),
        ('拟', 'n'),
        ('机', 'j'),
        ('容', 'r'),
        ('器', 'q'),
        ('安', 'a'),
        ('全', 'q'),
        ('杀', 's'),
        ('毒', 'd'),
        ('防', 'f'),
        ('火', 'h'),
        ('墙', 'q'),
        ('加', 'j'),
        ('密', 'm'),
        ('解', 'j'),
        ('压', 'y'),
        ('压', 'y'),
        ('缩', 's'),
        ('下', 'x'),
        ('载', 'z'),
        ('上', 's'),
        ('传', 'c'),
        ('同', 't'),
        ('步', 'b'),
        ('备', 'b'),
        ('份', 'f'),
        ('恢', 'h'),
        ('复', 'f'),
        ('清', 'q'),
        ('理', 'l'),
        ('优', 'y'),
        ('化', 'h'),
        ('加', 'j'),
        ('速', 's'),
        ('网', 'w'),
        ('络', 'l'),
        ('代', 'd'),
        ('理', 'l'),
        ('节', 'j'),
        ('点', 'd'),
        ('远', 'y'),
        ('程', 'c'),
        ('桌', 'z'),
        ('面', 'm'),
        ('控', 'k'),
        ('制', 'z'),
        ('监', 'j'),
        ('控', 'k'),
        ('录', 'l'),
        ('音', 'y'),
        ('录', 'l'),
        ('像', 'x'),
        ('转', 'z'),
        ('换', 'h'),
        ('格', 'g'),
        ('式', 's'),
        ('播', 'b'),
        ('放', 'f'),
        ('器', 'q'),
        ('媒', 'm'),
        ('体', 't'),
        ('中', 'z'),
        ('心', 'x'),
        ('应', 'y'),
        ('用', 'y'),
        ('商', 's'),
        ('店', 'd'),
        ('市', 's'),
        ('场', 'c'),
        ('更', 'g'),
        ('多', 'd'),
        ('设', 's'),
        ('置', 'z'),
        ('优', 'y'),
        ('选', 'x'),
        ('项', 'x'),
        ('偏', 'p'),
        ('好', 'h'),
        ('配', 'p'),
        ('置', 'z'),
        ('属', 's'),
        ('性', 'x'),
        ('高', 'g'),
        ('级', 'j'),
        ('专', 'z'),
        ('业', 'y'),
        ('版', 'b'),
        ('免', 'm'),
        ('费', 'f'),
        ('版', 'b'),
        ('试', 's'),
        ('用', 'y'),
        ('版', 'b'),
        ('正', 'z'),
        ('式', 's'),
        ('版', 'b'),
        ('中', 'z'),
        ('文', 'w'),
        ('版', 'b'),
        ('简', 'j'),
        ('体', 't'),
        ('繁', 'f'),
        ('体', 't'),
        ('中', 'z'),
        ('国', 'g'),
        ('华', 'h'),
        ('为', 'w'),
        ('小', 'x'),
        ('米', 'm'),
        ('苹', 'p'),
        ('果', 'g'),
        ('微', 'w'),
        ('软', 'r'),
        ('办', 'b'),
        ('公', 'g'),
        ('边', 'b'),
        ('缘', 'y'),
        ('记', 'j'),
        ('事', 's'),
        ('本', 'b'),
        ('画', 'h'),
        ('图', 't'),
        ('计', 'j'),
        ('算', 's'),
        ('器', 'q'),
        ('剪', 'j'),
        ('贴', 't'),
        ('板', 'b'),
        ('文', 'w'),
        ('件', 'j'),
        ('资', 'z'),
        ('源', 'y'),
        ('管', 'g'),
        ('理', 'l'),
        ('器', 'q'),
        ('任', 'r'),
        ('务', 'w'),
        ('管', 'g'),
        ('理', 'l'),
        ('器', 'q'),
        ('控', 'k'),
        ('制', 'z'),
        ('面', 'm'),
        ('板', 'b'),
        ('设', 's'),
        ('置', 'z'),
        ('开', 'k'),
        ('始', 's'),
        ('菜', 'c'),
        ('单', 'd'),
        ('桌', 'z'),
        ('面', 'm'),
        ('快', 'k'),
        ('捷', 'j'),
        ('方', 'f'),
        ('式', 's'),
        ('链', 'l'),
        ('接', 'j'),
        ('浮', 'f'),
        ('光', 'g'),
        ('启', 'q'),
        ('动', 'd'),
        ('器', 'q'),
        ('搜', 's'),
        ('索', 's'),
        ('查', 'c'),
        ('找', 'z'),
        ('打', 'd'),
        ('开', 'k'),
        ('运', 'y'),
        ('行', 'x'),
        ('关', 'g'),
        ('闭', 'b'),
        ('隐', 'y'),
        ('藏', 'c'),
        ('显', 'x'),
        ('示', 's'),
        ('窗', 'c'),
        ('口', 'k'),
        ('界', 'j'),
        ('面', 'm'),
        ('主', 'z'),
        ('题', 't'),
        ('深', 's'),
        ('色', 's'),
        ('浅', 'q'),
        ('色', 's'),
        ('热', 'r'),
        ('键', 'j'),
        ('快', 'k'),
        ('捷', 'j'),
        ('键', 'j'),
        ('绑', 'b'),
        ('定', 'd'),
        ('屏', 'p'),
        ('幕', 'm'),
        ('截', 'j'),
        ('图', 't'),
        ('草', 'c'),
        ('稿', 'g'),
        ('剪', 'j'),
        ('贴', 't'),
        ('历', 'l'),
        ('史', 's'),
    ];
    TABLE.iter().find(|(ch, _)| *ch == c).map(|(_, p)| *p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_matches_substring() {
        let apps = vec![AppEntry {
            name: "Visual Studio Code".into(),
            path: "C:/code.exe".into(),
            keywords: "vscode".into(),
        }];
        let r = filter_apps(&apps, "code");
        assert_eq!(r.len(), 1);
    }

    #[test]
    fn search_matches_keywords() {
        let apps = vec![AppEntry {
            name: "微信".into(),
            path: "C:/WeChat.exe".into(),
            keywords: "wx".into(),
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
    fn pinyin_initials_for_common_chars() {
        let k = build_keywords("微信");
        assert!(k.contains('w') && k.contains('x'), "got {k}");
    }
}
