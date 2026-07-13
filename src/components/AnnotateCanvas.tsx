import {
  useCallback,
  useEffect,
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

const MAX_UNDO = 30;
const STROKE = "#ff4d4f";
const LINE_WIDTH = 3;
const MOSAIC_BLOCK = 12;
const FONT = "bold 20px system-ui, 'Segoe UI', sans-serif";

const TOOLS: { id: AnnotateTool; label: string }[] = [
  { id: "rect", label: "矩形" },
  { id: "arrow", label: "箭头" },
  { id: "text", label: "文字" },
  { id: "mosaic", label: "马赛克" },
];

interface Point {
  x: number;
  y: number;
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

function drawArrow(
  ctx: CanvasRenderingContext2D,
  from: Point,
  to: Point,
  color: string,
  lineWidth: number,
) {
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  const len = Math.hypot(dx, dy);
  if (len < 2) return;

  const angle = Math.atan2(dy, dx);
  const head = Math.min(18, Math.max(10, len * 0.22));

  ctx.save();
  ctx.strokeStyle = color;
  ctx.fillStyle = color;
  ctx.lineWidth = lineWidth;
  ctx.lineCap = "round";
  ctx.lineJoin = "round";

  // Shaft ends before the head tip.
  const tipBack = head * 0.85;
  const endX = to.x - Math.cos(angle) * tipBack * 0.35;
  const endY = to.y - Math.sin(angle) * tipBack * 0.35;

  ctx.beginPath();
  ctx.moveTo(from.x, from.y);
  ctx.lineTo(endX, endY);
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
  a: Point,
  b: Point,
  color: string,
  lineWidth: number,
) {
  const x = Math.min(a.x, b.x);
  const y = Math.min(a.y, b.y);
  const w = Math.abs(b.x - a.x);
  const h = Math.abs(b.y - a.y);
  if (w < 1 || h < 1) return;
  ctx.save();
  ctx.strokeStyle = color;
  ctx.lineWidth = lineWidth;
  ctx.strokeRect(x + 0.5, y + 0.5, w, h);
  ctx.restore();
}

/** Pixelate region [x,y,w,h] by averaging MOSAIC_BLOCK-sized tiles. */
function applyMosaic(
  ctx: CanvasRenderingContext2D,
  x0: number,
  y0: number,
  w: number,
  h: number,
  block: number,
) {
  const canvas = ctx.canvas;
  const rx = Math.max(0, Math.floor(Math.min(x0, x0 + w)));
  const ry = Math.max(0, Math.floor(Math.min(y0, y0 + h)));
  const rw = Math.min(canvas.width - rx, Math.ceil(Math.abs(w)));
  const rh = Math.min(canvas.height - ry, Math.ceil(Math.abs(h)));
  if (rw < 2 || rh < 2) return;

  const imageData = ctx.getImageData(rx, ry, rw, rh);
  const { data, width, height } = imageData;
  const b = Math.max(2, block);

  for (let by = 0; by < height; by += b) {
    for (let bx = 0; bx < width; bx += b) {
      const bw = Math.min(b, width - bx);
      const bh = Math.min(b, height - by);
      let r = 0;
      let g = 0;
      let bl = 0;
      let a = 0;
      let n = 0;
      for (let y = by; y < by + bh; y++) {
        for (let x = bx; x < bx + bw; x++) {
          const i = (y * width + x) * 4;
          r += data[i]!;
          g += data[i + 1]!;
          bl += data[i + 2]!;
          a += data[i + 3]!;
          n++;
        }
      }
      if (n === 0) continue;
      r = Math.round(r / n);
      g = Math.round(g / n);
      bl = Math.round(bl / n);
      a = Math.round(a / n);
      for (let y = by; y < by + bh; y++) {
        for (let x = bx; x < bx + bw; x++) {
          const i = (y * width + x) * 4;
          data[i] = r;
          data[i + 1] = g;
          data[i + 2] = bl;
          data[i + 3] = a;
        }
      }
    }
  }
  ctx.putImageData(imageData, rx, ry);
}

function errMsg(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}

/**
 * Full-image annotate surface: rect / arrow / text / mosaic + undo (max 30).
 * Export via canvas → write_temp_png → copy/save commands.
 */
export function AnnotateCanvas({
  imagePath,
  onBack,
  onClose,
  onStatus,
}: AnnotateCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const undoStack = useRef<ImageData[]>([]);
  const dragOrigin = useRef<Point | null>(null);
  const snapshotBeforeDrag = useRef<ImageData | null>(null);
  const textAnchor = useRef<Point | null>(null);
  const textDraftRef = useRef<{
    x: number;
    y: number;
    value: string;
  } | null>(null);

  const [tool, setTool] = useState<AnnotateTool>("rect");
  const [ready, setReady] = useState(false);
  const [busy, setBusy] = useState(false);
  const [canUndo, setCanUndo] = useState(false);
  const [textDraft, setTextDraft] = useState<{
    x: number;
    y: number;
    value: string;
  } | null>(null);
  const [localStatus, setLocalStatus] = useState<string | null>(null);

  const updateTextDraft = useCallback(
    (next: { x: number; y: number; value: string } | null) => {
      textDraftRef.current = next;
      setTextDraft(next);
    },
    [],
  );

  const setStatus = useCallback(
    (msg: string | null) => {
      setLocalStatus(msg);
      onStatus?.(msg);
    },
    [onStatus],
  );

  // Load base PNG onto canvas at natural pixel size.
  useEffect(() => {
    let cancelled = false;
    setReady(false);
    undoStack.current = [];
    setCanUndo(false);
    updateTextDraft(null);

    const img = new Image();
    img.onload = () => {
      if (cancelled) return;
      const canvas = canvasRef.current;
      if (!canvas) return;
      const w = img.naturalWidth || img.width;
      const h = img.naturalHeight || img.height;
      canvas.width = w;
      canvas.height = h;
      const ctx = canvas.getContext("2d");
      if (!ctx) return;
      ctx.drawImage(img, 0, 0);
      setReady(true);
      setStatus(null);
    };
    img.onerror = () => {
      if (!cancelled) setStatus("加载截图失败");
    };
    img.src = convertFileSrc(imagePath);
    return () => {
      cancelled = true;
    };
  }, [imagePath, setStatus, updateTextDraft]);

  const pushUndo = useCallback(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    try {
      const snap = ctx.getImageData(0, 0, canvas.width, canvas.height);
      const stack = undoStack.current;
      stack.push(snap);
      if (stack.length > MAX_UNDO) stack.shift();
      setCanUndo(stack.length > 0);
    } catch (e) {
      console.error("undo snapshot failed", e);
    }
  }, []);

  const onUndo = useCallback(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    const stack = undoStack.current;
    const prev = stack.pop();
    if (!prev) return;
    ctx.putImageData(prev, 0, 0);
    setCanUndo(stack.length > 0);
    updateTextDraft(null);
    setStatus(null);
  }, [setStatus, updateTextDraft]);

  const restoreSnapshot = useCallback((snap: ImageData | null) => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx || !snap) return;
    ctx.putImageData(snap, 0, 0);
  }, []);

  const onPointerDown = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    if (!ready || busy) return;
    if (e.button !== 0) return;
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;

    const p = canvasPoint(canvas, e.clientX, e.clientY);

    if (tool === "text") {
      // Place floating input in CSS space relative to the canvas wrap
      // (position:relative box sized to the canvas display box).
      const rect = canvas.getBoundingClientRect();
      textAnchor.current = p;
      updateTextDraft({
        x: e.clientX - rect.left,
        y: e.clientY - rect.top,
        value: "",
      });
      return;
    }

    canvas.setPointerCapture(e.pointerId);
    dragOrigin.current = p;
    try {
      snapshotBeforeDrag.current = ctx.getImageData(0, 0, canvas.width, canvas.height);
    } catch {
      snapshotBeforeDrag.current = null;
    }
  };

  const onPointerMove = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    const origin = dragOrigin.current;
    if (!origin || tool === "text") return;
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    const snap = snapshotBeforeDrag.current;
    if (!canvas || !ctx || !snap) return;

    const p = canvasPoint(canvas, e.clientX, e.clientY);
    ctx.putImageData(snap, 0, 0);

    if (tool === "rect") {
      drawRectStroke(ctx, origin, p, STROKE, LINE_WIDTH);
    } else if (tool === "arrow") {
      drawArrow(ctx, origin, p, STROKE, LINE_WIDTH);
    } else if (tool === "mosaic") {
      // Live preview: dashed selection rect.
      const x = Math.min(origin.x, p.x);
      const y = Math.min(origin.y, p.y);
      const w = Math.abs(p.x - origin.x);
      const h = Math.abs(p.y - origin.y);
      ctx.save();
      ctx.strokeStyle = "rgba(255,255,255,0.85)";
      ctx.setLineDash([6, 4]);
      ctx.lineWidth = 1.5;
      ctx.strokeRect(x + 0.5, y + 0.5, w, h);
      ctx.restore();
    }
  };

  const clearDrag = useCallback(
    (e?: ReactPointerEvent<HTMLCanvasElement>) => {
      const canvas = canvasRef.current;
      if (canvas && e) {
        try {
          canvas.releasePointerCapture(e.pointerId);
        } catch {
          /* ignore */
        }
      }
      dragOrigin.current = null;
      snapshotBeforeDrag.current = null;
    },
    [],
  );

  const onPointerUp = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    const origin = dragOrigin.current;
    if (!origin || tool === "text") return;
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    const snap = snapshotBeforeDrag.current;
    if (!canvas || !ctx) {
      clearDrag(e);
      return;
    }

    try {
      canvas.releasePointerCapture(e.pointerId);
    } catch {
      /* ignore */
    }

    const p = canvasPoint(canvas, e.clientX, e.clientY);
    const dx = Math.abs(p.x - origin.x);
    const dy = Math.abs(p.y - origin.y);

    // Too small — discard.
    if (dx < 2 && dy < 2) {
      restoreSnapshot(snap);
      dragOrigin.current = null;
      snapshotBeforeDrag.current = null;
      return;
    }

    // Commit: restore pre-drag, push undo of that state, then draw final.
    if (snap) {
      ctx.putImageData(snap, 0, 0);
      // Snapshot pre-stroke for undo.
      undoStack.current.push(snap);
      if (undoStack.current.length > MAX_UNDO) undoStack.current.shift();
      setCanUndo(true);
    } else {
      pushUndo();
    }

    if (tool === "rect") {
      drawRectStroke(ctx, origin, p, STROKE, LINE_WIDTH);
    } else if (tool === "arrow") {
      drawArrow(ctx, origin, p, STROKE, LINE_WIDTH);
    } else if (tool === "mosaic") {
      applyMosaic(ctx, origin.x, origin.y, p.x - origin.x, p.y - origin.y, MOSAIC_BLOCK);
    }

    dragOrigin.current = null;
    snapshotBeforeDrag.current = null;
  };

  /** Interrupted drag (OS gesture, capture loss) — restore preview snapshot. */
  const onPointerCancel = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    if (!dragOrigin.current || tool === "text") return;
    restoreSnapshot(snapshotBeforeDrag.current);
    clearDrag(e);
  };

  const commitText = useCallback(() => {
    const draft = textDraftRef.current;
    const anchor = textAnchor.current;
    textDraftRef.current = null;
    textAnchor.current = null;
    setTextDraft(null);
    if (!draft || !anchor) return;
    const value = draft.value.trim();
    if (!value) return;

    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;

    pushUndo();
    ctx.save();
    ctx.font = FONT;
    ctx.fillStyle = STROKE;
    ctx.textBaseline = "top";
    ctx.strokeStyle = "rgba(0,0,0,0.55)";
    ctx.lineWidth = 3;
    ctx.strokeText(value, anchor.x, anchor.y);
    ctx.fillText(value, anchor.x, anchor.y);
    ctx.restore();
  }, [pushUndo]);

  const cancelText = useCallback(() => {
    updateTextDraft(null);
    textAnchor.current = null;
  }, [updateTextDraft]);

  const exportTempPng = useCallback(async (): Promise<string> => {
    const canvas = canvasRef.current;
    if (!canvas) throw new Error("画布未就绪");

    const blob = await new Promise<Blob>((resolve, reject) => {
      canvas.toBlob(
        (b) => (b ? resolve(b) : reject(new Error("导出 PNG 失败"))),
        "image/png",
      );
    });
    const buf = new Uint8Array(await blob.arrayBuffer());
    // Tauri serde: pass as number[] for reliable Vec<u8>.
    const path = await invoke<string>("write_temp_png", {
      bytes: Array.from(buf),
    });
    return path;
  }, []);

  const onCopy = async () => {
    if (!ready || busy) return;
    commitText();
    setBusy(true);
    setStatus(null);
    try {
      const path = await exportTempPng();
      await invoke("copy_image_file_to_clipboard", { path });
      setStatus("已复制到剪贴板");
      setTimeout(() => {
        void invoke("finish_screenshot").catch(console.error);
      }, 280);
    } catch (e) {
      setStatus(errMsg(e) || "复制失败");
      setBusy(false);
    }
  };

  const onSave = async () => {
    if (!ready || busy) return;
    commitText();
    setBusy(true);
    setStatus(null);
    try {
      const path = await exportTempPng();
      const dest = await invoke<string>("save_screenshot", {
        tempPath: path,
        destDir: null,
      });
      setStatus(`已保存：${dest}`);
      setTimeout(() => {
        void invoke("finish_screenshot").catch(console.error);
      }, 480);
    } catch (e) {
      setStatus(errMsg(e) || "保存失败");
      setBusy(false);
    }
  };

  const onTextSubmit = (e: FormEvent) => {
    e.preventDefault();
    commitText();
  };

  return (
    <div className="annotate" onPointerDown={(e) => e.stopPropagation()}>
      <div className="annotate__toolbar" role="toolbar" aria-label="标注工具">
        {TOOLS.map((t) => (
          <button
            key={t.id}
            type="button"
            className={tool === t.id ? "annotate__tool--active" : undefined}
            disabled={busy}
            onClick={() => {
              if (textDraft) commitText();
              setTool(t.id);
            }}
          >
            {t.label}
          </button>
        ))}
        <button type="button" disabled={busy || !canUndo} onClick={onUndo}>
          撤销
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
        <button type="button" className="shot-toolbar__close" onClick={onClose}>
          关闭
        </button>
      </div>

      <div className="annotate__stage">
        {/*
          Wrap canvas + floating text input so absolute left/top are relative
          to the canvas display box (stage flex-centers the wrap; coords from
          canvas.getBoundingClientRect would otherwise mismatch stage origin).
        */}
        <div className="annotate__canvas-wrap">
          <canvas
            ref={canvasRef}
            className="annotate__canvas"
            onPointerDown={onPointerDown}
            onPointerMove={onPointerMove}
            onPointerUp={onPointerUp}
            onPointerCancel={onPointerCancel}
          />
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
                onChange={(e) => {
                  const value = e.target.value;
                  setTextDraft((d) => {
                    if (!d) return d;
                    const next = { ...d, value };
                    textDraftRef.current = next;
                    return next;
                  });
                }}
                onKeyDown={(e) => {
                  if (e.key === "Escape") {
                    e.preventDefault();
                    e.stopPropagation();
                    cancelText();
                  }
                }}
                onBlur={() => {
                  // Commit on blur if non-empty; otherwise cancel.
                  if (textDraft.value.trim()) commitText();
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
