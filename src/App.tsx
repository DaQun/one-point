import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { FirstRunBanner } from "./pages/FirstRunPage";
import { PanelPage } from "./pages/PanelPage";
import "./App.css";

type View = "panel" | "settings" | "clipboard" | "screenshot" | "draft" | string;

interface NavigatePayload {
  view?: string;
}

function App() {
  const [view, setView] = useState<View>("panel");
  const [showFirstRun, setShowFirstRun] = useState(false);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const seen = await invoke<boolean>("get_first_run_seen");
        if (!cancelled) setShowFirstRun(!seen);
      } catch (e) {
        // Fail open: still show IME/hotkey banner if state cannot be read.
        console.error("get_first_run_seen failed", e);
        if (!cancelled) setShowFirstRun(true);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    // Prefer explicit theme attribute for Tab toggle; seed from system if unset.
    if (!document.documentElement.getAttribute("data-theme")) {
      const prefersDark = window.matchMedia("(prefers-color-scheme: dark)").matches;
      document.documentElement.setAttribute("data-theme", prefersDark ? "dark" : "light");
    }
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    listen<NavigatePayload>("navigate", (event) => {
      const next = event.payload?.view;
      if (typeof next === "string" && next.length > 0) {
        setView(next);
      }
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, []);

  const dismissFirstRun = useCallback(async () => {
    try {
      await invoke("set_first_run_seen", { seen: true });
    } catch (e) {
      console.error("set_first_run_seen failed", e);
    }
    setShowFirstRun(false);
  }, []);

  const openSettings = useCallback(() => {
    setView("settings");
  }, []);

  const isPanel = view === "panel";

  return (
    <main className="container app-shell">
      <div className="titlebar">
        <span className="titlebar__title" data-tauri-drag-region>
          浮光
        </span>
        {/* Drag only on title + spacer; keep actions outside so clicks stay reliable. */}
        <div className="titlebar__drag" data-tauri-drag-region aria-hidden />
        <div className="titlebar__actions">
          <button
            type="button"
            className="titlebar__btn"
            title="设置"
            onClick={() => setView("settings")}
          >
            设置
          </button>
          <button
            type="button"
            className="titlebar__btn"
            title="隐藏"
            onClick={() => void invoke("hide_panel").catch(console.error)}
          >
            ×
          </button>
        </div>
      </div>

      {showFirstRun ? (
        <FirstRunBanner onDismiss={dismissFirstRun} onOpenSettings={openSettings} />
      ) : null}

      {view === "settings" ? (
        <section className="view-settings">
          <h2>设置</h2>
          <p>热键与其它选项将在后续版本完善。默认唤起：Ctrl+Space。</p>
          <button type="button" onClick={() => setView("panel")}>
            返回面板
          </button>
        </section>
      ) : view === "clipboard" || view === "screenshot" || view === "draft" ? (
        <section className="view-placeholder">
          <h2>
            {view === "clipboard" ? "剪贴历史" : view === "screenshot" ? "截图" : "草稿"}
          </h2>
          <p>此功能将在后续任务接入。</p>
          <button type="button" onClick={() => setView("panel")}>
            返回面板
          </button>
        </section>
      ) : (
        <PanelPage active={isPanel} />
      )}
    </main>
  );
}

export default App;
