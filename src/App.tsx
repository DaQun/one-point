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
  if (windowLabel === "screenshot") {
    return <ScreenshotOverlay />;
  }
  return <MainApp />;
}

function MainApp() {
  const [view, setView] = useState<View>("panel");
  const [showFirstRun, setShowFirstRun] = useState(false);
  const [openSearchToken, setOpenSearchToken] = useState(0);
  const suppressBlurHideRef = useRef(false);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const seen = await invoke<boolean>("get_first_run_seen");
        if (!cancelled) setShowFirstRun(!seen);
      } catch (e) {
        console.error("get_first_run_seen failed", e);
        if (!cancelled) setShowFirstRun(true);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (!document.documentElement.getAttribute("data-theme")) {
      document.documentElement.setAttribute("data-theme", "light");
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

  useEffect(() => {
    if (view !== "panel") return;
    let cancelled = false;
    let hideTimer: number | undefined;
    let unlisten: (() => void) | undefined;
    let hadFocus = false;
    const win = getCurrentWindow();
    win.onFocusChanged(({ payload: focused }) => {
      if (cancelled) return;
      if (focused) {
        hadFocus = true;
        if (hideTimer !== undefined) {
          window.clearTimeout(hideTimer);
          hideTimer = undefined;
        }
        return;
      }
      if (!hadFocus) return;
      if (suppressBlurHideRef.current) return;
      if (hideTimer !== undefined) window.clearTimeout(hideTimer);
      hideTimer = window.setTimeout(() => {
        if (cancelled || suppressBlurHideRef.current || !hadFocus) return;
        hadFocus = false;
        void invoke("hide_panel").catch((err) => console.error("hide_panel on blur", err));
      }, 250);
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

  const openSettings = useCallback(() => setView("settings"), []);
  const openClipboard = useCallback(() => setView("clipboard"), []);
  const openScreenshot = useCallback(() => {
    void invoke("start_screenshot").catch(console.error);
  }, []);

  const onSuppressBlurHideChange = useCallback((suppress: boolean) => {
    suppressBlurHideRef.current = suppress;
  }, []);

  const isPanel = view === "panel";

  return (
    <main className={`container app-shell kf-shell${isPanel ? " kf-shell--home" : ""}`}>
      <header className="kf-topbar">
        <div className="kf-topbar__brand" data-tauri-drag-region>
          <span className="kf-topbar__logo" aria-hidden>
            F
          </span>
          <span className="kf-topbar__name">浮光</span>
          <span className="kf-topbar__badge">Win</span>
        </div>

        {isPanel ? (
          <button
            type="button"
            className="kf-topbar__search"
            onClick={() => {
              setView("panel");
              setOpenSearchToken((n) => n + 1);
            }}
          >
            <span className="kf-topbar__search-icon" aria-hidden>
              ⌕
            </span>
            <span className="kf-topbar__search-placeholder">
              搜索应用、文件、网页、命令…
            </span>
          </button>
        ) : (
          <div className="kf-topbar__search kf-topbar__search--spacer" data-tauri-drag-region />
        )}

        <div className="kf-topbar__actions">
          <button
            type="button"
            className="kf-topbar__icon"
            title="主页"
            onClick={() => setView("panel")}
          >
            ▦
          </button>
          <button
            type="button"
            className="kf-topbar__icon"
            title="剪贴板"
            onClick={openClipboard}
          >
            📋
          </button>
          <button
            type="button"
            className="kf-topbar__icon"
            title="设置"
            onClick={openSettings}
          >
            ⚙
          </button>
          <div className="kf-topbar__winbtns">
            <button
              type="button"
              className="kf-topbar__winbtn"
              title="隐藏"
              onClick={() => void invoke("hide_panel").catch(console.error)}
            >
              −
            </button>
            <button
              type="button"
              className="kf-topbar__winbtn kf-topbar__winbtn--close"
              title="隐藏"
              onClick={() => void invoke("hide_panel").catch(console.error)}
            >
              ×
            </button>
          </div>
        </div>
      </header>

      {showFirstRun && isPanel ? (
        <FirstRunBanner onDismiss={dismissFirstRun} onOpenSettings={openSettings} />
      ) : null}

      <div className="kf-body">
        {view === "settings" ? (
          <SettingsPage onBack={() => setView("panel")} />
        ) : view === "clipboard" ? (
          <ClipboardPanel onBack={() => setView("panel")} />
        ) : view === "screenshot" ? (
          <section className="view-placeholder">
            <h2>截图</h2>
            <p>正在打开全屏选区…</p>
            <button type="button" onClick={openScreenshot}>
              开始截图
            </button>
            <button type="button" onClick={() => setView("panel")}>
              返回
            </button>
          </section>
        ) : view === "draft" ? (
          <DraftPanel onBack={() => setView("panel")} />
        ) : (
          <PanelPage
            active={isPanel}
            onSuppressBlurHideChange={onSuppressBlurHideChange}
            onOpenSettings={openSettings}
            onOpenClipboard={openClipboard}
            onOpenScreenshot={openScreenshot}
            onImportExport={openSettings}
            openSearchToken={openSearchToken}
          />
        )}
      </div>
    </main>
  );
}

export default App;
