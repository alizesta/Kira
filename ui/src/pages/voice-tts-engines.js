const AVAILABILITY_KEYS = {
  piper: "piper",
  kitten: "kitten",
  gemini_cloud: "cloud_wav",
  cloud_wav: "cloud_wav"
};

export function ttsEngineAvailability(engines, engine) {
  const key = AVAILABILITY_KEYS[String(engine || "").trim().toLowerCase()];
  if (!key || !engines || typeof engines !== "object") return null;
  const entry = engines[key];
  if (!entry || typeof entry !== "object") return null;
  return { available: entry.available === true, reason: typeof entry.reason === "string" ? entry.reason : "" };
}

export function ttsEngineOptions(engines, baseOptions, unavailableLabel = "unavailable") {
  return baseOptions.map(option => {
    const availability = ttsEngineAvailability(engines, option.value);
    if (availability && !availability.available) {
      return { ...option, label: `${option.label} (${unavailableLabel})`, disabled: true };
    }
    return option;
  });
}

export function unavailableTtsEngines(engines, baseOptions) {
  return baseOptions.flatMap(option => {
    const availability = ttsEngineAvailability(engines, option.value);
    return availability && !availability.available
      ? [{ value: option.value, label: option.label, reason: availability.reason }]
      : [];
  });
}
