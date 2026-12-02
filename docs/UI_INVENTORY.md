# Kira Qt UI — Behavior, Feature & Ownership Inventory

**Snapshot:** 2026-12-02, branch new-main  
**Scope:** Existing PySide6 desktop UI and its visible behavior. This is a source inventory, not a redesign proposal.  
**Verification:** Repository source and existing hand-off documents were inspected. No application, Qt test, build or hardware test was run. UI state that cannot be established from source is marked **unknown**.

## 1. Composition and runtime shape

The production desktop shell is MainWindow in kira/ui/main_window.py. Feature composition is assembled by kira/ui/main_window_composition.py. The shell delegates user workflows to eight window-scoped feature controllers:

| Controller | UI ownership | Main service dependencies |
|---|---|---|
| SessionController | Active character/session, chat history and rows, conversation list, message rendering/actions, greeting, chat theme, navigation synchronization and resize handling | SessionManager, SessionApplicationService, ChatApplicationService, CharacterService, MoodService, VoiceApplicationService, InitiativeApplicationService, ProviderApplicationService, VisionApplicationService, ToolAgent |
| ChatController | User submission, chat request lifecycle, edit/resend, web/search/attachment intent and response presentation | ChatApplicationService, ChatSearchApplicationService, WebSearchService, ChatTransferApplicationService, ChatEventPublisher, attachment adapter, settings |
| RuntimeController | Runtime toggles, selected route, voice/live listening, realtime ASR, tools, idle/proactive behavior, companion and game-mode runtime actions | VoiceApplicationService, ProviderApplicationService, RuntimeSettingsApplicationService, GameModeApplicationService, InitiativeApplicationService, ToolAgent |
| VoiceSettingsController | Builds the chat surface, Voice page, assistant identity/model controls, news feed panel, device/model settings and voice tests | VoiceApplicationService, ASRManager, CharacterService, MoodService, NewsFeedService, settings |
| ProviderSettingsController | Provider/API configuration, model catalogue, Ollama model controls, route editing, failover, benchmark and network policy | ProviderApplicationService, settings, RuntimeController peer actions |
| CharacterSettingsController | Character CRUD, profile/personality, per-character voice/resources/notes/initiative/theme and appearance controls | CharacterService, MoodService, settings, lifecycle/runtime peers |
| AttachmentsVisionController | Attachment and image workflows, Eye Mode, desktop/game capture, live visual session, OCR/highlights and commentary | VisionApplicationService, GameModeApplicationService, DesktopContextApplicationService, CodingAgentApplicationService, VoiceApplicationService, ToolAgent |
| LifecycleController | Save/apply settings, startup/shutdown, language, tray/window behavior, local model lifecycle and application-level commands | RuntimeSettingsApplicationService, ProviderApplicationService, settings, platform adapters |

Feature controllers are registered by FeatureControllerRegistry and materialized lazily. Their shared WindowPresentationContext exposes declared state/services/adapters/views buckets. Per-controller field, peer-controller and resource access is allow-listed; adding an undeclared dependency is an architecture change, not a reason to access arbitrary MainWindow attributes. The composition root may use the root context; a feature controller must use its scoped context.

Application services are injected into the composition root. UI controllers should translate widget signals into service calls and render results. They should not become second owners of provider policy, session state machines, character profiles, vision policy, persistence or voice engine selection.

## 2. Page and surface inventory

The main tab widget contains the following user-facing surfaces. The console Logs tab is conditional on a console-log capture service being supplied.

