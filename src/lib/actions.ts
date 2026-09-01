/** Built-in actions — keep in sync with Rust `ActionId` (serde snake_case). */

import type { ActionId } from "./types";

export type ActionGroupId = "app" | "settings" | "system";

export interface ActionOption {
  id: ActionId;
  label: string;
  /** Short description shown in the bind wizard. */
  desc?: string;
  group: ActionGroupId;
  /** Emoji / short glyph for key cells. */
  glyph: string;
}

export const ACTION_GROUPS: { id: ActionGroupId; label: string }[] = [
  { id: "app", label: "一点" },
  { id: "settings", label: "Windows 设置" },
  { id: "system", label: "系统工具" },
];

export const ACTION_OPTIONS: readonly ActionOption[] = [
  // 一点
  { id: "clipboard", label: "剪贴历史", group: "app", glyph: "📋" },
  { id: "screenshot", label: "截图", group: "app", glyph: "📷" },
  {
    id: "screenshot_delay",
    label: "延迟截图",
    desc: "3 秒后冻结画面，可先打开菜单 / tooltip",
    group: "app",
    glyph: "⏱",
  },
  { id: "draft", label: "草稿", group: "app", glyph: "Aa" },
  // Windows 设置
  {
    id: "settings_home",
    label: "设置首页",
    desc: "ms-settings:",
    group: "settings",
    glyph: "⚙",
  },
  {
    id: "settings_network",
    label: "网络和 Internet",
    desc: "ms-settings:network",
    group: "settings",
    glyph: "🌐",
  },
  {
    id: "settings_wifi",
    label: "WLAN / Wi‑Fi",
    desc: "ms-settings:network-wifi",
    group: "settings",
    glyph: "📶",
  },
  {
    id: "settings_ethernet",
    label: "以太网",
    desc: "ms-settings:network-ethernet",
    group: "settings",
    glyph: "🔌",
  },
  {
    id: "settings_bluetooth",
    label: "蓝牙和其他设备",
    desc: "ms-settings:bluetooth",
    group: "settings",
    glyph: "🅱",
  },
  {
    id: "settings_display",
    label: "显示",
    desc: "ms-settings:display",
    group: "settings",
    glyph: "🖥",
  },
  {
    id: "settings_sound",
    label: "声音",
    desc: "ms-settings:sound",
    group: "settings",
    glyph: "🔊",
  },
  {
    id: "settings_apps",
    label: "应用和功能",
    desc: "ms-settings:appsfeatures",
    group: "settings",
    glyph: "📦",
  },
  {
    id: "settings_about",
    label: "关于本机",
    desc: "ms-settings:about",
    group: "settings",
    glyph: "ℹ",
  },
  {
    id: "settings_update",
    label: "Windows 更新",
    desc: "ms-settings:windowsupdate",
    group: "settings",
    glyph: "⬇",
  },
  {
    id: "settings_power",
    label: "电源和睡眠",
    desc: "powercfg.cpl",
    group: "settings",
    glyph: "🔋",
  },
  {
    id: "settings_personalization",
    label: "个性化",
    desc: "ms-settings:personalization",
    group: "settings",
    glyph: "🎨",
  },
  {
    id: "settings_privacy",
    label: "隐私和安全性",
    desc: "ms-settings:privacy",
    group: "settings",
    glyph: "🔒",
  },
  {
    id: "settings_time",
    label: "日期和时间",
    desc: "ms-settings:dateandtime",
    group: "settings",
    glyph: "🕐",
  },
  {
    id: "settings_storage",
    label: "存储",
    desc: "ms-settings:storagesense",
    group: "settings",
    glyph: "💾",
  },
  // 系统工具
  { id: "task_manager", label: "任务管理器", group: "system", glyph: "📊" },
  { id: "recycle_bin", label: "回收站", group: "system", glyph: "🗑" },
  { id: "calculator", label: "计算器", group: "system", glyph: "🔢" },
  { id: "notepad", label: "记事本", group: "system", glyph: "📝" },
  { id: "control_panel", label: "控制面板", group: "system", glyph: "🛠" },
  { id: "explorer", label: "文件资源管理器", group: "system", glyph: "📂" },
] as const;

const BY_ID = new Map(ACTION_OPTIONS.map((a) => [a.id, a]));

export function actionLabel(id: ActionId | null | undefined): string {
  if (!id) return "";
  return BY_ID.get(id)?.label ?? id;
}

export function actionGlyph(id: ActionId | null | undefined): string {
  if (!id) return "⚡";
  return BY_ID.get(id)?.glyph ?? "⚡";
}

export function actionsInGroup(group: ActionGroupId): ActionOption[] {
  return ACTION_OPTIONS.filter((a) => a.group === group);
}
