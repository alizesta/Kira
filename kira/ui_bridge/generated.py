"""GENERATED UI bridge command payload models. Do not edit by hand."""
from __future__ import annotations

from typing import Any, Literal, NotRequired, Required, TypedDict

PROTOCOL_VERSION = 1
COMMAND_NAMES = frozenset(('chat.list_conversations', 'chat.get_messages', 'chat.delete_turn_messages', 'chat.create_conversation', 'chat.submit_message', 'chat.cancel_request', 'chat.archive_conversation', 'chat.restore_conversation', 'chat.trash_conversation', 'session.list', 'session.create', 'session.activate', 'session.close', 'character.list', 'character.get', 'character.create', 'character.update', 'character.delete', 'emotion.set_traits', 'emotion.activate_character', 'emotion.user_message', 'emotion.model_user_states', 'memory.list', 'memory.add_note', 'memory.update_item', 'memory.delete_item', 'memory.forget_all', 'memory.forget_conversation', 'providers.get_routes', 'providers.set_default_route', 'providers.set_manual_route', 'providers.set_failover', 'providers.update_route', 'providers.update_provider', 'voice.status', 'voice.command', 'voice.settings_snapshot', 'voice.update_settings', 'voice.speak', 'vision.snapshot', 'vision.set_mode', 'vision.cancel_session', 'game_mode.permissions', 'skills.list', 'skills.is_enabled', 'skills.set_enabled', 'skills.uninstall', 'news.list', 'news.refresh', 'settings.get', 'settings.set', 'settings.set_secret', 'diagnostics.snapshot', 'mcp.list', 'character.set_active', 'emotion.current', 'settings.catalog', 'settings.search', 'settings.reset', 'settings.export', 'console.snapshot', 'providers.add_provider', 'providers.remove_provider', 'providers.add_route', 'providers.remove_route', 'vision.get_state', 'vision.set_eye_enabled', 'vision.set_profile', 'vision.set_monitor', 'vision.set_budget', 'vision.allow_window', 'vision.capture_attachment', 'chat.activity_snapshot', 'chat.get_turn_attachments', 'console.clear', 'coding.stop', 'chat.update_conversation', 'chat.export_transcript', 'voice.devices', 'voice.levels', 'voice.events', 'voice.model_catalog', 'voice.install_model', 'voice.cancel_model_install', 'voice.transcribe_file', 'coding.start', 'coding.approve',))
EVENT_TYPES = frozenset(('request_submitted', 'request_started', 'request_completed', 'request_failed', 'request_cancelled', 'stream_started', 'stream_chunk_received', 'stream_completed', 'stream_interrupted', 'session_created', 'session_activated', 'session_deactivated', 'session_closed', 'session_failed', 'message_saved', 'history_loaded', 'persistence_failed', 'command_dispatch_started', 'command_dispatch_completed', 'command_dispatch_failed', 'conversation_archived', 'conversation_restored', 'conversation_trashed', 'conversation_restored_from_trash', 'conversation_permanently_deleted', 'conversation_metadata_updated', 'bridge_error', 'voice_event', 'vision_event', 'settings_changed', 'chat.activity', 'chat.code_output', 'game_audio.state', 'game_audio.error',))
CommandName = Literal['chat.list_conversations', 'chat.get_messages', 'chat.delete_turn_messages', 'chat.create_conversation', 'chat.submit_message', 'chat.cancel_request', 'chat.archive_conversation', 'chat.restore_conversation', 'chat.trash_conversation', 'session.list', 'session.create', 'session.activate', 'session.close', 'character.list', 'character.get', 'character.create', 'character.update', 'character.delete', 'emotion.set_traits', 'emotion.activate_character', 'emotion.user_message', 'emotion.model_user_states', 'memory.list', 'memory.add_note', 'memory.update_item', 'memory.delete_item', 'memory.forget_all', 'memory.forget_conversation', 'providers.get_routes', 'providers.set_default_route', 'providers.set_manual_route', 'providers.set_failover', 'providers.update_route', 'providers.update_provider', 'voice.status', 'voice.command', 'voice.settings_snapshot', 'voice.update_settings', 'voice.speak', 'vision.snapshot', 'vision.set_mode', 'vision.cancel_session', 'game_mode.permissions', 'skills.list', 'skills.is_enabled', 'skills.set_enabled', 'skills.uninstall', 'news.list', 'news.refresh', 'settings.get', 'settings.set', 'settings.set_secret', 'diagnostics.snapshot', 'mcp.list', 'character.set_active', 'emotion.current', 'settings.catalog', 'settings.search', 'settings.reset', 'settings.export', 'console.snapshot', 'providers.add_provider', 'providers.remove_provider', 'providers.add_route', 'providers.remove_route', 'vision.get_state', 'vision.set_eye_enabled', 'vision.set_profile', 'vision.set_monitor', 'vision.set_budget', 'vision.allow_window', 'vision.capture_attachment', 'chat.activity_snapshot', 'chat.get_turn_attachments', 'console.clear', 'coding.stop', 'chat.update_conversation', 'chat.export_transcript', 'voice.devices', 'voice.levels', 'voice.events', 'voice.model_catalog', 'voice.install_model', 'voice.cancel_model_install', 'voice.transcribe_file', 'coding.start', 'coding.approve']
EventName = Literal['request_submitted', 'request_started', 'request_completed', 'request_failed', 'request_cancelled', 'stream_started', 'stream_chunk_received', 'stream_completed', 'stream_interrupted', 'session_created', 'session_activated', 'session_deactivated', 'session_closed', 'session_failed', 'message_saved', 'history_loaded', 'persistence_failed', 'command_dispatch_started', 'command_dispatch_completed', 'command_dispatch_failed', 'conversation_archived', 'conversation_restored', 'conversation_trashed', 'conversation_restored_from_trash', 'conversation_permanently_deleted', 'conversation_metadata_updated', 'bridge_error', 'voice_event', 'vision_event', 'settings_changed', 'chat.activity', 'chat.code_output', 'game_audio.state', 'game_audio.error']

