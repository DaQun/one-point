import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ClipboardPanel } from "./components/ClipboardPanel";
import { DraftPanel } from "./components/DraftPanel";
import { ScreenshotOverlay } from "./components/ScreenshotOverlay";
import { FirstRunBanner } from "./pages/FirstRunPage";
import { PanelPage } from "./pages/PanelPage";
import { SettingsPage } from "./pages/SettingsPage";
import "./App.css";

type View = "panel" | "settings" | "clipboard" | "screenshot" | "draft" | string;

interface NavigatePayload {
  view?: string;
}

function App() {
  const windowLabel = getCurrentWindow().label;
  // Dedicated fullscreen overlay window (tauri.conf label "screenshot").
  if (windowLabel === "screenshot") {
    return <ScreenshotOverlay />;
  }

  return <MainApp />;
}

function MainApp() {
  const [view, setView] = useState<View>("panel");
  const [showFirstRun, setShowFirstRun] = useState(false);
  // When true (e.g. BindWizard open), skip hide_panel on focus loss so native
  // file dialogs do not dismiss the launcher mid-bind. Settings uses view !== "panel".
  const suppressBlurHideRef = useRef(false);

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

  // Launcher polish: hide main panel when it loses focus (panel view only).
  // Debounce blur-hide so startup show / brief focus glitches do not instantly hide.
  // BindWizard sets suppressBlurHide so native file dialogs keep the panel.
  useEffect(() => {
    if (view !== "panel") return;
    let cancelled = false;
    let hideTimer: number | undefined;
    let unlisten: (() => void) | undefined;
    const win = getCurrentWindow();
    // Grace period after mount: do not auto-hide for the first 2s.
    const armedAt = Date.now() + 2000;
    win.onFocusChanged(({ payload: focused }) => {
      if (cancelled) return;
      if (focused) {
        if (hideTimer !== undefined) {
          window.clearTimeout(hideTimer);
          hideTimer = undefined;
        }
        return;
      }
      if (suppressBlurHideRef.current) return;
      if (Date.now() < armedAt) return;
      if (hideTimer !== undefined) window.clearTimeout(hideTimer);
      hideTimer = window.setTimeout(() => {
        if (cancelled || suppressBlurHideRef.current) return;
        void invoke("hide_panel").catch((err) => console.error("hide_panel on blur", err));
      }, 400);
    }).then((fn) => {
      if (cancelled) {
        fn();
        return;
      }
      unlisten = fn;
    });
    return () => {
      cancelled = true;
      if (hideTimer !== undefined) window.clearTimeout(hideTimer);
      unlisten?.();
    };
  }, [view]);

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

  const onSuppressBlurHideChange = useCallback((suppress: boolean) => {
    suppressBlurHideRef.current = suppress;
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
        <SettingsPage onBack={() => setView("panel")} />
      ) : view === "clipboard" ? (
        <ClipboardPanel onBack={() => setView("panel")} />
      ) : view === "screenshot" ? (
        <section className="view-placeholder">
          <h2>截图</h2>
          <p>正在打开全屏选区…若未出现可再次触发截图操作。</p>
          <button
            type="button"
            onClick={() => {
              void invoke("start_screenshot").catch(console.error);
            }}
          >
            开始截图
          </button>
          <button type="button" onClick={() => setView("panel")}>
            返回面板
          </button>
        </section>
      ) : view === "draft" ? (
        <DraftPanel onBack={() => setView("panel")} />
      ) : (
        <PanelPage
          active={isPanel}
          onSuppressBlurHideChange={onSuppressBlurHideChange}
        />
      )}
    </main>
  );
}

export default App;
