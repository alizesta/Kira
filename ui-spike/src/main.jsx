import React from "react";
import { createRoot } from "react-dom/client";
import App from "./App.jsx";
import { installTauriCompatibilityBridge } from "./bridge/tauri-compat.js";
import "@kira/glass/styles.css";
import "./styles.css";
import "@fontsource-variable/inter";
import "./reference.css";
import "./neon.css";
import "./settings-neon.css";

installTauriCompatibilityBridge();

createRoot(document.getElementById("root")).render(<React.StrictMode><App /></React.StrictMode>);
