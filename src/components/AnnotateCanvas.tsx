import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";

export type AnnotateTool = "rect" | "arrow" | "text" | "mosaic";

export interface AnnotateCanvasProps {
  /** Absolute filesystem path of the source PNG. */
  imagePath: string;
  onBack: () => void;
  onClose: () => void;
  onStatus?: (msg: string | null) => void;
}

const STROKE = "#ff4d4f";
const LINE_WIDTH_CSS = 3;
const MOSAIC_BLOCK_CSS = 12;
const FONT_SIZE_CSS = 20;

const TOOLS: { id: AnnotateTool; label: string; shortcut: string }[] = [
  { id: "rect", label: "矩形", shortcut: "R / 1" },
  { id: "arrow", label: "箭头", shortcut: "A / 2" },
  { id: "text", label: "文字", shortcut: "T / 3" },
  { id: "mosaic", label: "马赛克", shortcut: "M / 4" },
];

interface Point {
  x: number;
  y: number;
}

interface PixelRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

interface CanvasMetrics {
  lineWidth: number;
  fontSize: number;
  mosaicBlock: number;
}

type AnnotationCommand =
  | { kind: "rect"; from: Point; to: Point; lineWidth: number }
  | { kind: "arrow"; from: Point; to: Point; lineWidth: number }
  | { kind: "text"; at: Point; value: string; fontSize: number }
  | { kind: "mosaic"; rect: PixelRect; block: number };

type PreviewCommand = Exclude<AnnotationCommand, { kind: "text" }>;

interface TextDraft {
  x: number;
  y: number;
  value: string;
  fontSize: number;
}

function canvasPoint(
  canvas: HTMLCanvasElement,
  clientX: number,
  clientY: number,
): Point {
  const rect = canvas.getBoundingClientRect();
  const sx = canvas.width / Math.max(rect.width, 1);
  const sy = canvas.height / Math.max(rect.height, 1);
  return {
    x: (clientX - rect.left) * sx,
    y: (clientY - rect.top) * sy,
  };
}

function canvasMetrics(canvas: HTMLCanvasElement): CanvasMetrics {
  const rect = canvas.getBoundingClientRect();
  const sx = canvas.width / Math.max(rect.width, 1);
  const sy = canvas.height / Math.max(rect.height, 1);
  const scale = Math.max(sx, sy);
  return {
    lineWidth: Math.max(2, Math.round(LINE_WIDTH_CSS * scale)),
    fontSize: Math.max(14, Math.round(FONT_SIZE_CSS * scale)),
    mosaicBlock: Math.max(4, Math.round(MOSAIC_BLOCK_CSS * scale)),
  };
}

function normalizedRect(a: Point, b: Point, width: number, height: number): PixelRect {
  const left = Math.max(0, Math.min(width, Math.floor(Math.min(a.x, b.x))));
  const top = Math.max(0, Math.min(height, Math.floor(Math.min(a.y, b.y))));
  const right = Math.max(left, Math.min(width, Math.ceil(Math.max(a.x, b.x))));
  const bottom = Math.max(top, Math.min(height, Math.ceil(Math.max(a.y, b.y))));
  return { x: left, y: top, w: right - left, h: bottom - top };
}

function drawArrow(
  ctx: CanvasRenderingContext2D,
  from: Point,
  to: Point,
  lineWidth: number,
) {
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  const len = Math.hypot(dx, dy);
  if (len < 2) return;

  const angle = Math.atan2(dy, dx);
  const head = Math.min(lineWidth * 6, Math.max(lineWidth * 3, len * 0.22));

  ctx.save();
  ctx.strokeStyle = STROKE;
  ctx.fillStyle = STROKE;
  ctx.lineWidth = lineWidth;
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  ctx.beginPath();
  ctx.moveTo(from.x, from.y);
  ctx.lineTo(to.x - Math.cos(angle) * head * 0.3, to.y - Math.sin(angle) * head * 0.3);
  ctx.stroke();

  ctx.beginPath();
  ctx.moveTo(to.x, to.y);
  ctx.lineTo(
    to.x - head * Math.cos(angle - Math.PI / 7),
    to.y - head * Math.sin(angle - Math.PI / 7),
  );
  ctx.lineTo(
    to.x - head * Math.cos(angle + Math.PI / 7),
    to.y - head * Math.sin(angle + Math.PI / 7),
  );
  ctx.closePath();
  ctx.fill();
  ctx.restore();
}

