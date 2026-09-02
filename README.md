# 一点 (OnePoint)

Windows V1 启动器：`Alt+Space` 唤起 + 键位绑定直达 + 剪贴历史 + 选区截图标注 + 草稿。

## 功能

| 能力 | 说明 |
|------|------|
| **面板唤起** | 默认 `Alt+Space` 显示启动器；出现在光标所在显示器正中；`Esc` 隐藏 |
| **键位绑定** | 网格绑定 App / 文件夹 / 网页 / 内置操作；拖拽交换；右键菜单 |
| **直达热键** | 默认修饰键 `Ctrl` + 已绑定键，不弹面板直接执行 |
| **统一搜索** | 面板内 `Space`：应用 / 键位 / 收藏 / 最近 / 内置操作 / 剪贴文本；拼音与最近使用排序；空查询显示最近+收藏 |
| **剪贴历史** | 文本与图片历史、搜索筛选、收藏、贴回（失败则「已复制」） |
| **选区截图** | 全屏选区 → 矩形/箭头/文字/马赛克标注 → 复制或保存 |
| **草稿** | 多单元格草稿，简单算式求值，Enter 复制 |
| **托盘常驻** | 显示面板 / 设置 / 重新注册热键 / 退出 |
| **开机启动** | 设置中可选（HKCU Run） |
| **配置迁移** | 设置页导出 / 导入 `config.json` |

## 默认热键

| 项 | 默认值 |
|----|--------|
| 唤起面板 | **`Alt+Space`** |
| 直达修饰键 | **`Ctrl`**（即 `Ctrl+A`… 触发已绑定键） |

可在 **设置** 中修改。若注册失败，托盘菜单可选 **重新注册热键**。

已有安装若 `config.json` 里仍是 `Ctrl+Space`，不会自动改写，请在设置里重新录制。

### 热键冲突

默认 **`Alt+Space`** 可能与当前窗口的系统菜单、PowerToys Run 等冲突。若唤起无效：

1. 在一点 **设置** 中改成其他组合，或  
2. 关闭占用该组合的软件，或  
3. 托盘 → **重新注册热键**（改键或冲突解除后）

若改回 `Ctrl+Space`，Windows 上常被输入法占用（切换中英文）。

## 安装

### 安装包（推荐）

从 [GitHub Releases](https://github.com/DaQun/one-point/releases) 下载 `*-setup.exe`。推送 `v*` tag 或在 Actions 里手动跑 **Release** 工作流，会自动构建并上传 NSIS 安装包。

本机发布构建：

```powershell
npm install
npm run tauri build
```

产物路径：

- 安装包：`src-tauri/target/release/bundle/nsis/*-setup.exe`
- 可执行文件：`src-tauri/target/release/onepoint.exe`

双击 `-setup.exe` 安装（默认当前用户，无需管理员）。需要 **WebView2** 运行时（Win10/11 通常已自带）。

### 开发运行

```powershell
npm install
npm run tauri dev
```

仅前端：

```powershell
npm run dev
```

核心模型测试：

```powershell
cd src-tauri
cargo test -- --nocapture
```

## 配置目录

运行时数据：`%APPDATA%\OnePoint\`

旧版本数据目录 `%APPDATA%\FuGuang\` 会在首次启动时自动迁移到新目录（不覆盖已有新文件）。

| 文件 | 用途 |
|------|------|
| `config.json` | 热键、绑定、主题、设置 |
| `state.json` | 首次运行提示等 UI 状态 |
| `draft.json` | 草稿单元格 |
| 剪贴缓存目录 | 剪贴历史元数据与图片 |

## 技术栈

- **桌面壳:** [Tauri 2](https://tauri.app/)
- **前端:** React + TypeScript + Vite
- **后端:** Rust（纯逻辑 `cargo test`）

## 标识

| 项 | 值 |
|----|-----|
| 产品名 | 一点 |
| identifier | `me.vkr.onepoint` |
| 默认唤起 | `Alt+Space` |
| 默认直达修饰键 | `Ctrl` |
| 安装包 | NSIS（`bundle.targets: ["nsis"]`） |

