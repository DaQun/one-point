# 一点 (OnePoint)

<p align="center">
  <img src="docs/screenshots/icon.png" width="88" alt="一点图标" />
</p>

Windows V1 启动器：`Alt+Space` 唤起 + 键位绑定直达 + 剪贴历史 + 选区截图标注 / 贴图 + 草稿。

当前版本 **0.1.2**。

<p align="center">
  <img src="docs/screenshots/panel.png" alt="一点主面板：键位网格与首页 Dock" />
</p>

## 功能

| 能力 | 说明 |
|------|------|
| **面板唤起** | 默认 `Alt+Space`；出现在光标所在显示器正中；`Esc` 隐藏；可选手失焦隐藏、始终置顶 |
| **键位绑定** | 网格绑定 App / 文件夹 / 网页 / 内置操作；拖拽交换；右键菜单；网页显示站点图标 |
| **直达热键** | 默认修饰键 `Ctrl` + 已绑定键，不弹面板直接执行。已运行的应用再按一次会切前台 / 最小化 |
| **统一搜索** | 面板内 `Space`：应用 / 键位 / 收藏 / 最近 / 内置操作 / 剪贴文本；拼音与最近使用排序；空查询显示最近+收藏。索引含开始菜单、桌面、商店快捷方式，设置里可加扫描目录 |
| **首页** | 最近使用、收藏、截图 / 剪贴 / 草稿等快捷操作 |
| **剪贴历史** | 文本 / 图片 / 文件；搜索筛选、收藏；`↑↓` / `1–9` / Enter 贴回；去空白、JSON、大小写、时间戳变换；忽略名单与贴回策略 |
| **选区截图** | 全屏冻结 + 窗口吸附；矩形 / 箭头 / 文字 / 马赛克 / 画笔 / 高亮 / 序号；撤销重做；延迟 3 秒截图；贴到屏幕；取色；复制或保存 |
| **草稿** | 多单元格草稿，简单算式求值，Enter 复制 |
| **外观** | 浅色 / 深色 / 跟随系统；强调色 |
| **托盘常驻** | 左键打开面板；菜单：显示面板 / 设置 / 重新注册热键 / 退出。热键部分失败时弹窗提示 |
| **开机启动** | 设置中可选（HKCU Run） |
| **配置备份** | 设置页导出 / 导入 `config.json` |

## 界面

统一搜索（`Space`）、剪贴历史、热键设置：

<p align="center">
  <img src="docs/screenshots/search.png" width="49%" alt="统一搜索：最近、收藏、键位与剪贴" />
  <img src="docs/screenshots/clipboard.png" width="49%" alt="剪贴历史：文本、文件与键盘贴回" />
</p>

<p align="center">
  <img src="docs/screenshots/settings.png" alt="设置：唤起键、直达修饰键与系统保留组合" />
</p>

## 默认热键

| 项 | 默认值 |
|----|--------|
| 唤起面板 | **`Alt+Space`** |
| 直达修饰键 | **`Ctrl`**（即 `Ctrl+A`… 触发已绑定键） |

可在 **设置** 中修改，并可用 **检测热键冲突**。若注册失败，托盘菜单可选 **重新注册热键**。

已有安装若 `config.json` 里仍是 `Ctrl+Space`，不会自动改写，请在设置里重新录制。

绑定 `C` / `V` / `A` / `Z` 等键时，默认**不会**注册 `Ctrl+C/V/A/Z` 这类系统保留组合，以免复制粘贴失灵；这些键仍可在面板里点按执行。

### 热键冲突

默认 **`Alt+Space`** 可能与当前窗口的系统菜单、PowerToys Run 等冲突。若唤起无效：

1. 在一点 **设置** 中改成其他组合，或
2. 关闭占用该组合的软件，或
3. 托盘 → **重新注册热键**（改键或冲突解除后）

若改回 `Ctrl+Space`，Windows 上常被输入法占用（切换中英文）。

## 安装

### 安装包（推荐）

从 [GitHub Releases](https://github.com/DaQun/one-point/releases) 下载 `OnePoint_*-setup.exe`。推送 `v*` tag 或在 Actions 里手动跑 **Release** 工作流，会自动构建并上传 NSIS 安装包。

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
| `favorites.json` | 首页收藏 |
| `recent-launches.json` | 最近启动 |
| `clipboard/` | 剪贴历史元数据与图片 |

截图默认保存到 `%USERPROFILE%\Pictures\一点截图\`，可在设置中改目录。

## 技术栈

- **桌面壳:** [Tauri 2](https://tauri.app/)
- **前端:** React + TypeScript + Vite
- **后端:** Rust（纯逻辑 `cargo test`）

## 标识

| 项 | 值 |
|----|-----|
| 产品名 | 一点 |
| 版本 | `0.1.2` |
| identifier | `me.vkr.onepoint` |
| 默认唤起 | `Alt+Space` |
| 默认直达修饰键 | `Ctrl` |
| 安装包 | NSIS（`bundle.targets: ["nsis"]`），GitHub 资源名为 `OnePoint_[version]_[arch]-setup.exe` |

## 友情链接

- [LINUX DO](https://linux.do/)
