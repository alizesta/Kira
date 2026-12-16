# Kira UI Architecture, Specification and Performance Reference

> Consolidated UI inventory, motion foundation, visual specification, platform decision, dashboard/chat handoffs and performance protocol. The dated UI tracker archive remains separate as historical task evidence.


---

# Source: `docs/UI_INVENTORY.md`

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

Pages/components: pages/appearance_page.py, assistant_page.py, characters_page.py, preferences_page.py, voice_page.py, eye_vision_page.py, skills_page.py, help_page.py, news_feed_panel.py; components/chat_composer.py, chat_header.py, model_combo.py, models_panel.py, route_editor.py and related UI components.

Existing hand-offs used: docs/CHAT_UI_HANDOFF.md, docs/DASHBOARD_UI_HANDOFF.md, docs/UI_MOTION_FOUNDATION.md, docs/MODULE_OWNERSHIP.md.


---

# Source: `docs/UI_MOTION_FOUNDATION.md`

# Kira UI Motion Foundation

## Scope

MotionManager is a general-purpose Qt animation foundation. It does not depend on the theme, colours, Glow, panels, avatar, chat, or Voice, and does not change the interface appearance by itself.

## Ownership and lifecycle

- One MotionManager is created per window, with that window as its parent.
- Animations use native Qt QPropertyAnimation and animation groups. No Python timer loop or per-frame calculations are added.
- Keyed animations stop the previous animation with the same key when a new one starts.
- Animations are removed from the Registry and released with `deleteLater` after completion or stop.
- All calls must run on the same Qt thread where the Manager was created.
- On the application's accepted exit path, shutdown stops all animations. A failed exit attempt does not shut the Manager down.

## API

- `animate`: animate one writable QObject property.
- `animate_group`: run multiple Property Tracks in parallel or sequence.
- `stop` and `stop_all`: cancel animations; with `finish=True`, apply the final value.
- `pause`, `resume`, `pause_all`, and `resume_all`: temporarily control animations.
- `active_count` and `active_keys`: inspect Registry state.

## Example

```python
from kira.ui.motion_manager import MotionManager, MotionTrack

motion = MotionManager(main_window)
motion.animate(
    panel,
    "maximumHeight",
    260,
    start_value=0,
    duration_ms=240,
    key="settings.panel",
)
motion.animate_group(
    (
        MotionTrack(panel, "minimumWidth", 360, start_value=320),
        MotionTrack(panel, "maximumWidth", 360, start_value=480),
    ),
    parallel=True,
    key="settings.panel.enter",
)
```

An animated property must be declared in the meta-object and writable, or exist as a dynamic property on the QObject.

## Outside this task

Connecting motion to tabs, panels, character behavior, colour palettes, Glass/Neon, and visual effects is future work. The current theme intentionally remains unchanged.


---

# Source: `docs/UI_MOTION_FOUNDATION_FA.md`

# زیرساخت موشن رابط کاربری Kira

## محدوده

MotionManager زیرساخت عمومی انیمیشن Qt است. به تم، رنگ، Glow، طراحی پنل‌ها، آواتار، چت یا Voice وابستگی ندارد و ظاهر رابط را تغییر نمی‌دهد.

## مالکیت و چرخهٔ عمر

- برای هر پنجره یک MotionManager ساخته می‌شود و parent آن همان پنجره است.
- انیمیشن‌ها با QPropertyAnimation و گروه‌های بومی Qt اجرا می‌شوند؛ حلقهٔ تایمر یا محاسبات per-frame در Python اضافه نشده است.
- انیمیشن‌های دارای کلید، با شروع انیمیشن جدید روی همان کلید، قبلی را متوقف می‌کنند.
- انیمیشن‌ها پس از پایان یا توقف از Registry حذف و با deleteLater آزاد می‌شوند.
- تمام فراخوانی‌ها باید از همان Qt thread انجام شوند که Manager در آن ساخته شده است.
- در مسیر خروج پذیرفته‌شدهٔ برنامه، shutdown تمام انیمیشن‌ها را متوقف می‌کند؛ تلاش ناموفق برای خروج Manager را خاموش نمی‌کند.

## API

- animate: انیمیشن یک خاصیت قابل‌نوشتن QObject.
- animate_group: اجرای چند Property Track به‌صورت موازی یا ترتیبی.
- stop و stop_all: لغو انیمیشن‌ها؛ با finish=True مقدار نهایی اعمال می‌شود.
- pause، resume، pause_all و resume_all: کنترل موقت انیمیشن‌ها.
- active_count و active_keys: وضعیت Registry.

## نمونه

    from kira.ui.motion_manager import MotionManager, MotionTrack

    motion = MotionManager(main_window)
    motion.animate(
        panel,
        "maximumHeight",
        260,
        start_value=0,
        duration_ms=240,
        key="settings.panel",
    )
    motion.animate_group(
        (
            MotionTrack(panel, "minimumWidth", 360, start_value=320),
            MotionTrack(panel, "maximumWidth", 360, start_value=480),
        ),
        parallel=True,
        key="settings.panel.enter",
    )

خاصیتی که انیمیت می‌شود باید در meta-object تعریف شده و قابل‌نوشتن باشد یا به‌عنوان dynamic property روی QObject وجود داشته باشد.

## خارج از محدودهٔ این تسک

اتصال موشن به تب‌ها، پنل‌ها، رفتارهای شخصیت، پالت رنگ، Glass/Neon و افکت‌های بصری در تسک‌های بعدی انجام می‌شود؛ تم فعلی عمداً بدون تغییر می‌ماند.


---

# Source: `docs/UI_PERFORMANCE_PROTOCOL.md`

# Kira UI Task 8 — Windows Performance Capture Protocol

