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
  | "vision.cancel_session" | "eye_stream.start" | "eye_stream.stop" | "eye_stream.state"
  | "game_audio.start" | "game_audio.stop" | "game_audio.level"
  | "emotion.activate_character" | "emotion.set_traits"
  | "console.snapshot" | "console.clear" | "skills.list" | "skills.is_enabled" | "skills.set_enabled" | "skills.uninstall"
  | "news.list" | "news.refresh" | "mcp.list" | "diagnostics.snapshot"
  | "voice.devices" | "voice.levels" | "voice.events" | "voice.model_catalog"
  | "voice.install_model" | "voice.cancel_model_install" | "voice.transcribe_file"
  | "brain.status" | "brain.reset" | "telemetry.status" | "telemetry.flush" | "supervisor.status";

export interface SettingsDomainClient {
  call(command: DomainCommand, payload?: Record<string, unknown>): Promise<unknown>;
}

