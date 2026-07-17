import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AppSearch } from "../components/AppSearch";
import { BindWizard } from "../components/BindWizard";
import { HomeDock } from "../components/HomeDock";
import { KeyGrid } from "../components/KeyGrid";
import { eventToKeyId, isBindableKey } from "../lib/keys";
import type { AppConfig, Binding } from "../lib/types";
import { defaultAppConfigV1 } from "../lib/types";

export type PanelMode = "grid" | "search";

export interface PanelPageProps {
  active?: boolean;
  onSuppressBlurHideChange?: (suppress: boolean) => void;
  onOpenSettings?: () => void;
  onOpenClipboard?: () => void;
  onOpenScreenshot?: () => void;
  onImportExport?: () => void;
  /** External request to open search (top bar). */
  openSearchToken?: number;
}

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
  if (target.isContentEditable) return true;
  return Boolean(target.closest("input, textarea, select, [contenteditable='true']"));
}

export function PanelPage({
  active = true,
  onSuppressBlurHideChange,
  onOpenSettings,
  onOpenClipboard,
  onOpenScreenshot,
  onImportExport,
  openSearchToken = 0,
}: PanelPageProps) {
  const [config, setConfig] = useState<AppConfig>(defaultAppConfigV1);
  const [mode, setMode] = useState<PanelMode>("grid");
  const [wizardKey, setWizardKey] = useState<string | null>(null);
  const [wizardInitial, setWizardInitial] = useState<Binding | undefined>();
  const [ctxMenuOpen, setCtxMenuOpen] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    if (openSearchToken > 0) setMode("search");
  }, [openSearchToken]);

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
        // Top search box: Enter opens full search
        if (
          e.key === "Enter" &&
          e.target instanceof HTMLInputElement &&
          e.target.classList.contains("kf-topbar__search-input")
        ) {
          e.preventDefault();
          setMode("search");
        }
        return;
      }

      // Space alone opens search — ignore with modifiers (Alt+Space is summon toggle)
      if ((e.key === " " || e.code === "Space") && !e.altKey && !e.ctrlKey && !e.metaKey) {
        if (mode === "grid") {
          e.preventDefault();
          setMode("search");
        }
        return;
      }

      if (mode !== "grid") {
        if (e.key === "Escape") {
          if (ctxMenuOpen) {
            e.preventDefault();
            return;
          }
          e.preventDefault();
          if (mode === "search") setMode("grid");
        }
        return;
      }
      if (e.ctrlKey || e.metaKey || e.altKey) return;

      const keyId = eventToKeyId(e);
      if (!keyId || !isBindableKey(keyId)) {
        if (e.key === "Escape") {
          if (ctxMenuOpen) {
            e.preventDefault();
            return;
          }
          e.preventDefault();
          void invoke("hide_panel").catch((err) => console.error("hide_panel", err));
        }
        return;
      }

      // Esc with a binding runs the binding; unbound Esc still hides the panel.
      if (keyId === "Esc") {
        const bound = config.bindings.some((b) => b.key.toUpperCase() === "ESC");
        if (!bound) {
          if (ctxMenuOpen) {
            e.preventDefault();
            return;
          }
          e.preventDefault();
          void invoke("hide_panel").catch((err) => console.error("hide_panel", err));
          return;
        }
      }

      e.preventDefault();
      void onKeyActivate(keyId);
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [active, closeWizard, config.bindings, ctxMenuOpen, mode, onKeyActivate, wizardKey]);

  return (
    <section className="kf-home">
      {mode === "search" ? (
        <div className="kf-home__search-layer">
          <AppSearch
            onBack={() => setMode("grid")}
            onError={(msg) => setStatus(msg)}
          />
        </div>
      ) : (
        <>
          <header className="kf-section-head">
            <div>
              <h2 className="kf-section-head__title">
                我的键盘
                <button
                  type="button"
                  className="kf-section-head__edit"
                  title="编辑（占位）"
                  onClick={() => setStatus("「编辑键盘」即将推出")}
                >
                  ✎
                </button>
              </h2>
              <p className="kf-section-head__sub">点击按键快速启动应用、文件、命令或执行操作</p>
            </div>
            <div className="kf-section-head__actions">
              <button
                type="button"
                className="kf-pill"
                onClick={() => setStatus("「编辑键盘」即将推出")}
              >
                ✎ 编辑键盘
              </button>
              <button
                type="button"
                className="kf-pill"
                onClick={() => onImportExport?.() ?? setStatus("请在设置中导入/导出配置")}
              >
                ⇪ 导入/导出
              </button>
            </div>
          </header>

          {loading ? <p className="panel-status">加载中…</p> : null}
          {status ? (
            <p className="panel-status" role="status">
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

          <HomeDock
            onOpenSearch={() => setMode("search")}
            onOpenSettings={onOpenSettings}
            onOpenClipboard={onOpenClipboard}
            onOpenScreenshot={onOpenScreenshot}
            onPlaceholder={(name) => setStatus(`${name} · 即将推出`)}
            onError={(msg) => setStatus(msg)}
          />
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
