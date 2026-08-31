import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import { invoke } from "@tauri-apps/api/core";
import { actionGlyph } from "../lib/actions";
import { loadAppIconSrc } from "../lib/appIcons";
import type { ActionId, BindingType } from "../lib/types";

export interface AppEntry {
  name: string;
  path: string;
  keywords: string;
}

export type SearchKind = "app" | "binding" | "favorite" | "recent" | "action" | "clip";

export interface SearchHit {
  kind: SearchKind;
  title: string;
  subtitle: string;
  score?: number;
  path?: string | null;
  key?: string | null;
  action?: ActionId | null;
  clip_id?: string | null;
  url?: string | null;
  binding_type?: BindingType | null;
}

export interface AppSearchProps {
  /** Called when user wants to leave search (Esc / back). PanelPage also handles Esc. */
  onBack: () => void;
  /** Surface launch / search errors to the panel. */
  onError?: (message: string) => void;
}

const KIND_LABEL: Record<SearchKind, string> = {
  app: "应用",
  binding: "键位",
  favorite: "收藏",
  recent: "最近",
  action: "操作",
  clip: "剪贴",
};

function hitKey(hit: SearchHit, index: number): string {
  return [
    hit.kind,
    hit.clip_id ?? "",
    hit.key ?? "",
    hit.action ?? "",
    hit.path ?? "",
    hit.url ?? "",
    String(index),
  ].join("|");
}

function iconPathForHit(hit: SearchHit): string | null {
  const path = hit.path?.trim();
  if (!path) return null;
  if (hit.kind === "clip") return null;
  if (hit.binding_type === "url" || hit.binding_type === "action") return null;
  return path;
}

function fallbackGlyph(hit: SearchHit): string {
  if (hit.kind === "clip") return "Aa";
  if (hit.action) return actionGlyph(hit.action);
  if (hit.binding_type === "folder") return "📁";
  if (hit.binding_type === "url") return "🔗";
  const ch = hit.title.trim().charAt(0);
  return ch ? ch.toUpperCase() : "?";
}

export function AppSearch({ onBack, onError }: AppSearchProps) {
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<SearchHit[]>([]);
  const [highlight, setHighlight] = useState(0);
  const [loading, setLoading] = useState(true);
  const [status, setStatus] = useState<string | null>(null);
  const [iconSrc, setIconSrc] = useState<Record<string, string>>({});
  const inputRef = useRef<HTMLInputElement>(null);
  const debounceRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const queryRef = useRef(query);
  queryRef.current = query;

  const runSearch = useCallback(
    async (q: string) => {
      try {
        const list = await invoke<SearchHit[]>("unified_search", { query: q, limit: 24 });
        setResults(Array.isArray(list) ? list : []);
        setHighlight(0);
        setStatus(null);
      } catch (e) {
        const msg = e instanceof Error ? e.message : String(e);
        setStatus(msg);
        onError?.(msg);
      } finally {
        setLoading(false);
      }
    },
    [onError],
  );

  useEffect(() => {
    void runSearch("");
    void invoke<number>("refresh_app_index")
      .then(() => runSearch(queryRef.current))
      .catch(() => undefined);
  }, [runSearch]);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  useEffect(() => {
    if (debounceRef.current) clearTimeout(debounceRef.current);
    debounceRef.current = setTimeout(() => {
      void runSearch(query);
    }, 120);
    return () => {
      if (debounceRef.current) clearTimeout(debounceRef.current);
    };
  }, [query, runSearch]);

  useEffect(() => {
    let cancelled = false;
    for (const hit of results) {
      const path = iconPathForHit(hit);
      if (!path) continue;
      void loadAppIconSrc(path).then((src) => {
        if (cancelled || !src) return;
        setIconSrc((prev) => (prev[path] ? prev : { ...prev, [path]: src }));
      });
    }
    return () => {
      cancelled = true;
    };
  }, [results]);

  const activate = useCallback(
    async (hit: SearchHit) => {
      try {
        if (hit.kind === "clip" && hit.clip_id) {
          await invoke("paste_clip", { id: hit.clip_id });
          return;
        }
        await invoke("execute_search_hit", { hit });
      } catch (e) {
        const msg = e instanceof Error ? e.message : String(e);
        setStatus(msg);
        onError?.(msg);
      }
    },
    [onError],
  );

  const onKeyDown = (e: ReactKeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onBack();
      return;
    }
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setHighlight((h) => Math.min(h + 1, Math.max(results.length - 1, 0)));
      return;
    }
    if (e.key === "ArrowUp") {
      e.preventDefault();
      setHighlight((h) => Math.max(h - 1, 0));
      return;
    }
    if (e.key === "Enter") {
      e.preventDefault();
      const target = results[highlight] ?? results[0];
      if (target) void activate(target);
    }
  };

  const emptyHint = query.trim()
    ? "没有找到匹配项"
    : "输入应用名、拼音或键位，或打开键盘网格";
  const listHeading = !query.trim() && results.length > 0 ? "最近与收藏" : null;

  return (
    <div className="app-search-shell" data-mode="search">
      <div className="app-search-bar">
        <label className="app-search-hero">
          <span className="app-search-hero-icon" aria-hidden>
            ⌕
          </span>
          <input
            ref={inputRef}
            type="search"
            className="app-search-input"
            placeholder="搜索应用、键位、剪贴…"
            autoFocus
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={onKeyDown}
            aria-label="统一搜索"
            aria-controls="app-search-results"
            aria-autocomplete="list"
          />
        </label>
        <button type="button" className="app-search-back" onClick={onBack}>
          返回网格
        </button>
      </div>

      {status ? (
        <p className="panel-status panel-status--error" role="alert">
          {status}
        </p>
      ) : null}

      {listHeading ? <p className="app-search-heading">{listHeading}</p> : null}

      {loading && results.length === 0 ? (
        <p className="app-search-hint">正在建立索引…</p>
      ) : results.length === 0 ? (
        <div className="app-search-empty">
          <p className="app-search-empty__title">{emptyHint}</p>
          {!query.trim() ? (
            <p className="app-search-empty__sub">启动过的应用会出现在这里</p>
          ) : null}
        </div>
      ) : (
        <ul id="app-search-results" className="app-search-list" role="listbox">
          {results.map((hit, i) => {
            const path = iconPathForHit(hit);
            const icon = path ? iconSrc[path] : null;
            return (
              <li key={hitKey(hit, i)}>
                <button
                  type="button"
                  role="option"
                  aria-selected={i === highlight}
                  className={
                    i === highlight ? "app-search-item app-search-item--active" : "app-search-item"
                  }
                  onMouseEnter={() => setHighlight(i)}
                  onClick={() => void activate(hit)}
                >
                  <span className="app-search-item-icon" aria-hidden>
                    {icon ? (
                      <img src={icon} alt="" />
                    ) : (
                      <span className="app-search-item-icon-fallback">{fallbackGlyph(hit)}</span>
                    )}
                  </span>
                  <span className="app-search-item-text">
                    <span className="app-search-item-name">{hit.title}</span>
                    <span className="app-search-item-path" title={hit.subtitle}>
                      {hit.subtitle}
                    </span>
                  </span>
                  <span className={`app-search-item-kind app-search-item-kind--${hit.kind}`}>
                    {KIND_LABEL[hit.kind]}
                    {hit.kind === "binding" && hit.key ? ` ${hit.key}` : ""}
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      )}

      <p className="app-search-hint">↑↓ 选择 · Enter 打开 · Esc 返回网格</p>
    </div>
  );
}

export default AppSearch;
