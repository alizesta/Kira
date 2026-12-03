import React from "react";
import { createRoot } from "react-dom/client";
import { I18nProvider } from "@kira/i18n";
import { Catalogue } from "./Catalogue";
import "./catalogue.css";

createRoot(document.getElementById("root")!).render(<React.StrictMode><I18nProvider><Catalogue /></I18nProvider></React.StrictMode>);
