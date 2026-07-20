import { useCallback, useEffect, useMemo, useRef, useState, type PointerEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { actionGlyph } from "../lib/actions";
import { loadAppIconSrc } from "../lib/appIcons";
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

interface PendingSwap {
  from: string;
  to: string;
  sourceName: string;
  targetName?: string;
}

interface DragPreview {
  keyId: string;
  title: string;
  x: number;
  y: number;
  iconSrc: string | null;
  glyph: string;
}

function bindingDragGlyph(binding: Binding): string {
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
  const [dragPreview, setDragPreview] = useState<DragPreview | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const [pendingSwap, setPendingSwap] = useState<PendingSwap | null>(null);
  const [swapping, setSwapping] = useState(false);
  const [swapError, setSwapError] = useState<string | null>(null);
  const suppressNextActivate = useRef(false);
  /** Allows Esc / cleanup to cancel an in-flight pointer drag. */
  const clearDragRef = useRef<(() => void) | null>(null);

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
      if (suppressNextActivate.current) {
        suppressNextActivate.current = false;
        return;
      }
      closeMenu();
      if (!isBindableKey(keyId)) {
        onError?.("此键位不可绑定");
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
    (from: string, to: string) => {
      if (from.toUpperCase() === to.toUpperCase()) return;
      if (!isBindableKey(from) || !isBindableKey(to)) return;

      const source = resolve(from);
      if (!source) return;
      const target = resolve(to);
      setSwapError(null);
      setPendingSwap({
        from,
        to,
        sourceName: source.title || from.toUpperCase(),
        targetName: target?.title || undefined,
      });
    },
    [resolve],
  );

  const confirmSwap = useCallback(async () => {
    if (!pendingSwap || swapping) return;
    setSwapping(true);
    setSwapError(null);
    try {
      await invoke("swap_bindings", { keyA: pendingSwap.from, keyB: pendingSwap.to });
      await onRefresh();
      setPendingSwap(null);
    } catch (e) {
      const message = e instanceof Error ? e.message : typeof e === "string" ? e : "交换绑定失败";
      setSwapError(message);
      report(e, "交换绑定失败");
    } finally {
      setSwapping(false);
    }
  }, [onRefresh, pendingSwap, report, swapping]);

  const cancelSwap = useCallback(() => {
    if (swapping) return;
    setPendingSwap(null);
    setSwapError(null);
  }, [swapping]);

  const handlePointerDragStart = useCallback(
    (keyId: string, event: PointerEvent<HTMLButtonElement>) => {
      if (event.button !== 0 || !resolve(keyId)) return;

      const source = resolve(keyId);
      if (!source) return;

      const pointerId = event.pointerId;
      const startX = event.clientX;
      const startY = event.clientY;
      let dragging = false;
      const title = source.title?.trim() || keyId.toUpperCase();
      const glyph = bindingDragGlyph(source);
      let iconSrc: string | null = null;

      const iconPath =
        (source.type === "app" || source.type === "folder") && source.path?.trim()
          ? source.path.trim()
          : null;
      if (iconPath) {
        void loadAppIconSrc(iconPath).then((src) => {
          iconSrc = src;
          setDragPreview((prev) => (prev && prev.keyId === keyId ? { ...prev, iconSrc: src } : prev));
        });
      }

      const keyAtPoint = (x: number, y: number): string | null => {
        const element = document.elementFromPoint(x, y);
        return element?.closest<HTMLElement>("[data-key-id]")?.dataset.keyId ?? null;
      };

      const clearDrag = () => {
        clearDragRef.current = null;
        setDragFrom(null);
        setDropTarget(null);
        setDragPreview(null);
        document.body.classList.remove("is-key-dragging");
        window.removeEventListener("pointermove", onPointerMove);
        window.removeEventListener("pointerup", onPointerEnd);
        window.removeEventListener("pointercancel", onPointerCancel);
      };
      clearDragRef.current = clearDrag;

      const onPointerMove = (moveEvent: globalThis.PointerEvent) => {
        if (moveEvent.pointerId !== pointerId) return;
        if (!dragging) {
          const distance = Math.hypot(moveEvent.clientX - startX, moveEvent.clientY - startY);
          if (distance < 6) return;
          dragging = true;
          setDragFrom(keyId);
          document.body.classList.add("is-key-dragging");
          setDragPreview({
            keyId,
            title,
            x: moveEvent.clientX,
            y: moveEvent.clientY,
            iconSrc,
            glyph,
          });
        }
        moveEvent.preventDefault();
        setDragPreview((prev) =>
          prev
            ? { ...prev, x: moveEvent.clientX, y: moveEvent.clientY }
            : {
                keyId,
                title,
                x: moveEvent.clientX,
                y: moveEvent.clientY,
                iconSrc,
                glyph,
              },
        );
        const target = keyAtPoint(moveEvent.clientX, moveEvent.clientY);
        setDropTarget(target && target !== keyId && isBindableKey(target) ? target : null);
      };

      const onPointerEnd = (endEvent: globalThis.PointerEvent) => {
        if (endEvent.pointerId !== pointerId) return;
        const target = keyAtPoint(endEvent.clientX, endEvent.clientY);
        clearDrag();
        if (!dragging || !target || target === keyId || !isBindableKey(target)) return;
        suppressNextActivate.current = true;
        window.setTimeout(() => {
          suppressNextActivate.current = false;
        }, 0);
        void handleSwap(keyId, target);
      };

      const onPointerCancel = (cancelEvent: globalThis.PointerEvent) => {
        if (cancelEvent.pointerId === pointerId) clearDrag();
      };

      window.addEventListener("pointermove", onPointerMove);
      window.addEventListener("pointerup", onPointerEnd);
      window.addEventListener("pointercancel", onPointerCancel);
    },
    [handleSwap, resolve],
  );

  // Escape cancels drag
  useEffect(() => {
    if (!dragFrom) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      clearDragRef.current?.();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [dragFrom]);

  // Safety: remove body class on unmount
  useEffect(() => {
    return () => {
      document.body.classList.remove("is-key-dragging");
    };
  }, []);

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

  useEffect(() => {
    if (!pendingSwap) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || swapping) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      cancelSwap();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [cancelSwap, pendingSwap, swapping]);

  const menuBinding = menu ? resolve(menu.keyId) : undefined;
  const menuBindable = menu ? isBindableKey(menu.keyId) : false;
  const dropBinding = dropTarget ? resolve(dropTarget) : undefined;
  const isDragging = dragFrom != null;

  return (
    <div className={`kf-keyboard-wrap${isDragging ? " kf-keyboard-wrap--dragging" : ""}`}>
      <div
        className={`kf-keyboard${isDragging ? " kf-keyboard--dragging" : ""}`}
        role="grid"
        aria-label="我的键盘"
      >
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
                  onPointerDragStart={handlePointerDragStart}
                />
              );
            })}
          </div>
        ))}
      </div>

      {dragPreview ? (
        <div
          className={`kf-drag-ghost${dropTarget ? " kf-drag-ghost--over" : ""}`}
          style={{
            left: dragPreview.x,
            top: dragPreview.y,
          }}
          aria-hidden
        >
          <span className="kf-drag-ghost__corner">{dragPreview.keyId.toUpperCase()}</span>
          {dragPreview.iconSrc ? (
            <span className="kf-drag-ghost__glyph kf-drag-ghost__glyph--icon">
              <img src={dragPreview.iconSrc} alt="" draggable={false} />
            </span>
          ) : (
            <span className="kf-drag-ghost__glyph">{dragPreview.glyph}</span>
          )}
          <span className="kf-drag-ghost__title">{dragPreview.title}</span>
          <span className="kf-drag-ghost__hint">
            {dropTarget
              ? dropBinding
                ? `松开：与 ${dropTarget.toUpperCase()} 交换`
                : `松开：移到 ${dropTarget.toUpperCase()}`
              : "拖到目标键位"}
          </span>
        </div>
      ) : null}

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
                    void invoke("toggle_home_favorite_binding", { key: menu.keyId }).catch((e) =>
                      report(e, "收藏到首页失败"),
                    );
                  }}
                >
                  收藏到首页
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
                  一点操作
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
                  一点操作
                </button>
              </>
            )
          ) : (
            <button type="button" role="menuitem" disabled>
              此键不可绑定
            </button>
          )}
        </div>
      ) : null}

      {pendingSwap ? (
        <div className="kf-confirm-overlay" role="presentation" onMouseDown={cancelSwap}>
          <section
            className="kf-confirm"
            role="dialog"
            aria-modal="true"
            aria-labelledby="swap-confirm-title"
            onMouseDown={(e) => e.stopPropagation()}
          >
            <h3 id="swap-confirm-title">
              {pendingSwap.targetName ? "确认交换键位" : "确认移动键位"}
            </h3>
            <p>
              {pendingSwap.targetName ? (
                <>
                  将 <strong>{pendingSwap.from.toUpperCase()} · {pendingSwap.sourceName}</strong> 与{" "}
                  <strong>{pendingSwap.to.toUpperCase()} · {pendingSwap.targetName}</strong> 交换。
                </>
              ) : (
                <>
                  将 <strong>{pendingSwap.from.toUpperCase()} · {pendingSwap.sourceName}</strong> 移动到{" "}
                  <strong>{pendingSwap.to.toUpperCase()}</strong> 键位。
                </>
              )}
            </p>
            {swapError ? <p className="kf-confirm__error">{swapError}</p> : null}
            <footer className="kf-confirm__footer">
              <button type="button" onClick={cancelSwap} disabled={swapping}>
                取消
              </button>
              <button type="button" className="kf-confirm__primary" onClick={() => void confirmSwap()} disabled={swapping}>
                {swapping ? "保存中…" : pendingSwap.targetName ? "确认交换" : "确认移动"}
              </button>
            </footer>
          </section>
        </div>
      ) : null}
    </div>
  );
}

export default KeyGrid;
