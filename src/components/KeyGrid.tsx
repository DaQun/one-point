import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { KEYBOARD_ROWS, isBindableKey } from "../lib/keys";
import type { Binding } from "../lib/types";
import { KeyCell } from "./KeyCell";

export interface KeyGridProps {
  bindings: Binding[];
  onRefresh: () => void | Promise<void>;
  onOpenWizard: (keyId: string, existing?: Binding) => void;
  onError?: (message: string) => void;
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

  const closeMenu = useCallback(() => setMenu(null), []);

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
      if (!isBindableKey(keyId)) {
        onError?.("此键位暂为占位，后续版本可绑定");
        return;
      }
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
    [closeMenu, onError, onOpenWizard, report, resolve],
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
      if (!isBindableKey(from) || !isBindableKey(to)) return;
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
      if (menu != null) onMenuOpenChange?.(false);
    };
  }, [menu, onMenuOpenChange]);

  useEffect(() => {
    if (!menu) return;
    const close = () => closeMenu();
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
  const menuBindable = menu ? isBindableKey(menu.keyId) : false;

  return (
    <div className="kf-keyboard-wrap">
      <div className="kf-keyboard" role="grid" aria-label="我的键盘">
        {KEYBOARD_ROWS.map((row, ri) => (
          <div className="kf-keyboard__row" key={ri} role="row">
            {row.map((slot, si) => {
              if (slot.kind === "spacer") {
                return (
                  <div
                    key={`sp-${ri}-${si}`}
                    className={`kf-keyboard__spacer kf-keyboard__spacer--${slot.size ?? "sm"}`}
                    aria-hidden
                  />
                );
              }
              if (slot.kind === "add") {
                return (
                  <div key={`add-${ri}-${si}`} className="kf-key kf-key--add" title="占位">
                    <span className="kf-key__glyph kf-key__glyph--empty">+</span>
                  </div>
                );
              }
              const keyId = slot.id;
              const binding = resolve(keyId);
              return (
                <KeyCell
                  key={keyId}
                  keyId={keyId}
                  displayLabel={slot.label ?? keyId}
                  binding={binding}
                  bindable={isBindableKey(keyId)}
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
        ))}
      </div>

      {menu ? (
        <div
          className="kf-ctx"
          style={{ left: menu.x, top: menu.y }}
          role="menu"
          onClick={(e) => e.stopPropagation()}
        >
          {menuBindable ? (
            menuBinding ? (
              <>
                <button type="button" role="menuitem" onClick={() => void handleActivate(menu.keyId)}>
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
                  应用
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    closeMenu();
                    onOpenWizard(menu.keyId, menuBinding);
                  }}
                >
                  文件 / 文件夹 / 网页
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    closeMenu();
                    onOpenWizard(menu.keyId, menuBinding);
                  }}
                >
                  浮光操作
                </button>
                <div className="kf-ctx__sep" />
                <button
                  type="button"
                  role="menuitem"
                  className="danger"
                  onClick={() => void handleRemove(menu.keyId)}
                >
                  解除绑定
                </button>
              </>
            ) : (
              <>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    closeMenu();
                    onOpenWizard(menu.keyId);
                  }}
                >
                  应用
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    closeMenu();
                    onOpenWizard(menu.keyId);
                  }}
                >
                  文件
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    closeMenu();
                    onOpenWizard(menu.keyId);
                  }}
                >
                  文件夹
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    closeMenu();
                    onOpenWizard(menu.keyId);
                  }}
                >
                  网页
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    closeMenu();
                    onOpenWizard(menu.keyId);
                  }}
                >
                  浮光操作
                </button>
              </>
            )
          ) : (
            <button type="button" role="menuitem" disabled>
              此键占位中
            </button>
          )}
        </div>
      ) : null}
    </div>
  );
}

export default KeyGrid;
