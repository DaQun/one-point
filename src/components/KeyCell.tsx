import { useEffect, useState, type PointerEvent } from "react";
import { actionGlyph } from "../lib/actions";
import { loadAppIconSrc } from "../lib/appIcons";
import type { Binding } from "../lib/types";
import { isBindableKey } from "../lib/keys";

export interface KeyCellProps {
  keyId: string;
  displayLabel?: string;
  binding?: Binding;
  bindable?: boolean;
  dragging: boolean;
  dropTarget: boolean;
  onActivate: (keyId: string) => void;
  onContextMenu: (keyId: string, x: number, y: number) => void;
  onPointerDragStart: (keyId: string, event: PointerEvent<HTMLButtonElement>) => void;
}

function truncateTitle(title: string, max = 6): string {
  const t = title.trim();
  if (t.length <= max) return t;
  return `${t.slice(0, max)}…`;
}

function bindingGlyph(binding: Binding): string {
  switch (binding.type) {
    case "app":
      return (binding.title || "App").trim().charAt(0).toUpperCase() || "A";
    case "folder":
      return "📁";
    case "url":
      return "🌐";
    case "action":
      return actionGlyph(binding.action);
    default:
      return "·";
  }
}

function glyphClass(binding?: Binding): string {
  if (!binding) return "kf-key__glyph--empty";
  switch (binding.type) {
    case "app":
      return "kf-key__glyph--app";
    case "folder":
      return "kf-key__glyph--folder";
    case "url":
      return "kf-key__glyph--url";
    case "action":
      if (binding.action === "clipboard") return "kf-key__glyph--clip";
      if (binding.action === "screenshot" || binding.action === "screenshot_delay") return "kf-key__glyph--shot";
      if (binding.action === "draft") return "kf-key__glyph--draft";
      if (binding.action?.startsWith("settings_")) return "kf-key__glyph--settings";
      return "kf-key__glyph--action";
    default:
      return "kf-key__glyph--app";
  }
}

/** Paths that can resolve to a Windows shell icon. */
function iconPathForBinding(binding?: Binding): string | null {
  if (!binding) return null;
  if (binding.type === "app" || binding.type === "folder") {
    const p = binding.path?.trim();
    return p || null;
  }
  return null;
}

export function KeyCell({
  keyId,
  displayLabel,
  binding,
  bindable: bindableProp,
  dragging,
  dropTarget,
  onActivate,
  onContextMenu,
  onPointerDragStart,
}: KeyCellProps) {
  const bindable = bindableProp ?? isBindableKey(keyId);
  const filled = Boolean(binding);
  const title = filled ? truncateTitle(binding!.title || keyId) : "";
  const corner = displayLabel ?? keyId;
  const filePath = iconPathForBinding(binding);
  const [iconSrc, setIconSrc] = useState<string | null>(null);

  useEffect(() => {
    if (!filePath) {
      setIconSrc(null);
      return;
    }
    let cancelled = false;
    setIconSrc(null);
    void loadAppIconSrc(filePath).then((src) => {
      if (!cancelled) setIconSrc(src);
    });
    return () => {
      cancelled = true;
    };
  }, [filePath]);

  if (!bindable) {
    return (
      <div className="kf-key kf-key--muted" title={`${corner}（占位）`}>
        <span className="kf-key__corner">{corner}</span>
        <span className="kf-key__glyph kf-key__glyph--empty">·</span>
        <span className="kf-key__name">{corner}</span>
      </div>
    );
  }

  return (
    <button
      type="button"
      className={[
        "kf-key",
        filled ? "kf-key--filled" : "kf-key--empty",
        dragging ? "kf-key--dragging" : "",
        dropTarget ? "kf-key--drop" : "",
      ]
        .filter(Boolean)
        .join(" ")}
      data-key-id={keyId}
      draggable={false}
      title={
        filled
          ? `${keyId} · ${binding!.title}（按住拖动可移动或交换）`
          : `绑定 ${keyId}`
      }
      aria-grabbed={dragging || undefined}
      onClick={() => onActivate(keyId)}
      onPointerDown={(e) => onPointerDragStart(keyId, e)}
      onContextMenu={(e) => {
        e.preventDefault();
        onContextMenu(keyId, e.clientX, e.clientY);
      }}
    >
      <span className="kf-key__corner">{corner}</span>
      {filled ? (
        <>
          {iconSrc ? (
            <span className="kf-key__glyph kf-key__glyph--icon">
              <img src={iconSrc} alt="" draggable={false} />
            </span>
          ) : (
            <span className={`kf-key__glyph ${glyphClass(binding)}`}>
              {bindingGlyph(binding!)}
            </span>
          )}
          <span className="kf-key__name">{title}</span>
        </>
      ) : (
        <>
          <span className="kf-key__glyph kf-key__glyph--empty">+</span>
          <span className="kf-key__name kf-key__name--hint">绑定</span>
        </>
      )}
    </button>
  );
}

export default KeyCell;
