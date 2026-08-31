import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ACTION_GROUPS, ACTION_OPTIONS, actionGlyph } from "../lib/actions";
import { loadAppIconSrc } from "../lib/appIcons";
import type { ActionId, RecentLaunch } from "../lib/types";

export interface HomeDockProps {
  onOpenSearch?: () => void;
  onOpenSettings?: () => void;
  onOpenClipboard?: () => void;
  onOpenScreenshot?: () => void;
  onPlaceholder?: (name: string) => void;
  onError?: (message: string) => void;
}

const QUICK_ACTIONS: ActionId[] = [
  "screenshot",
  "clipboard",
  "draft",
  "settings_network",
  "settings_bluetooth",
  "task_manager",
];

const QUICK_SUBTITLE: Partial<Record<ActionId, string>> = {
  screenshot: "区域截图",
  clipboard: "剪贴历史",
  draft: "临时草稿",
  settings_network: "网络和 Internet",
  settings_bluetooth: "蓝牙设备",
  task_manager: "Ctrl + Shift + Esc",
  explorer: "文件管理",
  calculator: "快速计算",
  notepad: "文本记录",
};

function formatRecentTime(ms: number): string {
  const diff = Math.max(0, Date.now() - ms);
  const minute = 60 * 1000;
  const hour = 60 * minute;
  const day = 24 * hour;

  if (diff < minute) return "刚刚";
  if (diff < hour) return `${Math.floor(diff / minute)} 分钟前`;
  if (diff < day) return `${Math.floor(diff / hour)} 小时前`;
  return `${Math.floor(diff / day)} 天前`;
}

function iconPathForItem(item: RecentLaunch): string | null {
  const path = item.path?.trim();
  if (!path) return null;
  if (item.kind === "app") return path;
  if (item.kind === "binding" && (item.binding_type === "app" || item.binding_type === "folder")) {
    return path;
  }
  return null;
}

function fallbackGlyph(item: RecentLaunch): string {
  if (item.kind === "binding") {
    switch (item.binding_type) {
      case "folder":
        return "📁";
      case "url":
        return "🔗";
      case "action":
        return actionGlyph(item.action);
      case "app":
      default:
        return item.title.trim().charAt(0).toUpperCase() || "A";
    }
  }
  return item.title.trim().charAt(0).toUpperCase() || "A";
}

function launchKey(item: RecentLaunch): string {
  return [
    item.kind,
    item.key ?? "",
    item.path ?? "",
    item.binding_type ?? "",
    item.action ?? "",
  ].join("|");
}

function iconMarkup(iconSrc: string | null, glyph: string) {
  return iconSrc ? <img src={iconSrc} alt="" draggable={false} /> : glyph;
}

