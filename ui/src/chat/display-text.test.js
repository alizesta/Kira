import test from "node:test";
import assert from "node:assert/strict";
import { moodCardViewModel, stripInternalEmotionPrefix, toDisplayText } from "./display-text.js";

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


test("mood card uses canonical mood payload strings and intensity", () => {
  assert.deepEqual(
    moodCardViewModel({ label: "calm", behavior: "playful", intensity: 0.72 }, "en"),
    { moodName: "playful", moodSub: "calm", moodLevel: 0.72 }
  );
});

test("mood card resolves localized label and behavior objects", () => {
  assert.deepEqual(
    moodCardViewModel({
      label: { en: "calm", fa: "آرام" },
      behavior: { en: "playful", fa: "بازیگوش" },
      intensity: 72
    }, "fa"),
    { moodName: "بازیگوش", moodSub: "آرام", moodLevel: 0.72 }
  );
  assert.deepEqual(
    moodCardViewModel({
      label: { en: "calm", fa: "آرام" },
      behavior: { en: "playful", fa: "بازیگوش" },
      intensity: 0.4
    }, "en"),
    { moodName: "playful", moodSub: "calm", moodLevel: 0.4 }
  );
});

test("legacy emotion.current envelopes never render an object string", () => {
  const view = moodCardViewModel({
    display_name: "Kira",
    state: { active_emotion: "curious", behaviors: { gentle: 25, playful: 80 } }
  }, "fa");
  assert.deepEqual(view, { moodName: "playful", moodSub: "curious", moodLevel: 0.5 });
  assert.ok(!JSON.stringify(view).includes("[object Object]"));
});

test("unknown objects and malformed values use safe fallbacks", () => {
  assert.equal(toDisplayText({ unexpected: { nested: true } }, "fa", "—"), "—");
  assert.equal(toDisplayText({ fa: { label: "نگران" } }, "fa"), "نگران");
  assert.equal(toDisplayText({ en: "  " }, "en", "—"), "—");
  assert.equal(toDisplayText(["not", "a", "label"], "en", "—"), "—");
  assert.deepEqual(moodCardViewModel({ label: {}, behavior: {}, intensity: "invalid" }), {
    moodName: "—", moodSub: "", moodLevel: 0.5
  });
});