| Surface | Construction owner | Visible capabilities |
|---|---|---|
| Chat | VoiceSettingsController.build_chat_tab(), then appearance_runtime applies the chat skin | Per-character chat tabs, conversation history, composer, message actions, attachments, toolbar, mood and companion/dashboard surfaces |
| Characters | CharacterSettingsController.build_characters_tab() | Character selection, add/edit/delete, portrait/art and theme, personality traits, per-character voice, resources, notes and initiative |
| Appearance | CharacterSettingsController.build_appearance_tab() | Background color, brightness, glow, transparency, Acrylic/Mica/off and reset |
| General | CharacterSettingsController.build_general_tab() | Nested Preferences, Skills and Help pages |
| AI | ProviderSettingsController.build_ai_tab() | Provider/API configuration, network policy, model catalogue/import, Ollama configuration and advanced route/failover editor |
| Voice | VoiceSettingsController.build_voice_tab() | Microphone/output selection, ASR and TTS engines/models, local/cloud fallback, live listening, realtime ASR and speech controls |
| Eye / Vision | AttachmentsVisionController.build_eye_vision_page() | Eye Mode toggle, monitor selection, Game Mode profile and live-frame budget |
| Logs (optional) | build_console_log_page() when console_log_capture is injected | Runtime console log viewing and clear action |

### 2.1 Chat and dashboard surface

The chat page is created by VoiceSettingsController.build_chat_tab(). It contains the character-tab row, avatar/status presentation, conversation sidebar, chat header/history stack and composer. apply_appearance() applies apply_chat_shell() first and apply_dashboard_chat() second. Both layers are idempotent and operate on the already-built widgets; they move and restyle existing widgets rather than recreating the page.

Chat behavior visible in the source:
- Separate character tabs and active-character switching; character changes update the character-owned palette/background and conversation list.
- New chat, conversation history, conversation switching and conversation organization actions (rename, pin, share, delete where available).
- User/assistant message rendering, copy, edit for user messages, regenerate and speak for assistant messages. History messages do not receive a fabricated timestamp.
- Composer send/stop, multiline input, expand/tools tray, emoji, attachment strip, route/search/vision/microphone/voice controls and file/image attachment handling.
- Typing/busy indicator and stream/status presentation.
- Mood card and live mood sparkline read from MoodService; the sparkline is not a microphone/audio waveform.
- Right-side call, voice and surprise actions. Call mirrors the Voice page's live toggle when available; Voice mirrors the composer's speaker toggle and reads the last assistant reply; Surprise inserts a local surprise line without a model request. If the required toggle is absent, the relevant action falls back to the “coming soon” status.
- Journal navigation swaps the chat card for the character's NewsFeedPanel and refreshes it for the front character. Returning to another chat navigation item restores the chat card.
- Home and Chat point to the existing chat tab; there is no distinct Home page in the current tab map. Voice Call, Memories and Gallery are “coming soon” navigation placeholders. Settings opens the existing settings menu/page path. Header search/sliders and some decorative dashboard statistics/actions remain display-only as recorded in DASHBOARD_UI_HANDOFF.md.

The chat skin is split by responsibility:
- chat_shell.py composes the three-column dashboard: left brand/navigation/conversation list/Quick People, centre greeting/stat cards/chat, right portrait/actions/mood/quote. It owns responsive width changes and Journal/chat surface swapping.
- dashboard_chat.py paints message bubbles, Today chip, header icons, composer pill, typing box and portrait behavior. It wraps selected SessionController instance methods so the skin survives character/session refreshes; the class implementation is not rewritten.
- appearance_runtime.py is the activation point. It applies the global stylesheet and character theme, then calls apply_chat_shell(context) and apply_dashboard_chat(context).
- SessionController.resizeEvent() imports resize_chat_shell() and defers the width-based reflow until Qt has assigned the new page geometry.

### 2.2 Characters

CharactersPage is built by CharacterSettingsController. Personality/identity controls are embedded in this page; the old build_personality_tab() is a compatibility entry point returning the same page. The AssistantPage identity box (name/persona/modes/temperature) is attached beneath the character card.

User-visible operations:
- Select active character; add, edit and delete character profiles.
- Choose/reset character theme color and preview mood expressions.
- Save personality/traits and per-character initiative.
- Edit per-character voice rate/volume, notes and resource references.
- Select character artwork/avatar and chat background; open character sounds.
- Control companion presentation: perch/hang, companion height, follow strength, motion strength, click reactions, always-on-top, proactive check-ins/initiative, idle talk, auto-dance, startup and tray behavior (some controls are distributed across CharactersPage and other settings surfaces).