class ChatList_ConversationsPayload(TypedDict):
    character_id: Required[str]
    statuses: NotRequired[list[Literal['active', 'archived', 'trashed', 'closed']]]

class ChatGet_MessagesPayload(TypedDict):
    character_id: Required[str]
    conversation_id: Required[str]
    limit: NotRequired[int]
    after_id: NotRequired[int]

class ChatDelete_Turn_MessagesPayload(TypedDict):
    session_id: Required[str]
    character_id: Required[str]
    conversation_id: Required[str]
    turn_id: Required[str]
    roles: Required[list[Literal['user', 'assistant']]]

class ChatCreate_ConversationPayload(TypedDict):
    character_id: Required[str]
    title: NotRequired[str]
    metadata: NotRequired[dict[str, Any]]

class ChatSubmit_MessagePayload(TypedDict):
    session_id: Required[str]
    character_id: Required[str]
    conversation_id: NotRequired[str]
    text: Required[str]
    voice: NotRequired[bool]
    metadata: NotRequired[dict[str, Any]]
    attachments: NotRequired[list[dict[str, Any]]]

class ChatCancel_RequestPayload(TypedDict):
    request_id: Required[str]
    partial_status: NotRequired[Literal['cancelled', 'interrupted']]

class ChatArchive_ConversationPayload(TypedDict):
    conversation_id: Required[str]
    character_id: Required[str]

class ChatRestore_ConversationPayload(TypedDict):
    conversation_id: Required[str]
    character_id: Required[str]

class ChatTrash_ConversationPayload(TypedDict):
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

class EmotionSet_TraitsPayload(TypedDict):
    character_id: Required[str]
    traits: Required[dict[str, Any]]

