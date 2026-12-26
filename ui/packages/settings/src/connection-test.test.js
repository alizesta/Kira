import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import {
  connectionTestMessage,
  connectionTestSucceeded,
  credentialAvailabilityMessage,
  isKnownState,
  needsCredentialReentry,
  providerValidationMessage
} from "./connection-test.js";

test("every state the Core can return has an English and a Persian message naming the provider", () => {
  for (const state of ["configured", "not_configured", "needs_reentry", "unreadable_for_this_user", "vault_unavailable", "rejected_by_provider", "provider_unreachable", "unknown"]) {
    const en = connectionTestMessage({ state }, "Acme", false);
    const fa = connectionTestMessage({ state }, "Acme", true);
    assert.ok(en.length > 0 && fa.length > 0, state);
    if (state !== "vault_unavailable") assert.ok(en.includes("Acme") && fa.includes("Acme"), state);
    assert.notEqual(en, fa);
  }
});

test("provider validation is independent from local credential availability", () => {
  assert.equal(connectionTestSucceeded({ state: "not_configured", availability: "not_configured", validation: "accepted" }), true);
  assert.equal(connectionTestSucceeded({ state: "configured", availability: "available", validation: "rate_limited" }), true);
  for (const reply of [null, undefined, "configured", {}, { validation: "rejected_by_provider" }, { validation: "unknown" }, { state: "ok" }]) {
    assert.equal(connectionTestSucceeded(reply), false);
    assert.equal(isKnownState(reply && reply.state), reply?.state === "rejected_by_provider");
  }
  assert.match(connectionTestMessage({ state: "ok" }, "Acme", false), /not confirmed/);
});

test("local credential availability distinguishes legacy re-entry from vault unreadability", () => {
  for (const availability of ["available", "not_configured", "needs_reentry", "unreadable_for_this_user", "vault_unavailable"]) {
    const en = credentialAvailabilityMessage(availability, "Acme", false);
    const fa = credentialAvailabilityMessage(availability, "Acme", true);
    assert.ok(en.includes("Acme") && fa.includes("Acme"), availability);
    assert.notEqual(en, fa);
  }
  assert.equal(needsCredentialReentry("needs_reentry"), true);
  assert.equal(needsCredentialReentry("unreadable_for_this_user"), true);
  assert.equal(needsCredentialReentry("not_configured"), false);
  assert.equal(needsCredentialReentry("vault_unavailable"), false);
});

test("provider validation has independent accepted, rate-limit, rejected and unreachable states", () => {
  assert.match(providerValidationMessage("accepted", "Acme", 200, false), /accepted/);
  assert.match(providerValidationMessage("rate_limited", "Acme", 429, false), /rate-limited.*HTTP 429/);
  assert.match(providerValidationMessage("rejected_by_provider", "Acme", 401, false), /HTTP 401/);
  assert.match(providerValidationMessage("unreachable", "Acme", 503, false), /HTTP 503/);
  assert.match(providerValidationMessage("unknown", "Acme", undefined, false), /not been validated/);
});

test("HTTP status is shown only for failures that the status explains", () => {
  assert.match(connectionTestMessage({ state: "rejected_by_provider", http_status: 401 }, "Acme", false), /HTTP 401/);
  assert.match(connectionTestMessage({ state: "provider_unreachable", http_status: 500 }, "Acme", false), /HTTP 500/);
  assert.doesNotMatch(connectionTestMessage({ state: "configured", http_status: 200 }, "Acme", false), /HTTP/);
});

test("messages stay in step with the Rust state codes", async () => {
  const credential = await readFile(new URL("../../../../rust/aone_providers/src/credential.rs", import.meta.url), "utf8");
  const host = await readFile(new URL("../../../../rust/aone_host/src/provider_test.rs", import.meta.url), "utf8");
  // availability codes come from credential.rs; the reply's `state` field is mapped in provider_test.rs
  for (const state of ["available", "not_configured", "needs_reentry", "unreadable_for_this_user", "vault_unavailable"]) {
    assert.ok(credential.includes(`"${state}"`), state);
    assert.equal(typeof credentialAvailabilityMessage(state, "Acme", false), "string");
  }
  for (const state of ["configured", "rejected_by_provider", "provider_unreachable", "unknown"]) {
    assert.ok(host.includes(`"${state}"`), state);
    assert.equal(isKnownState(state), true);
  }
  assert.ok(host.includes("CredentialAvailability::NeedsReentry"));
});
