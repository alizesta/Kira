import test from "node:test";
import assert from "node:assert/strict";
import { getNewsHealth, getNewsSentiment } from "./news-presentation.js";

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


test("news health normalizes character and per-source diagnostics", () => {
  const health = getNewsHealth({
    character_health: {
      status: "degraded", source_count: 2, healthy_sources: 1,
      empty_sources: 0, failed_sources: 1, stale_sources: 0,
      last_attempt_at: 100, oldest_last_success_at: 90
    },
    source_health: [
      { source_key: "economy::primary", source_label: "Primary", status: "success",
        last_attempt_at: 100, last_success_at: 100, item_count: 4, duration_ms: 25 },
      { source_key: "economy::backup", source_label: "Backup", status: "fetch_error",
        last_attempt_at: 100, last_success_at: 90, item_count: 0, duration_ms: 7000, error_code: "timeout",
        url: "https://private.example/feed" }
    ]
  });
  assert.equal(health.status, "degraded");
  assert.equal(health.sourceCount, 2);
  assert.equal(health.failedSources, 1);
  assert.equal(health.sources[1].errorCode, "timeout");
  assert.equal("url" in health.sources[1], false);
});

test("news health defaults safely for legacy and malformed responses", () => {
  assert.deepEqual(getNewsHealth({}), {
    status: "unknown", sourceCount: 0, healthySources: 0, emptySources: 0,
    failedSources: 0, staleSources: 0, lastAttemptAt: 0, oldestLastSuccessAt: 0, sources: []
  });
  const health = getNewsHealth({
    character_health: { status: "surprise", source_count: -1 },
    source_health: [{ status: "unexpected", source_label: "x".repeat(300), error_code: "https://private.example/secret" }]
  });
  assert.equal(health.status, "unknown");
  assert.equal(health.sourceCount, 0);
  assert.equal(health.sources[0].status, "fetch_error");
  assert.equal(health.sources[0].label.length, 100);
  assert.equal(health.sources[0].errorCode, "fetch_failed");
  assert.equal(health.sources[0].errorCode.includes("private.example"), false);
});
