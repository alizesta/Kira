// Type-checks the JavaScript/JSX UI sources (tsconfig.js.json). Files in KNOWN_DEBT still have
// pre-existing errors: they are reported but do not fail the gate. Every other file must be clean,
// so new contract mistakes (e.g. a wrong field name) are caught. Remove a file from the list once fixed.
import { spawnSync } from "node:child_process";

const KNOWN_DEBT = new Set([
  "src/App.jsx",
  "src/chat/ChatWorkspace.jsx",
  "src/chat/Extras.jsx",
  "src/components/CompanionWindow.jsx",
  "src/components/NativeTitlebar.jsx",
  "src/pages/SettingsPage.jsx",
  "src/pages/VoicePage.jsx",
  "src/performance/PerformanceProbe.jsx",
  "src/platform/native-platform.js"
]);

const run = spawnSync("npx", ["tsc", "--noEmit", "-p", "tsconfig.js.json"], { encoding: "utf8", shell: process.platform === "win32" });
if (run.error) {
  console.error("JS typecheck could not start:", run.error.message);
  process.exit(1);
}
const output = `${run.stdout || ""}${run.stderr || ""}`;
const lines = output.split(/\r?\n/).filter(line => /error TS\d+/.test(line));
if (run.status !== 0 && lines.length === 0) {
  console.error(output || `JS typecheck exited with status ${run.status ?? "unknown"}.`);
  process.exit(run.status || 1);
}
const fresh = [];
let known = 0;
for (const line of lines) {
  const file = line.split("(")[0].replaceAll("\\", "/");
  if (KNOWN_DEBT.has(file)) known += 1;
  else fresh.push(line);
}
console.log(`JS typecheck: ${fresh.length} new error(s), ${known} known-debt error(s) in ${KNOWN_DEBT.size} files.`);
if (fresh.length) {
  console.error(fresh.join("\n"));
  process.exit(1);
}
