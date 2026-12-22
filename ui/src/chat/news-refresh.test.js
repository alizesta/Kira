import test from "node:test";
import assert from "node:assert/strict";
import { refreshCharacterNews } from "./news-refresh.js";

test("both IPCs use the character captured at start even if the active one changes", async () => {
  let active = "A";
  const seen = [];
  const call = async (cmd, payload, scope) => {
    seen.push([cmd, payload.character_id, scope]);
    if (cmd === "news.refresh") active = "B";
    return cmd === "news.list" ? [1] : true;
  };
  const r = await refreshCharacterNews({ call, characterId: "A", getActiveCharacter: () => active });
  assert.deepEqual(seen.map(s => s.slice(1)), [["A", "A"], ["A", "A"]]);
  assert.equal(r.applied, false);
});

test("applies when the character is unchanged and reports core rejection", async () => {
  const ok = await refreshCharacterNews({ call: async c => (c === "news.list" ? [7] : true), characterId: "A", getActiveCharacter: () => "A" });
  assert.deepEqual([ok.applied, ok.news], [true, [7]]);
  const rej = await refreshCharacterNews({ call: async () => ({ success: false }), characterId: "A", getActiveCharacter: () => "A" });
  assert.equal(rej.rejected, true);
});