**State:** Capture tooling is implemented. No reference-machine measurement has been run or accepted by the agent.

This protocol is for owner-run captures on the reference Windows machine. It deliberately separates browser-rendering metrics from operating-system process metrics. Browser measurements alone cannot report process CPU, GPU-engine use or native window behavior.

## Reference environment to record

Known reference hardware from the UI tracker:
- Intel Core i5-12100F
- AMD Radeon RX 6600 XT (8 GB)
- 32 GB DDR5 RAM
- Windows build, GPU driver, Qt/QtWebEngine and WebView2 versions must be recorded from the actual test machine.

Use the same power plan, display, active apps and Kira workload for every comparison. Close unrelated GPU-heavy applications. Do not change hardware drivers or app settings between paired runs.

## Capture tools

### 1. Browser/UI report

Open the Web UI and use the **Performance** control in the top bar. Shortcut: **Ctrl + Alt + Shift + P**.

Choose a phase and glass tier, add concise workload notes, then press **Start capture**. The panel closes so its own layout is not part of the recorded workload. Run the intended workload and use the floating **Stop** control to finish. Download the JSON report.

The report records:
- requestAnimationFrame intervals: P50/P95/P99/max and counts above nominal 16.7 ms / 33.3 ms frame budgets;
- Long Task durations and Event Timing durations when the WebView supports those observers;
- event-to-next-frame latency for typing, chat scrolling, navigation and real Core stream chunks;
- stream chunk count/rate, document visibility changes, document navigation/paint timing;
- browser/viewport/screen metadata, devicePixelRatio, locale/direction, glass tier, reduced-effect preferences and JS heap when the engine exposes it.

It records no message content or attachments. A browser metric marked unsupported or null is unavailable, not zero.

### 2. Windows process report

Run **Windows PowerShell** from the repository root. Find the Kira window process:

    Get-Process | Where-Object { $_.MainWindowTitle -match 'Kira' } |
      Format-Table Id,ProcessName,MainWindowTitle

Then run a capture against that PID. Example for a 120-second visible-idle sample:

    powershell -ExecutionPolicy Bypass -File .\ui-spike\Measure-WindowsHost.ps1 -ProcessId 1234 -Phase idle-visible -DurationSeconds 120 -IntervalMilliseconds 1000

Replace 1234 with the actual PID. The sampler follows descendants of the root PID using the Windows process parent/child inventory, so separate QtWebEngine renderer/GPU and WebView2 subprocesses are included while they remain parented to the selected UI process. The script writes three local files under ui-performance-results:
- CSV: per-sample aggregated UI-process-tree CPU, working set, private bytes, threads, handles, process age, member PIDs and GPU-engine utilization;
- environment JSON: OS/build, CPU/RAM, GPU/driver, system DPI, executable, Python/PySide6/Qt/QtWebEngine versions when the target is Python, WebView2 and Node versions when found, plus tool/sampling metadata;
- summary JSON: P50/P95/P99/max/mean CPU, working set, private bytes and GPU-engine sum.

CPU is normalized to total machine capacity (0–100% means all logical processors fully occupied). GPU Engine values are summed across engines for the selected process; they can exceed 100% and are **not** whole-adapter utilization. A missing GPU counter is recorded as unavailable, never as zero. Keep the CSV and environment file with every summary.

Start the browser capture first, then the PowerShell sampler, and perform the workload during both windows. Add the PowerShell capture start/end times and the workload details to the browser report notes or run log.

## Required workload matrix

Run each capture at least twice after one warm-up pass. Use 90–120 seconds for short captures and 30 minutes for the soak test. Record the exact app version/commit and whether the host is legacy Qt or Web UI.

| Phase | Host / action | Duration | Required record |
|---|---|---:|---|
| Startup | Cold launch from process start until Chat is usable; separately record the browser navigation/paint report | 3 launches | Manual launch-to-usable duration, process start time, loadEventMs, paint entries |
| Idle visible | Leave Chat visible and untouched | 120 s | CPU, GPU-engine sum, working set/private bytes, frame intervals |
| Idle hidden | Minimize the Kira window; restore only after sampling completes | 120 s | CPU, GPU-engine sum, memory; note visibility and minimized state |
| Scroll | Scroll a long chat history continuously at a steady pace | 120 s | Frame P50/P95/P99, >16.7 / >33.3 ms, scroll-to-frame latency |
| Typing | Type continuously in the composer without sending | 120 s | Frame metrics, typing-to-frame latency, CPU and memory |
| Page switch | Alternate Chat / Settings / Preview routes at a steady pace | 120 s | Navigation-to-frame latency, frame metrics |
| Streaming | Use a real Core-backed response with streaming; do not use synthetic fixtures | 120 s | Chunk rate, chunk-to-frame latency, frame metrics, CPU/GPU/memory |
| Glass tiers | Repeat identical visible-idle and scroll workloads for Flat, Frost and Refraction | 120 s each | Tier value in browser report and OS metrics; visually confirm Refraction is actually active |
| DPI 100/125/150 | Set Windows display scaling to each value, relaunch Kira and repeat idle + scroll | 120 s each | System DPI, browser devicePixelRatio, viewport, clipping/overflow observations |
| Long session | Keep the same workload mix active, alternating idle/chat/scroll/streaming | 30 min | CPU/GPU/memory trend, maximum private bytes, any stutter/freeze/recovery |

For the legacy Qt baseline, use the Windows sampler with phase labels such as legacy-idle-visible, legacy-scroll and legacy-streaming. The browser probe is available only in the Web UI. For the Web UI use matching web-* phase labels. Do not compare unlike workloads.

For DPI runs, change Windows display scaling before launching the app. Do not infer DPI from the selected Windows setting alone: retain both systemDpi and browser devicePixelRatio.

