import { useCallback, useEffect, useState } from "react";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";

/** Frameless topmost "pin to screen" window showing a captured region. */
export function PinView() {
  const [src, setSrc] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    invoke<string>("pin_image_path")
      .then((path) => setSrc(convertFileSrc(path)))
      .catch((e) => {
        console.error("[OnePoint/一点] pin image load failed", e);
        setFailed(true);
      });
  }, []);

  const close = useCallback(() => {
    void invoke("close_pin").catch(() => undefined);
  }, []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        close();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [close]);

  return (
    <div className="pin-view">
      {src ? (
        <img
          className="pin-view__img"
          src={src}
          alt="贴图"
          draggable={false}
          data-tauri-drag-region
          onDoubleClick={close}
        />
      ) : null}
      {failed ? <p className="pin-view__error">贴图加载失败</p> : null}
      <button
        type="button"
        className="pin-view__close"
        title="关闭 (Esc / 双击)"
        onClick={close}
      >
        ×
      </button>
    </div>
  );
}

export default PinView;
