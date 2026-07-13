import type { DragEvent } from "react";
import type { Binding } from "../lib/types";

export interface KeyCellProps {
  keyId: string;
  binding?: Binding;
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

function truncateTitle(title: string, max = 8): string {
  const t = title.trim();
  if (t.length <= max) return t;
  return `${t.slice(0, max)}…`;
}

export function KeyCell({
  keyId,
  binding,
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
  const filled = Boolean(binding);
  const label = filled ? truncateTitle(binding!.title || keyId) : keyId;

  return (
    <button
      type="button"
      className={[
        "key-cell",
        filled ? "key-cell--filled" : "key-cell--empty",
        dragging ? "key-cell--dragging" : "",
        dropTarget ? "key-cell--drop-target" : "",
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
      <span className="key-cell__key">{keyId}</span>
      <span className="key-cell__title">{label}</span>
    </button>
  );
}

export default KeyCell;
