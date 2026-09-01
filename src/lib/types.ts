/** Types aligned with Rust `core::model` JSON (serde snake_case / type rename). */

export type BindingType = "app" | "folder" | "url" | "action";

/** Keep in sync with Rust `ActionId` (serde snake_case). */
export type ActionId =
  | "clipboard"
  | "screenshot"
  | "screenshot_delay"
  | "draft"
  | "settings_home"
  | "settings_network"
  | "settings_wifi"
  | "settings_ethernet"
  | "settings_bluetooth"
  | "settings_display"
  | "settings_sound"
  | "settings_apps"
  | "settings_about"
  | "settings_update"
  | "settings_power"
  | "settings_personalization"
  | "settings_privacy"
  | "settings_time"
  | "settings_storage"
  | "task_manager"
  | "recycle_bin"
  | "calculator"
  | "notepad"
  | "control_panel"
  | "explorer";

export interface Binding {
  key: string;
  type: BindingType;
  path?: string | null;
  url?: string | null;
  action?: ActionId | null;
  title: string;
}

export interface HotkeySettings {
  summon: string;
  direct_modifier: string;
}

export interface GeneralSettings {
  clipboard_limit: number;
  screenshot_dir: string;
  launch_on_startup: boolean;
  /** Panel stays above other windows while visible. Default true. */
  panel_always_on_top?: boolean;
  /** Extra folders scanned for .lnk / .exe in unified search. */
  search_scan_dirs?: string[];
  /** Hide panel when it loses focus. Default true. */
  hide_on_blur?: boolean;
  /** Process exe names whose clipboard changes are not recorded. */
  clipboard_ignore_apps?: string[];
  /** "auto" pastes back to the previous app; "copy_only" only updates the clipboard. */
  clipboard_paste_mode?: string;
  /** Check the update feed for a newer version at startup. Default true. */
  auto_check_updates?: boolean;
  /** Screenshot confirm action: "copy" = copy only, "copy_save" = also save. */
  screenshot_confirm_action?: string;
}

export interface AppConfig {
  version: number;
  hotkeys: HotkeySettings;
  theme: string;
  /** UI accent color "#rrggbb"; empty = follow the theme default. */
  accent?: string;
  bindings: Binding[];
  settings: GeneralSettings;
}

export type RecentLaunchKind = "binding" | "app";

export interface RecentLaunch {
  kind: RecentLaunchKind;
  title: string;
  detail: string;
  key?: string | null;
  path?: string | null;
  binding_type?: BindingType | null;
  action?: ActionId | null;
  launched_at: number;
}

/** Mirrors `AppConfig::default_v1()` on the Rust side. */
export function defaultAppConfigV1(): AppConfig {
  return {
    version: 1,
    hotkeys: {
      summon: "Alt+Space",
      direct_modifier: "Ctrl",
    },
    theme: "system",
    accent: "",
    bindings: [],
    settings: {
      clipboard_limit: 100,
      screenshot_dir: "",
      launch_on_startup: false,
      panel_always_on_top: true,
      search_scan_dirs: [],
      hide_on_blur: true,
      clipboard_ignore_apps: [
        "1password.exe",
        "bitwarden.exe",
        "keepass.exe",
        "keepassxc.exe",
        "lastpass.exe",
        "enpass.exe",
        "dashlane.exe",
        "mstsc.exe",
        "msrdc.exe",
        "rustdesk.exe",
      ],
      clipboard_paste_mode: "auto",
      auto_check_updates: true,
    },
  };
}
