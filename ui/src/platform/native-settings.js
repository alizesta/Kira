const ALLOWED_BOOLEAN_SETTINGS = new Set(["minimize_to_tray"]);

export async function readBooleanSetting(invoke, key) {
  if (typeof invoke !== "function" || !ALLOWED_BOOLEAN_SETTINGS.has(key)) return false;
  const request = JSON.stringify({
    protocol_version: 1,
    request_id: "native-window-policy",
    command: "settings.get",
    payload: { keys: [key] }
  });
  try {
    const raw = await invoke("kira_host_dispatch", { rawJson: request });
    const response = typeof raw === "string" ? JSON.parse(raw) : raw;
    return response?.ok === true && response.payload?.values?.[key] === true;
  } catch {
    return false;
  }
}
