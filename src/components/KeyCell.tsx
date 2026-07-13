import type { DragEvent } from "react";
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
  onDragStart: (keyId: string) => void;
  onDragOver: (keyId: string, e: DragEvent) => void;
  onDragLeave: (keyId: string) => void;
  onDrop: (keyId: string) => void;
  onDragEnd: () => void;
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
      switch (binding.action) {
        case "clipboard":
          return "📋";
        case "screenshot":
          return "📷";
        case "draft":
          return "Aa";
        default:
          return "⚡";
      }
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
      if (binding.action === "screenshot") return "kf-key__glyph--shot";
      if (binding.action === "draft") return "kf-key__glyph--draft";
      return "kf-key__glyph--action";
    default:
      return "kf-key__glyph--app";
  }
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
  onDragStart,
  onDragOver,
  onDragLeave,
  onDrop,
  onDragEnd,
}: KeyCellProps) {
  const bindable = bindableProp ?? isBindableKey(keyId);
  const filled = Boolean(binding);
  const title = filled ? truncateTitle(binding!.title || keyId) : "";
  const corner = displayLabel ?? keyId;

  if (!bindable) {
    return (
      <div
        className="kf-key kf-key--muted"
        title={`${corner}（占位）`}
      >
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
      draggable={filled}
      title={filled ? `${keyId} · ${binding!.title}` : `绑定 ${keyId}`}
      onClick={() => onActivate(keyId)}
      onContextMenu={(e) => {
        e.preventDefault();
        onContextMenu(keyId, e.clientX, e.clientY);
      }}
      onDragStart={(e) => {
        if (!filled) {
          e.preventDefault();
          return;
        }
        e.dataTransfer.setData("text/plain", keyId);
        e.dataTransfer.effectAllowed = "move";
        onDragStart(keyId);
      }}
      onDragOver={(e) => onDragOver(keyId, e)}
      onDragLeave={() => onDragLeave(keyId)}
      onDrop={(e) => {
        e.preventDefault();
        onDrop(keyId);
      }}
      onDragEnd={onDragEnd}
    >
      <span className="kf-key__corner">{corner}</span>
      {filled ? (
        <>
          <span className={`kf-key__glyph ${glyphClass(binding)}`}>
            {bindingGlyph(binding!)}
          </span>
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
