/* GENERATED CONTRACT PROJECTION — source: ipc.schema.json (JSON Schema 2020-12).
 * Do not change wire fields here without updating the canonical schema and Rust DTOs.
 */
export const IPC_PROTOCOL_VERSION = 1 as const;

export type JsonPrimitive = string | number | boolean | null;
export type JsonValue = JsonPrimitive | JsonObject | JsonValue[];
export interface JsonObject { [key: string]: JsonValue }

export type ContractId = string;
export type CharacterId = string;

export interface IdentityScope {
  character_id?: CharacterId;
  session_id?: ContractId;
  conversation_id?: ContractId;
  run_id?: ContractId;
  turn_id?: ContractId;
  invocation_id?: ContractId;
}

export interface CommandRequest<P extends JsonObject = JsonObject> {
  protocol_version: typeof IPC_PROTOCOL_VERSION;
  request_id: ContractId;
  command: string;
  scope?: IdentityScope;
  deadline_ms?: number;
  payload: P;
}

export type IpcErrorCode =
  | "invalid_input"
  | "unsupported_version"
  | "not_found"
  | "conflict"
  | "unauthorized"
  | "forbidden"
  | "approval_required"
  | "cancelled"
  | "deadline_exceeded"
  | "unavailable"
  | "rate_limited"
  | "internal";

export interface IpcError {
  code: IpcErrorCode;
  message: string;
  retryable: boolean;
  correlation_id?: ContractId;
  /** Safe, redacted scalar metadata only. Never include credentials, user content or raw tool output. */
  details?: Record<string, JsonPrimitive>;
}

export type CommandResponse<T extends JsonValue = JsonValue> =
  | { protocol_version: typeof IPC_PROTOCOL_VERSION; request_id: ContractId; status: "ok"; result: T }
  | { protocol_version: typeof IPC_PROTOCOL_VERSION; request_id: ContractId; status: "error"; error: IpcError };

export interface EventEnvelope<P extends JsonObject = JsonObject> {
  protocol_version: typeof IPC_PROTOCOL_VERSION;
  event_id: ContractId;
  event_name: string;
  occurred_at: string;
  scope: IdentityScope;
  request_id?: ContractId;
  correlation_id?: ContractId;
  sequence?: number;
  payload: P;
}

interface StreamFrameBase {
  protocol_version: typeof IPC_PROTOCOL_VERSION;
  stream_id: ContractId;
  request_id: ContractId;
  sequence: number;
}
export type StreamFrame<P extends JsonValue = JsonValue> =
  | (StreamFrameBase & { kind: "chunk"; payload: P })
  | (StreamFrameBase & { kind: "completed" })
  | (StreamFrameBase & { kind: "failed"; error: IpcError })
  | (StreamFrameBase & { kind: "cancelled" });

export interface CancelRequest {
  protocol_version: typeof IPC_PROTOCOL_VERSION;
  request_id: ContractId;
  target_request_id: ContractId;
  reason?: string;
}
export interface CancelResponse {
  protocol_version: typeof IPC_PROTOCOL_VERSION;
  request_id: ContractId;
  target_request_id: ContractId;
  accepted: boolean;
}

/** Command-specific payload validation and authorization remain Runtime responsibilities. */
export type IpcMessage =
  | CommandRequest
  | CommandResponse
  | EventEnvelope
  | StreamFrame
  | CancelRequest
  | CancelResponse;