For the hidden/minimized run, requestAnimationFrame is commonly throttled while hidden. Treat browser frame statistics during that phase as diagnostic only; use Windows CPU/GPU/memory samples for hidden-idle acceptance.

## Results ledger

Append actual observations here only after the owner runs the captures. Do not fill missing data with estimates.

| Date/time | Commit | Host | Phase / tier / DPI | Workload | Samples | CPU P95 | Working set P95 | Private bytes P95 | GPU-engine P95 | Frame P95 | Notes |
|---|---|---|---|---|---:|---:|---:|---:|---:|---:|---|
| OWNER PENDING | — | — | — | — | — | — | — | — | — | — | No owner capture supplied |

## Acceptance and interpretation

- Preserve raw browser JSON, Windows CSV, environment JSON and summary JSON. A summary without its raw samples/environment file is incomplete.
- Compare the Web UI against the legacy baseline using the same workload, duration, display, process state and sampling interval.
- Keep P50/P95/P99 and max; averages alone can conceal intermittent stutter.
- Record the actual screen refresh rate separately. The browser's 16.7 ms and 33.3 ms thresholds are nominal 60 Hz markers, not refresh-rate detection.
- A Refraction selection is not proof of live refraction. Inspect the surface over the marked backdrop in the actual host. If it falls back to blur/frost, record that as a failed refraction probe.
- Record visible flicker, black/white artifacts, missed clicks/hit-testing, Persian shaping, mixed-direction text, clipping at each font scale and resizing behavior.
- No performance target or host choice is declared passed until the owner supplies the measurements and visual observations.

## Current limitations

- Agents do not run npm install, frontend builds, tests, the Qt app or GitHub Actions for this UI track (UR-10 and PROJECT_TRACKER rule 6). The scripts are source-reviewed only.
- The Windows sampler must be run on Windows with process access. GPU Engine performance counters may be unavailable on some drivers; the script records that condition.
- Cold-launch-to-usable timing needs a stopwatch/video or an owner startup trace. Browser navigation/paint timing measures the WebView document load, not the entire OS process startup.
- The system-DPI probe is system-level. Browser devicePixelRatio is separately recorded to detect per-window scaling behavior.


---

# Source: `docs/UI_PLATFORM_DECISION.md`

# UI Task G0 — Platform Spike Decision Record

> **Superseded by owner direction on 2026-12-08:** This document records the historical QtWebEngine/Tauri comparison spike only. Tauri 2 + WebView2 is the selected final desktop host. The final product must remove Qt entirely and contain one complete React UI backed by the Rust Core; the old Qt host is not a permanent fallback. See [Platform Rebuild Architecture](PLATFORM_REBUILD_ARCHITECTURE.md) and [the active tracker](../PROJECT_TRACKER.md).


**Branch:** new-main  
**Historical state at archive time:** PROTOTYPE SCAFFOLD READY — OWNER PROBE PENDING  
**Historical decision at archive time:** NOT DECIDED. This is superseded by the explicit owner direction dated 2026-12-08 selecting Tauri 2 + WebView2 as the target host. Runtime acceptance is still required.

## 1. Reference environment

| Item | Known value |
|---|---|
| CPU | Intel Core i5-12100F |
| GPU | AMD Radeon RX 6600 XT, 8 GB |
| RAM | 32 GB DDR5 |
| OS | Windows version/build not yet supplied |
| Current desktop host | PySide6 |
| Existing DWM support | kira/winfx.py; system backdrops require Windows 11 build 22621+ |

## 2. Prototype delivered

The isolated ui-spike workspace contains:
- React 19.3.0 + Vite 8.4.1.
- Glisse 1.0.1 Glass/Button/Switch primitives wrapped by a spike-only GlassSurface adapter.
- Eight visible glass surfaces, Kira violet/cyan palette, glow toggle, flat/frost/refraction tier selector.
- Persian RTL and English LTR toggle.
- Local streaming-text fixture and elapsed-time display.
- PySide6 QWebEngineView host harness.
- Tauri 2.13.0 / WebView2 host scaffold.
- Offline-only CSP and no production runtime dependency changes.

The prototype is intentionally disconnected from Kira Core and KiraBridge. It is not a production UI implementation.

## 3. Dependency and licensing record

| Direct dependency | Pinned version | License | Purpose |
|---|---:|---|---|
| react | 19.3.0 | MIT | UI runtime |
| react-dom | 19.3.0 | MIT | DOM renderer |
| vite | 8.4.1 | MIT | Dev server/bundler |
| @vitejs/plugin-react | 6.3.1 | MIT | React transform |
| glisse | 1.0.1 | MIT | Liquid-glass primitives |
| @tauri-apps/cli | 2.13.0 | Apache-2.0 OR MIT | Tauri CLI |
| tauri | 2.13.0 | Apache-2.0 OR MIT | WebView2 host |
| tauri-build | 2.8.0 | Apache-2.0 OR MIT | Tauri build integration |

All are isolated under ui-spike; no dependency was added to requirements.txt or production startup. Direct versions are pinned. package-lock.json and Cargo.lock are intentionally not fabricated: generate them from the package registries during the owner-run install and commit the resolved lockfiles before considering the spike reproducible.

## 4. Evidence and technical constraints

