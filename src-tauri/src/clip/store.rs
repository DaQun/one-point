//! Clipboard history store: JSON meta + image files under a data directory.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Kind of clipboard entry.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ClipKind {
    Text,
    Image,
    File,
}

/// One clipboard history item (newest-first in store list).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClipItem {
    pub id: String,
    pub kind: ClipKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_paths: Option<Vec<String>>,
    pub created_at: i64,
    pub favorite: bool,
    /// Content fingerprint for consecutive-duplicate skip.
    #[serde(default)]
    pub content_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ClipPersist {
    items: Vec<ClipItem>,
}

/// On-disk + in-memory clipboard history.
pub struct ClipStore {
    dir: PathBuf,
    limit: usize,
    items: Vec<ClipItem>,
}

impl ClipStore {
    /// Open (or create) store under `dir`. `limit` is max items (min 1).
    pub fn open(dir: impl AsRef<Path>, limit: usize) -> Result<Self, String> {
        let dir = dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir).map_err(|e| format!("创建剪贴目录失败: {e}"))?;
        let limit = limit.max(1);
        let mut store = Self {
            dir,
            limit,
            items: Vec::new(),
        };
        store.load()?;
        Ok(store)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    pub fn set_limit(&mut self, limit: usize) {
        self.limit = limit.max(1);
    }

    fn meta_path(&self) -> PathBuf {
        self.dir.join("clipboard.json")
    }

    fn load(&mut self) -> Result<(), String> {
        let path = self.meta_path();
        if !path.exists() {
            self.items.clear();
            return Ok(());
        }
        let content = fs::read_to_string(&path).map_err(|e| format!("读取剪贴历史失败: {e}"))?;
        let persist: ClipPersist =
            serde_json::from_str(&content).map_err(|e| format!("解析剪贴历史失败: {e}"))?;
        self.items = persist.items;
        Ok(())
    }

    fn save(&self) -> Result<(), String> {
        let persist = ClipPersist {
            items: self.items.clone(),
        };
        let json = serde_json::to_string_pretty(&persist)
            .map_err(|e| format!("序列化剪贴历史失败: {e}"))?;
        fs::write(self.meta_path(), json).map_err(|e| format!("写入剪贴历史失败: {e}"))
    }

    /// All items, newest first.
    pub fn list_all(&self) -> &[ClipItem] {
        &self.items
    }

