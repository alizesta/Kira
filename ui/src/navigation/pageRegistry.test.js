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

test("navigation exposes the Library page exactly once while Projects remains hidden", () => {
  const pageIds = NAVIGATION_ITEMS.filter(item => item.kind === "page").map(item => item.id);
  assert.deepEqual(pageIds, ["home", "aiwu", "chat", "gallery", "voice", "settings"]);
  assert.equal(new Set(pageIds).size, pageIds.length);
  assert.equal(PAGE_REGISTRY.gallery.label.en, "Library");
});

test("AIWU is a registered first-class page", () => {
  const item = NAVIGATION_ITEMS.find(entry => entry.id === "aiwu");
  assert.equal(item.kind, "page");
  assert.equal(resolvePage("aiwu"), PAGE_REGISTRY.aiwu);
});
