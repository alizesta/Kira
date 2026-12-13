import assert from "node:assert/strict";
import test from "node:test";
import { readTurnAttachments, replacementMetadata } from "./turn-edit-contract.js";

test("reads attachments from the Core response object", () => {
  const attachments = [{ kind: "text", name: "notes.md", text: "hello" }];
  assert.deepEqual(readTurnAttachments({ attachments }), attachments);
});

test("rejects the obsolete bare-array attachment response", () => {
  assert.throws(() => readTurnAttachments([{ kind: "image", name: "a.png" }]), /invalid turn-attachments response/);
  assert.throws(() => readTurnAttachments({}), /invalid turn-attachments response/);
});

test("builds canonical edit and regenerate metadata", () => {
  assert.deepEqual(replacementMetadata("edit", "turn-7"), { action: "edit", replaces_turn_id: "turn-7" });
  assert.deepEqual(replacementMetadata("regenerate", "turn-8"), { action: "regenerate", replaces_turn_id: "turn-8" });
});

test("rejects invalid replacement actions and missing turn ids", () => {
  assert.throws(() => replacementMetadata("replace_user", "turn-1"), /valid replacement action/);
  assert.throws(() => replacementMetadata("edit", ""), /valid replacement action/);
});