- Glisse documents that a backdrop must be marked with data-glisse-backdrop; its image/video backdrops must be same-origin or CORS-enabled. The prototype marks its local scene backdrop. A refraction-tier label is not evidence that refraction is active.
- Glisse documents Chromium's live-page refraction path and a fallback to frost/rim where that path is unavailable. Each host must be inspected separately.
- PySide6 currently declares a broad supported range (>=6.7,<7) in requirements.txt. The actual installed Qt/Chromium build and availability of QtWebEngineWidgets on the owner's machine are not yet verified.
- QWebEngineView is the Qt WebEngine widget; QWebChannel is the Qt transport exposed to the page. The Qt harness includes an isolated fixed-payload QWebChannel echo bridge and a 500-sample median/P95 benchmark; it is not connected to Kira Core.
- Tauri 2 on Windows uses the system WebView2 runtime. Its scaffold is separate from the PySide6 host; the same built frontend is intended to be loaded in both.
- DWM Mica/Acrylic support is already guarded by kira/winfx.py and Windows build 22621+. The Qt host exposes an off/Mica/Acrylic selector. The Tauri scaffold does not yet implement a custom DWM backdrop integration; record its native default window behavior separately. The owner must verify the actual OS build and visual result.

## 5. Owner-run commands

From repository root:

```powershell
cd ui-spike
npm install
npm run build
python qt_host.py
```

For the Tauri/WebView2 host:

```powershell
npm run tauri dev
```

The Qt host requires PySide6.QtWebEngineWidgets in the active environment. Tauri requires Rust stable, MSVC C++ build tools and WebView2. Do not run these commands against the production application; this is a standalone spike.

## 6. Required measurements — not yet performed

| Probe | QtWebEngine | Tauri/WebView2 |
|---|---|---|
| Live refraction visible over marked backdrop (not frost-only) | OWNER PENDING | OWNER PENDING |
| Persian RTL shaping and mixed-direction text | OWNER PENDING | OWNER PENDING |
| English LTR layout | OWNER PENDING | OWNER PENDING |
| Continuous typing and scroll smoothness | OWNER PENDING | OWNER PENDING |
| Streaming demo at 50 updates/sec; dropped frames/input lag | OWNER PENDING | OWNER PENDING |
| Idle / scroll / streaming working set | OWNER PENDING | OWNER PENDING |
| GPU engine utilization and sampling interval | OWNER PENDING | OWNER PENDING |
| Mica/Acrylic and window-frame behavior | OWNER PENDING | Native default only; OWNER PENDING |
| Black/white artifacts, flicker, hit testing | OWNER PENDING | OWNER PENDING |
| QWebChannel median/P95 over >=500 fixed-payload round trips | PROBE IMPLEMENTED; OWNER RUN PENDING | N/A |

Record Windows build, Qt version, WebView2 runtime version, Node version, GPU driver, measurement tool and sampling interval with the results. The Qt harness exposes a fixed-payload echo bridge and a 500-sample UI benchmark button; run it in the Qt host and record the displayed median/P95 values. Do not estimate latency from unrelated timings.

## 7. Decision thresholds

No numeric performance target is declared achieved. The owner should reject a host if:
- refraction is not active and only blur/frost is visible;
- Persian mixed-direction text is clipped, reordered incorrectly or unreadable;
- typing/scrolling has visible stutter under the stated workload;
- memory/GPU use is materially worse than the legacy Qt baseline;
- window composition causes flicker, artifacts or unreliable hit testing.

If neither host passes, retain the documented Qt Widgets + CPU-baked glass Plan B. If one host passes, record the measured reason for selecting it and keep the other as an optional future shell only if its maintenance cost is justified.

## 8. Current conclusion

**No-go / go decision is pending owner evidence.** The source scaffold is ready for the owner-run probe, but Task G0 remains open. UI Task 2 must remain blocked until the host decision and measurements are recorded.


---

# Source: `docs/UI_VISUAL_SPEC.md`

# Kira Chat & Dashboard — Visual Specification (Source-Derived)

**Snapshot:** 2026-12-02, branch new-main  
**Status:** Source-derived specification only. No target-machine render or pixel comparison was performed.  
**Rule:** This document records current code values. It does not declare that every visual state has been approved or rendered.

## 1. Skin activation and ownership

The chat surface is built in VoiceSettingsController.build_chat_tab(). On appearance application, kira/ui/appearance_runtime.py applies the global stylesheet and current character theme, then calls:
1. apply_chat_shell(context) — three-column dashboard layout, navigation, portrait/action/mood areas and responsive behavior.
2. apply_dashboard_chat(context) — message bubbles, Today chip, chat header icons, composer pill, typing box and portrait refinements.

This order matters: dashboard_chat expects the shell's widgets to exist. Both modules move and restyle existing widgets; they must not recreate widgets or discard their signal connections. SessionController.apply_chat_theme() can replace the page stylesheet after a character switch, so the dashboard wrappers and character style must remain compatible with that reapplication.

Files of record:
- kira/theme.py — base app stylesheet, per-character palette and chat page stylesheet.
- kira/ui/chat_shell.py — dashboard columns, sidebar/navigation, greeting/stat/mood/right rail, compact/reflow rules.
- kira/ui/dashboard_chat.py — bubble painter, composer pill, Today chip, typing box, header icons and portrait.
- kira/ui/dash_theme.py — runtime hue remapping for inline CSS/SVG icons.
- kira/ui/appearance_runtime.py — ordering and native window effect application.
- kira/ui_icons.py — SVG icon rendering and character face conversion.
- docs/DASHBOARD_UI_HANDOFF.md — reference comparison history and known not-yet-rendered differences.

## 2. Base application design tokens

The application is dark-first in the inspected QSS. No approved light palette or light-mode screenshot was supplied.

