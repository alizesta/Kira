/* eslint-disable */
// GENERATED FILE — DO NOT EDIT.
// Source: kira/ui_bridge/ui-bridge-v1.schema.json
// Regenerate: npm run contracts:generate (from ui/)

export const BRIDGE_PROTOCOL_VERSION = 1 as const;
export type CharacterId = string;
<<<<<<< HEAD
export type BridgeCommand = "chat.list_conversations" | "chat.get_messages" | "chat.create_conversation" | "chat.submit_message" | "chat.cancel_request" | "chat.archive_conversation" | "chat.restore_conversation" | "chat.trash_conversation" | "session.list" | "session.create" | "session.activate" | "session.close" | "character.list" | "character.get" | "character.create" | "character.update" | "character.delete" | "emotion.set_traits" | "emotion.activate_character" | "emotion.user_message" | "emotion.model_user_states" | "emotion.reply" | "emotion.feedback" | "emotion.user_turn" | "emotion.memory_event" | "introspection.user_confirmed_capability" | "introspection.self_model" | "memory.list" | "memory.backfill_history" | "memory.add_note" | "memory.update_item" | "memory.delete_item" | "memory.forget_all" | "memory.forget_conversation" | "providers.get_routes" | "providers.set_default_route" | "providers.set_manual_route" | "providers.set_failover" | "providers.update_route" | "providers.update_provider" | "voice.status" | "voice.command" | "voice.settings_snapshot" | "voice.update_settings" | "voice.speak" | "vision.snapshot" | "vision.set_mode" | "game_mode.permissions" | "skills.list" | "skills.is_enabled" | "skills.set_enabled" | "skills.uninstall" | "news.list" | "news.refresh" | "settings.get" | "settings.set" | "settings.set_secret" | "diagnostics.snapshot" | "mcp.list" | "character.set_active" | "emotion.current" | "settings.catalog" | "settings.search" | "settings.reset" | "settings.export" | "settings.import" | "brain.status" | "brain.reset" | "telemetry.status" | "telemetry.flush" | "console.snapshot" | "providers.add_provider" | "providers.remove_provider" | "providers.test_connection" | "providers.add_route" | "providers.remove_route" | "vision.get_state" | "vision.set_eye_enabled" | "vision.set_profile" | "vision.set_monitor" | "vision.set_budget" | "vision.allow_window" | "vision.capture_attachment" | "game_audio.start" | "game_audio.stop" | "game_audio.level" | "chat.activity_snapshot" | "chat.get_turn_attachments" | "console.clear" | "desktop.kill" | "coding.stop" | "chat.update_conversation" | "chat.export_transcript" | "voice.devices" | "voice.levels" | "voice.events" | "voice.model_catalog" | "voice.install_model" | "voice.cancel_model_install" | "voice.cancel_file_transcription" | "voice.transcribe_file" | "coding.start" | "coding.approve" | "project.list" | "project.add" | "project.remove" | "project.select" | "mood.current" | "vision.live_status" | "vision.start_live" | "vision.stop_live";
=======
export type BridgeCommand = "chat.list_conversations" | "chat.get_messages" | "chat.create_conversation" | "chat.submit_message" | "chat.cancel_request" | "chat.archive_conversation" | "chat.restore_conversation" | "chat.trash_conversation" | "session.list" | "session.create" | "session.activate" | "session.close" | "character.list" | "character.get" | "character.create" | "character.update" | "character.delete" | "emotion.set_traits" | "emotion.activate_character" | "emotion.user_message" | "emotion.model_user_states" | "memory.list" | "memory.backfill_history" | "memory.add_note" | "memory.update_item" | "memory.delete_item" | "memory.forget_all" | "memory.forget_conversation" | "providers.get_routes" | "providers.set_default_route" | "providers.set_manual_route" | "providers.set_failover" | "providers.update_route" | "providers.update_provider" | "voice.status" | "voice.command" | "voice.settings_snapshot" | "voice.update_settings" | "voice.speak" | "vision.snapshot" | "vision.set_mode" | "game_mode.permissions" | "skills.list" | "skills.is_enabled" | "skills.set_enabled" | "skills.uninstall" | "news.list" | "news.refresh" | "settings.get" | "settings.set" | "settings.set_secret" | "diagnostics.snapshot" | "mcp.list" | "character.set_active" | "introspection.self_model" | "introspection.user_confirmed_capability" | "emotion.current" | "settings.catalog" | "settings.search" | "settings.reset" | "settings.export" | "settings.import" | "brain.status" | "brain.reset" | "telemetry.status" | "telemetry.flush" | "console.snapshot" | "providers.add_provider" | "providers.remove_provider" | "providers.test_connection" | "providers.add_route" | "providers.remove_route" | "vision.get_state" | "vision.set_eye_enabled" | "vision.set_profile" | "vision.set_monitor" | "vision.set_budget" | "vision.allow_window" | "vision.capture_attachment" | "game_audio.start" | "game_audio.stop" | "game_audio.level" | "chat.activity_snapshot" | "chat.get_turn_attachments" | "console.clear" | "desktop.kill" | "coding.stop" | "chat.update_conversation" | "chat.export_transcript" | "voice.devices" | "voice.levels" | "voice.events" | "voice.model_catalog" | "voice.install_model" | "voice.cancel_model_install" | "voice.cancel_file_transcription" | "voice.transcribe_file" | "coding.start" | "coding.approve" | "project.list" | "project.add" | "project.remove" | "project.select" | "mood.current" | "vision.live_status" | "vision.start_live" | "vision.stop_live" | "emotion.feedback";
>>>>>>> a85d06eaa95e2f67dcce9f98de141a22e611b915

