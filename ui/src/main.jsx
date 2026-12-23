import React from "react";
import { createRoot } from "react-dom/client";
import App from "./App.jsx";
import { installNativePlatform } from "./platform/native-platform.js";
import { installErrorReporter } from "./platform/error-report.js";
import { installTooltips } from "./tooltips.js";
import { installScreenshotViewer } from "./chat/screenshot-viewer.js";
import { call } from "./bridge/call.js";
import "@kira/tokens/styles.css";
import "@kira/glass/styles.css";
import "./styles.css";
import "@fontsource-variable/inter";
import "./reference.css";
import "./neon.css";
import "./settings-neon.css";
import "./ui-fixes.css";
import "./character-theme.css";
import "./conversation-rail.css";
import "./motion.css";
import "./color.css";
import "./companion.css";
import "./chat.css";
import "./font-chat-400.css";
import "./font-chat-600.css";

if (new URLSearchParams(window.location.search).get("window") === "companion") {
  document.documentElement.dataset.kiraCompanion = "true";
}

installNativePlatform();
installErrorReporter((command, payload) => call(command, payload, "kira"));
installTooltips();
installScreenshotViewer();

createRoot(document.getElementById("root")).render(<React.StrictMode><App /></React.StrictMode>);
