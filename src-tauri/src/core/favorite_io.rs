use std::fs;
use std::path::PathBuf;

use crate::core::config_io::config_dir;
use crate::core::model::{RecentLaunch, RecentLaunchKind, RecentLaunchStore};

const MAX_FAVORITE_ITEMS: usize = 12;

pub fn favorite_path() -> PathBuf {
    config_dir().join("favorites.json")
}

pub fn load_favorites() -> Result<RecentLaunchStore, String> {
    let path = favorite_path();
    if !path.exists() {
        return Ok(RecentLaunchStore::default());
    }
    let content = fs::read_to_string(&path).map_err(|e| format!("读取收藏夹失败: {e}"))?;
    serde_json::from_str(&content).map_err(|e| format!("收藏夹 JSON 无效: {e}"))
}

pub fn save_favorites(store: &RecentLaunchStore) -> Result<(), String> {
    let dir = config_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建配置目录失败: {e}"))?;
    let json = serde_json::to_string_pretty(store).map_err(|e| format!("序列化收藏夹失败: {e}"))?;
    fs::write(favorite_path(), json).map_err(|e| format!("写入收藏夹失败: {e}"))
}

fn limit_items(items: &mut Vec<RecentLaunch>) {
    if items.len() > MAX_FAVORITE_ITEMS {
        items.truncate(MAX_FAVORITE_ITEMS);
    }
}

fn favorite_identity(item: &RecentLaunch) -> String {
    match item.kind {
        RecentLaunchKind::Binding => format!(
            "binding:{}:{}:{:?}:{:?}",
            item.key.as_deref().unwrap_or("").trim().to_uppercase(),
            item.path.as_deref().unwrap_or("").trim(),
            item.binding_type,
            item.action
        ),
        RecentLaunchKind::App => format!("app:{}", item.path.as_deref().unwrap_or("").trim()),
    }
}

pub fn list_favorites(store: &RecentLaunchStore, limit: usize) -> Vec<RecentLaunch> {
    store.items.iter().take(limit).cloned().collect()
}

pub fn toggle_favorite(store: &mut RecentLaunchStore, item: RecentLaunch) -> bool {
    let identity = favorite_identity(&item);
    if let Some(idx) = store
        .items
        .iter()
        .position(|existing| favorite_identity(existing) == identity)
    {
        store.items.remove(idx);
        false
    } else {
        store.items.insert(0, item);
        limit_items(&mut store.items);
        true
    }
}

pub fn is_favorite(store: &RecentLaunchStore, item: &RecentLaunch) -> bool {
    let identity = favorite_identity(item);
    store
        .items
        .iter()
        .any(|existing| favorite_identity(existing) == identity)
}
