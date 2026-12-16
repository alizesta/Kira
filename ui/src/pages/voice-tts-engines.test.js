import test from "node:test";
import assert from "node:assert/strict";
import { ttsEngineAvailability, ttsEngineOptions, unavailableTtsEngines } from "./voice-tts-engines.js";

const BASE = [
  { value: "piper", label: "Piper" },
  { value: "kitten", label: "Kitten" },
  { value: "gemini_cloud", label: "Gemini Cloud" }
];

const REPORT = {
  piper: { available: true, reason: null },
  kitten: { available: false, reason: "native_backend_unavailable" },
  cloud_wav: { available: false, reason: "cloud_project_missing" }
};

test("unavailable engines are disabled and labelled", () => {
  const options = ttsEngineOptions(REPORT, BASE, "unavailable");
  assert.deepEqual(options[0], { value: "piper", label: "Piper" });
  assert.equal(options[1].disabled, true);
  assert.equal(options[1].label, "Kitten (unavailable)");
  assert.equal(options[2].disabled, true);
  assert.equal(options[2].label, "Gemini Cloud (unavailable)");
});

test("cloud alias resolves to the shared availability key", () => {
  assert.deepEqual(ttsEngineAvailability({ cloud_wav: { available: true, reason: null } }, "gemini_cloud"), {
    available: true,
    reason: ""
  });
});

test("missing capability report leaves options selectable for older hosts", () => {
  assert.equal(ttsEngineAvailability(undefined, "kitten"), null);
  assert.deepEqual(ttsEngineOptions(undefined, BASE), BASE);
});

test("unavailable list carries the host reason", () => {
  assert.deepEqual(unavailableTtsEngines(REPORT, BASE), [
    { value: "kitten", label: "Kitten", reason: "native_backend_unavailable" },
    { value: "gemini_cloud", label: "Gemini Cloud", reason: "cloud_project_missing" }
  ]);
});
