import test from "node:test";
import assert from "node:assert/strict";
import { ensureGeminiLiveSession, isGeminiLiveReady, waitForGeminiLiveReady } from "./gemini-live-session.js";

const ready = { phase: "ready", opening: false, active_route: "gemini_live" };

test("Gemini Live readiness requires the completed handshake and exact route", () => {
  assert.equal(isGeminiLiveReady(ready), true);
  assert.equal(isGeminiLiveReady({ ...ready, opening: true }), false);
  assert.equal(isGeminiLiveReady({ ...ready, active_route: "local" }), false);
  assert.equal(isGeminiLiveReady({ phase: "ready", opening: true }), false);
});

test("an existing Gemini Live session is reused without restarting the microphone", async () => {
  const calls = [];
  const result = await ensureGeminiLiveSession(async (command, payload) => {
    calls.push([command, payload]);
    return ready;
  });
  assert.equal(result.started, false);
  assert.deepEqual(result.status, ready);
  assert.deepEqual(calls, [["voice.status", undefined]]);
});

test("an idle Voice service starts Gemini Live and waits for ready", async () => {
  const calls = [];
  const statuses = [
    { phase: "ready", opening: false, active_route: null },
    { phase: "ready", opening: true, active_route: null },
    ready
  ];
  const result = await ensureGeminiLiveSession(async (command, payload) => {
    calls.push([command, payload]);
    if (command === "voice.status") return statuses.shift();
    if (command === "voice.update_settings") return { written: ["voice_engine"] };
    if (command === "voice.command") return { accepted: true, opening: true, started: true };
    throw new Error("unexpected command: " + command);
  }, { pollIntervalMs: 1, sleep: async () => {} });

  assert.equal(result.started, true);
  assert.deepEqual(result.status, ready);
  assert.deepEqual(calls.map(([command]) => command), [
    "voice.status", "voice.update_settings", "voice.command", "voice.status", "voice.status"
  ]);
  assert.deepEqual(calls[1][1], { values: { voice_engine: "gemini_live" } });
  assert.deepEqual(calls[2][1], { operation: "start", route: "gemini_live" });
});

test("a session already opening is awaited without issuing a duplicate start", async () => {
  const calls = [];
  const statuses = [
    { phase: "ready", opening: true, active_route: null },
    ready
  ];
  const result = await ensureGeminiLiveSession(async command => {
    calls.push(command);
    return statuses.shift();
  }, { pollIntervalMs: 1, sleep: async () => {} });
  assert.equal(result.started, false);
  assert.deepEqual(calls, ["voice.status", "voice.status"]);
});

test("an active Local session is not silently interrupted or replaced", async () => {
  const calls = [];
  await assert.rejects(
    ensureGeminiLiveSession(async command => {
      calls.push(command);
      return { phase: "ready", opening: false, active_route: "local" };
    }),
    /Local Voice session is active/
  );
  assert.deepEqual(calls, ["voice.status"]);
});

test("the actual Host startup failure is surfaced instead of a generic readiness error", async () => {
  await assert.rejects(
    waitForGeminiLiveReady(async () => ({
      phase: "ready",
      opening: false,
      active_route: null,
      last_error_code: "voice.live_initialization_failed",
      last_error_message: "Gemini Live could not be initialized.",
      last_error_detail: "gemini-live-1 · Google key slot 1: Gemini WebSocket handshake returned HTTP 503"
    })),
    /Gemini WebSocket handshake returned HTTP 503/
  );
});

test("an opening session times out within the supplied budget", async () => {
  let now = 0;
  await assert.rejects(
    waitForGeminiLiveReady(
      async () => ({ phase: "ready", opening: true, active_route: null }),
      {
        timeoutMs: 10,
        pollIntervalMs: 5,
        now: () => now,
        sleep: async ms => { now += ms; }
      }
    ),
    /did not become ready within 1 second/
  );
});

test("the default UI deadline allows the Host's bounded startup fallback chain to finish", async () => {
  let now = 0;
  const result = await waitForGeminiLiveReady(async () => {
    if (now >= 80_000) return ready;
    return { phase: "ready", opening: true, active_route: null };
  }, {
    pollIntervalMs: 1000,
    now: () => now,
    sleep: async ms => { now += ms; }
  });

  assert.deepEqual(result, ready);
  assert.ok(now >= 80_000);
  assert.ok(now < 90_000);
});
