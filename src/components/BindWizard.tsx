import { useMemo, useState, type FormEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type { ActionId, Binding, BindingType } from "../lib/types";

export interface BindWizardProps {
  keyId: string;
  initial?: Binding;
  onClose: () => void;
  onSaved: () => void | Promise<void>;
}

const TYPE_OPTIONS: { id: BindingType; label: string; desc: string }[] = [
  { id: "app", label: "应用", desc: "启动 exe 程序" },
  { id: "folder", label: "文件夹", desc: "打开目录" },
  { id: "url", label: "网页", desc: "浏览器打开链接" },
  { id: "action", label: "内置操作", desc: "剪贴 / 截图 / 草稿" },
];

const ACTION_OPTIONS: { id: ActionId; label: string }[] = [
  { id: "clipboard", label: "剪贴历史" },
  { id: "screenshot", label: "截图" },
  { id: "draft", label: "草稿" },
];

function fileBaseName(path: string): string {
  const parts = path.replace(/[/\\]+$/, "").split(/[/\\]/);
  return parts[parts.length - 1] || path;
}

function defaultTitle(
  type: BindingType,
  path: string,
  url: string,
  action: ActionId | "",
): string {
  switch (type) {
    case "app":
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
      return ACTION_OPTIONS.find((a) => a.id === action)?.label ?? "";
  }
}

export function BindWizard({ keyId, initial, onClose, onSaved }: BindWizardProps) {
  const [type, setType] = useState<BindingType>(initial?.type ?? "app");
  const [path, setPath] = useState(initial?.path ?? "");
  const [url, setUrl] = useState(initial?.url ?? "");
  const [action, setAction] = useState<ActionId | "">(initial?.action ?? "clipboard");
  const [title, setTitle] = useState(initial?.title ?? "");
  const [titleTouched, setTitleTouched] = useState(Boolean(initial?.title));
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const autoTitle = useMemo(
    () => defaultTitle(type, path, url, action),
    [type, path, url, action],
  );
  const displayTitle = titleTouched ? title : autoTitle;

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
      await invoke("set_binding", { binding });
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
        className="wizard"
        role="dialog"
        aria-modal="true"
        aria-labelledby="wizard-title"
        onClick={(e) => e.stopPropagation()}
      >
        <header className="wizard__header">
          <h2 id="wizard-title">绑定键位 {keyId}</h2>
          <button type="button" className="wizard__close" onClick={onClose} aria-label="关闭">
            ×
          </button>
        </header>

        <form className="wizard__body" onSubmit={(e) => void handleSubmit(e)}>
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
                    }}
                  />
                  <span className="wizard__type-label">{opt.label}</span>
                  <span className="wizard__type-desc">{opt.desc}</span>
                </label>
              ))}
            </div>
          </fieldset>

          {(type === "app" || type === "folder") && (
            <div className="wizard__field">
              <label htmlFor="bind-path">路径</label>
              <div className="wizard__row">
                <input
                  id="bind-path"
                  type="text"
                  value={path}
                  onChange={(e) => setPath(e.target.value)}
                  placeholder={type === "folder" ? "选择或粘贴文件夹路径" : "选择或粘贴程序路径"}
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
              <input
                id="bind-url"
                type="url"
                value={url}
                onChange={(e) => setUrl(e.target.value)}
                placeholder="https://example.com"
                autoFocus
              />
            </div>
          )}

          {type === "action" && (
            <fieldset className="wizard__fieldset">
              <legend>内置操作</legend>
              <div className="wizard__action-list">
                {ACTION_OPTIONS.map((opt) => (
                  <label key={opt.id} className="wizard__action-item">
                    <input
                      type="radio"
                      name="action-id"
                      value={opt.id}
                      checked={action === opt.id}
                      onChange={() => setAction(opt.id)}
                    />
                    {opt.label}
                  </label>
                ))}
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

          {error ? <p className="wizard__error">{error}</p> : null}

          <footer className="wizard__footer">
            <button type="button" onClick={onClose}>
              取消
            </button>
            <button type="submit" className="primary" disabled={!canSubmit() || saving}>
              {saving ? "保存中…" : "确认绑定"}
            </button>
          </footer>
        </form>
      </div>
    </div>
  );
}

export default BindWizard;
