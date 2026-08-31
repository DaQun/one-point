/** Theme + accent application shared by the panel, settings and overlay windows. */

export interface AccentPreset {
  id: string;
  label: string;
  /** "#rrggbb" to force; empty = follow the theme default. */
  color: string;
}

export const ACCENT_PRESETS: readonly AccentPreset[] = [
  { id: "default", label: "默认", color: "" },
  { id: "blue", label: "蓝", color: "#3b82f6" },
  { id: "teal", label: "青", color: "#14b8a6" },
  { id: "green", label: "绿", color: "#22c55e" },
  { id: "violet", label: "紫", color: "#8b5cf6" },
  { id: "rose", label: "玫红", color: "#f43f5e" },
  { id: "amber", label: "琥珀", color: "#f59e0b" },
] as const;

export function applyTheme(theme: string): void {
  const root = document.documentElement;
  if (theme === "light" || theme === "dark") {
    root.setAttribute("data-theme", theme);
    return;
  }
  // system
  const prefersDark = window.matchMedia("(prefers-color-scheme: dark)").matches;
  root.setAttribute("data-theme", prefersDark ? "dark" : "light");
}

function hexToRgb(hex: string): [number, number, number] | null {
  let h = hex.trim().replace(/^#/, "");
  if (h.length === 3) h = h.split("").map((c) => c + c).join("");
  if (!/^[0-9a-fA-F]{6}$/.test(h)) return null;
  const n = parseInt(h, 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

/**
 * Inline accent variables override every theme stylesheet until cleared
 * with an empty value, so theme switches never need to re-apply the accent.
 */
export function applyAccent(accent: string): void {
  const root = document.documentElement;
  const rgb = hexToRgb(accent || "");
  if (!rgb) {
    root.style.removeProperty("--accent");
    root.style.removeProperty("--accent-soft");
    root.style.removeProperty("--accent-border");
    return;
  }
  const [r, g, b] = rgb;
  const hex = `#${((1 << 24) | (r << 16) | (g << 8) | b).toString(16).slice(1)}`;
  root.style.setProperty("--accent", hex);
  root.style.setProperty("--accent-soft", `rgba(${r}, ${g}, ${b}, 0.14)`);
  root.style.setProperty("--accent-border", `rgba(${r}, ${g}, ${b}, 0.42)`);
}

/** Apply both persisted appearance settings in one call (e.g. at startup). */
export function applyAppearance(theme: string | undefined, accent: string | undefined): void {
  applyTheme(theme || "system");
  applyAccent(accent || "");
}
