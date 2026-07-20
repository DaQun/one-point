/**
 * Default key layout — mirrors Rust `KEY_LAYOUT`.
 * Includes every physical key shown on the main keyboard UI.
 */
export const KEY_LAYOUT: readonly string[] = [
  // Function row
  "Esc",
  "F1",
  "F2",
  "F3",
  "F4",
  "F5",
  "F6",
  "F7",
  "F8",
  "F9",
  "F10",
  "F11",
  "F12",
  // Number row
  "`",
  "1",
  "2",
  "3",
  "4",
  "5",
  "6",
  "7",
  "8",
  "9",
  "0",
  "-",
  "=",
  // QWERTY
  "Q",
  "W",
  "E",
  "R",
  "T",
  "Y",
  "U",
  "I",
  "O",
  "P",
  // ASDF
  "A",
  "S",
  "D",
  "F",
  "G",
  "H",
  "J",
  "K",
  "L",
  // ZXCV
  "Z",
  "X",
  "C",
  "V",
  "B",
  "N",
  "M",
  ",",
  ".",
  "/",
] as const;

/** Visual keyboard rows for KeyFlow-style layout. */
export type KeySlot =
  | { kind: "key"; id: string; label?: string; wide?: "sm" | "md" | "lg" }
  | { kind: "spacer"; size?: "sm" | "md" };

export const KEYBOARD_ROWS: readonly KeySlot[][] = [
  // Function row
  [
    { kind: "key", id: "Esc", label: "Esc" },
    { kind: "key", id: "F1", label: "F1" },
    { kind: "key", id: "F2", label: "F2" },
    { kind: "key", id: "F3", label: "F3" },
    { kind: "key", id: "F4", label: "F4" },
    { kind: "key", id: "F5", label: "F5" },
    { kind: "key", id: "F6", label: "F6" },
    { kind: "key", id: "F7", label: "F7" },
    { kind: "key", id: "F8", label: "F8" },
    { kind: "key", id: "F9", label: "F9" },
    { kind: "key", id: "F10", label: "F10" },
    { kind: "key", id: "F11", label: "F11" },
    { kind: "key", id: "F12", label: "F12" },
  ],
  // Number row
  [
    { kind: "key", id: "`", label: "`" },
    { kind: "key", id: "1" },
    { kind: "key", id: "2" },
    { kind: "key", id: "3" },
    { kind: "key", id: "4" },
    { kind: "key", id: "5" },
    { kind: "key", id: "6" },
    { kind: "key", id: "7" },
    { kind: "key", id: "8" },
    { kind: "key", id: "9" },
    { kind: "key", id: "0" },
    { kind: "key", id: "-" },
    { kind: "key", id: "=" },
  ],
  // QWERTY
  [
    { kind: "key", id: "Q" },
    { kind: "key", id: "W" },
    { kind: "key", id: "E" },
    { kind: "key", id: "R" },
    { kind: "key", id: "T" },
    { kind: "key", id: "Y" },
    { kind: "key", id: "U" },
    { kind: "key", id: "I" },
    { kind: "key", id: "O" },
    { kind: "key", id: "P" },
  ],
  // ASDF
  [
    { kind: "spacer", size: "sm" },
    { kind: "key", id: "A" },
    { kind: "key", id: "S" },
    { kind: "key", id: "D" },
    { kind: "key", id: "F" },
    { kind: "key", id: "G" },
    { kind: "key", id: "H" },
    { kind: "key", id: "J" },
    { kind: "key", id: "K" },
    { kind: "key", id: "L" },
  ],
  // ZXCV
  [
    { kind: "spacer", size: "md" },
    { kind: "key", id: "Z" },
    { kind: "key", id: "X" },
    { kind: "key", id: "C" },
    { kind: "key", id: "V" },
    { kind: "key", id: "B" },
    { kind: "key", id: "N" },
    { kind: "key", id: "M" },
    { kind: "key", id: ",", label: "," },
    { kind: "key", id: ".", label: "." },
    { kind: "key", id: "/", label: "/" },
  ],
];

/** Keys that can be bound (all keys shown on the main keyboard). */
export const BINDABLE_KEYS = new Set(KEY_LAYOUT.map((k) => k.toUpperCase()));

export function isBindableKey(id: string): boolean {
  return BINDABLE_KEYS.has(id.toUpperCase());
}

/**
 * Map a browser KeyboardEvent to a OnePoint key-grid id (Esc, F1, A, `-`, …).
 * Returns null when the event is not a bindable grid key.
 */
export function eventToKeyId(e: KeyboardEvent): string | null {
  const code = e.code;

  if (code === "Escape") return "Esc";
  if (/^F([1-9]|1[0-2])$/.test(code)) return code;
  if (code === "Backquote") return "`";
  if (code === "Minus") return "-";
  if (code === "Equal") return "=";
  if (code === "Comma") return ",";
  if (code === "Period") return ".";
  if (code === "Slash") return "/";
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);

  // Fallbacks for odd WebView / layout cases
  if (e.key === "Escape" || e.key === "Esc") return "Esc";
  if (/^F([1-9]|1[0-2])$/.test(e.key)) return e.key;
  if (e.key.length === 1) {
    const ch = e.key;
    // Prefer base (unshifted) symbol for grid ids
    if (ch === "`" || ch === "~") return "`";
    if (ch === "-" || ch === "_") return "-";
    if (ch === "=" || ch === "+") return "=";
    if (ch === "," || ch === "<") return ",";
    if (ch === "." || ch === ">") return ".";
    if (ch === "/" || ch === "?") return "/";
    const upper = ch.toUpperCase();
    if (/^[A-Z0-9]$/.test(upper) && BINDABLE_KEYS.has(upper)) return upper;
  }

  return null;
}
