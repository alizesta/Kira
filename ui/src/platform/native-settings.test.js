import test from "node:test";
import assert from "node:assert/strict";
import { readBooleanSetting } from "./native-settings.js";

test("reads an explicitly enabled minimize-to-tray preference through Host IPC", async () => {
  let call;
  const enabled = await readBooleanSetting(async (...args) => {
    call = args;
    return { ok: true, payload: { values: { minimize_to_tray: true } } };
  }, "minimize_to_tray");
  assert.equal(enabled, true);
  assert.equal(call[0], "kira_host_dispatch");
  const request = JSON.parse(call[1].rawJson);
  assert.equal(request.protocol_version, 1);
  assert.equal(request.command, "settings.get");
  assert.deepEqual(request.payload.keys, ["minimize_to_tray"]);
});

test("does not enable minimize-to-tray for false, failed or malformed Host responses", async () => {
  assert.equal(await readBooleanSetting(async () => ({ ok: true, payload: { values: { minimize_to_tray: false } } }), "minimize_to_tray"), false);
  assert.equal(await readBooleanSetting(async () => ({ ok: false, payload: { values: { minimize_to_tray: true } } }), "minimize_to_tray"), false);
  assert.equal(await readBooleanSetting(async () => "not-json", "minimize_to_tray"), false);
  assert.equal(await readBooleanSetting(async () => ({}), "minimize_to_tray"), false);
});

test("rejects settings outside the native window policy allowlist", async () => {
  let invoked = false;
  const result = await readBooleanSetting(async () => { invoked = true; return {}; }, "provider_api_key");
  assert.equal(result, false);
  assert.equal(invoked, false);
});
