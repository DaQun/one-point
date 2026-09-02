import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import { open, save } from "@tauri-apps/plugin-dialog";
import { eventToHotkeyString, eventToModifierString } from "../lib/hotkeyCapture";
import { ACCENT_PRESETS, applyAccent, applyAppearance, applyTheme } from "../lib/appearance";
import type { AppConfig } from "../lib/types";
import { defaultAppConfigV1 } from "../lib/types";

type CaptureMode = "summon" | "directMod" | null;
type SettingsSection =
  | "hotkeys"
  | "appearance"
  | "screenshot"
  | "clipboard"
  | "search"
  | "window"
  | "about";

const SETTINGS_NAV: { id: SettingsSection; label: string }[] = [
  { id: "hotkeys", label: "热键" },
  { id: "appearance", label: "外观" },
  { id: "screenshot", label: "截图" },
  { id: "clipboard", label: "剪贴板" },
  { id: "search", label: "搜索" },
  { id: "window", label: "窗口" },
  { id: "about", label: "关于" },
];

function SettingsIcon({ name }: { name: SettingsSection }) {
  const common = {
    viewBox: "0 0 24 24",
    width: 18,
    height: 18,
    fill: "none",
    stroke: "currentColor",
    strokeWidth: 1.75,
    strokeLinecap: "round" as const,
    strokeLinejoin: "round" as const,
    "aria-hidden": true as const,
  };
  switch (name) {
    case "hotkeys":
      return (
        <svg {...common}>
          <rect x="2" y="7" width="20" height="12" rx="2" />
          <path d="M6 11h.01M10 11h.01M14 11h.01M18 11h.01M8 15h8" />
        </svg>
      );
    case "appearance":
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="8" />
          <path d="M12 4v16A8 8 0 0 0 12 4z" />
        </svg>
      );
    case "screenshot":
      return (
        <svg {...common}>
          <path d="M4 8V6a2 2 0 0 1 2-2h2M16 4h2a2 2 0 0 1 2 2v2M20 16v2a2 2 0 0 1-2 2h-2M8 20H6a2 2 0 0 1-2-2v-2" />
          <circle cx="12" cy="12" r="3" />
        </svg>
      );
    case "clipboard":
      return (
        <svg {...common}>
          <rect x="6" y="4" width="12" height="16" rx="2" />
          <path d="M9 4.5h6M9 10h6M9 14h4" />
        </svg>
      );
    case "search":
      return (
        <svg {...common}>
          <circle cx="11" cy="11" r="6" />
          <path d="M16 16l4 4" />
        </svg>
      );
    case "window":
      return (
        <svg {...common}>
          <rect x="3" y="5" width="18" height="14" rx="2" />
          <path d="M3 9h18" />
        </svg>
      );
    case "about":
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="9" />
          <path d="M12 11v6M12 8h.01" />
        </svg>
      );
  }
}

function StatusMark({ kind }: { kind: "ok" | "conflict" | "reserved" }) {
  const common = {
    viewBox: "0 0 16 16",
    width: 14,
    height: 14,
    "aria-hidden": true as const,
  };
  if (kind === "ok") {
    return (
      <svg {...common} fill="none" stroke="currentColor" strokeWidth="2">
        <path d="M3 8.5 6.5 12 13 4.5" />
      </svg>
    );
  }
  if (kind === "reserved") {
    return (
      <svg {...common} fill="none" stroke="currentColor" strokeWidth="2">
        <circle cx="8" cy="8" r="6" />
        <path d="M8 5v4M8 11h.01" />
      </svg>
    );
  }
  return (
    <svg {...common} fill="none" stroke="currentColor" strokeWidth="2">
      <path d="M4 4l8 8M12 4l-8 8" />
    </svg>
  );
}

function SwitchRow({
  checked,
  onChange,
  title,
  description,
  disabled,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  title: string;
  description?: string;
  disabled?: boolean;
}) {
  const id = useId();
  const descId = `${id}-desc`;
  return (
    <div className="settings-switch">
      <div className="settings-switch__copy">
        <label htmlFor={id} className="settings-switch__title">
          {title}
        </label>
        {description ? (
          <p className="settings-switch__desc" id={descId}>
            {description}
          </p>
        ) : null}
      </div>
      <input
        id={id}
        type="checkbox"
        role="switch"
        aria-checked={checked}
        aria-describedby={description ? descId : undefined}
        checked={checked}
        disabled={disabled}
        onChange={(e) => onChange(e.target.checked)}
      />
    </div>
  );
}

