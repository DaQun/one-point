import { useCallback, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { AnnotateCanvas } from "./AnnotateCanvas";

type Phase = "select" | "preview" | "annotate";

interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/**
 * Fullscreen region-select overlay (screenshot window).
 * Drag a rectangle; Esc cancels; after release show copy/save/annotate/close.
 * Coordinates are converted to physical pixels via devicePixelRatio for GDI capture.
 */
export function ScreenshotOverlay() {
  const [phase, setPhase] = useState<Phase>("select");
  const [dragging, setDragging] = useState(false);
  const [origin, setOrigin] = useState<{ x: number; y: number } | null>(null);
  const [rect, setRect] = useState<Rect | null>(null);
  const [tempPath, setTempPath] = useState<string | null>(null);
  const [previewUrl, setPreviewUrl] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const overlayRef = useRef<HTMLDivElement>(null);

  const resetToSelect = useCallback(() => {
    setPhase("select");
    setDragging(false);
    setOrigin(null);
    setRect(null);
    setTempPath(null);
    setPreviewUrl(null);
    setStatus(null);
    setBusy(false);
  }, []);

  useEffect(() => {
    document.documentElement.classList.add("shot-root");
    document.body.classList.add("shot-root");
    return () => {
      document.documentElement.classList.remove("shot-root");
      document.body.classList.remove("shot-root");
    };
  }, []);

  // start_screenshot reuses a hidden webview; clear leftover preview state.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    listen("screenshot-reset", () => {
      resetToSelect();
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, [resetToSelect]);

  const closeOverlay = useCallback(async () => {
    try {
      await invoke("cancel_screenshot");
    } catch (e) {
      console.error("cancel_screenshot failed", e);
    }
  }, []);

  const captureFromRect = useCallback(async (r: Rect) => {
    if (r.w < 2 || r.h < 2) {
      setStatus("选区太小，请重新拖拽");
      setRect(null);
      setPhase("select");
      return;
    }
    setBusy(true);
    setStatus(null);
    try {
      // CSS / logical → physical pixels (DPI-aware).
      const dpr = window.devicePixelRatio || 1;
      const x = Math.round(r.x * dpr);
      const y = Math.round(r.y * dpr);
      const w = Math.max(1, Math.round(r.w * dpr));
      const h = Math.max(1, Math.round(r.h * dpr));
      const path = await invoke<string>("capture_region", {
        x,
        y,
        w,
        h,
        monitorIndex: 0,
      });
      setTempPath(path);
      setPreviewUrl(convertFileSrc(path));
      setPhase("preview");
    } catch (e) {
      console.error(e);
      setStatus(typeof e === "string" ? e : "截图失败");
      setPhase("select");
      setRect(null);
    } finally {
      setBusy(false);
    }
  }, []);

  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key !== "Escape") return;
      // Let AnnotateCanvas own Esc while typing text (stops at input handler).
      if (phase === "annotate" && (ev.target as HTMLElement | null)?.closest?.(".annotate__text-input")) {
        return;
      }
      ev.preventDefault();
      if (phase === "annotate") {
        setPhase("preview");
        setStatus(null);
        setBusy(false);
        return;
      }
      void closeOverlay();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [closeOverlay, phase]);

  const onPointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (phase !== "select" || busy) return;
    if (e.button !== 0) return;
    const el = overlayRef.current;
    if (!el) return;
    el.setPointerCapture(e.pointerId);
    const x = e.clientX;
    const y = e.clientY;
    setOrigin({ x, y });
    setRect({ x, y, w: 0, h: 0 });
    setDragging(true);
    setStatus(null);
  };

  const onPointerMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (!dragging || !origin) return;
    const x1 = origin.x;
    const y1 = origin.y;
    const x2 = e.clientX;
    const y2 = e.clientY;
    setRect({
      x: Math.min(x1, x2),
      y: Math.min(y1, y2),
      w: Math.abs(x2 - x1),
      h: Math.abs(y2 - y1),
    });
  };

  const onPointerUp = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (!dragging) return;
    setDragging(false);
    try {
      overlayRef.current?.releasePointerCapture(e.pointerId);
    } catch {
      /* ignore */
    }
    // Use latest geometry from event in case state lag.
    if (!origin) return;
    const r: Rect = {
      x: Math.min(origin.x, e.clientX),
      y: Math.min(origin.y, e.clientY),
      w: Math.abs(e.clientX - origin.x),
      h: Math.abs(e.clientY - origin.y),
    };
    setRect(r);
    if (r.w < 2 || r.h < 2) {
      setRect(null);
      setOrigin(null);
      return;
    }
    void captureFromRect(r);
  };

  const onCopy = async () => {
    if (!tempPath) return;
    setBusy(true);
    setStatus(null);
    try {
      await invoke("copy_image_file_to_clipboard", { path: tempPath });
      setStatus("已复制到剪贴板");
      // Brief feedback then close.
      setTimeout(() => {
        void invoke("finish_screenshot").catch(console.error);
      }, 280);
    } catch (e) {
      setStatus(typeof e === "string" ? e : "复制失败");
      setBusy(false);
    }
  };

  const onSave = async () => {
    if (!tempPath) return;
    setBusy(true);
    setStatus(null);
    try {
      const dest = await invoke<string>("save_screenshot", {
        tempPath,
        destDir: null,
      });
      setStatus(`已保存：${dest}`);
      setTimeout(() => {
        void invoke("finish_screenshot").catch(console.error);
      }, 480);
    } catch (e) {
      setStatus(typeof e === "string" ? e : "保存失败");
      setBusy(false);
    }
  };

  const onAnnotate = () => {
    if (!tempPath) return;
    setStatus(null);
    setPhase("annotate");
  };

  const onAnnotateBack = () => {
    setStatus(null);
    setBusy(false);
    setPhase("preview");
  };

  const onClose = () => {
    void closeOverlay();
  };

  const sizeLabel =
    rect && rect.w > 0 && rect.h > 0
      ? `${Math.round(rect.w)} × ${Math.round(rect.h)}`
      : null;

  return (
    <div
      ref={overlayRef}
      className={`shot-overlay${
        phase === "preview" || phase === "annotate" ? " shot-overlay--preview" : ""
      }${phase === "annotate" ? " shot-overlay--annotate" : ""}`}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
    >
      {phase === "select" && (
        <>
          <div className="shot-mask" aria-hidden />
          {rect && rect.w > 0 && rect.h > 0 ? (
            <div
              className="shot-rect"
              style={{
                left: rect.x,
                top: rect.y,
                width: rect.w,
                height: rect.h,
              }}
            />
          ) : null}
          <div className="shot-hint">
            <span>拖拽选择区域 · Esc 取消</span>
            {sizeLabel ? <span className="shot-hint__size">{sizeLabel}</span> : null}
          </div>
        </>
      )}

      {phase === "preview" && (
        <div className="shot-preview" onPointerDown={(e) => e.stopPropagation()}>
          {previewUrl ? (
            <img className="shot-preview__img" src={previewUrl} alt="截图预览" draggable={false} />
          ) : null}
          <div className="shot-toolbar" role="toolbar" aria-label="截图操作">
            <button type="button" disabled={busy || !tempPath} onClick={() => void onCopy()}>
              复制
            </button>
            <button type="button" disabled={busy || !tempPath} onClick={() => void onSave()}>
              保存
            </button>
            <button type="button" disabled={busy || !tempPath} onClick={onAnnotate}>
              标注
            </button>
            <button type="button" className="shot-toolbar__close" onClick={onClose}>
              关闭
            </button>
          </div>
          {status ? <p className="shot-status">{status}</p> : null}
        </div>
      )}

      {phase === "annotate" && tempPath ? (
        <AnnotateCanvas
          imagePath={tempPath}
          onBack={onAnnotateBack}
          onClose={onClose}
          onStatus={setStatus}
        />
      ) : null}

      {phase === "select" && status ? <p className="shot-status shot-status--float">{status}</p> : null}
      {busy && phase === "select" ? <p className="shot-status shot-status--float">正在截取…</p> : null}
    </div>
  );
}
