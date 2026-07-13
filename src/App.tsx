import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { FirstRunBanner } from "./pages/FirstRunPage";
import "./App.css";

type View = "panel" | "settings" | string;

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

  return (
    <main className="container app-shell">
      {showFirstRun ? (
        <FirstRunBanner onDismiss={dismissFirstRun} onOpenSettings={openSettings} />
      ) : null}

      <header className="app-header">
        <h1>浮光</h1>
        <p className="app-subtitle">Windows 启动器</p>
      </header>

      {view === "settings" ? (
        <section className="view-settings">
          <h2>设置</h2>
          <p>热键与其它选项将在后续版本完善。默认唤起：Ctrl+Space。</p>
          <button type="button" onClick={() => setView("panel")}>
            返回面板
          </button>
        </section>
      ) : (
        <section className="view-panel">
          <p>面板（键位网格见后续任务）</p>
          <p className="hint">托盘菜单 · 全局热键 Ctrl+Space 唤起</p>
        </section>
      )}
    </main>
  );
}

export default App;
