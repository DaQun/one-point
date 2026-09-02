import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
} from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { ACTION_GROUPS, ACTION_OPTIONS, actionLabel } from "../lib/actions";
import { loadAppIconSrc, loadUrlIconSrc } from "../lib/appIcons";
import { isReservedDirectCombo } from "../lib/hotkeyCapture";
import type { ActionId, Binding, BindingType } from "../lib/types";
import type { AppEntry } from "./AppSearch";

export interface BindWizardProps {
  keyId: string;
  initial?: Binding;
  /** Preselect a type when binding an empty key from the context menu. */
  preferredType?: BindingType;
  /** Current direct-hotkey modifier (e.g. `Ctrl`) — used to warn about system shortcuts. */
  directModifier?: string;
  onClose: () => void;
  onSaved: (note?: string | null) => void | Promise<void>;
}

const TYPE_OPTIONS: { id: BindingType; label: string; desc: string }[] = [
  { id: "app", label: "应用", desc: "启动/切换：再按直达键可最小化" },
  { id: "folder", label: "文件夹", desc: "打开目录" },
  { id: "url", label: "网页", desc: "浏览器打开链接" },
  { id: "action", label: "内置操作", desc: "一点 / Windows 设置 / 系统工具" },
];

function looksLikeHttpUrl(value: string): boolean {
  try {
    const parsed = new URL(value.trim());
    return parsed.protocol === "http:" || parsed.protocol === "https:";
  } catch {
    return false;
  }
}

function fileBaseName(path: string): string {
  const parts = path.replace(/[/\\]+$/, "").split(/[/\\]/);
  const base = parts[parts.length - 1] || path;
  return base.replace(/\.(exe|lnk|bat|cmd)$/i, "");
}

function defaultTitle(
  type: BindingType,
  path: string,
  url: string,
  action: ActionId | "",
  selectedAppName: string,
): string {
  switch (type) {
    case "app":
      return selectedAppName || (path ? fileBaseName(path) : "");
    case "folder":
      return path ? fileBaseName(path) : "";
    case "url": {
      try {
        return url ? new URL(url).hostname : "";
      } catch {
        return url;
      }
    }
    case "action":
      return action ? actionLabel(action) : "";
  }
}

