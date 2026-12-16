import test from "node:test";
import assert from "node:assert/strict";
import { clearProviderSecretDraft, clearProviderSecretDrafts } from "./provider-secret-drafts.js";

test("clears one provider key while preserving editable metadata", () => {
  assert.deepEqual(
    clearProviderSecretDraft({ label: "Acme", baseUrl: "https://api.example.com", apiKey: "canary-secret" }),
    { label: "Acme", baseUrl: "https://api.example.com", apiKey: "" }
  );
});

test("clears every provider key without changing provider identities", () => {
  assert.deepEqual(
    clearProviderSecretDrafts({
      "custom-a": { label: "A", baseUrl: "https://a.example", apiKey: "secret-a" },
      "custom-b": { label: "B", baseUrl: "https://b.example", apiKey: "secret-b" }
    }),
    {
      "custom-a": { label: "A", baseUrl: "https://a.example", apiKey: "" },
      "custom-b": { label: "B", baseUrl: "https://b.example", apiKey: "" }
    }
  );
});

test("empty provider drafts remain empty", () => {
  assert.deepEqual(clearProviderSecretDrafts({}), {});
});
