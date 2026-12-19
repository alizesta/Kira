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
  for (const name of ["index.tsx", "domain-panels.tsx", "KeysPanel.tsx"]) {
    assert.doesNotMatch(await read(`./${name}`), /localStorage|sessionStorage|console\.(log|info|warn|error|debug|trace)\(/, name);
  }
});

test("the generic secret editor clears before it saves", async () => {
  const source = await read("./index.tsx");
  const cleared = source.indexOf('setSecretDraft("");');
  const saved = source.indexOf("await onSaveSecret(value)");
  assert.ok(cleared > 0 && saved > cleared);
});

test("Google Gemini credentials stay in the built-in vault and the Keys panel exposes no key values", async () => {
  const source = await read("./index.tsx");
  const keys = await read("./KeysPanel.tsx");
  assert.match(source, /google_api_key: \["کلید API گوگل \/ Gemini", "Google \/ Gemini API key"\]/);
  assert.match(source, /key === "google_api_key"\) return \{ secretKey: "provider_api_key", providerId: "google" \}/);
  assert.match(source, /spec\.key === "google_api_key"/);
  assert.match(keys, /client\.call\("providers\.list_google_keys"/);
  assert.match(keys, /client\.call\("providers\.add_google_keys"/);
  assert.match(keys, /client\.call\("providers\.replace_google_keys"/);
  assert.match(keys, /type KeyEntry = \{ index: number; enabled\?\: boolean; state: string; validation: string; http_status\?\: number \}/);
  assert.match(keys, /data-secret="true"/);
  assert.match(await read("./keys.css"), /-webkit-text-security: disc/);
});

test("the Keys panel clears the draft before both add and replace calls", async () => {
  const source = await read("./KeysPanel.tsx");
  const save = source.indexOf("const save = async () => {");
  const cleared = source.indexOf('setDraft("");', save);
  const added = source.indexOf('client.call("providers.add_google_keys"', cleared);
  const replaced = source.indexOf('client.call("providers.replace_google_keys"', cleared);
  assert.ok(save >= 0 && cleared > save && added > cleared && replaced > added);
});
