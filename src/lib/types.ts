/** Types aligned with Rust `core::model` JSON (serde snake_case / type rename). */

export type BindingType = "app" | "folder" | "url" | "action";

export type ActionId = "clipboard" | "screenshot" | "draft";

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
}

export interface AppConfig {
  version: number;
  hotkeys: HotkeySettings;
  theme: string;
  bindings: Binding[];
  settings: GeneralSettings;
}

/** Mirrors `AppConfig::default_v1()` on the Rust side. */
export function defaultAppConfigV1(): AppConfig {
  return {
    version: 1,
    hotkeys: {
      summon: "Ctrl+Space",
      direct_modifier: "Ctrl",
    },
    theme: "system",
    bindings: [],
    settings: {
      clipboard_limit: 100,
      screenshot_dir: "",
      launch_on_startup: false,
      panel_always_on_top: true,
    },
  };
}
