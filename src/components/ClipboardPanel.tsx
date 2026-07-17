import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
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
  const [filter, setFilter] = useState<ClipFilter>("all");
  const [query, setQuery] = useState("");
  const [items, setItems] = useState<ClipItem[]>([]);
  const [paused, setPaused] = useState(false);
  const [loading, setLoading] = useState(true);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);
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
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onBack();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onBack]);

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

  const emptyHint = useMemo(() => {
    if (loading) return "加载中…";
    if (query.trim()) return "无匹配项";
    if (filter !== "all") return "该分类暂无记录";
    return "暂无剪贴历史 — 复制文本或图片后会出现在这里";
  }, [loading, query, filter]);

  const onSearchKeyDown = (e: ReactKeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      if (query) setQuery("");
      else onBack();
    }
  };

  return (
    <section className="clipboard-panel">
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
          onKeyDown={onSearchKeyDown}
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
        <ul className="clipboard-list">
          {items.map((item) => {
            const thumb = thumbSrc(item);
            return (
              <li key={item.id} className="clipboard-item-wrap">
                <button
                  type="button"
                  className="clipboard-item"
                  disabled={busyId === item.id}
                  onClick={() => void onPaste(item.id)}
                  title="点击贴回前台应用（失败则仅复制）"
                >
                  {thumb ? (
                    <img
                      className="clipboard-item__thumb"
                      src={thumb}
                      alt=""
                      loading="lazy"
                      draggable={false}
                      // Hide WebView native menu (Copy image / Copy image address → asset.localhost)
                      onContextMenu={(e) => e.preventDefault()}
                      onError={(e) => {
                        (e.target as HTMLImageElement).style.display = "none";
                      }}
                    />
                  ) : (
                    <span
                      className={`clipboard-item__icon clipboard-item__icon--${item.kind}`}
                      aria-hidden
                    >
                      {item.kind === "image" ? "🖼" : item.kind === "file" ? "📄" : "Aa"}
                    </span>
                  )}
                  <span className="clipboard-item__body">
                    <span className="clipboard-item__meta">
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
              </li>
            );
          })}
        </ul>
      )}

      <p className="clipboard-hint">
        共 {items.length} 条 · 点击条目贴回 · 星标收藏 · Esc 返回
      </p>
    </section>
  );
}

export default ClipboardPanel;
