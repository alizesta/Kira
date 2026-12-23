import test from "node:test";
import assert from "node:assert/strict";
import { enableFreeModels } from "./free-models.js";

test("switches on only present, free, disabled models", async () => {
  const calls = [];
  const models = [
    { id: "free-off", tier: "free", present: true, enabled: false },
    { id: "free-on", tier: "free", present: true, enabled: true },
    { id: "free-gone", tier: "free", present: false, enabled: false },
    { id: "paid", tier: "paid", present: true, enabled: false }
  ];
  const changed = await enableFreeModels(async (command, payload) => {
    if (command === "providers.list_models") return { projects: [{ project: "p", models }] };
    calls.push([command, payload]);
    return {};
  });
  assert.equal(changed, 1);
  assert.deepEqual(calls, [["providers.set_model_pref", { project: "p", model: "free-off", enabled: true }]]);
});
