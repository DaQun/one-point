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

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
