import test from "node:test";
import assert from "node:assert/strict";
import { createNewsClient } from "./news-client.js";

test("News client routes list calls through the shared bridge with character scope", async () => {
  const calls = [];
  const client = createNewsClient((...args) => {
    calls.push(args);
    return Promise.resolve({ posts: [] });
  });

  await client.list("mika", 25);
  await client.refresh("mika");
  assert.deepEqual(calls, [
    ["news.list", { character_id: "mika", limit: 25 }, "mika"],
    ["news.refresh", { character_id: "mika" }, "mika"]
  ]);
});

test("News client applies a bounded default list limit", async () => {
  const calls = [];
  const client = createNewsClient((...args) => { calls.push(args); });
  client.list("kira");
  assert.deepEqual(calls, [["news.list", { character_id: "kira", limit: 50 }, "kira"]]);
});

test("News client rejects invalid character scope and list limits before IPC", () => {
  const client = createNewsClient(() => assert.fail("transport must not be called"));
  assert.throws(() => client.list(""), /character id/);
  assert.throws(() => client.list("kira", 0), /between 1 and 100/);
  assert.throws(() => client.list("kira", 101), /between 1 and 100/);
  assert.throws(() => client.refresh(""), /character id/);
});

test("News client validates settings keys and read-aloud payloads", () => {
  const client = createNewsClient(() => undefined);
  assert.throws(() => client.getSettings(["ok", ""]), /non-empty strings/);
  assert.throws(() => client.speak("mika", "  "), /character id and text/);
});

test("News client exposes the expected feature command mapping", async () => {
  const calls = [];
  const client = createNewsClient((...args) => { calls.push(args); });
  client.listCharacters();
  client.getSettings(["active_character_id", "news_health_region"]);
  client.saveRegion({ city: "Utrecht", country: "Netherlands" });
  client.speak("mika", "Hello");
  assert.deepEqual(calls, [
    ["character.list", {}],
    ["settings.get", { keys: ["active_character_id", "news_health_region"] }],
    ["settings.set", { key: "news_health_region", value: { city: "Utrecht", country: "Netherlands" } }],
    ["voice.speak", { character_id: "mika", text: "Hello", test: false }, "mika"]
  ]);
});
