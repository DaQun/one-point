import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { AnnotateCanvas } from "./AnnotateCanvas";

/**
 * Fullscreen region select (screenshot webview).
 *
 * Freeze-only pipeline (no live capture_region, no window snap):
 * - Selection is always **normalized 0..1** relative to the overlay (= freeze image).
 * - CSS uses **percentage** left/top/width/height.
 * - Crop sends only nx/ny/nw/nh; Rust multiplies by full-res freeze pixels in session.
 */

type Phase = "select" | "adjust" | "annotate";
type ResizeHandle = "n" | "s" | "e" | "w" | "ne" | "nw" | "se" | "sw";

/** Normalized rect: x,y,w,h each in [0,1]. */
interface NormRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

interface ScreenshotResetPayload {
  monitorIndex: number;
  freezePath?: string;
  pixelWidth?: number;
  pixelHeight?: number;
  monitorCount?: number;
}

const HANDLES: ResizeHandle[] = ["n", "s", "e", "w", "ne", "nw", "se", "sw"];
const MIN_NORM = 0.002; // ~0.2% of screen — reject tiny drags

function clamp01(v: number): number {
  return Math.min(1, Math.max(0, v));
}

function clampNorm(r: NormRect): NormRect {
  let { x, y, w, h } = r;
  w = Math.min(1, Math.max(MIN_NORM, w));
  h = Math.min(1, Math.max(MIN_NORM, h));
  x = clamp01(x);
  y = clamp01(y);
  if (x + w > 1) x = 1 - w;
  if (y + h > 1) y = 1 - h;
  return { x, y, w, h };
}

/** Pointer client coords → 0..1 relative to overlay element. */
function clientToNorm(
  clientX: number,
  clientY: number,
  el: HTMLElement | null,
): { x: number; y: number } {
  if (!el) {
    const w = Math.max(window.innerWidth, 1);
    const h = Math.max(window.innerHeight, 1);
    return {
      x: clamp01(clientX / w),
      y: clamp01(clientY / h),
    };
  }
  const br = el.getBoundingClientRect();
  const bw = Math.max(br.width, 1e-6);
  const bh = Math.max(br.height, 1e-6);
  return {
    x: clamp01((clientX - br.left) / bw),
    y: clamp01((clientY - br.top) / bh),
  };
}

function buildNorm(
  x1: number,
  y1: number,
  x2: number,
  y2: number,
  square: boolean,
): NormRect {
  let w = Math.abs(x2 - x1);
  let h = Math.abs(y2 - y1);
  if (square) {
    const side = Math.max(w, h);
    w = side;
    h = side;
  }
  const x = x2 >= x1 ? x1 : x1 - w;
  const y = y2 >= y1 ? y1 : y1 - h;
  return clampNorm({ x, y, w, h });
}

function applyResizeNorm(
  origin: NormRect,
  handle: ResizeHandle,
  cx: number,
  cy: number,
  square: boolean,
): NormRect {
  let { x, y, w, h } = origin;
  const right = x + w;
  const bottom = y + h;

  if (handle.includes("e")) w = Math.max(MIN_NORM, cx - x);
  if (handle.includes("s")) h = Math.max(MIN_NORM, cy - y);
  if (handle.includes("w")) {
    const nr = right;
    x = Math.min(cx, nr - MIN_NORM);
    w = nr - x;
  }
  if (handle.includes("n")) {
    const nb = bottom;
    y = Math.min(cy, nb - MIN_NORM);
    h = nb - y;
  }

  if (square) {
    const side = Math.max(w, h);
    if (handle.includes("e") || handle === "n" || handle === "s") w = side;
    if (handle.includes("s") || handle === "e" || handle === "w") h = side;
    if (handle.includes("w")) {
      x = right - side;
      w = side;
    }
    if (handle.includes("n")) {
      y = bottom - side;
      h = side;
    }
  }

  return clampNorm({ x, y, w, h });
}

