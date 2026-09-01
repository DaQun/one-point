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
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  AnnotateCanvas,
  type AnnotateCanvasHandle,
  type AnnotateTool,
} from "./AnnotateCanvas";

/**
 * Fullscreen region select (screenshot webview).
 *
 * Freeze-only pipeline + WeChat-style window snap:
 * - Selection is always **normalized 0..1** relative to the overlay (= freeze image).
 * - CSS uses **percentage** left/top/width/height.
 * - Crop sends only nx/ny/nw/nh; Rust multiplies by full-res freeze pixels in session.
 * - Hover highlights topmost window under cursor; click (no drag) selects it.
 */

type Phase = "select" | "adjust" | "annotate";
type ResizeHandle = "n" | "s" | "e" | "w" | "ne" | "nw" | "se" | "sw";

const DIRECT_ANNOTATE_TOOLS: {
  id: AnnotateTool;
  label: string;
  icon: string;
  shortcut: string;
}[] = [
  { id: "rect", label: "矩形", icon: "□", shortcut: "R" },
  { id: "arrow", label: "箭头", icon: "↗", shortcut: "A" },
  { id: "text", label: "文字", icon: "T", shortcut: "T" },
  { id: "mosaic", label: "马赛克", icon: "▦", shortcut: "M" },
  { id: "pen", label: "画笔", icon: "✎", shortcut: "P" },
  { id: "highlight", label: "高亮", icon: "▬", shortcut: "H" },
  { id: "number", label: "序号", icon: "①", shortcut: "N" },
];

/** Source pixels sampled by the color picker magnifier (9×9 → zoomed 12×). */
const PICKER_SAMPLE = 9;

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
  /** Top-level windows on this monitor, Z-order top → bottom. */
  snapWindows?: NormRect[];
}

interface ShotSessionDto {
  active: boolean;
  monitorIndex: number;
  monitorCount: number;
  freezePath?: string | null;
  pixelWidth: number;
  pixelHeight: number;
  snapWindows: NormRect[];
  snapJsonPath?: string | null;
}

const HANDLES: ResizeHandle[] = ["n", "s", "e", "w", "ne", "nw", "se", "sw"];
/**
 * Resize-handle floor only. NEVER use this to invent a free-drag / click stamp.
 * On 1920×1080, 0.002 ≈ 4×2 px — that was the persistent green ghost at the cursor.
 */
const MIN_NORM = 0.002;
/** Physical pixels: any painted or committed rect must be at least this on both edges. */
const MIN_PAINT_PX = 16;
/** Movement below this is treated as click jitter, not a region drag. */
const DRAG_START_PX = 6;
const IPC_TIMEOUT_MS = 15_000;
const SAVE_TIMEOUT_MS = 30_000;

function errorMessage(error: unknown, fallback: string): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return fallback;
}

function wait(ms: number): Promise<void> {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

async function withTimeout<T>(
  promise: Promise<T>,
  label: string,
  timeoutMs = IPC_TIMEOUT_MS,
): Promise<T> {
  let timer: number | null = null;
  try {
    return await Promise.race([
      promise,
      new Promise<T>((_, reject) => {
        timer = window.setTimeout(
          () => reject(new Error(`${label}超时，请重试`)),
          timeoutMs,
        );
      }),
    ]);
  } finally {
    if (timer != null) window.clearTimeout(timer);
  }
}

type OpSnapWindow = Window & {
  __opSnapList?: NormRect[];
  __opSnapTeardown?: () => void;
  __opHitSnap?: (nx: number, ny: number) => NormRect | null;
  __opSnapLocked?: boolean;
  /** Exact rect currently painted as the green hover box (source of truth). */
  __opLastHoverSnap?: NormRect | null;
};

/** Prefer native list (same list that paints the green box). */
function currentSnapList(refList: NormRect[]): NormRect[] {
  try {
    const native = (window as OpSnapWindow).__opSnapList;
    if (Array.isArray(native) && native.length > 0) return native;
  } catch {
    /* */
  }
  return refList;
}

/** The green box the user actually sees right now (must equal click selection). */
function lastPaintedSnap(): NormRect | null {
  try {
    const r = (window as OpSnapWindow).__opLastHoverSnap;
    if (
      r &&
      Number.isFinite(r.x) &&
      Number.isFinite(r.y) &&
      Number.isFinite(r.w) &&
      Number.isFinite(r.h) &&
      r.w >= 0.02 &&
      r.h >= 0.02
    ) {
      return { x: r.x, y: r.y, w: r.w, h: r.h };
    }
  } catch {
    /* */
  }
  return null;
}

/**
 * Hit-test for the window under the pointer.
 * Prefer currently painted green box, then native hit, then React list.
 * Rejects any sub-16px-norm garbage so click never selects a 4×2 stamp.
 */
function resolveSnapAt(
  p: { x: number; y: number },
  refList: NormRect[],
  fallback?: NormRect | null,
): NormRect | null {
  const accept = (r: NormRect | null | undefined): NormRect | null => {
    if (!r) return null;
    // Normalized floor ~16px on 1080p: 16/1080≈0.015 — use 0.02 hard floor.
    if (r.w < 0.02 || r.h < 0.02) return null;
    if (![r.x, r.y, r.w, r.h].every((v) => Number.isFinite(v))) return null;
    return { x: r.x, y: r.y, w: r.w, h: r.h };
  };

  const painted = accept(lastPaintedSnap());
  if (painted) return painted;
  try {
    const hitFn = (window as OpSnapWindow).__opHitSnap;
    if (typeof hitFn === "function") {
      const r = accept(hitFn(p.x, p.y));
      if (r) return r;
    }
  } catch {
    /* */
  }
  const list = currentSnapList(refList);
  const hit = accept(hitSnapWindow(p, list));
  if (hit) return hit;
  return accept(fallback ?? null);
}

function tearDownNativeSnap() {
  document.body.classList.add("shot-selected");
  try {
    (window as OpSnapWindow).__opSnapTeardown?.();
  } catch {
    /* */
  }
  try {
    // Hard kill every residual native paint node (0-size bordered box = 2×4 ghost).
    document.getElementById("op-native-snap")?.remove();
    document.getElementById("op-native-snap-box")?.remove();
    document.getElementById("op-native-snap-chip")?.remove();
    (window as OpSnapWindow).__opSnapLocked = true;
    (window as OpSnapWindow).__opLastHoverSnap = null;
    (window as OpSnapWindow).__opHitSnap = undefined;
  } catch {
    /* */
  }
}

function resetNativeSnapForSession() {
  try {
    (window as OpSnapWindow).__opSnapTeardown?.();
  } catch {
    /* */
  }
  try {
    document.getElementById("op-native-snap")?.remove();
    document.getElementById("op-native-snap-box")?.remove();
    document.getElementById("op-native-snap-chip")?.remove();
    (window as OpSnapWindow).__opSnapLocked = false;
    (window as OpSnapWindow).__opLastHoverSnap = null;
    (window as OpSnapWindow).__opHitSnap = undefined;
    document.body.classList.remove("shot-selected");
  } catch {
    /* */
  }
}

function clamp01(v: number): number {
  return Math.min(1, Math.max(0, v));
}

/** Clamp into view. Does NOT inflate near-zero sizes (that created the 4×2 ghost). */
function clampNorm(r: NormRect): NormRect {
  let { x, y, w, h } = r;
  w = Math.min(1, Math.max(0, w));
  h = Math.min(1, Math.max(0, h));
  x = clamp01(x);
  y = clamp01(y);
  if (x + w > 1) x = 1 - w;
  if (y + h > 1) y = 1 - h;
  return { x, y, w, h };
}

/** Resize only: keep a tiny non-zero edge so handles don't collapse to nothing. */
function clampNormResize(r: NormRect): NormRect {
  let { x, y, w, h } = r;
  w = Math.min(1, Math.max(MIN_NORM, w));
  h = Math.min(1, Math.max(MIN_NORM, h));
  x = clamp01(x);
  y = clamp01(y);
  if (x + w > 1) x = 1 - w;
  if (y + h > 1) y = 1 - h;
  return { x, y, w, h };
}

function isPaintableRect(r: NormRect | null | undefined, pw: number, ph: number): r is NormRect {
  if (!r) return false;
  if (![r.x, r.y, r.w, r.h].every((v) => Number.isFinite(v))) return false;
  const w = r.w * Math.max(pw, 1);
  const h = r.h * Math.max(ph, 1);
  return w >= MIN_PAINT_PX && h >= MIN_PAINT_PX;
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

/**
 * Raw free-drag rect (no MIN_NORM inflate).
 * Inflating jitter to MIN_NORM was the source of the visible ~4×2 stamp.
 */
function buildNormRaw(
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
  return {
    x: clamp01(x),
    y: clamp01(y),
    w: Math.min(1, Math.max(0, w)),
    h: Math.min(1, Math.max(0, h)),
  };
}

function hasDragIntent(
  start: { x: number; y: number },
  end: { x: number; y: number },
  el: HTMLElement | null,
): boolean {
  const bounds = el?.getBoundingClientRect();
  const width = Math.max(bounds?.width ?? window.innerWidth, 1);
  const height = Math.max(bounds?.height ?? window.innerHeight, 1);
  return (
    Math.abs(end.x - start.x) * width >= DRAG_START_PX ||
    Math.abs(end.y - start.y) * height >= DRAG_START_PX
  );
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

  return clampNormResize({ x, y, w, h });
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
  // WeChat uses ~8px corner/edge grips; CSS sets final size — only position here.
  const half = 4;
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
    cursor: handleCursor(handle),
  };
}

function clampToolbarFromNorm(r: NormRect): CSSProperties {
  const pad = 8;
  const barH = 44;
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  const barW = Math.min(500, Math.max(320, vw - pad * 2));
  // Prefer below selection (WeChat-style); flip above if near bottom.
  let left = r.x * vw;
  let top = (r.y + r.h) * vh + pad;
  if (top + barH > vh - pad) {
    top = Math.max(pad, r.y * vh - barH - pad);
  }
  if (left + barW > vw - pad) {
    left = Math.max(pad, vw - barW - pad);
  }
  if (left < pad) left = pad;
  return {
    left,
    top,
    maxWidth: `calc(100vw - ${pad * 2}px)`,
  };
}

/** Physical pixel size of a normalized rect (WeChat size chip). */
function physSize(r: NormRect, pw: number, ph: number): { w: number; h: number } {
  return {
    w: Math.max(1, Math.round(r.w * Math.max(pw, 1))),
    h: Math.max(1, Math.round(r.h * Math.max(ph, 1))),
  };
}

function physLabel(r: NormRect, pw: number, ph: number): string {
  const { w, h } = physSize(r, pw, ph);
  return `${w} × ${h}`;
}

/** Cursor absolute physical coords for crosshair chip. */
function physCursorLabel(
  cursor: { x: number; y: number },
  pw: number,
  ph: number,
): string {
  const x = Math.max(0, Math.round(cursor.x * Math.max(pw, 1)));
  const y = Math.max(0, Math.round(cursor.y * Math.max(ph, 1)));
  return `${x}, ${y}`;
}

/**
 * Size / coordinate chip position: prefer above-left of selection (WeChat),
 * flip below if near top edge.
 */
function sizeChipStyle(r: NormRect): CSSProperties {
  const nearTop = r.y < 0.04;
  return {
    left: `${r.x * 100}%`,
    top: nearTop
      ? `calc(${(r.y + r.h) * 100}% + 6px)`
      : `calc(${r.y * 100}% - 26px)`,
  };
}

function pointInNorm(p: { x: number; y: number }, r: NormRect): boolean {
  // Tiny epsilon so borders still hit at 100% scale.
  const eps = 0.0005;
  return (
    p.x + eps >= r.x &&
    p.y + eps >= r.y &&
    p.x - eps <= r.x + r.w &&
    p.y - eps <= r.y + r.h
  );
}

/**
 * Window under cursor for WeChat-style snap.
 *
 * Backend list is Z-order top → bottom, so the first hit is the only window
 * actually visible at that point. Never skip it in favor of a lower layer.
 */
function hitSnapWindow(
  p: { x: number; y: number },
  windows: NormRect[],
): NormRect | null {
  if (!windows.length) return null;
  for (const w of windows) {
    if (w.w > 0 && w.h > 0 && pointInNorm(p, w)) {
      return w;
    }
  }
  return null;
}

function sameNorm(a: NormRect | null, b: NormRect | null): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  return (
    Math.abs(a.x - b.x) < 1e-4 &&
    Math.abs(a.y - b.y) < 1e-4 &&
    Math.abs(a.w - b.w) < 1e-4 &&
    Math.abs(a.h - b.h) < 1e-4
  );
}

