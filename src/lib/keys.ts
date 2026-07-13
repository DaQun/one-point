/** Default key layout order — mirrors Rust `KEY_LAYOUT` (bindable keys only). */
export const KEY_LAYOUT: readonly string[] = [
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
  "A",
  "S",
  "D",
  "F",
  "G",
  "H",
  "J",
  "K",
  "L",
  "Z",
  "X",
  "C",
  "V",
  "B",
  "N",
  "M",
] as const;

/** Visual keyboard rows for KeyFlow-style layout (bindable + display-only keys). */
export type KeySlot =
  | { kind: "key"; id: string; label?: string; wide?: "sm" | "md" | "lg" }
  | { kind: "spacer"; size?: "sm" | "md" }
  | { kind: "add" };

export const KEYBOARD_ROWS: readonly KeySlot[][] = [
  // Function row (display / placeholder)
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
    { kind: "add" },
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
    { kind: "add" },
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
    { kind: "add" },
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
    { kind: "add" },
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
    { kind: "add" },
  ],
];

/** Keys that can be bound in the current backend. */
export const BINDABLE_KEYS = new Set(KEY_LAYOUT.map((k) => k.toUpperCase()));

export function isBindableKey(id: string): boolean {
  return BINDABLE_KEYS.has(id.toUpperCase());
}
