import React from "react";
import ReactDOM from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App";

// Screenshot webview: paint black before React/App.css can flash light theme.
try {
  if (getCurrentWindow().label === "screenshot") {
    document.documentElement.classList.add("shot-root");
    document.body.classList.add("shot-root");
    document.documentElement.style.background = "#000";
    document.body.style.background = "#000";
    const rootEl = document.getElementById("root");
    if (rootEl) rootEl.style.background = "#000";
  }
} catch {
  /* browser preview without Tauri */
}

// Hide legacy drag side-panel markup if an old WebView session still mounts it.
const killStyle = document.createElement("style");
killStyle.textContent = `
.kf-drag-banner,
[class*="kf-drag-banner"] {
  display: none !important;
  width: 0 !important;
  height: 0 !important;
  overflow: hidden !important;
  position: fixed !important;
  left: -99999px !important;
  pointer-events: none !important;
}
.kf-dock__footer-actions,
.kf-icon-btn {
  display: none !important;
  width: 0 !important;
  height: 0 !important;
  overflow: hidden !important;
  pointer-events: none !important;
}
`;
document.head.appendChild(killStyle);

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