| Token | Current source value | Usage |
|---|---|---|
| Base background | #0A0A1C | Main application/window default |
| Main text | #EAF2FF | Labels, inputs and chat text |
| Title accent | #A6F7FF | Primary title/cyan emphasis |
| Hint | #A9B4D2 | Secondary/help text |
| Status | #8E9BC4 | Status and metadata |
| Section title | #C8B8FF | Section labels |
| Primary violet | #8C63FF | Active/primary controls |
| Cyan accent | #35D9F2 | Secondary/focus accents |
| Stop/magenta | #A83261 | Stop/destructive-accent button |
| Popup/tooltip surface | #120F26 | Popup and tooltip backgrounds |
| Base font stack | Vazirmatn, Segoe UI, Tahoma | Base stylesheet, 10 pt |

General QSS uses opaque popup surfaces for legibility (GLASS_OPAQUE) and supports GLASS_TINTS. build_style(effect, appearance) applies background color, brightness and transparency, with a glow/border-alpha calculation. These are actual QSS implementation defaults, not a separate design-token package yet.

## 3. Chat shell base skin

The initial shell stylesheet in chat_shell.py uses:
- Page gradient: #09050f → #140a2b (diagonal).
- Brand: #c4a6ff, 26 px, weight 800, letter spacing 2 px; subtitle #c9b8f5, 12 px.
- Navigation: transparent, #cbbcff, 14 px, radius 12 px, padding 10×14 px; hover #1a1038; checked horizontal gradient #4b2bb8 → #6d3fe0.
- Sidebar cards (profile/playlist/quote/stat/actions): rgba(18,10,38,178), border rgba(91,63,150,150), radius 16 px.
- Avatar card: rgba(15,8,36,168), border rgba(91,63,150,150), radius 20 px.
- Chat card: rgba(18,10,38,92), border rgba(91,63,150,135), radius 20 px.
- Text hierarchy: greeting 24 px / weight 600, character name 15 px / weight 600, section labels 12 px, secondary labels 11–13 px.
- Character tabs: radius 12 px, padding 6×10 px, minimum height 40 px; active tab is a darker violet surface with border.
- Conversation rows: radius 10 px; active background #1a1038; metadata #9a86c9.
- Round icon control: 38×38 px, radius 19 px.
- Add/action buttons: generally radius 12 px, 6–8 px internal padding.
- Chat shell left column uses nominal LEFT_WIDTH = 250 px plus a 5 px holder allowance. The conversation list itself is a child in this fixed-width rail.
- Avatar/right card width is remeasured on resize and clamps to 185–250 px (23% of available width). The existing hand-off records that the portrait is hidden below 640 px.
- _compact_for_size() reduces navigation heights at short/tiny sizes; resize_chat_shell() also adjusts left and history widths. The exact final geometry depends on current page width and is not a fixed 1536 px canvas.

## 4. Dashboard chat components

dashboard_chat.py supplies an additional visual layer:

| Element | Source token/value |
|---|---|
| User bubble | #1f1445 |
| Assistant bubble | #171034 |
| Bubble border | #2b1b57 |
| Bubble radius | 16 px |
| Text | #f1ecff |
| Metadata | #8f7bc0 |
| Tick accent | #8b5cf6, character-overridable |
| Avatar size | 52 px |
| Bubble table cell padding | user 11 px, assistant 12 px |
| Bubble outer margins | 7 px vertical |
| Bubble painter padding | x 16 px, top 14 px, bottom 10 px |
| Left/right reference column ratio | 0.166 / 0.257 (approximately 255 / 395 px at 1536 px reference width) |
| Composer surface | rgba(18,10,38,190), border #6d4bc2, radius 26 px, minimum height 62 px |
| Sparkle/tool tray button | 40×40 px, radius 22 px |
| Send button | 44×44 px, radius 22 px |
| Today chip | #150c2e, border #2a1a52, radius 12 px, padding 4×16 px |
| Typing card | #120a26, border #2a1a52, radius 14 px |
| Header icons | transparent surface, #cbbcff default, 16 px glyph size |

Bubble shapes are painted behind transparent QTextDocument tables; the painter uses the real text-block geometry and the table padding to distinguish user and assistant rows. Time/ticks/action icons share the bubble footer row. Restored history without a real timestamp must not be assigned a fabricated one.

Composer layout is the single pill/tray model: the left sparkle/Eye button opens the legacy toolbar tray; input, emoji, attachment, stop and send controls remain present. The old toolbar functions must not be dropped when re-skinning.

## 5. Character palettes and tinting

The base character palettes are defined in theme.py:

| Character | Main | Secondary | Deep RGB | Bubble | Name |
|---|---|---|---|---|---|
| Kira | #9C7BFF | #35D9F2 | (10, 10, 28) | #252052 | #D9D0FF |
| Ren | #FF5964 | #35D9F2 | (30, 8, 18) | #351824 | #FFB0B7 |
| Mika | #FF4D91 | #58D9FF | (36, 8, 30) | #3C1730 | #FFB3D0 |

A custom character profile can override its main theme color through theme_color. The code derives deep/bubble/name values from that custom color; invalid values fall back to the base palette.

The dashboard overlay adds a second hue transform:
- Ren dashboard hue: main 354°, secondary 146°, tick color #35d07f.
- Mika dashboard hue: main 326°, secondary 312°, tick color #ff8acb.
- Kira uses the original violet/cyan values.

dash_theme.tone()/css() recolor hex and rgb()/rgba() literals only in the defined hue ranges, preserving low-saturation greys/whites. Icons remember their original icon spec and are repainted on retheme. Avoid introducing a raw accent color into a dashboard stylesheet unless it is intentionally outside these palette transforms.

## 6. Appearance effect, translucency and glow

The appearance map is:
- Background color: user-selected hex color; default #0A0A1C.
- Brightness: clamped to 40–150%.
- Transparency: clamped to 0–100; default 28 in the character style calculation.
- Glow: clamped to 0–100; default 58 in the character style calculation (the session glow path has its own fallback value when the setting is absent).
- Window effect: off, mica or acrylic.