Settings and persisted profile areas observed include active_character_id, character_traits, character_voice, character_resources, character_notes, character_initiative, character_initiative_history, character_theme_colors, reactions and companion/window behavior values.

### 2.3 Appearance

AppearancePage owns the visible appearance inputs:
- appearance.background_color
- appearance.brightness (40–150 range in theme calculations)
- appearance.glow
- appearance.transparency
- window_effect: off, acrylic or mica

The page emits apply/color/reset intents. The appearance controller updates the runtime stylesheet, chat theme, icon/neon glow, native window effect and optional save. Control changes are scheduled with a short page-owned timer (160 ms debounce). Acrylic/Mica support is platform-gated; unsupported Windows effects may resolve to off. A change between “off” and a glass effect can show a restart hint for full application.

### 2.4 General: Preferences, Skills and Help

General is a nested tab surface:
- PreferencesPage: UI language (fa/en), Tavily key, web-search depth and fallback, web-search test, UI design-guidance toggle, clear/restore chat history, open memory dialog, import old chat history and About/version rows.
- SkillsPage: list installed shared skills, install ZIP or folder, enable/disable and uninstall. Character profile associations are displayed through the shared-skills service.
- HelpPage: user-facing help/instructions content.

Observed preference keys include ui_lang, tavily_api_key, web_depth, web_fallback, ui_design_guidance_enabled and news_health_region. History/memory actions are commands, not simple settings.

### 2.5 AI and provider settings

The AI page combines:
- API/provider rows and credential/configuration operations.
- Network policy toggle between local_only and cloud_permitted, with role_provider_allowlist safeguards.
- Model catalogue refresh, enable/disable, test, archive and restore.
- Import local model from file/folder (GGUF Chat, Shenava STT or Piper ONNX TTS).
- Ollama URL/local model options (model settings are embedded from AssistantPage).
- MCP registry panel.
- Collapsed advanced provider/route editor: create/delete/select/reorder routes, manual/automatic route, enabled state, timeout/cooldown/context/predict settings, failover, route test, benchmark and auto-free chain.

Settings observed include providers, network_policy, role_provider_allowlist, ollama_url, manual_route_id, default_route_id, failover_enabled and model. API keys and provider credentials must remain secret and must never be copied into visual inventories or logs.

### 2.6 Voice

VoicePage exposes:
- Input and output device selection.
- Microphone gain/sensitivity, wake timeout and barge-in.
- Voice enable/live listening and realtime ASR toggle.
- Local ASR enable, backend and model selection, Shenava model download and file transcription test.
- Local TTS enable, local model selection, Piper download/test and Kitten test.
- TTS engine/default backend, Gemini Live provider/model/voice, local fallback, stream speech, speak replies, rate and volume.
- Capability/status refresh and autosave.

VoiceSettingsController connects the page signals to RuntimeController, VoiceApplicationService/ASRManager, download workers and test flows. The new Qt-free VoiceBackend facade is exposed by VoiceApplicationService; it is an adapter boundary, not yet a replacement of every legacy widget/controller call path.

### 2.7 Eye Mode, attachments and Game Mode

EyeVisionPage owns the visible Eye Mode toggle, monitor selection, Game Mode profile and live-frame budget. AttachmentsVisionController owns the related workflows:
- Pick, paste, drop, capture and remove image/file attachments; upload/progress/error presentation.
- Camera/live-image/Gemini Live visual session coordination and frame budgeting.
- Desktop/foreground capture, monitor allowlist/selection and privacy checks.
- Game Mode profile and game commentary, game vision, voice/game audio Listener/transcript, live highlights and proactive commentary.
- OCR/vision analysis and coding-agent handoff where enabled.

Observed settings include desktop_vision_enabled and game_commentary; selected monitor, profile and budget also include runtime state. Capture permissions and current foreground-window identity are behavioral constraints and must not be reduced to cosmetic toggles.

### 2.8 News/Journal

