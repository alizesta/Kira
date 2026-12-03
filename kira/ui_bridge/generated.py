"""GENERATED UI bridge command payload models. Do not edit by hand."""
from __future__ import annotations

from typing import Any, Literal, NotRequired, Required, TypedDict

PROTOCOL_VERSION = 1
COMMAND_NAMES = frozenset(('chat.list_conversations', 'chat.get_messages', 'chat.delete_turn_messages', 'chat.create_conversation', 'chat.submit_message', 'chat.cancel_request', 'chat.archive_conversation', 'chat.restore_conversation', 'chat.trash_conversation', 'session.list', 'session.create', 'session.activate', 'session.close', 'character.list', 'character.get', 'character.create', 'character.update', 'character.delete', 'emotion.set_traits', 'emotion.activate_character', 'emotion.user_message', 'emotion.model_user_states', 'memory.list', 'memory.add_note', 'memory.update_item', 'memory.delete_item', 'memory.forget_all', 'memory.forget_conversation', 'providers.get_routes', 'providers.set_default_route', 'providers.set_manual_route', 'providers.set_failover', 'providers.update_route', 'providers.update_provider', 'voice.status', 'voice.command', 'voice.settings_snapshot', 'voice.update_settings', 'voice.speak', 'vision.snapshot', 'vision.set_mode', 'vision.cancel_session', 'game_mode.permissions', 'skills.list', 'skills.is_enabled', 'skills.set_enabled', 'skills.uninstall', 'news.list', 'news.refresh', 'settings.get', 'settings.set', 'settings.set_secret', 'diagnostics.snapshot', 'mcp.list', 'character.set_active', 'emotion.current', 'settings.catalog', 'settings.search', 'settings.reset', 'settings.export', 'console.snapshot', 'providers.add_provider', 'providers.remove_provider', 'providers.add_route', 'providers.remove_route', 'vision.get_state', 'vision.set_eye_enabled', 'vision.set_profile', 'vision.set_monitor', 'vision.set_budget', 'vision.allow_window', 'vision.capture_attachment',))
EVENT_TYPES = frozenset(('request_submitted', 'request_started', 'request_completed', 'request_failed', 'request_cancelled', 'stream_started', 'stream_chunk_received', 'stream_completed', 'stream_interrupted', 'session_created', 'session_activated', 'session_deactivated', 'session_closed', 'session_failed', 'message_saved', 'history_loaded', 'persistence_failed', 'command_dispatch_started', 'command_dispatch_completed', 'command_dispatch_failed', 'conversation_archived', 'conversation_restored', 'conversation_trashed', 'conversation_restored_from_trash', 'conversation_permanently_deleted', 'conversation_metadata_updated', 'bridge_error', 'voice_event', 'vision_event', 'settings_changed',))
CommandName = Literal['chat.list_conversations', 'chat.get_messages', 'chat.delete_turn_messages', 'chat.create_conversation', 'chat.submit_message', 'chat.cancel_request', 'chat.archive_conversation', 'chat.restore_conversation', 'chat.trash_conversation', 'session.list', 'session.create', 'session.activate', 'session.close', 'character.list', 'character.get', 'character.create', 'character.update', 'character.delete', 'emotion.set_traits', 'emotion.activate_character', 'emotion.user_message', 'emotion.model_user_states', 'memory.list', 'memory.add_note', 'memory.update_item', 'memory.delete_item', 'memory.forget_all', 'memory.forget_conversation', 'providers.get_routes', 'providers.set_default_route', 'providers.set_manual_route', 'providers.set_failover', 'providers.update_route', 'providers.update_provider', 'voice.status', 'voice.command', 'voice.settings_snapshot', 'voice.update_settings', 'voice.speak', 'vision.snapshot', 'vision.set_mode', 'vision.cancel_session', 'game_mode.permissions', 'skills.list', 'skills.is_enabled', 'skills.set_enabled', 'skills.uninstall', 'news.list', 'news.refresh', 'settings.get', 'settings.set', 'settings.set_secret', 'diagnostics.snapshot', 'mcp.list', 'character.set_active', 'emotion.current', 'settings.catalog', 'settings.search', 'settings.reset', 'settings.export', 'console.snapshot', 'providers.add_provider', 'providers.remove_provider', 'providers.add_route', 'providers.remove_route', 'vision.get_state', 'vision.set_eye_enabled', 'vision.set_profile', 'vision.set_monitor', 'vision.set_budget', 'vision.allow_window', 'vision.capture_attachment']
EventName = Literal['request_submitted', 'request_started', 'request_completed', 'request_failed', 'request_cancelled', 'stream_started', 'stream_chunk_received', 'stream_completed', 'stream_interrupted', 'session_created', 'session_activated', 'session_deactivated', 'session_closed', 'session_failed', 'message_saved', 'history_loaded', 'persistence_failed', 'command_dispatch_started', 'command_dispatch_completed', 'command_dispatch_failed', 'conversation_archived', 'conversation_restored', 'conversation_trashed', 'conversation_restored_from_trash', 'conversation_permanently_deleted', 'conversation_metadata_updated', 'bridge_error', 'voice_event', 'vision_event', 'settings_changed']

