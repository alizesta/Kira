import React from "react";
import { createRoot } from "react-dom/client";
import App from "./App.jsx";
import { installNativePlatform } from "./platform/native-platform.js";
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

if (new URLSearchParams(window.location.search).get("window") === "companion") {
  document.documentElement.dataset.kiraCompanion = "true";
}

installNativePlatform();

createRoot(document.getElementById("root")).render(<React.StrictMode><App /></React.StrictMode>);