NewsFeedService and NewsFeedPanel are created alongside the chat tab. The panel supports refresh, location/region detection and region confirmation; news_health_region is persisted. Journal navigation temporarily replaces the centre chat card with this panel while preserving the outer shell and character context. The panel is hidden from the normal chat centre.

### 2.9 Frameless window and cross-cutting behavior

- Frameless/custom frame support includes title/window controls, maximize/restore, drag and resize grips, plus platform-specific DWM behavior.
- Main window fluid guard sets a minimum window size of 360×320 and applies resizable, scrollable page/layout policies.
- Generic fluid layout defaults are margins (12, 10, 12, 12), spacing 10, and SetMinAndMaxSize.
- MotionManager provides Qt property animations and grouped/stop/pause/resume/shutdown lifecycle. It is an animation utility, not a source of domain state.
- LifecycleController owns startup/shutdown, apply/save, language retranslation, local-model load/unload, autostart, minimize/close-to-tray and window flags.
- UI shortcuts and drag/drop are installed at the window boundary and dispatched to the owning feature controller.
- Console Logs exist only when the log-capture dependency is injected.

## 3. Main user flows and state transitions

| Flow | UI entry | Expected owner/delegation | Behavior to preserve |
|---|---|---|---|
| Send a message | Chat composer | ChatController → ChatApplicationService; Runtime/Provider/Brain/Reflection services as injected | Character/conversation scope, route/tool precedence, stream events, cancel/retry and history persistence |
| Switch character | Quick People / character selector | CharacterSettingsController + SessionController → CharacterService/SessionApplicationService | Each character's independent session, history, theme, voice profile and mood scope |
| New/switch/manage conversation | Chat sidebar | SessionController → SessionApplicationService/ChatApplicationService and organization/search/transfer services | Conversation identity, ordering, pin/share/rename/delete, history restoration and active state |
| Edit/regenerate/speak | Message action row | ChatController/SessionController → ChatApplicationService/VoiceApplicationService | Edit resubmits the correct user turn; regenerate uses the original user prompt; speak reads the selected character's last reply |
| Attach image/file | Composer, paste/drop or screenshot | ChatAttachmentController + AttachmentsVisionController → vision/file/tool services | File cap, MIME/size validation, progress/errors, attachment/session association and privacy rules |
| Open Journal | Left dashboard navigation | chat_shell activation + NewsFeedPanel/NewsFeedService | Swap chat centre with journal panel; character/region-specific refresh; restore chat when leaving |
| Start Voice/live listening | Voice page or chat Call/Voice | RuntimeController → VoiceApplicationService/ASRManager/Gemini Live | Distinguish local ASR, TTS, Gemini Live duplex audio and speaker readout; honor device/model/fallback settings |
| Configure model/provider/route | AI page | ProviderSettingsController → ProviderApplicationService; route selection via RuntimeController | Keep credentials, route priority, failover, policy allowlists, timeout and model context synchronized |
| Enable Eye/Game Mode | Eye page / game controls | AttachmentsVisionController → Vision/GameMode/DesktopContext services | Foreground identity, privacy/blocklist, frame queue/rate/budget, capture source and active-session gating |
| Change appearance | Appearance page or character change | AppearanceRuntime + SessionController + theme functions | Preserve global effect and per-character color/background/glow, and reapply chat skin in correct order |
| Apply settings/close | Save, language, window close | LifecycleController + RuntimeSettingsApplicationService and platform adapters | Persist validated values, stop workers/listeners, flush sessions and dispose resources without closing active owners early |

## 4. Existing settings surface (observed keys, grouped)

This is the set of user-facing keys observed in the inspected pages/controllers, not a replacement for the canonical settings schema. New UI must use the existing key semantics and defaults unless a migration is separately approved.