export function HomeDock({
  onOpenSearch,
  onOpenSettings,
  onOpenClipboard,
  onOpenScreenshot,
  onError,
}: HomeDockProps) {
  const [recent, setRecent] = useState<RecentLaunch[]>([]);
  const [favorites, setFavorites] = useState<RecentLaunch[]>([]);
  const [recentLoading, setRecentLoading] = useState(true);
  const [favoritesLoading, setFavoritesLoading] = useState(true);
  const [favoritesOpen, setFavoritesOpen] = useState(false);
  const [quickOpen, setQuickOpen] = useState(false);
  const [iconSrcByPath, setIconSrcByPath] = useState<Record<string, string>>({});

  const groupLabels = useMemo(
    () => new Map(ACTION_GROUPS.map((group) => [group.id, group.label])),
    [],
  );

  const loadRecent = useCallback(async () => {
    try {
      const items = await invoke<RecentLaunch[]>("get_recent_launches", { limit: 5 });
      setRecent(items);
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      onError?.(msg);
    } finally {
      setRecentLoading(false);
    }
  }, [onError]);

  const loadFavorites = useCallback(async () => {
    try {
      const items = await invoke<RecentLaunch[]>("get_favorites", { limit: 12 });
      setFavorites(items);
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      onError?.(msg);
    } finally {
      setFavoritesLoading(false);
    }
  }, [onError]);

  useEffect(() => {
    void loadRecent();
    void loadFavorites();
  }, [loadFavorites, loadRecent]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void listen("recent_launches_changed", () => {
      if (!disposed) void loadRecent();
    }).then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [loadRecent]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void listen("favorites_changed", () => {
      if (!disposed) void loadFavorites();
    }).then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [loadFavorites]);

  useEffect(() => {
    let cancelled = false;
    for (const item of [...recent, ...favorites]) {
      const path = iconPathForItem(item);
      if (!path || iconSrcByPath[path]) continue;
      void loadAppIconSrc(path).then((src) => {
        if (cancelled || !src) return;
        setIconSrcByPath((prev) => (prev[path] ? prev : { ...prev, [path]: src }));
      });
    }
    return () => {
      cancelled = true;
    };
  }, [favorites, iconSrcByPath, recent]);

  useEffect(() => {
    if (!favoritesOpen && !quickOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      setFavoritesOpen(false);
      setQuickOpen(false);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [favoritesOpen, quickOpen]);

  const favoriteKeys = useMemo(() => new Set(favorites.map(launchKey)), [favorites]);
  const favoritePreview = favorites.slice(0, 4);

  const runAction = (action: ActionId) => {
    setQuickOpen(false);
    if (action === "screenshot" && onOpenScreenshot) {
      onOpenScreenshot();
      return;
    }
    if (action === "clipboard" && onOpenClipboard) {
      onOpenClipboard();
      return;
    }
    void invoke("execute_action", { action }).catch((e) => {
      const msg = e instanceof Error ? e.message : String(e);
      onError?.(msg);
    });
  };

  const toggleFavorite = (item: RecentLaunch) => {
    void invoke<boolean>("toggle_home_favorite", { item }).catch((e) => {
      const msg = e instanceof Error ? e.message : String(e);
      onError?.(msg);
    });
  };

  const launchFavorite = (item: RecentLaunch) => {
    void invoke("launch_home_favorite", { item }).catch((e) => {
      const msg = e instanceof Error ? e.message : String(e);
      onError?.(msg);
    });
  };

  const launchRecent = (item: RecentLaunch) => {
    if (item.kind === "binding" && item.key) {
      void invoke("execute_binding", { key: item.key }).catch((e) => {
        const msg = e instanceof Error ? e.message : String(e);
        onError?.(msg);
      });
      return;
    }
    if (item.kind === "app" && item.path) {
      void invoke("launch_app_path", { path: item.path, name: item.title })
        .then(() => invoke("hide_panel").catch(() => undefined))
        .catch((e) => {
          const msg = e instanceof Error ? e.message : String(e);
          onError?.(msg);
        });
    }
  };

  const renderFavorite = (item: RecentLaunch, extraClass = "") => {
    const path = iconPathForItem(item);
    const iconSrc = path ? iconSrcByPath[path] : null;
    const key = launchKey(item);
    return (
      <div
        key={key}
        className={`kf-tile kf-tile--favorite${extraClass ? ` ${extraClass}` : ""}`}
        role="button"
        tabIndex={0}
        onClick={() => launchFavorite(item)}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            launchFavorite(item);
          }
        }}
      >
        <button
          type="button"
          className="kf-tile__fav"
          title="取消收藏"
          aria-label="取消收藏"
          onClick={(e) => {
            e.preventDefault();
            e.stopPropagation();
            toggleFavorite(item);
          }}
        >
          ★
        </button>
        <span className="kf-tile__icon">{iconMarkup(iconSrc, fallbackGlyph(item))}</span>
        <span className="kf-tile__body">
          <span className="kf-tile__title">{item.title}</span>
          <span className="kf-tile__sub">{item.detail || item.key || item.path}</span>
        </span>
      </div>
    );
  };

  const renderQuickAction = (action: ActionId, subtitle?: string) => (
    <button
      key={action}
      type="button"
      className="kf-tile kf-tile--action"
      onClick={() => runAction(action)}
    >
      <span className="kf-tile__icon">{actionGlyph(action)}</span>
      <span className="kf-tile__body">
        <span className="kf-tile__title">{ACTION_OPTIONS.find((item) => item.id === action)?.label ?? action}</span>
        <span className="kf-tile__sub">{subtitle ?? QUICK_SUBTITLE[action] ?? "内置操作"}</span>
      </span>
    </button>
  );

  return (
    <div className="kf-dock">
      <section className="kf-dock__col">
        <header className="kf-dock__head">
          <h3>最近使用</h3>
          <button type="button" className="kf-link" onClick={() => void loadRecent()}>
            刷新
          </button>
        </header>
        <ul className="kf-dock__list">
          {recentLoading ? (
            <li className="kf-dock__empty">正在加载...</li>
          ) : recent.length === 0 ? (
            <li className="kf-dock__empty">启动应用或按键后会显示在这里</li>
          ) : (
            recent.map((item) => {
              const path = iconPathForItem(item);
              const iconSrc = path ? iconSrcByPath[path] : null;
              const key = launchKey(item);
              const isFavorite = favoriteKeys.has(key);
              return (
                <li key={key}>
                  <div
                    className="kf-dock__row kf-dock__row--recent"
                    role="button"
                    tabIndex={0}
                    title={item.detail || item.title}
                    onClick={() => launchRecent(item)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        launchRecent(item);
                      }
                    }}
                  >
                    <span className="kf-dock__icon kf-dock__icon--code">
                      {iconMarkup(iconSrc, fallbackGlyph(item))}
                    </span>
                    <span className="kf-dock__text">
                      <span className="kf-dock__title">{item.title}</span>
                      <span className="kf-dock__meta">
                        {item.key ? `${item.key} · ` : ""}
                        {formatRecentTime(item.launched_at)}
                      </span>
                    </span>
                    <button
                      type="button"
                      className={`kf-dock__fav${isFavorite ? " is-on" : ""}`}
                      title={isFavorite ? "取消收藏" : "收藏到首页"}
                      aria-label={isFavorite ? "取消收藏" : "收藏到首页"}
                      onClick={(e) => {
                        e.preventDefault();
                        e.stopPropagation();
                        toggleFavorite(item);
                      }}
                    >
                      {isFavorite ? "★" : "☆"}
                    </button>
                  </div>
                </li>
              );
            })
          )}
        </ul>
      </section>

      <section className="kf-dock__col">
        <header className="kf-dock__head">
          <h3>收藏夹</h3>
          <button type="button" className="kf-link" onClick={() => setFavoritesOpen(true)}>
            更多 ›
          </button>
        </header>
        <div className="kf-dock__tiles kf-dock__tiles--favorites">
          {favoritesLoading ? (
            <div className="kf-dock__empty kf-dock__empty--tiles">正在加载...</div>
          ) : favorites.length === 0 ? (
            <div className="kf-dock__empty kf-dock__empty--tiles">从最近使用或键位中点星标收藏</div>
          ) : (
            favoritePreview.map((item) => renderFavorite(item))
          )}
        </div>
      </section>

      <section className="kf-dock__col">
        <header className="kf-dock__head">
          <h3>快捷操作</h3>
          <button type="button" className="kf-link" onClick={() => setQuickOpen(true)}>
            更多 ›
          </button>
        </header>
        <div className="kf-dock__tiles kf-dock__tiles--actions">
          {QUICK_ACTIONS.map((action) => renderQuickAction(action))}
        </div>
      </section>

      <footer className="kf-dock__footer">
        <span className="kf-dock__hint">
          按 <kbd>Space</kbd> 搜索应用、键位、剪贴
        </span>
        <div className="kf-dock__footer-actions">
          <button type="button" className="kf-icon-btn" title="搜索" onClick={() => onOpenSearch?.()}>
            ⌕
          </button>
          <button type="button" className="kf-icon-btn" title="设置" onClick={() => onOpenSettings?.()}>
            ⚙
          </button>
        </div>
      </footer>

      {favoritesOpen ? (
        <div className="kf-favorites-modal" role="presentation" onMouseDown={() => setFavoritesOpen(false)}>
          <section
            className="kf-favorites-modal__panel"
            role="dialog"
            aria-modal="true"
            aria-labelledby="favorites-modal-title"
            onMouseDown={(e) => e.stopPropagation()}
          >
            <header className="kf-favorites-modal__head">
              <h3 id="favorites-modal-title">收藏夹</h3>
              <button
                type="button"
                className="kf-favorites-modal__close"
                title="关闭"
                onClick={() => setFavoritesOpen(false)}
              >
                ×
              </button>
            </header>
            <div className="kf-favorites-modal__grid">
              {favorites.length === 0 ? (
                <p className="kf-dock__empty">从最近使用或键位中点星标收藏</p>
              ) : (
                favorites.map((item) => renderFavorite(item, "kf-favorites-modal__item"))
              )}
            </div>
          </section>
        </div>
      ) : null}

      {quickOpen ? (
        <div className="kf-favorites-modal" role="presentation" onMouseDown={() => setQuickOpen(false)}>
          <section
            className="kf-favorites-modal__panel"
            role="dialog"
            aria-modal="true"
            aria-labelledby="quick-actions-modal-title"
            onMouseDown={(e) => e.stopPropagation()}
          >
            <header className="kf-favorites-modal__head">
              <h3 id="quick-actions-modal-title">快捷操作</h3>
              <button
                type="button"
                className="kf-favorites-modal__close"
                title="关闭"
                onClick={() => setQuickOpen(false)}
              >
                ×
              </button>
            </header>
            <div className="kf-quick-modal__list">
              {ACTION_GROUPS.map((group) => {
                const actions = ACTION_OPTIONS.filter((action) => action.group === group.id);
                return (
                  <section className="kf-quick-modal__group" key={group.id}>
                    <h4>{groupLabels.get(group.id) ?? group.id}</h4>
                    <div className="kf-quick-modal__grid">
                      {actions.map((action) =>
                        renderQuickAction(
                          action.id,
                          action.desc ?? QUICK_SUBTITLE[action.id] ?? "内置操作",
                        ),
                      )}
                    </div>
                  </section>
                );
              })}
            </div>
          </section>
        </div>
      ) : null}
    </div>
  );
}

export default HomeDock;
