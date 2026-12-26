import test from "node:test";
import assert from "node:assert/strict";
import { call, isTauriAvailable, subscribeEvents } from "./call.js";

function withTauri(api, run) {
  const previous = globalThis.window;
  globalThis.window = { __TAURI__: api };
  return Promise.resolve().then(run).finally(() => {
    if (previous === undefined) delete globalThis.window;
    else globalThis.window = previous;
  });
}

test("dispatches a correlated v1 envelope through the narrow Tauri command", async () => {
  await withTauri({ core: { invoke: async (command, args) => {
    assert.equal(command, "aone_host_dispatch");
    const request = JSON.parse(args.rawJson);
    assert.equal(request.protocol_version, 1);
    assert.equal(request.command, "chat.cancel_request");
    assert.equal(request.character_id, "mika");
    assert.equal(request.payload.request_id, "req-1");
    return JSON.stringify({ protocol_version: 1, request_id: request.request_id, ok: true, payload: { result: true } });
  } } }, async () => {
    assert.equal(await call("chat.cancel_request", { request_id: "req-1" }, "mika"), true);
    assert.equal(isTauriAvailable(), false);
  });
});

test("rejects mismatched request correlation instead of accepting a stale response", async () => {
  await withTauri({ core: { invoke: async () =>
    JSON.stringify({ protocol_version: 1, request_id: "other", ok: true, payload: {} })
  } }, async () => {
    await assert.rejects(call("session.list", {}), error => error.code === "invalid_response");
  });
});

test("subscribes to the scoped Host event channel and releases the native listener", async () => {
  let receive;
  let released = false;
  await withTauri({ event: { listen: async (name, handler) => {
    assert.equal(name, "aone-ipc-event");
    receive = handler;
    return () => { released = true; };
  } } }, async () => {
    const seen = [];
    const stop = await subscribeEvents(value => seen.push(JSON.parse(value)));
    receive({ payload: {
      protocol_version: 1, event_id: "evt-42", event_type: "stream_chunk_received",
      character_id: "mika", session_id: "s-mika", payload: { request_id: "r1", chunk: "hi", truncated: true }
    } });
    assert.equal(seen[0].kind, "stream");
    assert.equal(seen[0].stream.character_id, "mika");
    assert.equal(seen[0].stream.session_id, "s-mika");
    assert.equal(seen[0].stream.sequence, 42);
    assert.equal(seen[0].stream.truncated, true);
    stop();
    assert.equal(released, true);
  });
});

test("preserves timeout still_running and request handle metadata on bridge errors", async () => {
  await withTauri({ core: { invoke: async (_command, args) => {
    const request = JSON.parse(args.rawJson);
    return JSON.stringify({
      protocol_version: 1,
      request_id: request.request_id,
      ok: false,
      payload: {},
      error: {
        code: "request_timeout",
        message: "The Host request exceeded its response deadline.",
        recoverable: true,
        still_running: true,
        request_handle: request.request_id
      }
    });
  } } }, async () => {
    await assert.rejects(call("chat.submit_message", { text: "hello" }), error => {
      assert.equal(error.code, "request_timeout");
      assert.equal(error.stillRunning, true);
      assert.match(error.requestHandle, /^ui-/);
      return true;
    });
  });
});

test("infers the transport scope from a character-scoped payload", async () => {
  await withTauri({ core: { invoke: async (_command, args) => {
    const request = JSON.parse(args.rawJson);
    assert.equal(request.character_id, "ren");
    return JSON.stringify({ protocol_version: 1, request_id: request.request_id, ok: true, payload: { result: true } });
  } } }, async () => {
    assert.equal(await call("emotion.current", { character_id: "ren" }), true);
  });
});

test("fallback request IDs stay unique when clock and random entropy repeat", async () => {
  const previousCrypto = Object.getOwnPropertyDescriptor(globalThis, "crypto");
  const previousNow = Date.now;
  const previousRandom = Math.random;
  const requestIds = [];

  try {
    Object.defineProperty(globalThis, "crypto", {
      configurable: true,
      value: undefined
    });
    Date.now = () => 123456789;
    Math.random = () => 0.5;

    await withTauri({ core: { invoke: async (_command, args) => {
      const request = JSON.parse(args.rawJson);
      requestIds.push(request.request_id);
      return JSON.stringify({
        protocol_version: 1,
        request_id: request.request_id,
        ok: true,
        payload: { result: true }
      });
    } } }, async () => {
      await Promise.all([
        call("session.list", {}),
        call("session.list", {}),
        call("session.list", {})
      ]);
    });
  } finally {
    Date.now = previousNow;
    Math.random = previousRandom;
    if (previousCrypto) Object.defineProperty(globalThis, "crypto", previousCrypto);
    else delete globalThis.crypto;
  }

  assert.equal(requestIds.length, 3);
  assert.equal(new Set(requestIds).size, 3);
  assert.ok(requestIds.every(id => /^ui-[^-]+-[^-]+-[a-z0-9]+$/.test(id)));
  assert.ok(requestIds.every(id => id.endsWith("-i")), "Math.random fallback should be used when Web Crypto is absent");
});
