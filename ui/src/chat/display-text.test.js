import test from "node:test";
import assert from "node:assert/strict";
import { stripInternalEmotionPrefix } from "./display-text.js";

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
