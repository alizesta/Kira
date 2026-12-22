import test from "node:test";
import assert from "node:assert/strict";
import { getNewsHealth, getNewsMetadata, getNewsSentiment } from "./news-presentation.js";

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


test("news metadata exposes only explicit bounded structured fields", () => {
  const metadata = getNewsMetadata({
    confidence: "reported",
    importance: "high",
    sentiment: "positive",
    update_state: "corrected",
    corroboration_count: 3,
    published_at: "2026-12-15T10:00:00Z",
    updated_at: "2026-12-15T12:00:00Z",
    supporting_sources: [
      { source_label: "Publisher A", url: "https://news.example/story", published_at: "2026-12-15" },
      { source_label: "Unsafe", url: "javascript:alert(1)" },
      { source_label: "No URL" }
    ]
  });
  assert.equal(metadata.confidence, "reported");
  assert.equal(metadata.importance, "high");
  assert.equal(metadata.sentiment, "positive");
  assert.equal(metadata.updateState, "corrected");
  assert.equal(metadata.corroborationCount, 3);
  assert.equal(metadata.sources.length, 3, "label-only sources remain visible without becoming clickable");
  assert.equal(metadata.sources[0].url, "https://news.example/story");
  assert.equal(metadata.sources[1].url, "");
  assert.equal(metadata.sources[2].url, "");
});

test("legacy posts do not receive inferred confidence, importance or revision metadata", () => {
  const metadata = getNewsMetadata({
    summary: "سطح اطمینان: تأییدشده\\nحس خبر: مثبت",
    source: "Legacy publisher",
    url: "https://legacy.example/story"
  });
  assert.equal(metadata.confidence, "");
  assert.equal(metadata.importance, "");
  assert.equal(metadata.sentiment, "");
  assert.equal(metadata.updateState, "");
  assert.equal(metadata.corroborationCount, null);
  assert.deepEqual(metadata.sources, []);
});

test("news metadata rejects unknown enums and clamps source/corroboration bounds", () => {
  const metadata = getNewsMetadata({
    confidence: "certain",
    importance: "breaking",
    update_state: "deleted",
    corroboration_count: 999999,
    sources: Array.from({ length: 20 }, (_, i) => ({ label: `Source ${i}`, url: `https://source${i}.example/` }))
  });
  assert.equal(metadata.confidence, "");
  assert.equal(metadata.importance, "");
  assert.equal(metadata.updateState, "");
  assert.equal(metadata.corroborationCount, 1000);
  assert.equal(metadata.sources.length, 12);
});


test("AIWU metadata accepts conflicting revisions and backend evidence field names", () => {
  const metadata = getNewsMetadata({
    confidence: "confirmed",
    importance: "urgent",
    sentiment: "negative",
    update_state: "conflicting",
    corroboration_count: 2,
    published_at: "2027-01-15T10:00:00Z",
    updated_at: 1800000060,
    sources: [
      { url: "https://publisher-a.example/story", source_label: "Publisher A", publisher_key: "publisher:a" },
      { url: "https://publisher-b.example/story", source_label: "Publisher B", publisher_key: "publisher:b" }
    ]
  });
  assert.equal(metadata.updateState, "conflicting");
  assert.equal(metadata.sources.length, 2);
  assert.equal(metadata.sources[0].label, "Publisher A");
  assert.equal(metadata.sources[1].label, "Publisher B");
  assert.equal(metadata.corroborationCount, 2);
  assert.equal(metadata.importance, "urgent");
});


test("news health preserves typed HTTP and bounded pipeline failure codes", () => {
  const codes = [
    "http_503", "fetch_capacity_timeout", "fetch_limiter_poisoned",
    "cache_miss_304", "address_is_not_allowed", "cancelled"
  ];
  const health = getNewsHealth({
    source_health: codes.map((error_code, index) => ({
      source_key: String(index), status: error_code === "cancelled" ? "cancelled" : "fetch_error", error_code
    }))
  });
  assert.deepEqual(health.sources.map(source => source.errorCode), codes);
  assert.equal(health.sources.at(-1).status, "cancelled");
});

test("news metadata treats null and non-numeric corroboration as absent", () => {
  for (const corroboration_count of [null, true, false, "", "not-a-number"]) {
    assert.equal(getNewsMetadata({ corroboration_count }).corroborationCount, null);
  }
  assert.equal(getNewsMetadata({ corroboration_count: 0 }).corroborationCount, 0);
  assert.equal(getNewsMetadata({ corroboration_count: "2" }).corroborationCount, 2);
});

test("news source links reject credential-bearing URLs and bound source timestamps", () => {
  const metadata = getNewsMetadata({
    sources: [
      { source_label: "Credential URL", url: "https://user:secret@publisher.example/story" },
      { source_label: "Safe URL", url: "https://publisher.example/story", published_at: "x".repeat(200) }
    ]
  });
  assert.equal(metadata.sources[0].url, "");
  assert.equal(metadata.sources[1].url, "https://publisher.example/story");
  assert.equal(metadata.sources[1].publishedAt.length, 80);
});


test("news metadata rejects oversized external source URLs", () => {
  const metadata = getNewsMetadata({
    sources: [{ source_label: "Oversized", url: "https://publisher.example/" + "a".repeat(4096) }]
  });
  assert.equal(metadata.sources.length, 1);
  assert.equal(metadata.sources[0].url, "");
});
