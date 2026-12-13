import test from "node:test";
import assert from "node:assert/strict";
import { normalizeVisionState } from "./vision-state.js";

test("Vision state maps persisted Host settings into the panel view model", () => {
  const state = normalizeVisionState({
    settings: {
      desktop_vision_enabled: true,
      eye_mode_profile: "story",
      desktop_vision_monitor_id: "DISPLAY-2",
      eye_live_min_interval_seconds: 4,
      eye_live_max_frames_per_minute: 12
    },
    capture_available: true,
    vision_mode: "fast"
  });
  assert.equal(state.eye_mode_enabled, true);
  assert.equal(state.profile, "story");
  assert.equal(state.monitor_id, "DISPLAY-2");
  assert.equal(state.interval_seconds, 4);
  assert.equal(state.frames_per_minute, 12);
  assert.equal(state.capture_available, true);
  assert.equal(state.vision_mode, "fast");
});

test("Vision state never infers permissions from preferences or capture availability", () => {
  const state = normalizeVisionState({
    settings: { desktop_vision_enabled: true },
    capture_available: true
  });
  assert.deepEqual(state.permissions, {});
  assert.equal(state.eye_mode_enabled, true);
  assert.equal(state.capture_available, true);
});

test("explicit normalized fields take precedence and defaults are stable", () => {
  const state = normalizeVisionState({
    settings: { desktop_vision_enabled: false, eye_mode_profile: "story" },
    eye_mode_enabled: true,
    profile: "competitive_safe",
    monitor_id: "explicit",
    interval_seconds: 8,
    frames_per_minute: 9,
    permissions: { vision_capture: false }
  });
  assert.equal(state.eye_mode_enabled, true);
  assert.equal(state.profile, "competitive_safe");
  assert.equal(state.monitor_id, "explicit");
  assert.equal(state.interval_seconds, 8);
  assert.equal(state.frames_per_minute, 9);
  assert.deepEqual(state.permissions, { vision_capture: false });
  assert.deepEqual(normalizeVisionState({}).permissions, {});
});
