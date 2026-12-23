import test from "node:test";
import assert from "node:assert/strict";
import { geminiLiveStartupFailure, isGeminiLiveReady } from "./live-status.js";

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

test("reports a completed Local fallback as unavailable for Eye Vision", () => {
  assert.equal(geminiLiveStartupFailure({
    phase: "ready",
    opening: false,
    active_route: "local"
  }), "Gemini Live was requested, but the local voice route became active instead.");
});

test("reports provider startup errors as soon as the Host finishes opening", () => {
  assert.equal(geminiLiveStartupFailure({
    phase: "ready",
    opening: false,
    active_route: null,
    last_error_code: "voice.live_initialization_failed",
    last_error_message: "Gemini Live could not connect."
  }), "Gemini Live could not connect. (voice.live_initialization_failed)");
});

test("does not report stale errors while a new route is still opening", () => {
  assert.equal(geminiLiveStartupFailure({
    phase: "ready",
    opening: true,
    active_route: null,
    last_error_code: "old_error",
    last_error_message: "Old startup failure."
  }), "");
});

test("does not treat an empty pre-start snapshot as a completed failure", () => {
  assert.equal(geminiLiveStartupFailure({
    phase: "ready",
    opening: false,
    active_route: null
  }), "");
});
