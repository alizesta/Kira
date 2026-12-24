import test from "node:test";
import assert from "node:assert/strict";
import { chatModels, effortApplies, pickModel } from "./effort-picker.js";

const free = (id, priority = null) => ({ id, priority, tier: "free", present: true });
const view = { projects: [{ project: "a", models: [free("gemini-b", 0), free("gemini-a"), { id: "gemini-paid", tier: "paid" }] }] };

test("lists free Gemini chat models and the picked one", () => {
  assert.deepEqual(chatModels(view), { ids: ["gemini-a", "gemini-b"], picked: "gemini-b" });
});

test("moves priority 0 to the newly picked model", async () => {
  const sent = [];
  await pickModel(async (command, payload) => {
    if (command === "providers.list_models") return view;
    sent.push(payload);
  }, "gemini-a");
  assert.deepEqual(sent, [
    { project: "a", model: "gemini-b", priority: null },
    { project: "a", model: "gemini-a", enabled: true, priority: 0 },
  ]);
});

test("enables effort only where the driver sends a thinking control", () => {
  assert.deepEqual(["", "gemini-flash-lite-latest", "gemini-2.5-pro", "gemini-3.1-pro", "gemini-2.5-flash"].map(effortApplies),
    [false, false, false, true, true]);
});