function drawRectStroke(
  ctx: CanvasRenderingContext2D,
  from: Point,
  to: Point,
  lineWidth: number,
) {
  const rect = normalizedRect(from, to, ctx.canvas.width, ctx.canvas.height);
  if (rect.w < 1 || rect.h < 1) return;
  ctx.save();
  ctx.strokeStyle = STROKE;
  ctx.lineWidth = lineWidth;
  ctx.strokeRect(rect.x + lineWidth / 2, rect.y + lineWidth / 2, rect.w - lineWidth, rect.h - lineWidth);
  ctx.restore();
}

function pixelate(imageData: ImageData, block: number) {
  const { data, width, height } = imageData;
  const size = Math.max(2, block);
  for (let by = 0; by < height; by += size) {
    for (let bx = 0; bx < width; bx += size) {
      const bw = Math.min(size, width - bx);
      const bh = Math.min(size, height - by);
      let r = 0;
      let g = 0;
      let b = 0;
      let a = 0;
      const count = bw * bh;

      for (let y = by; y < by + bh; y++) {
        for (let x = bx; x < bx + bw; x++) {
          const index = (y * width + x) * 4;
          r += data[index]!;
          g += data[index + 1]!;
          b += data[index + 2]!;
          a += data[index + 3]!;
        }
      }

      r = Math.round(r / count);
      g = Math.round(g / count);
      b = Math.round(b / count);
      a = Math.round(a / count);
      for (let y = by; y < by + bh; y++) {
        for (let x = bx; x < bx + bw; x++) {
          const index = (y * width + x) * 4;
          data[index] = r;
          data[index + 1] = g;
          data[index + 2] = b;
          data[index + 3] = a;
        }
      }
    }
  }
}

function applyMosaic(
  target: CanvasRenderingContext2D,
  base: HTMLImageElement,
  rect: PixelRect,
  block: number,
  scratch: HTMLCanvasElement,
) {
  if (rect.w < 2 || rect.h < 2) return;
  scratch.width = rect.w;
  scratch.height = rect.h;
  const ctx = scratch.getContext("2d", { willReadFrequently: true });
  if (!ctx) throw new Error("马赛克画布未就绪");

  // Compose only the selected patch. It is much cheaper than cloning the full
  // screenshot and makes mosaic respect annotations already under the region.
  ctx.drawImage(base, rect.x, rect.y, rect.w, rect.h, 0, 0, rect.w, rect.h);
  ctx.drawImage(target.canvas, rect.x, rect.y, rect.w, rect.h, 0, 0, rect.w, rect.h);
  const pixels = ctx.getImageData(0, 0, rect.w, rect.h);
  pixelate(pixels, block);
  target.putImageData(pixels, rect.x, rect.y);
}

function drawCommand(
  ctx: CanvasRenderingContext2D,
  base: HTMLImageElement,
  command: AnnotationCommand,
  scratch: HTMLCanvasElement,
) {
  switch (command.kind) {
    case "rect":
      drawRectStroke(ctx, command.from, command.to, command.lineWidth);
      break;
    case "arrow":
      drawArrow(ctx, command.from, command.to, command.lineWidth);
      break;
    case "text":
      ctx.save();
      ctx.font = `bold ${command.fontSize}px system-ui, "Segoe UI", sans-serif`;
      ctx.fillStyle = STROKE;
      ctx.textBaseline = "top";
      ctx.strokeStyle = "rgba(0, 0, 0, 0.55)";
      ctx.lineWidth = Math.max(2, Math.round(command.fontSize * 0.14));
      ctx.strokeText(command.value, command.at.x, command.at.y);
      ctx.fillText(command.value, command.at.x, command.at.y);
      ctx.restore();
      break;
    case "mosaic":
      applyMosaic(ctx, base, command.rect, command.block, scratch);
      break;
  }
}