| Area | Observed keys |
|---|---|
| Identity / character | assistant_name, persona, active_modes, active_character_id, character_traits, character_voice, character_resources, character_notes, character_initiative, character_initiative_history, character_theme_colors |
| Chat / context | model, temperature, memory_context_limit, chat_context_char_limit, web_search, image_search, eye_auto_screenshot, ui_lang |
| Provider / routing | providers, network_policy, role_provider_allowlist, ollama_url, manual_route_id, default_route_id, failover_enabled |
| Voice / audio | mic_device, output_device, mic_gain, mic_sensitivity, barge_in, wake_timeout, realtime_asr_enabled, voice_engine, voice_rate, voice_volume, stt_language, stream_speech, speak_replies, speak_on, local_voice_asr, local_voice_asr_backend, local_voice_asr_model, local_voice_tts, local_voice_tts_model, tts_engine, default_tts_backend, kitten_model, gemini_live_provider, gemini_live_model, gemini_voice, voice_local_fallback |
| Appearance | appearance.background_color, appearance.brightness, appearance.glow, appearance.transparency, window_effect |
| General / search | tavily_api_key, web_depth, web_fallback, ui_design_guidance_enabled, news_health_region |
| Companion / lifecycle | start_with_windows, minimize_to_tray, close_to_tray, companion_perch, companion_hang, companion_height, follow_strength, motion_strength, click_reactions, always_on_top, proactive_checkins, idle_talk, game_commentary, auto_dance, desktop_vision_enabled |

Some values live in Character profiles or per-session runtime state rather than a flat settings dictionary. Do not flatten character-owned configuration or runtime-owned state into a generic UI settings blob.

## 5. Migration boundary: what belongs in Core vs UI

### Keep in UI adapters
- PySide6 widget/page construction, layouts, focus/accessibility, visual effects, QSS, icon painting and theme application.
- Qt signal/slot connection, dialogs, file pickers, drag/drop, keyboard shortcuts and window-manager integration.
- Worker/thread/timer wiring, progress/status presentation and Qt resource disposal.
- Responsive layout, page switching, rendering messages/attachments/news and mapping typed events to widgets.

### Move or keep in Core/Application services
- Conversation/session creation, activation, history restoration, persistence and organization policy → SessionApplicationService / ChatApplicationService.
- Message request orchestration, edit/regenerate semantics, route/tool precedence, web search decisions and response event contracts → ChatApplicationService plus dedicated search/provider/brain/reflection services.
- Provider credentials, model discovery/cache, route/failover/network policy and benchmarks → ProviderApplicationService and provider-domain modules.
- Vision capture authorization, foreground privacy rules, frame budget and analysis policies → VisionApplicationService / DesktopContextApplicationService / GameModeApplicationService.
- Character profile CRUD, profile-scoped notes/resources/voice/initiative and theme ownership → CharacterService / Character application boundary.
- Voice engine selection, native availability, ASR/TTS lifecycle, device identity and typed voice events → VoiceApplicationService/VoiceBackend contracts; UI provides Qt device/listener ports.
- Settings validation, migration, persistence and runtime apply policy → RuntimeSettingsApplicationService. LifecycleController should only collect/apply UI intents and render status.
- Companion reactions/initiative and mood transitions remain owned by their existing services; UI only renders current state and dispatches user intent.

### Controller hotspots and recommended split points

The following modules are over 40 KB and should not be carried as single units into a new UI. Sizes are source-tree estimates; split boundaries are responsibilities, not an instruction to rewrite in one pass.

| File | Approx. size | Current concern / split boundary |
|---|---:|---|
| main_window_session.py | 86–87 KB / 1,754 lines | Split session lifecycle/history, conversation list/actions, message rendering/actions, theme/presentation and navigation/resize adapters |
| main_window_provider_settings.py | 72–75 KB / 1,373 lines | Split provider/API editor, model catalogue/local Ollama, route/failover editor and network-policy UI adapter |
| chat_shell.py | 65.5 KB / 1,401 lines | Separate shell layout, navigation, profile/Quick People, mood/right panel and responsive layout; keep skin helpers independent of domain services |
| main_window_voice_settings.py | 61.4 KB / 1,210 lines | Split chat-page composition/news panel, Assistant identity/model controls, Voice page/device/model controls and download/test workflows |
| main_window_runtime.py | 53.4 KB / 937 lines | Split voice/listening runtime, route/tools/stream operations, companion/initiative/game actions and lifecycle-independent status rendering |
| main_window_attachments_vision.py | 46.5 KB / 938 lines | Split file attachments, desktop capture/privacy, Eye Mode/live video, Game Mode audio/commentary and OCR/coding-agent handoff |
| main_window_chat.py | 42.9 KB / 736 lines | Split request submission/stream events, edit/regenerate/message actions, web/search and transfer/attachment intents |
| news_feed_panel.py | 41.5 KB / 901 lines | Split feed data state/service from card/panel rendering and region controls |

