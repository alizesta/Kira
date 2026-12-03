import type { SettingsClient, SettingSpec, SettingsWriteResult } from "./index";

export type SettingsBridgeCommand =
  | "settings.catalog"
  | "settings.search"
  | "settings.get"
  | "settings.set"
  | "settings.set_secret"
  | "settings.reset"
  | "settings.export";

export interface SettingsBridgeError {
  code?: string;
  message?: string;
  recoverable?: boolean;
}

export type SettingsBridgeInvoker = (
  command: SettingsBridgeCommand,
  payload: Record<string, unknown>,
  characterId?: string
) => Promise<unknown>;

function unwrap<T>(response: unknown): T {
  if (response && typeof response === "object") {
    const envelope = response as {
      ok?: boolean;
      payload?: unknown;
      error?: SettingsBridgeError;
    };
    if (envelope.ok === false) {
      throw new Error(envelope.error?.message || envelope.error?.code || "Settings request failed.");
    }
    if ("payload" in envelope) {
      const payload = envelope.payload;
      if (payload && typeof payload === "object" && "result" in payload) {
        return (payload as { result: T }).result;
      }
      return payload as T;
    }
  }
  return response as T;
}

/** Adapt the versioned Core bridge to the settings page's small client contract. */
export function createSettingsBridgeClient(invoke: SettingsBridgeInvoker): SettingsClient {
  const call = async <T>(
    command: SettingsBridgeCommand,
    payload: Record<string, unknown> = {},
    characterId?: string
  ): Promise<T> => unwrap<T>(await invoke(command, payload, characterId));

  return {
    catalog: () => call<SettingSpec[]>("settings.catalog"),
    search: (query, limit = 50) => call<SettingSpec[]>("settings.search", { query, limit }),
    get: (keys, characterId) => call<Record<string, unknown>>(
      "settings.get", { keys }, characterId
    ),
    set: (key, value, characterId) => call<SettingsWriteResult>(
      "settings.set", { key, value }, characterId
    ),
    setSecret: (secretKey, providerId, value) => call<SettingsWriteResult>(
      "settings.set_secret", {
        secret_key: secretKey,
        ...(providerId ? { provider_id: providerId } : {}),
        value
      }
    ),
    reset: ({ key, group, characterId }) => call<{ reset: string[] }>(
      "settings.reset",
      {
        ...(key ? { key } : {}),
        ...(group ? { group } : {}),
        ...(characterId ? { character_id: characterId } : {})
      },
      characterId
    ),
    export: () => call<unknown>("settings.export")
  };
}
