import test from "node:test";
import assert from "node:assert/strict";
import { isGeminiLiveReady } from "./live-status.js";

test("accepts the Host's fully ready Gemini Live status", () => {
  assert.equal(isGeminiLiveReady({
    phase: "ready",
    opening: false,
    active_route: "gemini_live",
    available: true,
    call_active: true
  }), true);
});

test("does not treat an accepted but still-opening route as ready", () => {
  assert.equal(isGeminiLiveReady({
    phase: "ready",
    opening: true,
    active_route: null,
    call_active: true
  }), false);
});

test("rejects local, stopped, and incomplete voice status", () => {
  assert.equal(isGeminiLiveReady({ phase: "ready", opening: false, active_route: "local" }), false);
  assert.equal(isGeminiLiveReady({ phase: "stopped", opening: false, active_route: null }), false);
  assert.equal(isGeminiLiveReady({ voice_session_active: true, route: { route: "gemini_live" } }), false);
});
