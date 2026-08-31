import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type ClipKind = "text" | "image" | "file";

export interface ClipItem {
  id: string;
  kind: ClipKind;
  text?: string | null;
  image_path?: string | null;
  file_paths?: string[] | null;
  created_at: number;
  favorite: boolean;
  content_hash?: string;
}

export interface PasteResult {
  mode: "pasted" | "copied_only" | string;
  message: string;
}

export type ClipFilter = "all" | "text" | "image" | "file" | "favorite";

export interface ClipboardPanelProps {
  onBack: () => void;
}

const FILTERS: { id: ClipFilter; label: string }[] = [
  { id: "all", label: "全部" },
  { id: "text", label: "文本" },
  { id: "image", label: "图片" },
  { id: "file", label: "文件" },
  { id: "favorite", label: "收藏" },
];

const FILTER_STORAGE_KEY = "onepoint.clipboard.filter";

function isClipFilter(value: string): value is ClipFilter {
  return FILTERS.some((f) => f.id === value);
}

function loadClipFilter(): ClipFilter {
  try {
    const stored = localStorage.getItem(FILTER_STORAGE_KEY);
    if (stored && isClipFilter(stored)) return stored;
  } catch {
    /* storage unavailable */
  }
  return "all";
}

function saveClipFilter(filter: ClipFilter) {
  try {
    localStorage.setItem(FILTER_STORAGE_KEY, filter);
  } catch {
    /* ignore quota / private mode */
  }
}

function errMsg(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}

