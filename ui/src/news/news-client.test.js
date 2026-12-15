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
    ["news.list", { character_id: "mika", limit: 25, offset: 0 }, "mika"],
    ["news.refresh", { character_id: "mika" }, "mika"]
  ]);
});

test("News client applies a bounded default list limit", async () => {
  const calls = [];
  const client = createNewsClient((...args) => { calls.push(args); });
  client.list("kira");
  assert.deepEqual(calls, [["news.list", { character_id: "kira", limit: 50, offset: 0 }, "kira"]]);
});

test("News client rejects invalid character scope and list limits before IPC", () => {
  const client = createNewsClient(() => assert.fail("transport must not be called"));
  assert.throws(() => client.list(""), /character id/);
  assert.throws(() => client.list("kira", 0), /between 1 and 50/);
  assert.throws(() => client.list("kira", 51), /between 1 and 50/);
  assert.throws(() => client.list("kira", 50, -1), /between 0 and 180/);
  assert.throws(() => client.list("kira", 50, 181), /between 0 and 180/);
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


test("News client sends bounded continuation offsets", async () => {
  const calls = [];
  const client = createNewsClient((...args) => { calls.push(args); });
  await client.list("ren", 25, 50);
  assert.deepEqual(calls, [["news.list", { character_id: "ren", limit: 25, offset: 50 }, "ren"]]);
});


test("AIWU list metadata and read-aloud stay scoped to each character", async () => {
  const calls = [];
  const pages = new Map([
    ["kira", { posts: [{ title: "Kira editorial post", confidence: "reported", sources: [{ url: "https://kira.example/story" }] }] }],
    ["ren", { posts: [{ title: "Ren editorial post", confidence: "confirmed", sources: [{ url: "https://ren.example/story" }] }] }],
    ["mika", { posts: [{ title: "Mika editorial post", confidence: "unverified", sources: [{ url: "https://mika.example/story" }] }] }]
  ]);
  const client = createNewsClient((command, payload, owner) => {
    calls.push({ command, payload, owner });
    if (command === "news.list") return Promise.resolve(pages.get(owner));
    return Promise.resolve({ accepted: true });
  });

  for (const character of ["kira", "ren", "mika"]) {
    const page = await client.list(character);
    assert.equal(page.posts.length, 1);
    assert.ok(page.posts[0].url.startsWith("https://") || page.posts[0].sources[0].url.startsWith("https://"));
    await client.speak(character, page.posts[0].title);
  }

  assert.deepEqual(calls.map(call => [call.command, call.owner]), [
    ["news.list", "kira"], ["voice.speak", "kira"],
    ["news.list", "ren"], ["voice.speak", "ren"],
    ["news.list", "mika"], ["voice.speak", "mika"]
  ]);
  assert.equal(calls[0].payload.character_id, "kira");
  assert.equal(calls[2].payload.character_id, "ren");
  assert.equal(calls[4].payload.character_id, "mika");
});