export type BridgeEventType =
  "request_submitted" |
  "request_started" |
  "request_completed" |
  "request_failed" |
  "request_cancelled" |
  "stream_started" |
  "stream_chunk_received" |
  "stream_completed" |
  "stream_interrupted" |
  "session_created" |
  "session_activated" |
  "session_deactivated" |
  "session_closed" |
  "session_failed" |
  "message_saved" |
  "history_loaded" |
  "persistence_failed" |
  "command_dispatch_started" |
  "command_dispatch_completed" |
  "command_dispatch_failed" |
  "conversation_archived" |
  "conversation_restored" |
  "conversation_trashed" |
  "conversation_restored_from_trash" |
  "conversation_permanently_deleted" |
  "conversation_metadata_updated" |
  "bridge_error" |
  "voice_event" |
  "vision_event" |
  "settings_changed" |
  "chat.activity" |
  "chat.code_output" |
  "game_audio.state" |
  "game_audio.error";

export interface BridgeError {
  code: string;
  message: string;
  recoverable: boolean;
  details?: Record<string, unknown>;
}

export interface CommandRequest<C extends BridgeCommand = BridgeCommand> {
  protocol_version: typeof BRIDGE_PROTOCOL_VERSION;
  request_id: string;
  command: C;
  character_id?: CharacterId;
  payload: CommandPayloadMap[C];
}

export interface CommandResponse {
  protocol_version: typeof BRIDGE_PROTOCOL_VERSION;
  request_id: string;
  ok: boolean;
  payload: Record<string, unknown>;
  error?: BridgeError;
}

export interface EventEnvelope<T = Record<string, unknown>> {
  protocol_version: typeof BRIDGE_PROTOCOL_VERSION;
  event_id: string;
  event_type: BridgeEventType;
  timestamp: string;
  character_id?: CharacterId;
  session_id?: string;
  request_id?: string;
  payload: T;
}

export interface StreamChunk {
  protocol_version: typeof BRIDGE_PROTOCOL_VERSION;
  stream_id: string;
  request_id?: string;
  sequence: number;
  chunk: string;
  done: boolean;
}

