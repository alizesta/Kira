import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const app = readFileSync(new URL("../src/App.jsx", import.meta.url), "utf8");
const probe = readFileSync(new URL("../src/performance/PerformanceProbe.jsx", import.meta.url), "utf8");

test("the main UI mounts the opt-in performance recorder", () => {
  assert.match(app, /import PerformanceProbe from ["']\.\/performance\/PerformanceProbe\.jsx["']/);
  assert.match(app, /<PerformanceProbe locale=\{locale\} \/>/);
});

test("the performance recorder captures bounded timing metadata without stream text", () => {
  assert.match(probe, /kira-performance-stream-chunk/);
  assert.match(probe, /boundedPush\(active\.latencies\[kind\]/);
  assert.match(probe, /kira\.ui\.performance\.v1/);
  assert.doesNotMatch(probe, /detail:\s*\{[^}]*\bchunk\s*:/s);
});