Other large files should be checked when a migration task reaches them. File size alone is not a reason to rewrite a stable module.

## 6. Preservation checklist for any replacement UI

- Keep the same settings keys, types, defaults, validation, autosave behavior and language direction.
- Keep fa/en translations, RTL/LTR behavior and per-widget direction rules; do not assume the whole shell is RTL.
- Keep each character's independent conversation, theme, mood, portrait/background, voice profile and initiative scope.
- Keep message event order, streaming state, stop/cancel semantics, history identity and message action semantics.
- Keep provider/network privacy boundaries, route/failover behavior and credential secrecy.
- Keep attachment validation, file caps, worker ownership, progress/error states and cleanup.
- Keep foreground-window/privacy checks, bounded vision frame flow and Game Mode gating.
- Keep device IDs/legacy setting formats; a visible device name is not necessarily the persisted backend ID.
- Keep graceful shutdown: stop/await workers and listeners before releasing their owners or disconnecting required signals.
- Keep optional dependencies optional: Logs, Qt platform effects and hardware ports must degrade without breaking app startup.
- Treat dashboard items explicitly marked display-only as placeholders; do not accidentally promise a working feature during a visual rewrite.
- Do not infer a feature is unused merely because its widget is moved/reparented by a skin module.

## 7. Known unknowns and evidence limits

- No owner-supplied reference screenshots or application screenshots were found in this repository snapshot. Character portraits and chat background images are artwork assets, not UI screenshots.
- The active chat skin has existing hand-off notes, including known differences and unrendered states. A current pixel comparison against the user's reference image is **unknown**.
- The reference font is described in the dashboard hand-off as a rounded geometric sans; the current base stylesheet uses Vazirmatn/Segoe UI/Tahoma. A licensed font asset and visual approval are not present in this inventory.
- Actual UI appearance on the owner's Windows build, native window effects, DPI scaling, device availability and all screen sizes are **unknown** until run on the target machine.
- Some decorative dashboard statistics/round header controls and navigation destinations are display-only or conditional; see the dashboard hand-off and source handlers before presenting them as functional.
- The flat settings keys above are observed source references; a complete schema audit and migration plan are outside this source inventory.

## 8. Source index inspected

Core composition/presentation: kira/main.py, kira/ui/main_window.py, kira/ui/main_window_composition.py, kira/ui/feature_controller_registry.py, kira/ui/window_presentation_context.py, kira/ui/window_feature_controller.py, kira/ui/main_window_*_support.py.

Feature controllers: main_window_session.py, main_window_chat.py, main_window_runtime.py, main_window_voice_settings.py, main_window_provider_settings.py, main_window_character_settings.py, main_window_attachments_vision.py, main_window_lifecycle.py.

Chat/appearance: chat_shell.py, dashboard_chat.py, appearance_runtime.py, theme.py, dash_theme.py, ui_icons.py, custom_window_frame.py, motion_manager.py, responsive_layout.py, window_fluid_guard.py.

Pages/components: pages/appearance_page.py, assistant_page.py, characters_page.py, preferences_page.py, voice_page.py, eye_vision_page.py, skills_page.py, help_page.py, news_feed_page.py, news_feed_panel.py; components/chat_composer.py, chat_header.py, model_combo.py, models_panel.py, route_editor.py and related UI components.

Existing hand-offs used: docs/CHAT_UI_HANDOFF.md, docs/DASHBOARD_UI_HANDOFF.md, docs/UI_MOTION_FOUNDATION.md, docs/MODULE_OWNERSHIP.md.
