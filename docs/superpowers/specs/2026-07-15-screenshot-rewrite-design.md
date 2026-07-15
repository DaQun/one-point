# 截图功能推倒重写设计

**日期：** 2026-07-15  
**状态：** 已批准（brainstorming）  
**范围：** Windows V1 选区截图（半套）  
**动机：** 现有实现存在严重可靠性问题（黑屏 / 全黑 / 花屏）；产品流程保持不变。

---

## 1. 背景与目标

### 1.1 现状

当前截图链路为：

- Rust：`src-tauri/src/shot/*`（GDI 冻结）+ `commands/shot_cmd.rs`
- 前端：独立 `screenshot` 全屏窗 + `ScreenshotOverlay` + `AnnotateCanvas`
- 流程意图：ShareX / Snipaste 式「先冻结再选区」

实现上存在多重兜底（`SetWindowDisplayAffinity`、live `capture_region`、失败空 path），时序脆弱，容易把黑帧/花帧当成功结果交给前端。

### 1.2 目标

1. **删除**现有截图实现，按本 spec **重写**捕获管线与前后端契约。
2. **消灭黑屏/全黑/花屏**作为第一优先级。
3. **产品流程与 V1 规格对齐**，不扩大功能面。

### 1.3 非目标（本轮明确不做）

- DXGI Desktop Duplication
- 长截图 / 滚动截图 / 延迟截图
- OCR / 翻译 / 历史续标 / 钉在屏幕
- 窗口吸附（snap windows）
- 冻结失败后的 live 区域回退捕获
- 标注工具扩展（仅四类）

---

## 2. 产品规格（不变）

| 项 | 规格 |
|----|------|
| 触发 | 热键直达或面板绑定 `action: screenshot`；也可面板内按钮 |
| 选区 | 全屏遮罩 + 拖拽矩形；边角微调；`Esc` 取消 |
| 多屏 | 光标所在屏启动；支持切到其它显示器（切屏 = 重新 hide → freeze → reset） |
| 底图 | 冻结帧；选区阶段不实时 BitBlt |
| 标注 | 仅：矩形、箭头、文字、马赛克；支持撤销一步 |
| 复制 | 位图进系统剪贴板 |
| 保存 | PNG 到配置 `screenshot_dir`；空则默认「图片/浮光截图」 |
| 结束后 | 关闭遮罩、清理会话；默认不强制弹出主面板 |

交互细节：

- 选区坐标全程 **归一化 0..1**（相对当前监视器/冻结图），CSS 用百分比渲染。
- Shift 拖拽为正方形（实现成本低则保留）。
- 窗口吸附本轮不做。

---

## 3. 架构

### 3.1 删除 / 重写范围

| 层 | 路径 | 处理 |
|----|------|------|
| 捕获与会话 | `src-tauri/src/shot/*` | 整目录重写 |
| 命令 | `src-tauri/src/commands/shot_cmd.rs` | 整文件重写 |
| 遮罩 UI | `src/components/ScreenshotOverlay.tsx` | 重写 |
| 标注 UI | `src/components/AnnotateCanvas.tsx` | 重写（对接新会话 API） |
| 注册与入口 | `lib.rs`、`launch_cmd.rs` | 更新命令列表；`action: screenshot` 仍调 `start_screenshot` |
| 窗体配置 | `tauri.conf.json`、`capabilities/default.json` | 保留 `screenshot` 窗口与权限 |

**保留（不重做）：** 启动器绑定、`screenshot_dir` 配置项、剪贴板历史、其它 action。

### 3.2 模块落点

```
src-tauri/src/shot/
  mod.rs
  capture.rs      # GDI 物理像素捕获 + 质量检测
  session.rs      # 内存帧会话（bounds + RGBA + temp path）
  save.rs         # 保存目录 + 写盘 + 剪贴板
  geometry.rs     # norm ↔ pixel 裁剪（可单测）

src-tauri/src/commands/shot_cmd.rs
  # start / switch / cancel / crop / save / copy / finish

src/components/
  ScreenshotOverlay.tsx
  AnnotateCanvas.tsx
```

### 3.3 捕获硬顺序（禁止打乱）

