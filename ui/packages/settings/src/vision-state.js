/**
 * Normalize the Host's Vision settings-map response into the view model used
 * by VisionPanel. Missing authorization fields remain missing: preferences
 * must never be presented as granted capabilities.
 */
export function normalizeVisionState(snapshot) {
  const source = snapshot && typeof snapshot === "object" && !Array.isArray(snapshot) ? snapshot : {};
  const settings = source.settings && typeof source.settings === "object" && !Array.isArray(source.settings)
    ? source.settings
    : {};
  const first = (direct, setting, fallback) => direct ?? settings[setting] ?? fallback;

  return {
    ...settings,
    ...source,
    eye_mode_enabled: first(source.eye_mode_enabled, "desktop_vision_enabled", false) === true,
    profile: String(first(source.profile, "eye_mode_profile", "competitive_safe")),
    monitor_id: String(first(source.monitor_id, "desktop_vision_monitor_id", "")),
    interval_seconds: first(source.interval_seconds, "eye_live_min_interval_seconds", 2),
    frames_per_minute: first(source.frames_per_minute, "eye_live_max_frames_per_minute", 30),
    permissions: source.permissions && typeof source.permissions === "object" && !Array.isArray(source.permissions)
      ? source.permissions
      : {}
  };
}
