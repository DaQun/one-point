/**
 * Convert browser KeyboardEvent → FuGuang hotkey string (Ctrl+Space, Alt+A, …)
 * matching src-tauri parse_hotkey.
 */

/** Map KeyboardEvent.code to the key token used by the Rust parser. */
export function codeToKeyToken(code: string, key: string): string | null {
  if (code === "Space") return "Space";
  if (code === "Tab") return "Tab";
  if (code === "Enter") return "Enter";
  if (code === "Escape") return "Escape";
  if (code === "Backspace") return "Backspace";
  if (code === "Delete") return "Delete";
  if (code === "Insert") return "Insert";
  if (code === "Home") return "Home";
  if (code === "End") return "End";
  if (code === "PageUp") return "PageUp";
  if (code === "PageDown") return "PageDown";
  if (code === "ArrowUp") return "Up";
  if (code === "ArrowDown") return "Down";
  if (code === "ArrowLeft") return "Left";
  if (code === "ArrowRight") return "Right";
  if (code === "Minus") return "-";
  if (code === "Equal") return "=";
  if (code === "Comma") return ",";
  if (code === "Period") return ".";
  if (code === "Slash") return "/";
  if (code === "Semicolon") return ";";
  if (code === "Quote") return "'";
  if (code === "BracketLeft") return "[";
  if (code === "BracketRight") return "]";
  if (code === "Backslash") return "\\";
  if (code === "Backquote") return "`";

  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-2])$/.test(code)) return code;

  // Pure modifier keys — not a final key for a combo.
  if (
    code === "ControlLeft" ||
    code === "ControlRight" ||
    code === "AltLeft" ||
    code === "AltRight" ||
    code === "ShiftLeft" ||
    code === "ShiftRight" ||
    code === "MetaLeft" ||
    code === "MetaRight" ||
    code === "OSLeft" ||
    code === "OSRight"
  ) {
    return null;
  }

  // Fallback: single printable char
  if (key.length === 1 && key !== " ") {
    return key.toUpperCase();
  }
  return null;
}

/** Full combo e.g. Ctrl+Alt+Space. Returns null while only modifiers are held. */
export function eventToHotkeyString(e: KeyboardEvent): string | null {
  const keyToken = codeToKeyToken(e.code, e.key);
  if (!keyToken) return null;

  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push("Super");

  return [...mods, keyToken].join("+");
}

/** Single modifier only: Ctrl / Alt / Shift / Super. */
export function eventToModifierString(e: KeyboardEvent): string | null {
  const code = e.code;
  if (code === "ControlLeft" || code === "ControlRight" || e.key === "Control") {
    return "Ctrl";
  }
  if (code === "AltLeft" || code === "AltRight" || e.key === "Alt") {
    return "Alt";
  }
  if (code === "ShiftLeft" || code === "ShiftRight" || e.key === "Shift") {
    return "Shift";
  }
  if (
    code === "MetaLeft" ||
    code === "MetaRight" ||
    code === "OSLeft" ||
    code === "OSRight" ||
    e.key === "Meta"
  ) {
    return "Super";
  }
  // Also accept combo with only one mod pressed as choosing that mod
  if (e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) return "Ctrl";
  if (e.altKey && !e.ctrlKey && !e.shiftKey && !e.metaKey) return "Alt";
  if (e.shiftKey && !e.ctrlKey && !e.altKey && !e.metaKey) return "Shift";
  if (e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey) return "Super";
  return null;
}
