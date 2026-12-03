"""GENERATED UI bridge command payload models. Do not edit by hand."""
from __future__ import annotations

from typing import Any, Literal, NotRequired, Required, TypedDict

PROTOCOL_VERSION = 1
COMMAND_NAMES = frozenset(('chat.list_conversations', 'chat.get_messages', 'chat.delete_turn_messages', 'chat.create_conversation', 'chat.submit_message', 'chat.cancel_request', 'chat.archive_conversation', 'chat.restore_conversation', 'chat.trash_conversation', 'session.list', 'session.create', 'session.activate', 'session.close', 'character.list', 'character.get', 'character.create', 'character.update', 'character.delete', 'emotion.set_traits', 'emotion.activate_character', 'emotion.user_message', 'emotion.model_user_states', 'memory.list', 'memory.add_note', 'memory.update_item', 'memory.delete_item', 'memory.forget_all', 'memory.forget_conversation', 'providers.get_routes', 'providers.set_default_route', 'providers.set_manual_route', 'providers.set_failover', 'providers.update_route', 'providers.update_provider', 'voice.status', 'voice.command', 'voice.settings_snapshot', 'voice.update_settings', 'voice.speak', 'vision.snapshot', 'vision.set_mode', 'vision.cancel_session', 'game_mode.permissions', 'skills.list', 'skills.is_enabled', 'skills.set_enabled', 'skills.uninstall', 'news.list', 'news.refresh', 'settings.get', 'settings.set', 'settings.set_secret', 'diagnostics.snapshot', 'mcp.list', 'character.set_active', 'emotion.current', 'settings.catalog', 'settings.search', 'settings.reset', 'settings.export',))
EVENT_TYPES = frozenset(('request_submitted', 'request_started', 'request_completed', 'request_failed', 'request_cancelled', 'stream_started', 'stream_chunk_received', 'stream_completed', 'stream_interrupted', 'session_created', 'session_activated', 'session_deactivated', 'session_closed', 'session_failed', 'message_saved', 'history_loaded', 'persistence_failed', 'command_dispatch_started', 'command_dispatch_completed', 'command_dispatch_failed', 'conversation_archived', 'conversation_restored', 'conversation_trashed', 'conversation_restored_from_trash', 'conversation_permanently_deleted', 'conversation_metadata_updated', 'bridge_error', 'voice_event', 'vision_event', 'settings_changed',))
CommandName = Literal['chat.list_conversations', 'chat.get_messages', 'chat.delete_turn_messages', 'chat.create_conversation', 'chat.submit_message', 'chat.cancel_request', 'chat.archive_conversation', 'chat.restore_conversation', 'chat.trash_conversation', 'session.list', 'session.create', 'session.activate', 'session.close', 'character.list', 'character.get', 'character.create', 'character.update', 'character.delete', 'emotion.set_traits', 'emotion.activate_character', 'emotion.user_message', 'emotion.model_user_states', 'memory.list', 'memory.add_note', 'memory.update_item', 'memory.delete_item', 'memory.forget_all', 'memory.forget_conversation', 'providers.get_routes', 'providers.set_default_route', 'providers.set_manual_route', 'providers.set_failover', 'providers.update_route', 'providers.update_provider', 'voice.status', 'voice.command', 'voice.settings_snapshot', 'voice.update_settings', 'voice.speak', 'vision.snapshot', 'vision.set_mode', 'vision.cancel_session', 'game_mode.permissions', 'skills.list', 'skills.is_enabled', 'skills.set_enabled', 'skills.uninstall', 'news.list', 'news.refresh', 'settings.get', 'settings.set', 'settings.set_secret', 'diagnostics.snapshot', 'mcp.list', 'character.set_active', 'emotion.current', 'settings.catalog', 'settings.search', 'settings.reset', 'settings.export']
EventName = Literal['request_submitted', 'request_started', 'request_completed', 'request_failed', 'request_cancelled', 'stream_started', 'stream_chunk_received', 'stream_completed', 'stream_interrupted', 'session_created', 'session_activated', 'session_deactivated', 'session_closed', 'session_failed', 'message_saved', 'history_loaded', 'persistence_failed', 'command_dispatch_started', 'command_dispatch_completed', 'command_dispatch_failed', 'conversation_archived', 'conversation_restored', 'conversation_trashed', 'conversation_restored_from_trash', 'conversation_permanently_deleted', 'conversation_metadata_updated', 'bridge_error', 'voice_event', 'vision_event', 'settings_changed']

class CHatLIstConversationsPayload(TypedDict):
    character_id: Required[str]
    statuses: NotRequired[list[Literal['active', 'archived', 'trashed', 'closed']]]

class CHatGEtMessagesPayload(TypedDict):
    character_id: Required[str]
    conversation_id: Required[str]
    limit: NotRequired[int]
    after_id: NotRequired[int]

class CHatDEleteTurnMessagesPayload(TypedDict):
    session_id: Required[str]
    character_id: Required[str]
    conversation_id: Required[str]
    turn_id: Required[str]
    roles: Required[list[Literal['user', 'assistant']]]

