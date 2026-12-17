// SEC-007: source-level guards for WebView secret isolation (no DOM renderer here).
import test from "node:test";
import assert from "node:assert/strict";
import { readFile, readdir } from "node:fs/promises";
import { clearProviderSecretDrafts } from "./provider-secret-drafts.js";

const read = path => readFile(new URL(path, import.meta.url), "utf8");

test("clearing drafts removes every provider key", () => {
  const cleared = clearProviderSecretDrafts({ a: { apiKey: "canary-a" }, b: { apiKey: "canary-b" } });
  assert.ok(!JSON.stringify(cleared).includes("canary"));
});

test("window capabilities grant no secret, shell or file-write access", async () => {
  const dir = "../../../src-tauri/capabilities/";
  for (const name of await readdir(new URL(dir, import.meta.url))) {
    const { permissions } = JSON.parse(await read(dir + name));
    for (const permission of permissions) {
      const id = typeof permission === "string" ? permission : permission.identifier;
      assert.doesNotMatch(id, /secret|credential|vault|keychain|stronghold|shell:|fs:allow-write/, name);
    }
  }
});

test("secret inputs are never persisted or logged", async () => {
  for (const name of ["index.tsx", "domain-panels.tsx", "provider-connection-test-panel.tsx"]) {
    assert.doesNotMatch(await read(`./${name}`), /localStorage|sessionStorage|console\.(log|info|warn|error|debug|trace)\(/, name);
  }
});

test("the generic secret editor clears before it saves", async () => {
  const source = await read("./index.tsx");
  const cleared = source.indexOf('setSecretDraft("");');
  const saved = source.indexOf("await onSaveSecret(value)");
  assert.ok(cleared > 0 && saved > cleared);
});

test("Google Gemini key uses the built-in provider vault target and stays in the password editor", async () => {
  const source = await read("./index.tsx");
  const connectionPanel = await read("./provider-connection-test-panel.tsx");
  assert.match(source, /google_api_key: \["کلید API گوگل \/ Gemini", "Google \/ Gemini API key"\]/);
  assert.match(source, /key === "google_api_key"\) return \{ secretKey: "provider_api_key", providerId: "google" \}/);
  assert.match(source, /spec\.key === "google_api_key"/);
  assert.match(connectionPanel, /providerId: "google", label: "Google \/ Gemini"/);
  assert.match(connectionPanel, /google_api_key|Google \/ Gemini/);
});

test("provider panels clear drafts and password inputs", async () => {
  const source = await read("./domain-panels.tsx");
  assert.ok(source.match(/clearProviderSecretDraft\(/g).length >= 3);
  assert.match(source, /querySelectorAll<HTMLInputElement>\('input\[type="password"\]'\)/);
});
