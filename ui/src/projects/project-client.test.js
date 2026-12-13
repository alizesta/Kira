import test from "node:test";
import assert from "node:assert/strict";
import { createProjectClient } from "./project-client.js";

test("Projects client scopes every command to the Kode character", () => {
  const calls = [];
  const client = createProjectClient((...args) => { calls.push(args); });
  client.list();
  client.add("C:/work", "Work");
  client.select("project-1");
  client.remove("project-1");
  assert.deepEqual(calls, [
    ["project.list", {}, "kira"],
    ["project.add", { path: "C:/work", name: "Work" }, "kira"],
    ["project.select", { project_id: "project-1" }, "kira"],
    ["project.remove", { project_id: "project-1" }, "kira"]
  ]);
});

test("Projects client omits optional names and rejects empty identifiers", () => {
  const calls = [];
  const client = createProjectClient((...args) => { calls.push(args); });
  client.add("C:/work", " ");
  assert.deepEqual(calls, [["project.add", { path: "C:/work" }, "kira"]]);
  assert.throws(() => client.add(" "), /path is required/);
  assert.throws(() => client.select(" "), /Project id is required/);
  assert.throws(() => client.remove(" "), /Project id is required/);
});

test("Projects client requires an injected bridge transport", () => {
  assert.throws(() => createProjectClient(null), /Core bridge transport/);
});