class CHatCReateConversationPayload(TypedDict):
    character_id: Required[str]
    title: NotRequired[str]
    metadata: NotRequired[dict[str, Any]]

class CHatSUbmitMessagePayload(TypedDict):
    session_id: Required[str]
    character_id: Required[str]
    conversation_id: NotRequired[str]
    text: Required[str]
    voice: NotRequired[bool]
    metadata: NotRequired[dict[str, Any]]

class CHatCAncelRequestPayload(TypedDict):
    request_id: Required[str]
    partial_status: NotRequired[Literal['cancelled', 'interrupted']]

class CHatARchiveConversationPayload(TypedDict):
    conversation_id: Required[str]
    character_id: Required[str]

class CHatREstoreConversationPayload(TypedDict):
    conversation_id: Required[str]
    character_id: Required[str]

class CHatTRashConversationPayload(TypedDict):
    conversation_id: Required[str]
    character_id: Required[str]

class SEssionLIstPayload(TypedDict):
    pass

class SEssionCReatePayload(TypedDict):
    character_id: Required[str]

class SEssionACtivatePayload(TypedDict):
    session_id: Required[str]
    character_id: Required[str]

class SEssionCLosePayload(TypedDict):
    session_id: Required[str]
    character_id: Required[str]

class CHaracterLIstPayload(TypedDict):
    pass

class CHaracterGEtPayload(TypedDict):
    character_id: Required[str]

class CHaracterCReatePayload(TypedDict):
    name: Required[str]
    description: NotRequired[str]
    prompt: NotRequired[str]

class CHaracterUPdatePayload(TypedDict):
    character_id: Required[str]
    name: NotRequired[str]
    description: NotRequired[str]
    prompt: NotRequired[str]

class CHaracterDEletePayload(TypedDict):
    character_id: Required[str]

class EMotionSEtTraitsPayload(TypedDict):
    character_id: Required[str]
    traits: Required[dict[str, Any]]

class EMotionACtivateCharacterPayload(TypedDict):
    character_id: Required[str]
    traits: NotRequired[dict[str, Any]]

class EMotionUSerMessagePayload(TypedDict):
    character_id: Required[str]
    text: Required[str]

class EMotionMOdelUserStatesPayload(TypedDict):
    character_id: Required[str]
    states: Required[list[str]]

class MEmoryLIstPayload(TypedDict):
    character_id: Required[str]

class MEmoryADdNotePayload(TypedDict):
    character_id: Required[str]
    text: Required[str]

class MEmoryUPdateItemPayload(TypedDict):
    character_id: Required[str]
    item_id: Required[str]
    text: Required[str]

class MEmoryDEleteItemPayload(TypedDict):
    character_id: Required[str]
    item_id: Required[str]

class MEmoryFOrgetAllPayload(TypedDict):
    character_id: Required[str]

class MEmoryFOrgetConversationPayload(TypedDict):
    character_id: Required[str]

class PRovidersGEtRoutesPayload(TypedDict):
    pass

class PRovidersSEtDefaultRoutePayload(TypedDict):
    route_id: Required[str]

class PRovidersSEtManualRoutePayload(TypedDict):
    route_id: Required[str]

class PRovidersSEtFailoverPayload(TypedDict):
    enabled: Required[bool]

class PRovidersUPdateRoutePayload(TypedDict):
    route_id: Required[str]
    changes: Required[dict[str, Any]]

class PRovidersUPdateProviderPayload(TypedDict):
    provider_id: Required[str]
    changes: Required[dict[str, Any]]

class VOiceSTatusPayload(TypedDict):
    pass

class VOiceCOmmandPayload(TypedDict):
    operation: Required[Literal['start', 'stop', 'start_capture', 'stop_capture', 'release_output_for_live_route', 'interrupt', 'start_mic_test', 'stop_mic_test']]

class VOiceSEttingsSnapshotPayload(TypedDict):
    pass

class VOiceUPdateSettingsPayload(TypedDict):
    values: Required[dict[str, Any]]

class VOiceSPeakPayload(TypedDict):
    character_id: Required[str]
    text: Required[str]
    test: NotRequired[bool]

class VIsionSNapshotPayload(TypedDict):
    session_id: NotRequired[str]

class VIsionSEtModePayload(TypedDict):
    mode: Required[Literal['balanced', 'quality', 'performance', 'low_latency', 'high_quality']]

class VIsionCAncelSessionPayload(TypedDict):
    session_id: Required[str]

class GAmeModePErmissionsPayload(TypedDict):
    profile: Required[str]

class SKillsLIstPayload(TypedDict):
    pass

class SKillsISEnabledPayload(TypedDict):
    skill_id: Required[str]
    character_id: Required[str]

class SKillsSEtEnabledPayload(TypedDict):
    skill_id: Required[str]
    enabled: Required[bool]
    character_id: NotRequired[str]

class SKillsUNinstallPayload(TypedDict):
    skill_id: Required[str]

