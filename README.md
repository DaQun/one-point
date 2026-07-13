# 浮光 (FuGuang)

Windows V1 启动器：Ctrl+Space 唤起 + 键位绑定直达 + 剪贴历史 + 选区截图 + 草稿。

## 技术栈

- **桌面壳:** [Tauri 2](https://tauri.app/)
- **前端:** React + TypeScript + Vite
- **后端:** Rust（纯逻辑 `cargo test`）

## 开发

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
cargo test default_summon_is_ctrl_space upsert_and_find_binding_case_insensitive swap_bindings_exchanges_keys -- --nocapture
```

## 配置

后续运行时配置目录：`%APPDATA%\FuGuang\`

## 标识

| 项 | 值 |
|----|-----|
| 产品名 | 浮光 |
| identifier | `me.vkr.fugang` |
| 默认唤起 | `Ctrl+Space` |
| 默认直达修饰键 | `Ctrl` |
