import test from "node:test";
import assert from "node:assert/strict";
import { stripInternalEmotionPrefix, toDisplayText } from "./display-text.js";

test("removes a legacy emotion and intensity prefix from assistant text", () => {
  assert.equal(
    stripInternalEmotionPrefix("[happy:80] سلام! امروز چه خبر؟"),
    "سلام! امروز چه خبر؟"
  );
  assert.equal(
    stripInternalEmotionPrefix("[emotion=happy:80]\nHello"),
    "Hello"
  );
  assert.equal(stripInternalEmotionPrefix("[sad:0]  I'm here."), "I'm here.");
});

test("does not strip inline or ordinary bracketed text", () => {
  assert.equal(stripInternalEmotionPrefix("Use [happy:80] as an example."), "Use [happy:80] as an example.");
  assert.equal(stripInternalEmotionPrefix("[happy] Hello"), "[happy] Hello");
  assert.equal(stripInternalEmotionPrefix("[custom mood:80] Hello"), "[custom mood:80] Hello");
});

test("does not alter user text types or ordinary assistant prose", () => {
  assert.equal(stripInternalEmotionPrefix("سلام، خوبی؟"), "سلام، خوبی؟");
  assert.equal(stripInternalEmotionPrefix(""), "");
  assert.equal(stripInternalEmotionPrefix(null), "");
});


test("unknown objects and malformed values use safe fallbacks", () => {
  assert.equal(toDisplayText({ unexpected: { nested: true } }, "fa", "—"), "—");
  assert.equal(toDisplayText({ fa: { label: "نگران" } }, "fa"), "نگران");
  assert.equal(toDisplayText({ en: "  " }, "en", "—"), "—");
  assert.equal(toDisplayText(["not", "a", "label"], "en", "—"), "—");
});

test("hides the screen point marker, also while it streams in", () => {
  assert.equal(stripInternalEmotionPrefix("click Save [[at:10,20]]"), "click Save");
  assert.equal(stripInternalEmotionPrefix("click Save [[at:1"), "click Save");
});