class NEwsLIstPayload(TypedDict):
    character_id: Required[str]
    limit: NotRequired[int]

class NEwsREfreshPayload(TypedDict):
    character_id: Required[str]

class SEttingsGEtPayload(TypedDict):
    keys: Required[list[str]]

class SEttingsSEtPayload(TypedDict):
    key: Required[str]
    value: Required[Any]
    character_id: NotRequired[str]

class SEttingsSEtSecretPayload(TypedDict):
    secret_key: Required[Literal['tavily_api_key', 'provider_api_key']]
    provider_id: NotRequired[str]
    value: Required[str]

class DIagnosticsSNapshotPayload(TypedDict):
    pass

class MCpLIstPayload(TypedDict):
    pass

class CHaracterSEtActivePayload(TypedDict):
    character_id: Required[str]

class EMotionCUrrentPayload(TypedDict):
    character_id: Required[str]
    query: NotRequired[str]

class SEttingsCAtalogPayload(TypedDict):
    pass

class SEttingsSEarchPayload(TypedDict):
    query: Required[str]
    limit: NotRequired[int]

class SEttingsREsetPayload(TypedDict):
    key: NotRequired[str]
    group: NotRequired[str]
    character_id: NotRequired[str]

class SEttingsEXportPayload(TypedDict):
    pass

COMMAND_PAYLOAD_MODELS: dict[str, type[TypedDict]] = {
    'chat.list_conversations': CHatLIstConversationsPayload,
    'chat.get_messages': CHatGEtMessagesPayload,
    'chat.delete_turn_messages': CHatDEleteTurnMessagesPayload,
    'chat.create_conversation': CHatCReateConversationPayload,
    'chat.submit_message': CHatSUbmitMessagePayload,
    'chat.cancel_request': CHatCAncelRequestPayload,
    'chat.archive_conversation': CHatARchiveConversationPayload,
    'chat.restore_conversation': CHatREstoreConversationPayload,
    'chat.trash_conversation': CHatTRashConversationPayload,
    'session.list': SEssionLIstPayload,
    'session.create': SEssionCReatePayload,
    'session.activate': SEssionACtivatePayload,
    'session.close': SEssionCLosePayload,
    'character.list': CHaracterLIstPayload,
    'character.get': CHaracterGEtPayload,
    'character.create': CHaracterCReatePayload,
    'character.update': CHaracterUPdatePayload,
    'character.delete': CHaracterDEletePayload,
    'emotion.set_traits': EMotionSEtTraitsPayload,
    'emotion.activate_character': EMotionACtivateCharacterPayload,
    'emotion.user_message': EMotionUSerMessagePayload,
    'emotion.model_user_states': EMotionMOdelUserStatesPayload,
    'memory.list': MEmoryLIstPayload,
    'memory.add_note': MEmoryADdNotePayload,
    'memory.update_item': MEmoryUPdateItemPayload,
    'memory.delete_item': MEmoryDEleteItemPayload,
    'memory.forget_all': MEmoryFOrgetAllPayload,
    'memory.forget_conversation': MEmoryFOrgetConversationPayload,
    'providers.get_routes': PRovidersGEtRoutesPayload,
    'providers.set_default_route': PRovidersSEtDefaultRoutePayload,
    'providers.set_manual_route': PRovidersSEtManualRoutePayload,
    'providers.set_failover': PRovidersSEtFailoverPayload,
    'providers.update_route': PRovidersUPdateRoutePayload,
    'providers.update_provider': PRovidersUPdateProviderPayload,
    'voice.status': VOiceSTatusPayload,
    'voice.command': VOiceCOmmandPayload,
    'voice.settings_snapshot': VOiceSEttingsSnapshotPayload,
    'voice.update_settings': VOiceUPdateSettingsPayload,
    'voice.speak': VOiceSPeakPayload,
    'vision.snapshot': VIsionSNapshotPayload,
    'vision.set_mode': VIsionSEtModePayload,
    'vision.cancel_session': VIsionCAncelSessionPayload,
    'game_mode.permissions': GAmeModePErmissionsPayload,
    'skills.list': SKillsLIstPayload,
    'skills.is_enabled': SKillsISEnabledPayload,
    'skills.set_enabled': SKillsSEtEnabledPayload,
    'skills.uninstall': SKillsUNinstallPayload,
    'news.list': NEwsLIstPayload,
    'news.refresh': NEwsREfreshPayload,
    'settings.get': SEttingsGEtPayload,
    'settings.set': SEttingsSEtPayload,
    'settings.set_secret': SEttingsSEtSecretPayload,
    'diagnostics.snapshot': DIagnosticsSNapshotPayload,
    'mcp.list': MCpLIstPayload,
    'character.set_active': CHaracterSEtActivePayload,
    'emotion.current': EMotionCUrrentPayload,
    'settings.catalog': SEttingsCAtalogPayload,
    'settings.search': SEttingsSEarchPayload,
    'settings.reset': SEttingsREsetPayload,
    'settings.export': SEttingsEXportPayload,
}
