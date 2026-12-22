export type DomainCommand =
  | "usage.summary"
  | "providers.list_google_keys" | "providers.add_google_keys" | "providers.replace_google_keys" | "providers.remove_google_key" | "providers.set_google_key_enabled"
  | "providers.refresh_models" | "providers.list_models" | "providers.set_key_project" | "providers.set_model_pref"
  | "vision.live_status" | "vision.start_live" | "vision.stop_live"
  | "character.list" | "character.get" | "character.create" | "character.update"
  | "character.delete" | "character.set_active"
  | "providers.get_routes" | "providers.set_default_route" | "providers.set_manual_route"
  | "providers.set_routing_strategy" | "providers.set_routing_weights" | "providers.set_failover" | "providers.update_route" | "providers.update_provider"
  | "providers.add_provider" | "providers.remove_provider" | "providers.test_connection"
  | "providers.add_route" | "providers.remove_route"
  | "settings.get" | "settings.set" | "settings.set_secret"
  | "vision.set_mode" | "vision.get_state" | "vision.set_eye_enabled" | "vision.set_profile"
  | "vision.set_monitor" | "vision.set_budget" | "vision.allow_window" | "game_mode.permissions"
  | "game_audio.start" | "game_audio.stop" | "game_audio.level"
  | "emotion.activate_character" | "emotion.set_traits"
  | "console.snapshot" | "console.clear" | "skills.list" | "skills.is_enabled" | "skills.set_enabled" | "skills.uninstall"
  | "news.list" | "news.refresh" | "mcp.list" | "diagnostics.snapshot"
  | "voice.status" | "voice.command" | "voice.update_settings"
  | "voice.devices" | "voice.levels" | "voice.events" | "voice.model_catalog"
  | "voice.install_model" | "voice.cancel_model_install" | "voice.transcribe_file"
  | "brain.status" | "brain.reset" | "telemetry.status" | "telemetry.flush";

export interface SettingsDomainClient {
  call(command: DomainCommand, payload?: Record<string, unknown>): Promise<unknown>;
}
