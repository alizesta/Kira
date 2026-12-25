import React from "react";
import { createRoot } from "react-dom/client";
import App from "./App.jsx";
import { installNativePlatform } from "./platform/native-platform.js";
import { installErrorReporter } from "./platform/error-report.js";
import { installTooltips } from "./tooltips.js";
import { installScreenshotViewer } from "./chat/screenshot-viewer.js";
import { installShortcuts } from "../packages/settings/src/shortcuts.js";
import { call } from "./bridge/call.js";
import { keepFreeModelsEnabled } from "./free-models.js";
import { installEffortPicker } from "./chat/effort-picker.js";
import { forwardLiveReplies } from "./components/live-island.js";
import { forwardVisionState } from "./components/vision-indicator.js";
import { installFontPicker } from "./font-picker.js";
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
import "./mobile.css";
import { installMobileShell } from "./mobile.js";
import "./neon-lilac.css";

if (new URLSearchParams(window.location.search).get("window") === "companion") {
  document.documentElement.dataset.kiraCompanion = "true";
}

installNativePlatform();
installErrorReporter((command, payload) => call(command, payload, "kira"));
installTooltips();
installScreenshotViewer();
installFontPicker(import.meta.glob("./fonts/*.{ttf,otf,woff,woff2}", { eager: true, query: "?url", import: "default" }));
if (document.documentElement.dataset.kiraCompanion !== "true") {
  installShortcuts();
  installMobileShell();
  keepFreeModelsEnabled((command, payload) => call(command, payload, "kira"));
  installEffortPicker((command, payload) => call(command, payload, "kira"));
  forwardLiveReplies((command, payload) => call(command, payload, "kira"));
  forwardVisionState((command, payload) => call(command, payload, "kira"));
}

createRoot(document.getElementById("root")).render(<React.StrictMode><App /></React.StrictMode>);
