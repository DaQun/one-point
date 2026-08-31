/** First-run banner: Alt+Space may conflict with the window system menu / PowerToys. */

export interface FirstRunBannerProps {
  onDismiss: () => void;
  onOpenSettings?: () => void;
}

export function FirstRunBanner({ onDismiss, onOpenSettings }: FirstRunBannerProps) {
  return (
    <div className="first-run-banner" role="status">
      <p className="first-run-banner__text">
        默认 Alt+Space 唤起。若与窗口菜单或 PowerToys 冲突，可在设置修改
      </p>
      <div className="first-run-banner__actions">
        {onOpenSettings ? (
          <button type="button" className="first-run-banner__btn" onClick={onOpenSettings}>
            打开设置
          </button>
        ) : null}
        <button type="button" className="first-run-banner__btn primary" onClick={onDismiss}>
          知道了
        </button>
      </div>
    </div>
  );
}

export default FirstRunBanner;
