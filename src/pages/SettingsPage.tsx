import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { eventToHotkeyString, eventToModifierString } from "../lib/hotkeyCapture";
import type { AppConfig } from "../lib/types";
import { defaultAppConfigV1 } from "../lib/types";

type CaptureMode = "summon" | "directMod" | null;

export interface SettingsPageProps {
  onBack: () => void;
}

function applyTheme(theme: string): void {
  const root = document.documentElement;
  if (theme === "light" || theme === "dark") {
    root.setAttribute("data-theme", theme);
    return;
  }
  // system
  const prefersDark = window.matchMedia("(prefers-color-scheme: dark)").matches;
  root.setAttribute("data-theme", prefersDark ? "dark" : "light");
}

function errMsg(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}

export function SettingsPage({ onBack }: SettingsPageProps) {
  const [config, setConfig] = useState<AppConfig>(defaultAppConfigV1);
  const [summon, setSummon] = useState("Ctrl+Space");
  const [directModifier, setDirectModifier] = useState("Ctrl");
  const [theme, setTheme] = useState("system");
  const [screenshotDir, setScreenshotDir] = useState("");
  const [clipboardLimit, setClipboardLimit] = useState(100);
  const [launchOnStartup, setLaunchOnStartup] = useState(false);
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
      // Prefer live registry value when available; fall back to config.
      try {
        const reg = await invoke<boolean>("get_launch_on_startup");
        setLaunchOnStartup(reg);
      } catch {
        setLaunchOnStartup(cfg.settings.launch_on_startup);
      }
      applyTheme(cfg.theme || "system");
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const persistGeneral = useCallback(
    async (next: {
      theme?: string;
      screenshot_dir?: string;
      clipboard_limit?: number;
      launch_on_startup?: boolean;
    }) => {
      const updated: AppConfig = {
        ...config,
        theme: next.theme ?? theme,
        hotkeys: {
          summon: config.hotkeys.summon,
          direct_modifier: config.hotkeys.direct_modifier,
        },
        settings: {
          ...config.settings,
          screenshot_dir: next.screenshot_dir ?? screenshotDir,
          clipboard_limit: next.clipboard_limit ?? clipboardLimit,
          launch_on_startup: next.launch_on_startup ?? launchOnStartup,
        },
      };
      await invoke("save_config", { config: updated });
      setConfig(updated);
    },
    [config, theme, screenshotDir, clipboardLimit, launchOnStartup],
  );

  const applyHotkeys = useCallback(
    async (nextSummon: string, nextMod: string) => {
      setBusy(true);
      setError(null);
      setStatus(null);
      try {
        await invoke("set_hotkeys", {
          summon: nextSummon.trim(),
          directModifier: nextMod.trim(),
        });
        setSummon(nextSummon.trim());
        setDirectModifier(nextMod.trim());
        setConfig((c) => ({
          ...c,
          hotkeys: {
            summon: nextSummon.trim(),
            direct_modifier: nextMod.trim(),
          },
        }));
        setStatus("热键已应用并重新注册");
      } catch (e) {
        setError(errMsg(e));
      } finally {
        setBusy(false);
      }
    },
    [],
  );

  // Listen for real key presses while a capture field is active.
  useEffect(() => {
    if (!capturing) return;

    const onKeyDown = (e: KeyboardEvent) => {
      // Escape cancels capture without changing value.
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        setCapturing(null);
        setStatus("已取消录制");
        return;
      }

      e.preventDefault();
      e.stopPropagation();

      if (captureRef.current === "summon") {
        const combo = eventToHotkeyString(e);
        if (!combo) return; // still holding only modifiers
        setCapturing(null);
        void applyHotkeys(combo, directModifier);
        return;
      }

      if (captureRef.current === "directMod") {
        const mod = eventToModifierString(e);
        if (!mod) return;
        setCapturing(null);
        void applyHotkeys(summon, mod);
      }
    };

    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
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

  const onPickScreenshotDir = async () => {
    setError(null);
    try {
      const selected = await open({
        directory: true,
        multiple: false,
        title: "选择截图保存目录",
      });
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

  const onExport = async () => {
    setBusy(true);
    setError(null);
    setStatus(null);
    try {
      const path = await save({
        title: "导出配置",
        defaultPath: "fugang-config.json",
        filters: [{ name: "JSON", extensions: ["json"] }],
      });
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
      const path = await open({
        title: "导入配置",
        multiple: false,
        filters: [{ name: "JSON", extensions: ["json"] }],
      });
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
      applyTheme(cfg.theme || "system");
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
        <h2>设置</h2>
        <button type="button" className="settings-back" onClick={onBack}>
          返回面板
        </button>
      </header>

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
            <label>唤起面板</label>
            <button
              type="button"
              className={`hotkey-capture${capturing === "summon" ? " is-listening" : ""}`}
              onClick={() => {
                setError(null);
                setStatus(null);
                setCapturing((c) => (c === "summon" ? null : "summon"));
              }}
            >
              {capturing === "summon" ? "请按下组合键…（Esc 取消）" : summon || "点击后按下组合键"}
            </button>
            <p className="settings-hint">点击上方区域，再按下例如 Ctrl+Space</p>
          </div>
          <div className="settings-field">
            <label>直达修饰键</label>
            <button
              type="button"
              className={`hotkey-capture${capturing === "directMod" ? " is-listening" : ""}`}
              onClick={() => {
                setError(null);
                setStatus(null);
                setCapturing((c) => (c === "directMod" ? null : "directMod"));
              }}
            >
              {capturing === "directMod"
                ? "请按下修饰键…（Esc 取消）"
                : directModifier || "点击后按下 Ctrl / Alt / Shift"}
            </button>
            <p className="settings-hint">
              与绑定键组合直达，例如修饰键为 Ctrl 时按 Ctrl+C 触发 C 位绑定
            </p>
          </div>
          <div className="settings-actions">
            <button type="button" onClick={() => void onReregister()}>
              重新注册热键
            </button>
          </div>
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
        </fieldset>

        <fieldset className="settings-section" disabled={busy}>
          <legend>系统</legend>
          <label className="settings-check">
            <input
              type="checkbox"
              checked={launchOnStartup}
              onChange={(e) => void onToggleStartup(e.target.checked)}
            />
            <span>开机时启动浮光</span>
          </label>
          <p className="settings-hint">
            写入当前用户注册表 Run 项（HKCU\\…\\Run\\FuGuang）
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
