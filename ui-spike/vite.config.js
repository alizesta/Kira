import path from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

const spikeRoot = path.dirname(fileURLToPath(import.meta.url));
const uiRoot = path.resolve(spikeRoot, "../ui");

export default defineConfig({
  plugins: [react()],
  base: "./",
  resolve: {
    dedupe: ["react", "react-dom", "glisse"],
    alias: {
      "@kira/settings/bridge-client": path.join(uiRoot, "packages/settings/src/bridge-client.ts"),
      "@kira/settings/domain-client": path.join(uiRoot, "packages/settings/src/domain-client.ts"),
      "@kira/settings": path.join(uiRoot, "packages/settings/src/index.tsx"),
      "@kira/glass/styles.css": path.join(uiRoot, "packages/glass/src/glass.css"),
      "@kira/glass": path.join(uiRoot, "packages/glass/src/index.tsx"),
      "@kira/i18n": path.join(uiRoot, "packages/i18n/src/index.tsx"),
      "@kira/tokens/styles.css": path.join(uiRoot, "packages/tokens/src/tokens.css"),
      "@kira/tokens": path.join(uiRoot, "packages/tokens/src/index.ts")
    }
  },
  server: {
    host: "127.0.0.1",
    strictPort: true,
    port: 5173,
    fs: { allow: [spikeRoot, uiRoot] }
  },
  preview: { host: "127.0.0.1", strictPort: true, port: 4173 },
  build: { target: "chrome120", sourcemap: false }
});
