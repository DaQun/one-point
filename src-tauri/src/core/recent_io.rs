use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::core::config_io::config_dir;
use crate::core::model::{
    ActionId, Binding, BindingType, RecentLaunch, RecentLaunchKind, RecentLaunchStore,
};
use crate::AppState;

const MAX_RECENT_ITEMS: usize = 8;

pub fn recent_path() -> PathBuf {
    config_dir().join("recent-launches.json")
}

pub fn load_recent_launches() -> Result<RecentLaunchStore, String> {
    let path = recent_path();
    if !path.exists() {
        return Ok(RecentLaunchStore::default());
    }
    let content = fs::read_to_string(&path).map_err(|e| format!("读取最近记录失败: {e}"))?;
    serde_json::from_str(&content).map_err(|e| format!("最近记录 JSON 无效: {e}"))
}

pub fn save_recent_launches(store: &RecentLaunchStore) -> Result<(), String> {
    let dir = config_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建配置目录失败: {e}"))?;
    let json =
        serde_json::to_string_pretty(store).map_err(|e| format!("序列化最近记录失败: {e}"))?;
    fs::write(recent_path(), json).map_err(|e| format!("写入最近记录失败: {e}"))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn limit_items(items: &mut Vec<RecentLaunch>) {
    if items.len() > MAX_RECENT_ITEMS {
        items.truncate(MAX_RECENT_ITEMS);
    }
}

fn binding_identity(binding: &Binding) -> String {
    format!("binding:{}", binding.key.trim().to_uppercase())
}

fn app_identity(path: &str) -> String {
    format!("app:{}", path.trim().to_lowercase())
}

pub fn binding_recent_launch(binding: &Binding) -> RecentLaunch {
    let title = binding
        .title
        .trim()
        .chars()
        .next()
        .map(|_| binding.title.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| binding.key.trim().to_string());
    let detail = match binding.binding_type {
        BindingType::App | BindingType::Folder => binding
            .path
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_default(),
        BindingType::Url => binding
            .url
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_default(),
        BindingType::Action => binding
            .action
            .as_ref()
            .map(action_label)
            .unwrap_or_else(|| "内置操作".to_string()),
    };

    RecentLaunch {
        kind: RecentLaunchKind::Binding,
        title,
        detail,
        key: Some(binding.key.clone()),
        path: binding.path.clone(),
        binding_type: Some(binding.binding_type.clone()),
        action: binding.action.clone(),
        launched_at: now_ms(),
    }
}

pub fn app_recent_launch(name: Option<&str>, path: &str) -> RecentLaunch {
    let title = name
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| {
            std::path::Path::new(path)
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| path.to_string());

    RecentLaunch {
        kind: RecentLaunchKind::App,
        title,
        detail: path.trim().to_string(),
        key: None,
        path: Some(path.trim().to_string()),
        binding_type: None,
        action: None,
        launched_at: now_ms(),
    }
}

fn action_label(action: &ActionId) -> String {
    match action {
        ActionId::Clipboard => "剪贴板".to_string(),
        ActionId::Screenshot => "截图".to_string(),
        ActionId::Draft => "草稿".to_string(),
        ActionId::SettingsHome => "设置首页".to_string(),
        ActionId::SettingsNetwork => "网络设置".to_string(),
        ActionId::SettingsWifi => "Wi-Fi".to_string(),
        ActionId::SettingsEthernet => "以太网".to_string(),
        ActionId::SettingsBluetooth => "蓝牙".to_string(),
        ActionId::SettingsDisplay => "显示".to_string(),
        ActionId::SettingsSound => "声音".to_string(),
        ActionId::SettingsApps => "应用".to_string(),
        ActionId::SettingsAbout => "关于".to_string(),
        ActionId::SettingsUpdate => "更新".to_string(),
        ActionId::SettingsPower => "电源".to_string(),
        ActionId::SettingsPersonalization => "个性化".to_string(),
        ActionId::SettingsPrivacy => "隐私".to_string(),
        ActionId::SettingsTime => "时间".to_string(),
        ActionId::SettingsStorage => "存储".to_string(),
        ActionId::TaskManager => "任务管理器".to_string(),
        ActionId::RecycleBin => "回收站".to_string(),
        ActionId::Calculator => "计算器".to_string(),
        ActionId::Notepad => "记事本".to_string(),
        ActionId::ControlPanel => "控制面板".to_string(),
        ActionId::Explorer => "资源管理器".to_string(),
    }
}

fn recent_identity(item: &RecentLaunch) -> String {
    match item.kind {
        RecentLaunchKind::Binding => binding_identity(&Binding {
            key: item.key.clone().unwrap_or_default(),
            binding_type: item.binding_type.clone().unwrap_or(BindingType::Action),
            path: item.path.clone(),
            url: None,
            action: item.action.clone(),
            title: item.title.clone(),
        }),
        RecentLaunchKind::App => app_identity(item.path.as_deref().unwrap_or(&item.title)),
    }
}

pub fn record_recent_launch(state: &AppState, item: RecentLaunch) -> Result<(), String> {
    let mut guard = state
        .recent
        .lock()
        .map_err(|e| format!("最近记录锁失败: {e}"))?;
    let identity = recent_identity(&item);
    guard
        .items
        .retain(|existing| recent_identity(existing) != identity);
    guard.items.insert(0, item);
    limit_items(&mut guard.items);
    save_recent_launches(&guard)
}

pub fn recent_items(store: &RecentLaunchStore, limit: usize) -> Vec<RecentLaunch> {
    store.items.iter().take(limit).cloned().collect()
}
