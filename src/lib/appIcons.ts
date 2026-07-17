/**
 * Lazy-load Windows shell icons for app paths via Tauri `get_file_icon`.
 * Shared by BindWizard and AppSearch.
 */

import { convertFileSrc, invoke } from "@tauri-apps/api/core";

const cache = new Map<string, string>();
const inflight = new Map<string, Promise<string | null>>();

export async function loadAppIconSrc(path: string): Promise<string | null> {
  const key = path.trim();
  if (!key) return null;
  const hit = cache.get(key);
  if (hit) return hit;
  const pending = inflight.get(key);
  if (pending) return pending;

  const task = (async () => {
    try {
      const pngPath = await invoke<string>("get_file_icon", { path: key });
      const src = convertFileSrc(pngPath);
      cache.set(key, src);
      return src;
    } catch {
      return null;
    } finally {
      inflight.delete(key);
    }
  })();

  inflight.set(key, task);
  return task;
}

/** Prefetch icons for a list of paths (best-effort, concurrent). */
export function prefetchAppIcons(paths: string[]): void {
  for (const p of paths) {
    void loadAppIconSrc(p);
  }
}
