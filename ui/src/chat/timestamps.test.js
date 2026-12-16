import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { parseStoredTimestamp } from "./timestamps.js";

test("zone-less SQLite timestamps are UTC", () => {
  assert.equal(parseStoredTimestamp("2026-12-15 12:34:56").toISOString(), "2026-12-15T12:34:56.000Z");
  assert.equal(parseStoredTimestamp("2026-12-15T12:34:56").toISOString(), "2026-12-15T12:34:56.000Z");
});

test("explicit zones and invalid input are preserved", () => {
  assert.equal(parseStoredTimestamp("2026-12-15T12:34:56Z").toISOString(), "2026-12-15T12:34:56.000Z");
  assert.equal(parseStoredTimestamp("2026-12-15T16:04:56+03:30").toISOString(), "2026-12-15T12:34:56.000Z");
  assert.ok(Number.isNaN(parseStoredTimestamp("garbage").getTime()));
});

test("same instant renders identically regardless of process timezone", () => {
  const code = `import {parseStoredTimestamp as p} from "./timestamps.js";process.stdout.write(String(p("2026-07-01 09:00:00").getTime()))`;
  const outs = ["UTC", "Asia/Tehran", "America/New_York"].map(TZ =>
    execFileSync(process.execPath, ["--input-type=module", "-e", code], { cwd: import.meta.dirname, env: { ...process.env, TZ } }).toString());
  assert.equal(new Set(outs).size, 1);
});
