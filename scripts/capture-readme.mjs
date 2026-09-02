/**
 * Capture README screenshots from the real frontend with a Tauri IPC mock.
 * Usage: npx vite --port 5173 && node scripts/capture-readme.mjs
 * Needs puppeteer-core (dev-only; not a runtime dependency).
 */
import { existsSync } from "node:fs";
import { mkdir, copyFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import puppeteer from "puppeteer-core";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(__dirname, "..");
const outDir = path.join(root, "docs", "screenshots");
const url = process.env.CAPTURE_URL || "http://localhost:5173/";

const chromeCandidates = [
  "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
  "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
  "C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe",
];

const now = Date.now();

const demoConfig = {
  version: 1,
  hotkeys: { summon: "Alt+Space", direct_modifier: "Ctrl" },
  theme: "light",
  accent: "#14b8a6",
  bindings: [
    { key: "Q", type: "action", path: null, url: null, action: "screenshot", title: "截图" },
    { key: "W", type: "action", path: null, url: null, action: "screenshot_delay", title: "延迟截图" },
    { key: "E", type: "action", path: null, url: null, action: "explorer", title: "资源管理器" },
    { key: "R", type: "action", path: null, url: null, action: "recycle_bin", title: "回收站" },
    { key: "T", type: "action", path: null, url: null, action: "task_manager", title: "任务管理器" },
    { key: "Y", type: "url", path: null, url: "https://github.com/", action: null, title: "GitHub" },
    { key: "A", type: "action", path: null, url: null, action: "settings_apps", title: "应用和功能" },
    { key: "S", type: "action", path: null, url: null, action: "settings_home", title: "设置首页" },
    { key: "D", type: "action", path: null, url: null, action: "draft", title: "草稿" },
    { key: "F", type: "action", path: null, url: null, action: "settings_wifi", title: "WLAN / Wi‑Fi" },
    { key: "G", type: "url", path: null, url: "https://www.bing.com/", action: null, title: "Bing" },
    { key: "Z", type: "action", path: null, url: null, action: "draft", title: "草稿" },
    { key: "X", type: "action", path: null, url: null, action: "calculator", title: "计算器" },
    { key: "C", type: "action", path: null, url: null, action: "clipboard", title: "剪贴历史" },
    { key: "V", type: "action", path: null, url: null, action: "notepad", title: "记事本" },
    { key: "B", type: "action", path: null, url: null, action: "settings_bluetooth", title: "蓝牙" },
    { key: "N", type: "action", path: null, url: null, action: "settings_network", title: "网络" },
    { key: "M", type: "action", path: null, url: null, action: "settings_sound", title: "声音" },
    { key: "1", type: "folder", path: "C:\\Users\\Public\\Documents", url: null, action: null, title: "文档" },
    { key: "2", type: "folder", path: "C:\\Users\\Public\\Pictures", url: null, action: null, title: "图片" },
    { key: "F1", type: "action", path: null, url: null, action: "task_manager", title: "任务管理器" },
    { key: "F2", type: "action", path: null, url: null, action: "control_panel", title: "控制面板" },
  ],
  settings: {
    clipboard_limit: 100,
    screenshot_dir: "",
    launch_on_startup: true,
    panel_always_on_top: true,
    search_scan_dirs: [],
    hide_on_blur: true,
    clipboard_ignore_apps: [
      "1password.exe",
      "bitwarden.exe",
      "keepass.exe",
      "keepassxc.exe",
      "mstsc.exe",
    ],
    clipboard_paste_mode: "auto",
    screenshot_confirm_action: "copy",
  },
};

const recents = [
  {
    kind: "binding",
    title: "截图",
    detail: "截图",
    key: "Q",
    path: null,
    binding_type: "action",
    action: "screenshot",
    launched_at: now - 60_000,
  },
  {
    kind: "binding",
    title: "GitHub",
    detail: "https://github.com/",
    key: "Y",
    path: null,
    binding_type: "url",
    action: null,
    launched_at: now - 120_000,
  },
  {
    kind: "binding",
    title: "剪贴历史",
    detail: "剪贴历史",
    key: "C",
    path: null,
    binding_type: "action",
    action: "clipboard",
    launched_at: now - 180_000,
  },
  {
    kind: "binding",
    title: "草稿",
    detail: "草稿",
    key: "D",
    path: null,
    binding_type: "action",
    action: "draft",
    launched_at: now - 240_000,
  },
  {
    kind: "binding",
    title: "记事本",
    detail: "记事本",
    key: "V",
    path: null,
    binding_type: "action",
    action: "notepad",
    launched_at: now - 300_000,
  },
];

const favorites = [
  recents[1],
  recents[0],
  recents[4],
  {
    kind: "binding",
    title: "文档",
    detail: "C:\\Users\\Public\\Documents",
    key: "1",
    path: "C:\\Users\\Public\\Documents",
    binding_type: "folder",
    action: null,
    launched_at: now - 400_000,
  },
];

const clips = [
  {
    id: "c1",
    kind: "text",
    text: "npm run tauri dev",
    created_at: Math.floor(now / 1000) - 120,
    favorite: true,
    content_hash: "1",
  },
  {
    id: "c2",
    kind: "text",
    text: '{"product":"一点","summon":"Alt+Space"}',
    created_at: Math.floor(now / 1000) - 600,
    favorite: false,
    content_hash: "2",
  },
  {
    id: "c3",
    kind: "text",
    text: "https://github.com/DaQun/one-point",
    created_at: Math.floor(now / 1000) - 1800,
    favorite: false,
    content_hash: "3",
  },
  {
    id: "c4",
    kind: "file",
    text: "C:\\Users\\Public\\Documents\\notes.txt",
    file_paths: ["C:\\Users\\Public\\Documents\\notes.txt"],
    created_at: Math.floor(now / 1000) - 3600,
    favorite: false,
    content_hash: "4",
  },
  {
    id: "c5",
    kind: "text",
    text: "6 * 7 + 8",
    created_at: Math.floor(now / 1000) - 7200,
    favorite: false,
    content_hash: "5",
  },
];

const emptySearchHits = [
  {
    kind: "recent",
    title: "截图",
    subtitle: "键位 Q · 内置操作",
    key: "Q",
    action: "screenshot",
    binding_type: "action",
  },
  {
    kind: "favorite",
    title: "GitHub",
    subtitle: "键位 Y · github.com",
    key: "Y",
    url: "https://github.com/",
    binding_type: "url",
  },
  {
    kind: "recent",
    title: "剪贴历史",
    subtitle: "键位 C · 内置操作",
    key: "C",
    action: "clipboard",
    binding_type: "action",
  },
  {
    kind: "favorite",
    title: "记事本",
    subtitle: "键位 V · 系统工具",
    key: "V",
    action: "notepad",
    binding_type: "action",
  },
  {
    kind: "clip",
    title: "npm run tauri dev",
    subtitle: "剪贴文本",
    clip_id: "c1",
  },
  {
    kind: "action",
    title: "延迟截图",
    subtitle: "3 秒后冻结画面",
    action: "screenshot_delay",
  },
];

function findBrowser() {
  for (const p of chromeCandidates) {
    if (existsSync(p)) return p;
  }
  throw new Error("Chrome / Edge not found");
}

async function shot(page, name) {
  const dest = path.join(outDir, name);
  await page.screenshot({ path: dest, type: "png" });
  console.log("wrote", dest);
}

async function main() {
  await mkdir(outDir, { recursive: true });
  const iconSrc = path.join(root, "src", "assets", "app-icon.png");
  await copyFile(iconSrc, path.join(outDir, "icon.png"));

  const browser = await puppeteer.launch({
    executablePath: findBrowser(),
    headless: true,
    args: ["--disable-gpu", "--hide-scrollbars", "--lang=zh-CN"],
    defaultViewport: { width: 1280, height: 900, deviceScaleFactor: 2 },
  });

  const page = await browser.newPage();
  await page.evaluateOnNewDocument(
    ({ config, recents, favorites, clips, emptySearchHits }) => {
      const callbacks = new Map();
      let nextCb = 1;
      const hotkeyReport = {
        items: [
          { combo: "Alt+Space", kind: "summon", ok: true, note: null, reason: null },
          { combo: "Ctrl+Q", kind: "direct", ok: true, note: null, reason: null },
          { combo: "Ctrl+C", kind: "direct", ok: false, note: "系统保留未注册直达", reason: "reserved" },
          { combo: "Ctrl+V", kind: "direct", ok: false, note: "系统保留未注册直达", reason: "reserved" },
        ],
        conflicts: 2,
      };

      function filterClips(filter, query) {
        const q = String(query || "").trim().toLowerCase();
        return clips.filter((item) => {
          if (filter === "favorite" && !item.favorite) return false;
          if (filter && filter !== "all" && filter !== "favorite" && item.kind !== filter) {
            return false;
          }
          if (!q) return true;
          return (item.text || "").toLowerCase().includes(q);
        });
      }

      function search(query) {
        const q = String(query || "").trim().toLowerCase();
        if (!q) return emptySearchHits;
        const pool = [
          ...emptySearchHits,
          {
            kind: "binding",
            title: "草稿",
            subtitle: "键位 D · 内置操作",
            key: "D",
            action: "draft",
            binding_type: "action",
          },
          {
            kind: "action",
            title: "计算器",
            subtitle: "系统工具",
            action: "calculator",
          },
        ];
        return pool.filter(
          (hit) =>
            hit.title.toLowerCase().includes(q) ||
            (hit.subtitle || "").toLowerCase().includes(q) ||
            (hit.key || "").toLowerCase() === q,
        );
      }

      window.__TAURI_INTERNALS__ = {
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { label: "main" },
        },
        transformCallback(cb, once) {
          const id = nextCb++;
          callbacks.set(id, { cb, once });
          return id;
        },
        unregisterCallback(id) {
          callbacks.delete(id);
        },
        convertFileSrc(filePath) {
          return filePath;
        },
        invoke: async (cmd, args = {}) => {
          switch (cmd) {
            case "get_first_run_seen":
              return true;
            case "get_config":
              return config;
            case "get_recent_launches":
              return recents.slice(0, args.limit ?? 5);
            case "get_favorites":
              return favorites.slice(0, args.limit ?? 12);
            case "unified_search":
              return search(args.query);
            case "refresh_app_index":
              return 42;
            case "list_clips":
              return filterClips(args.filter, args.query);
            case "is_clip_paused":
              return false;
            case "get_draft":
              return { cells: ["6 * 7", "明天站会 10:00", "Alt+Space 唤起"] };
            case "eval_simple_expr": {
              const input = String(args.input || "").replace(/\s+/g, "");
              if (input === "6*7") return "42";
              return null;
            }
            case "save_draft":
              return null;
            case "detect_hotkey_conflicts":
            case "reregister_hotkeys":
              return hotkeyReport;
            case "get_launch_on_startup":
              return true;
            case "plugin:app|version":
              return "0.1.2";
            case "plugin:event|listen":
              return 1;
            case "plugin:event|unlisten":
              return null;
            case "get_file_icon":
            case "get_url_icon":
              throw new Error("no icon in mock");
            case "hide_panel":
            case "drag_main_window":
            case "unregister_all_hotkeys":
            case "apply_panel_always_on_top":
              return null;
            default:
              console.warn("[mock invoke]", cmd, args);
              return null;
          }
        },
      };
    },
    { config: demoConfig, recents, favorites, clips, emptySearchHits },
  );

  await page.emulateMediaFeatures([{ name: "prefers-color-scheme", value: "light" }]);
  await page.goto(url, { waitUntil: "networkidle0", timeout: 60_000 });
  await page.waitForSelector(".kf-keyboard", { timeout: 20_000 });
  await page.waitForSelector(".kf-dock", { timeout: 20_000 });
  await new Promise((r) => setTimeout(r, 600));
  await shot(page, "panel.png");

  await page.click(".kf-topbar__search");
  await page.waitForSelector(".app-search-list", { timeout: 10_000 });
  await new Promise((r) => setTimeout(r, 400));
  await shot(page, "search.png");

  await page.click(".app-search-back");
  await page.waitForSelector(".kf-keyboard", { timeout: 10_000 });
  await page.click('button[title="剪贴板"]');
  await page.waitForSelector(".clipboard-list", { timeout: 10_000 });
  await new Promise((r) => setTimeout(r, 400));
  await shot(page, "clipboard.png");

  await page.click('button[title="设置"]');
  await page.waitForSelector(".settings-page", { timeout: 10_000 });
  await page.waitForSelector(".hotkey-check", { timeout: 10_000 });
  await new Promise((r) => setTimeout(r, 400));
  await shot(page, "settings.png");

  await browser.close();
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