function previewArrowHead(from: Point, to: Point, lineWidth: number): string {
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  const length = Math.hypot(dx, dy);
  if (length < 2) return "";
  const angle = Math.atan2(dy, dx);
  const head = Math.min(lineWidth * 6, Math.max(lineWidth * 3, length * 0.22));
  const a = `${to.x},${to.y}`;
  const b = `${to.x - head * Math.cos(angle - Math.PI / 7)},${to.y - head * Math.sin(angle - Math.PI / 7)}`;
  const c = `${to.x - head * Math.cos(angle + Math.PI / 7)},${to.y - head * Math.sin(angle + Math.PI / 7)}`;
  return `${a} ${b} ${c}`;
}

function errMsg(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error);
}

/**
 * Layered annotation surface.
 *
 * The source image remains an <img>; the annotation canvas stores only drawn
 * pixels, and undo/redo stores compact drawing commands. This avoids keeping
 * 30 full-screen ImageData snapshots in memory (about 1 GB at 4K).
 */
export function AnnotateCanvas({
  imagePath,
  onBack,
  onClose,
  onStatus,
}: AnnotateCanvasProps) {
  const baseImageRef = useRef<HTMLImageElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const scratchRef = useRef<HTMLCanvasElement | null>(null);
  const historyRef = useRef<AnnotationCommand[]>([]);
  const redoRef = useRef<AnnotationCommand[]>([]);
  const dragOriginRef = useRef<Point | null>(null);
  const pendingPreviewRef = useRef<Point | null>(null);
  const previewFrameRef = useRef<number | null>(null);
  const textAnchorRef = useRef<Point | null>(null);
  const textDraftRef = useRef<TextDraft | null>(null);
  const finishTimerRef = useRef<number | null>(null);

  const [tool, setTool] = useState<AnnotateTool>("rect");
  const [ready, setReady] = useState(false);
  const [busy, setBusy] = useState(false);
  const [canUndo, setCanUndo] = useState(false);
  const [canRedo, setCanRedo] = useState(false);
  const [preview, setPreview] = useState<PreviewCommand | null>(null);
  const [textDraft, setTextDraft] = useState<TextDraft | null>(null);
  const [localStatus, setLocalStatus] = useState<string | null>(null);

  const imageUrl = useMemo(() => convertFileSrc(imagePath), [imagePath]);

  const setStatus = useCallback(
    (message: string | null) => {
      setLocalStatus(message);
      onStatus?.(message);
    },
    [onStatus],
  );

  const updateTextDraft = useCallback((next: TextDraft | null) => {
    textDraftRef.current = next;
    setTextDraft(next);
  }, []);

  const clearPreviewFrame = useCallback(() => {
    if (previewFrameRef.current != null) {
      window.cancelAnimationFrame(previewFrameRef.current);
      previewFrameRef.current = null;
    }
    pendingPreviewRef.current = null;
  }, []);

  const clearFinishTimer = useCallback(() => {
    if (finishTimerRef.current != null) {
      window.clearTimeout(finishTimerRef.current);
      finishTimerRef.current = null;
    }
  }, []);

  const syncHistoryButtons = useCallback(() => {
    setCanUndo(historyRef.current.length > 0);
    setCanRedo(redoRef.current.length > 0);
  }, []);

  const scratchCanvas = useCallback(() => {
    if (!scratchRef.current) scratchRef.current = document.createElement("canvas");
    return scratchRef.current;
  }, []);

  const drawCommittedCommand = useCallback(
    (command: AnnotationCommand) => {
      const canvas = canvasRef.current;
      const base = baseImageRef.current;
      const ctx = canvas?.getContext("2d");
      if (!canvas || !base || !ctx || !base.complete || !base.naturalWidth) {
        throw new Error("标注画布未就绪");
      }
      drawCommand(ctx, base, command, scratchCanvas());
    },
    [scratchCanvas],
  );

  const rebuildAnnotation = useCallback(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) throw new Error("标注画布未就绪");
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    for (const command of historyRef.current) drawCommittedCommand(command);
  }, [drawCommittedCommand]);

  const commitCommand = useCallback(
    (command: AnnotationCommand): boolean => {
      try {
        drawCommittedCommand(command);
        historyRef.current.push(command);
        redoRef.current = [];
        syncHistoryButtons();
        setStatus(null);
        return true;
      } catch (error) {
        console.error("annotation command failed", error);
        setStatus(errMsg(error) || "标注失败");
        return false;
      }
    },
    [drawCommittedCommand, setStatus, syncHistoryButtons],
  );

  const commitText = useCallback(() => {
    const draft = textDraftRef.current;
    const anchor = textAnchorRef.current;
    textDraftRef.current = null;
    textAnchorRef.current = null;
    setTextDraft(null);
    if (!draft || !anchor) return;

    const value = draft.value.trim();
    if (!value) return;
    commitCommand({ kind: "text", at: anchor, value, fontSize: draft.fontSize });
  }, [commitCommand]);

  const cancelText = useCallback(() => {
    textAnchorRef.current = null;
    updateTextDraft(null);
  }, [updateTextDraft]);

  const resetEditor = useCallback(() => {
    clearPreviewFrame();
    clearFinishTimer();
    historyRef.current = [];
    redoRef.current = [];
    dragOriginRef.current = null;
    textAnchorRef.current = null;
    scratchRef.current = null;
    updateTextDraft(null);
    setReady(false);
    setBusy(false);
    setPreview(null);
    setCanUndo(false);
    setCanRedo(false);
    setStatus(null);
    const canvas = canvasRef.current;
    if (canvas) {
      // Release a previous high-resolution backing store before loading another shot.
      canvas.width = 1;
      canvas.height = 1;
    }
  }, [clearFinishTimer, clearPreviewFrame, setStatus, updateTextDraft]);

  useEffect(() => {
    resetEditor();
  }, [imagePath, resetEditor]);

  useEffect(
    () => () => {
      clearPreviewFrame();
      clearFinishTimer();
      scratchRef.current = null;
    },
    [clearFinishTimer, clearPreviewFrame],
  );

  const onImageLoad = useCallback(() => {
    const image = baseImageRef.current;
    const canvas = canvasRef.current;
    if (!image || !canvas) return;
    const width = image.naturalWidth || image.width;
    const height = image.naturalHeight || image.height;
    if (!width || !height) {
      setStatus("加载截图失败");
      return;
    }
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext("2d");
    if (!ctx) {
      setStatus("标注画布未就绪");
      return;
    }
    ctx.clearRect(0, 0, width, height);
    setReady(true);
    setStatus(null);
  }, [setStatus]);

  const onUndo = useCallback(() => {
    if (busy || !historyRef.current.length) return;
    cancelText();
    const command = historyRef.current.pop();
    if (!command) return;
    redoRef.current.push(command);
    try {
      rebuildAnnotation();
      syncHistoryButtons();
      setStatus(null);
    } catch (error) {
      historyRef.current.push(command);
      redoRef.current.pop();
      console.error("annotation undo failed", error);
      setStatus(errMsg(error) || "撤销失败");
    }
  }, [busy, cancelText, rebuildAnnotation, setStatus, syncHistoryButtons]);

  const onRedo = useCallback(() => {
    if (busy || !redoRef.current.length) return;
    cancelText();
    const command = redoRef.current.pop();
    if (!command) return;
    try {
      drawCommittedCommand(command);
      historyRef.current.push(command);
      syncHistoryButtons();
      setStatus(null);
    } catch (error) {
      redoRef.current.push(command);
      console.error("annotation redo failed", error);
      setStatus(errMsg(error) || "重做失败");
    }
  }, [busy, cancelText, drawCommittedCommand, setStatus, syncHistoryButtons]);

  const previewFromPoints = useCallback(
    (from: Point, to: Point) => {
      const canvas = canvasRef.current;
      if (!canvas) return;
      const metrics = canvasMetrics(canvas);
      if (tool === "rect") {
        setPreview({ kind: "rect", from, to, lineWidth: metrics.lineWidth });
      } else if (tool === "arrow") {
        setPreview({ kind: "arrow", from, to, lineWidth: metrics.lineWidth });
      } else if (tool === "mosaic") {
        setPreview({
          kind: "mosaic",
          rect: normalizedRect(from, to, canvas.width, canvas.height),
          block: metrics.mosaicBlock,
        });
      }
    },
    [tool],
  );

  const queuePreview = useCallback(
    (point: Point) => {
      pendingPreviewRef.current = point;
      if (previewFrameRef.current != null) return;
      previewFrameRef.current = window.requestAnimationFrame(() => {
        previewFrameRef.current = null;
        const current = pendingPreviewRef.current;
        pendingPreviewRef.current = null;
        const origin = dragOriginRef.current;
        if (current && origin) previewFromPoints(origin, current);
      });
    },
    [previewFromPoints],
  );

  const onPointerDown = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    if (!ready || busy || event.button !== 0) return;
    const canvas = canvasRef.current;
    if (!canvas) return;
    const point = canvasPoint(canvas, event.clientX, event.clientY);

    if (tool === "text") {
      if (textDraftRef.current) commitText();
      const bounds = canvas.getBoundingClientRect();
      const metrics = canvasMetrics(canvas);
      textAnchorRef.current = point;
      updateTextDraft({
        x: Math.max(0, Math.min(event.clientX - bounds.left, Math.max(0, bounds.width - 170))),
        y: Math.max(0, Math.min(event.clientY - bounds.top, Math.max(0, bounds.height - 38))),
        value: "",
        fontSize: metrics.fontSize,
      });
      return;
    }

    clearPreviewFrame();
    canvas.setPointerCapture(event.pointerId);
    dragOriginRef.current = point;
    setPreview(null);
    setStatus(null);
  };

  const onPointerMove = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    const origin = dragOriginRef.current;
    const canvas = canvasRef.current;
    if (!origin || !canvas || tool === "text") return;
    queuePreview(canvasPoint(canvas, event.clientX, event.clientY));
  };

  const finishDrag = (event?: ReactPointerEvent<HTMLCanvasElement>, commit = false) => {
    const origin = dragOriginRef.current;
    const canvas = canvasRef.current;
    clearPreviewFrame();
    setPreview(null);
    dragOriginRef.current = null;
    if (canvas && event) {
      try {
        canvas.releasePointerCapture(event.pointerId);
      } catch {
        /* pointer was already released */
      }
    }
    if (!origin || !canvas || !event || !commit) return;

    const point = canvasPoint(canvas, event.clientX, event.clientY);
    const metrics = canvasMetrics(canvas);
    const minimum = Math.max(2, metrics.lineWidth);
    if (Math.abs(point.x - origin.x) < minimum && Math.abs(point.y - origin.y) < minimum) return;

    if (tool === "rect") {
      commitCommand({ kind: "rect", from: origin, to: point, lineWidth: metrics.lineWidth });
    } else if (tool === "arrow") {
      commitCommand({ kind: "arrow", from: origin, to: point, lineWidth: metrics.lineWidth });
    } else if (tool === "mosaic") {
      const rect = normalizedRect(origin, point, canvas.width, canvas.height);
      if (rect.w >= minimum && rect.h >= minimum) {
        commitCommand({ kind: "mosaic", rect, block: metrics.mosaicBlock });
      }
    }
  };

  const exportTempPng = useCallback(async (): Promise<string> => {
    const base = baseImageRef.current;
    const annotations = canvasRef.current;
    if (!base || !annotations || !base.complete || !base.naturalWidth) {
      throw new Error("画布未就绪");
    }

    // Composite only at export time. The editor itself never duplicates a full
    // image for every drag or undo step.
    const output = document.createElement("canvas");
    output.width = annotations.width;
    output.height = annotations.height;
    const ctx = output.getContext("2d");
    if (!ctx) throw new Error("导出画布未就绪");
    ctx.drawImage(base, 0, 0);
    ctx.drawImage(annotations, 0, 0);
    const blob = await new Promise<Blob>((resolve, reject) => {
      output.toBlob(
        (value) => (value ? resolve(value) : reject(new Error("导出 PNG 失败"))),
        "image/png",
      );
    });
    output.width = 0;
    output.height = 0;
    const bytes = new Uint8Array(await blob.arrayBuffer());
    try {
      return await invoke<string>("write_temp_png", { bytes });
    } catch {
      return await invoke<string>("write_temp_png", { bytes: Array.from(bytes) });
    }
  }, []);

  const scheduleFinish = useCallback(
    (delay: number) => {
      clearFinishTimer();
      finishTimerRef.current = window.setTimeout(() => {
        finishTimerRef.current = null;
        onClose();
      }, delay);
    },
    [clearFinishTimer, onClose],
  );

  const onCopy = useCallback(async () => {
    if (!ready || busy) return;
    commitText();
    setBusy(true);
    setStatus(null);
    try {
      const path = await exportTempPng();
      await invoke("copy_image_file_to_clipboard", { path });
      setStatus("已复制到剪贴板");
      scheduleFinish(280);
    } catch (error) {
      setStatus(errMsg(error) || "复制失败");
      setBusy(false);
    }
  }, [busy, commitText, exportTempPng, ready, scheduleFinish, setStatus]);

  const onSave = useCallback(async () => {
    if (!ready || busy) return;
    commitText();
    setBusy(true);
    setStatus(null);
    try {
      const path = await exportTempPng();
      const destination = await invoke<string>("save_screenshot", {
        tempPath: path,
        destDir: null,
      });
      setStatus(`已保存：${destination}`);
      scheduleFinish(480);
    } catch (error) {
      setStatus(errMsg(error) || "保存失败");
      setBusy(false);
    }
  }, [busy, commitText, exportTempPng, ready, scheduleFinish, setStatus]);

  const onTextSubmit = (event: FormEvent) => {
    event.preventDefault();
    commitText();
  };

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.target as HTMLElement | null)?.closest?.(".annotate__text-input")) return;
      if (busy || !ready) return;

      const modifier = event.ctrlKey || event.metaKey;
      if (modifier && event.key.toLowerCase() === "z") {
        event.preventDefault();
        if (event.shiftKey) onRedo();
        else onUndo();
        return;
      }
      if (modifier && event.key.toLowerCase() === "y") {
        event.preventDefault();
        onRedo();
        return;
      }
      if (event.key === "Enter" || (modifier && event.key.toLowerCase() === "c")) {
        event.preventDefault();
        void onCopy();
        return;
      }
      if (modifier && event.key.toLowerCase() === "s") {
        event.preventDefault();
        void onSave();
        return;
      }
      if (modifier || event.altKey) return;

      const next: Record<string, AnnotateTool> = {
        r: "rect",
        R: "rect",
        "1": "rect",
        a: "arrow",
        A: "arrow",
        "2": "arrow",
        t: "text",
        T: "text",
        "3": "text",
        m: "mosaic",
        M: "mosaic",
        "4": "mosaic",
      };
      const selected = next[event.key];
      if (selected) {
        event.preventDefault();
        if (textDraftRef.current) commitText();
        setTool(selected);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [busy, commitText, onCopy, onRedo, onSave, onUndo, ready]);

  const previewRect =
    preview && (preview.kind === "rect" || preview.kind === "mosaic")
      ? preview.kind === "rect"
        ? normalizedRect(preview.from, preview.to, canvasRef.current?.width ?? 0, canvasRef.current?.height ?? 0)
        : preview.rect
      : null;

  return (
    <div className="annotate" onPointerDown={(event) => event.stopPropagation()}>
      <div className="annotate__toolbar" role="toolbar" aria-label="标注工具">
        {TOOLS.map((item) => (
          <button
            key={item.id}
            type="button"
            className={tool === item.id ? "annotate__tool--active" : undefined}
            disabled={busy}
            title={`${item.label} (${item.shortcut})`}
            onClick={() => {
              if (textDraftRef.current) commitText();
              setTool(item.id);
            }}
          >
            {item.label}
          </button>
        ))}
        <button type="button" disabled={busy || !canUndo} onClick={onUndo} title="撤销 (Ctrl+Z)">
          撤销
        </button>
        <button type="button" disabled={busy || !canRedo} onClick={onRedo} title="重做 (Ctrl+Y / Ctrl+Shift+Z)">
          重做
        </button>
        <span className="annotate__sep" aria-hidden />
        <button type="button" disabled={busy || !ready} onClick={() => void onCopy()}>
          复制
        </button>
        <button type="button" disabled={busy || !ready} onClick={() => void onSave()}>
          保存
        </button>
        <button type="button" disabled={busy} onClick={onBack}>
          返回
        </button>
        <button type="button" className="shot-toolbar__close" disabled={busy} onClick={onClose}>
          关闭
        </button>
      </div>

      <div className="annotate__stage">
        <div className="annotate__canvas-wrap">
          <img
            ref={baseImageRef}
            className="annotate__image"
            src={imageUrl}
            alt="截图标注底图"
            draggable={false}
            onLoad={onImageLoad}
            onError={() => setStatus("加载截图失败")}
          />
          <canvas
            ref={canvasRef}
            className="annotate__canvas"
            aria-label="截图标注画布"
            onPointerDown={onPointerDown}
            onPointerMove={onPointerMove}
            onPointerUp={(event) => finishDrag(event, true)}
            onPointerCancel={(event) => finishDrag(event, false)}
          />
          {ready && preview ? (
            <svg
              className="annotate__preview"
              viewBox={`0 0 ${canvasRef.current?.width ?? 1} ${canvasRef.current?.height ?? 1}`}
              preserveAspectRatio="none"
              aria-hidden
            >
              {preview.kind === "arrow" ? (
                <>
                  <line
                    x1={preview.from.x}
                    y1={preview.from.y}
                    x2={preview.to.x}
                    y2={preview.to.y}
                    stroke={STROKE}
                    strokeWidth={preview.lineWidth}
                    strokeLinecap="round"
                  />
                  <polygon points={previewArrowHead(preview.from, preview.to, preview.lineWidth)} fill={STROKE} />
                </>
              ) : previewRect ? (
                <rect
                  x={previewRect.x + (preview.kind === "rect" ? preview.lineWidth / 2 : 0.5)}
                  y={previewRect.y + (preview.kind === "rect" ? preview.lineWidth / 2 : 0.5)}
                  width={Math.max(0, previewRect.w - (preview.kind === "rect" ? preview.lineWidth : 1))}
                  height={Math.max(0, previewRect.h - (preview.kind === "rect" ? preview.lineWidth : 1))}
                  fill="none"
                  stroke={preview.kind === "mosaic" ? "rgba(255,255,255,0.9)" : STROKE}
                  strokeWidth={preview.kind === "mosaic" ? 1.5 : preview.lineWidth}
                  strokeDasharray={preview.kind === "mosaic" ? "8 5" : undefined}
                />
              ) : null}
            </svg>
          ) : null}
          {textDraft ? (
            <form
              className="annotate__text-form"
              style={{ left: textDraft.x, top: textDraft.y }}
              onSubmit={onTextSubmit}
            >
              <input
                autoFocus
                className="annotate__text-input"
                value={textDraft.value}
                placeholder="输入文字，Enter 确认"
                onChange={(event) => {
                  const next = textDraftRef.current
                    ? { ...textDraftRef.current, value: event.target.value }
                    : null;
                  updateTextDraft(next);
                }}
                onKeyDown={(event) => {
                  if (event.key === "Escape") {
                    event.preventDefault();
                    event.stopPropagation();
                    cancelText();
                  }
                }}
                onBlur={() => {
                  if (textDraftRef.current?.value.trim()) commitText();
                  else cancelText();
                }}
              />
            </form>
          ) : null}
        </div>
      </div>

      {localStatus ? <p className="shot-status">{localStatus}</p> : null}
      {!ready && !localStatus ? <p className="shot-status">加载中…</p> : null}
    </div>
  );
}