    /// Filter + optional text query (case-insensitive substring on text only).
    pub fn list(&self, filter: &str, query: &str) -> Vec<ClipItem> {
        let q = query.trim().to_lowercase();
        let filter = filter.trim().to_lowercase();
        self.items
            .iter()
            .filter(|item| match filter.as_str() {
                "" | "all" => true,
                "text" => item.kind == ClipKind::Text,
                "image" => item.kind == ClipKind::Image,
                "file" => item.kind == ClipKind::File,
                "favorite" => item.favorite,
                _ => true,
            })
            .filter(|item| {
                if q.is_empty() {
                    return true;
                }
                item.text
                    .as_ref()
                    .map(|t| t.to_lowercase().contains(&q))
                    .unwrap_or(false)
            })
            .cloned()
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<&ClipItem> {
        self.items.iter().find(|i| i.id == id)
    }

    /// Insert text at front. Skips if identical to newest. Returns whether inserted.
    pub fn push_text(&mut self, text: &str) -> Result<bool, String> {
        let hash = hash_str(&format!("text:{text}"));
        if self.is_dup(&hash) {
            return Ok(false);
        }
        let item = ClipItem {
            id: new_id(),
            kind: ClipKind::Text,
            text: Some(text.to_string()),
            image_path: None,
            file_paths: None,
            created_at: now_secs(),
            favorite: false,
            content_hash: hash,
        };
        self.insert(item)
    }

    /// Store PNG bytes as `{id}.png` and insert. Skips if hash matches newest.
    pub fn push_image_png_bytes(&mut self, png: &[u8]) -> Result<bool, String> {
        let hash = hash_bytes(b"image:", png);
        if self.is_dup(&hash) {
            return Ok(false);
        }
        let id = new_id();
        let file_name = format!("{id}.png");
        let path = self.dir.join(&file_name);
        fs::write(&path, png).map_err(|e| format!("保存剪贴图片失败: {e}"))?;
        let item = ClipItem {
            id,
            kind: ClipKind::Image,
            text: None,
            image_path: Some(path.to_string_lossy().into_owned()),
            file_paths: None,
            created_at: now_secs(),
            favorite: false,
            content_hash: hash,
        };
        self.insert(item)
    }

    /// Insert file-list entry. Skips if same paths as newest.
    pub fn push_files(&mut self, paths: &[String]) -> Result<bool, String> {
        if paths.is_empty() {
            return Ok(false);
        }
        let joined = paths.join("\n");
        let hash = hash_str(&format!("file:{joined}"));
        if self.is_dup(&hash) {
            return Ok(false);
        }
        let item = ClipItem {
            id: new_id(),
            kind: ClipKind::File,
            text: Some(joined),
            image_path: None,
            file_paths: Some(paths.to_vec()),
            created_at: now_secs(),
            favorite: false,
            content_hash: hash,
        };
        self.insert(item)
    }

    pub fn toggle_favorite(&mut self, id: &str) -> Result<bool, String> {
        let item = self
            .items
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or_else(|| format!("未找到剪贴项: {id}"))?;
        item.favorite = !item.favorite;
        let fav = item.favorite;
        self.save()?;
        Ok(fav)
    }

    pub fn delete(&mut self, id: &str) -> Result<(), String> {
        let pos = self
            .items
            .iter()
            .position(|i| i.id == id)
            .ok_or_else(|| format!("未找到剪贴项: {id}"))?;
        let removed = self.items.remove(pos);
        self.remove_image_file(&removed);
        self.save()
    }

    /// Clear non-favorites only when `keep_favorites` is true; otherwise clear all.
    pub fn clear(&mut self, keep_favorites: bool) -> Result<(), String> {
        let removed: Vec<ClipItem> = if keep_favorites {
            let (keep, drop): (Vec<_>, Vec<_>) = self.items.drain(..).partition(|i| i.favorite);
            self.items = keep;
            drop
        } else {
            self.items.drain(..).collect()
        };
        for item in &removed {
            if let Some(ref p) = item.image_path {
                let _ = fs::remove_file(p);
            }
        }
        self.save()
    }

    fn is_dup(&self, hash: &str) -> bool {
        self.items
            .first()
            .map(|n| n.content_hash == hash)
            .unwrap_or(false)
    }

    fn insert(&mut self, item: ClipItem) -> Result<bool, String> {
        self.items.insert(0, item);
        self.evict_if_needed()?;
        self.save()?;
        Ok(true)
    }

    /// Drop oldest non-favorite until `len <= limit`. Favorites are never auto-evicted.
    fn evict_if_needed(&mut self) -> Result<(), String> {
        while self.items.len() > self.limit {
            let Some(idx) = self
                .items
                .iter()
                .enumerate()
                .rev()
                .find(|(_, i)| !i.favorite)
                .map(|(i, _)| i)
            else {
                // All remaining over-limit items are favorites — stop.
                break;
            };
            let removed = self.items.remove(idx);
            self.remove_image_file(&removed);
        }
        Ok(())
    }

    fn remove_image_file(&self, item: &ClipItem) {
        if let Some(ref p) = item.image_path {
            let _ = fs::remove_file(p);
        }
    }
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn new_id() -> String {
    // Time + random-ish counter from address entropy; no uuid dep required.
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{t:x}")
}

fn hash_str(s: &str) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    format!("{:016x}", h.finish())
}

fn hash_bytes(prefix: &[u8], data: &[u8]) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    prefix.hash(&mut h);
    data.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Default store directory: `%APPDATA%\OnePoint\clipboard\`.
pub fn default_clip_dir() -> PathBuf {
    crate::core::config_io::config_dir().join("clipboard")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_oldest_non_favorite() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ClipStore::open(dir.path(), 2).unwrap();
        store.push_text("a").unwrap();
        store.push_text("b").unwrap();
        // list_all is newest-first: [b, a]
        assert_eq!(store.list_all().len(), 2);
        assert_eq!(store.list_all()[0].text.as_deref(), Some("b"));
        // favorite newest "b"
        store
            .toggle_favorite(&store.list_all()[0].id.clone())
            .unwrap();
        store.push_text("c").unwrap();
        // limit 2: should evict non-favorite "a", keep favorite "b" and new "c"
        let texts: Vec<_> = store
            .list_all()
            .iter()
            .map(|i| i.text.clone().unwrap_or_default())
            .collect();
        assert_eq!(store.list_all().len(), 2);
        assert!(
            texts.contains(&"b".to_string()),
            "favorite b kept: {texts:?}"
        );
        assert!(texts.contains(&"c".to_string()), "new c present: {texts:?}");
        assert!(
            !texts.contains(&"a".to_string()),
            "old a evicted: {texts:?}"
        );
        assert!(
            store
                .list_all()
                .iter()
                .any(|i| i.text.as_deref() == Some("b") && i.favorite),
            "b still favorite"
        );
    }

    #[test]
    fn skips_duplicate_newest_text() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ClipStore::open(dir.path(), 10).unwrap();
        assert!(store.push_text("same").unwrap());
        assert!(!store.push_text("same").unwrap());
        assert_eq!(store.list_all().len(), 1);
    }

    #[test]
    fn list_filter_and_query() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ClipStore::open(dir.path(), 10).unwrap();
        store.push_text("Hello World").unwrap();
        store.push_text("other").unwrap();
        store.push_files(&["C:\\a.txt".into()]).unwrap();
        assert_eq!(store.list("text", "").len(), 2);
        assert_eq!(store.list("file", "").len(), 1);
        assert_eq!(store.list("all", "hello").len(), 1);
    }
}