```
trigger
  → hide main + screenshot 窗口
  → 清除 WDA_EXCLUDEFROMCAPTURE（避免残留；不依赖它做主路径可靠捕获）
  → DwmFlush + 短延迟（约 1–2 帧，~16–32ms）
  → GDI 冻结光标所在显示器（物理像素 bounds）
  → 帧质量校验；失败则换 ROP 重试一次（SRCCOPY ↔ SRCCOPY|CAPTUREBLT）
  → 仍失败 → 报错并清理，不打开遮罩
  → 写入 ShotSession：内存 RGBA + temp PNG（asset 协议底图）
  → 将 screenshot 窗定位到该显示器物理 bounds
  → show + always_on_top + focus
  → emit screenshot-reset
  → 用户选区 → crop 内存帧 → 标注 → 复制/保存
  → finish/cancel：hide + 清 session
```

关键原则：

1. **先藏后截**：窗口可见时不做主路径 GDI。
2. **会话以内存帧为准**：裁剪只读 `ShotSession` 中的 RGBA，不用 CSS px / `devicePixelRatio` 反推。
3. **归一化契约**：前后端只交换 0..1 的 `nx,ny,nw,nh`。
4. **不把半截 fallback 当成功**：无 live `capture_region`；无空 `freezePath` 糊弄前端。
5. **`SetWindowDisplayAffinity` 可选辅助**，成功路径不得建立在它之上。

---

## 4. 后端设计

### 4.1 `geometry`

- 输入：监视器物理宽高 + 归一化 rect（0..1）。
- 输出：像素整数矩形；保证在 bounds 内、宽高 ≥ 1。
- 过小选区由前端拦截；后端对非法/零尺寸返回错误。

### 4.2 `capture`

- `BitBlt` 从虚拟屏幕 DC（`GetDC(NULL)`），源坐标为监视器物理 `left/top`。
- 禁止 `GetDC(GetDesktopWindow())`。
- 输出 `RgbaImage`（BGRA→RGBA，alpha=255）。
- 质量启发式：采样亮度均值/极差；过黑/过平 → 判失败帧。
- 单次失败：切换 ROP 重试一次；再失败向上返回 `Err`。

### 4.3 `session`（`ShotSession` / `ShotFrameCache`）

会话字段至少包含：

- 当前 `CaptureBounds`（left, top, width, height）
- 全分辨率 `RgbaImage`（或等价缓冲）
- 冻结图 temp PNG 路径（给前端 `convertFileSrc`）
- `monitor_index`

生命周期：`begin/replace` 于 start 或 switch；`clear` 于 cancel/finish。

### 4.4 `save`

- `default_screenshot_dir(config)`：自定义非空路径，否则 `Pictures/浮光截图`。
- `save_screenshot(temp_path, dest_dir?) -> PathBuf`。
- `copy_image_file_to_clipboard(path)`：位图进剪贴板。

### 4.5 命令 API

| 命令 | 入参 | 返回 | 副作用 |
|------|------|------|--------|
| `start_screenshot` | — | `Result<(), String>` | 冻结 + 显示窗 + `screenshot-reset` |
| `switch_screenshot_monitor` | `monitor_index: u32` | `Result<(), String>` | 重新冻结 + reset |
| `cancel_screenshot` | — | `Result<(), String>` | hide + 清会话 |
| `finish_screenshot` | — | `Result<(), String>` | 同 cancel（语义：正常结束） |
| `crop_selection` | `nx, ny, nw, nh` | `{ path, width, height }` | 从内存帧裁切写 temp PNG |
| `save_screenshot` | `temp_path`, `dest_dir?` | 最终路径 `string` | 写盘 |
| `copy_image_to_clipboard` | `path` | `Result<(), String>` | 剪贴板 |

事件：

```json
{
  "monitorIndex": 0,
  "freezePath": "C:\\...\\shot-....png",
  "pixelWidth": 1920,
  "pixelHeight": 1080,
  "monitorCount": 2
}
```

**删除的旧命令 / 行为：**

- `capture_region`（live fallback）
- 依赖前端传入 physical px 或自行带 `freezePath` 裁切的歧义接口
- 冻结失败仍 emit 空 path 并打开遮罩