class EmotionActivate_CharacterPayload(TypedDict):
    character_id: Required[str]
    traits: NotRequired[dict[str, Any]]

class EmotionUser_MessagePayload(TypedDict):
    character_id: Required[str]
    text: Required[str]

class EmotionModel_User_StatesPayload(TypedDict):
    character_id: Required[str]
    states: Required[list[str]]

class MemoryListPayload(TypedDict):
    character_id: Required[str]

class MemoryAdd_NotePayload(TypedDict):
    character_id: Required[str]
    text: Required[str]

class MemoryUpdate_ItemPayload(TypedDict):
    character_id: Required[str]
    item_id: Required[str]
    text: Required[str]

class MemoryDelete_ItemPayload(TypedDict):
    character_id: Required[str]
    item_id: Required[str]

class MemoryForget_AllPayload(TypedDict):
    character_id: Required[str]

class MemoryForget_ConversationPayload(TypedDict):
    character_id: Required[str]

class ProvidersGet_RoutesPayload(TypedDict):
    pass

class ProvidersSet_Default_RoutePayload(TypedDict):
    route_id: Required[str]

class ProvidersSet_Manual_RoutePayload(TypedDict):
    route_id: Required[str]

class ProvidersSet_FailoverPayload(TypedDict):
    enabled: Required[bool]

class ProvidersUpdate_RoutePayload(TypedDict):
    route_id: Required[str]
    changes: Required[dict[str, Any]]

class ProvidersUpdate_ProviderPayload(TypedDict):
    provider_id: Required[str]
    changes: Required[dict[str, Any]]

class VoiceStatusPayload(TypedDict):
    pass

class VoiceCommandPayload(TypedDict):
    operation: Required[Literal['start', 'stop', 'start_capture', 'stop_capture', 'release_output_for_live_route', 'interrupt', 'start_mic_test', 'stop_mic_test', 'set_route', 'stop_primary', 'select_devices', 'set_backend']]
    route: NotRequired[Literal['local', 'gemini_live']]
    reason: NotRequired[str]
    backend: NotRequired[Literal['python', 'rust']]
    input_device: NotRequired[dict[str, Any]]
    output_device: NotRequired[dict[str, Any]]

class VoiceSettings_SnapshotPayload(TypedDict):
    pass

class VoiceUpdate_SettingsPayload(TypedDict):
    values: Required[dict[str, Any]]

class VoiceSpeakPayload(TypedDict):
    character_id: Required[str]
    text: Required[str]
    test: NotRequired[bool]

class VisionSnapshotPayload(TypedDict):
    session_id: NotRequired[str]

class VisionSet_ModePayload(TypedDict):
    mode: Required[Literal['economic', 'smart', 'fast']]

class VisionCancel_SessionPayload(TypedDict):
    session_id: Required[str]

class Game_ModePermissionsPayload(TypedDict):
    profile: Required[str]

class SkillsListPayload(TypedDict):
    pass

class SkillsIs_EnabledPayload(TypedDict):
    skill_id: Required[str]
    character_id: Required[str]

class SkillsSet_EnabledPayload(TypedDict):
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

class SettingsSet_SecretPayload(TypedDict):
    secret_key: Required[Literal['tavily_api_key', 'provider_api_key']]
    provider_id: NotRequired[str]
    value: Required[str]

class DiagnosticsSnapshotPayload(TypedDict):
    pass

class McpListPayload(TypedDict):
    pass

class CharacterSet_ActivePayload(TypedDict):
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

class ProvidersAdd_ProviderPayload(TypedDict):
    label: Required[str]
    base_url: Required[str]
    local: NotRequired[bool]
    first_model: NotRequired[str]

class ProvidersRemove_ProviderPayload(TypedDict):
    provider_id: Required[str]

class ProvidersAdd_RoutePayload(TypedDict):
    provider_id: Required[str]
    model: Required[str]
    enabled: NotRequired[bool]

