/** Update check against the GitHub Releases feed (CORS-friendly API). */

import { getVersion } from "@tauri-apps/api/app";

/**
 * Update feed. Points at the app's GitHub Releases "latest" entry;
 * swap the repo here if the project moves.
 */
export const UPDATE_FEED =
  "https://api.github.com/repos/vkr/onepoint/releases/latest";

export const RELEASES_PAGE = "https://github.com/vkr/onepoint/releases";

export interface UpdateInfo {
  current: string;
  latest: string;
  pageUrl: string;
}

function numericParts(v: string): number[] {
  return v
    .trim()
    .replace(/^v/i, "")
    .split(/[.+-]/)
    .map((p) => parseInt(p, 10))
    .map((n) => (Number.isFinite(n) ? n : 0));
}

export function isNewerVersion(latest: string, current: string): boolean {
  const a = numericParts(latest);
  const b = numericParts(current);
  const len = Math.max(a.length, b.length);
  for (let i = 0; i < len; i++) {
    const diff = (a[i] ?? 0) - (b[i] ?? 0);
    if (diff !== 0) return diff > 0;
  }
  return false;
}

/** Resolve the current app version from Tauri, falling back to a sane default. */
export async function currentVersion(): Promise<string> {
  try {
    return await getVersion();
  } catch {
    return "0.0.0";
  }
}

/**
 * Query the update feed. Resolves with update info when a newer release
 * exists, null when already up to date; rejects on network/feed errors.
 */
export async function checkForUpdates(): Promise<UpdateInfo | null> {
  const [current, res] = await Promise.all([
    currentVersion(),
    fetch(UPDATE_FEED, {
      headers: { Accept: "application/vnd.github+json" },
      signal: AbortSignal.timeout(8000),
    }),
  ]);
  if (!res.ok) {
    throw new Error(`更新源请求失败（HTTP ${res.status}）`);
  }
  const data = (await res.json()) as {
    tag_name?: unknown;
    html_url?: unknown;
  };
  const latest = String(data.tag_name ?? "").replace(/^v/i, "");
  if (!latest) {
    throw new Error("更新源返回的数据不含版本号");
  }
  if (!isNewerVersion(latest, current)) {
    return null;
  }
  return {
    current,
    latest,
    pageUrl: typeof data.html_url === "string" && data.html_url ? data.html_url : RELEASES_PAGE,
  };
}
