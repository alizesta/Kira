import type { SettingsClient, SettingSpec, SettingsWriteResult } from "./index";

export type SettingsBridgeCommand =
  | "settings.catalog"
  | "settings.search"
  | "settings.get"
  | "settings.set"
  | "settings.set_secret"
  | "settings.reset"
  | "settings.export"
  | "settings.import";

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

function listResult<T>(response: unknown, key: string): T[] {
  if (Array.isArray(response)) return response as T[];
  if (response && typeof response === "object") {
    const value = (response as Record<string, unknown>)[key];
    if (Array.isArray(value)) return value as T[];
  }
  return [];
}

function unwrap<T>(response: unknown): T {
  if (typeof response === "string") {
    try {
      response = JSON.parse(response) as unknown;
    } catch {
      throw new Error("The settings bridge returned invalid JSON.");
    }
  }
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
    catalog: async () => listResult<SettingSpec>(await call<unknown>("settings.catalog"), "catalog"),
    search: async (query, limit = 50) => listResult<SettingSpec>(await call<unknown>("settings.search", { query, limit }), "results"),
    get: async (keys, characterId) => {
      const snapshot = await call<unknown>("settings.get", { keys }, characterId);
      if (snapshot && typeof snapshot === "object" && !Array.isArray(snapshot)) {
        const values = (snapshot as Record<string, unknown>).values;
        if (values && typeof values === "object" && !Array.isArray(values)) {
          return values as Record<string, unknown>;
        }
      }
      return snapshot && typeof snapshot === "object" && !Array.isArray(snapshot)
        ? snapshot as Record<string, unknown>
        : {};
    },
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
    export: async () => {
      const response = await call<unknown>("settings.export");
      if (response && typeof response === "object" && !Array.isArray(response)) {
        const document = (response as Record<string, unknown>).document;
        if (document !== undefined) return document;
      }
      return response;
    },
    import: document => call<{
      imported_keys: string[];
      revision: number;
      warnings: string[];
    }>("settings.import", { document })
  };
}


export interface QWebChannelDispatchBridge {
  dispatch(rawRequest: string, callback: (rawResponse: string) => void): void;
}

/** Create a Settings client for the actual Qt WebChannel callback contract. */
export function createBridgeSettingsClient(
  bridge: QWebChannelDispatchBridge
): SettingsClient {
  let sequence = 0;
  return createSettingsBridgeClient((command, payload, characterId) =>
    new Promise<unknown>((resolve, reject) => {
      sequence += 1;
      const request = {
        protocol_version: 1,
        request_id: "settings-" + Date.now().toString(36) + "-" + sequence.toString(36),
        command,
        ...(characterId ? { character_id: characterId } : {}),
        payload
      };
      let rawRequest: string;
      try {
        rawRequest = JSON.stringify(request);
      } catch {
        reject(new Error("The settings request could not be serialized."));
        return;
      }
      bridge.dispatch(rawRequest, rawResponse => {
        try {
          resolve(JSON.parse(rawResponse) as unknown);
        } catch {
          reject(new Error("The settings bridge returned invalid JSON."));
        }
      });
    })
  );
}