class ProvidersRemove_RoutePayload(TypedDict):
    route_id: Required[str]

class VisionGet_StatePayload(TypedDict):
    pass

class VisionSet_Eye_EnabledPayload(TypedDict):
    enabled: Required[bool]

class VisionSet_ProfilePayload(TypedDict):
    profile: Required[Literal['competitive_safe', 'story']]

class VisionSet_MonitorPayload(TypedDict):
    monitor_id: Required[str]

class VisionSet_BudgetPayload(TypedDict):
    interval_seconds: Required[float]
    frames_per_minute: Required[int]

class VisionAllow_WindowPayload(TypedDict):
    kind: Required[Literal['exe', 'title', 'path']]
    value: Required[str]

class VisionCapture_AttachmentPayload(TypedDict):
    user_confirmed: Required[bool]

class ChatActivity_SnapshotPayload(TypedDict):
    pass

class ChatGet_Turn_AttachmentsPayload(TypedDict):
    session_id: Required[str]
    character_id: Required[str]
    conversation_id: Required[str]
    turn_id: Required[str]

class ConsoleClearPayload(TypedDict):
    pass

class CodingStopPayload(TypedDict):
    session_id: Required[str]
    character_id: Required[str]

class ChatUpdate_ConversationPayload(TypedDict):
    conversation_id: Required[str]
    character_id: Required[str]
    title: NotRequired[str]
    pinned: NotRequired[bool]

class ChatExport_TranscriptPayload(TypedDict):
    conversation_id: Required[str]
    character_id: Required[str]

class VoiceDevicesPayload(TypedDict):
    direction: NotRequired[Literal['input', 'output']]

class VoiceLevelsPayload(TypedDict):
    pass

class VoiceEventsPayload(TypedDict):
    limit: NotRequired[int]

class VoiceModel_CatalogPayload(TypedDict):
    pass

class VoiceInstall_ModelPayload(TypedDict):
    engine_id: Required[str]
    model_id: Required[str]

class VoiceCancel_Model_InstallPayload(TypedDict):
    pass

class VoiceTranscribe_FilePayload(TypedDict):
    filename: Required[str]
    audio_b64: Required[str]

class CodingStartPayload(TypedDict):
    session_id: Required[str]
    character_id: Required[str]
    workspace: Required[str]
    task: Required[str]

class CodingApprovePayload(TypedDict):
    session_id: Required[str]
    character_id: Required[str]
    run_id: Required[str]
    approved: Required[bool]

