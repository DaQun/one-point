/**
 * KeyFlow-style bottom dock: recent / favorites / quick actions.
 */

import { invoke } from "@tauri-apps/api/core";
import type { ActionId } from "../lib/types";

export interface HomeDockProps {
  onOpenSearch?: () => void;
  onOpenSettings?: () => void;
  onOpenClipboard?: () => void;
  onOpenScreenshot?: () => void;
  onPlaceholder?: (name: string) => void;
  onError?: (message: string) => void;
}

export function HomeDock({
  onOpenSearch,
  onOpenSettings,
  onOpenScreenshot,
  onPlaceholder,
  onError,
}: HomeDockProps) {
  const stub = (name: string) => () => onPlaceholder?.(name);

  const runAction = (action: ActionId) => {
    void invoke("execute_action", { action }).catch((e) => {
      const msg = e instanceof Error ? e.message : String(e);
      onError?.(msg);
    });
  };

  return (
    <div className="kf-dock">
      <section className="kf-dock__col">
        <header className="kf-dock__head">
          <h3>最近使用</h3>
          <button type="button" className="kf-link" onClick={stub("最近使用")}>
            更多 ›
          </button>
        </header>
        <ul className="kf-dock__list">
          <li>
            <button type="button" className="kf-dock__row" onClick={stub("最近 · VS Code")}>
              <span className="kf-dock__icon kf-dock__icon--code">◇</span>
              <span className="kf-dock__text">
                <span className="kf-dock__title">Visual Studio Code</span>
                <span className="kf-dock__meta">刚刚</span>
              </span>
            </button>
          </li>
          <li>
            <button type="button" className="kf-dock__row" onClick={stub("最近 · 文档")}>
              <span className="kf-dock__icon kf-dock__icon--doc">📄</span>
              <span className="kf-dock__text">
                <span className="kf-dock__title">项目计划表.xlsx</span>
                <span className="kf-dock__meta">2 分钟前</span>
              </span>
            </button>
          </li>
          <li>
            <button type="button" className="kf-dock__row" onClick={stub("最近 · 设计")}>
              <span className="kf-dock__icon kf-dock__icon--fig">✦</span>
              <span className="kf-dock__text">
                <span className="kf-dock__title">设计稿.fig</span>
                <span className="kf-dock__meta">10 分钟前</span>
              </span>
            </button>
          </li>
          <li>
            <button type="button" className="kf-dock__row" onClick={stub("最近 · README")}>
              <span className="kf-dock__icon kf-dock__icon--doc">📄</span>
              <span className="kf-dock__text">
                <span className="kf-dock__title">README.md</span>
                <span className="kf-dock__meta">1 小时前</span>
              </span>
            </button>
          </li>
          <li>
            <button type="button" className="kf-dock__row" onClick={stub("最近 · 会议")}>
              <span className="kf-dock__icon kf-dock__icon--doc">📄</span>
              <span className="kf-dock__text">
                <span className="kf-dock__title">会议记录.docx</span>
                <span className="kf-dock__meta">今天 09:30</span>
              </span>
            </button>
          </li>
        </ul>
      </section>

      <section className="kf-dock__col">
        <header className="kf-dock__head">
          <h3>收藏夹</h3>
          <button type="button" className="kf-link" onClick={stub("收藏夹")}>
            更多 ›
          </button>
        </header>
        <div className="kf-dock__tiles">
          <button type="button" className="kf-tile" onClick={stub("收藏 · 项目文件夹")}>
            <span className="kf-tile__icon">📁</span>
            <span className="kf-tile__body">
              <span className="kf-tile__title">项目文件夹</span>
              <span className="kf-tile__sub">D:\Projects</span>
            </span>
          </button>
          <button type="button" className="kf-tile" onClick={stub("收藏 · 图片")}>
            <span className="kf-tile__icon">🖼</span>
            <span className="kf-tile__body">
              <span className="kf-tile__title">图片素材</span>
              <span className="kf-tile__sub">D:\Assets\Images</span>
            </span>
          </button>
          <button type="button" className="kf-tile" onClick={stub("收藏 · 文档")}>
            <span className="kf-tile__icon">📝</span>
            <span className="kf-tile__body">
              <span className="kf-tile__title">工作文档</span>
              <span className="kf-tile__sub">D:\Work\Docs</span>
            </span>
          </button>
          <button type="button" className="kf-tile" onClick={stub("收藏 · 备份")}>
            <span className="kf-tile__icon">💾</span>
            <span className="kf-tile__body">
              <span className="kf-tile__title">备份文件</span>
              <span className="kf-tile__sub">D:\Backup</span>
            </span>
          </button>
        </div>
      </section>

      <section className="kf-dock__col">
        <header className="kf-dock__head">
          <h3>快捷操作</h3>
          <button type="button" className="kf-link" onClick={stub("快捷操作")}>
            更多 ›
          </button>
        </header>
        <div className="kf-dock__tiles kf-dock__tiles--actions">
          <button
            type="button"
            className="kf-tile kf-tile--action"
            onClick={() => onOpenScreenshot?.()}
          >
            <span className="kf-tile__icon">📷</span>
            <span className="kf-tile__body">
              <span className="kf-tile__title">截图</span>
              <span className="kf-tile__sub">区域截图</span>
            </span>
          </button>
          <button
            type="button"
            className="kf-tile kf-tile--action"
            onClick={() => runAction("settings_network")}
          >
            <span className="kf-tile__icon">🌐</span>
            <span className="kf-tile__body">
              <span className="kf-tile__title">网络设置</span>
              <span className="kf-tile__sub">网络和 Internet</span>
            </span>
          </button>
          <button
            type="button"
            className="kf-tile kf-tile--action"
            onClick={() => runAction("settings_bluetooth")}
          >
            <span className="kf-tile__icon">🅱</span>
            <span className="kf-tile__body">
              <span className="kf-tile__title">蓝牙</span>
              <span className="kf-tile__sub">蓝牙和其他设备</span>
            </span>
          </button>
          <button
            type="button"
            className="kf-tile kf-tile--action"
            onClick={() => runAction("task_manager")}
          >
            <span className="kf-tile__icon">📊</span>
            <span className="kf-tile__body">
              <span className="kf-tile__title">任务管理器</span>
              <span className="kf-tile__sub">Ctrl + Shift + Esc</span>
            </span>
          </button>
        </div>
      </section>

      <footer className="kf-dock__footer">
        <span className="kf-dock__hint">
          按 <kbd>Space</kbd> 唤起搜索
        </span>
        <div className="kf-dock__footer-actions">
          <button type="button" className="kf-icon-btn" title="搜索" onClick={() => onOpenSearch?.()}>
            ⌕
          </button>
          <button type="button" className="kf-icon-btn" title="设置" onClick={() => onOpenSettings?.()}>
            ⚙
          </button>
        </div>
      </footer>
    </div>
  );
}

export default HomeDock;