export interface CommandPayloadMap {
  "chat.list_conversations": {
    "character_id": string;
    "statuses"?: Array<"active" | "archived" | "trashed" | "closed">;
  };
  "chat.get_messages": {
    "character_id": string;
    "conversation_id": string;
    "limit"?: number;
    "after_id"?: number;
    "before_id"?: number;
  };
  "chat.create_conversation": {
    "character_id": string;
    "title"?: string;
    "metadata"?: Record<string, unknown>;
  };
  "chat.submit_message": {
    "session_id": string;
    "character_id": string;
    "conversation_id"?: string;
    "text": string;
    "voice"?: boolean;
    "metadata"?: {
    "action": "edit" | "regenerate";
    "replaces_turn_id": string;
  };
    "attachments"?: Array<{
    "kind": "image" | "file" | "text";
    "name": string;
    "b64"?: string;
    "text"?: string;
  }>;
  };
  "chat.cancel_request": {
    "request_id": string;
    "partial_status"?: "cancelled" | "interrupted";
  };
  "chat.archive_conversation": {
    "conversation_id": string;
    "character_id": string;
  };
  "chat.restore_conversation": {
    "conversation_id": string;
    "character_id": string;
  };
  "chat.trash_conversation": {
    "conversation_id": string;
    "character_id": string;
  };
  "session.list": Record<string, never>;
  "session.create": {
    "character_id": string;
  };
  "session.activate": {
    "session_id": string;
    "character_id": string;
    "conversation_id"?: string;
  };
  "session.close": {
    "session_id": string;
    "character_id": string;
  };
  "character.list": Record<string, never>;
  "character.get": {
    "character_id": string;
  };
  "character.create": {
    "name": string;
    "description"?: string;
    "prompt"?: string;
  };
  "character.update": {
    "character_id": string;
    "name"?: string;
    "description"?: string;
    "prompt"?: string;
  };
  "character.delete": {
    "character_id": string;
  };
  "emotion.set_traits": {
    "character_id": string;
    "traits": Record<string, unknown>;
  };
  "emotion.activate_character": {
    "character_id": string;
    "traits"?: Record<string, never>;
  };
  "emotion.user_message": {
    "character_id": string;
    "text": string;
  };
  "emotion.model_user_states": {
    "character_id": string;
    "states": Array<string>;
  };
  "emotion.reply": {
    "character_id": string;
    "emotions"?: Array<string>;
    "intensity"?: number;
    "text": string;
    "event_id": string;
  };
  "emotion.feedback": {
    "character_id": string;
    "category": "disliked_teasing" | "liked_teasing" | "liked_support" | "disliked_formality" | "liked_curiosity" | "accuracy_correction";
    "evidence_confidence"?: number;
    "event_id": string;
  };
  "emotion.user_turn": {
    "character_id": string;
    "signals"?: Array<string>;
    "model_signals"?: Array<string>;
    "model_weight"?: number;
    "event_id": string;
  };
  "emotion.memory_event": {
    "character_id": string;
    "kind": string;
    "text": string;
    "impact"?: number;
    "signal"?: string;
    "event_id": string;
  };
  "introspection.user_confirmed_capability": {
    "character_id": string;
    "capability": string;
    "evidence_id": string;
    "confidence"?: number;
    "limit"?: string;
    "correction"?: boolean;
  };
  "introspection.self_model": {
    "character_id": string;
  };
  "memory.list": {
    "character_id": string;
  };
  "memory.backfill_history": {
    "character_id": string;
    "limit"?: number;
  };
  "memory.add_note": {
    "character_id": string;
    "text": string;
  };
  "memory.update_item": {
    "character_id": string;
    "item_id": string;
    "text": string;
  };
  "memory.delete_item": {
    "character_id": string;
    "item_id": string;
  };
  "memory.forget_all": {
    "character_id": string;
  };
  "memory.forget_conversation": {
    "character_id": string;
  };
  "providers.get_routes": Record<string, never>;
  "providers.set_default_route": {
    "route_id": string;
  };
  "providers.set_manual_route": {
    "route_id": string;
  };
  "providers.set_failover": {
    "enabled": boolean;
  };
  "providers.update_route": {
    "route_id": string;
    "changes": {
    "label"?: string;
    "model"?: string;
    "enabled"?: boolean;
    "timeout_seconds"?: number;
    "cooldown_seconds"?: number;
    "context_length"?: number;
    "max_tokens"?: number;
    "predict"?: number;
  };
  };
  "providers.update_provider": {
    "provider_id": string;
    "changes": {
    "label"?: string;
    "base_url"?: string;
    "enabled"?: boolean;
  };
  };
  "voice.status": Record<string, never>;
  "voice.command": {
    "operation": "start" | "stop" | "start_capture" | "stop_capture" | "release_output_for_live_route" | "interrupt" | "start_mic_test" | "stop_mic_test" | "set_route" | "stop_primary" | "select_devices" | "set_backend" | "start_call" | "stop_call" | "mute" | "unmute" | "set_muted";
    "loopback"?: boolean;
    "muted"?: boolean;
    "route"?: "local" | "gemini_live";
    "reason"?: string;
    "backend"?: "python" | "rust";
    "input_device"?: {
    "host_api"?: string;
    "name": string;
    "index"?: number;
  };
    "output_device"?: {
    "host_api"?: string;
    "name": string;
    "index"?: number;
  };
  };
  "voice.settings_snapshot": Record<string, never>;
  "voice.update_settings": {
    "values": Record<string, unknown>;
  };
  "voice.speak": {
    "character_id": string;
    "text": string;
    "test"?: boolean;
  };
  "vision.snapshot": {
    "session_id"?: string;
  };
  "vision.set_mode": {
    "mode": "economic" | "smart" | "fast";
  };
  "game_mode.permissions": {
    "profile": string;
  };
  "skills.list": Record<string, never>;
  "skills.is_enabled": {
    "skill_id": string;
    "character_id": string;
  };
  "skills.set_enabled": {
    "skill_id": string;
    "enabled": boolean;
    "character_id"?: string;
  };
  "skills.uninstall": {
    "skill_id": string;
  };
  "news.list": {
    "character_id": string;
    "limit"?: number;
    "offset"?: number;
  };
  "news.refresh": {
    "character_id": string;
    "cancel"?: boolean;
  };
  "settings.get": {
    "keys": Array<string>;
  };
  "settings.set": {
    "key": string;
    "value": unknown;
    "character_id"?: string;
  };
  "settings.set_secret": {
    "secret_key": "tavily_api_key" | "provider_api_key";
    "provider_id"?: string;
    "value": string;
  };
  "diagnostics.snapshot": Record<string, never>;
  "mcp.list": Record<string, never>;
  "character.set_active": {
    "character_id": string;
  };
  "introspection.self_model": {
    "character_id": string;
  };
  "introspection.user_confirmed_capability": {
    "character_id": string;
    "capability": string;
    "confidence"?: number;
    "limit"?: string;
    "correction"?: boolean;
  };
  "emotion.current": {
    "character_id": string;
    "query"?: string;
  };
  "settings.catalog": Record<string, never>;
  "settings.search": {
    "query": string;
    "limit"?: number;
  };
  "settings.reset": {
    "key"?: string;
    "group"?: string;
    "character_id"?: string;
  };
  "settings.export": Record<string, never>;
  "settings.import": {
    "document": Record<string, unknown>;
  };
  "brain.status": {
    "character_id": string;
  };
  "brain.reset": {
    "character_id": string;
  };
  "telemetry.status": Record<string, never>;
  "telemetry.flush": Record<string, never>;
  "console.snapshot": {
    "limit"?: number;
    "query"?: string;
    "level"?: "all" | "debug" | "info" | "warning" | "error" | "critical" | "fatal";
  };
  "providers.add_provider": {
    "label": string;
    "base_url": string;
    "local"?: boolean;
    "first_model"?: string;
  };
  "providers.remove_provider": {
    "provider_id": string;
  };
  "providers.test_connection": {
    "provider_id": string;
  };
  "providers.add_route": {
    "provider_id": string;
    "model": string;
    "enabled"?: boolean;
  };
  "providers.remove_route": {
    "route_id": string;
  };
  "vision.get_state": Record<string, never>;
  "vision.set_eye_enabled": {
    "enabled": boolean;
  };
  "vision.set_profile": {
    "profile": "competitive_safe" | "story";
  };
  "vision.set_monitor": {
    "monitor_id": string;
  };
  "vision.set_budget": {
    "interval_seconds": number;
    "frames_per_minute": number;
  };
  "vision.allow_window": {
    "kind": "exe" | "title" | "path";
    "value": string;
  };
  "vision.capture_attachment": {
    "user_confirmed": true;
  };
  "game_audio.start": {
    "user_confirmed": true;
  };
  "game_audio.stop": Record<string, never>;
  "game_audio.level": Record<string, never>;
  "chat.activity_snapshot": Record<string, never>;
  "chat.get_turn_attachments": {
    "session_id": string;
    "character_id": string;
    "conversation_id": string;
    "turn_id": string;
  };
  "console.clear": Record<string, never>;
  "desktop.kill": {
    "engaged"?: boolean;
  };
  "coding.stop": {
    "session_id": string;
    "character_id": "kira";
  };
  "chat.update_conversation": {
    "conversation_id": string;
    "character_id": string;
    "title"?: string;
    "pinned"?: boolean;
  };
  "chat.export_transcript": {
    "conversation_id": string;
    "character_id": string;
  };
  "voice.devices": {
    "direction"?: "input" | "output";
  };
  "voice.levels": Record<string, never>;
  "voice.events": {
    "limit"?: number;
  };
  "voice.model_catalog": Record<string, never>;
  "voice.install_model": {
    "engine_id": string;
    "model_id": string;
  };
  "voice.cancel_model_install": Record<string, never>;
  "voice.cancel_file_transcription": Record<string, never>;
  "voice.transcribe_file": {
    "filename": string;
    "audio_b64": string;
  };
  "coding.start": {
    "session_id": string;
    "character_id": "kira";
    "workspace": string;
    "task": string;
  };
  "coding.approve": {
    "session_id": string;
    "character_id": "kira";
    "run_id": string;
    "approved": boolean;
  };
  "project.list": Record<string, never>;
  "project.add": {
    "path": string;
    "name"?: string;
  };
  "project.remove": {
    "project_id": string;
  };
  "project.select": {
    "project_id": string;
  };
  "mood.current": {
    "character_id": string;
  };
  "vision.live_status": Record<string, never>;
  "vision.start_live": {
    "user_confirmed": true;
  };
  "vision.stop_live": Record<string, never>;
  "emotion.feedback": {
    "character_id": string;
    "category": "disliked_teasing" | "liked_teasing" | "liked_support" | "disliked_formality" | "liked_curiosity" | "accuracy_correction";
    "confidence"?: number;
  };
}

export type PayloadFor<C extends BridgeCommand> = CommandPayloadMap[C];