COMMAND_PAYLOAD_MODELS: dict[str, type[TypedDict]] = {
    'chat.list_conversations': ChatList_ConversationsPayload,
    'chat.get_messages': ChatGet_MessagesPayload,
    'chat.delete_turn_messages': ChatDelete_Turn_MessagesPayload,
    'chat.create_conversation': ChatCreate_ConversationPayload,
    'chat.submit_message': ChatSubmit_MessagePayload,
    'chat.cancel_request': ChatCancel_RequestPayload,
    'chat.archive_conversation': ChatArchive_ConversationPayload,
    'chat.restore_conversation': ChatRestore_ConversationPayload,
    'chat.trash_conversation': ChatTrash_ConversationPayload,
    'session.list': SessionListPayload,
    'session.create': SessionCreatePayload,
    'session.activate': SessionActivatePayload,
    'session.close': SessionClosePayload,
    'character.list': CharacterListPayload,
    'character.get': CharacterGetPayload,
    'character.create': CharacterCreatePayload,
    'character.update': CharacterUpdatePayload,
    'character.delete': CharacterDeletePayload,
    'emotion.set_traits': EmotionSet_TraitsPayload,
    'emotion.activate_character': EmotionActivate_CharacterPayload,
    'emotion.user_message': EmotionUser_MessagePayload,
    'emotion.model_user_states': EmotionModel_User_StatesPayload,
    'memory.list': MemoryListPayload,
    'memory.add_note': MemoryAdd_NotePayload,
    'memory.update_item': MemoryUpdate_ItemPayload,
    'memory.delete_item': MemoryDelete_ItemPayload,
    'memory.forget_all': MemoryForget_AllPayload,
    'memory.forget_conversation': MemoryForget_ConversationPayload,
    'providers.get_routes': ProvidersGet_RoutesPayload,
    'providers.set_default_route': ProvidersSet_Default_RoutePayload,
    'providers.set_manual_route': ProvidersSet_Manual_RoutePayload,
    'providers.set_failover': ProvidersSet_FailoverPayload,
    'providers.update_route': ProvidersUpdate_RoutePayload,
    'providers.update_provider': ProvidersUpdate_ProviderPayload,
    'voice.status': VoiceStatusPayload,
    'voice.command': VoiceCommandPayload,
    'voice.settings_snapshot': VoiceSettings_SnapshotPayload,
    'voice.update_settings': VoiceUpdate_SettingsPayload,
    'voice.speak': VoiceSpeakPayload,
    'vision.snapshot': VisionSnapshotPayload,
    'vision.set_mode': VisionSet_ModePayload,
    'vision.cancel_session': VisionCancel_SessionPayload,
    'game_mode.permissions': Game_ModePermissionsPayload,
    'skills.list': SkillsListPayload,
    'skills.is_enabled': SkillsIs_EnabledPayload,
    'skills.set_enabled': SkillsSet_EnabledPayload,
    'skills.uninstall': SkillsUninstallPayload,
    'news.list': NewsListPayload,
    'news.refresh': NewsRefreshPayload,
    'settings.get': SettingsGetPayload,
    'settings.set': SettingsSetPayload,
    'settings.set_secret': SettingsSet_SecretPayload,
    'diagnostics.snapshot': DiagnosticsSnapshotPayload,
    'mcp.list': McpListPayload,
    'character.set_active': CharacterSet_ActivePayload,
    'emotion.current': EmotionCurrentPayload,
    'settings.catalog': SettingsCatalogPayload,
    'settings.search': SettingsSearchPayload,
    'settings.reset': SettingsResetPayload,
    'settings.export': SettingsExportPayload,
    'console.snapshot': ConsoleSnapshotPayload,
    'providers.add_provider': ProvidersAdd_ProviderPayload,
    'providers.remove_provider': ProvidersRemove_ProviderPayload,
    'providers.add_route': ProvidersAdd_RoutePayload,
    'providers.remove_route': ProvidersRemove_RoutePayload,
    'vision.get_state': VisionGet_StatePayload,
    'vision.set_eye_enabled': VisionSet_Eye_EnabledPayload,
    'vision.set_profile': VisionSet_ProfilePayload,
    'vision.set_monitor': VisionSet_MonitorPayload,
    'vision.set_budget': VisionSet_BudgetPayload,
    'vision.allow_window': VisionAllow_WindowPayload,
    'vision.capture_attachment': VisionCapture_AttachmentPayload,
    'chat.activity_snapshot': ChatActivity_SnapshotPayload,
    'chat.get_turn_attachments': ChatGet_Turn_AttachmentsPayload,
    'console.clear': ConsoleClearPayload,
    'coding.stop': CodingStopPayload,
    'chat.update_conversation': ChatUpdate_ConversationPayload,
    'chat.export_transcript': ChatExport_TranscriptPayload,
    'voice.devices': VoiceDevicesPayload,
    'voice.levels': VoiceLevelsPayload,
    'voice.events': VoiceEventsPayload,
    'voice.model_catalog': VoiceModel_CatalogPayload,
    'voice.install_model': VoiceInstall_ModelPayload,
    'voice.cancel_model_install': VoiceCancel_Model_InstallPayload,
    'voice.transcribe_file': VoiceTranscribe_FilePayload,
    'coding.start': CodingStartPayload,
    'coding.approve': CodingApprovePayload,
}