export function ScreenshotOverlay() {
  const [phase, setPhase] = useState<Phase>("select");
  const [dragging, setDragging] = useState(false);
  /** Committed selection only (adjust/annotate). Never used for free-drag preview. */
  const [rect, setRect] = useState<NormRect | null>(null);
  /** Free-drag preview only (select phase). Cleared on commit/cancel. */
  const [draftRect, setDraftRect] = useState<NormRect | null>(null);
  const [cursor, setCursor] = useState<{ x: number; y: number } | null>(null);
  const [tempPath, setTempPath] = useState<string | null>(null);
  const [freezePath, setFreezePath] = useState<string | null>(null);
  const [freezeUrl, setFreezeUrl] = useState<string | null>(null);
  const [freezeLoaded, setFreezeLoaded] = useState(false);
  const [pixelW, setPixelW] = useState(0);
  const [pixelH, setPixelH] = useState(0);
  const [status, setStatus] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [annotateTool, setAnnotateTool] = useState<AnnotateTool>("rect");
  const [annotateHistory, setAnnotateHistory] = useState({
    canUndo: false,
    canRedo: false,
  });
  /** Top-level windows for hover snap (normalized, Z top → bottom). */
  const [, setSnapWindows] = useState<NormRect[]>([]);
  /** Window under cursor while hunting (select phase only). */
  const [hoverSnap, setHoverSnap] = useState<NormRect | null>(null);
  const [pickerMode, setPickerMode] = useState(false);
  const [picker, setPicker] = useState<{ hex: string; x: number; y: number } | null>(
    null,
  );

  const overlayRef = useRef<HTMLDivElement>(null);
  const pickerImgRef = useRef<HTMLImageElement | null>(null);
  const pickerSampleRef = useRef<HTMLCanvasElement | null>(null);
  const pickerMagRef = useRef<HTMLCanvasElement>(null);
  const pickerHexRef = useRef<string | null>(null);
  const annotateCanvasRef = useRef<AnnotateCanvasHandle>(null);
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
  const busyRef = useRef(false);
  const pixelRef = useRef({ w: 0, h: 0 });
  const confirmSaveRef = useRef(false);

  useEffect(() => {
    invoke<{ settings?: { screenshot_confirm_action?: string } }>("get_config")
      .then((cfg) => {
        confirmSaveRef.current = cfg.settings?.screenshot_confirm_action === "copy_save";
      })
      .catch(() => undefined);
  }, []);
  /** Latest freeze path for same-session re-emit dedupe. */
  const freezePathRef = useRef<string | null>(null);
  const snapWindowsRef = useRef<NormRect[]>([]);
  const hoverSnapRef = useRef<NormRect | null>(null);
  /** Window under pointer at mousedown. Commit on pointerup unless dragging starts. */
  const pressSnapRef = useRef<NormRect | null>(null);
  /** True once movement exceeds DRAG_START_PX — free region, not click-snap. */
  const freeDragRef = useRef(false);
  /**
   * Bumps on pointer-up / beginAdjust / cancel so a late rAF cannot paint a
   * free-drag stamp *after* we already committed a window selection.
   */
  const gestureGenRef = useRef(0);

  const updateBusy = useCallback((next: boolean) => {
    busyRef.current = next;
    setBusy(next);
  }, []);

  const onAnnotateHistoryChange = useCallback((canUndo: boolean, canRedo: boolean) => {
    setAnnotateHistory((previous) =>
      previous.canUndo === canUndo && previous.canRedo === canRedo
        ? previous
        : { canUndo, canRedo },
    );
  }, []);

  const cancelPointerFrame = useCallback(() => {
    if (pointerFrameRef.current != null) {
      window.cancelAnimationFrame(pointerFrameRef.current);
      pointerFrameRef.current = null;
    }
    pendingPointerRef.current = null;
  }, []);

  const focusScreenshotOverlay = useCallback(() => {
    window.requestAnimationFrame(() => {
      try {
        overlayRef.current?.focus({ preventScroll: true });
      } catch {
        /* */
      }
      void getCurrentWindow()
        .setFocus()
        .catch((error) =>
          console.error("[OnePoint/一点] focus screenshot window failed", error),
        );
    });
  }, []);

  const resetSelectionOnly = useCallback(() => {
    captureVersionRef.current += 1;
    gestureGenRef.current += 1;
    cancelPointerFrame();
    draggingRef.current = false;
    freeDragRef.current = false;
    originRef.current = null;
    adjustModeRef.current = null;
    adjustStartRef.current = null;
    hoverSnapRef.current = null;
    pressSnapRef.current = null;
    resetNativeSnapForSession();
    setPhase("select");
    setDragging(false);
    setRect(null);
    setDraftRect(null);
    setCursor(null);
    setHoverSnap(null);
    setTempPath(null);
    setStatus(null);
    updateBusy(false);
  }, [cancelPointerFrame, updateBusy]);

  /** Reset selection UI but keep freeze image + snap list (e.g. after reselect). */
  const resetToSelect = useCallback(() => {
    resetVersionRef.current += 1;
    resetSelectionOnly();
  }, [resetSelectionOnly]);

  /** Full session clear when a new freeze arrives or overlay closes. */
  const clearFreezeSession = useCallback(() => {
    resetSelectionOnly();
    setFreezePath(null);
    freezePathRef.current = null;
    setFreezeUrl(null);
    setFreezeLoaded(false);
    setPixelW(0);
    setPixelH(0);
    pixelRef.current = { w: 0, h: 0 };
    snapWindowsRef.current = [];
    setSnapWindows([]);
    hoverSnapRef.current = null;
    setHoverSnap(null);
  }, [resetSelectionOnly]);

  const closeOverlay = useCallback(async () => {
    const expectedFreezePath = freezePathRef.current;
    if (!expectedFreezePath) {
      updateBusy(false);
      setStatus("截图会话已结束");
      return;
    }
    resetVersionRef.current += 1;
    captureVersionRef.current += 1;
    cancelPointerFrame();
    draggingRef.current = false;
    originRef.current = null;
    try {
      await withTimeout(
        invoke("cancel_screenshot", { freezePath: expectedFreezePath }),
        "关闭截图",
      );
      clearFreezeSession();
    } catch (e) {
      console.error("[OnePoint/一点] cancel_screenshot failed", e);
      setStatus(errorMessage(e, "关闭截图失败"));
      updateBusy(false);
    }
  }, [cancelPointerFrame, clearFreezeSession, updateBusy]);

  /** Empty freeze or image load failure: Chinese status then cancel. */
  const failFreeze = useCallback(
    (msg: string) => {
      const failedFreezePath = freezePathRef.current;
      setStatus(msg);
      setFreezePath(null);
      setFreezeUrl(null);
      setFreezeLoaded(false);
      updateBusy(false);
      if (!failedFreezePath) return;
      window.setTimeout(() => {
        void invoke("cancel_screenshot", {
          freezePath: failedFreezePath,
        }).catch(console.error);
      }, 600);
    },
    [updateBusy],
  );

  useEffect(() => {
    document.documentElement.classList.add("shot-root");
    document.body.classList.add("shot-root");
    return () => {
      document.documentElement.classList.remove("shot-root");
      document.body.classList.remove("shot-root");
    };
  }, []);

  useEffect(() => () => cancelPointerFrame(), [cancelPointerFrame]);

  const applySnapList = useCallback((raw: unknown) => {
    const list = Array.isArray(raw) ? raw : [];
    const snaps: NormRect[] = [];
    for (const item of list) {
      if (!item || typeof item !== "object") continue;
      const r = item as Record<string, unknown>;
      const x = Number(r.x ?? r.left ?? 0);
      const y = Number(r.y ?? r.top ?? 0);
      const w = Number(r.w ?? r.width ?? 0);
      const h = Number(r.h ?? r.height ?? 0);
      if (
        Number.isFinite(x) &&
        Number.isFinite(y) &&
        Number.isFinite(w) &&
        Number.isFinite(h) &&
        w > 0.005 &&
        h > 0.005
      ) {
        snaps.push({ x, y, w, h });
      }
    }
    // Only update state if changed — avoids render thrash while polling.
    const prev = snapWindowsRef.current;
    const changed =
      prev.length !== snaps.length ||
      snaps.some(
        (s, i) =>
          !prev[i] ||
          Math.abs(prev[i]!.x - s.x) > 1e-6 ||
          Math.abs(prev[i]!.y - s.y) > 1e-6 ||
          Math.abs(prev[i]!.w - s.w) > 1e-6 ||
          Math.abs(prev[i]!.h - s.h) > 1e-6,
      );
    if (changed) {
      snapWindowsRef.current = snaps;
      setSnapWindows(snaps);
    }
    return snaps;
  }, []);

  const applySession = useCallback(
    (s: ShotSessionDto) => {
      if (!s.active) {
        if (freezePathRef.current) {
          captureVersionRef.current += 1;
          updateBusy(false);
          setStatus("截图会话已结束");
          clearFreezeSession();
        }
        return;
      }
      const path = (s.freezePath ?? "").trim();
      if (path) {
        const sameFreeze = freezePathRef.current === path;
        if (freezePathRef.current && !sameFreeze) {
          resetToSelect();
        }
        freezePathRef.current = path;
        setFreezePath(path);
        if (!sameFreeze) {
          setFreezeLoaded(false);
          setFreezeUrl(convertFileSrc(path));
        }
      }
      if (s.pixelWidth > 0 && s.pixelHeight > 0) {
        setPixelW(s.pixelWidth);
        setPixelH(s.pixelHeight);
        pixelRef.current = { w: s.pixelWidth, h: s.pixelHeight };
      }
      // Never stomp adjust/annotate — poll used to force "select" every 200ms
      // and could leave a ghost free-rect paint race after window snap.
      setPhase((prev) => (prev === "adjust" || prev === "annotate" ? prev : "select"));
      const snaps = applySnapList(s.snapWindows ?? []);
      if (snaps.length > 0) {
        setStatus((prev) => {
          if (prev && (prev.startsWith("可吸附") || prev.startsWith("已选中"))) {
            return prev;
          }
          return `可吸附 ${snaps.length} 个窗口 · 移到绿框上单击`;
        });
      }
    },
    [applySnapList, clearFreezeSession, resetToSelect, updateBusy],
  );

  /** Primary sync path: poll Rust session state (survives event races). */
  const pullSession = useCallback(async () => {
    try {
      const s = await invoke<ShotSessionDto>("get_shot_session");
      applySession(s);
      // Sidecar fallback if invoke returned empty snaps but freeze path exists.
      if (
        (s.snapWindows?.length ?? 0) === 0 &&
        s.snapJsonPath &&
        s.active
      ) {
        try {
          const url = convertFileSrc(s.snapJsonPath);
          const res = await fetch(url);
          if (res.ok) {
            const json = (await res.json()) as { windows?: unknown };
            applySnapList(json.windows ?? []);
          }
        } catch {
          /* ignore */
        }
      }
      return s;
    } catch (e) {
      console.error("[OnePoint/一点] get_shot_session failed", e);
      return null;
    }
  }, [applySession, applySnapList]);

  useEffect(() => {
    let cancelled = false;
    const unsubs: Array<() => void> = [];

    const onReset = (payload: ScreenshotResetPayload | undefined) => {
      if (cancelled) return;
      const p: ScreenshotResetPayload = payload ?? { monitorIndex: 0 };
      const path = (p.freezePath ?? "").trim();
      const pw = p.pixelWidth ?? 0;
      const ph = p.pixelHeight ?? 0;

      // Same freeze re-emit (e.g. 120ms reinject) must NOT wipe an in-progress
      // or already-committed selection — that caused ghost free-drag stamps.
      const sameFreeze = Boolean(path) && path === freezePathRef.current;
      if (!sameFreeze) {
        resetToSelect();
      }
      applySnapList(p.snapWindows ?? []);
      if (pw > 0 && ph > 0) {
        setPixelW(pw);
        setPixelH(ph);
        pixelRef.current = { w: pw, h: ph };
      }
      if (!path) {
        const failedFreezePath = freezePathRef.current;
        clearFreezeSession();
        freezePathRef.current = null;
        setStatus("冻结画面失败，已取消截图");
        if (!failedFreezePath) return;
        window.setTimeout(() => {
          void invoke("cancel_screenshot", {
            freezePath: failedFreezePath,
          }).catch(console.error);
        }, 600);
        return;
      }
      setFreezePath(path);
      freezePathRef.current = path;
      if (!sameFreeze) {
        setFreezeLoaded(false);
        setFreezeUrl(convertFileSrc(path));
        setPhase("select");
        updateBusy(false);
      }
      // Immediately reconcile with authoritative session state.
      void pullSession();
    };

    void listen<ScreenshotResetPayload>("screenshot-reset", (e) => {
      onReset(e.payload);
    }).then((fn) => {
      if (!cancelled) unsubs.push(fn);
      else fn();
    });

    try {
      void getCurrentWindow()
        .listen<ScreenshotResetPayload>("screenshot-reset", (e) => {
          onReset(e.payload);
        })
        .then((fn) => {
          if (!cancelled) unsubs.push(fn);
          else fn();
        });
    } catch {
      /* */
    }

    // Continuous session poll while this webview is open (every 200ms).
    // This is the reliable path: events are best-effort only.
    void pullSession();
    const poll = window.setInterval(() => {
      void pullSession();
    }, 200);

    // Selection is fully owned by React pointer handlers (no native click race).
    return () => {
      cancelled = true;
      window.clearInterval(poll);
      for (const u of unsubs) u();
    };
  }, [applySnapList, clearFreezeSession, pullSession, resetToSelect, updateBusy]);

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
      if (phase === "select") {
        setRect(null);
        setDraftRect(null);
      }
      setCursor(null);
    };
    window.addEventListener("blur", onBlur);
    return () => window.removeEventListener("blur", onBlur);
  }, [cancelPointerFrame, phase]);

  // Belt: if anything ever puts a micro-rect into state, drop it immediately.
  useEffect(() => {
    if (!rect) return;
    const pw = pixelW > 0 ? pixelW : pixelRef.current.w > 0 ? pixelRef.current.w : 1920;
    const ph = pixelH > 0 ? pixelH : pixelRef.current.h > 0 ? pixelRef.current.h : 1080;
    if (!isPaintableRect(rect, pw, ph) || rect.w < 0.02 || rect.h < 0.02) {
      console.warn("[OnePoint/一点] purge micro rect from state", rect, { pw, ph });
      setRect(null);
      setDraftRect(null);
      if (phase === "adjust") setPhase("select");
    }
  }, [rect, pixelW, pixelH, phase]);

  const cropFromRect = useCallback(async (r: NormRect, expectedFreezePath: string) => {
    const nx = Number(r.x);
    const ny = Number(r.y);
    const nw = Number(r.w);
    const nh = Number(r.h);
    const pw = pixelRef.current.w > 0 ? pixelRef.current.w : Math.max(window.innerWidth, 1920);
    const ph = pixelRef.current.h > 0 ? pixelRef.current.h : Math.max(window.innerHeight, 1080);
    // Never crop a 4×2 stamp even if state was corrupted.
    if (
      !Number.isFinite(nx) ||
      !Number.isFinite(ny) ||
      !Number.isFinite(nw) ||
      !Number.isFinite(nh) ||
      nw * pw < MIN_PAINT_PX ||
      nh * ph < MIN_PAINT_PX ||
      nw < 0.02 ||
      nh < 0.02
    ) {
      throw new Error(
        `选区太小或无效 (${Math.round(nw * pw)}×${Math.round(nh * ph)} px)`,
      );
    }
    // Flat named args for Tauri 2 IPC (matches save_screenshot pattern).
    console.info("[OnePoint/一点] crop args", { nx, ny, nw, nh }, {
      freezePath: expectedFreezePath,
      pixels: pixelRef.current,
    });
    return withTimeout(
      invoke<string>("crop_screenshot_region", {
        freezePath: expectedFreezePath,
        nx,
        ny,
        nw,
        nh,
      }),
      "裁剪截图",
    );
  }, []);

  const finishOperation = useCallback(
    async (expectedFreezePath: string, operationVersion: number, delay: number) => {
      await wait(delay);
      if (
        operationVersion !== captureVersionRef.current ||
        freezePathRef.current !== expectedFreezePath
      ) {
        return;
      }
      await withTimeout(
        invoke("finish_screenshot", { freezePath: expectedFreezePath }),
        "关闭截图",
      );
      clearFreezeSession();
    },
    [clearFreezeSession],
  );

  const onCopy = useCallback(async () => {
    if (!rect || busyRef.current) return;
    const expectedFreezePath = freezePathRef.current;
    if (!expectedFreezePath) {
      setStatus("冻结画面已失效，请重新截图");
      return;
    }
    updateBusy(true);
    setStatus(null);
    const captureVersion = ++captureVersionRef.current;
    try {
      const path = tempPath ?? (await cropFromRect(rect, expectedFreezePath));
      if (captureVersion !== captureVersionRef.current) return;
      setTempPath(path);
      await withTimeout(
        invoke("copy_image_file_to_clipboard", { path }),
        "复制到剪贴板",
      );
      if (captureVersion !== captureVersionRef.current) return;
      setStatus("已复制到剪贴板");
      if (confirmSaveRef.current) {
        try {
          const dest = await withTimeout(
            invoke<string>("save_screenshot", {
              tempPath: path,
              destDir: null,
            }),
            "保存截图",
            SAVE_TIMEOUT_MS,
          );
          if (captureVersion !== captureVersionRef.current) return;
          setStatus(`已复制并保存：${dest}`);
        } catch (saveErr) {
          if (captureVersion !== captureVersionRef.current) return;
          setStatus(errorMessage(saveErr, "已复制，但保存失败"));
        }
      }
      await finishOperation(expectedFreezePath, captureVersion, 180);
    } catch (e) {
      if (captureVersion !== captureVersionRef.current) return;
      setStatus(errorMessage(e, "复制失败"));
    } finally {
      if (captureVersion === captureVersionRef.current) updateBusy(false);
    }
  }, [rect, tempPath, cropFromRect, finishOperation, updateBusy]);

  const onSave = useCallback(async () => {
    if (!rect || busyRef.current) return;
    const expectedFreezePath = freezePathRef.current;
    if (!expectedFreezePath) {
      setStatus("冻结画面已失效，请重新截图");
      return;
    }
    updateBusy(true);
    setStatus(null);
    const captureVersion = ++captureVersionRef.current;
    try {
      const path = tempPath ?? (await cropFromRect(rect, expectedFreezePath));
      if (captureVersion !== captureVersionRef.current) return;
      setTempPath(path);
      const dest = await withTimeout(
        invoke<string>("save_screenshot", {
          tempPath: path,
          destDir: null,
        }),
        "保存截图",
        SAVE_TIMEOUT_MS,
      );
      if (captureVersion !== captureVersionRef.current) return;
      setStatus(`已保存：${dest}`);
      await finishOperation(expectedFreezePath, captureVersion, 360);
    } catch (e) {
      if (captureVersion !== captureVersionRef.current) return;
      setStatus(errorMessage(e, "保存失败"));
    } finally {
      if (captureVersion === captureVersionRef.current) updateBusy(false);
    }
  }, [rect, tempPath, cropFromRect, finishOperation, updateBusy]);

  const onAnnotate = useCallback(async (tool: AnnotateTool = "rect") => {
    if (!rect || busyRef.current) return;
    const expectedFreezePath = freezePathRef.current;
    if (!expectedFreezePath) {
      setStatus("冻结画面已失效，请重新截图");
      return;
    }
    setAnnotateTool(tool);
    setAnnotateHistory({ canUndo: false, canRedo: false });
    updateBusy(true);
    setStatus(null);
    const captureVersion = ++captureVersionRef.current;
    try {
      const path = tempPath ?? (await cropFromRect(rect, expectedFreezePath));
      if (captureVersion !== captureVersionRef.current) return;
      setTempPath(path);
      setPhase("annotate");
    } catch (e) {
      if (captureVersion !== captureVersionRef.current) return;
      setStatus(errorMessage(e, "进入标注失败"));
    } finally {
      if (captureVersion === captureVersionRef.current) updateBusy(false);
    }
  }, [rect, tempPath, cropFromRect, updateBusy]);

  const onReselect = useCallback(() => {
    resetSelectionOnly();
  }, [resetSelectionOnly]);

  // The overlay covers the whole virtual desktop, so its physical bounds map
  // norm coords → desktop pixels (works across monitors with mixed DPI).
  const pinAtPath = useCallback(async (path: string, target: NormRect) => {
    const win = getCurrentWindow();
    const [pos, size] = await Promise.all([win.outerPosition(), win.outerSize()]);
    const x = pos.x + Math.round(target.x * size.width);
    const y = pos.y + Math.round(target.y * size.height);
    const width = Math.max(24, Math.round(target.w * size.width));
    const height = Math.max(24, Math.round(target.h * size.height));
    await withTimeout(
      invoke("pin_screenshot", { path, x, y, width, height }),
      "贴图",
    );
  }, []);

  const onPin = useCallback(async () => {
    if (!rect || busyRef.current) return;
    const expectedFreezePath = freezePathRef.current;
    if (!expectedFreezePath) {
      setStatus("冻结画面已失效，请重新截图");
      return;
    }
    updateBusy(true);
    setStatus(null);
    const captureVersion = ++captureVersionRef.current;
    try {
      const path = tempPath ?? (await cropFromRect(rect, expectedFreezePath));
      if (captureVersion !== captureVersionRef.current) return;
      await pinAtPath(path, rect);
      if (captureVersion !== captureVersionRef.current) return;
      setStatus("已钉到屏幕");
      await finishOperation(expectedFreezePath, captureVersion, 180);
    } catch (e) {
      if (captureVersion !== captureVersionRef.current) return;
      setStatus(errorMessage(e, "贴图失败"));
    } finally {
      if (captureVersion === captureVersionRef.current) updateBusy(false);
    }
  }, [rect, tempPath, cropFromRect, pinAtPath, finishOperation, updateBusy]);

  const onPinAnnotated = useCallback(async () => {
    if (!rect || busyRef.current) return;
    const expectedFreezePath = freezePathRef.current;
    if (!expectedFreezePath) {
      setStatus("冻结画面已失效，请重新截图");
      return;
    }
    updateBusy(true);
    setStatus(null);
    const captureVersion = ++captureVersionRef.current;
    try {
      const path = await annotateCanvasRef.current!.exportPng();
      if (captureVersion !== captureVersionRef.current) return;
      await pinAtPath(path, rect);
      if (captureVersion !== captureVersionRef.current) return;
      setStatus("已钉到屏幕");
      await finishOperation(expectedFreezePath, captureVersion, 180);
    } catch (e) {
      if (captureVersion !== captureVersionRef.current) return;
      setStatus(errorMessage(e, "贴图失败"));
    } finally {
      if (captureVersion === captureVersionRef.current) updateBusy(false);
    }
  }, [rect, pinAtPath, finishOperation, updateBusy]);

  const exitPicker = useCallback(() => {
    setPickerMode(false);
    setPicker(null);
    pickerHexRef.current = null;
  }, []);

  const enterPicker = useCallback(async () => {
    if (busyRef.current) return;
    const freeze = freezePathRef.current;
    if (!freeze) {
      setStatus("冻结画面已失效，请重新截图");
      return;
    }
    try {
      let img = pickerImgRef.current;
      if (!img || img.dataset.src !== freeze) {
        img = new Image();
        img.crossOrigin = "anonymous";
        img.dataset.src = freeze;
        img.src = convertFileSrc(freeze);
        await new Promise<void>((resolve, reject) => {
          img!.onload = () => resolve();
          img!.onerror = () => reject(new Error("加载冻结画面失败"));
        });
        pickerImgRef.current = img;
      }
      setPicker(null);
      pickerHexRef.current = null;
      setPickerMode(true);
    } catch (e) {
      setStatus(errorMessage(e, "取色失败"));
    }
  }, [setStatus]);

  const onPickerMove = useCallback((clientX: number, clientY: number) => {
    const img = pickerImgRef.current;
    const mag = pickerMagRef.current;
    if (!img || !img.naturalWidth || !mag) return;
    const fx = Math.max(
      0,
      Math.min(
        img.naturalWidth - 1,
        Math.floor((clientX / Math.max(window.innerWidth, 1)) * img.naturalWidth),
      ),
    );
    const fy = Math.max(
      0,
      Math.min(
        img.naturalHeight - 1,
        Math.floor((clientY / Math.max(window.innerHeight, 1)) * img.naturalHeight),
      ),
    );
    const half = PICKER_SAMPLE >> 1;
    const sx = Math.max(0, Math.min(img.naturalWidth - PICKER_SAMPLE, fx - half));
    const sy = Math.max(0, Math.min(img.naturalHeight - PICKER_SAMPLE, fy - half));

    let sample = pickerSampleRef.current;
    if (!sample) {
      sample = document.createElement("canvas");
      sample.width = PICKER_SAMPLE;
      sample.height = PICKER_SAMPLE;
      pickerSampleRef.current = sample;
    }
    const sctx = sample.getContext("2d", { willReadFrequently: true });
    const mctx = mag.getContext("2d");
    if (!sctx || !mctx) return;
    sctx.drawImage(img, sx, sy, PICKER_SAMPLE, PICKER_SAMPLE, 0, 0, PICKER_SAMPLE, PICKER_SAMPLE);
    const px = sctx.getImageData(fx - sx, fy - sy, 1, 1).data;
    const hex = `#${[px[0], px[1], px[2]]
      .map((v) => (v ?? 0).toString(16).padStart(2, "0"))
      .join("")}`.toUpperCase();
    pickerHexRef.current = hex;

    mctx.imageSmoothingEnabled = false;
    mctx.clearRect(0, 0, mag.width, mag.height);
    mctx.drawImage(sample, 0, 0, mag.width, mag.height);
    const zoom = mag.width / PICKER_SAMPLE;
    mctx.strokeStyle = "rgba(255,255,255,0.9)";
    mctx.lineWidth = 1;
    mctx.strokeRect((fx - sx) * zoom + 0.5, (fy - sy) * zoom + 0.5, zoom - 1, zoom - 1);
    setPicker({ hex, x: clientX, y: clientY });
  }, []);

  const commitPicker = useCallback(async () => {
    const hex = pickerHexRef.current;
    if (!hex) return;
    exitPicker();
    try {
      await withTimeout(invoke("copy_text_to_clipboard", { text: hex }), "复制颜色");
      setStatus(`已复制 ${hex}`);
    } catch (e) {
      setStatus(errorMessage(e, "复制颜色失败"));
    }
  }, [exitPicker, setStatus]);

  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => {
      if (
        phase === "annotate" &&
        (ev.target as HTMLElement | null)?.closest?.(".annotate__text-input")
      ) {
        return;
      }

      if (pickerMode) {
        if (ev.key === "Escape") {
          ev.preventDefault();
          ev.stopPropagation();
          exitPicker();
        }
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
      if (!ev.ctrlKey && !ev.metaKey && !ev.altKey) {
        const directTool: Record<string, AnnotateTool> = {
          r: "rect",
          R: "rect",
          a: "arrow",
          A: "arrow",
          t: "text",
          T: "text",
          m: "mosaic",
          M: "mosaic",
          p: "pen",
          P: "pen",
          h: "highlight",
          H: "highlight",
          n: "number",
          N: "number",
        };
        const selectedTool = directTool[ev.key];
        if (!selectedTool) return;
        ev.preventDefault();
        void onAnnotate(selectedTool);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [closeOverlay, phase, busy, onCopy, onSave, onAnnotate, rect, pixelW, pickerMode, exitPicker]);

  const updateHoverSnap = useCallback((p: { x: number; y: number }) => {
    const hit = resolveSnapAt(p, snapWindowsRef.current, null);
    if (!sameNorm(hoverSnapRef.current, hit)) {
      hoverSnapRef.current = hit;
      setHoverSnap(hit);
    }
  }, []);

  // Global mouse move on the screenshot window — more reliable than pointer events
  // on a nested overlay that may not receive moves after show().
  useEffect(() => {
    const onMove = (ev: MouseEvent) => {
      if (phase !== "select" || busy) return;
      if (draggingRef.current || adjustModeRef.current) return;
      const p = clientToNorm(ev.clientX, ev.clientY, overlayRef.current);
      setCursor({ x: p.x, y: p.y });
      updateHoverSnap(p);
    };
    window.addEventListener("mousemove", onMove, { passive: true });
    return () => window.removeEventListener("mousemove", onMove);
  }, [phase, busy, updateHoverSnap]);

  const queuePointerRender = useCallback(
    (clientX: number, clientY: number, square: boolean) => {
      // Always store latest pointer; rAF only schedules one paint per frame.
      const p = clientToNorm(clientX, clientY, overlayRef.current);
      pendingPointerRef.current = { x: p.x, y: p.y, square };
      const genAtSchedule = gestureGenRef.current;

      // Update snap highlight immediately (don't wait for rAF) so hover feels live.
      if (
        !draggingRef.current &&
        !adjustModeRef.current &&
        snapWindowsRef.current.length > 0
      ) {
        setCursor({ x: p.x, y: p.y });
        updateHoverSnap(p);
      }

      if (pointerFrameRef.current != null) return;
      pointerFrameRef.current = window.requestAnimationFrame(() => {
        pointerFrameRef.current = null;
        // Drop stale paints after click-snap / cancel (kills post-commit 4×2).
        if (gestureGenRef.current !== genAtSchedule) return;
        const point = pendingPointerRef.current;
        pendingPointerRef.current = null;
        if (!point) return;

        const start = originRef.current;
        if (draggingRef.current && start) {
          if (
            !freeDragRef.current &&
            hasDragIntent(start, point, overlayRef.current)
          ) {
            freeDragRef.current = true;
            pressSnapRef.current = null;
            hoverSnapRef.current = null;
            setHoverSnap(null);
            tearDownNativeSnap();
          }
          // Keep the pressed window highlighted until movement becomes a real drag.
          if (pressSnapRef.current && !freeDragRef.current) {
            setDraftRect(null);
            return;
          }
          if (freeDragRef.current) {
            const raw = buildNormRaw(
              start.x,
              start.y,
              point.x,
              point.y,
              point.square,
            );
            const pw =
              pixelRef.current.w > 0
                ? pixelRef.current.w
                : Math.max(window.innerWidth, 1920);
            const ph =
              pixelRef.current.h > 0
                ? pixelRef.current.h
                : Math.max(window.innerHeight, 1080);
            // Never paint a micro selection while crossing the drag threshold.
            setDraftRect(
              isPaintableRect(raw, pw, ph) ? clampNorm(raw) : null,
            );
          } else {
            setDraftRect(null);
          }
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

        // Select phase: crosshair (snap already updated above).
        setCursor({ x: point.x, y: point.y });
        updateHoverSnap(point);
      });
    },
    [updateHoverSnap],
  );

  const beginAdjust = useCallback((next: NormRect, reason?: string) => {
    // Freeze pixels only (stable). Fall back to a sane desktop size — never 1.
    const pw = pixelRef.current.w > 0 ? pixelRef.current.w : Math.max(window.innerWidth, 1920);
    const ph = pixelRef.current.h > 0 ? pixelRef.current.h : Math.max(window.innerHeight, 1080);

    gestureGenRef.current += 1;
    cancelPointerFrame();
    tearDownNativeSnap();
    setDraftRect(null);
    freeDragRef.current = false;
    draggingRef.current = false;
    originRef.current = null;
    pressSnapRef.current = null;
    setDragging(false);

    const clamped = clampNorm(next);
    const selectionPx = { w: clamped.w * pw, h: clamped.h * ph };
    // Hard reject: never put a 4×2 (or any sub-16px) rect into state.
    if (!isPaintableRect(clamped, pw, ph)) {
      console.warn("[OnePoint/一点] reject micro selection", {
        reason,
        next,
        clamped,
        px: selectionPx,
      });
      setRect(null);
      setPhase("select");
      setHoverSnap(null);
      hoverSnapRef.current = null;
      setCursor(null);
      return;
    }

    hoverSnapRef.current = null;
    setHoverSnap(null);
    setCursor(null);
    setRect(clamped);
    setTempPath(null);
    setPhase("adjust");
    focusScreenshotOverlay();
    console.info("[OnePoint/一点] selection committed", {
      reason,
      w: Math.round(clamped.w * pw),
      h: Math.round(clamped.h * ph),
      norm: clamped,
    });
    setStatus(reason === "snap" ? "已选中窗口 · 点「复制」完成" : null);
  }, [cancelPointerFrame, focusScreenshotOverlay]);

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

    gestureGenRef.current += 1;
    cancelPointerFrame();
    const el = overlayRef.current;
    if (!el) return;
    el.focus({ preventScroll: true });
    const p = clientToNorm(e.clientX, e.clientY, el);
    // Never carry a previous free-drag draft into a new gesture.
    setDraftRect(null);
    setRect(null);

    // Record the pressed window. Pointerup commits it only if this stays a click.
    const snap = resolveSnapAt(p, snapWindowsRef.current, hoverSnapRef.current);
    try {
      el.setPointerCapture(e.pointerId);
    } catch {
      /* */
    }
    originRef.current = p;
    freeDragRef.current = false;
    draggingRef.current = true;
    pressSnapRef.current = snap;
    hoverSnapRef.current = snap;
    setHoverSnap(snap);
    setCursor(null);
    setDragging(true);
    setStatus(null);
  };

  const onPointerMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (phase === "annotate") return;
    // After snap commit, ignore stray moves that could free-drag-stamp.
    if (phase === "adjust" && !adjustModeRef.current) return;
    queuePointerRender(e.clientX, e.clientY, shiftRef.current || e.shiftKey);
  };

  const onPointerUp = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (adjustModeRef.current) {
      gestureGenRef.current += 1;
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

    // Snap already committed on pointerdown — never free-drag on the up event.
    if (phase === "adjust") {
      gestureGenRef.current += 1;
      cancelPointerFrame();
      draggingRef.current = false;
      freeDragRef.current = false;
      pressSnapRef.current = null;
      originRef.current = null;
      setDraftRect(null);
      return;
    }

    if (!draggingRef.current) return;
    gestureGenRef.current += 1;
    cancelPointerFrame();
    draggingRef.current = false;
    setDragging(false);
    const wasFreeDrag = freeDragRef.current;
    const pressedSnap = pressSnapRef.current;
    freeDragRef.current = false;
    pressSnapRef.current = null;
    try {
      overlayRef.current?.releasePointerCapture(e.pointerId);
    } catch {
      /* ignore */
    }
    const start = originRef.current;
    originRef.current = null;
    setDraftRect(null);
    if (!start) return;

    const end = clientToNorm(e.clientX, e.clientY, overlayRef.current);

    // No drag: commit the window that was under the initial press.
    if (!wasFreeDrag) {
      const snap =
        pressedSnap ??
        resolveSnapAt(end, snapWindowsRef.current, hoverSnapRef.current);
      if (snap) {
        beginAdjust(snap, "snap");
        return;
      }
      setPhase("select");
      setRect(null);
      updateHoverSnap(end);
      setCursor(end);
      return;
    }

    const square = shiftRef.current || e.shiftKey;
    const raw = buildNormRaw(start.x, start.y, end.x, end.y, square);
    const pw = pixelRef.current.w > 0 ? pixelRef.current.w : Math.max(window.innerWidth, 1920);
    const ph = pixelRef.current.h > 0 ? pixelRef.current.h : Math.max(window.innerHeight, 1080);
    if (!isPaintableRect(raw, pw, ph)) {
      setPhase("select");
      setRect(null);
      updateHoverSnap(end);
      setCursor(end);
      return;
    }
    beginAdjust(clampNorm(raw), "free");
  };

  const onPointerCancel = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (adjustModeRef.current) {
      adjustModeRef.current = null;
      adjustStartRef.current = null;
    }
    if (!draggingRef.current) return;
    cancelPointerFrame();
    draggingRef.current = false;
    freeDragRef.current = false;
    pressSnapRef.current = null;
    originRef.current = null;
    setDragging(false);
    if (phase === "select") {
      setDraftRect(null);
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
    updateBusy(false);
    setAnnotateHistory({ canUndo: false, canRedo: false });
    setPhase("adjust");
  };

  const onAnnotateClose = async () => {
    const expectedFreezePath = freezePathRef.current;
    if (!expectedFreezePath) throw new Error("截图会话已结束");
    await withTimeout(
      invoke("finish_screenshot", { freezePath: expectedFreezePath }),
      "关闭截图",
    );
    clearFreezeSession();
  };

  const onClose = () => {
    void closeOverlay();
  };

  const onFreezeError = () => {
    const root = document.getElementById("root");
    if (root) root.style.visibility = "";
    failFreeze("冻结画面加载失败，已取消截图");
  };

  const pw = pixelW || pixelRef.current.w;
  const ph = pixelH || pixelRef.current.h;

  /** Committed selection only if large enough (never 4×2 stamp). */
  const committedRect =
    phase === "adjust" && isPaintableRect(rect, pw, ph) ? rect : null;

  /** Free-drag draft only (select); never shares state with committed rect. */
  const activeDraft =
    phase === "select" &&
    dragging &&
    freeDragRef.current &&
    !pressSnapRef.current &&
    isPaintableRect(draftRect, pw, ph)
      ? draftRect
      : null;

  const sizeLabel = committedRect
    ? physLabel(committedRect, pw, ph)
    : activeDraft
      ? physLabel(activeDraft, pw, ph)
      : null;

  const showFreeze =
    Boolean(freezeUrl) &&
    (phase === "select" || phase === "adjust" || phase === "annotate");
  const freezePainted = showFreeze && freezeLoaded;
  // WeChat: crosshair while hunting for a region (before / between selections).
  const showCrosshair =
    phase === "select" && Boolean(cursor) && !busy && !draggingRef.current;
  const isFreeDragging = Boolean(activeDraft);
  // Full-screen dim only when there is no cutout (hover snap or free-drag rect).
  const showFullMask =
    freezePainted &&
    phase === "select" &&
    !hoverSnap &&
    !activeDraft;
  const cursorLabel =
    showCrosshair && cursor ? physCursorLabel(cursor, pw, ph) : null;
  // React hover is a fallback; primary hover paint is native (eval).
  // Hide React hover while native layer is active to avoid double boxes —
  // but if native is gone / locked, React still paints.
  const nativeSnapLive = (() => {
    try {
      return (
        !(window as OpSnapWindow).__opSnapLocked &&
        Boolean(document.getElementById("op-native-snap"))
      );
    } catch {
      return false;
    }
  })();
  const showHoverSnap =
    phase === "select" &&
    Boolean(hoverSnap) &&
    !busy &&
    !isFreeDragging &&
    !nativeSnapLive;

  return (
    <div
      ref={overlayRef}
      tabIndex={-1}
      className={`shot-overlay${
        phase === "adjust" || phase === "annotate" ? " shot-overlay--preview" : ""
      }${phase === "annotate" ? " shot-overlay--annotate" : ""}${
        freezePainted ? " shot-overlay--freeze" : ""
      }${phase === "select" ? " shot-overlay--select" : ""}`}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerCancel}
      onPointerLeave={() => {
        if (!draggingRef.current && !adjustModeRef.current) {
          setCursor(null);
          hoverSnapRef.current = null;
          setHoverSnap(null);
        }
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        // WeChat: right-click reselects when a region exists; otherwise cancels.
        if (phase === "adjust") onReselect();
        else if (phase === "select") void closeOverlay();
      }}
      onDoubleClick={(e) => {
        e.preventDefault();
        // Double-click confirmed region → copy + close.
        if (phase === "adjust" && rect) {
          void onCopy();
        }
      }}
    >
      {/* Full-res freeze stays bright; outside is dimmed by mask/cutout only. */}
      {showFreeze ? (
        <img
          className="shot-freeze"
          src={freezeUrl!}
          alt=""
          draggable={false}
          loading="eager"
          fetchPriority="high"
          decoding="async"
          onError={onFreezeError}
          onLoad={() => {
            setFreezeLoaded(true);
            const root = document.getElementById("root");
            if (root) root.style.visibility = "";
            if (freezePath) {
              void invoke("mark_screenshot_ready", {
                freezePath,
              }).catch((error) =>
                console.error("[OnePoint/一点] mark_screenshot_ready failed", error),
              );
            }
            void pullSession();
          }}
        />
      ) : null}

      {phase === "select" || phase === "adjust" ? (
        <>
          {/* Opaque black before freeze loads (cover-first flash guard). */}
          {!freezePainted ? <div className="shot-mask" aria-hidden /> : null}

          {/* Pre-select: dim entire freeze. Hover-snap cutout replaces this. */}
          {showFullMask ? (
            <div className="shot-mask shot-mask--on-freeze" aria-hidden />
          ) : null}

          {/* WeChat-style: only the single window under the cursor (not all windows). */}
          {showHoverSnap && hoverSnap ? (
            <>
              <div
                className="shot-rect shot-rect--snap"
                style={normStyle(hoverSnap)}
                aria-hidden
              />
              <div className="shot-size-chip" style={sizeChipStyle(hoverSnap)}>
                {physLabel(hoverSnap, pw, ph)} · 单击选取
              </div>
            </>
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
              {cursorLabel ? (
                <div
                  className="shot-coord-chip"
                  style={{
                    left: `calc(${cursor.x * 100}% + 12px)`,
                    top: `calc(${cursor.y * 100}% + 12px)`,
                  }}
                >
                  {cursorLabel}
                </div>
              ) : null}
            </>
          ) : null}

          {/* Free-dragging a new region: draft only (never committed micro-stamp). */}
          {activeDraft ? (
            <>
              <div className="shot-rect shot-rect--drag" style={normStyle(activeDraft)} />
              {sizeLabel ? (
                <div className="shot-size-chip" style={sizeChipStyle(activeDraft)}>
                  {sizeLabel}
                  {shiftRef.current ? (
                    <span className="shot-size-chip__hint">正方形</span>
                  ) : null}
                </div>
              ) : null}
            </>
          ) : null}

          {phase === "select" && !dragging ? (
            <div className="shot-hint">
              <span>移到窗口上出绿框 · 单击选中整窗 · 拖拽自选</span>
              <span className="shot-hint__mode">右键取消 · Esc 退出</span>
            </div>
          ) : null}

          {committedRect ? (
            <div className="shot-inline-preview">
              {/* Cutout selection: bright inside, dim outside via box-shadow. */}
              <div
                className="shot-rect shot-rect--adjust"
                style={normStyle(committedRect)}
                onPointerDown={onMovePointerDown}
                title="拖动移动选区"
              />
              {HANDLES.map((handle) => (
                <div
                  key={handle}
                  className={`shot-handle shot-handle--${handle}`}
                  style={handleStyleNorm(committedRect, handle)}
                  onPointerDown={(e) => onHandlePointerDown(e, handle)}
                />
              ))}
              {sizeLabel ? (
                <div
                  className="shot-size-chip shot-size-chip--preview"
                  style={sizeChipStyle(committedRect)}
                >
                  {sizeLabel}
                </div>
              ) : null}

              {/* WeChat-style compact toolbar under the selection. */}
              <div
                className="shot-toolbar shot-toolbar--wx"
                style={clampToolbarFromNorm(committedRect)}
                onPointerDown={(e) => e.stopPropagation()}
              >
                {DIRECT_ANNOTATE_TOOLS.map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    className="shot-tb-btn"
                    disabled={busy}
                    title={`${item.label} (${item.shortcut})`}
                    onClick={() => void onAnnotate(item.id)}
                  >
                    <span className="shot-tb-btn__icon" aria-hidden>
                      {item.icon}
                    </span>
                    <span className="shot-tb-btn__label">{item.label}</span>
                  </button>
                ))}
                <button
                  type="button"
                  className="shot-tb-btn"
                  disabled={busy}
                  title="保存 (Ctrl+S)"
                  onClick={() => void onSave()}
                >
                  <span className="shot-tb-btn__icon" aria-hidden>
                    ⬇
                  </span>
                  <span className="shot-tb-btn__label">保存</span>
                </button>
                <button
                  type="button"
                  className="shot-tb-btn"
                  disabled={busy}
                  title="取色（复制 HEX）"
                  onClick={() => void enterPicker()}
                >
                  <span className="shot-tb-btn__icon" aria-hidden>
                    🎨
                  </span>
                  <span className="shot-tb-btn__label">取色</span>
                </button>
                <button
                  type="button"
                  className="shot-tb-btn"
                  disabled={busy}
                  title="钉在屏幕上"
                  onClick={() => void onPin()}
                >
                  <span className="shot-tb-btn__icon" aria-hidden>
                    📌
                  </span>
                  <span className="shot-tb-btn__label">钉图</span>
                </button>
                <button
                  type="button"
                  className="shot-tb-btn"
                  disabled={busy}
                  title="重选 (右键)"
                  onClick={onReselect}
                >
                  <span className="shot-tb-btn__icon" aria-hidden>
                    ↺
                  </span>
                  <span className="shot-tb-btn__label">重选</span>
                </button>
                <span className="shot-toolbar__sep" aria-hidden />
                <button
                  type="button"
                  className="shot-tb-btn shot-tb-btn--cancel"
                  disabled={busy}
                  title="取消 (Esc)"
                  onClick={onClose}
                >
                  <span className="shot-tb-btn__icon" aria-hidden>
                    ✕
                  </span>
                </button>
                <button
                  type="button"
                  className="shot-tb-btn shot-tb-btn--ok"
                  disabled={busy}
                  title="完成并复制 (Enter / 双击)"
                  onClick={() => void onCopy()}
                >
                  <span className="shot-tb-btn__icon" aria-hidden>
                    ✓
                  </span>
                </button>
              </div>

              <p className="shot-hint shot-hint--bottom">
                双击 / Enter 完成 · 右键重选 · Esc 取消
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

      {phase === "annotate" && tempPath && rect ? (
        <>
          <div className="shot-inline-annotation" style={normStyle(rect)}>
            <AnnotateCanvas
              ref={annotateCanvasRef}
              imagePath={tempPath}
              initialTool={annotateTool}
              activeTool={annotateTool}
              showToolbar={false}
              onToolChange={setAnnotateTool}
              onHistoryChange={onAnnotateHistoryChange}
              inline
              onBack={onAnnotateBack}
              onClose={onAnnotateClose}
              onStatus={setStatus}
            />
          </div>

          <div
            className="shot-toolbar shot-toolbar--wx"
            style={clampToolbarFromNorm(rect)}
            onPointerDown={(event) => event.stopPropagation()}
            role="toolbar"
            aria-label="标注工具"
          >
            {DIRECT_ANNOTATE_TOOLS.map((item) => (
              <button
                key={item.id}
                type="button"
                className={`shot-tb-btn${annotateTool === item.id ? " annotate__tool--active" : ""}`}
                disabled={busy}
                title={`${item.label} (${item.shortcut})`}
                onClick={() => {
                  setAnnotateTool(item.id);
                  annotateCanvasRef.current?.setTool(item.id);
                }}
              >
                <span className="shot-tb-btn__icon" aria-hidden>
                  {item.icon}
                </span>
                <span className="shot-tb-btn__label">{item.label}</span>
              </button>
            ))}
            <button
              type="button"
              className="shot-tb-btn"
              disabled={busy || !annotateHistory.canUndo}
              title="撤销 (Ctrl+Z)"
              onClick={() => annotateCanvasRef.current?.undo()}
            >
              <span className="shot-tb-btn__icon" aria-hidden>↶</span>
              <span className="shot-tb-btn__label">撤销</span>
            </button>
            <button
              type="button"
              className="shot-tb-btn"
              disabled={busy || !annotateHistory.canRedo}
              title="重做 (Ctrl+Y / Ctrl+Shift+Z)"
              onClick={() => annotateCanvasRef.current?.redo()}
            >
              <span className="shot-tb-btn__icon" aria-hidden>↷</span>
              <span className="shot-tb-btn__label">重做</span>
            </button>
            <span className="shot-toolbar__sep" aria-hidden />
            <button
              type="button"
              className="shot-tb-btn"
              disabled={busy}
              title="保存 (Ctrl+S)"
              onClick={() => annotateCanvasRef.current?.save()}
            >
              <span className="shot-tb-btn__icon" aria-hidden>▣</span>
              <span className="shot-tb-btn__label">保存</span>
            </button>
            <button
              type="button"
              className="shot-tb-btn"
              disabled={busy}
              title="钉在屏幕上"
              onClick={() => void onPinAnnotated()}
            >
              <span className="shot-tb-btn__icon" aria-hidden>📌</span>
              <span className="shot-tb-btn__label">钉图</span>
            </button>
            <button
              type="button"
              className="shot-tb-btn"
              disabled={busy}
              title="返回选区"
              onClick={onAnnotateBack}
            >
              <span className="shot-tb-btn__icon" aria-hidden>←</span>
              <span className="shot-tb-btn__label">返回</span>
            </button>
            <span className="shot-toolbar__sep" aria-hidden />
            <button
              type="button"
              className="shot-tb-btn shot-tb-btn--cancel"
              disabled={busy}
              title="取消 (Esc)"
              onClick={onClose}
            >
              <span className="shot-tb-btn__icon" aria-hidden>×</span>
            </button>
            <button
              type="button"
              className="shot-tb-btn shot-tb-btn--ok"
              disabled={busy}
              title="完成并复制 (Enter / 双击)"
              onClick={() => annotateCanvasRef.current?.copy()}
            >
              <span className="shot-tb-btn__icon" aria-hidden>✓</span>
            </button>
          </div>
        </>
      ) : null}

      {pickerMode ? (
        <div
          className="shot-picker"
          onPointerDown={(event) => {
            event.preventDefault();
            event.stopPropagation();
            void commitPicker();
          }}
          onPointerMove={(event) => onPickerMove(event.clientX, event.clientY)}
        >
          <canvas
            ref={pickerMagRef}
            width={108}
            height={108}
            className="shot-picker__lens"
            style={
              picker
                ? {
                    left: Math.min(picker.x + 18, window.innerWidth - 124),
                    top: Math.min(picker.y + 18, window.innerHeight - 124),
                    visibility: "visible",
                  }
                : { visibility: "hidden" }
            }
          />
          {picker ? (
            <div
              className="shot-picker__chip"
              style={{
                left: Math.min(picker.x + 18, window.innerWidth - 190),
                top: Math.min(picker.y + 138, window.innerHeight - 40),
              }}
            >
              <span className="shot-picker__swatch" style={{ background: picker.hex }} />
              <span className="shot-picker__hex">{picker.hex}</span>
              <span className="shot-picker__hint">点击复制 · Esc 退出</span>
            </div>
          ) : (
            <p className="shot-picker__idle">移动到要取色的位置…</p>
          )}
        </div>
      ) : null}

      {busy && phase !== "annotate" ? (
        <p className="shot-status shot-status--float">处理中…</p>
      ) : null}
    </div>
  );
}
