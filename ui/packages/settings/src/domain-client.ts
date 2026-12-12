import { createDomainRequest } from "./domain-request.js";

export type DomainCommand =
  | "character.list" | "character.get" | "character.create" | "character.update"
  | "character.delete" | "character.set_active"
  | "providers.get_routes" | "providers.set_default_route" | "providers.set_manual_route"
  | "providers.set_failover" | "providers.update_route" | "providers.update_provider"
  | "providers.add_provider" | "providers.remove_provider"
  | "providers.add_route" | "providers.remove_route"
  | "settings.get" | "settings.set" | "settings.set_secret"
  | "vision.set_mode" | "vision.get_state" | "vision.set_eye_enabled" | "vision.set_profile"
  | "vision.set_monitor" | "vision.set_budget" | "vision.allow_window" | "game_mode.permissions"
  | "console.snapshot" | "console.clear" | "skills.list" | "skills.is_enabled" | "skills.set_enabled" | "skills.uninstall"
  | "news.list" | "news.refresh" | "mcp.list" | "diagnostics.snapshot"
  | "voice.devices" | "voice.levels" | "voice.events" | "voice.model_catalog"
  | "voice.install_model" | "voice.cancel_model_install" | "voice.transcribe_file"
  | "brain.status" | "brain.reset" | "telemetry.status" | "telemetry.flush" | "supervisor.status";

export interface SettingsDomainClient {
  call(command: DomainCommand, payload?: Record<string, unknown>): Promise<unknown>;
}

export interface DomainQWebChannelBridge {
  dispatch(rawRequest: string, callback: (rawResponse: string) => void): void;
}

function unwrap(response: unknown): unknown {
  let value = response;
  if (typeof value === "string") {
    try {
      value = JSON.parse(value) as unknown;
    } catch {
      throw new Error("The Core bridge returned invalid JSON.");
    }
  }
  if (value && typeof value === "object") {
    const envelope = value as {
      ok?: boolean;
      payload?: unknown;
      error?: { code?: string; message?: string };
    };
    if (envelope.ok === false) {
      throw new Error(envelope.error?.message || envelope.error?.code || "Core request failed.");
    }
    if ("payload" in envelope) {
      const payload = envelope.payload;
      if (payload && typeof payload === "object" && "result" in payload) {
        return (payload as { result: unknown }).result;
      }
      return payload;
    }
  }
  return value;
}

/** Typed adapter for the existing, versioned Core commands used by Settings pages. */
export function createQWebChannelDomainClient(
  bridge: DomainQWebChannelBridge
): SettingsDomainClient {
  let sequence = 0;
  return {
    call: (command, payload = {}) => new Promise<unknown>((resolve, reject) => {
      sequence += 1;
      const request = createDomainRequest(
        command,
        payload,
        "settings-domain-" + Date.now().toString(36) + "-" + sequence.toString(36)
      );
      let rawRequest: string;
      try {
        rawRequest = JSON.stringify(request);
      } catch {
        reject(new Error("The Core request could not be serialized."));
        return;
      }
      bridge.dispatch(rawRequest, rawResponse => {
        try {
          resolve(unwrap(rawResponse));
        } catch (error) {
          reject(error instanceof Error ? error : new Error(String(error)));
        }
      });
    })
  };
}