function handleCursor(handle: ResizeHandle): string {
  switch (handle) {
    case "n":
    case "s":
      return "ns-resize";
    case "e":
    case "w":
      return "ew-resize";
    case "ne":
    case "sw":
      return "nesw-resize";
    case "nw":
    case "se":
      return "nwse-resize";
  }
}

/** Percentage styles for a normalized rect. */
function normStyle(r: NormRect): CSSProperties {
  return {
    left: `${r.x * 100}%`,
    top: `${r.y * 100}%`,
    width: `${r.w * 100}%`,
    height: `${r.h * 100}%`,
  };
}

function handleStyleNorm(r: NormRect, handle: ResizeHandle): CSSProperties {
  const size = 10;
  const half = size / 2;
  let leftPct = r.x + r.w / 2;
  let topPct = r.y + r.h / 2;
  if (handle.includes("w")) leftPct = r.x;
  if (handle.includes("e")) leftPct = r.x + r.w;
  if (handle.includes("n")) topPct = r.y;
  if (handle.includes("s")) topPct = r.y + r.h;
  if (handle === "n" || handle === "s") leftPct = r.x + r.w / 2;
  if (handle === "e" || handle === "w") topPct = r.y + r.h / 2;
  return {
    left: `calc(${leftPct * 100}% - ${half}px)`,
    top: `calc(${topPct * 100}% - ${half}px)`,
    width: size,
    height: size,
    cursor: handleCursor(handle),
  };
}

function clampToolbarFromNorm(r: NormRect): { left: number; top: number } {
  const pad = 8;
  const barH = 48;
  const barW = 420;
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  let left = r.x * vw;
  let top = (r.y + r.h) * vh + pad;
  if (top + barH > vh - pad) {
    top = Math.max(pad, r.y * vh - barH - pad);
  }
  if (left + barW > vw - pad) {
    left = Math.max(pad, vw - barW - pad);
  }
  if (left < pad) left = pad;
  return { left, top };
}

function physLabel(r: NormRect, pw: number, ph: number): string {
  const w = Math.max(1, Math.round(r.w * Math.max(pw, 1)));
  const h = Math.max(1, Math.round(r.h * Math.max(ph, 1)));
  return `${w} × ${h}`;
}

