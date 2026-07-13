# 浮光 Windows V1 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在 Windows 上交付浮光 V1：Ctrl+Space 启动器 + 键位绑定直达 + 剪贴历史 + 选区截图（半套）+ 草稿，本机常驻、可配置迁移。

**Architecture:** Tauri 2 桌面壳 + React/TypeScript 前端。Rust 侧拆 `fugang-core`（绑定/配置/热键策略纯逻辑）、`fugang-shell`（单实例/托盘/热键注册/开机启动）、`fugang-clip`、`fugang-shot`；UI 只通过 Tauri commands/events 访问系统能力。内置操作统一 `execute_action(action_id)`。

**Tech Stack:** Tauri 2, Rust 2021, React 18, TypeScript, Vite, SQLite (`rusqlite` 或 `tauri-plugin-sql`), `global-hotkey` / Win32, `arboard` + Win32 剪贴板监听, 截图用 `screenshots` 或 Win32 DXGI/GDI, 安装包 NSIS。

**Spec:** `docs/superpowers/specs/2026-07-13-fugang-windows-v1-design.md`

## Global Constraints

- 产品显示名：**浮光**；互斥体/单实例名：`FuGuang.Windows`；配置目录：`%APPDATA%\FuGuang\`
- 默认唤起键：`Ctrl+Space`；默认直达修饰键：`Ctrl`；两者均可在设置中修改
- V1 内置 action 仅：`clipboard` | `screenshot` | `draft`
- 绑定类型仅：`app` | `folder` | `url` | `action`
- 截图标注仅：矩形、箭头、文字、马赛克；禁止长截图/OCR/翻译/录屏
- 本机优先、无账号、无广告；不要求管理员安装
- 剪贴历史默认上限 **100** 条；导出配置 **不含** 剪贴板大图二进制
- 一键贴回失败必须降级提示「已复制，请手动粘贴」，禁止静默失败
- UI 文案中文；代码标识符英文
- 测试：纯逻辑用 `cargo test`；UI/系统能力用手动验收清单（每里程碑末）
- 频繁提交；每个 Task 结束至少一次 commit

---

## File Structure (lock-in)

```
one-point/
├── docs/superpowers/specs/2026-07-13-fugang-windows-v1-design.md
├── docs/superpowers/plans/2026-07-13-fugang-windows-v1.md
├── package.json                          # workspace root scripts
├── src/                                  # React frontend
│   ├── main.tsx
│   ├── App.tsx                           # 路由：panel | settings | clipboard | draft | first-run
│   ├── styles/global.css
│   ├── lib/
│   │   ├── tauri.ts                      # invoke 封装
│   │   ├── keys.ts                       # 默认键位表 KEY_LAYOUT
│   │   └── types.ts                      # 与 Rust 对齐的 TS 类型
│   ├── components/
│   │   ├── KeyGrid.tsx
│   │   ├── KeyCell.tsx
│   │   ├── BindWizard.tsx
│   │   ├── AppSearch.tsx
│   │   ├── ClipboardPanel.tsx
│   │   ├── DraftPanel.tsx
│   │   ├── ScreenshotOverlay.tsx         # 选区（若用前端窗）
│   │   ├── AnnotateCanvas.tsx
│   │   └── TrayBootstrap.tsx             # 监听事件
│   └── pages/
│       ├── PanelPage.tsx
│       ├── SettingsPage.tsx
│       └── FirstRunPage.tsx
├── src-tauri/
│   ├── Cargo.toml                        # workspace 或单 crate 带 modules
│   ├── tauri.conf.json
│   ├── capabilities/default.json
│   ├── icons/
│   └── src/
│       ├── main.rs
│       ├── lib.rs                        # 注册 commands、插件、状态
│       ├── commands/
│       │   ├── mod.rs
│       │   ├── config_cmd.rs
│       │   ├── bind_cmd.rs
│       │   ├── launch_cmd.rs
│       │   ├── hotkey_cmd.rs
│       │   ├── clip_cmd.rs
│       │   ├── shot_cmd.rs
│       │   ├── draft_cmd.rs
│       │   └── app_index_cmd.rs
│       ├── core/                         # fugang-core 逻辑（可先内联模块）
│       │   ├── mod.rs
│       │   ├── model.rs                  # Binding, ActionId, AppConfig
│       │   ├── keys.rs                   # 默认键位
│       │   ├── hotkey_parse.rs           # 解析 Ctrl+Space
│       │   ├── config_io.rs              # 读写 %APPDATA%\FuGuang\config.json
│       │   └── expr.rs                   # 草稿算式
│       ├── shell/
│       │   ├── mod.rs
│       │   ├── single_instance.rs
│       │   ├── tray.rs
│       │   ├── hotkeys.rs
│       │   └── startup.rs
│       ├── clip/
│       │   ├── mod.rs
│       │   ├── watcher.rs
│       │   ├── store.rs
│       │   └── paste.rs
│       ├── shot/
│       │   ├── mod.rs
│       │   ├── capture.rs
│       │   └── save.rs
│       └── app_index/
│           ├── mod.rs
│           └── scan.rs
└── README.md
```

**Window 策略（实现锁定）：**

| 窗口 label | 用途 |
|------------|------|
| `main` | 启动器面板（无时显示，失焦可隐藏） |
| `settings` | 设置（可选独立窗或 main 内路由） |
| `clipboard` | 剪贴历史（可与 main 同窗切换 view） |
| `draft` | 草稿 |
| `screenshot` | 全屏透明选区 + 标注（始终置顶） |

V1 为减少复杂度：**优先单 `main` 窗口多 view 切换** + 独立 `screenshot` 全屏窗；`settings`/`clipboard`/`draft` 作为 main 内路由。托盘与热键控制 main 显隐。

---

### Task 1: 脚手架 — Tauri 2 + React + 核心模型测试

**Files:**
- Create: 整个 `package.json`, `vite.config.ts`, `tsconfig.json`, `index.html`, `src/*` 最小入口
- Create: `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `src-tauri/src/main.rs`, `src-tauri/src/lib.rs`
- Create: `src-tauri/src/core/model.rs`, `keys.rs`, `mod.rs`
- Create: `src-tauri/src/core/model_tests` 内嵌于 `model.rs` 或 `tests/core_model.rs`
- Create: `README.md`

**Interfaces:**
- Produces:
  - `BindingType`: `App | Folder | Url | Action`
  - `ActionId`: `Clipboard | Screenshot | Draft`
  - `Binding { key: String, binding_type, path: Option<String>, url: Option<String>, action: Option<ActionId>, title: String }`
  - `HotkeySettings { summon: String, direct_modifier: String }` 默认 `"Ctrl+Space"`, `"Ctrl"`
  - `AppConfig { version: u32, hotkeys, theme, bindings: Vec<Binding>, settings: GeneralSettings }`
  - `AppConfig::default_v1() -> AppConfig`
  - `KEY_LAYOUT: &[&str]` — 键位顺序，含 `A`–`Z`, `0`–`9`, `-`, `=`

- [ ] **Step 1: 初始化项目**

在仓库根目录执行（Windows PowerShell）：

```powershell
# 若未装: cargo install create-tauri-app
npm create tauri-app@latest . -- --template react-ts --manager npm --yes
```

若目录非空导致失败：手动创建等价结构（`package.json` 依赖 `@tauri-apps/api`, `@tauri-apps/plugin-shell`, `react`, `react-dom`；devDependencies `@tauri-apps/cli`, `vite`, `typescript`, `@vitejs/plugin-react`）。

确保 `src-tauri/tauri.conf.json` 中：

```json
{
  "productName": "浮光",
  "identifier": "me.vkr.fugang",
  "app": {
    "windows": [
      {
        "label": "main",
        "title": "浮光",
        "width": 720,
        "height": 480,
        "resizable": false,
        "decorations": false,
        "visible": false,
        "center": true,
        "alwaysOnTop": true,
        "skipTaskbar": true
      }
    ]
  }
}
```

- [ ] **Step 2: 写入核心模型与失败测试**

`src-tauri/src/core/model.rs`:

```rust
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BindingType {
    App,
    Folder,
    Url,
    Action,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ActionId {
    Clipboard,
    Screenshot,
    Draft,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Binding {
    pub key: String,
    #[serde(rename = "type")]
    pub binding_type: BindingType,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub action: Option<ActionId>,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HotkeySettings {
    pub summon: String,
    pub direct_modifier: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GeneralSettings {
    pub clipboard_limit: u32,
    pub screenshot_dir: String,
    pub launch_on_startup: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppConfig {
    pub version: u32,
    pub hotkeys: HotkeySettings,
    pub theme: String,
    pub bindings: Vec<Binding>,
    pub settings: GeneralSettings,
}

impl AppConfig {
    pub fn default_v1() -> Self {
        Self {
            version: 1,
            hotkeys: HotkeySettings {
                summon: "Ctrl+Space".into(),
                direct_modifier: "Ctrl".into(),
            },
            theme: "system".into(),
            bindings: vec![],
            settings: GeneralSettings {
                clipboard_limit: 100,
                screenshot_dir: String::new(),
                launch_on_startup: false,
            },
        }
    }

    pub fn binding_for_key(&self, key: &str) -> Option<&Binding> {
        let k = key.to_uppercase();
        self.bindings.iter().find(|b| b.key.to_uppercase() == k)
    }

    pub fn upsert_binding(&mut self, binding: Binding) {
        let k = binding.key.to_uppercase();
        if let Some(existing) = self.bindings.iter_mut().find(|b| b.key.to_uppercase() == k) {
            *existing = binding;
        } else {
            self.bindings.push(binding);
        }
    }

    pub fn remove_binding(&mut self, key: &str) {
        let k = key.to_uppercase();
        self.bindings.retain(|b| b.key.to_uppercase() != k);
    }

    pub fn swap_bindings(&mut self, key_a: &str, key_b: &str) {
        let a = key_a.to_uppercase();
        let b = key_b.to_uppercase();
        let mut bind_a = None;
        let mut bind_b = None;
        for bdg in &self.bindings {
            if bdg.key.to_uppercase() == a {
                bind_a = Some(bdg.clone());
            }
            if bdg.key.to_uppercase() == b {
                bind_b = Some(bdg.clone());
            }
        }
        self.remove_binding(&a);
        self.remove_binding(&b);
        if let Some(mut x) = bind_a {
            x.key = b.clone();
            self.bindings.push(x);
        }
        if let Some(mut y) = bind_b {
            y.key = a;
            self.bindings.push(y);
        }
    }
}

pub const KEY_LAYOUT: &[&str] = &[
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "=",
    "Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P",
    "A", "S", "D", "F", "G", "H", "J", "K", "L",
    "Z", "X", "C", "V", "B", "N", "M",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_summon_is_ctrl_space() {
        let c = AppConfig::default_v1();
        assert_eq!(c.hotkeys.summon, "Ctrl+Space");
        assert_eq!(c.hotkeys.direct_modifier, "Ctrl");
        assert_eq!(c.settings.clipboard_limit, 100);
    }

    #[test]
    fn upsert_and_find_binding_case_insensitive() {
        let mut c = AppConfig::default_v1();
        c.upsert_binding(Binding {
            key: "c".into(),
            binding_type: BindingType::Action,
            path: None,
            url: None,
            action: Some(ActionId::Clipboard),
            title: "剪贴".into(),
        });
        assert!(c.binding_for_key("C").is_some());
        assert_eq!(c.binding_for_key("C").unwrap().title, "剪贴");
    }

    #[test]
    fn swap_bindings_exchanges_keys() {
        let mut c = AppConfig::default_v1();
        c.upsert_binding(Binding {
            key: "A".into(),
            binding_type: BindingType::Url,
            path: None,
            url: Some("https://a.test".into()),
            action: None,
            title: "A".into(),
        });
        c.upsert_binding(Binding {
            key: "B".into(),
            binding_type: BindingType::Url,
            path: None,
            url: Some("https://b.test".into()),
            action: None,
            title: "B".into(),
        });
        c.swap_bindings("A", "B");
        assert_eq!(c.binding_for_key("A").unwrap().url.as_deref(), Some("https://b.test"));
        assert_eq!(c.binding_for_key("B").unwrap().url.as_deref(), Some("https://a.test"));
    }
}
```

在 `lib.rs` / `core/mod.rs` 中 `pub mod model;`。

- [ ] **Step 3: 跑测试确认通过**

```powershell
cd src-tauri; cargo test default_summon_is_ctrl_space upsert_and_find_binding_case_insensitive swap_bindings_exchanges_keys -- --nocapture
```

Expected: 3 passed

- [ ] **Step 4: 前端最小类型对齐**

`src/lib/types.ts` 导出与 JSON 一致的 TypeScript 接口（`Binding`, `AppConfig` 等）。`src/lib/keys.ts` 导出相同 `KEY_LAYOUT` 数组。

- [ ] **Step 5: Commit**

```powershell
git add -A
git commit -m "chore: scaffold Tauri app and core AppConfig model"
```

---

### Task 2: 配置读写（%APPDATA%\FuGuang）

**Files:**
- Create: `src-tauri/src/core/config_io.rs`
- Create: `src-tauri/src/commands/config_cmd.rs`
- Modify: `src-tauri/src/lib.rs` — 注册 command、`AppState`

**Interfaces:**
- Produces:
  - `fn config_dir() -> PathBuf` → `%APPDATA%\FuGuang`
  - `fn config_path() -> PathBuf` → `...\config.json`
  - `fn load_config() -> Result<AppConfig, String>`
  - `fn save_config(cfg: &AppConfig) -> Result<(), String>`
  - `fn export_config_json(cfg: &AppConfig) -> Result<String, String>`
  - `fn import_config_json(json: &str) -> Result<AppConfig, String>` — 校验 `version >= 1`，未知字段 serde 默认忽略
  - Tauri: `get_config`, `save_config`, `export_config`, `import_config`

- [ ] **Step 1: 写 `import_config_json` 单测（无效 JSON / 缺 version 失败）**

```rust
#[test]
fn import_rejects_invalid_json() {
    assert!(import_config_json("not-json").is_err());
}

#[test]
fn import_roundtrip_preserves_bindings() {
    let mut c = AppConfig::default_v1();
    c.upsert_binding(Binding {
        key: "G".into(),
        binding_type: BindingType::Url,
        path: None,
        url: Some("https://fg.vkr.me".into()),
        action: None,
        title: "浮光".into(),
    });
    let json = export_config_json(&c).unwrap();
    let back = import_config_json(&json).unwrap();
    assert_eq!(back.binding_for_key("G").unwrap().url.as_deref(), Some("https://fg.vkr.me"));
}
```

- [ ] **Step 2: 实现 `config_io.rs`**

使用 `dirs::data_dir()` 或 `std::env::var("APPDATA")` 拼接 `FuGuang`。目录不存在则 `create_dir_all`。文件不存在则 `default_v1` 并保存。

- [ ] **Step 3: `cargo test` 通过后注册 commands**

```rust
#[tauri::command]
fn get_config(state: State<AppState>) -> Result<AppConfig, String> {
    Ok(state.config.lock().map_err(|e| e.to_string())?.clone())
}
```

`AppState { config: Mutex<AppConfig> }` 启动时 `load_config()`。

- [ ] **Step 4: Commit**

```powershell
git commit -am "feat: load/save/import/export AppConfig under APPDATA/FuGuang"
```

---

### Task 3: 执行绑定 — 打开 App / 文件夹 / URL / action 分发

**Files:**
- Create: `src-tauri/src/commands/launch_cmd.rs`
- Create: `src-tauri/src/commands/bind_cmd.rs`
- Modify: `src-tauri/src/core/model.rs` 如需校验函数

**Interfaces:**
- Produces:
  - `fn validate_binding(b: &Binding) -> Result<(), String>`
  - `execute_binding(key: String) -> Result<(), String>` — 查 config 后执行
  - `execute_action(action: ActionId) -> Result<(), String>` — V1: 仅 emit 前端事件或开对应 view（截图后续 Task 接真逻辑）
  - `set_binding(binding: Binding)`, `remove_binding(key)`, `swap_bindings(a, b)` — 改内存 + `save_config`
  - 事件：`navigate` payload `{ view: "clipboard" | "screenshot" | "draft" | "panel" }`

- [ ] **Step 1: `validate_binding` 测试**

```rust
#[test]
fn action_binding_requires_action_id() {
    let b = Binding {
        key: "X".into(),
        binding_type: BindingType::Action,
        path: None,
        url: None,
        action: None,
        title: "bad".into(),
    };
    assert!(validate_binding(&b).is_err());
}

#[test]
fn url_binding_requires_http() {
    let b = Binding {
        key: "U".into(),
        binding_type: BindingType::Url,
        path: None,
        url: Some("ftp://x".into()),
        action: None,
        title: "u".into(),
    };
    // V1: 允许 http/https 与可选其它；至少拒绝空 url
    assert!(validate_binding(&Binding {
        key: "U".into(),
        binding_type: BindingType::Url,
        path: None,
        url: None,
        action: None,
        title: "u".into(),
    }).is_err());
}
```

- [ ] **Step 2: 实现执行**

- `app`: `std::process::Command::new(&path).spawn()` 或 `open::that(path)`；路径不存在返回中文错误  
- `folder`: `open::that(path)`  
- `url`: `open::that(url)`  
- `action`: `app.emit("navigate", view)`  

依赖：`open` crate。

- [ ] **Step 3: 手动烟测命令**（devtools invoke）后 Commit

```powershell
git commit -am "feat: execute bindings for app/folder/url/action"
```

---

### Task 4: 全局热键 — Ctrl+Space 唤起 + Ctrl+键直达

**Files:**
- Create: `src-tauri/src/core/hotkey_parse.rs`
- Create: `src-tauri/src/shell/hotkeys.rs`
- Create: `src-tauri/src/commands/hotkey_cmd.rs`
- Modify: `lib.rs` 启动注册；`main` 窗口 show/hide/focus

**Interfaces:**
- Produces:
  - `parse_hotkey(s: &str) -> Result<(Modifiers, Code), String>` 支持 `Ctrl+Space`, `Ctrl+A`, `Alt+Space` 等
  - `HotkeyManager::register_all(&AppConfig) -> Result<(), String>`
  - `HotkeyManager::unregister_all()`
  - Command: `reregister_hotkeys() -> Result<(), String>`
  - Command: `set_hotkeys(summon, direct_modifier) -> Result<(), String>` — 保存并重注册；失败返回错误且不留下半注册状态（先 unregister 再 register，失败则 load 旧配置重试）
  - 行为：summon → show+focus main，view=panel；direct key（已绑定）→ `execute_binding` 且不显示面板（除非 action 需要 UI）

- [ ] **Step 1: 解析测试**

```rust
#[test]
fn parse_ctrl_space() {
    let (m, c) = parse_hotkey("Ctrl+Space").unwrap();
    assert!(m.ctrl());
    // c 为 Space
}

#[test]
fn parse_rejects_empty() {
    assert!(parse_hotkey("").is_err());
}
```

- [ ] **Step 2: 实现解析与注册**

使用 crate `global-hotkey`（或 Tauri 2 global shortcut plugin）。Windows 上：

- 注册 summon：`Ctrl+Space`
- 对每个 `binding.key` 注册 `direct_modifier + key`（若与 summon 完全相同则跳过，避免双绑）
- 回调在主线程通过 `app_handle` 执行

注册失败：返回 `"热键注册失败：{summon}。可能与输入法或其他软件冲突，请在设置中修改。"`

- [ ] **Step 3: 窗口显隐**

```rust
fn show_panel(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.set_focus();
        let _ = app.emit("navigate", serde_json::json!({ "view": "panel" }));
    }
}

fn hide_panel(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
}
```

面板 `Esc` 或失焦：前端调用 `hide_panel` command。

- [ ] **Step 4: 手动验收**

1. 运行 `npm run tauri dev`  
2. `Ctrl+Space` 显示面板  
3. 绑定测试 URL 到 `G` 后 `Ctrl+G` 打开浏览器  
4. 故意设冲突热键时看到中文错误  

- [ ] **Step 5: Commit**

```powershell
git commit -am "feat: global hotkeys summon panel and direct bindings"
```

---

### Task 5: 托盘、单实例、首次启动提示

**Files:**
- Create: `src-tauri/src/shell/tray.rs`
- Create: `src-tauri/src/shell/single_instance.rs`
- Create: `src/pages/FirstRunPage.tsx`
- Modify: `tauri.conf.json` tray icon

**Interfaces:**
- Produces: 托盘菜单 — 显示面板、设置、重新注册热键、退出  
- 单实例：第二次启动聚焦已有实例并 show panel  
- `first_run_seen` 存在 `%APPDATA%\FuGuang\state.json`；首次显示提示条：「默认 Ctrl+Space 可能与输入法冲突，可在设置修改」

- [ ] **Step 1: 实现单实例**（`tauri-plugin-single-instance` 或命名互斥体 `FuGuang.Windows`）

- [ ] **Step 2: 托盘**

菜单项调用与热键相同的 show/settings/reregister/exit。

- [ ] **Step 3: First-run 前端横幅**，可关闭并 `set_first_run_seen`

- [ ] **Step 4: Commit**

```powershell
git commit -am "feat: tray, single instance, first-run hotkey hint"
```

---

### Task 6: 启动器 UI — 键位网格、绑定向导、拖拽交换

**Files:**
- Create: `src/pages/PanelPage.tsx`, `src/components/KeyGrid.tsx`, `src/components/KeyCell.tsx`, `src/components/BindWizard.tsx`
- Modify: `src/App.tsx` 监听 `navigate`、键盘

**Interfaces:**
- Consumes: `get_config`, `set_binding`, `remove_binding`, `swap_bindings`, `execute_binding`, `hide_panel`
- Produces: 可用的主面板 UX

- [ ] **Step 1: KeyGrid 渲染 `KEY_LAYOUT`**

- 空键：显示键名  
- 已绑定：显示 `title` 截断  
- 左键：有绑定则 `execute_binding`；无则打开 BindWizard  
- 右键菜单：打开 / 重绑 / 删除  
- 拖拽：`onDrop` → `swap_bindings(from, to)` 并刷新  

- [ ] **Step 2: BindWizard**

步骤：选类型 App|Folder|Url|Action →  
- App/Folder: `@tauri-apps/plugin-dialog` 选文件/目录  
- Url: input  
- Action: 三选一 剪贴/截图/草稿  

确认 → `set_binding` → 关闭向导。

- [ ] **Step 3: 面板快捷键**

- 字母/数字：若未在输入框，执行对应绑定或打开向导  
- `Space`：进入搜索模式（Task 7）  
- `Esc`：搜索中则退回网格，否则 `hide_panel`  
- `Tab`：切换 `document.documentElement` 的 `data-theme` light/dark  

- [ ] **Step 4: 样式** — 深浅色、圆角卡片、无系统标题栏时自绘拖拽区（可选）

- [ ] **Step 5: 手动验收绑定 3 App + 文件夹 + URL 后 Commit**

```powershell
git commit -am "feat: launcher key grid and bind wizard"
```

---

### Task 7: 应用搜索（Space）

**Files:**
- Create: `src-tauri/src/app_index/scan.rs`, `mod.rs`
- Create: `src-tauri/src/commands/app_index_cmd.rs`
- Create: `src/components/AppSearch.tsx`

**Interfaces:**
- Produces:
  - `AppEntry { name: String, path: String, keywords: String }`
  - `scan_apps() -> Vec<AppEntry>` — 扫描  
    `%APPDATA%\Microsoft\Windows\Start Menu\Programs`  
    `%ProgramData%\Microsoft\Windows\Start Menu\Programs`  
    递归 `.lnk` / `.exe`（.lnk 用简单解析或 `windows` crate；V1 可先只索引 `.lnk` 显示名 + 目标路径若可解析，否则 open lnk 路径）
  - `search_apps(query: String) -> Vec<AppEntry>` — 子串匹配 name/path；拼音首字母：V1 用静态映射常见汉字或 crate `pinyin` 对 name 生成首字母串再匹配
  - 缓存：内存 + 可选 `%APPDATA%\FuGuang\app_index.json`，启动后异步刷新

- [ ] **Step 1: `search_apps` 过滤单测（内存列表）**

```rust
#[test]
fn search_matches_substring() {
    let apps = vec![AppEntry { name: "Visual Studio Code".into(), path: "C:/code.exe".into(), keywords: "vscode".into() }];
    let r = filter_apps(&apps, "code");
    assert_eq!(r.len(), 1);
}
```

- [ ] **Step 2: 实现扫描 + command `search_apps` / `refresh_app_index`**

- [ ] **Step 3: AppSearch UI**

- 输入框 autofocus  
- 列表展示最多 10 条  
- `Enter` 启动第一条（或高亮条）`Command::new(path)` / `execute` app path  
- `Esc` 回网格  

- [ ] **Step 4: Commit**

```powershell
git commit -am "feat: Space app search from Start Menu index"
```

---

### Task 8: 设置页 — 热键、主题、路径、开机启动、导入导出

**Files:**
- Create: `src/pages/SettingsPage.tsx`
- Create: `src-tauri/src/shell/startup.rs`
- Modify: config commands

**Interfaces:**
- Produces:
  - `set_launch_on_startup(enabled: bool) -> Result<(), String>` — 写  
    `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 值名 `FuGuang`，数据为当前 exe 路径  
  - UI：修改 summon / direct_modifier → `set_hotkeys`  
  - 截图目录选择  
  - clipboard_limit number  
  - 导出：保存 JSON 到用户选择路径  
  - 导入：读文件 → `import_config` → 重注册热键  
  - 「重新注册热键」按钮  
  - 冲突提示静态文案：输入法、PowerToys Run、其它启动器  

- [ ] **Step 1: 实现 startup registry 读写（Windows `winreg` crate）**

- [ ] **Step 2: Settings UI 绑定所有 GeneralSettings + HotkeySettings**

- [ ] **Step 3: 手动验收导入导出往返后 Commit**

```powershell
git commit -am "feat: settings page with hotkeys startup import export"
```

---

### Task 9: 剪贴板历史 — 监听、存储、列表 API

**Files:**
- Create: `src-tauri/src/clip/store.rs`, `watcher.rs`, `mod.rs`
- Create: `src-tauri/src/commands/clip_cmd.rs`

**Interfaces:**
- Produces:
  - `ClipKind`: `Text | Image | File`
  - `ClipItem { id: String, kind, text: Option<String>, image_path: Option<String>, file_paths: Option<Vec<String>>, created_at: i64, favorite: bool }`
  - 存储目录：`%APPDATA%\FuGuang\clipboard\` 图片文件 + `clipboard.json` 或 SQLite `clipboard.db`
  - `ClipStore::push_text`, `push_image_png_bytes`, `push_files`
  - 去重：与最新一条 text/hash 相同则跳过
  - 超限：删除最旧 `favorite == false`
  - Commands: `list_clips(filter, query)`, `toggle_favorite(id)`, `delete_clip(id)`, `clear_clips`, `set_clip_paused(bool)`, `copy_clip_to_clipboard(id)`
  - Event: `clipboard-updated`

- [ ] **Step 1: store 单元测试（内存或 tempfile）**

```rust
#[test]
fn evicts_oldest_non_favorite() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = ClipStore::open(dir.path(), 2).unwrap();
    store.push_text("a").unwrap();
    store.push_text("b").unwrap();
    store.toggle_favorite(&store.list_all()[0].id).unwrap(); // favorite "b" if newest first — 按实现调整
    store.push_text("c").unwrap();
    // 断言非收藏的旧条被删，收藏保留
}
```

- [ ] **Step 2: 实现 watcher**

轮询或 Win32 `AddClipboardFormatListener`（推荐）。忽略来自本程序 `copy_clip` 的回声（设 `ignore_next` 标志）。

- [ ] **Step 3: 启动时在 `lib.rs` setup 中启动 watcher 线程，`app.emit("clipboard-updated")`**

- [ ] **Step 4: Commit**

```powershell
git commit -am "feat: clipboard history store and watcher"
```

---

### Task 10: 剪贴板 UI + 一键贴回

**Files:**
- Create: `src/components/ClipboardPanel.tsx`
- Create: `src-tauri/src/clip/paste.rs`

**Interfaces:**
- Produces:
  - `paste_clip(id: String) -> Result<PasteResult, String>`  
    `PasteResult { mode: "pasted" | "copied_only", message: String }`
  - 流程：记录当前前台 HWND → `copy_clip_to_clipboard` → 恢复前台 → `SendInput` Ctrl+V → 失败则 `copied_only` + message「已复制，请手动粘贴」

- [ ] **Step 1: ClipboardPanel UI**

筛选 chips：全部/文本/图片/文件/收藏；搜索框；列表项点击默认 `paste_clip`（或复制）；收藏星标；暂停记录开关。

- [ ] **Step 2: 绑定 action `clipboard` → navigate clipboard view**

- [ ] **Step 3: 手动验收文本+图片历史与贴回降级**

- [ ] **Step 4: Commit**

```powershell
git commit -am "feat: clipboard panel and paste-back with fallback"
```

---

### Task 11: 截图 — 选区捕获 + 复制/保存

**Files:**
- Create: `src-tauri/src/shot/capture.rs`, `save.rs`, `mod.rs`
- Create: `src-tauri/src/commands/shot_cmd.rs`
- Create: `src/components/ScreenshotOverlay.tsx`（或第二 webview 窗口）
- Modify: `tauri.conf.json` 增加 `screenshot` 窗口：全屏、透明、无边框、alwaysOnTop

**Interfaces:**
- Produces:
  - `start_screenshot() -> Result<(), String>` — 显示截图窗、隐藏 main
  - `capture_region(x, y, w, h, monitor_index) -> Result<String, String>` — 返回临时 PNG 路径  
  - `save_screenshot(temp_path, dest_dir?) -> Result<String, String>` — 默认目录：配置 `screenshot_dir` 或 `Pictures/浮光截图`
  - `copy_image_file_to_clipboard(path) -> Result<(), String>`
  - `cancel_screenshot()`

- [ ] **Step 1: 实现区域截屏（主屏先跑通）**

使用 `screenshots` crate 或 WinGDI。坐标注意 DPI：用物理像素捕获。

- [ ] **Step 2: 前端选区遮罩**

全屏半透明；拖拽矩形；`Esc` 取消；松手后进入预览条：复制 / 保存 / 标注 / 关闭。

- [ ] **Step 3: action `screenshot` 与热键直达接通**

- [ ] **Step 4: 手动验收主屏 100% 与 150% DPI**

- [ ] **Step 5: Commit**

```powershell
git commit -am "feat: region screenshot copy and save"
```

---

### Task 12: 截图标注 — 矩形、箭头、文字、马赛克

**Files:**
- Create: `src/components/AnnotateCanvas.tsx`

**Interfaces:**
- Consumes: 截图 PNG 路径（`convertFileSrc` 显示）
- Produces: 导出标注后 PNG 到 temp → 复用 `copy_image_file_to_clipboard` / `save_screenshot`
- 工具：`rect | arrow | text | mosaic`；撤销栈（最多 30 步）

- [ ] **Step 1: Canvas 绘制**

- 底图 `drawImage`  
- 矩形：stroke  
- 箭头：线 + 三角头  
- 文字：点击出现 input，确定后 fillText  
- 马赛克：选区 pixelate（取 imageData 块平均）  

- [ ] **Step 2: 导出 `canvas.toBlob` → 写临时文件 via command `write_temp_png(bytes)`**

- [ ] **Step 3: 预览条流程：截图 → 标注 → 复制/保存**

- [ ] **Step 4: Commit**

```powershell
git commit -am "feat: screenshot annotate rect arrow text mosaic"
```

---

### Task 13: 草稿 — 分格 + 算式

**Files:**
- Create: `src-tauri/src/core/expr.rs`
- Create: `src-tauri/src/commands/draft_cmd.rs`
- Create: `src/components/DraftPanel.tsx`

**Interfaces:**
- Produces:
  - `eval_simple_expr(input: &str) -> Option<String>` — 仅支持数字与 `+ - * / ( )`，空格可忽略；不安全表达式返回 None
  - 草稿持久化：`%APPDATA%\FuGuang\draft.json` — `{ cells: string[] }`
  - Commands: `get_draft`, `save_draft(cells: Vec<String>)`
  - UI：`Enter` 复制当前格（若有算式结果可复制结果）并新增空格；`Shift+Enter` 换行

- [ ] **Step 1: 算式测试**

```rust
#[test]
fn eval_basic() {
    assert_eq!(eval_simple_expr("1+2*3").as_deref(), Some("7")); // 或 9 若左到右——锁定：使用合理优先级 * / 先于 + -
}

#[test]
fn eval_rejects_letters() {
    assert!(eval_simple_expr("1+abc").is_none());
}
```

实现小型递归下降或用 `meval` crate（若加依赖则锁定版本）。

- [ ] **Step 2: Draft UI + action 导航**

- [ ] **Step 3: Commit**

```powershell
git commit -am "feat: draft cells with simple expression eval"
```

---

### Task 14: 打磨、安装包、验收清单

**Files:**
- Modify: `README.md` 安装与默认热键说明
- Modify: `tauri.conf.json` bundle NSIS
- Create: `docs/superpowers/plans/v1-qa-checklist.md`（可选，或写入 README）

- [ ] **Step 1: 处理面板失焦隐藏、截图时隐藏主面板、动作完成后焦点合理**

- [ ] **Step 2: 错误文案统一中文；热键失败可从托盘重注册**

- [ ] **Step 3: 配置 `bundle.active` / NSIS，构建**

```powershell
npm run tauri build
```

Expected: 生成安装包于 `src-tauri/target/release/bundle/`

- [ ] **Step 4: 按规格 §3.2 六条验收全部勾选**

1. 默认 Ctrl+Space 呼出；可改键  
2. 3 App + 文件夹 + 网页直达  
3. 剪贴文本/图片搜索筛选贴回  
4. 截图标注复制保存  
5. 配置导出导入恢复  
6. 托盘 + 可选开机启动，主路径无崩  

- [ ] **Step 5: 最终 Commit**

```powershell
git commit -am "chore: release polish, NSIS bundle, QA pass notes"
```

---

## Spec Coverage Checklist

| 规格要求 | Task |
|----------|------|
| Ctrl+Space 默认唤起 | 1, 4 |
| 直达修饰键 + 绑定 | 3, 4 |
| App/Folder/Url/Action 绑定 | 3, 6 |
| 键位网格/拖拽/右键 | 6 |
| Space 搜应用 | 7 |
| 托盘/开机/导入导出 | 5, 8 |
| 首次热键冲突提示 + 重注册 | 4, 5, 8 |
| 剪贴历史+筛选搜索+收藏 | 9, 10 |
| 贴回降级文案 | 10 |
| 选区截图复制保存 | 11 |
| 四类标注 | 12 |
| 草稿分格算式 | 13 |
| 非目标未列入任务 | — 已排除录屏/OCR/翻译等 |
| %APPDATA%\FuGuang | 2 |
| 验收 6 条 | 14 |

## Type / Name Consistency

- `ActionId`: `Clipboard | Screenshot | Draft`（serde `clipboard` 等 snake_case）
- `BindingType`: `App | Folder | Url | Action`
- Config 字段：`hotkeys.summon`, `hotkeys.direct_modifier`, `settings.clipboard_limit`, `settings.screenshot_dir`, `settings.launch_on_startup`
- 事件：`navigate` `{ view }`, `clipboard-updated`
- Commands 使用 snake_case：`get_config`, `set_binding`, `execute_binding`, `reregister_hotkeys`, `list_clips`, `paste_clip`, `start_screenshot`

---

## Execution Handoff

Plan complete and saved to `docs/superpowers/plans/2026-07-13-fugang-windows-v1.md`.

**两种执行方式：**

1. **Subagent-Driven（推荐）** — 每任务新开子代理，任务间审查，迭代快  
2. **Inline Execution** — 本会话按 executing-plans 连续推进，设检查点  

你更想用哪一种？确认后从 **Task 1** 开始实现。
