use std::collections::HashSet;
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
        RecentLaunchKind::Binding => {
            let key = item.key.as_deref().unwrap_or("").trim().to_uppercase();
            if !key.is_empty() {
                return format!("binding:{key}");
            }
            format!("binding::{:?}:{:?}", item.binding_type, item.action)
        }
        RecentLaunchKind::App => format!(
            "app:{}",
            item.path.as_deref().unwrap_or("").trim().to_lowercase()
        ),
    }
}

/// Drop later copies of the same binding key / app path. Returns true if anything changed.
pub fn compact_favorites(store: &mut RecentLaunchStore) -> bool {
    let before = store.items.len();
    let mut seen = HashSet::new();
    store.items.retain(|item| seen.insert(favorite_identity(item)));
    store.items.len() != before
}

pub fn list_favorites(store: &RecentLaunchStore, limit: usize) -> Vec<RecentLaunch> {
    store.items.iter().take(limit).cloned().collect()
}

pub fn toggle_favorite(store: &mut RecentLaunchStore, item: RecentLaunch) -> bool {
    let identity = favorite_identity(&item);
    let existed = store
        .items
        .iter()
        .any(|existing| favorite_identity(existing) == identity);
    if existed {
        store
            .items
            .retain(|existing| favorite_identity(existing) != identity);
        false
    } else {
        store.items.insert(0, item);
        compact_favorites(store);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::{ActionId, BindingType};

    fn binding(key: &str, action: ActionId) -> RecentLaunch {
        RecentLaunch {
            kind: RecentLaunchKind::Binding,
            title: "网络和 Internet".into(),
            detail: "settings".into(),
            key: Some(key.into()),
            path: None,
            binding_type: Some(BindingType::Action),
            action: Some(action),
            launched_at: 1,
        }
    }

    #[test]
    fn toggling_same_key_unfavorites_regardless_of_action() {
        let mut store = RecentLaunchStore::default();
        assert!(toggle_favorite(
            &mut store,
            binding("I", ActionId::SettingsAbout)
        ));
        assert_eq!(store.items.len(), 1);
        let off = toggle_favorite(&mut store, binding("I", ActionId::SettingsNetwork));
        assert!(!off);
        assert!(store.items.is_empty());
    }

    #[test]
    fn unfavorite_removes_every_copy_of_the_key() {
        let mut store = RecentLaunchStore {
            items: vec![
                binding("I", ActionId::SettingsNetwork),
                binding("I", ActionId::SettingsAbout),
                binding("U", ActionId::SettingsWifi),
            ],
        };
        compact_favorites(&mut store);
        assert_eq!(store.items.len(), 2);

        let off = toggle_favorite(&mut store, binding("I", ActionId::SettingsNetwork));
        assert!(!off);
        assert_eq!(store.items.len(), 1);
        assert_eq!(store.items[0].key.as_deref(), Some("U"));
    }
}
