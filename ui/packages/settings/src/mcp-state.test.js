import test from "node:test";
import assert from "node:assert/strict";
import { mcpRuntimeDescription } from "./mcp-state.js";

test("every Host runtime state has text in both languages and none claims tools are unimplemented", () => {
  for (const state of ["disabled", "no_servers", "starting", "connected", "degraded", "failed", "not_connected"]) {
    for (const fa of [true, false]) {
      const { label, help } = mcpRuntimeDescription(state, fa);
      assert.ok(label && help, state);
      assert.ok(!/not enabled in Core|هنوز در هسته فعال نیست/.test(help));
    }
  }
});

test("connected state explains allow-list and policy gating", () => {
  assert.match(mcpRuntimeDescription("connected", false).help, /allow-list/);
  assert.match(mcpRuntimeDescription("disabled", false).help, /no MCP tools/);
});

test("unknown state falls back without throwing", () => {
  assert.equal(mcpRuntimeDescription("weird", false).label, "weird");
});
