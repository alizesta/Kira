import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { connectionTestMessage, connectionTestSucceeded, isKnownState } from "./connection-test.js";

test("every state the Core can return has an English and a Persian message naming the provider", () => {
  for (const state of ["configured", "not_configured", "unreadable_for_this_user", "rejected_by_provider", "provider_unreachable"]) {
    const en = connectionTestMessage({ state }, "Acme", false);
    const fa = connectionTestMessage({ state }, "Acme", true);
    assert.ok(en.includes("Acme") && fa.includes("Acme"), state);
    assert.notEqual(en, fa);
  }
});

test("only the configured state counts as success; malformed replies never do", () => {
  assert.equal(connectionTestSucceeded({ state: "configured", http_status: 200 }), true);
  for (const reply of [null, undefined, "configured", {}, { state: "rejected_by_provider" }, { state: "ok" }]) {
    assert.equal(connectionTestSucceeded(reply), false);
    assert.equal(isKnownState(reply && reply.state), reply?.state === "rejected_by_provider");
  }
  assert.match(connectionTestMessage({ state: "ok" }, "Acme", false), /not confirmed/);
});

test("HTTP status is shown only for failures that the status explains", () => {
  assert.match(connectionTestMessage({ state: "rejected_by_provider", http_status: 401 }, "Acme", false), /HTTP 401/);
  assert.match(connectionTestMessage({ state: "provider_unreachable", http_status: 500 }, "Acme", false), /HTTP 500/);
  assert.doesNotMatch(connectionTestMessage({ state: "configured", http_status: 200 }, "Acme", false), /HTTP/);
});

test("messages stay in step with the Rust state codes", async () => {
  const rust = await readFile(new URL("../../../../rust/kira_providers/src/credential.rs", import.meta.url), "utf8");
  for (const state of ["not_configured", "configured", "unreadable_for_this_user", "rejected_by_provider", "provider_unreachable"]) {
    assert.ok(rust.includes(`"${state}"`), state);
    assert.equal(isKnownState(state), true);
  }
});