appearance_tint() blends the deep character surface with a custom background color by 35% only when the background differs from the default, then applies brightness. character_style() computes card alpha from transparency, clamped to 0.34–0.94; Mica caps alpha at 0.62 and Acrylic at 0.46. It paints the main chat page as one flat character-colored surface; avatar/history/chat/composer cards are transparent within it.

SessionController.apply_chat_theme() uses the character's main color for glow. The blur radius is 14 + (glow × 0.38), and glow alpha is approximately 54 + (glow × 0.92). appearance_runtime also updates global button/icon/neon effects and applies the platform window effect. These operations are runtime/Qt-owned and should remain outside the pure palette data.

## 7. Layout, spacing, direction and typography

| Concern | Current source behavior |
|---|---|
| Window minimum | 360×320 px via window_fluid_guard |
| Fluid layout default | margins 12,10,12,12 px; spacing 10 px; SetMinAndMaxSize |
| Chat outer layout | zero margins; 8 px spacing |
| Conversation sidebar | nominal fixed width 154 px before dashboard repositioning |
| Dashboard left rail | nominal 250 px + 5 px holder |
| Avatar/right card | clamped 185–250 px; hidden below 640 px per hand-off |
| General direction | Persian/English page direction is localized; selected dashboard controls are deliberately LTR and labels align via %ALIGN% |
| Font | Base QSS 10 pt; dashboard uses explicit 11–28 px sizes as recorded above |
| Page scrolling | Responsive QScrollArea with horizontal/vertical scrollbars as needed; page widgets expand without fixed minimum widths where possible |

The code contains both fixed nominal sizes and resize-derived dimensions. A replacement must preserve the breakpoints, scroll behavior and the measured available-page width; scaling every element from full window width would be incorrect because global navigation also occupies width.

## 8. Icons and artwork

- Icon renderer: kira/ui_icons.py make_icon(); SVG assets live under assets/icons and are recolored for normal/hover/checked/disabled states.
- The current set includes chat/navigation, phone, mic/speaker, send/stop, attachment/image, settings/sliders, monitor/eye, mood/emotion and utility icons.
- Character face/emotion SVGs are converted by the icon helper into the cat-face presentation used in the Mood card.
- Dashboard uses dash_theme.set_icon()/set_pixmap() to preserve source icon specs for character retheme.
- Artwork assets are not UI screenshots:
  - assets/characters/{kira,ren,mika}_chat_background.jpg
  - assets/dashboard/{kira,ren,mika}_portrait.jpg/png as present in the repository.
- Kira's current right-side portrait uses assets/dashboard/kira_portrait.jpg. Per-character portrait PNGs can be used when present; otherwise the animated avatar remains according to the shell/portrait logic.

## 9. Responsive and interaction states requiring visual parity

The target review must cover:
- Full shell at wide desktop: all three columns, Quick People, conversations, centre history/composer, right portrait/mood/quote.
- Medium window: conversation/history widths clamp; cards do not clip; controls remain reachable.
- Narrow width: right portrait hidden at the documented breakpoint, compact nav heights, scrollable page and no horizontal clipping.
- Busy/streaming: typing box, stop state, stream text and progress.
- Empty/history-loaded chat: greeting, Today chip behavior, history bubbles without fabricated timestamps.
- Character switching: Kira/Ren/Mika palette, portrait, background, icon retheme, conversation list and mood state.
- Journal mode: chat card hidden, NewsFeedPanel shown in centre, character-specific content; switch back restores chat.
- Voice state: live Call toggle mirrors Voice page; Voice action mirrors speaker toggle; no duplicate event/control state.
- Hover/pressed/disabled/checked states for nav, composer, message actions, icons and settings controls.
- RTL Persian and LTR English, especially mixed Latin filenames/model IDs and composer alignment.
- Acrylic/Mica/off on supported and unsupported Windows systems.

## 10. Existing visual hand-off findings

docs/DASHBOARD_UI_HANDOFF.md records the existing reference-matching work and the following unresolved or not independently verified points:
- The target font is described as a rounded geometric sans (Poppins/Nunito-like); the current application uses the system font stack. A licensed/OFL font asset and owner approval are absent.
- Some reference cards were described as translucent glass over the background, while current dashboard surfaces have mixed opacity. Exact match is not established.
- Quick People character badges still have emoji/text badges in parts of the design hand-off; icon replacement must be visually checked against current code.
- Bubble corners and typing box have not been independently confirmed in a current target-machine render.
- The old hand-off says no pixel-by-pixel comparison was completed. Its offscreen Qt pass is historical and not a substitute for the owner's current Windows/DPI run.
- Dashboard reference size (1536×1024) is described in the hand-off; a screenshot comparison at that size and narrow widths remains outstanding.

This document does not resolve those differences. They require rendered screenshots and owner visual approval.

## 11. Required screenshot/approval set

**Status: UNKNOWN / NOT SUPPLIED.** The current repository tree contains portrait and chat-background artwork, but no owner-provided UI screenshot set. These are not interchangeable with screenshots of the rendered application.

Please attach the following before a pixel-parity task is accepted:

| Target | Theme | Language | Width class | Required evidence |
|---|---|---|---|---|
| Chat + shell | Dark | Persian | Wide | Full window, chat history, composer, all three columns |
| Chat + shell | Dark | English | Wide | Same layout with English labels |
| Chat + shell | Dark | Persian | Narrow | Compact/nav/scroll behavior |
| Chat + shell | Dark | English | Narrow | Compact/nav/scroll behavior |
| Settings pages | Dark | Persian | Wide | At least Voice, AI, Appearance and General |
| Settings pages | Dark | English | Wide | Same settings pages |
| Settings pages | Dark | Persian | Narrow | Labels, controls and scrolling |
| Settings pages | Dark | English | Narrow | Labels, controls and scrolling |
| Chat + shell | Light | Persian/English | Wide/narrow | Only if a supported light theme is intended; current source evidence for an approved light palette is absent |