function Segmented<T extends string>({
  value,
  options,
  onChange,
  label,
  disabled,
}: {
  value: T;
  options: readonly { id: T; label: string }[];
  onChange: (id: T) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <div className="settings-seg" role="radiogroup" aria-label={label}>
      {options.map((opt) => (
        <button
          key={opt.id}
          type="button"
          role="radio"
          aria-checked={value === opt.id}
          className={`settings-seg__btn${value === opt.id ? " is-active" : ""}`}
          disabled={disabled}
          onClick={() => {
            if (opt.id !== value) onChange(opt.id);
          }}
        >
          {opt.label}
        </button>
      ))}
    </div>
  );
}

function Field({
  id,
  label,
  hint,
  children,
}: {
  id?: string;
  label: string;
  hint?: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="settings-field">
      {id ? (
        <label htmlFor={id}>{label}</label>
      ) : (
        <span className="settings-field__label">{label}</span>
      )}
      {children}
      {hint ? <p className="settings-hint">{hint}</p> : null}
    </div>
  );
}

interface HotkeyCheckItem {
  combo: string;
  kind: string;
  ok: boolean;
  note?: string | null;
  reason?: string | null;
}

interface HotkeyCheckReport {
  items: HotkeyCheckItem[];
  conflicts: number;
}

export interface SettingsPageProps {
  onBack: () => void;
  onSuppressBlurHideChange?: (suppress: boolean) => void;
  onHideOnBlurChange?: (enabled: boolean) => void;
}

function errMsg(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}

function describeHotkeyReport(report: HotkeyCheckReport, okText: string): string {
  if (report.conflicts === 0) return okText;
  const reserved = report.items.filter((i) => i.reason === "reserved").length;
  const blocked = report.items.filter((i) => !i.ok && i.reason !== "reserved").length;
  const parts: string[] = [];
  if (blocked > 0) parts.push(`${blocked} 个被占用`);
  if (reserved > 0) parts.push(`${reserved} 个系统保留未注册直达`);
  return parts.length > 0 ? `${parts.join("，")}，其余已生效` : okText;
}

/** Parse the ignore-list textarea: one exe name per line. */
function parseIgnoreApps(text: string): string[] {
  return text
    .split(/\r?\n/)
    .map((s) => s.trim())
    .filter((s) => s.length > 0);
}

