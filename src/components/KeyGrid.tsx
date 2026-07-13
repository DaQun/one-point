import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { KEY_LAYOUT } from "../lib/keys";
import type { Binding } from "../lib/types";
import { KeyCell } from "./KeyCell";

export interface KeyGridProps {
  bindings: Binding[];
  onRefresh: () => void | Promise<void>;
  onOpenWizard: (keyId: string, existing?: Binding) => void;
  onError?: (message: string) => void;
  /** Notify parent when the context menu opens/closes (Esc layering). */
  onMenuOpenChange?: (open: boolean) => void;
}

interface MenuState {
  keyId: string;
  x: number;
  y: number;
}

export function KeyGrid({
  bindings,
  onRefresh,
  onOpenWizard,
  onError,
  onMenuOpenChange,
}: KeyGridProps) {
  const byKey = useMemo(() => {
    const map = new Map<string, Binding>();
    for (const b of bindings) {
      map.set(b.key.toUpperCase(), b);
    }
    return map;
  }, [bindings]);

  const [dragFrom, setDragFrom] = useState<string | null>(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);

  const closeMenu = useCallback(() => {
    setMenu(null);
  }, []);

  const resolve = useCallback(
    (keyId: string) => byKey.get(keyId.toUpperCase()),
    [byKey],
  );

  const report = useCallback(
    (e: unknown, fallback: string) => {
      const msg = e instanceof Error ? e.message : typeof e === "string" ? e : fallback;
      console.error(fallback, e);
      onError?.(msg);
    },
    [onError],
  );

  const handleActivate = useCallback(
    async (keyId: string) => {
      closeMenu();
      const binding = resolve(keyId);
      if (binding) {
        try {
          await invoke("execute_binding", { key: keyId });
        } catch (e) {
          report(e, "执行绑定失败");
        }
      } else {
        onOpenWizard(keyId);
      }
    },
    [closeMenu, onOpenWizard, report, resolve],
  );

  const handleRemove = useCallback(
    async (keyId: string) => {
      closeMenu();
      try {
        await invoke("remove_binding", { key: keyId });
        await onRefresh();
      } catch (e) {
        report(e, "删除绑定失败");
      }
    },
    [closeMenu, onRefresh, report],
  );

  const handleSwap = useCallback(
    async (from: string, to: string) => {
      if (from.toUpperCase() === to.toUpperCase()) return;
      try {
        await invoke("swap_bindings", { keyA: from, keyB: to });
        await onRefresh();
      } catch (e) {
        report(e, "交换绑定失败");
      }
    },
    [onRefresh, report],
  );

  useEffect(() => {
    onMenuOpenChange?.(menu != null);
    return () => {
      // Avoid leaving parent stuck with open=true if we unmount while menu is shown.
      if (menu != null) onMenuOpenChange?.(false);
    };
  }, [menu, onMenuOpenChange]);

  useEffect(() => {
    if (!menu) return;
    const close = () => closeMenu();
    // Capture phase + stopImmediatePropagation so PanelPage Esc does not hide_panel.
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      closeMenu();
    };
    window.addEventListener("click", close);
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [menu, closeMenu]);

  const menuBinding = menu ? resolve(menu.keyId) : undefined;

  return (
    <div className="key-grid-wrap">
      <div className="key-grid" role="grid" aria-label="键位网格">
        {KEY_LAYOUT.map((keyId) => {
          const binding = resolve(keyId);
          return (
            <KeyCell
              key={keyId}
              keyId={keyId}
              binding={binding}
              dragging={dragFrom === keyId}
              dropTarget={dropTarget === keyId}
              onActivate={handleActivate}
              onContextMenu={(id, x, y) => setMenu({ keyId: id, x, y })}
              onDragStart={(id) => setDragFrom(id)}
              onDragOver={(id, e) => {
                if (!dragFrom || dragFrom === id) return;
                e.preventDefault();
                e.dataTransfer.dropEffect = "move";
                setDropTarget(id);
              }}
              onDragLeave={(id) => {
                setDropTarget((cur) => (cur === id ? null : cur));
              }}
              onDrop={async (id) => {
                const from = dragFrom;
                setDragFrom(null);
                setDropTarget(null);
                if (from) await handleSwap(from, id);
              }}
              onDragEnd={() => {
                setDragFrom(null);
                setDropTarget(null);
              }}
            />
          );
        })}
      </div>

      {menu ? (
        <div
          className="ctx-menu"
          style={{ left: menu.x, top: menu.y }}
          role="menu"
          onClick={(e) => e.stopPropagation()}
        >
          {menuBinding ? (
            <>
              <button
                type="button"
                role="menuitem"
                onClick={() => void handleActivate(menu.keyId)}
              >
                打开
              </button>
              <button
                type="button"
                role="menuitem"
                onClick={() => {
                  closeMenu();
                  onOpenWizard(menu.keyId, menuBinding);
                }}
              >
                重绑
              </button>
              <button
                type="button"
                role="menuitem"
                className="danger"
                onClick={() => void handleRemove(menu.keyId)}
              >
                删除
              </button>
            </>
          ) : (
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                closeMenu();
                onOpenWizard(menu.keyId);
              }}
            >
              绑定
            </button>
          )}
        </div>
      ) : null}
    </div>
  );
}

export default KeyGrid;
