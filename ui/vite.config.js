import path from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

const uiRoot = path.dirname(fileURLToPath(import.meta.url));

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
    fs: { allow: [uiRoot] },
    // Rust/Tauri build outputs contain locked executables and PDBs on Windows.
    // They are not frontend sources and must never enter Vite's file watcher.
    watch: { ignored: ["**/src-tauri/target/**"] }
  },
  preview: { host: "127.0.0.1", strictPort: true, port: 4173 },
  build: {
    target: "chrome120",
    sourcemap: false,
    // Keep framework and rendering-engine code independently cacheable.
    // Route-level lazy imports already split rarely used pages; these groups
    // prevent React and Glisse from inflating the application entry chunk.
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            {
              name: "react-vendor",
              test: /node_modules[\\/](react|react-dom|scheduler)[\\/]/,
              priority: 30
            },
            {
              name: "glisse-vendor",
              test: /node_modules[\\/]glisse[\\/]/,
              priority: 20
            },
            {
              name: "vendor",
              test: /node_modules[\\/]/,
              priority: 10
            }
          ]
        }
      }
    }
  }
});
