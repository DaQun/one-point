import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import { invoke } from "@tauri-apps/api/core";
import { loadAppIconSrc } from "../lib/appIcons";

export interface AppEntry {
  name: string;
  path: string;
  keywords: string;
}

export interface AppSearchProps {
  /** Called when user wants to leave search (Esc / back). PanelPage also handles Esc. */
  onBack: () => void;
  /** Surface launch / search errors to the panel. */
  onError?: (message: string) => void;
}

export function AppSearch({ onBack, onError }: AppSearchProps) {
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<AppEntry[]>([]);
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
        const list = await invoke<AppEntry[]>("search_apps", { query: q });
        setResults(list);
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

  // Browse list from memory/disk; after index refresh, re-search with current query.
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
    for (const app of results) {
      void loadAppIconSrc(app.path).then((src) => {
        if (cancelled || !src) return;
        setIconSrc((prev) => (prev[app.path] ? prev : { ...prev, [app.path]: src }));
      });
    }
    return () => {
      cancelled = true;
    };
  }, [results]);

  const launch = useCallback(
    async (entry: AppEntry) => {
      try {
        await invoke("launch_app_path", { path: entry.path, name: entry.name });
        // Hide panel after successful launch (same as key binding flow expectation).
        await invoke("hide_panel").catch(() => undefined);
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
      if (target) void launch(target);
    }
  };

  return (
    <div className="app-search-shell" data-mode="search">
      <div className="app-search-bar">
        <input
          ref={inputRef}
          type="search"
          className="app-search-input"
          placeholder="搜索应用…"
          autoFocus
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={onKeyDown}
          aria-label="应用搜索"
          aria-controls="app-search-results"
          aria-autocomplete="list"
        />
        <button type="button" className="app-search-back" onClick={onBack}>
          返回网格
        </button>
      </div>

      {status ? (
        <p className="panel-status panel-status--error" role="alert">
          {status}
        </p>
      ) : null}

      {loading && results.length === 0 ? (
        <p className="app-search-hint">正在索引开始菜单…</p>
      ) : results.length === 0 ? (
        <p className="app-search-hint">无匹配应用</p>
      ) : (
        <ul id="app-search-results" className="app-search-list" role="listbox">
          {results.map((app, i) => (
            <li key={`${app.path}-${app.name}`}>
              <button
                type="button"
                role="option"
                aria-selected={i === highlight}
                className={
                  i === highlight ? "app-search-item app-search-item--active" : "app-search-item"
                }
                onMouseEnter={() => setHighlight(i)}
                onClick={() => void launch(app)}
              >
                <span className="app-search-item-icon" aria-hidden>
                  {iconSrc[app.path] ? (
                    <img src={iconSrc[app.path]} alt="" />
                  ) : (
                    <span className="app-search-item-icon-fallback">
                      {(app.name[0] || "?").toUpperCase()}
                    </span>
                  )}
                </span>
                <span className="app-search-item-text">
                  <span className="app-search-item-name">{app.name}</span>
                  <span className="app-search-item-path" title={app.path}>
                    {app.path}
                  </span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}

      <p className="app-search-hint">↑↓ 选择 · Enter 启动 · Esc 返回网格</p>
    </div>
  );
}

export default AppSearch;