/** Accept seconds or milliseconds epoch. */
function formatTime(epoch: number): string {
  if (!epoch || !Number.isFinite(epoch)) return "";
  const ms = epoch > 1e12 ? epoch : epoch * 1000;
  const d = new Date(ms);
  if (Number.isNaN(d.getTime())) return "";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function basen(path: string): string {
  const norm = path.replace(/\\/g, "/");
  const i = norm.lastIndexOf("/");
  return i >= 0 ? norm.slice(i + 1) : path;
}

function previewText(item: ClipItem): string {
  if (item.kind === "image") {
    if (item.image_path) return basen(item.image_path);
    return "图片";
  }
  if (item.kind === "file") {
    const paths = item.file_paths ?? [];
    if (paths.length === 0) {
      const t = item.text?.trim();
      return t ? basen(t) : "文件";
    }
    if (paths.length === 1) return basen(paths[0]);
    return `${basen(paths[0])} 等 ${paths.length} 个`;
  }
  const t = item.text?.replace(/\s+/g, " ").trim() ?? "";
  if (!t) return "（空文本）";
  return t.length > 120 ? `${t.slice(0, 120)}…` : t;
}

function kindLabel(kind: ClipKind): string {
  switch (kind) {
    case "text":
      return "文本";
    case "image":
      return "图片";
    case "file":
      return "文件";
    default:
      return String(kind || "未知");
  }
}

export type TransformMode = "trim" | "json" | "upper" | "lower" | "timestamp";

const TRANSFORMS: { id: TransformMode; label: string }[] = [
  { id: "trim", label: "去空白" },
  { id: "json", label: "JSON 格式化" },
  { id: "upper", label: "大写" },
  { id: "lower", label: "小写" },
  { id: "timestamp", label: "时间戳→日期" },
];

function transformText(text: string, mode: TransformMode): string {
  switch (mode) {
    case "trim":
      return text.replace(/\s+/g, " ").trim();
    case "json":
      return JSON.stringify(JSON.parse(text), null, 2);
    case "upper":
      return text.toUpperCase();
    case "lower":
      return text.toLowerCase();
    case "timestamp": {
      const t = text.trim();
      if (!/^\d{10}(\d{3})?$/.test(t)) {
        throw new Error("仅支持 10 位（秒）或 13 位（毫秒）时间戳");
      }
      const ms = t.length === 10 ? Number(t) * 1000 : Number(t);
      const d = new Date(ms);
      if (Number.isNaN(d.getTime())) throw new Error("时间戳无效");
      const pad = (n: number) => String(n).padStart(2, "0");
      return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
    }
  }
}

function thumbSrc(item: ClipItem): string | null {
  if (item.kind === "image" && item.image_path) {
    try {
      return convertFileSrc(item.image_path);
    } catch {
      return null;
    }
  }
  return null;
}

export function ClipboardPanel({ onBack }: ClipboardPanelProps) {
  const [filter, setFilter] = useState<ClipFilter>(loadClipFilter);
  const [query, setQuery] = useState("");
  const [items, setItems] = useState<ClipItem[]>([]);
  const [paused, setPaused] = useState(false);
  const [loading, setLoading] = useState(true);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [selectedIdx, setSelectedIdx] = useState(0);
  const [lightbox, setLightbox] = useState<ClipItem | null>(null);
  const [transformId, setTransformId] = useState<string | null>(null);
  const panelRef = useRef<HTMLElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const itemsRef = useRef(items);
  const selectedIdxRef = useRef(selectedIdx);
  itemsRef.current = items;
  selectedIdxRef.current = selectedIdx;
  const debounceRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const statusTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const filterRef = useRef(filter);
  const queryRef = useRef(query);
  filterRef.current = filter;
  queryRef.current = query;

  const flashStatus = useCallback((msg: string) => {
    setStatus(msg);
    if (statusTimer.current) clearTimeout(statusTimer.current);
    statusTimer.current = setTimeout(() => setStatus(null), 2200);
  }, []);

  const refresh = useCallback(async (f?: ClipFilter, q?: string) => {
    const filterArg = f ?? filterRef.current;
    const queryArg = q ?? queryRef.current;
    try {
      const list = await invoke<ClipItem[]>("list_clips", {
        filter: filterArg,
        query: queryArg,
      });
      setItems(Array.isArray(list) ? list : []);
      setError(null);
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setLoading(false);
    }
  }, []);

  const loadPaused = useCallback(async () => {
    try {
      const p = await invoke<boolean>("is_clip_paused");
      setPaused(p);
    } catch {
      // ignore
    }
  }, []);

  useEffect(() => {
    void refresh();
    void loadPaused();
    return () => {
      if (statusTimer.current) clearTimeout(statusTimer.current);
    };
  }, [refresh, loadPaused]);

  useEffect(() => {
    if (debounceRef.current) clearTimeout(debounceRef.current);
    debounceRef.current = setTimeout(() => {
      void refresh(filter, query);
    }, 120);
    return () => {
      if (debounceRef.current) clearTimeout(debounceRef.current);
    };
  }, [filter, query, refresh]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    listen("clipboard-updated", () => {
      void refresh();
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, [refresh]);

  useEffect(() => {
    panelRef.current?.focus();
  }, []);

  useEffect(() => {
    saveClipFilter(filter);
  }, [filter]);

  useEffect(() => {
    setSelectedIdx(0);
  }, [filter, query]);

  useEffect(() => {
    setSelectedIdx((i) => Math.min(i, Math.max(0, items.length - 1)));
  }, [items.length]);

  useEffect(() => {
    const el = listRef.current?.children[selectedIdx];
    if (el instanceof HTMLElement) {
      el.scrollIntoView({ block: "nearest" });
    }
  }, [selectedIdx]);

  const onPaste = useCallback(
    async (id: string) => {
      setBusyId(id);
      setError(null);
      try {
        const result = await invoke<PasteResult>("paste_clip", { id });
        flashStatus(result.message || "已处理");
      } catch (e) {
        setError(errMsg(e));
      } finally {
        setBusyId(null);
      }
    },
    [flashStatus],
  );

  const onFavorite = useCallback(
    async (e: React.MouseEvent, id: string) => {
      e.stopPropagation();
      try {
        await invoke<boolean>("toggle_favorite", { id });
        await refresh();
      } catch (err) {
        setError(errMsg(err));
      }
    },
    [refresh],
  );

  const onDelete = useCallback(
    async (e: React.MouseEvent, id: string) => {
      e.stopPropagation();
      try {
        await invoke("delete_clip", { id });
        await refresh();
      } catch (err) {
        setError(errMsg(err));
      }
    },
    [refresh],
  );

  const onClear = useCallback(async () => {
    try {
      await invoke("clear_clips", { keepFavorites: true });
      await refresh();
      flashStatus("已清空（保留收藏）");
    } catch (err) {
      setError(errMsg(err));
    }
  }, [refresh, flashStatus]);

  const onTogglePause = useCallback(async () => {
    const next = !paused;
    try {
      await invoke("set_clip_paused", { paused: next });
      setPaused(next);
      flashStatus(next ? "已暂停记录" : "已恢复记录");
    } catch (err) {
      setError(errMsg(err));
    }
  }, [paused, flashStatus]);

  const onCopyFiles = useCallback(
    async (e: React.MouseEvent, id: string) => {
      e.stopPropagation();
      setError(null);
      try {
        await invoke("copy_clip_files", { id });
        flashStatus("已复制文件");
      } catch (err) {
        setError(errMsg(err));
      }
    },
    [flashStatus],
  );

  const onReveal = useCallback(async (e: React.MouseEvent, item: ClipItem) => {
    e.stopPropagation();
    setError(null);
    const path =
      item.kind === "image"
        ? item.image_path
        : (item.file_paths?.[0] ?? item.text?.trim()) || null;
    if (!path) {
      setError("没有可定位的路径");
      return;
    }
    try {
      await invoke("reveal_in_explorer", { path });
    } catch (err) {
      setError(errMsg(err));
    }
  }, []);

  const onTransform = useCallback(
    async (e: React.MouseEvent, item: ClipItem, mode: TransformMode) => {
      e.stopPropagation();
      setError(null);
      try {
        const out = transformText(item.text ?? "", mode);
        if (!out) {
          setError("变换结果为空");
          return;
        }
        await invoke("copy_text_to_clipboard", { text: out });
        flashStatus("已复制变换结果");
      } catch (err) {
        setError(errMsg(err));
      }
    },
    [flashStatus],
  );

  // Capture-phase so ↑↓ / Enter / 1–9 still work when WebView focused a
  // chrome button (返回, filter chips) or the search box.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.isComposing || e.key === "Process") return;

      if (lightbox) {
        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          setLightbox(null);
        }
        return;
      }

      const target = e.target as HTMLElement | null;
      const tag = target?.tagName ?? "";
      const inField = tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT";

      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        if (inField && queryRef.current) {
          setQuery("");
          return;
        }
        onBack();
        return;
      }
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        e.stopPropagation();
        const delta = e.key === "ArrowDown" ? 1 : -1;
        setSelectedIdx((i) => {
          const n = itemsRef.current.length;
          if (n === 0) return 0;
          return Math.min(n - 1, Math.max(0, i + delta));
        });
        return;
      }
      if (e.key === "Enter") {
        if (target?.closest(".clipboard-item__btns, .clipboard-transforms, .clipboard-thumb-hit")) {
          return;
        }
        const item = itemsRef.current[selectedIdxRef.current];
        if (item) {
          e.preventDefault();
          e.stopPropagation();
          void onPaste(item.id);
        }
        return;
      }
      if (e.ctrlKey || e.altKey || e.metaKey) return;
      if (e.key >= "1" && e.key <= "9") {
        // Let the search box type digits; 1–9 quick-paste otherwise.
        if (inField) return;
        const item = itemsRef.current[Number(e.key) - 1];
        if (item) {
          e.preventDefault();
          e.stopPropagation();
          void onPaste(item.id);
        }
        return;
      }
      if (!inField && e.key.length === 1) {
        e.preventDefault();
        inputRef.current?.focus();
        setQuery((q) => q + e.key);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onBack, onPaste, lightbox]);

  const emptyHint = useMemo(() => {
    if (loading) return "加载中…";
    if (query.trim()) return "无匹配项";
    if (filter !== "all") return "该分类暂无记录";
    return "暂无剪贴历史 — 复制文本或图片后会出现在这里";
  }, [loading, query, filter]);

  return (
    <section className="clipboard-panel" ref={panelRef} tabIndex={-1}>
      <header className="clipboard-panel__header">
        <h2 className="clipboard-panel__title">剪贴历史</h2>
        <button type="button" className="clipboard-back" onClick={onBack}>
          返回
        </button>
      </header>

      <div className="clipboard-panel__toolbar">
        <div className="clipboard-chips" role="tablist" aria-label="筛选">
          {FILTERS.map((f) => (
            <button
              key={f.id}
              type="button"
              role="tab"
              aria-selected={filter === f.id}
              className={`clipboard-chip${filter === f.id ? " is-active" : ""}`}
              onClick={() => setFilter(f.id)}
            >
              {f.label}
            </button>
          ))}
        </div>
        <div className="clipboard-panel__actions">
          <label className="clipboard-pause">
            <input
              type="checkbox"
              checked={paused}
              onChange={() => void onTogglePause()}
            />
            暂停记录
          </label>
          <button type="button" className="clipboard-clear" onClick={() => void onClear()}>
            清空
          </button>
        </div>
      </div>

      <div className="clipboard-search-bar">
        <input
          ref={inputRef}
          className="clipboard-search-input"
          type="search"
          placeholder="搜索文本…"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          aria-label="搜索剪贴"
        />
      </div>

      {error ? (
        <p className="clipboard-status clipboard-status--error" role="alert">
          {error}
        </p>
      ) : null}
      {status ? (
        <p className="clipboard-status clipboard-status--ok" role="status">
          {status}
        </p>
      ) : null}

      {items.length === 0 ? (
        <div className="clipboard-empty">
          <p className="clipboard-empty__title">{emptyHint}</p>
          {!loading && filter === "all" && !query.trim() ? (
            <p className="clipboard-empty__hint">支持文本、图片与文件路径</p>
          ) : null}
        </div>
      ) : (
        <ul className="clipboard-list" ref={listRef}>
          {items.map((item, idx) => {
            const thumb = thumbSrc(item);
            return (
              <li
                key={item.id}
                className={`clipboard-item-wrap${selectedIdx === idx ? " is-selected" : ""}`}
                onMouseEnter={() => setSelectedIdx(idx)}
              >
                <div className="clipboard-item-main">
                  {thumb ? (
                    <button
                      type="button"
                      className="clipboard-thumb-hit"
                      title="点击查看大图"
                      onClick={(e) => {
                        e.preventDefault();
                        e.stopPropagation();
                        setLightbox(item);
                      }}
                    >
                      <img
                        className="clipboard-item__thumb"
                        src={thumb}
                        alt=""
                        loading="lazy"
                        draggable={false}
                        onContextMenu={(e) => e.preventDefault()}
                        onError={(e) => {
                          (e.target as HTMLImageElement).style.display = "none";
                        }}
                      />
                    </button>
                  ) : null}
                  <button
                    type="button"
                    className="clipboard-item"
                    disabled={busyId === item.id}
                    onClick={() => void onPaste(item.id)}
                    title="点击贴回前台应用（失败则仅复制）"
                  >
                    {thumb ? null : (
                      <span
                        className={`clipboard-item__icon clipboard-item__icon--${item.kind}`}
                        aria-hidden
                      >
                        {item.kind === "image" ? "🖼" : item.kind === "file" ? "📄" : "Aa"}
                      </span>
                    )}
                    <span className="clipboard-item__body">
                      <span className="clipboard-item__meta">
                        {idx < 9 ? (
                          <span className="clipboard-item__num" aria-hidden>
                            {idx + 1}
                          </span>
                        ) : null}
                        <span className={`clipboard-item__kind clipboard-item__kind--${item.kind}`}>
                          {kindLabel(item.kind)}
                        </span>
                        <span className="clipboard-item__time">{formatTime(item.created_at)}</span>
                        {busyId === item.id ? (
                          <span className="clipboard-item__busy">处理中…</span>
                        ) : null}
                      </span>
                      <span className="clipboard-item__preview">{previewText(item)}</span>
                    </span>
                  </button>
                  <div className="clipboard-item__btns">
                    {item.kind === "text" ? (
                      <button
                        type="button"
                        className={`clipboard-act${transformId === item.id ? " is-on" : ""}`}
                        title="文本变换"
                        aria-label="文本变换"
                        onClick={(e) => {
                          e.stopPropagation();
                          setTransformId(transformId === item.id ? null : item.id);
                        }}
                      >
                        Tx
                      </button>
                    ) : (
                      <>
                        <button
                          type="button"
                          className="clipboard-act"
                          title="复制文件到剪贴板"
                          aria-label="复制文件到剪贴板"
                          onClick={(e) => void onCopyFiles(e, item.id)}
                        >
                          ⧉
                        </button>
                        <button
                          type="button"
                          className="clipboard-act"
                          title="在资源管理器中显示"
                          aria-label="在资源管理器中显示"
                          onClick={(e) => void onReveal(e, item)}
                        >
                          📁
                        </button>
                      </>
                    )}
                    <button
                      type="button"
                      className={`clipboard-fav${item.favorite ? " is-on" : ""}`}
                      title={item.favorite ? "取消收藏" : "收藏"}
                      aria-label={item.favorite ? "取消收藏" : "收藏"}
                      onClick={(e) => void onFavorite(e, item.id)}
                    >
                      {item.favorite ? "★" : "☆"}
                    </button>
                    <button
                      type="button"
                      className="clipboard-del"
                      title="删除"
                      aria-label="删除"
                      onClick={(e) => void onDelete(e, item.id)}
                    >
                      ×
                    </button>
                  </div>
                </div>
                {transformId === item.id && item.kind === "text" ? (
                  <div
                    className="clipboard-transforms"
                    onClick={(e) => e.stopPropagation()}
                  >
                    {TRANSFORMS.map((t) => (
                      <button
                        key={t.id}
                        type="button"
                        className="clipboard-transforms__btn"
                        onClick={(e) => void onTransform(e, item, t.id)}
                      >
                        {t.label}
                      </button>
                    ))}
                  </div>
                ) : null}
              </li>
            );
          })}
        </ul>
      )}

      {lightbox?.image_path && thumbSrc(lightbox) ? (
        <div
          className="clipboard-lightbox"
          role="dialog"
          aria-label="图片预览"
          onClick={() => setLightbox(null)}
        >
          <img
            src={thumbSrc(lightbox) ?? ""}
            alt="剪贴图片预览"
            draggable={false}
            onContextMenu={(e) => e.preventDefault()}
            onClick={(e) => e.stopPropagation()}
          />
          <p className="clipboard-lightbox__hint">Esc 或点击空白处关闭</p>
        </div>
      ) : null}

      <p className="clipboard-hint">
        共 {items.length} 条 · ↑↓ 选择 · Enter 贴回 · 1–9 快速贴回 · Esc 返回
      </p>
    </section>
  );
}

export default ClipboardPanel;