export function ScreenshotOverlay() {
  const [phase, setPhase] = useState<Phase>("select");
  const [dragging, setDragging] = useState(false);
  const [rect, setRect] = useState<NormRect | null>(null);
  const [cursor, setCursor] = useState<{ x: number; y: number } | null>(null);
  const [tempPath, setTempPath] = useState<string | null>(null);
  const [freezePath, setFreezePath] = useState<string | null>(null);
  const [freezeUrl, setFreezeUrl] = useState<string | null>(null);
  const [pixelW, setPixelW] = useState(0);
  const [pixelH, setPixelH] = useState(0);
  const [status, setStatus] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [selectedMonitor, setSelectedMonitor] = useState(0);
  const [monitorCount, setMonitorCount] = useState(1);

  const overlayRef = useRef<HTMLDivElement>(null);
  const shiftRef = useRef(false);
  const draggingRef = useRef(false);
  const originRef = useRef<{ x: number; y: number } | null>(null);
  const adjustModeRef = useRef<"move" | ResizeHandle | null>(null);
  const adjustStartRef = useRef<{
    pointerX: number;
    pointerY: number;
    rect: NormRect;
  } | null>(null);
  const pendingPointerRef = useRef<{
    x: number;
    y: number;
    square: boolean;
  } | null>(null);
  const pointerFrameRef = useRef<number | null>(null);
  const resetVersionRef = useRef(0);
  const captureVersionRef = useRef(0);
  const finishTimerRef = useRef<number | null>(null);
  const pixelRef = useRef({ w: 0, h: 0 });

  const clearFinishTimer = useCallback(() => {
    if (finishTimerRef.current != null) {
      window.clearTimeout(finishTimerRef.current);
      finishTimerRef.current = null;
    }
  }, []);

  const cancelPointerFrame = useCallback(() => {
    if (pointerFrameRef.current != null) {
      window.cancelAnimationFrame(pointerFrameRef.current);
      pointerFrameRef.current = null;
    }
    pendingPointerRef.current = null;
  }, []);

  const resetSelectionOnly = useCallback(() => {
    captureVersionRef.current += 1;
    clearFinishTimer();
    cancelPointerFrame();
    draggingRef.current = false;
    originRef.current = null;
    adjustModeRef.current = null;
    adjustStartRef.current = null;
    setPhase("select");
    setDragging(false);
    setRect(null);
    setCursor(null);
    setTempPath(null);
    setStatus(null);
    setBusy(false);
  }, [cancelPointerFrame, clearFinishTimer]);

  const resetToSelect = useCallback(() => {
    resetVersionRef.current += 1;
    resetSelectionOnly();
    setFreezePath(null);
    setFreezeUrl(null);
    setPixelW(0);
    setPixelH(0);
    pixelRef.current = { w: 0, h: 0 };
  }, [resetSelectionOnly]);

  const closeOverlay = useCallback(async () => {
    resetVersionRef.current += 1;
    captureVersionRef.current += 1;
    clearFinishTimer();
    cancelPointerFrame();
    draggingRef.current = false;
    originRef.current = null;
    try {
      await invoke("cancel_screenshot");
    } catch (e) {
      console.error("[FuGuang/浮光] cancel_screenshot failed", e);
    }
  }, [cancelPointerFrame, clearFinishTimer]);

  /** Empty freeze or image load failure: Chinese status then cancel. */
  const failFreeze = useCallback(
    (msg: string) => {
      setStatus(msg);
      setFreezePath(null);
      setFreezeUrl(null);
      setBusy(false);
      window.setTimeout(() => {
        void closeOverlay();
      }, 600);
    },
    [closeOverlay],
  );

  useEffect(() => {
    document.documentElement.classList.add("shot-root");
    document.body.classList.add("shot-root");
    return () => {
      document.documentElement.classList.remove("shot-root");
      document.body.classList.remove("shot-root");
    };
  }, []);

  useEffect(
    () => () => {
      clearFinishTimer();
      cancelPointerFrame();
    },
    [cancelPointerFrame, clearFinishTimer],
  );

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    listen<ScreenshotResetPayload>("screenshot-reset", (event) => {
      if (cancelled) return;
      const path = event.payload?.freezePath?.trim() || "";
      const pw = event.payload?.pixelWidth || 0;
      const ph = event.payload?.pixelHeight || 0;

      resetToSelect();
      setSelectedMonitor(event.payload?.monitorIndex ?? 0);
      setMonitorCount(Math.max(1, event.payload?.monitorCount ?? 1));
      if (pw > 0 && ph > 0) {
        setPixelW(pw);
        setPixelH(ph);
        pixelRef.current = { w: pw, h: ph };
      }
      if (!path) {
        setFreezePath(null);
        setFreezeUrl(null);
        setStatus("冻结画面失败，已取消截图");
        window.setTimeout(() => {
          void invoke("cancel_screenshot").catch((e) =>
            console.error("[FuGuang/浮光] cancel after empty freeze", e),
          );
        }, 600);
        return;
      }
      setFreezePath(path);
      setFreezeUrl(convertFileSrc(path));
      setPhase("select");
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [resetToSelect]);

  useEffect(() => {
    const onDown = (e: KeyboardEvent) => {
      if (e.key === "Shift") shiftRef.current = true;
    };
    const onUp = (e: KeyboardEvent) => {
      if (e.key === "Shift") shiftRef.current = false;
    };
    window.addEventListener("keydown", onDown);
    window.addEventListener("keyup", onUp);
    return () => {
      window.removeEventListener("keydown", onDown);
      window.removeEventListener("keyup", onUp);
    };
  }, []);

  useEffect(() => {
    const onBlur = () => {
      shiftRef.current = false;
      if (!draggingRef.current && !adjustModeRef.current) return;
      cancelPointerFrame();
      draggingRef.current = false;
      originRef.current = null;
      adjustModeRef.current = null;
      adjustStartRef.current = null;
      setDragging(false);
      if (phase === "select") setRect(null);
      setCursor(null);
    };
    window.addEventListener("blur", onBlur);
    return () => window.removeEventListener("blur", onBlur);
  }, [cancelPointerFrame, phase]);

  const scheduleFinish = useCallback(
    (delay: number) => {
      clearFinishTimer();
      const sessionVersion = resetVersionRef.current;
      finishTimerRef.current = window.setTimeout(() => {
        finishTimerRef.current = null;
        if (sessionVersion === resetVersionRef.current) {
          void invoke("finish_screenshot").catch((e) =>
            console.error("[FuGuang/浮光] finish_screenshot failed", e),
          );
        }
      }, delay);
    },
    [clearFinishTimer],
  );

  const cropFromRect = useCallback(async (r: NormRect) => {
    const nx = Number(r.x);
    const ny = Number(r.y);
    const nw = Number(r.w);
    const nh = Number(r.h);
    if (
      !Number.isFinite(nx) ||
      !Number.isFinite(ny) ||
      !Number.isFinite(nw) ||
      !Number.isFinite(nh) ||
      nw < MIN_NORM ||
      nh < MIN_NORM
    ) {
      throw new Error(
        `选区太小或无效 (${nx.toFixed?.(4) ?? nx}, ${ny.toFixed?.(4) ?? ny}, ${nw.toFixed?.(4) ?? nw}, ${nh.toFixed?.(4) ?? nh})`,
      );
    }
    // Nested object IPC (same pattern as set_binding({ binding }) — bare f64 keys fail InvalidArgs).
    const rect = { nx, ny, nw, nh };
    console.info("[FuGuang/浮光] crop rect", rect, {
      freezePath,
      pixels: pixelRef.current,
    });
    return invoke<string>("crop_screenshot_region", { rect });
  }, [freezePath]);

  const onCopy = useCallback(async () => {
    if (!rect || busy) return;
    setBusy(true);
    setStatus(null);
    const captureVersion = ++captureVersionRef.current;
    try {
      const path = tempPath ?? (await cropFromRect(rect));
      if (captureVersion !== captureVersionRef.current) return;
      setTempPath(path);
      await invoke("copy_image_file_to_clipboard", { path });
      if (captureVersion !== captureVersionRef.current) return;
      setStatus("已复制到剪贴板");
      scheduleFinish(180);
    } catch (e) {
      if (captureVersion !== captureVersionRef.current) return;
      const msg =
        typeof e === "string"
          ? e
          : e instanceof Error
            ? e.message
            : "复制失败";
      setStatus(msg);
      setBusy(false);
    }
  }, [rect, busy, tempPath, cropFromRect, scheduleFinish]);

  const onSave = useCallback(async () => {
    if (!rect || busy) return;
    setBusy(true);
    setStatus(null);
    const captureVersion = ++captureVersionRef.current;
    try {
      const path = tempPath ?? (await cropFromRect(rect));
      if (captureVersion !== captureVersionRef.current) return;
      setTempPath(path);
      const dest = await invoke<string>("save_screenshot", {
        tempPath: path,
        destDir: null,
      });
      if (captureVersion !== captureVersionRef.current) return;
      setStatus(`已保存：${dest}`);
      scheduleFinish(360);
    } catch (e) {
      if (captureVersion !== captureVersionRef.current) return;
      setStatus(typeof e === "string" ? e : "保存失败");
      setBusy(false);
    }
  }, [rect, busy, tempPath, cropFromRect, scheduleFinish]);

  const onAnnotate = useCallback(async () => {
    if (!rect || busy) return;
    setBusy(true);
    setStatus(null);
    const captureVersion = ++captureVersionRef.current;
    try {
      const path = tempPath ?? (await cropFromRect(rect));
      if (captureVersion !== captureVersionRef.current) return;
      setTempPath(path);
      setPhase("annotate");
      setBusy(false);
    } catch (e) {
      if (captureVersion !== captureVersionRef.current) return;
      setStatus(typeof e === "string" ? e : "进入标注失败");
      setBusy(false);
    }
  }, [rect, busy, tempPath, cropFromRect]);

  const onReselect = useCallback(() => {
    resetSelectionOnly();
  }, [resetSelectionOnly]);

  const switchMonitor = useCallback(
    async (nextIndex: number) => {
      if (busy || monitorCount <= 1) return;
      const idx = ((nextIndex % monitorCount) + monitorCount) % monitorCount;
      if (idx === selectedMonitor) return;
      setBusy(true);
      setStatus(null);
      try {
        await invoke("switch_screenshot_monitor", { monitorIndex: idx });
      } catch (e) {
        setStatus(typeof e === "string" ? e : "切换显示器失败");
        setBusy(false);
      }
    },
    [busy, monitorCount, selectedMonitor],
  );

  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => {
      if (
        phase === "annotate" &&
        (ev.target as HTMLElement | null)?.closest?.(".annotate__text-input")
      ) {
        return;
      }

      if (ev.key === "Escape") {
        ev.preventDefault();
        void closeOverlay();
        return;
      }

      if (
        phase === "select" &&
        (ev.key === " " || ev.code === "Space") &&
        !draggingRef.current
      ) {
        ev.preventDefault();
        void closeOverlay();
        return;
      }

      if ((phase === "select" || phase === "adjust") && !busy && monitorCount > 1) {
        if (ev.key === "Tab") {
          ev.preventDefault();
          void switchMonitor(selectedMonitor + (ev.shiftKey ? -1 : 1));
          return;
        }
        if (ev.key === "[" || ev.key === "PageUp") {
          ev.preventDefault();
          void switchMonitor(selectedMonitor - 1);
          return;
        }
        if (ev.key === "]" || ev.key === "PageDown") {
          ev.preventDefault();
          void switchMonitor(selectedMonitor + 1);
          return;
        }
      }

      if (phase === "adjust" && rect && !busy) {
        const step =
          (ev.shiftKey ? 10 : 1) / Math.max(pixelW || window.innerWidth, 1);
        let dx = 0;
        let dy = 0;
        if (ev.key === "ArrowLeft") dx = -step;
        if (ev.key === "ArrowRight") dx = step;
        if (ev.key === "ArrowUp") dy = -step;
        if (ev.key === "ArrowDown") dy = step;
        if (dx !== 0 || dy !== 0) {
          ev.preventDefault();
          setRect((prev) =>
            prev
              ? clampNorm({
                  x: prev.x + dx,
                  y: prev.y + dy,
                  w: prev.w,
                  h: prev.h,
                })
              : prev,
          );
          setTempPath(null);
          return;
        }
      }

      if (phase !== "adjust" || busy) return;

      if (
        ev.key === "Enter" ||
        ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "c")
      ) {
        ev.preventDefault();
        void onCopy();
        return;
      }
      if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "s") {
        ev.preventDefault();
        void onSave();
        return;
      }
      if (
        !ev.ctrlKey &&
        !ev.metaKey &&
        !ev.altKey &&
        (ev.key === "a" || ev.key === "A")
      ) {
        ev.preventDefault();
        void onAnnotate();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [
    closeOverlay,
    phase,
    busy,
    onCopy,
    onSave,
    onAnnotate,
    monitorCount,
    selectedMonitor,
    switchMonitor,
    rect,
    pixelW,
  ]);

  const queuePointerRender = useCallback(
    (clientX: number, clientY: number, square: boolean) => {
      const p = clientToNorm(clientX, clientY, overlayRef.current);
      pendingPointerRef.current = { x: p.x, y: p.y, square };
      if (pointerFrameRef.current != null) return;
      pointerFrameRef.current = window.requestAnimationFrame(() => {
        pointerFrameRef.current = null;
        const point = pendingPointerRef.current;
        pendingPointerRef.current = null;
        if (!point) return;

        const start = originRef.current;
        if (draggingRef.current && start) {
          setRect(buildNorm(start.x, start.y, point.x, point.y, point.square));
          return;
        }

        const adjust = adjustModeRef.current;
        const adjStart = adjustStartRef.current;
        if (adjust && adjStart) {
          if (adjust === "move") {
            const dx = point.x - adjStart.pointerX;
            const dy = point.y - adjStart.pointerY;
            setRect(
              clampNorm({
                x: adjStart.rect.x + dx,
                y: adjStart.rect.y + dy,
                w: adjStart.rect.w,
                h: adjStart.rect.h,
              }),
            );
          } else {
            setRect(
              applyResizeNorm(
                adjStart.rect,
                adjust,
                point.x,
                point.y,
                point.square,
              ),
            );
          }
          setTempPath(null);
          return;
        }

        setCursor({ x: point.x, y: point.y });
      });
    },
    [],
  );

  const beginAdjust = useCallback((next: NormRect) => {
    const clamped = clampNorm(next);
    if (clamped.w < MIN_NORM || clamped.h < MIN_NORM) {
      setRect(null);
      setPhase("select");
      return;
    }
    setRect(clamped);
    setTempPath(null);
    setPhase("adjust");
    setCursor(null);
  }, []);

  const onPointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (phase === "annotate" || busy) return;
    if (e.button === 2) {
      e.preventDefault();
      if (phase === "adjust") onReselect();
      else void closeOverlay();
      return;
    }
    if (e.button !== 0) return;
    if (phase === "adjust") return;

    cancelPointerFrame();
    const el = overlayRef.current;
    if (!el) return;
    el.setPointerCapture(e.pointerId);
    const p = clientToNorm(e.clientX, e.clientY, el);
    originRef.current = p;
    draggingRef.current = true;
    setRect({ x: p.x, y: p.y, w: 0, h: 0 });
    setCursor(null);
    setDragging(true);
    setStatus(null);
  };

  const onPointerMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (phase === "annotate") return;
    queuePointerRender(e.clientX, e.clientY, shiftRef.current || e.shiftKey);
  };

  const onPointerUp = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (adjustModeRef.current) {
      cancelPointerFrame();
      adjustModeRef.current = null;
      adjustStartRef.current = null;
      setDragging(false);
      try {
        overlayRef.current?.releasePointerCapture(e.pointerId);
      } catch {
        /* ignore */
      }
      return;
    }

    if (!draggingRef.current) return;
    cancelPointerFrame();
    draggingRef.current = false;
    setDragging(false);
    try {
      overlayRef.current?.releasePointerCapture(e.pointerId);
    } catch {
      /* ignore */
    }
    const start = originRef.current;
    originRef.current = null;
    if (!start) return;

    const end = clientToNorm(e.clientX, e.clientY, overlayRef.current);
    const square = shiftRef.current || e.shiftKey;
    const r = buildNorm(start.x, start.y, end.x, end.y, square);
    if (r.w < MIN_NORM || r.h < MIN_NORM) {
      setRect(null);
      setPhase("select");
      return;
    }
    beginAdjust(r);
  };

  const onPointerCancel = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (adjustModeRef.current) {
      adjustModeRef.current = null;
      adjustStartRef.current = null;
    }
    if (!draggingRef.current) return;
    cancelPointerFrame();
    draggingRef.current = false;
    originRef.current = null;
    setDragging(false);
    if (phase === "select") {
      setRect(null);
      setCursor(null);
    }
    try {
      overlayRef.current?.releasePointerCapture(e.pointerId);
    } catch {
      /* already released */
    }
  };

  const onHandlePointerDown = (
    e: ReactPointerEvent<HTMLDivElement>,
    handle: ResizeHandle,
  ) => {
    if (phase !== "adjust" || !rect || busy) return;
    e.stopPropagation();
    e.preventDefault();
    overlayRef.current?.setPointerCapture(e.pointerId);
    const p = clientToNorm(e.clientX, e.clientY, overlayRef.current);
    adjustModeRef.current = handle;
    adjustStartRef.current = {
      pointerX: p.x,
      pointerY: p.y,
      rect: { ...rect },
    };
    setDragging(true);
    setTempPath(null);
  };

  const onMovePointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (phase !== "adjust" || !rect || busy) return;
    e.stopPropagation();
    e.preventDefault();
    overlayRef.current?.setPointerCapture(e.pointerId);
    const p = clientToNorm(e.clientX, e.clientY, overlayRef.current);
    adjustModeRef.current = "move";
    adjustStartRef.current = {
      pointerX: p.x,
      pointerY: p.y,
      rect: { ...rect },
    };
    setDragging(true);
    setTempPath(null);
  };

  const onAnnotateBack = () => {
    setStatus(null);
    setBusy(false);
    setPhase("adjust");
  };

  const onAnnotateClose = () => {
    void invoke("finish_screenshot").catch((e) =>
      console.error("[FuGuang/浮光] finish_screenshot failed", e),
    );
  };

  const onClose = () => {
    void closeOverlay();
  };

  const onFreezeError = () => {
    failFreeze("冻结画面加载失败，已取消截图");
  };

  const sizeLabel =
    rect && rect.w > 0 && rect.h > 0
      ? physLabel(rect, pixelW || pixelRef.current.w, pixelH || pixelRef.current.h)
      : null;

  const showFreeze =
    Boolean(freezeUrl) && (phase === "select" || phase === "adjust");
  const showCrosshair =
    phase === "select" && cursor && !busy && !draggingRef.current;
  const activeRect =
    phase === "select" && dragging && rect
      ? rect
      : phase === "adjust"
        ? rect
        : null;

  return (
    <div
      ref={overlayRef}
      className={`shot-overlay${
        phase === "adjust" || phase === "annotate" ? " shot-overlay--preview" : ""
      }${phase === "annotate" ? " shot-overlay--annotate" : ""}${
        freezeUrl ? " shot-overlay--freeze" : ""
      }`}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerCancel}
      onPointerLeave={() => {
        if (!draggingRef.current && !adjustModeRef.current) setCursor(null);
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        if (phase === "adjust") onReselect();
        else if (phase === "select") void closeOverlay();
      }}
      onDoubleClick={(e) => {
        if (phase === "adjust" && rect) {
          e.preventDefault();
          void onCopy();
        }
      }}
    >
      {showFreeze ? (
        <img
          className={`shot-freeze${phase === "adjust" ? " shot-freeze--dim" : ""}`}
          src={freezeUrl!}
          alt=""
          draggable={false}
          decoding="async"
          onError={onFreezeError}
        />
      ) : null}

      {phase === "select" || phase === "adjust" ? (
        <>
          {!freezeUrl ? <div className="shot-mask" aria-hidden /> : null}
          {freezeUrl && phase === "select" ? (
            <div className="shot-mask shot-mask--on-freeze" aria-hidden />
          ) : null}

          {showCrosshair && cursor ? (
            <>
              <div
                className="shot-crosshair shot-crosshair--h"
                style={{ top: `${cursor.y * 100}%` }}
              />
              <div
                className="shot-crosshair shot-crosshair--v"
                style={{ left: `${cursor.x * 100}%` }}
              />
            </>
          ) : null}

          {phase === "select" && activeRect && activeRect.w > 0 && activeRect.h > 0 ? (
            <>
              <div className="shot-rect" style={normStyle(activeRect)} />
              {sizeLabel ? (
                <div
                  className="shot-size-chip"
                  style={{
                    left: `${activeRect.x * 100}%`,
                    top: `calc(${(activeRect.y + activeRect.h) * 100}% + 6px)`,
                  }}
                >
                  {sizeLabel}
                  {shiftRef.current ? (
                    <span className="shot-size-chip__hint">正方形</span>
                  ) : null}
                </div>
              ) : null}
            </>
          ) : null}

          {phase === "select" ? (
            <div className="shot-hint">
              <span>拖拽选区</span>
              {sizeLabel ? <span className="shot-hint__size">{sizeLabel}</span> : null}
              <span className="shot-hint__mode">已冻结画面</span>
              {monitorCount > 1 ? (
                <span className="shot-hint__mode">
                  显示器 {selectedMonitor + 1}/{monitorCount}（Tab / [ ] 切换）
                </span>
              ) : null}
            </div>
          ) : null}

          {phase === "select" && monitorCount > 1 ? (
            <div
              className="shot-toolbar shot-toolbar--float"
              style={{ left: 12, top: 12 }}
              onPointerDown={(e) => e.stopPropagation()}
            >
              <div className="shot-toolbar">
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void switchMonitor(selectedMonitor - 1)}
                >
                  上一屏
                </button>
                <span className="shot-hint__mode">
                  {selectedMonitor + 1}/{monitorCount}
                </span>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void switchMonitor(selectedMonitor + 1)}
                >
                  下一屏
                </button>
              </div>
            </div>
          ) : null}

          {phase === "adjust" && rect ? (
            <div className="shot-inline-preview">
              <div
                className="shot-rect shot-rect--adjust"
                style={normStyle(rect)}
                onPointerDown={onMovePointerDown}
              />
              {HANDLES.map((handle) => (
                <div
                  key={handle}
                  className={`shot-handle shot-handle--${handle}`}
                  style={handleStyleNorm(rect, handle)}
                  onPointerDown={(e) => onHandlePointerDown(e, handle)}
                />
              ))}
              {sizeLabel ? (
                <div
                  className="shot-size-chip shot-size-chip--preview"
                  style={{
                    left: `${rect.x * 100}%`,
                    top: `calc(${rect.y * 100}% - 28px)`,
                  }}
                >
                  {sizeLabel}
                </div>
              ) : null}
              <div
                className="shot-toolbar shot-toolbar--float"
                style={clampToolbarFromNorm(rect)}
                onPointerDown={(e) => e.stopPropagation()}
              >
                <div className="shot-toolbar">
                  <button
                    type="button"
                    className="shot-toolbar__primary"
                    disabled={busy}
                    onClick={() => void onCopy()}
                  >
                    复制
                  </button>
                  <button type="button" disabled={busy} onClick={() => void onSave()}>
                    保存
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void onAnnotate()}
                  >
                    标注
                  </button>
                  <button type="button" disabled={busy} onClick={onReselect}>
                    重选
                  </button>
                  {monitorCount > 1 ? (
                    <>
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => void switchMonitor(selectedMonitor - 1)}
                      >
                        上一屏
                      </button>
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => void switchMonitor(selectedMonitor + 1)}
                      >
                        下一屏
                      </button>
                    </>
                  ) : null}
                  <button
                    type="button"
                    className="shot-toolbar__close"
                    disabled={busy}
                    onClick={onClose}
                  >
                    取消
                  </button>
                </div>
              </div>
              <p className="shot-hint shot-hint--bottom">
                Enter / Ctrl+C 复制 · Ctrl+S 保存 · A 标注 · Esc 取消
              </p>
              {status ? (
                <p className="shot-status shot-status--float">{status}</p>
              ) : null}
            </div>
          ) : null}

          {status && phase === "select" ? (
            <p className="shot-status shot-status--float">{status}</p>
          ) : null}
        </>
      ) : null}

      {phase === "annotate" && tempPath ? (
        <AnnotateCanvas
          imagePath={tempPath}
          onBack={onAnnotateBack}
          onClose={onAnnotateClose}
          onStatus={setStatus}
        />
      ) : null}

      {busy && phase !== "annotate" ? (
        <p className="shot-status shot-status--float">处理中…</p>
      ) : null}
    </div>
  );
}
