import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { open as shellOpen } from "@tauri-apps/plugin-shell";
import { eventToHotkeyString, eventToModifierString } from "../lib/hotkeyCapture";
import { ACCENT_PRESETS, applyAccent, applyAppearance, applyTheme } from "../lib/appearance";
import type { AppConfig } from "../lib/types";
import { defaultAppConfigV1 } from "../lib/types";
import {
  checkForUpdates,
  currentVersion,
  RELEASES_PAGE,
  type UpdateInfo,
} from "../lib/update";

type CaptureMode = "summon" | "directMod" | null;

interface HotkeyCheckItem {
  combo: string;
  kind: string;
  ok: boolean;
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
  const [autoCheckUpdates, setAutoCheckUpdates] = useState(true);
  const [appVersion, setAppVersion] = useState("");
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [hotkeyCheck, setHotkeyCheck] = useState<HotkeyCheckReport | null>(null);
  const [checkingHotkeys, setCheckingHotkeys] = useState(false);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [capturing, setCapturing] = useState<CaptureMode>(null);
  const captureRef = useRef<CaptureMode>(null);
  captureRef.current = capturing;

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
      setAutoCheckUpdates(cfg.settings.auto_check_updates !== false);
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

  useEffect(() => {
    void currentVersion().then(setAppVersion);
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
      auto_check_updates?: boolean;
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
          auto_check_updates: next.auto_check_updates ?? autoCheckUpdates,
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
    [config, theme, accent, screenshotDir, clipboardLimit, launchOnStartup, panelAlwaysOnTop, searchScanDirs, hideOnBlur, clipboardIgnoreApps, clipboardPasteMode, autoCheckUpdates, shotConfirmAction],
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
        await invoke("set_hotkeys", {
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
        setStatus(`已设为 ${s} / 修饰键 ${m}`);
      } catch (e) {
        setError(
          `${errMsg(e)}（界面已显示为 ${s} / ${m}，可改绑冲突键后点「重新注册热键」）`,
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
      // If user leaves capture without finishing, restore hotkeys.
      if (captureRef.current) {
        void invoke("reregister_hotkeys").catch(() => {
          /* ignore */
        });
      }
    };
  }, [capturing, applyHotkeys, summon, directModifier]);

  const onThemeChange = async (value: string) => {
    setTheme(value);
    setError(null);
    setStatus(null);
    try {
      await persistGeneral({ theme: value });
      applyTheme(value);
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

  const onToggleAutoCheckUpdates = async (checked: boolean) => {
    setBusy(true);
    setError(null);
    setStatus(null);
    try {
      setAutoCheckUpdates(checked);
      await persistGeneral({ auto_check_updates: checked });
      setStatus(checked ? "已开启自动检查更新" : "已关闭自动检查更新");
    } catch (e) {
      setError(errMsg(e));
      setAutoCheckUpdates(!checked);
    } finally {
      setBusy(false);
    }
  };

  const onUpdateCheck = async () => {
    setBusy(true);
    setError(null);
    setStatus(null);
    setCheckingUpdate(true);
    try {
      const info = await checkForUpdates();
      if (info) {
        setUpdateInfo(info);
        setStatus(`发现新版本 v${info.latest}（当前 v${info.current}）`);
      } else {
        setUpdateInfo(null);
        setStatus(`已是最新版本（v${await currentVersion()}）`);
      }
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setBusy(false);
      setCheckingUpdate(false);
    }
  };

  const onOpenRelease = () => {
    void shellOpen(updateInfo?.pageUrl || RELEASES_PAGE).catch(console.error);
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
          : `检测完成：发现 ${report.conflicts} 个冲突热键`,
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
      setAutoCheckUpdates(cfg.settings.auto_check_updates !== false);
      setUpdateInfo(null);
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
      await invoke("reregister_hotkeys");
      setStatus("热键已重新注册");
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setBusy(false);
    }
  };

  const themeLabel = theme === "dark" ? "深色" : theme === "light" ? "浅色" : "跟随系统";
  const startupLabel = launchOnStartup ? "已开启" : "未开启";
  const pinLabel = panelAlwaysOnTop ? "始终置顶" : "普通窗口";

  if (loading) {
    return (
      <section className="settings-page">
        <p className="settings-status">加载设置…</p>
      </section>
    );
  }

  return (
    <section className="settings-page">
      <header className="settings-page__header">
        <div className="settings-page__title">
          <h2>设置</h2>
          <p>管理热键、截图、剪贴板和系统启动行为</p>
        </div>
        <button type="button" className="settings-back" onClick={onBack}>
          返回面板
        </button>
      </header>

      <div className="settings-overview" aria-label="当前设置概览">
        <div className="settings-overview__item">
          <span className="settings-overview__label">唤起热键</span>
          <strong className="settings-overview__value">{summon || "-"}</strong>
          <span className="settings-overview__note">打开或隐藏主面板</span>
        </div>
        <div className="settings-overview__item">
          <span className="settings-overview__label">直达键</span>
          <strong className="settings-overview__value">{directModifier || "-"}</strong>
          <span className="settings-overview__note">配合键位直接启动</span>
        </div>
        <div className="settings-overview__item">
          <span className="settings-overview__label">外观</span>
          <strong className="settings-overview__value">{themeLabel}</strong>
          <span className="settings-overview__note">当前主题策略</span>
        </div>
        <div className="settings-overview__item">
          <span className="settings-overview__label">系统行为</span>
          <strong className="settings-overview__value">{startupLabel}</strong>
          <span className="settings-overview__note">{pinLabel}</span>
        </div>
      </div>

      {error ? (
        <p className="settings-status settings-status--error" role="alert">
          {error}
        </p>
      ) : null}
      {status ? <p className="settings-status">{status}</p> : null}

      <div className="settings-sections">
        <fieldset className="settings-section" disabled={busy}>
          <legend>热键</legend>
          <div className="settings-field">
            <label>唤起 / 隐藏面板</label>
            <button
              type="button"
              className={`hotkey-capture${capturing === "summon" ? " is-listening" : ""}`}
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
              {capturing === "summon" ? "请按下组合键…（Esc 取消）" : summon || "点击后按下组合键"}
            </button>
            <p className="settings-hint">
              点击后录制：例如按住 <kbd>Alt</kbd> 再按 <kbd>Space</kbd>（不要手动输入文字）
            </p>
          </div>
          <div className="settings-field">
            <label>直达修饰键</label>
            <button
              type="button"
              className={`hotkey-capture${capturing === "directMod" ? " is-listening" : ""}`}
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
            <p className="settings-hint">
              只按一个修饰键即可。例如显示 <strong>Ctrl</strong> 时，绑定在 C 上的操作用 Ctrl+C
              直达
            </p>
          </div>
          <div className="settings-actions">
            <button type="button" onClick={() => void onReregister()}>
              重新注册热键
            </button>
            <button
              type="button"
              onClick={() => void onDetectConflicts()}
              disabled={checkingHotkeys}
            >
              {checkingHotkeys ? "正在检测…" : "检测热键冲突"}
            </button>
          </div>
          {hotkeyCheck ? (
            <ul className="hotkey-check">
              {hotkeyCheck.items.map((it) => (
                <li
                  key={it.combo}
                  className={`hotkey-check__item${it.ok ? "" : " hotkey-check__item--conflict"}`}
                >
                  <span className="hotkey-check__mark" aria-hidden>
                    {it.ok ? "✓" : "✕"}
                  </span>
                  <kbd>{it.combo}</kbd>
                  <span className="hotkey-check__note">
                    {it.kind === "summon" ? "唤起" : "直达"} ·{" "}
                    {it.ok ? "可用" : "被其他程序占用"}
                  </span>
                </li>
              ))}
            </ul>
          ) : null}
          <p className="settings-hint settings-hint--warn">
            录制成功后会自动应用。若无效，请检查是否与输入法、PowerToys 或其他启动器冲突。
          </p>
        </fieldset>

        <fieldset className="settings-section" disabled={busy}>
          <legend>外观</legend>
          <div className="settings-field">
            <label htmlFor="theme">主题</label>
            <select
              id="theme"
              value={theme}
              onChange={(e) => void onThemeChange(e.target.value)}
            >
              <option value="system">跟随系统</option>
              <option value="light">浅色</option>
              <option value="dark">深色</option>
            </select>
          </div>
          <div className="settings-field">
            <label>强调色</label>
            <div className="accent-swatches" role="radiogroup" aria-label="强调色">
              {ACCENT_PRESETS.map((p) => (
                <button
                  key={p.id}
                  type="button"
                  role="radio"
                  aria-checked={accent === p.color}
                  title={p.label}
                  className={`accent-swatch${accent === p.color ? " is-active" : ""}${
                    p.color ? "" : " accent-swatch--default"
                  }`}
                  style={p.color ? { background: p.color } : undefined}
                  onClick={() => void onAccentChange(p.color)}
                />
              ))}
            </div>
            <p className="settings-hint">
              用于 logo、按钮与选中态；「默认」跟随主题配色
            </p>
          </div>
        </fieldset>

        <fieldset className="settings-section" disabled={busy}>
          <legend>路径与限制</legend>
          <div className="settings-field">
            <label htmlFor="shot-dir">截图目录</label>
            <div className="settings-row">
              <input
                id="shot-dir"
                type="text"
                value={screenshotDir}
                onChange={(e) => setScreenshotDir(e.target.value)}
                onBlur={() => void onScreenshotDirBlur()}
                placeholder="留空则使用默认目录"
                spellCheck={false}
              />
              <button type="button" onClick={() => void onPickScreenshotDir()}>
                浏览…
              </button>
            </div>
          </div>
          <div className="settings-field">
            <label htmlFor="shot-confirm-action">截图确认动作</label>
            <select
              id="shot-confirm-action"
              value={shotConfirmAction}
              onChange={(e) => void onShotConfirmActionChange(e.target.value)}
            >
              <option value="copy">复制并关闭</option>
              <option value="copy_save">复制并同时保存</option>
            </select>
            <p className="settings-hint">
              Enter / 双击确认选区时执行的动作；Ctrl+S 与「保存」按钮始终保存
            </p>
          </div>
          <div className="settings-field">
            <label>额外扫描目录</label>
            {searchScanDirs.length === 0 ? (
              <p className="settings-hint">默认扫描开始菜单、桌面和商店应用快捷方式</p>
            ) : (
              <ul className="settings-dir-list">
                {searchScanDirs.map((dir) => (
                  <li key={dir} className="settings-dir-list__item">
                    <span title={dir}>{dir}</span>
                    <button type="button" onClick={() => void onRemoveScanDir(dir)}>
                      移除
                    </button>
                  </li>
                ))}
              </ul>
            )}
            <div className="settings-actions">
              <button type="button" onClick={() => void onAddScanDir()}>
                添加目录…
              </button>
            </div>
          </div>
          <div className="settings-field">
            <label htmlFor="clip-limit">剪贴历史上限</label>
            <input
              id="clip-limit"
              type="number"
              min={1}
              max={10000}
              value={clipboardLimit}
              onChange={(e) => setClipboardLimit(Number(e.target.value))}
              onBlur={() => void onClipboardLimitBlur()}
            />
          </div>
          <div className="settings-field">
            <label htmlFor="clip-paste-mode">贴回策略</label>
            <select
              id="clip-paste-mode"
              value={clipboardPasteMode}
              onChange={(e) => void onPasteModeChange(e.target.value)}
            >
              <option value="auto">自动贴回前台应用</option>
              <option value="copy_only">仅复制到剪贴板</option>
            </select>
            <p className="settings-hint">
              贴回失败较多时可切换为「仅复制」，再手动 Ctrl+V
            </p>
          </div>
          <div className="settings-field">
            <label htmlFor="clip-ignore">剪贴忽略名单</label>
            <textarea
              id="clip-ignore"
              rows={4}
              value={clipboardIgnoreApps}
              onChange={(e) => setClipboardIgnoreApps(e.target.value)}
              onBlur={() => void onIgnoreAppsBlur()}
              placeholder={"每行一个进程名，如：\n1password.exe\nmstsc.exe"}
              spellCheck={false}
            />
            <p className="settings-hint">
              这些程序处于前台时的复制不会进入剪贴历史（密码管理器、远程桌面等）
            </p>
          </div>
        </fieldset>

        <fieldset className="settings-section" disabled={busy}>
          <legend>系统</legend>
          <label className="settings-check">
            <input
              type="checkbox"
              checked={hideOnBlur}
              onChange={(e) => void onToggleHideOnBlur(e.target.checked)}
            />
            <span>失焦时隐藏面板</span>
          </label>
          <p className="settings-hint">
            点击其它窗口后自动收起。文件对话框期间不会误关。
          </p>
          <label className="settings-check">
            <input
              type="checkbox"
              checked={panelAlwaysOnTop}
              onChange={(e) => void onToggleAlwaysOnTop(e.target.checked)}
            />
            <span>面板始终置顶</span>
          </label>
          <p className="settings-hint">
            开启后，一点面板显示时会盖在其它窗口上方；关闭后行为与普通窗口一致
          </p>
          <label className="settings-check">
            <input
              type="checkbox"
              checked={launchOnStartup}
              onChange={(e) => void onToggleStartup(e.target.checked)}
            />
            <span>开机时启动一点</span>
          </label>
          <p className="settings-hint">
            写入当前用户注册表 Run 项（HKCU\\…\\Run\\OnePoint）
          </p>
          <label className="settings-check">
            <input
              type="checkbox"
              checked={autoCheckUpdates}
              onChange={(e) => void onToggleAutoCheckUpdates(e.target.checked)}
            />
            <span>启动时自动检查更新</span>
          </label>
          <p className="settings-hint">
            仅联网查询新版本号，不会自动下载或安装
          </p>
        </fieldset>

        <fieldset className="settings-section" disabled={busy}>
          <legend>关于</legend>
          <div className="settings-row">
            <span className="settings-hint">
              当前版本 {appVersion ? `v${appVersion}` : "…"}
            </span>
            <button
              type="button"
              onClick={() => void onUpdateCheck()}
              disabled={checkingUpdate}
            >
              {checkingUpdate ? "正在检查…" : "检查更新"}
            </button>
            {updateInfo ? (
              <button type="button" onClick={onOpenRelease}>
                前往下载 v{updateInfo.latest}
              </button>
            ) : null}
          </div>
          <p className="settings-hint">
            发现新版本时，面板首页也会显示提示横幅
          </p>
        </fieldset>

        <fieldset className="settings-section" disabled={busy}>
          <legend>配置</legend>
          <div className="settings-actions">
            <button type="button" onClick={() => void onExport()}>
              导出配置…
            </button>
            <button type="button" onClick={() => void onImport()}>
              导入配置…
            </button>
          </div>
          <p className="settings-hint">导出为 JSON；导入后会保存并重新注册热键。</p>
        </fieldset>
      </div>
    </section>
  );
}

export default SettingsPage;
