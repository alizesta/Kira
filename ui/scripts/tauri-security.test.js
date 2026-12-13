import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";

const base = new URL("../src-tauri/", import.meta.url);
const conf = JSON.parse(readFileSync(new URL("tauri.conf.json", base), "utf8"));
const caps = readdirSync(new URL("capabilities/", base)).map((f) => JSON.parse(readFileSync(new URL(`capabilities/${f}`, base), "utf8")));

test("production CSP is local-only with no eval, remote script/connect or framing", () => {
  const csp = conf.app.security.csp;
  assert.ok(!/unsafe-eval|https?:\/\/(?!ipc\.localhost)|\*/.test(csp.replace("http://ipc.localhost", "")), csp);
  assert.match(csp, /script-src 'self'(;|$)/);
  for (const d of ["object-src 'none'", "base-uri 'none'", "frame-ancestors 'none'", "form-action 'none'"]) assert.ok(csp.includes(d), d);
});

test("capabilities are per-window, least-privilege, and grant no shell, process or arbitrary fs write", () => {
  assert.deepEqual(caps.map((c) => c.windows.join()).sort(), ["companion", "main"]);
  for (const cap of caps) {
    assert.equal(cap.windows.length, 1);
    for (const p of cap.permissions) {
      assert.ok(typeof p === "string", "no scoped object grants");
      assert.ok(!/shell|process|fs:allow-(write|remove|rename|copy|mkdir)|fs:default|:default$/.test(p), `${cap.identifier}: ${p}`);
    }
  }
  const companion = caps.find((c) => c.windows[0] === "companion").permissions;
  assert.ok(!companion.some((p) => /clipboard|dialog|fs:|notification/.test(p)), "companion must not get file/clipboard/dialog access");
});