class ChatList_conversationsPayload(TypedDict):
    character_id: Required[str]
    statuses: NotRequired[list[Literal['active', 'archived', 'trashed', 'closed']]]

class ChatGet_messagesPayload(TypedDict):
    character_id: Required[str]
    conversation_id: Required[str]
    limit: NotRequired[int]
    after_id: NotRequired[int]

class ChatDelete_turn_messagesPayload(TypedDict):
    session_id: Required[str]
    character_id: Required[str]
    conversation_id: Required[str]
    turn_id: Required[str]
    roles: Required[list[Literal['user', 'assistant']]]

class ChatCreate_conversationPayload(TypedDict):
    character_id: Required[str]
    title: NotRequired[str]
    metadata: NotRequired[dict[str, Any]]

class ChatSubmit_messagePayload(TypedDict):
    session_id: Required[str]
    character_id: Required[str]
    conversation_id: NotRequired[str]
    text: Required[str]
    voice: NotRequired[bool]
    metadata: NotRequired[dict[str, Any]]
    attachments: NotRequired[list[dict[str, Any]]]

class ChatCancel_requestPayload(TypedDict):
    request_id: Required[str]
    partial_status: NotRequired[Literal['cancelled', 'interrupted']]

class ChatArchive_conversationPayload(TypedDict):
    conversation_id: Required[str]
    character_id: Required[str]

class ChatRestore_conversationPayload(TypedDict):
    conversation_id: Required[str]
    character_id: Required[str]

class ChatTrash_conversationPayload(TypedDict):
    conversation_id: Required[str]
    character_id: Required[str]

class SessionListPayload(TypedDict):
    pass

class SessionCreatePayload(TypedDict):
    character_id: Required[str]

class SessionActivatePayload(TypedDict):
    session_id: Required[str]
    character_id: Required[str]
    conversation_id: NotRequired[str]

class SessionClosePayload(TypedDict):
    session_id: Required[str]
    character_id: Required[str]

class CharacterListPayload(TypedDict):
    pass

class CharacterGetPayload(TypedDict):
    character_id: Required[str]

class CharacterCreatePayload(TypedDict):
    name: Required[str]
    description: NotRequired[str]
    prompt: NotRequired[str]

class CharacterUpdatePayload(TypedDict):
    character_id: Required[str]
    name: NotRequired[str]
    description: NotRequired[str]
    prompt: NotRequired[str]

class CharacterDeletePayload(TypedDict):
    character_id: Required[str]

class EmotionSet_traitsPayload(TypedDict):
    character_id: Required[str]
    traits: Required[dict[str, Any]]

class EmotionActivate_characterPayload(TypedDict):
    character_id: Required[str]
    traits: NotRequired[dict[str, Any]]

class EmotionUser_messagePayload(TypedDict):
    character_id: Required[str]
    text: Required[str]

class EmotionModel_user_statesPayload(TypedDict):
    character_id: Required[str]
    states: Required[list[str]]

class MemoryListPayload(TypedDict):
    character_id: Required[str]

class MemoryAdd_notePayload(TypedDict):
    character_id: Required[str]
    text: Required[str]

class MemoryUpdate_itemPayload(TypedDict):
    character_id: Required[str]
    item_id: Required[str]
    text: Required[str]

class MemoryDelete_itemPayload(TypedDict):
    character_id: Required[str]
    item_id: Required[str]

class MemoryForget_allPayload(TypedDict):
    character_id: Required[str]

class MemoryForget_conversationPayload(TypedDict):
    character_id: Required[str]

class ProvidersGet_routesPayload(TypedDict):
    pass

