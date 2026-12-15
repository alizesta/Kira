import test from "node:test";
import assert from "node:assert/strict";
import { getNewsSentiment } from "./news-presentation.js";

test("news sentiment prefers a valid explicit field", () => {
  assert.equal(getNewsSentiment({ sentiment: "positive", summary: "حس خبر: منفی" }), "positive");
  assert.equal(getNewsSentiment({ sentiment: "NEGATIVE" }), "negative");
});

test("news sentiment reads the persisted Persian summary marker", () => {
  assert.equal(getNewsSentiment({ summary: "تحلیل خبر\n\nحس خبر: مثبت" }), "positive");
  assert.equal(getNewsSentiment({ summary: "تحلیل خبر\nحس خبر: منفی" }), "negative");
  assert.equal(getNewsSentiment({ summary: "حس خبر: خنثی" }), "neutral");
});

test("news sentiment accepts the English marker and defaults safely", () => {
  assert.equal(getNewsSentiment({ summary: "sentiment: positive" }), "positive");
  assert.equal(getNewsSentiment({ summary: "Sentiment: NEGATIVE" }), "negative");
  assert.equal(getNewsSentiment({ summary: "No sentiment marker" }), "neutral");
  assert.equal(getNewsSentiment(null), "neutral");
});
