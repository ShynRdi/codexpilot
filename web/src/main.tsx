import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./index.css";
import { registerCodexPilotServiceWorker } from "./lib/serviceWorker";

if ("serviceWorker" in navigator) {
  window.addEventListener("load", () => {
    void registerCodexPilotServiceWorker().catch((error) => {
      const name = error instanceof DOMException ? error.name : error instanceof Error ? error.name : "Error";
      console.warn(`CodexPilot service worker unavailable (${name}).`);
    });
  });
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