class ProvidersSet_default_routePayload(TypedDict):
    route_id: Required[str]

class ProvidersSet_manual_routePayload(TypedDict):
    route_id: Required[str]

class ProvidersSet_failoverPayload(TypedDict):
    enabled: Required[bool]

class ProvidersUpdate_routePayload(TypedDict):
    route_id: Required[str]
    changes: Required[dict[str, Any]]

class ProvidersUpdate_providerPayload(TypedDict):
    provider_id: Required[str]
    changes: Required[dict[str, Any]]

class VoiceStatusPayload(TypedDict):
    pass

class VoiceCommandPayload(TypedDict):
    operation: Required[Literal['start', 'stop', 'start_capture', 'stop_capture', 'release_output_for_live_route', 'interrupt', 'start_mic_test', 'stop_mic_test']]

class VoiceSettings_snapshotPayload(TypedDict):
    pass

class VoiceUpdate_settingsPayload(TypedDict):
    values: Required[dict[str, Any]]

class VoiceSpeakPayload(TypedDict):
    character_id: Required[str]
    text: Required[str]
    test: NotRequired[bool]

class VisionSnapshotPayload(TypedDict):
    session_id: NotRequired[str]

class VisionSet_modePayload(TypedDict):
    mode: Required[Literal['economic', 'smart', 'fast']]

class VisionCancel_sessionPayload(TypedDict):
    session_id: Required[str]

class Game_modePermissionsPayload(TypedDict):
    profile: Required[str]

class SkillsListPayload(TypedDict):
    pass

class SkillsIs_enabledPayload(TypedDict):
    skill_id: Required[str]
    character_id: Required[str]

class SkillsSet_enabledPayload(TypedDict):
    skill_id: Required[str]
    enabled: Required[bool]
    character_id: NotRequired[str]

class SkillsUninstallPayload(TypedDict):
    skill_id: Required[str]

class NewsListPayload(TypedDict):
    character_id: Required[str]
    limit: NotRequired[int]

class NewsRefreshPayload(TypedDict):
    character_id: Required[str]

class SettingsGetPayload(TypedDict):
    keys: Required[list[str]]

class SettingsSetPayload(TypedDict):
    key: Required[str]
    value: Required[Any]
    character_id: NotRequired[str]

class SettingsSet_secretPayload(TypedDict):
    secret_key: Required[Literal['tavily_api_key', 'provider_api_key']]
    provider_id: NotRequired[str]
    value: Required[str]

class DiagnosticsSnapshotPayload(TypedDict):
    pass

class McpListPayload(TypedDict):
    pass

class CharacterSet_activePayload(TypedDict):
    character_id: Required[str]

class EmotionCurrentPayload(TypedDict):
    character_id: Required[str]
    query: NotRequired[str]

class SettingsCatalogPayload(TypedDict):
    pass

class SettingsSearchPayload(TypedDict):
    query: Required[str]
    limit: NotRequired[int]

class SettingsResetPayload(TypedDict):
    key: NotRequired[str]
    group: NotRequired[str]
    character_id: NotRequired[str]

class SettingsExportPayload(TypedDict):
    pass

class ConsoleSnapshotPayload(TypedDict):
    limit: NotRequired[int]
    query: NotRequired[str]
    level: NotRequired[Literal['all', 'debug', 'info', 'warning', 'error', 'critical', 'fatal']]

class ProvidersAdd_providerPayload(TypedDict):
    label: Required[str]
    base_url: Required[str]
    local: NotRequired[bool]
    first_model: NotRequired[str]

class ProvidersRemove_providerPayload(TypedDict):
    provider_id: Required[str]

class ProvidersAdd_routePayload(TypedDict):
    provider_id: Required[str]
    model: Required[str]
    enabled: NotRequired[bool]

class ProvidersRemove_routePayload(TypedDict):
    route_id: Required[str]

class VisionGet_statePayload(TypedDict):
    pass

class VisionSet_eye_enabledPayload(TypedDict):
    enabled: Required[bool]

class VisionSet_profilePayload(TypedDict):
    profile: Required[Literal['competitive_safe', 'story']]

class VisionSet_monitorPayload(TypedDict):
    monitor_id: Required[str]

class VisionSet_budgetPayload(TypedDict):
    interval_seconds: Required[float]
    frames_per_minute: Required[int]

class VisionAllow_windowPayload(TypedDict):
    kind: Required[Literal['exe', 'title', 'path']]
    value: Required[str]