命名说明：实现时若需兼容既有前端 invoke 字符串，可用 `crop_screenshot_region` 作为 `crop_selection` 的别名，但语义必须是「只信 session 内存帧 + norm」。

---

## 5. 前端设计

### 5.1 `ScreenshotOverlay`

阶段机：`select` → `adjust` → `annotate`（取消回到关闭）。

- 监听 `screenshot-reset`，用 `freezePath` 作底图。
- 选区仅存 `NormRect { x,y,w,h }`，渲染用 `%`。
- 确认选区 → `crop_selection` → 进入 `AnnotateCanvas`。
- `Esc` → `cancel_screenshot`。
- 切屏 → `switch_screenshot_monitor`。
- 冻结图 `onError` → 取消会话并提示。

### 5.2 `AnnotateCanvas`

- 底图：crop 返回的 temp 路径。
- 工具：矩形、箭头、文字、马赛克。
- 撤销一步。
- 导出：合成到 canvas → 写临时 PNG（或走既有保存链路）→ `copy_image_to_clipboard` / `save_screenshot` → `finish_screenshot`。

### 5.3 面板入口

- 仅 `invoke("start_screenshot")`；不在前端本地模拟截图。

---

## 6. 错误处理

| 场景 | 行为 |
|------|------|
| BitBlt / 质量失败（含重试后） | 不打开遮罩；日志 + 错误返回；清理会话 |
| asset 加载冻结图失败 | 取消会话；提示「截图加载失败」 |
| 选区过小 | 前端拒绝确认，不调用 crop |
| 保存目录不可写 | 返回明确错误；可尝试一次默认目录 |
| 剪贴板复制失败 | 提示失败；若已保存则文件保留 |
| Esc | 取消；不因短暂失焦自动关闭 |

---

## 7. 测试与验收

### 7.1 自动化（Rust 单元）

- `geometry`：norm→pixel 边界、夹紧、零/负尺寸错误
- `save`：默认目录、自定义 `screenshot_dir`、写盘成功路径
- 质量启发式：纯黑 / 极低对比样本判失败

### 7.2 手动 QA

- 主屏 DPI 100% / 125% / 150%：冻结底图非黑、选区裁剪对齐
- 双屏：光标所在屏启动；切屏重新冻结正确
- 触发时主面板可见 / 已隐藏两种
- 热键与面板按钮均可启动
- 四工具各绘制一次 + 撤销
- 复制到剪贴板成功；保存到配置目录成功
- Esc 全程可取消且无残留置顶窗

### 7.3 成功标准

1. 正常桌面场景下冻结底图为真实屏幕内容，非黑屏/花屏。
2. 选区裁剪位置与视觉框一致（含高 DPI）。
3. 复制与保存可用；标注四工具可用。

---

## 8. 实现顺序

1. Rust：`geometry` + `capture` + `session` + `save`（含单测）
2. `shot_cmd` 按硬顺序接线；移除 live fallback 命令
3. 重写 `ScreenshotOverlay`
4. 重写 `AnnotateCanvas`
5. `lib.rs` / `launch_cmd` 注册与入口确认
6. 手动 QA 与黑屏回归

---

## 9. 风险与缓解

| 风险 | 缓解 |
|------|------|
| 部分全屏游戏/受保护内容仍截不到 | 文档已知限制；报错清晰，不静默黑图 |
| hide 后 16ms 仍不够 | 质量失败触发重试；可微调延迟但保持上限（避免卡顿） |
| temp 文件泄漏 | cancel/finish 清理会话；进程退出由 OS 清 temp 兜底 |
| 标注重写回归 | 工具集合固定为四类；导出路径单测/手测覆盖复制保存 |

---

## 10. 决策记录

| 决策 | 选择 | 原因 |
|------|------|------|
| 重写动机 | 可靠性（黑屏） | 用户确认主因 |
| 产品流程 | 保持 V1 | 用户确认 |
| 技术方案 | 推倒重写 GDI 管线（方案 A） | 对症时序/排除问题；比 DXGI 改动可控 |
| live fallback | 不做 | 避免双路径掩盖失败 |
| 窗口吸附 | 不做 | 降低重写复杂度 |
| 会话真源 | 内存 RGBA | 裁剪不依赖文件/CSS 像素 |
