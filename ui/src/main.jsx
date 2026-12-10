import React from "react";
import { createRoot } from "react-dom/client";
import App from "./App.jsx";
import { installTauriCompatibilityBridge } from "./bridge/tauri-compat.js";
import { installNativePlatform } from "./platform/native-platform.js";
import "@kira/glass/styles.css";
import "./styles.css";
import "@fontsource-variable/inter";
import "./reference.css";
import "./neon.css";
import "./settings-neon.css";

if (new URLSearchParams(window.location.search).get("window") === "companion") {
  document.documentElement.dataset.kiraCompanion = "true";
}

installTauriCompatibilityBridge();
installNativePlatform();

createRoot(document.getElementById("root")).render(<React.StrictMode><App /></React.StrictMode>);