class VisionCapture_attachmentPayload(TypedDict):
    pass

COMMAND_PAYLOAD_MODELS: dict[str, type[TypedDict]] = {
    'chat.list_conversations': ChatList_conversationsPayload,
    'chat.get_messages': ChatGet_messagesPayload,
    'chat.delete_turn_messages': ChatDelete_turn_messagesPayload,
    'chat.create_conversation': ChatCreate_conversationPayload,
    'chat.submit_message': ChatSubmit_messagePayload,
    'chat.cancel_request': ChatCancel_requestPayload,
    'chat.archive_conversation': ChatArchive_conversationPayload,
    'chat.restore_conversation': ChatRestore_conversationPayload,
    'chat.trash_conversation': ChatTrash_conversationPayload,
    'session.list': SessionListPayload,
    'session.create': SessionCreatePayload,
    'session.activate': SessionActivatePayload,
    'session.close': SessionClosePayload,
    'character.list': CharacterListPayload,
    'character.get': CharacterGetPayload,
    'character.create': CharacterCreatePayload,
    'character.update': CharacterUpdatePayload,
    'character.delete': CharacterDeletePayload,
    'emotion.set_traits': EmotionSet_traitsPayload,
    'emotion.activate_character': EmotionActivate_characterPayload,
    'emotion.user_message': EmotionUser_messagePayload,
    'emotion.model_user_states': EmotionModel_user_statesPayload,
    'memory.list': MemoryListPayload,
    'memory.add_note': MemoryAdd_notePayload,
    'memory.update_item': MemoryUpdate_itemPayload,
    'memory.delete_item': MemoryDelete_itemPayload,
    'memory.forget_all': MemoryForget_allPayload,
    'memory.forget_conversation': MemoryForget_conversationPayload,
    'providers.get_routes': ProvidersGet_routesPayload,
    'providers.set_default_route': ProvidersSet_default_routePayload,
    'providers.set_manual_route': ProvidersSet_manual_routePayload,
    'providers.set_failover': ProvidersSet_failoverPayload,
    'providers.update_route': ProvidersUpdate_routePayload,
    'providers.update_provider': ProvidersUpdate_providerPayload,
    'voice.status': VoiceStatusPayload,
    'voice.command': VoiceCommandPayload,
    'voice.settings_snapshot': VoiceSettings_snapshotPayload,
    'voice.update_settings': VoiceUpdate_settingsPayload,
    'voice.speak': VoiceSpeakPayload,
    'vision.snapshot': VisionSnapshotPayload,
    'vision.set_mode': VisionSet_modePayload,
    'vision.cancel_session': VisionCancel_sessionPayload,
    'game_mode.permissions': Game_modePermissionsPayload,
    'skills.list': SkillsListPayload,
    'skills.is_enabled': SkillsIs_enabledPayload,
    'skills.set_enabled': SkillsSet_enabledPayload,
    'skills.uninstall': SkillsUninstallPayload,
    'news.list': NewsListPayload,
    'news.refresh': NewsRefreshPayload,
    'settings.get': SettingsGetPayload,
    'settings.set': SettingsSetPayload,
    'settings.set_secret': SettingsSet_secretPayload,
    'diagnostics.snapshot': DiagnosticsSnapshotPayload,
    'mcp.list': McpListPayload,
    'character.set_active': CharacterSet_activePayload,
    'emotion.current': EmotionCurrentPayload,
    'settings.catalog': SettingsCatalogPayload,
    'settings.search': SettingsSearchPayload,
    'settings.reset': SettingsResetPayload,
    'settings.export': SettingsExportPayload,
    'console.snapshot': ConsoleSnapshotPayload,
    'providers.add_provider': ProvidersAdd_providerPayload,
    'providers.remove_provider': ProvidersRemove_providerPayload,
    'providers.add_route': ProvidersAdd_routePayload,
    'providers.remove_route': ProvidersRemove_routePayload,
    'vision.get_state': VisionGet_statePayload,
    'vision.set_eye_enabled': VisionSet_eye_enabledPayload,
    'vision.set_profile': VisionSet_profilePayload,
    'vision.set_monitor': VisionSet_monitorPayload,
    'vision.set_budget': VisionSet_budgetPayload,
    'vision.allow_window': VisionAllow_windowPayload,
    'vision.capture_attachment': VisionCapture_attachmentPayload,
}
