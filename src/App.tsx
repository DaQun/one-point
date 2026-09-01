import { useCallback, useEffect, useRef, useState } from "react";
import type { MouseEvent as ReactMouseEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open as shellOpen } from "@tauri-apps/plugin-shell";
import { ClipboardPanel } from "./components/ClipboardPanel";
import { DraftPanel } from "./components/DraftPanel";
import { PinView } from "./components/PinView";
import { ScreenshotOverlay } from "./components/ScreenshotOverlay";
import { FirstRunBanner } from "./pages/FirstRunPage";
import { PanelPage } from "./pages/PanelPage";
import { SettingsPage } from "./pages/SettingsPage";
import { applyAppearance } from "./lib/appearance";
import type { AppConfig } from "./lib/types";
import { checkForUpdates, type UpdateInfo } from "./lib/update";
import "./App.css";

type View = "panel" | "settings" | "clipboard" | "screenshot" | "draft" | string;

interface NavigatePayload {
  view?: string;
}

const SHOW_GRACE_MS = 800;
const BLUR_HIDE_DELAY_MS = 220;

function isTopbarControl(target: EventTarget | null): boolean {
  return (
    target instanceof Element &&
    Boolean(
      target.closest(
        "button,input,textarea,select,a,[role='button'],[contenteditable='true']",
      ),
    )
  );
}

function App() {
  const windowLabel = getCurrentWindow().label;
  if (windowLabel === "screenshot") {
    return <ScreenshotOverlay />;
  }
  if (windowLabel.startsWith("pin-")) {
    return <PinView />;
  }
  return <MainApp />;
}

function MainApp() {
  const [view, setView] = useState<View>("panel");
  const [showFirstRun, setShowFirstRun] = useState(false);
  const [openSearchToken, setOpenSearchToken] = useState(0);
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const suppressBlurHideRef = useRef(false);
  const hideOnBlurRef = useRef(true);
  const shownAtRef = useRef(Date.now());
  const blurTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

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
      try {
        const cfg = await invoke<AppConfig>("get_config");
        if (cancelled) return;
        hideOnBlurRef.current = cfg.settings.hide_on_blur !== false;
        applyAppearance(cfg.theme, cfg.accent);
        if (cfg.settings.auto_check_updates !== false) {
          try {
            const info = await checkForUpdates();
            if (!cancelled && info) setUpdate(info);
          } catch (e) {
            // Update feed unavailable — silently skip this round.
            console.warn("checkForUpdates failed", e);
          }
        }
      } catch {
        /* keep defaults */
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
    let unlistenNav: (() => void) | undefined;
    let unlistenShown: (() => void) | undefined;
    listen<NavigatePayload>("navigate", (event) => {
      const next = event.payload?.view;
      if (typeof next === "string" && next.length > 0) {
        setView(next);
      }
    }).then((fn) => {
      unlistenNav = fn;
    });
    listen("panel-shown", () => {
      shownAtRef.current = Date.now();
      setView("panel");
      requestAnimationFrame(() => {
        requestAnimationFrame(() => {
          window.dispatchEvent(new Event("resize"));
        });
      });
    }).then((fn) => {
      unlistenShown = fn;
    });
    return () => {
      unlistenNav?.();
      unlistenShown?.();
    };
  }, []);

  useEffect(() => {
    const win = getCurrentWindow();
    let unlisten: (() => void) | undefined;
    win.onFocusChanged(({ payload: focused }) => {
      if (focused) {
        if (blurTimerRef.current) {
          clearTimeout(blurTimerRef.current);
          blurTimerRef.current = null;
        }
        return;
      }
      if (!hideOnBlurRef.current || suppressBlurHideRef.current) return;
      if (Date.now() - shownAtRef.current < SHOW_GRACE_MS) return;
      if (blurTimerRef.current) clearTimeout(blurTimerRef.current);
      blurTimerRef.current = setTimeout(() => {
        blurTimerRef.current = null;
        if (suppressBlurHideRef.current || document.hasFocus()) return;
        void invoke("hide_panel").catch(console.error);
      }, BLUR_HIDE_DELAY_MS);
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
      if (blurTimerRef.current) clearTimeout(blurTimerRef.current);
    };
  }, []);

  const isPanel = view === "panel";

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

  const onHideOnBlurChange = useCallback((enabled: boolean) => {
    hideOnBlurRef.current = enabled;
  }, []);

  const onTopbarMouseDown = useCallback((event: ReactMouseEvent<HTMLElement>) => {
    if (event.button !== 0 || event.detail > 1 || isTopbarControl(event.target)) {
      return;
    }

    event.preventDefault();
    void invoke("drag_main_window").catch(console.error);
  }, []);

  const onOpenRelease = useCallback((url: string) => {
    void shellOpen(url).catch(console.error);
  }, []);

  return (
    <main className={`container app-shell kf-shell${isPanel ? " kf-shell--home" : ""}`}>
      <header className="kf-topbar" onMouseDown={onTopbarMouseDown}>
        <div className="kf-topbar__brand">
          <span className="kf-topbar__logo" aria-hidden>
            一
          </span>
          <span className="kf-topbar__name">一点</span>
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
              搜索应用、键位、剪贴…
            </span>
          </button>
        ) : (
          <div className="kf-topbar__search kf-topbar__search--spacer" />
        )}

        <div className="kf-topbar__actions">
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

      {update && isPanel ? (
        <div className="update-banner" role="status">
          <span className="update-banner__text">
            发现新版本 v{update.latest}（当前 v{update.current}）
          </span>
          <div className="update-banner__actions">
            <button type="button" onClick={() => onOpenRelease(update.pageUrl)}>
              查看更新
            </button>
            <button type="button" onClick={() => setUpdate(null)}>
              忽略
            </button>
          </div>
        </div>
      ) : null}

      <div className="kf-body">
        {view === "settings" ? (
          <SettingsPage
            onBack={() => setView("panel")}
            onSuppressBlurHideChange={onSuppressBlurHideChange}
            onHideOnBlurChange={onHideOnBlurChange}
          />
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
            openSearchToken={openSearchToken}
          />
        )}
      </div>
    </main>
  );
}

export default App;