export function BindWizard({
  keyId,
  initial,
  preferredType,
  directModifier = "Ctrl",
  onClose,
  onSaved,
}: BindWizardProps) {
  const editing = Boolean(initial);
  const [type, setType] = useState<BindingType>(initial?.type ?? preferredType ?? "app");
  const [path, setPath] = useState(initial?.path ?? "");
  const [url, setUrl] = useState(initial?.url ?? "");
  const [action, setAction] = useState<ActionId | "">(initial?.action ?? "clipboard");
  const [title, setTitle] = useState(initial?.title ?? "");
  const [titleTouched, setTitleTouched] = useState(Boolean(initial?.title));
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // App picker state (dropdown combobox)
  const initialAppName = initial?.type === "app" ? initial.title ?? "" : "";
  const [appQuery, setAppQuery] = useState(initialAppName);
  const [appResults, setAppResults] = useState<AppEntry[]>([]);
  const [appsLoading, setAppsLoading] = useState(false);
  const [selectedAppName, setSelectedAppName] = useState(initialAppName);
  const [showCustomPath, setShowCustomPath] = useState(
    Boolean(initial?.type === "app" && initial?.path),
  );
  /** Dropdown open only after user clicks the field */
  const [appListOpen, setAppListOpen] = useState(false);
  /** path → icon img src (asset URL) */
  const [iconSrc, setIconSrc] = useState<Record<string, string>>({});
  const [urlIcon, setUrlIcon] = useState<string | null>(null);
  const appSearchRef = useRef<HTMLInputElement>(null);
  const comboboxRef = useRef<HTMLDivElement>(null);
  const debounceRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const appQueryRef = useRef(appQuery);
  appQueryRef.current = appQuery;

  const autoTitle = useMemo(
    () => defaultTitle(type, path, url, action, selectedAppName),
    [type, path, url, action, selectedAppName],
  );
  const displayTitle = titleTouched ? title : autoTitle;
  const reservedDirect = isReservedDirectCombo(directModifier, keyId);
  const reservedCombo = `${directModifier.trim()}+${keyId.toUpperCase()}`;

  const runAppSearch = useCallback(async (q: string) => {
    setAppsLoading(true);
    try {
      const list = await invoke<AppEntry[]>("search_apps", { query: q, limit: 30 });
      setAppResults(list);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setAppsLoading(false);
    }
  }, []);

  useEffect(() => {
    if (type !== "url" || !looksLikeHttpUrl(url)) {
      setUrlIcon(null);
      return;
    }
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void loadUrlIconSrc(url.trim()).then((src) => {
        if (!cancelled) setUrlIcon(src);
      });
    }, 400);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [type, url]);

  // Load shell icons for visible results (+ currently selected path)
  useEffect(() => {
    if (type !== "app") return;
    const paths = [
      ...appResults.map((a) => a.path),
      ...(path.trim() ? [path.trim()] : []),
    ];
    let cancelled = false;
    for (const p of paths) {
      void loadAppIconSrc(p).then((src) => {
        if (cancelled || !src) return;
        setIconSrc((prev) => (prev[p] ? prev : { ...prev, [p]: src }));
      });
    }
    return () => {
      cancelled = true;
    };
  }, [type, appResults, path]);

  // Warm app index when type is app (list stays closed until click)
  useEffect(() => {
    if (type !== "app") {
      setAppListOpen(false);
      return;
    }
    void runAppSearch(appQueryRef.current);
    void invoke<number>("refresh_app_index")
      .then(() => runAppSearch(appQueryRef.current))
      .catch(() => undefined);
  }, [type, runAppSearch]);

  useEffect(() => {
    if (type !== "app" || !appListOpen) return;
    if (debounceRef.current) clearTimeout(debounceRef.current);
    debounceRef.current = setTimeout(() => {
      void runAppSearch(appQuery);
    }, 120);
    return () => {
      if (debounceRef.current) clearTimeout(debounceRef.current);
    };
  }, [appQuery, type, appListOpen, runAppSearch]);

  // Click outside → collapse dropdown
  useEffect(() => {
    if (!appListOpen) return;
    const onPointerDown = (e: MouseEvent) => {
      const root = comboboxRef.current;
      if (root && !root.contains(e.target as Node)) {
        setAppListOpen(false);
      }
    };
    document.addEventListener("mousedown", onPointerDown);
    return () => document.removeEventListener("mousedown", onPointerDown);
  }, [appListOpen]);

  const openAppList = () => {
    setAppListOpen(true);
    void runAppSearch(appQueryRef.current);
  };

  const selectApp = (app: AppEntry) => {
    setPath(app.path);
    setSelectedAppName(app.name);
    setAppQuery(app.name);
    setAppListOpen(false);
    setError(null);
    if (!titleTouched) setTitle(app.name);
    window.setTimeout(() => appSearchRef.current?.blur(), 0);
  };

  const pickPath = async () => {
    setError(null);
    try {
      if (type === "folder") {
        const selected = await open({
          directory: true,
          multiple: false,
          title: "选择文件夹",
        });
        if (typeof selected === "string") {
          setPath(selected);
          setSelectedAppName("");
          if (!titleTouched) setTitle(fileBaseName(selected));
        }
      } else {
        const selected = await open({
          multiple: false,
          title: "选择应用程序",
          filters: [
            { name: "可执行文件", extensions: ["exe", "bat", "cmd", "lnk"] },
            { name: "所有文件", extensions: ["*"] },
          ],
        });
        if (typeof selected === "string") {
          setPath(selected);
          setSelectedAppName(fileBaseName(selected));
          setAppQuery("");
          setAppListOpen(false);
          if (!titleTouched) setTitle(fileBaseName(selected));
        }
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const canSubmit = (): boolean => {
    if (!displayTitle.trim()) return false;
    if (type === "app" || type === "folder") return Boolean(path.trim());
    if (type === "url") return Boolean(url.trim());
    if (type === "action") return Boolean(action);
    return false;
  };

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (!canSubmit() || saving) return;
    setSaving(true);
    setError(null);
    const binding: Binding = {
      key: keyId.toUpperCase(),
      type,
      path: type === "app" || type === "folder" ? path.trim() : null,
      url: type === "url" ? url.trim() : null,
      action: type === "action" ? (action as ActionId) : null,
      title: displayTitle.trim(),
    };
    try {
      const note = await invoke<string | null>("set_binding", { binding });
      await onSaved(note);
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleRemove = async () => {
    if (!initial || saving) return;
    setSaving(true);
    setError(null);
    try {
      await invoke("remove_binding", { key: keyId });
      await onSaved();
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="wizard-overlay" role="presentation" onClick={onClose}>
      <div
        className="wizard wizard--bind"
        role="dialog"
        aria-modal="true"
        aria-labelledby="wizard-title"
        onClick={(e) => e.stopPropagation()}
      >
        <header className="wizard__header">
          <h2 id="wizard-title">{editing ? `编辑键位 ${keyId}` : `绑定键位 ${keyId}`}</h2>
          <button type="button" className="wizard__close" onClick={onClose} aria-label="关闭">
            ×
          </button>
        </header>

        <form className="wizard__body" onSubmit={(e) => void handleSubmit(e)}>
          <div className="wizard__content">
            <fieldset className="wizard__fieldset">
            <legend>类型</legend>
            <div className="wizard__type-grid">
              {TYPE_OPTIONS.map((opt) => (
                <label
                  key={opt.id}
                  className={`wizard__type-card${type === opt.id ? " is-active" : ""}`}
                >
                  <input
                    type="radio"
                    name="binding-type"
                    value={opt.id}
                    checked={type === opt.id}
                    onChange={() => {
                      setType(opt.id);
                      setError(null);
                      if (opt.id !== "app") {
                        setSelectedAppName("");
                      }
                    }}
                  />
                  <span className="wizard__type-label">{opt.label}</span>
                  <span className="wizard__type-desc">{opt.desc}</span>
                </label>
              ))}
            </div>
          </fieldset>

          {type === "app" && (
            <div className="wizard__app-picker">
              <div className="wizard__field">
                <label htmlFor="bind-app-search">选择应用</label>
                <div
                  className={`wizard__app-combobox${appListOpen ? " is-open" : ""}`}
                  ref={comboboxRef}
                >
                  <div
                    className="wizard__app-search-wrap"
                    onClick={() => {
                      openAppList();
                      appSearchRef.current?.focus();
                    }}
                  >
                    {path && iconSrc[path] ? (
                      <span className="wizard__app-search-icon" aria-hidden>
                        <img src={iconSrc[path]} alt="" />
                      </span>
                    ) : path ? (
                      <span className="wizard__app-search-icon wizard__app-icon-fallback" aria-hidden>
                        {(selectedAppName || fileBaseName(path) || "?")[0]?.toUpperCase()}
                      </span>
                    ) : (
                      <span className="wizard__app-search-icon wizard__app-search-icon--empty" aria-hidden>
                        ⌕
                      </span>
                    )}
                    <input
                      ref={appSearchRef}
                      id="bind-app-search"
                      type="text"
                      value={appQuery}
                      onChange={(e) => {
                        setAppQuery(e.target.value);
                        openAppList();
                      }}
                      onFocus={() => openAppList()}
                      onKeyDown={(e) => {
                        if (e.key === "Escape") {
                          e.preventDefault();
                          setAppListOpen(false);
                          appSearchRef.current?.blur();
                        } else if (e.key === "ArrowDown") {
                          e.preventDefault();
                          openAppList();
                        } else if (e.key === "Enter" && appListOpen && appResults[0]) {
                          e.preventDefault();
                          selectApp(appResults[0]);
                        }
                      }}
                      placeholder="点击搜索并选择应用…"
                      autoComplete="off"
                      role="combobox"
                      aria-expanded={appListOpen}
                      aria-controls="bind-app-listbox"
                      aria-autocomplete="list"
                    />
                    {path ? (
                      <button
                        type="button"
                        className="wizard__app-clear"
                        aria-label="清除已选应用"
                        onMouseDown={(e) => e.preventDefault()}
                        onClick={(e) => {
                          e.stopPropagation();
                          setPath("");
                          setSelectedAppName("");
                          setAppQuery("");
                          openAppList();
                          window.setTimeout(() => appSearchRef.current?.focus(), 0);
                        }}
                      >
                        ×
                      </button>
                    ) : null}
                    <button
                      type="button"
                      className="wizard__app-chevron"
                      aria-label={appListOpen ? "收起应用列表" : "展开应用列表"}
                      tabIndex={-1}
                      onMouseDown={(e) => e.preventDefault()}
                      onClick={(e) => {
                        e.stopPropagation();
                        if (appListOpen) {
                          setAppListOpen(false);
                        } else {
                          openAppList();
                          appSearchRef.current?.focus();
                        }
                      }}
                    >
                      {appListOpen ? "▴" : "▾"}
                    </button>
                  </div>

                  {appListOpen ? (
                    <div
                      id="bind-app-listbox"
                      className="wizard__app-list wizard__app-list--dropdown"
                      role="listbox"
                      aria-label="应用列表"
                    >
                      {appsLoading && appResults.length === 0 ? (
                        <p className="wizard__app-hint">正在加载应用列表…</p>
                      ) : appResults.length === 0 ? (
                        <p className="wizard__app-hint">无匹配应用，可展开下方自定义路径</p>
                      ) : (
                        appResults.map((app) => {
                          const active = path === app.path;
                          const icon = iconSrc[app.path];
                          return (
                            <button
                              key={`${app.path}-${app.name}`}
                              type="button"
                              role="option"
                              aria-selected={active}
                              className={`wizard__app-item${active ? " is-active" : ""}`}
                              onMouseDown={(e) => {
                                e.preventDefault();
                                selectApp(app);
                              }}
                              title={app.path}
                            >
                              <span className="wizard__app-item-icon" aria-hidden>
                                {icon ? (
                                  <img src={icon} alt="" />
                                ) : (
                                  <span className="wizard__app-icon-fallback">
                                    {(app.name[0] || "?").toUpperCase()}
                                  </span>
                                )}
                              </span>
                              <span className="wizard__app-item-text">
                                <span className="wizard__app-item-name">{app.name}</span>
                                <span className="wizard__app-item-path">{app.path}</span>
                              </span>
                            </button>
                          );
                        })
                      )}
                    </div>
                  ) : null}
                </div>
                {path && !appListOpen ? (
                  <p className="wizard__app-picked-path" title={path}>
                    {path}
                  </p>
                ) : null}
              </div>

              <button
                type="button"
                className="wizard__path-toggle"
                onClick={() => setShowCustomPath((v) => !v)}
                aria-expanded={showCustomPath}
              >
                {showCustomPath ? "▾ 自定义程序路径" : "▸ 自定义程序路径"}
              </button>

              {showCustomPath ? (
                <div className="wizard__field">
                  <label htmlFor="bind-path">程序路径</label>
                  <div className="wizard__row">
                    <input
                      id="bind-path"
                      type="text"
                      value={path}
                      onChange={(e) => {
                        setPath(e.target.value);
                        setSelectedAppName(fileBaseName(e.target.value));
                        setAppQuery(fileBaseName(e.target.value));
                      }}
                      placeholder="选择或粘贴程序路径"
                    />
                    <button type="button" onClick={() => void pickPath()}>
                      浏览…
                    </button>
                  </div>
                </div>
              ) : null}
            </div>
          )}

          {type === "folder" && (
            <div className="wizard__field">
              <label htmlFor="bind-path">路径</label>
              <div className="wizard__row">
                <input
                  id="bind-path"
                  type="text"
                  value={path}
                  onChange={(e) => setPath(e.target.value)}
                  placeholder="选择或粘贴文件夹路径"
                />
                <button type="button" onClick={() => void pickPath()}>
                  浏览…
                </button>
              </div>
            </div>
          )}

          {type === "url" && (
            <div className="wizard__field">
              <label htmlFor="bind-url">网址</label>
              <div className="wizard__row">
                <span className="wizard__url-icon" aria-hidden>
                  {urlIcon ? <img src={urlIcon} alt="" /> : "🌐"}
                </span>
                <input
                  id="bind-url"
                  type="url"
                  value={url}
                  onChange={(e) => setUrl(e.target.value)}
                  placeholder="https://example.com"
                  autoFocus
                />
              </div>
            </div>
          )}

          {type === "action" && (
            <fieldset className="wizard__fieldset">
              <legend>内置操作</legend>
              <div className="wizard__action-groups">
                {ACTION_GROUPS.map((group) => {
                  const items = ACTION_OPTIONS.filter((a) => a.group === group.id);
                  return (
                    <div key={group.id} className="wizard__action-group">
                      <div className="wizard__action-group-title">{group.label}</div>
                      <div className="wizard__action-list">
                        {items.map((opt) => (
                          <label key={opt.id} className="wizard__action-item">
                            <input
                              type="radio"
                              name="action-id"
                              value={opt.id}
                              checked={action === opt.id}
                              onChange={() => setAction(opt.id)}
                            />
                            <span className="wizard__action-glyph" aria-hidden>
                              {opt.glyph}
                            </span>
                            <span className="wizard__action-text">
                              <span className="wizard__action-label">{opt.label}</span>
                              {opt.desc ? (
                                <span className="wizard__action-desc">{opt.desc}</span>
                              ) : null}
                            </span>
                          </label>
                        ))}
                      </div>
                    </div>
                  );
                })}
              </div>
            </fieldset>
          )}

          <div className="wizard__field">
            <label htmlFor="bind-title">显示名称</label>
            <input
              id="bind-title"
              type="text"
              value={displayTitle}
              onChange={(e) => {
                setTitleTouched(true);
                setTitle(e.target.value);
              }}
              placeholder="键位上显示的简称"
              maxLength={32}
            />
          </div>

            {reservedDirect ? (
              <p className="wizard__hint">
                {reservedCombo} 是系统快捷键（复制/粘贴/撤销等）。绑定会保存，但不会注册全局直达，以免按键失灵。仍可从面板点击或按该键使用；若需要直达，请在设置中把修饰键改成
                Alt。
              </p>
            ) : null}
            {error ? <p className="wizard__error">{error}</p> : null}
          </div>

          <footer className="wizard__footer">
            {initial ? (
              <button
                type="button"
                className="wizard__remove"
                onClick={() => void handleRemove()}
                disabled={saving}
              >
                解除绑定
              </button>
            ) : null}
            <button type="button" onClick={onClose}>
              取消
            </button>
            <button type="submit" className="primary" disabled={!canSubmit() || saving}>
              {saving ? "保存中…" : editing ? "保存" : "确认绑定"}
            </button>
          </footer>
        </form>
      </div>
    </div>
  );
}

export default BindWizard;