export function SettingsPage({
  onBack,
  onSuppressBlurHideChange,
  onHideOnBlurChange,
}: SettingsPageProps) {
  const [config, setConfig] = useState<AppConfig>(defaultAppConfigV1);
  const [summon, setSummon] = useState("Alt+Space");
  const [directModifier, setDirectModifier] = useState("Ctrl");
  const [theme, setTheme] = useState("system");
  const [screenshotDir, setScreenshotDir] = useState("");
  const [clipboardLimit, setClipboardLimit] = useState(100);
  const [launchOnStartup, setLaunchOnStartup] = useState(false);
  const [panelAlwaysOnTop, setPanelAlwaysOnTop] = useState(true);
  const [searchScanDirs, setSearchScanDirs] = useState<string[]>([]);
  const [hideOnBlur, setHideOnBlur] = useState(true);
  const [clipboardIgnoreApps, setClipboardIgnoreApps] = useState("");
  const [clipboardPasteMode, setClipboardPasteMode] = useState("auto");
  const [shotConfirmAction, setShotConfirmAction] = useState("copy");
  const [accent, setAccent] = useState("");
  const [appVersion, setAppVersion] = useState("");
  const [hotkeyCheck, setHotkeyCheck] = useState<HotkeyCheckReport | null>(null);
  const [checkingHotkeys, setCheckingHotkeys] = useState(false);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [capturing, setCapturing] = useState<CaptureMode>(null);
  const [section, setSection] = useState<SettingsSection>("hotkeys");
  const captureRef = useRef<CaptureMode>(null);
  captureRef.current = capturing;

  useEffect(() => {
    if (section !== "hotkeys") setCapturing(null);
  }, [section]);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const cfg = await invoke<AppConfig>("get_config");
      setConfig(cfg);
      setSummon(cfg.hotkeys.summon);
      setDirectModifier(cfg.hotkeys.direct_modifier);
      setTheme(cfg.theme || "system");
      setScreenshotDir(cfg.settings.screenshot_dir ?? "");
      setClipboardLimit(cfg.settings.clipboard_limit ?? 100);
      setPanelAlwaysOnTop(cfg.settings.panel_always_on_top !== false);
      setSearchScanDirs(cfg.settings.search_scan_dirs ?? []);
      setHideOnBlur(cfg.settings.hide_on_blur !== false);
      setClipboardIgnoreApps((cfg.settings.clipboard_ignore_apps ?? []).join("\n"));
      setClipboardPasteMode(cfg.settings.clipboard_paste_mode || "auto");
      setShotConfirmAction(cfg.settings.screenshot_confirm_action || "copy");
      setAccent(cfg.accent || "");
      // Prefer live registry value when available; fall back to config.
      try {
        const reg = await invoke<boolean>("get_launch_on_startup");
        setLaunchOnStartup(reg);
      } catch {
        setLaunchOnStartup(cfg.settings.launch_on_startup);
      }
      applyAppearance(cfg.theme || "system", cfg.accent || "");
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  // An occupied combo is invisible unless the user hunts for 检测冲突, so probe on open.
  useEffect(() => {
    let cancelled = false;
    void invoke<HotkeyCheckReport>("detect_hotkey_conflicts")
      .then((report) => {
        if (!cancelled && report.conflicts > 0) setHotkeyCheck(report);
      })
      .catch(() => {
        /* browser preview without Tauri */
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    void getVersion().then(setAppVersion).catch(() => setAppVersion(""));
  }, []);

  const persistGeneral = useCallback(
    async (next: {
      theme?: string;
      accent?: string;
      screenshot_dir?: string;
      clipboard_limit?: number;
      launch_on_startup?: boolean;
      panel_always_on_top?: boolean;
      search_scan_dirs?: string[];
      hide_on_blur?: boolean;
      clipboard_ignore_apps?: string[];
      clipboard_paste_mode?: string;
      screenshot_confirm_action?: string;
    }) => {
      const updated: AppConfig = {
        ...config,
        theme: next.theme ?? theme,
        accent: next.accent ?? accent,
        hotkeys: {
          summon: config.hotkeys.summon,
          direct_modifier: config.hotkeys.direct_modifier,
        },
        settings: {
          ...config.settings,
          screenshot_dir: next.screenshot_dir ?? screenshotDir,
          clipboard_limit: next.clipboard_limit ?? clipboardLimit,
          launch_on_startup: next.launch_on_startup ?? launchOnStartup,
          panel_always_on_top: next.panel_always_on_top ?? panelAlwaysOnTop,
          search_scan_dirs: next.search_scan_dirs ?? searchScanDirs,
          hide_on_blur: next.hide_on_blur ?? hideOnBlur,
          clipboard_ignore_apps:
            next.clipboard_ignore_apps ?? parseIgnoreApps(clipboardIgnoreApps),
          clipboard_paste_mode: next.clipboard_paste_mode ?? clipboardPasteMode,
          screenshot_confirm_action:
            next.screenshot_confirm_action ?? shotConfirmAction,
        },
      };
      await invoke("save_config", { config: updated });
      setConfig(updated);
      // Live-apply always-on-top without restart.
      if (next.panel_always_on_top !== undefined) {
        try {
          await invoke("apply_panel_always_on_top");
        } catch {
          /* optional command */
        }
      }
    },
    [config, theme, accent, screenshotDir, clipboardLimit, launchOnStartup, panelAlwaysOnTop, searchScanDirs, hideOnBlur, clipboardIgnoreApps, clipboardPasteMode, shotConfirmAction],
  );

  const applyHotkeys = useCallback(
    async (nextSummon: string, nextMod: string) => {
      const s = nextSummon.trim();
      const m = nextMod.trim();
      // Optimistic UI: always show what the user pressed first.
      setSummon(s);
      setDirectModifier(m);
      setBusy(true);
      setError(null);
      setStatus(null);
      try {
        const report = await invoke<HotkeyCheckReport>("set_hotkeys", {
          summon: s,
          directModifier: m,
        });
        setConfig((c) => ({
          ...c,
          hotkeys: {
            summon: s,
            direct_modifier: m,
          },
        }));
        setHotkeyCheck(report);
        setStatus(
          report.conflicts === 0
            ? `已设为 ${s} / 修饰键 ${m}`
            : `已设为 ${s} / 修饰键 ${m}；${describeHotkeyReport(report, "")}`,
        );
      } catch (e) {
        setError(
          `${errMsg(e)}（改动未保存，界面仍显示 ${s} / ${m}，请为唤起键换一个组合键）`,
        );
      } finally {
        setBusy(false);
      }
    },
    [],
  );

  // Listen for real key presses while a capture field is active.
  useEffect(() => {
    if (!capturing) return;

    // Pause OS global hotkeys so they don't swallow Ctrl/Alt/Space while recording.
    void invoke("unregister_all_hotkeys").catch(() => {
      /* ignore */
    });

    const onKeyDown = (e: KeyboardEvent) => {
      // Escape cancels capture without changing value.
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        setCapturing(null);
        setStatus("已取消录制");
        void invoke("reregister_hotkeys").catch(() => {
          /* ignore */
        });
        return;
      }

      e.preventDefault();
      e.stopPropagation();

      if (captureRef.current === "summon") {
        const combo = eventToHotkeyString(e);
        if (!combo) {
          // Holding only Ctrl/Alt/… — wait for the non-modifier key.
          setStatus(`已按下修饰键，请再按主键（如 Space、A）…`);
          return;
        }
        setCapturing(null);
        void applyHotkeys(combo, directModifier);
        return;
      }

      if (captureRef.current === "directMod") {
        const mod = eventToModifierString(e);
        if (!mod) {
          setStatus("请按下 Ctrl / Alt / Shift / Win 其中一个修饰键");
          return;
        }
        setCapturing(null);
        // Immediate visual feedback even before invoke returns.
        setDirectModifier(mod);
        void applyHotkeys(summon, mod);
      }
    };

    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
      // Always restore. Clicking the capture button again used to skip this
      // (captureRef was already cleared) and leave every OS hotkey unregistered.
      void invoke("reregister_hotkeys").catch(() => {
        /* ignore */
      });
    };
  }, [capturing, applyHotkeys, summon, directModifier]);

  const onThemeChange = async (value: string) => {
    setTheme(value);
    applyTheme(value);
    setError(null);
    setStatus(null);
    try {
      await persistGeneral({ theme: value });
      setStatus("主题已保存");
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const withBlurSuppressed = async <T,>(fn: () => Promise<T>): Promise<T> => {
    onSuppressBlurHideChange?.(true);
    try {
      return await fn();
    } finally {
      window.setTimeout(() => onSuppressBlurHideChange?.(false), 400);
    }
  };

  const onPickScreenshotDir = async () => {
    setError(null);
    try {
      const selected = await withBlurSuppressed(() => open({
        directory: true,
        multiple: false,
        title: "选择截图保存目录",
      }));
      if (typeof selected !== "string") return;
      setScreenshotDir(selected);
      await persistGeneral({ screenshot_dir: selected });
      setStatus("截图目录已保存");
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const onScreenshotDirBlur = async () => {
    setError(null);
    try {
      await persistGeneral({ screenshot_dir: screenshotDir });
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const persistScanDirs = async (next: string[]) => {
    setSearchScanDirs(next);
    await persistGeneral({ search_scan_dirs: next });
    try {
      await invoke("refresh_app_index");
    } catch {
      /* index refresh is best-effort */
    }
  };

  const onAddScanDir = async () => {
    setError(null);
    try {
      const selected = await withBlurSuppressed(() => open({
        directory: true,
        multiple: false,
        title: "选择要扫描的应用目录",
      }));
      if (typeof selected !== "string") return;
      if (searchScanDirs.some((d) => d.toLowerCase() === selected.toLowerCase())) {
        setStatus("该目录已在列表中");
        return;
      }
      await persistScanDirs([...searchScanDirs, selected]);
      setStatus("已添加扫描目录并刷新索引");
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const onRemoveScanDir = async (dir: string) => {
    setError(null);
    try {
      await persistScanDirs(searchScanDirs.filter((d) => d !== dir));
      setStatus("已移除扫描目录并刷新索引");
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const onClipboardLimitBlur = async () => {
    setError(null);
    const limit = Math.max(1, Math.min(10000, Math.floor(Number(clipboardLimit) || 100)));
    setClipboardLimit(limit);
    try {
      await persistGeneral({ clipboard_limit: limit });
      setStatus("剪贴历史上限已保存");
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const onPasteModeChange = async (mode: string) => {
    setError(null);
    setClipboardPasteMode(mode);
    try {
      await persistGeneral({ clipboard_paste_mode: mode });
      setStatus(mode === "copy_only" ? "已切换为仅复制" : "已切换为自动贴回");
    } catch (e) {
      setError(errMsg(e));
      setClipboardPasteMode(mode === "copy_only" ? "auto" : "copy_only");
    }
  };

  const onShotConfirmActionChange = async (mode: string) => {
    setError(null);
    setShotConfirmAction(mode);
    try {
      await persistGeneral({ screenshot_confirm_action: mode });
      setStatus(mode === "copy_save" ? "确认后将复制并保存" : "确认后仅复制");
    } catch (e) {
      setError(errMsg(e));
      setShotConfirmAction(mode === "copy_save" ? "copy" : "copy_save");
    }
  };

  const onIgnoreAppsBlur = async () => {
    setError(null);
    try {
      await persistGeneral({ clipboard_ignore_apps: parseIgnoreApps(clipboardIgnoreApps) });
      setStatus("剪贴忽略名单已保存");
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const onToggleStartup = async (checked: boolean) => {
    setBusy(true);
    setError(null);
    setStatus(null);
    try {
      await invoke("set_launch_on_startup", { enabled: checked });
      setLaunchOnStartup(checked);
      setConfig((c) => ({
        ...c,
        settings: { ...c.settings, launch_on_startup: checked },
      }));
      setStatus(checked ? "已开启开机启动" : "已关闭开机启动");
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setBusy(false);
    }
  };

  const onToggleHideOnBlur = async (checked: boolean) => {
    setBusy(true);
    setError(null);
    setStatus(null);
    try {
      setHideOnBlur(checked);
      await persistGeneral({ hide_on_blur: checked });
      onHideOnBlurChange?.(checked);
      setStatus(checked ? "已开启失焦隐藏" : "已关闭失焦隐藏");
    } catch (e) {
      setError(errMsg(e));
      setHideOnBlur(!checked);
    } finally {
      setBusy(false);
    }
  };

  const onToggleAlwaysOnTop = async (checked: boolean) => {
    setBusy(true);
    setError(null);
    setStatus(null);
    try {
      setPanelAlwaysOnTop(checked);
      await persistGeneral({ panel_always_on_top: checked });
      setStatus(checked ? "已开启面板始终置顶" : "已关闭面板始终置顶");
    } catch (e) {
      setError(errMsg(e));
      setPanelAlwaysOnTop(!checked);
    } finally {
      setBusy(false);
    }
  };

  const onAccentChange = async (value: string) => {
    setError(null);
    setAccent(value);
    applyAccent(value);
    try {
      await persistGeneral({ accent: value });
      setStatus(value ? "强调色已保存" : "已恢复默认强调色");
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const onDetectConflicts = async () => {
    setBusy(true);
    setError(null);
    setStatus(null);
    setCheckingHotkeys(true);
    try {
      const report = await invoke<HotkeyCheckReport>("detect_hotkey_conflicts");
      setHotkeyCheck(report);
      setStatus(
        report.conflicts === 0
          ? `检测完成：${report.items.length} 个热键全部可用`
          : `检测完成：${describeHotkeyReport(report, "")}`,
      );
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setBusy(false);
      setCheckingHotkeys(false);
    }
  };

  const onExport = async () => {
    setBusy(true);
    setError(null);
    setStatus(null);
    try {
      const path = await withBlurSuppressed(() => save({
        title: "导出配置",
        defaultPath: "onepoint-config.json",
        filters: [{ name: "JSON", extensions: ["json"] }],
      }));
      if (!path) {
        setBusy(false);
        return;
      }
      const json = await invoke<string>("export_config");
      await invoke("write_text_file", { path, contents: json });
      setStatus(`已导出到 ${path}`);
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setBusy(false);
    }
  };

  const onImport = async () => {
    setBusy(true);
    setError(null);
    setStatus(null);
    try {
      const path = await withBlurSuppressed(() => open({
        title: "导入配置",
        multiple: false,
        filters: [{ name: "JSON", extensions: ["json"] }],
      }));
      if (typeof path !== "string") {
        setBusy(false);
        return;
      }
      const json = await invoke<string>("read_text_file", { path });
      const cfg = await invoke<AppConfig>("import_config", { json });
      setConfig(cfg);
      setSummon(cfg.hotkeys.summon);
      setDirectModifier(cfg.hotkeys.direct_modifier);
      setTheme(cfg.theme || "system");
      setScreenshotDir(cfg.settings.screenshot_dir ?? "");
      setClipboardLimit(cfg.settings.clipboard_limit ?? 100);
      setLaunchOnStartup(cfg.settings.launch_on_startup);
      setPanelAlwaysOnTop(cfg.settings.panel_always_on_top !== false);
      setSearchScanDirs(cfg.settings.search_scan_dirs ?? []);
      setHideOnBlur(cfg.settings.hide_on_blur !== false);
      setClipboardIgnoreApps((cfg.settings.clipboard_ignore_apps ?? []).join("\n"));
      setClipboardPasteMode(cfg.settings.clipboard_paste_mode || "auto");
      setShotConfirmAction(cfg.settings.screenshot_confirm_action || "copy");
      setAccent(cfg.accent || "");
      setHotkeyCheck(null);
      onHideOnBlurChange?.(cfg.settings.hide_on_blur !== false);
      applyAppearance(cfg.theme || "system", cfg.accent || "");
      try {
        await invoke("apply_panel_always_on_top");
      } catch {
        /* ignore */
      }
      try {
        await invoke("refresh_app_index");
      } catch {
        /* ignore */
      }
      setStatus("配置已导入并重新注册热键");
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setBusy(false);
    }
  };

  const onReregister = async () => {
    setBusy(true);
    setError(null);
    setStatus(null);
    try {
      const report = await invoke<HotkeyCheckReport>("reregister_hotkeys");
      setHotkeyCheck(report);
      setStatus(
        report.conflicts === 0
          ? "热键已重新注册，全部生效"
          : `热键已重新注册：${describeHotkeyReport(report, "")}`,
      );
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setBusy(false);
    }
  };

  const themeLabel = theme === "dark" ? "深色" : theme === "light" ? "浅色" : "跟随系统";
  const startupLabel = launchOnStartup ? "开机启动" : "手动启动";
  const pinLabel = panelAlwaysOnTop ? "始终置顶" : "普通窗口";
  const sectionTitle = SETTINGS_NAV.find((item) => item.id === section)?.label ?? "设置";
  const conflictCount = hotkeyCheck?.conflicts ?? 0;

  const navMeta: Record<SettingsSection, string> = {
    hotkeys: summon || "未设置",
    appearance: themeLabel,
    screenshot: shotConfirmAction === "copy_save" ? "复制并保存" : "仅复制",
    clipboard: `${clipboardLimit} 条`,
    search: searchScanDirs.length > 0 ? `${searchScanDirs.length} 个目录` : "默认范围",
    window: pinLabel,
    about: appVersion ? `v${appVersion}` : "版本",
  };

  if (loading) {
    return (
      <section className="settings-page settings-page--loading" aria-busy="true">
        <p className="settings-status">加载设置…</p>
      </section>
    );
  }

  return (
    <section className="settings-page" aria-labelledby="settings-title">
      <aside className="settings-nav" aria-label="设置分类">
        <div className="settings-nav__head">
          <h2 id="settings-title">设置</h2>
          <p>热键、外观与系统行为</p>
        </div>
        <nav className="settings-nav__list">
          {SETTINGS_NAV.map((item) => {
            const active = section === item.id;
            return (
              <button
                key={item.id}
                type="button"
                aria-current={active ? "page" : undefined}
                className={`settings-nav__item${active ? " is-active" : ""}`}
                onClick={() => setSection(item.id)}
              >
                <span className="settings-nav__icon">
                  <SettingsIcon name={item.id} />
                </span>
                <span className="settings-nav__text">
                  <span className="settings-nav__label">{item.label}</span>
                  <span className="settings-nav__meta">{navMeta[item.id]}</span>
                </span>
                {item.id === "hotkeys" && conflictCount > 0 ? (
                  <span className="settings-nav__badge" title={`${conflictCount} 个热键冲突`}>
                    {conflictCount}
                  </span>
                ) : null}
              </button>
            );
          })}
        </nav>
      </aside>

      <div className="settings-main">
        <header className="settings-page__header">
          <div className="settings-page__title">
            <h3>{sectionTitle}</h3>
            {section === "window" ? (
              <p>{startupLabel} · {pinLabel}</p>
            ) : null}
          </div>
          <button type="button" className="settings-back" onClick={onBack}>
            返回面板
          </button>
        </header>

        <div className="settings-live" aria-live="polite">
          {error ? (
            <p className="settings-status settings-status--error" role="alert">
              {error}
            </p>
          ) : status ? (
            <p className="settings-status" role="status">
              {status}
            </p>
          ) : null}
        </div>

        <div className="settings-panel">
          {section === "hotkeys" ? (
            <div className="settings-section" aria-disabled={busy || undefined}>
              <div className="settings-hotkey-grid">
                <Field
                  label="唤起 / 隐藏面板"
                  hint={
                    <>
                      点击后录制，例如按住 <kbd>Alt</kbd> 再按 <kbd>Space</kbd>
                    </>
                  }
                >
                  <button
                    type="button"
                    className={`hotkey-capture${capturing === "summon" ? " is-listening" : ""}`}
                    aria-label="录制唤起热键"
                    aria-pressed={capturing === "summon"}
                    disabled={busy}
                    onClick={() => {
                      setError(null);
                      setStatus(
                        capturing === "summon"
                          ? null
                          : "正在录制唤起键：先按住 Ctrl/Alt…，再按 Space 等主键",
                      );
                      setCapturing((c) => (c === "summon" ? null : "summon"));
                    }}
                  >
                    {capturing === "summon"
                      ? "请按下组合键…（Esc 取消）"
                      : summon || "点击后按下组合键"}
                  </button>
                </Field>
                <Field
                  label="直达修饰键"
                  hint={
                    <>
                      只按一个修饰键。显示 <strong>{directModifier || "Ctrl"}</strong> 时，绑定在
                      C 上的操作用 {directModifier || "Ctrl"}+C 直达
                    </>
                  }
                >
                  <button
                    type="button"
                    className={`hotkey-capture${capturing === "directMod" ? " is-listening" : ""}`}
                    aria-label="录制直达修饰键"
                    aria-pressed={capturing === "directMod"}
                    disabled={busy}
                    onClick={() => {
                      setError(null);
                      setStatus(
                        capturing === "directMod"
                          ? null
                          : "正在录制修饰键：只按一下 Ctrl 或 Alt 或 Shift 或 Win",
                      );
                      setCapturing((c) => (c === "directMod" ? null : "directMod"));
                    }}
                  >
                    {capturing === "directMod"
                      ? "请按下 Ctrl / Alt / Shift / Win…（Esc 取消）"
                      : directModifier || "点击后按下修饰键"}
                  </button>
                </Field>
              </div>
              <div className="settings-actions">
                <button type="button" disabled={busy} onClick={() => void onReregister()}>
                  重新注册热键
                </button>
                <button
                  type="button"
                  onClick={() => void onDetectConflicts()}
                  disabled={busy || checkingHotkeys}
                >
                  {checkingHotkeys ? "正在检测…" : "检测热键冲突"}
                </button>
              </div>
              {hotkeyCheck ? (
                <ul className="hotkey-check">
                  {hotkeyCheck.items.map((it) => (
                    <li
                      key={it.combo}
                      className={`hotkey-check__item${
                        it.ok
                          ? ""
                          : it.reason === "reserved"
                            ? " hotkey-check__item--reserved"
                            : " hotkey-check__item--conflict"
                      }`}
                    >
                      <span className="hotkey-check__mark">
                        <StatusMark
                          kind={
                            it.ok ? "ok" : it.reason === "reserved" ? "reserved" : "conflict"
                          }
                        />
                      </span>
                      <kbd>{it.combo}</kbd>
                      <span className="hotkey-check__note">
                        {it.kind === "summon" ? "唤起" : "直达"} ·{" "}
                        {it.ok ? "可用" : it.note || "被其他程序占用"}
                      </span>
                    </li>
                  ))}
                </ul>
              ) : null}
              <p className="settings-hint settings-hint--warn">
                绑定 C / V / A / Z 等键时，默认不会注册 Ctrl+C/V/A/Z
                直达，以免系统复制粘贴失灵；这些键仍可在面板里使用。被占用的热键只使对应一项失效。录制成功后会自动应用；若无效，请检查是否与输入法、PowerToys
                或其他启动器冲突。
              </p>
            </div>
          ) : null}

          {section === "appearance" ? (
            <div className="settings-section">
              <Field label="主题" hint="立即生效，并写入配置">
                <Segmented
                  label="主题"
                  value={theme}
                  disabled={busy}
                  options={[
                    { id: "system", label: "跟随系统" },
                    { id: "light", label: "浅色" },
                    { id: "dark", label: "深色" },
                  ]}
                  onChange={(value) => void onThemeChange(value)}
                />
              </Field>
              <Field label="强调色" hint="用于 logo、按钮与选中态；「默认」跟随主题配色">
                <div className="accent-swatches" role="radiogroup" aria-label="强调色">
                  {ACCENT_PRESETS.map((p) => (
                    <button
                      key={p.id}
                      type="button"
                      role="radio"
                      aria-checked={accent === p.color}
                      aria-label={p.label}
                      title={p.label}
                      disabled={busy}
                      className={`accent-swatch${accent === p.color ? " is-active" : ""}${
                        p.color ? "" : " accent-swatch--default"
                      }`}
                      onClick={() => void onAccentChange(p.color)}
                    >
                      <span
                        className="accent-swatch__dot"
                        style={p.color ? { background: p.color } : undefined}
                      />
                      <span>{p.label}</span>
                    </button>
                  ))}
                </div>
              </Field>
            </div>
          ) : null}

          {section === "screenshot" ? (
            <div className="settings-section">
              <Field id="shot-dir" label="截图目录" hint="留空则使用默认目录">
                <div className="settings-row">
                  <input
                    id="shot-dir"
                    type="text"
                    value={screenshotDir}
                    onChange={(e) => setScreenshotDir(e.target.value)}
                    onBlur={() => void onScreenshotDirBlur()}
                    placeholder="留空则使用默认目录"
                    spellCheck={false}
                    disabled={busy}
                  />
                  <button type="button" disabled={busy} onClick={() => void onPickScreenshotDir()}>
                    浏览…
                  </button>
                </div>
              </Field>
              <Field
                label="确认动作"
                hint="Enter / 双击确认选区时执行；Ctrl+S 与「保存」按钮始终保存"
              >
                <Segmented
                  label="截图确认动作"
                  value={shotConfirmAction}
                  disabled={busy}
                  options={[
                    { id: "copy", label: "复制并关闭" },
                    { id: "copy_save", label: "复制并保存" },
                  ]}
                  onChange={(value) => void onShotConfirmActionChange(value)}
                />
              </Field>
            </div>
          ) : null}

          {section === "clipboard" ? (
            <div className="settings-section">
              <Field id="clip-limit" label="历史上限">
                <input
                  id="clip-limit"
                  type="number"
                  min={1}
                  max={10000}
                  value={clipboardLimit}
                  onChange={(e) => setClipboardLimit(Number(e.target.value))}
                  onBlur={() => void onClipboardLimitBlur()}
                  disabled={busy}
                />
              </Field>
              <Field
                label="贴回策略"
                hint="贴回失败较多时可切换为「仅复制」，再手动 Ctrl+V"
              >
                <Segmented
                  label="贴回策略"
                  value={clipboardPasteMode}
                  disabled={busy}
                  options={[
                    { id: "auto", label: "自动贴回" },
                    { id: "copy_only", label: "仅复制" },
                  ]}
                  onChange={(value) => void onPasteModeChange(value)}
                />
              </Field>
              <Field
                id="clip-ignore"
                label="忽略名单"
                hint="这些程序处于前台时的复制不会进入剪贴历史（密码管理器、远程桌面等）"
              >
                <textarea
                  id="clip-ignore"
                  rows={5}
                  value={clipboardIgnoreApps}
                  onChange={(e) => setClipboardIgnoreApps(e.target.value)}
                  onBlur={() => void onIgnoreAppsBlur()}
                  placeholder={"每行一个进程名，如：\n1password.exe\nmstsc.exe"}
                  spellCheck={false}
                  disabled={busy}
                />
              </Field>
            </div>
          ) : null}

          {section === "search" ? (
            <div className="settings-section">
              <Field
                label="额外扫描目录"
                hint="默认扫描开始菜单、桌面和商店应用快捷方式"
              >
                {searchScanDirs.length === 0 ? (
                  <p className="settings-empty">还没有额外目录</p>
                ) : (
                  <ul className="settings-dir-list">
                    {searchScanDirs.map((dir) => (
                      <li key={dir} className="settings-dir-list__item">
                        <span title={dir}>{dir}</span>
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => void onRemoveScanDir(dir)}
                        >
                          移除
                        </button>
                      </li>
                    ))}
                  </ul>
                )}
                <div className="settings-actions">
                  <button type="button" disabled={busy} onClick={() => void onAddScanDir()}>
                    添加目录…
                  </button>
                </div>
              </Field>
            </div>
          ) : null}

          {section === "window" ? (
            <div className="settings-section">
              <SwitchRow
                title="失焦时隐藏面板"
                description="点击其它窗口后自动收起。文件对话框期间不会误关。"
                checked={hideOnBlur}
                disabled={busy}
                onChange={(checked) => void onToggleHideOnBlur(checked)}
              />
              <SwitchRow
                title="面板始终置顶"
                description="开启后，一点面板显示时会盖在其它窗口上方。"
                checked={panelAlwaysOnTop}
                disabled={busy}
                onChange={(checked) => void onToggleAlwaysOnTop(checked)}
              />
              <SwitchRow
                title="开机时启动一点"
                description="写入当前用户注册表 Run 项（HKCU\\…\\Run\\OnePoint）"
                checked={launchOnStartup}
                disabled={busy}
                onChange={(checked) => void onToggleStartup(checked)}
              />
            </div>
          ) : null}

          {section === "about" ? (
            <div className="settings-section">
              <div className="settings-about">
                <div className="settings-about__copy">
                  <strong>一点</strong>
                  <span>当前版本 {appVersion ? `v${appVersion}` : "…"}</span>
                </div>
              </div>
              <div className="settings-backup">
                <h4>配置备份</h4>
                <p className="settings-hint">导出为 JSON；导入后会保存并重新注册热键。</p>
                <div className="settings-actions">
                  <button type="button" disabled={busy} onClick={() => void onExport()}>
                    导出配置…
                  </button>
                  <button type="button" disabled={busy} onClick={() => void onImport()}>
                    导入配置…
                  </button>
                </div>
              </div>
            </div>
          ) : null}
        </div>
      </div>
    </section>
  );
}

export default SettingsPage;
