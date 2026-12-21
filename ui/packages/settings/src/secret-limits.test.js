import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { MAX_SECRET_BYTES, secretByteLength, secretTooLong } from "./secret-limits.js";

test("limit is measured in UTF-8 bytes, not characters", () => {
  assert.equal(MAX_SECRET_BYTES, 2560);
  assert.equal(secretTooLong("é".repeat(1280)), false); // 2560 bytes
  assert.equal(secretTooLong("é".repeat(1281)), true); // 2562 bytes, 1281 chars
  assert.equal(secretTooLong("a".repeat(2560)), false);
  assert.equal(secretTooLong("a".repeat(2561)), true);
  assert.equal(secretByteLength("  abc \n"), 3);
});

test("IPC schema and Rust constant agree with the UI limit", async () => {
  const schema = JSON.parse(await readFile(new URL("../../../../kira/ui_bridge/ui-bridge-v1.schema.json", import.meta.url), "utf8"));
  assert.equal(schema["x-kira-commands"]["settings.set_secret"].properties.value.maxLength, MAX_SECRET_BYTES);
  const rust = await readFile(new URL("../../../../rust/kira_app/src/settings/schema.rs", import.meta.url), "utf8");
  assert.match(rust, new RegExp(`MAX_SECRET_LEN: usize = ${MAX_SECRET_BYTES};`));
});