For each capture include the app version/commit, Windows version, display scale/DPI, physical resolution and whether Acrylic/Mica is enabled. Include the reference image used for comparison and distinguish reference from actual-app screenshots.

## 12. Acceptance gate

Source inventory is complete, but visual acceptance is not. Do not mark the UI redesign pixel-matched until:
1. Owner supplies the screenshot set and confirms which reference is authoritative.
2. Target Windows renders are captured at wide and narrow widths, fa and en, with theme/effect metadata.
3. Chat/history/typing/composer/Journal/Voice/settings states are checked against the screenshots.
4. Any font/license and light-theme decision is explicit.
5. The relevant owner-run Qt/UI tests and runtime checks pass.


---

# Source: `docs/DASHBOARD_UI_HANDOFF.md`

# Dashboard UI hand-off (Claude 1 -> Claude 2)

Reference: the "Kira's Neon Companion Dashboard" image. Goal: the main chat page looks exactly like it. The user will hand over
Kira's picture when the work is finished (see "Portrait pictures"). Test and bug-fix pass comes at the very end; nothing below
has been run yet (the repository is private to Claude 1's tools, so only code was written).

## Files

| File | What it owns |
|---|---|
| `kira/ui/chat_shell.py` | The three columns. Left: brand, navigation, profile card, Quick People (the character tabs, vertical), conversations. Centre: greeting, three stat cards, chat card. Right: Call/Voice/Surprise row, playlist card, quote card (appended to the avatar card). |
| `kira/ui/dashboard_chat.py` | Message bubbles (avatar + time + double tick), the "Today" chip, header icons, composer pill, portrait card. |
| `kira/ui/appearance_runtime.py` | Calls `apply_chat_shell` then `apply_dashboard_chat` at the end of `apply_appearance` (each is idempotent, once per chat page). |
| `tests/test_chat_shell.py`, `tests/test_dashboard_chat.py` | Offscreen Qt tests for both modules. |

## How the skin works (read before changing it)

* Existing widgets are **moved**, never recreated. `build_chat_tab()` is untouched.
* `SessionController.apply_chat_theme()` replaces the page stylesheet on every character switch, `refresh_conversation_list()` rebuilds
  the rows, `refresh_tab_buttons()` resets button text, `add_chat()` / `message_html` build the bubbles. The skin **wraps these on the
  controller instance** (class untouched) so it survives them. Do not call the class methods directly.
* `resizeEvent()` of the session controller still sets the avatar card width (200-300) and hides it below 640 px.
* `main_window_session.message_html` is replaced at runtime by the bubble renderer (system/error messages keep the old look). Messages
  painted from history carry no time, because their real time is unknown (`_suppress_conversation_refresh` is set while history is painted).

## Real vs display-only

Real: Chat/Settings navigation, Quick People (switches character), conversations, Kira's Mood card (mood service), greeting by time of
day, composer (send, attach, stop), every old toolbar control (moved into the tray that the ✦ button opens).
Display-only ("Coming soon" in the status line): Home, Voice Call, Memories, Gallery, Journal, the three header round icons, Our Bond
(Level 12, 72 %), Today's Vibe, Call/Voice/Surprise, playlist, quote, profile heart, the search and sliders icons in the chat header,
the emoji button.

## Portrait pictures

Put one picture per character at `assets/dashboard/<character id>_portrait.png` (for example `kira_portrait.png`, `ren_portrait.png`,
`mika_portrait.png`). A character with a picture shows the portrait card (name over the lower edge); one without keeps the animated
avatar. Kira's own picture is `assets/dashboard/kira_portrait.jpg` (chat_shell); see the 4th pass below.

## Not done yet (updated 2026-11-27 Claude 2, after rendering the real window offscreen)

* Steps 1-4 of the user's order (rounded bubbles, typing box, news panel hidden, column proportions) were written by Claude 1 in 7c72d69; Claude 2 rendered them (tests/window_factory needs `vision_runtime_provider` + `desktop_context_application_service` stubs) and fixed: nav buttons were 66 px (QSS min-height + padding add up; now fixed 46), duplicate "Today" chip removed (header chip only), bubbles shrink to their text, profile quote wraps, left column fits 1024 px.
* Done (Claude 2, 2nd pass): left column no longer clipped (conversation sidebar ignores its min width, no scrollbar), Quick People rows show picture 48 px + badge (Ren flame, Mika flower, Kira star) + "Online".
* Still different: the extra header button is the real "Show character on desktop" action (kept); the OS-style top bar with the hamburger above the page; Kira's picture (waiting for the user, `assets/dashboard/kira_portrait.png`); bubble corners / typing box not seen in a render yet (no messages in the offscreen window).

* Done (Claude 2, 3rd pass, display only): red dot on the bell, playlist waveform, rain-cloud icon in Today's Vibe, "Kira ✦ / Always here for you" caption above Call/Voice/Surprise.

* Done (Claude 2, 4th pass): Kira's picture `assets/dashboard/kira_portrait.jpg` is the chat portrait (right card, name painted over it) and her round avatar in profile / Quick People / chat bubbles; other characters keep their own avatar (`_sync_portrait`). Hamburger bar is hidden on the chat page only (still shown on other pages); a pinned "Settings" button at the bottom of the left column opens the same `views.nav_menu`. The "Kira's Mood" wave is live (`_Sparkline`, `wave_shape`): anger/excitement = tall waves, worry/shyness = small and dense waves, calm/sad = slow gentle wave; it follows `mood_service.current()` emotion + intensity (no real audio analysis yet; hook a voice-level feed into `set_mood` if wanted).

* Done (Claude 2, 5th pass): Kira's chat background `assets/characters/kira_chat_background.jpg` is wired through `CHARACTERS["kira"]["chat_background"]` (same mechanism as Mika). Note: `test_theme_applies_background_only_when_a_path_is_supplied` already failed before this (appearance_tint gets a non-numeric brightness in the test's appearance dict); not touched.

