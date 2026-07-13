import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AppSearch } from "../components/AppSearch";
import { BindWizard } from "../components/BindWizard";
import { KeyGrid } from "../components/KeyGrid";
import { KEY_LAYOUT } from "../lib/keys";
import type { AppConfig, Binding } from "../lib/types";
import { defaultAppConfigV1 } from "../lib/types";

export type PanelMode = "grid" | "search";

export interface PanelPageProps {
  /** When false, ignore global key handlers (e.g. settings view). */
  active?: boolean;
  /**
   * Notify App to skip blur → hide_panel while BindWizard is open
   * (native file/folder dialog steals focus otherwise).
   */
  onSuppressBlurHideChange?: (suppress: boolean) => void;
}

const KEY_SET = new Set(KEY_LAYOUT.map((k) => k.toUpperCase()));

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
  if (target.isContentEditable) return true;
  return Boolean(target.closest("input, textarea, select, [contenteditable='true']"));
}

function toggleTheme(): void {
  const root = document.documentElement;
  const current = root.getAttribute("data-theme");
  const next = current === "dark" ? "light" : "dark";
  root.setAttribute("data-theme", next);
}

export function PanelPage({
  active = true,
  onSuppressBlurHideChange,
}: PanelPageProps) {
  const [config, setConfig] = useState<AppConfig>(defaultAppConfigV1);
  const [mode, setMode] = useState<PanelMode>("grid");
  const [wizardKey, setWizardKey] = useState<string | null>(null);
  const [wizardInitial, setWizardInitial] = useState<Binding | undefined>();
  const [ctxMenuOpen, setCtxMenuOpen] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);

  const refresh = useCallback(async () => {
    try {
      const cfg = await invoke<AppConfig>("get_config");
      setConfig(cfg);
    } catch (e) {
      console.error("get_config failed", e);
      setStatus(e instanceof Error ? e.message : "加载配置失败");
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  // Suppress panel blur-hide while BindWizard is open (native open() dialog).
  useEffect(() => {
    const suppress = wizardKey != null;
    onSuppressBlurHideChange?.(suppress);
    return () => {
      onSuppressBlurHideChange?.(false);
    };
  }, [wizardKey, onSuppressBlurHideChange]);

  const openWizard = useCallback((keyId: string, existing?: Binding) => {
    setWizardKey(keyId);
    setWizardInitial(existing);
  }, []);

  const closeWizard = useCallback(() => {
    setWizardKey(null);
    setWizardInitial(undefined);
  }, []);

  const onKeyActivate = useCallback(
    async (keyId: string) => {
      const upper = keyId.toUpperCase();
      const binding = config.bindings.find((b) => b.key.toUpperCase() === upper);
      if (binding) {
        try {
          await invoke("execute_binding", { key: keyId });
        } catch (e) {
          setStatus(e instanceof Error ? e.message : String(e));
        }
      } else {
        openWizard(keyId);
      }
    },
    [config.bindings, openWizard],
  );

  useEffect(() => {
    if (!active) return;

    const onKeyDown = (e: KeyboardEvent) => {
      if (wizardKey) {
        if (e.key === "Escape") {
          e.preventDefault();
          closeWizard();
        }
        return;
      }

      if (isEditableTarget(e.target) && e.key !== "Escape") {
        return;
      }

      if (e.key === "Tab") {
        e.preventDefault();
        toggleTheme();
        return;
      }

      if (e.key === "Escape") {
        // KeyGrid closes its own menu first (capture + stopImmediatePropagation).
        // If we still see Esc here with menu open, skip hide_panel.
        if (ctxMenuOpen) {
          e.preventDefault();
          return;
        }
        e.preventDefault();
        if (mode === "search") {
          setMode("grid");
        } else {
          void invoke("hide_panel").catch((err) => console.error("hide_panel", err));
        }
        return;
      }

      if (e.key === " " || e.code === "Space") {
        if (mode === "grid") {
          e.preventDefault();
          setMode("search");
        }
        return;
      }

      if (mode !== "grid") return;
      if (e.ctrlKey || e.metaKey || e.altKey) return;

      let keyId: string | null = null;
      if (e.key.length === 1) {
        const ch = e.key.toUpperCase();
        if (KEY_SET.has(ch)) keyId = ch;
      }
      // Digit row symbols that may come through as unshifted.
      if (!keyId && (e.key === "-" || e.key === "=")) {
        keyId = e.key;
      }

      if (keyId) {
        e.preventDefault();
        void onKeyActivate(keyId);
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [active, closeWizard, ctxMenuOpen, mode, onKeyActivate, wizardKey]);

  return (
    <section className="panel-page">
      {mode === "search" ? (
        <AppSearch
          onBack={() => setMode("grid")}
          onError={(msg) => setStatus(msg)}
        />
      ) : (
        <>
          {loading ? <p className="panel-status">加载中…</p> : null}
          {status ? (
            <p className="panel-status panel-status--error" role="alert">
              {status}
              <button type="button" className="linkish" onClick={() => setStatus(null)}>
                关闭
              </button>
            </p>
          ) : null}
          <KeyGrid
            bindings={config.bindings}
            onRefresh={refresh}
            onOpenWizard={openWizard}
            onError={(msg) => setStatus(msg)}
            onMenuOpenChange={setCtxMenuOpen}
          />
          <p className="panel-hint">
            左键执行 / 空键绑定 · 右键菜单 · 拖拽交换 · Space 搜索 · Esc 隐藏 · Tab 主题
          </p>
        </>
      )}

      {wizardKey ? (
        <BindWizard
          keyId={wizardKey}
          initial={wizardInitial}
          onClose={closeWizard}
          onSaved={refresh}
        />
      ) : null}
    </section>
  );
}

export default PanelPage;
