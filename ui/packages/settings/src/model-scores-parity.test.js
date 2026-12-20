import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

// OPT-092: the Keys page ranking and the Rust gateway must score models identically.
const rust = readFileSync(new URL("../../../../rust/kira_chat/src/strategy.rs", import.meta.url), "utf8");
const ui = readFileSync(new URL("./KeysPanel.tsx", import.meta.url), "utf8");

function table(text, re) {
  const out = {};
  for (const m of text.matchAll(re)) out[m[1]] = [m[2], m[3], m[4]].map(Number);
  return out;
}

test("Keys UI model scores equal the Rust strategy scores", () => {
  const fromRust = table(rust, /"([a-z0-9.\-]+)"\s*=>\s*\(([\d.]+),\s*([\d.]+),\s*([\d.]+)\)/g);
  const fromUi = table(ui, /"([a-z0-9.\-]+)":\s*\[([\d.]+),\s*([\d.]+),\s*([\d.]+)\]/g);
  assert.ok(Object.keys(fromRust).length >= 4);
  assert.deepEqual(fromUi, fromRust);
});
