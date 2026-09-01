//! Labels and search aliases for built-in `ActionId`s.
//! Keep labels in sync with the frontend `ACTION_OPTIONS` list.

use super::model::ActionId;

#[derive(Debug, Clone, Copy)]
pub struct ActionMeta {
    pub id: ActionId,
    pub label: &'static str,
    /// Extra English / alias tokens for unified search.
    pub aliases: &'static str,
}

pub const CATALOG: &[ActionMeta] = &[
    ActionMeta {
        id: ActionId::Clipboard,
        label: "剪贴历史",
        aliases: "clipboard clip paste 剪贴板",
    },
    ActionMeta {
        id: ActionId::Screenshot,
        label: "截图",
        aliases: "screenshot capture 截屏",
    },
    ActionMeta {
        id: ActionId::ScreenshotDelay,
        label: "延迟截图",
        aliases: "delay screenshot timer 延迟 截屏",
    },
    ActionMeta {
        id: ActionId::Draft,
        label: "草稿",
        aliases: "draft note 便签 笔记",
    },
    ActionMeta {
        id: ActionId::SettingsHome,
        label: "设置首页",
        aliases: "settings ms-settings",
    },
    ActionMeta {
        id: ActionId::SettingsNetwork,
        label: "网络和 Internet",
        aliases: "network internet",
    },
    ActionMeta {
        id: ActionId::SettingsWifi,
        label: "WLAN / Wi‑Fi",
        aliases: "wifi wlan wireless",
    },
    ActionMeta {
        id: ActionId::SettingsEthernet,
        label: "以太网",
        aliases: "ethernet lan",
    },
    ActionMeta {
        id: ActionId::SettingsBluetooth,
        label: "蓝牙和其他设备",
        aliases: "bluetooth bt devices",
    },
    ActionMeta {
        id: ActionId::SettingsDisplay,
        label: "显示",
        aliases: "display monitor 分辨率",
    },
    ActionMeta {
        id: ActionId::SettingsSound,
        label: "声音",
        aliases: "sound audio volume 音量",
    },
    ActionMeta {
        id: ActionId::SettingsApps,
        label: "应用和功能",
        aliases: "apps features 卸载",
    },
    ActionMeta {
        id: ActionId::SettingsAbout,
        label: "关于本机",
        aliases: "about pc 系统信息",
    },
    ActionMeta {
        id: ActionId::SettingsUpdate,
        label: "Windows 更新",
        aliases: "update windows-update",
    },
    ActionMeta {
        id: ActionId::SettingsPower,
        label: "电源和睡眠",
        aliases: "power sleep 电池",
    },
    ActionMeta {
        id: ActionId::SettingsPersonalization,
        label: "个性化",
        aliases: "personalization theme wallpaper 壁纸",
    },
    ActionMeta {
        id: ActionId::SettingsPrivacy,
        label: "隐私和安全性",
        aliases: "privacy security",
    },
    ActionMeta {
        id: ActionId::SettingsTime,
        label: "日期和时间",
        aliases: "time date clock 时钟",
    },
    ActionMeta {
        id: ActionId::SettingsStorage,
        label: "存储",
        aliases: "storage disk 磁盘",
    },
    ActionMeta {
        id: ActionId::TaskManager,
        label: "任务管理器",
        aliases: "taskmgr task manager",
    },
    ActionMeta {
        id: ActionId::RecycleBin,
        label: "回收站",
        aliases: "recycle bin trash 垃圾箱",
    },
    ActionMeta {
        id: ActionId::Calculator,
        label: "计算器",
        aliases: "calc calculator",
    },
    ActionMeta {
        id: ActionId::Notepad,
        label: "记事本",
        aliases: "notepad",
    },
    ActionMeta {
        id: ActionId::ControlPanel,
        label: "控制面板",
        aliases: "control panel",
    },
    ActionMeta {
        id: ActionId::Explorer,
        label: "文件资源管理器",
        aliases: "explorer files folder 资源管理器",
    },
];

pub fn all() -> &'static [ActionMeta] {
    CATALOG
}

pub fn label(id: &ActionId) -> &'static str {
    CATALOG
        .iter()
        .find(|a| a.id == *id)
        .map(|a| a.label)
        .unwrap_or("内置操作")
}

pub fn meta(id: &ActionId) -> Option<&'static ActionMeta> {
    CATALOG.iter().find(|a| a.id == *id)
}
