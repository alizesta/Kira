import test from "node:test";
import assert from "node:assert/strict";
import { call } from "./call.js";

test("uses the explicit character scope when the payload omits character_id", async () => {
  const previousWindow = globalThis.window;
  let request;
  globalThis.window = {
    kiraBridge: {
      dispatch(raw, callback) {
        request = JSON.parse(raw);
        const response = JSON.stringify({ ok: true, payload: { result: true } });
        callback(response);
        return Promise.resolve(response);
      }
    }
  };
  try {
    const result = await call("chat.cancel_request", {
      request_id: "req-1",
      partial_status: "cancelled"
    }, "mika");
    assert.equal(result, true);
    assert.equal(request.character_id, "mika");
    assert.equal(request.payload.request_id, "req-1");
  } finally {
    if (previousWindow === undefined) delete globalThis.window;
    else globalThis.window = previousWindow;
  }
});

test("defaults the transport character scope to the payload character_id", async () => {
  const previousWindow = globalThis.window;
  let request;
  globalThis.window = {
    kiraBridge: {
      dispatch(raw, callback) {
        request = JSON.parse(raw);
        const response = JSON.stringify({ ok: true, payload: { result: true } });
        callback(response);
        return Promise.resolve(response);
      }
    }
  };
  try {
    await call("chat.submit_message", { character_id: "ren", text: "hello" });
    assert.equal(request.character_id, "ren");
  } finally {
    if (previousWindow === undefined) delete globalThis.window;
    else globalThis.window = previousWindow;
  }
});
