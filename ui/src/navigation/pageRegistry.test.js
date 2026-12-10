import test from "node:test";
import assert from "node:assert/strict";
import { NAVIGATION_ITEMS, PAGE_REGISTRY, resolvePage } from "./pageRegistry.js";

test("resolves only own registered page identifiers", () => {
  assert.equal(resolvePage("chat"), PAGE_REGISTRY.chat);
  assert.equal(resolvePage("voice"), PAGE_REGISTRY.voice);
  assert.equal(resolvePage("constructor"), null);
  assert.equal(resolvePage("__proto__"), null);
  assert.equal(resolvePage("toString"), null);
  assert.equal(resolvePage(null), null);
});

test("navigation contains every user-facing page exactly once", () => {
  const pageIds = NAVIGATION_ITEMS.filter(item => item.kind === "page").map(item => item.id);
  assert.deepEqual(pageIds, ["home", "chat", "memories", "gallery", "voice", "settings"]);
  assert.equal(new Set(pageIds).size, pageIds.length);
});

test("AIWU is an explicit chat action rather than an unregistered route", () => {
  const item = NAVIGATION_ITEMS.find(entry => entry.id === "aiwu");
  assert.equal(item.kind, "chat-action");
  assert.equal(item.eventName, "kira-open-aiwu");
  assert.equal(resolvePage("aiwu"), null);
});
