/**
 * Convert browser KeyboardEvent → OnePoint hotkey string (Alt+Space, Ctrl+A, …)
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
  if (/^Numpad[0-9]$/.test(code)) return code.slice(6);
  if (/^F([1-9]|1[0-2])$/.test(code)) return code;

  // Pure modifier keys — not a final key for a combo.
  if (isModifierCode(code) || isModifierKey(key)) {
    return null;
  }

  // Fallback: single printable char
  if (key.length === 1 && key !== " ") {
    return key.toUpperCase();
  }
  return null;
}

function isModifierCode(code: string): boolean {
  return (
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
  );
}

function isModifierKey(key: string): boolean {
  const k = key.toLowerCase();
  return (
    k === "control" ||
    k === "ctrl" ||
    k === "alt" ||
    k === "shift" ||
    k === "meta" ||
    k === "os"
  );
}

/** Full combo e.g. Ctrl+Alt+Space. Returns null while only modifiers are held. */
export function eventToHotkeyString(e: KeyboardEvent): string | null {
  const keyToken = codeToKeyToken(e.code, e.key);
  if (!keyToken) return null;

  const mods: string[] = [];
  // Prefer getModifierState when available (more reliable on some WebViews).
  const ctrl = e.ctrlKey || e.getModifierState?.("Control") === true;
  const alt = e.altKey || e.getModifierState?.("Alt") === true;
  const shift = e.shiftKey || e.getModifierState?.("Shift") === true;
  const meta = e.metaKey || e.getModifierState?.("Meta") === true;

  if (ctrl) mods.push("Ctrl");
  if (alt) mods.push("Alt");
  if (shift) mods.push("Shift");
  if (meta) mods.push("Super");

  return [...mods, keyToken].join("+");
}

/**
 * Single modifier only: Ctrl / Alt / Shift / Super.
 * Handles bare modifier keydown (key === "Control") and getModifierState.
 */
export function eventToModifierString(e: KeyboardEvent): string | null {
  const code = e.code;
  const key = e.key;

  // Primary: which physical key was pressed.
  if (code === "ControlLeft" || code === "ControlRight") return "Ctrl";
  if (code === "AltLeft" || code === "AltRight") return "Alt";
  if (code === "ShiftLeft" || code === "ShiftRight") return "Shift";
  if (
    code === "MetaLeft" ||
    code === "MetaRight" ||
    code === "OSLeft" ||
    code === "OSRight"
  ) {
    return "Super";
  }

  // key name (locale / browser differences)
  const k = key.toLowerCase();
  if (k === "control" || k === "ctrl") return "Ctrl";
  if (k === "alt") return "Alt";
  if (k === "shift") return "Shift";
  if (k === "meta" || k === "os") return "Super";

  // Fallback: only one modifier is "down" in the event flags.
  const ctrl = e.ctrlKey || e.getModifierState?.("Control") === true;
  const alt = e.altKey || e.getModifierState?.("Alt") === true;
  const shift = e.shiftKey || e.getModifierState?.("Shift") === true;
  const meta = e.metaKey || e.getModifierState?.("Meta") === true;
  const n = [ctrl, alt, shift, meta].filter(Boolean).length;
  if (n === 1) {
    if (ctrl) return "Ctrl";
    if (alt) return "Alt";
    if (shift) return "Shift";
    if (meta) return "Super";
  }

  return null;
}

/** Keep in sync with Rust `is_reserved_direct_combo` in hotkey_parse.rs. */
const CTRL_RESERVED_KEYS = new Set([
  "A",
  "C",
  "V",
  "X",
  "Z",
  "Y",
  "S",
  "F",
  "W",
  "T",
  "N",
  "O",
  "P",
  "R",
  "L",
  "D",
  "H",
]);

const WIN_RESERVED_KEYS = new Set([
  "A",
  "C",
  "D",
  "E",
  "F",
  "G",
  "H",
  "I",
  "K",
  "L",
  "M",
  "N",
  "P",
  "R",
  "S",
  "U",
  "V",
  "W",
  "X",
  "SPACE",
  "TAB",
  "1",
  "2",
  "3",
  "4",
  "5",
  "6",
  "7",
  "8",
  "9",
]);

const ALT_RESERVED_KEYS = new Set(["F4", "TAB", "ESCAPE", "ESC", "ENTER"]);

function splitModifierTokens(modifier: string): string[] {
  return modifier
    .split("+")
    .map((s) => s.trim().toLowerCase())
    .filter(Boolean);
}

/**
 * Direct-binding combos that must not be registered globally (Copy/Paste/Lock…).
 * Binding still works from the panel.
 */
export function isReservedDirectCombo(modifier: string, key: string): boolean {
  const tokens = splitModifierTokens(modifier);
  const ctrl = tokens.some((t) => t === "ctrl" || t === "control");
  const alt = tokens.includes("alt");
  const win = tokens.some((t) => t === "super" || t === "win" || t === "meta" || t === "windows");
  const k = key.trim().toUpperCase();
  if (!k) return false;
  if (ctrl && !alt && !win) return CTRL_RESERVED_KEYS.has(k);
  if (win && !ctrl && !alt) return WIN_RESERVED_KEYS.has(k);
  if (alt && !ctrl && !win) return ALT_RESERVED_KEYS.has(k);
  return false;
}