* Done (Claude 2, 6th pass): sidebar/header icons are all neon SVGs of one size (new Lucide files home/heart/image/book/music/bell/phone/gift/regenerate in assets/icons); nav buttons follow the UI direction so the icon sits before the text (right of the text in Persian). Message actions have no frames; Kira's replies have copy / regenerate / speak (regenerate re-submits the last user message via `__last_user` in `_chat_action_texts`), the user's own messages keep copy / edit. Chat document margin 16 and user bubbles wrapped in a full-width table so rounded corners are not clipped. Not yet seen: the "is typing" box (needs a busy session).

* Done (Claude 2, 7th pass): bubbles are painted around the real text blocks (`_content_rect`, pad 14x9) so text sits inside; bottom-left Settings button removed (the nav Settings item is the main one; the hamburger bar still appears on the other pages); mood emoji + energy bolt moved into the Kira's Mood card without frames; "Your desktop assistant" tagline hidden; the characters' news feed panel (`views.news_feed_panel`) now lives in the Journal page: Journal swaps the chat card for the panel, any other nav item swaps back. The panel's own look is still the compact one (text small) - restyle it for the wide page if wanted.

* Done (Claude 2, 8th pass): bubble = text-block top/height + the table's real width (block rects are line-box wide, so they cannot give the width); more top padding; time on the left and the action icons on the right in ONE table row (`bubble_html` pulls the icon cells out of `chat_actions_html`); the Kira/Online profile card is no longer in the left column - the conversation list (New chat + Conversations) sits right under the nav, Quick People below it.

* Done (Claude 2, 9th pass): New chat button hidden; lightning-bolt energy widget hidden; Kira's mood face (all `emotion_*` SVGs, converted to a cat head with ears at load time in `ui_icons._cat_face`) now stands before the "Kira's Mood" title, static emoji removed; composer's left square button shows the neon Eye icon (it still opens the tools tray); send button has a neon plane icon and a light-violet border (a QGraphicsDropShadowEffect was tried and crashes because appearance_runtime replaces graphics effects).

* Done (Claude 1, 10th pass, after reading Claude 2's passes 1-9 and the current files; nothing was run): no emoji or text glyph is used as an icon any more except the Quick People character badges. New neon SVGs in `assets/icons`: `star`, `cloud_rain`, `play`, `chevron_right`, `sliders`, `waveform`, `sparkle`, `cat` (same ISC/Lucide style, `currentColor`, rendered by `ui_icons.make_icon`). `chat_shell`: brand = cat logo + KIRA + sparkle; stat cards use `_icon_label` (heart, star, chevron arrows, rain cloud); Call/Voice/Surprise buttons carry phone/waveform/gift icons; the playlist button carries the play icon; greeting and quote hearts are neon heart icons (`_icon_label`). `dashboard_chat`: chat header search + sliders are neon icons. Conflict fixed: `dashboard_chat._sync_portrait` used to call `avatar.setVisible(True)` whenever the PNG portrait was missing, which re-showed the animated avatar next to Kira's JPG portrait on every theme apply; it now leaves the avatar alone when `avatar_card.kira_portrait` exists. The background image the user sent Claude 1 is the same picture as `kira_chat_background.jpg` (already wired, nothing to add).

## Still different from the reference (checked by reading the code; not rendered)

* Font: the reference uses a rounded geometric sans (Poppins/Nunito look); the app uses the system font. Needs a font file in `assets/` + `QFontDatabase.addApplicationFont` (the user must supply a licensed/OFL font file).
* Cards are opaque (`#120a26`); in the reference they are translucent glass over the background picture (try `rgba(18,10,38,0.7)`; check it against `chat_background` painting).
* Quick People badges are emoji (🔥 🌸 ✦); the reference has a blue flame and a pink flower drawn as icons.
* Nothing has been compared pixel by pixel (sizes, paddings, font sizes): render the real window offscreen at 1536x1024 and compare with the image.
* The "is typing" box and the bubble corners have still not been seen in a render.
* Press/hover animations and the glow around the active nav item are not in the reference-level detail yet.

## Test checklist for the final pass

Run `run_tests.bat`. Likely failures: tests that assert the old layout (avatar width, tab row position, composer button order), the
old bubble HTML (the replaced `message_html` persists in the process once the skin is applied), the old brand text "KIRA ✦" (now an icon
row with the label "KIRA"), and nav button texts.


---

# Source: `docs/CHAT_UI_HANDOFF.md`

# Chat UI redesign: shared hand-off (Claude 1 + Claude 2)

Goal: the chat page matches the reference image exactly (everything except the Kira artwork).
Rule: whoever hits a limit stops; the other continues from the log below. Update this file after every step.
All work goes directly on `new-main` (no feature branches). Pull before every commit; commit small and often to avoid clashes.

## Split
- Claude 1: left sidebar (logo, character rows with Online dot, New Chat, Settings/Tools/Memory/About, Exit) in kira/ui/chat_shell.py.
- Claude 2: top Latest News card row, chat bubbles (avatar, name label, time), composer row (emoji, attach, mic, input, send), right Mood/Energy panel. New files only; no edits to chat_shell.py.

## Log
- 2026-11-27 Claude 2: this file created. Waiting for the reference image to be re-sent; nothing implemented yet.
