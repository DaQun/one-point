/**
 * Lazy-load icons via Tauri:
 * - file paths → Windows shell icon (`get_file_icon`)
 * - http(s) URLs → cached website favicon (`get_url_icon`)
 */

import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import type { Binding, RecentLaunch } from "./types";

export type IconRef = { kind: "file" | "url"; value: string };

const cache = new Map<string, string | null>();
const inflight = new Map<string, Promise<string | null>>();

export function iconRefKey(ref: IconRef): string {
  return `${ref.kind}:${ref.value.trim()}`;
}

export function iconRefForBinding(binding: {
  type: Binding["type"];
  path?: string | null;
  url?: string | null;
}): IconRef | null {
  if (binding.type === "url") {
    const url = binding.url?.trim();
    return url ? { kind: "url", value: url } : null;
  }
  if (binding.type === "app" || binding.type === "folder") {
    const path = binding.path?.trim();
    return path ? { kind: "file", value: path } : null;
  }
  return null;
}

export function iconRefForRecent(item: RecentLaunch): IconRef | null {
  if (item.binding_type === "url") {
    const url = item.detail?.trim() || item.path?.trim();
    return url ? { kind: "url", value: url } : null;
  }
  if (item.kind === "app" || item.binding_type === "app" || item.binding_type === "folder") {
    const path = item.path?.trim();
    return path ? { kind: "file", value: path } : null;
  }
  return null;
}

export function iconRefForSearchHit(hit: {
  kind?: string;
  binding_type?: string | null;
  path?: string | null;
  url?: string | null;
}): IconRef | null {
  if (hit.kind === "clip") return null;
  if (hit.binding_type === "url") {
    const url = hit.url?.trim();
    return url ? { kind: "url", value: url } : null;
  }
  if (hit.binding_type === "action") return null;
  const path = hit.path?.trim();
  if (path) return { kind: "file", value: path };
  const url = hit.url?.trim();
  if (url && /^https?:\/\//i.test(url)) return { kind: "url", value: url };
  return null;
}

function remoteUrlIconSrcs(pageUrl: string): string[] {
  try {
    const parsed = new URL(pageUrl.trim());
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return [];
    const host = parsed.hostname;
    if (!host) return [];
    return [
      `https://icons.duckduckgo.com/ip3/${host}.ico`,
      `https://www.google.com/s2/favicons?sz=64&domain=${encodeURIComponent(host)}`,
      `${parsed.origin}/favicon.ico`,
    ];
  } catch {
    return [];
  }
}

export async function loadIconSrc(ref: IconRef): Promise<string | null> {
  const value = ref.value.trim();
  if (!value) return null;
  const key = `${ref.kind}:${value}`;
  if (cache.has(key)) return cache.get(key) ?? null;
  const pending = inflight.get(key);
  if (pending) return pending;

  const task = (async () => {
    try {
      const pngPath =
        ref.kind === "url"
          ? await invoke<string>("get_url_icon", { url: value })
          : await invoke<string>("get_file_icon", { path: value });
      const src = convertFileSrc(pngPath);
      cache.set(key, src);
      return src;
    } catch {
      if (ref.kind === "url") {
        const remote = remoteUrlIconSrcs(value)[0] ?? null;
        cache.set(key, remote);
        return remote;
      }
      cache.set(key, null);
      return null;
    } finally {
      inflight.delete(key);
    }
  })();

  inflight.set(key, task);
  return task;
}

export async function loadAppIconSrc(path: string): Promise<string | null> {
  return loadIconSrc({ kind: "file", value: path });
}

export async function loadUrlIconSrc(url: string): Promise<string | null> {
  return loadIconSrc({ kind: "url", value: url });
}

/** Prefetch icons for a list of paths (best-effort, concurrent). */
export function prefetchAppIcons(paths: string[]): void {
  for (const p of paths) {
    void loadAppIconSrc(p);
  }
}
