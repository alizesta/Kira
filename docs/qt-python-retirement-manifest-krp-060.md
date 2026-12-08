# Qt/Python Retirement Manifest — KRP-060

**Date:** 2026-12-08
**Branch:** `new-main`
**Source snapshot used:** `14a304c524d3c93e522fc0c38df1160b33949da3` (tracker-only update after source baseline capture)
**Evidence:** Git tree paths, selected source-file inspection, dependency manifests, launch/update scripts and the KRP-001/KRP-002 inventories.
**Status:** Source manifest established. Static file/path coverage is recorded below; complete executable import reachability and Windows packaging verification remain owner-only gates.

## 1. Retirement rules

Qt/PySide6/QWebEngine/QWebChannel/QML and the Python application runtime are not part of the target product. Tauri 2 + WebView2 is the only desktop host; React/TypeScript is the only UI; Rust owns application/domain/runtime policy. This manifest is an inventory and sequencing control, not authorization to delete legacy files immediately.

For each feature slice: identify its exact callers, state, data, workers, device/process owners and tests; implement the Rust/Tauri/React replacement; prove success/failure/cancellation and character isolation; switch production callers; then delete the replaced Qt/Python implementation, obsolete wiring, Qt-only tests and unused dependencies in the same task/commit. Never delete domain tests merely because they run under a Qt offscreen environment.

## 2. Current host and launch path

| Layer | Tracked source | Retirement destination |
|---|---|---|
| User launch | `start_kira.vbs`, `start_kira.bat` | Tauri executable/installer entry point |
| Startup guard | `scripts/startup_guard.ps1`, `kira/startup_health.py` | Rust lifecycle readiness + Supervisor/update health handshake |
| Install/dependency setup | `install.bat`, `install_deps.py`, `scripts/generate_dependency_locks.py`, `requirements*.txt`, `constraints*.txt` | Tauri installer and signed native dependency/package management; no shipped Python/venv |
| Python entry point | `kira/main.py` | Tauri host calls the one Rust composition root |
| Composition root | `kira/ui/bootstrap.py` | Rust Runtime composition root; UI is attached only after recovery/readiness |
| Native desktop host | `kira/ui/main_window.py`, `main_window_composition.py`, `custom_window_frame.py` | Tauri window, tray, OS dialogs, clipboard, notifications, shortcuts, DPI and multi-window adapters |
| Update/rollback | `update_kira.bat`, `rollback.bat`, `scripts/rollback_update.ps1`, `scripts/startup_guard.ps1` | Verified Tauri release update/rollback; rollback to prior Tauri release, never Qt |

The currently observed production chain is VBS/BAT → PowerShell startup guard → Python `kira.main` → `kira.ui.bootstrap` → QApplication/MainWindow. The optional React WebShell is hosted inside Qt WebEngine and still crosses the Python QWebChannel bridge. The Tauri scaffold under `ui-spike/src-tauri` is not yet the production host.

## 3. Qt/PySide6 source manifest

### 3.1 Qt host, composition, widgets and pages

The tracked tree contains **84 Python files under `kira/ui/`**. Every file below is in the host/UI migration inventory; not every file is necessarily Qt-only (some are pure presentation adapters or business-facing facades and must be classified by call-site before deletion).

```text
kira/ui/__init__.py
kira/ui/appearance_runtime.py
kira/ui/application_adapters.py
kira/ui/bootstrap.py
kira/ui/chat_shell.py
kira/ui/companion_session.py
kira/ui/components/__init__.py
kira/ui/components/api_panel.py
kira/ui/components/chat_composer.py
kira/ui/components/chat_header.py
kira/ui/components/code_chat_host.py
kira/ui/components/composer_owner.py
kira/ui/components/fit_height.py
kira/ui/components/kode_activity.py
kira/ui/components/mcp_registry_panel.py
kira/ui/components/model_combo.py
kira/ui/components/models_panel.py
kira/ui/components/ollama_provider_panel.py
kira/ui/components/route_editor.py
kira/ui/components/switch_checkbox.py
kira/ui/console_log.py
kira/ui/controllers/__init__.py
kira/ui/controllers/chat_attachments.py
kira/ui/custom_window_frame.py
kira/ui/dash_theme.py
kira/ui/dashboard_chat.py
kira/ui/dialogs/__init__.py
kira/ui/dialogs/memory.py
kira/ui/dialogs/model_picker.py
kira/ui/feature_controller_registry.py
kira/ui/lazy_game_mode_monitor.py
kira/ui/lazy_speaker.py
kira/ui/main_window.py
kira/ui/main_window_attachments.py
kira/ui/main_window_attachments_vision.py
kira/ui/main_window_attachments_vision_support.py
kira/ui/main_window_character_settings.py
kira/ui/main_window_character_settings_support.py
kira/ui/main_window_chat.py
kira/ui/main_window_chat_support.py
kira/ui/main_window_composition.py
kira/ui/main_window_fluid_entry.py
kira/ui/main_window_fluid_runner.py
kira/ui/main_window_game_audio.py
kira/ui/main_window_lifecycle.py
kira/ui/main_window_lifecycle_support.py
kira/ui/main_window_provider_settings.py
kira/ui/main_window_provider_settings_support.py
kira/ui/main_window_root_support.py
kira/ui/main_window_runtime.py
kira/ui/main_window_runtime_support.py
kira/ui/main_window_runtime_voice.py
kira/ui/main_window_session.py
kira/ui/main_window_session_support.py
kira/ui/main_window_support.py
kira/ui/main_window_voice_settings.py
kira/ui/main_window_voice_settings_support.py
kira/ui/motion_manager.py
kira/ui/page_registry.py
kira/ui/pages/__init__.py
kira/ui/pages/_all_pages_fluid_finalizers.py
kira/ui/pages/_pages_finalizer_entry.py
kira/ui/pages/_responsive_page_helper.py
kira/ui/pages/appearance_page.py
kira/ui/pages/assistant_page.py
kira/ui/pages/audio_card_simplify.py
kira/ui/pages/characters_page.py
kira/ui/pages/eye_vision_page.py
kira/ui/pages/help_page.py
kira/ui/pages/news_feed_panel.py
kira/ui/pages/preferences_page.py
kira/ui/pages/skills_page.py
kira/ui/pages/voice_page.py
kira/ui/perception_worker_controller.py
kira/ui/proactive_cards.py
kira/ui/responsive_layout.py
kira/ui/shortcuts.py
kira/ui/surprises.py
kira/ui/vision_frame_codec.py
kira/ui/web_shell.py
kira/ui/window_feature_controller.py
kira/ui/window_fluid_guard.py
kira/ui/window_presentation_context.py
kira/ui/workers.py
```

Specific Qt symbols confirmed in source:
- `kira/ui/bootstrap.py`: QApplication, QSplashScreen, QTimer, Qt GUI/font/icon and startup/quit hooks.
- `kira/ui/main_window.py`: QMainWindow, QCursor, QTimer, Qt signals and closeEvent.
- `kira/ui/main_window_composition.py`: QApplication, QWidget, QTimer, Qt layouts/attributes, tabs, tray/window composition and timers.
- `kira/ui/web_shell.py`: QObject, QUrl, QWebChannel, QWebEnginePage, QWebEngineSettings, QWebEngineView, Qt signals/slots and shortcuts.
- `kira/ui/workers.py`: QThread subclasses and Qt signals for stream, attachment, search, task, benchmark, provider test, vision and Ollama work.
- `kira/ui/perception_worker_controller.py`: QObject/Slot and Qt worker ownership.
- `kira/ui/custom_window_frame.py`: Qt event filters, QApplication, QFrame, labels/buttons and native resize edges.

### 3.1.1 Additional Qt surfaces outside kira/ui

The tree also contains a separate owner-run spike host and shared legacy presentation assets outside the 84-file kira/ui set:

| Path | Confirmed role |
|---|---|
| `ui-spike/qt_host.py` | Standalone PySide6 + QtWebEngine/QWebChannel spike window using FakeCore; development/reference host, not the target production Tauri host |
| `kira/theme.py` | Qt stylesheet/QSS selectors for QMainWindow, QWidget, QDialog, QMessageBox, QFileDialog and legacy widgets |
| `kira/ui/shortcuts.py` | QShortcut/QKeySequence bindings; migrate to Tauri/global-shortcut capability plus React focus/navigation |
| `kira/ui/appearance_runtime.py` | Qt QApplication/QWidget effects and appearance application; split React visual tokens from Tauri native window effects |
| `kira/ui/lazy_speaker.py`, `kira/ui/lazy_game_mode_monitor.py` | QObject/Signal adapters around speaker and game-monitor ports; retain domain ports, replace Qt signal transport |
| `kira/ui_bridge/vision_adapter.py` | Optional PySide6 Qt enum use in the legacy Vision bridge adapter |
| `kira/ui_bridge/events.py` | Generic signal connect/disconnect adapter that explicitly supports Qt-style signals; remove Qt coupling when bridge event ownership migrates |

The Qt-host spike is currently a separate executable development path. It must not be mistaken for an alternative production UI or retained after the canonical Tauri host is accepted.

### 3.2 Transitional bridge and WebShell

| Path | Responsibility to replace |
|---|---|
| `kira/ui/web_shell.py` | Qt WebEngine host, page lifecycle, shortcut/focus wiring and QWebChannel registration |
| `kira/ui_bridge/runtime.py` | Builds the bridge dispatcher/event hub from the Python presentation graph |
| `kira/ui_bridge/transports.py` | In-process QWebChannel QObject transport and optional Qt WebSockets transport |
| `kira/ui_bridge/protocol.py` | Legacy Python bridge protocol and parsing |
| `kira/ui_bridge/dispatcher.py` | Legacy command dispatch/handler wiring |
| `kira/ui_bridge/events.py` | Legacy event publication and subscription |
| `kira/ui_bridge/codegen.py` | Python/TypeScript generation from the legacy bridge schema; retained only as long as that schema is the source for active legacy clients |
| `kira/ui_bridge/generated.py` | Generated Python wire types |
| `kira/ui_bridge/ui-bridge-v1.schema.json` | Legacy QWebChannel schema; migration reference, not the target Tauri adapter |
| `kira/ui_bridge/vision_adapter.py` | Legacy Vision bridge adapter |
| `kira/ui_bridge/fake_core.py` | Bridge test fake; retire/replace with target IPC contract fixtures when no longer used |
| `ui-spike/src/bridge/call.js`, `ui-spike/src/bridge/contracts.ts` | Current React-to-QWebChannel call shim/types; replace with generated/validated typed Tauri invoke/listen bindings |
| `ui/packages/settings/src/bridge-client.ts` | Settings package bridge client; replace with canonical typed IPC client |

The loopback WebSocket transport is present in source but bootstrap does not start a listener in the inspected lifecycle. Do not treat it as an active production endpoint without runtime evidence.

### 3.3 Controllers, lifecycle, timers, workers and OS resources

| Surface | Current source evidence | Required destination |
|---|---|---|
| Feature controller registry and lazy page/controller lifecycle | `kira/ui/feature_controller_registry.py`, `window_feature_controller.py`, `page_registry.py`, MainWindow controller modules | React route/page lifecycle + Rust capability/service readiness; no duplicate runtime registries |
| Chat/attachments and file actions | `main_window_chat*.py`, `main_window_attachments*.py`, `controllers/chat_attachments.py` | React composer; Rust validation/authorization; Tauri file/clipboard adapters |
| Voice/speaker/game monitor | `lazy_speaker.py`, `lazy_game_mode_monitor.py`, `main_window_runtime_voice.py`, `main_window_game_audio.py` | One Rust Voice/audio owner and Tauri device notifications |
| Vision/perception | `vision_frame_codec.py`, `perception_worker_controller.py`, `main_window_attachments_vision*.py` | Rust consent/foreground/freshness/frame policy; Tauri capture adapter |
| Worker/thread adapters | `workers.py` and service-specific worker constructors | Rust task lifecycle, bounded queues, cancellation and process isolation |
| Motion/appearance/theme | `motion_manager.py`, `appearance_runtime.py`, `dash_theme.py`, page QSS/theme code | React motion/design tokens; Tauri native DWM/window effects; Rust validated preferences |
| Window/tray/companion/shortcuts | `custom_window_frame.py`, `companion_session.py`, `shortcuts.py`, MainWindow composition | Tauri window/tray/shortcut/notification/clipboard/file-dialog capabilities |
| Console/log capture | `console_log.py`, bootstrap hooks and Runtime logging adapters | Rust tracing, redaction and ordered shutdown flush; React diagnostics view |

Qt timer/resource owners explicitly identified in the KRP-002 lifecycle map include the placeholder QTimer, animation/music watcher timers, wake/game poll/game capture timers, startup acknowledgement timer, Qt event loop/splash, Qt worker threads, WebEngine page, tray/window lifetime and Qt-created Vision worker. Audio device ownership is already partly in Rust CPAL; do not create a second device owner during host replacement.

### 3.4 Qt imports in feature modules outside kira/ui

A focused source scan of the non-UI Python feature paths found these additional Qt dependencies. These must be migrated with their owning feature, not removed as generic UI cleanup:

| Path | Confirmed Qt surface | Owning migration |
|---|---|---|
| `kira/voice.py` | QObject/Speaker, Qt signals/slots/timers, QElapsedTimer/QBuffer and Qt Multimedia playback/device APIs | KRP-022; one Rust audio/device/playback owner |
| `kira/voice_backend/legacy.py` | Qt Multimedia QMediaDevices enumeration in legacy device discovery | KRP-022; Tauri/device adapter and Rust route authority |
| `kira/game_audio.py` | QThread-based GameAudioListener and Qt signals | KRP-023; Rust bounded audio/capture worker lifecycle |
| `kira/desktop_capture.py` | QApplication screens, QImage and QPixmap conversion/capture | KRP-023; Tauri capture adapter + Rust consent/frame policy |
| `kira/app/native_local_voice.py` | Optional QObject/Signal/Slot relay for local voice worker callbacks | KRP-022; typed runtime event/stream adapter |
| `kira/ui_bridge/vision_adapter.py` | Optional PySide6 Qt enum use in a bridge helper | KRP-031 / KRP-023 |

The source scan also inspected adjacent candidate paths such as `kira/audio_devices.py`, Voice ports/composition, desktop context, Vision orchestration/pipeline/provider/runtime services and voice backend Rust adapters; no direct PySide6/Qt symbol hit was found in those inspected files. This is not a claim about every dynamic import in the full repository.

## 4. Python application/runtime retirement inventory

Qt deletion alone does not remove Python as a required runtime. The production Python composition root and services must migrate to Rust or remain narrowly approved external adapters before KRP-068.

| Path group | Examples / evidence | Target task family |
|---|---|---|
| Entrypoint/composition/lifecycle | `kira/main.py`, `kira/ui/bootstrap.py`, `kira/app/dependency_container.py`, `feature_modules.py`, `module_manager.py`, `service_module.py`, `event_bus.py`, `runtime_state.py` | KRP-011–013, KRP-026–027 |
| Chat/session/context/provider | `kira/chat/`, `kira/app/chat_composition.py`, `session_composition.py`, provider adapters | KRP-012, KRP-017–018 |
| Harness/Kode/tools | `kira/harness/`, `worker_main.py`, `worker_protocol.py`, `kira/tools/` | KRP-014–015, KRP-019, KRP-025 |
| Settings/config/secrets | settings/config/storage application services and Qt Settings controllers | KRP-020, KRP-045 |
| Memory/Emotion adapters | `kira/services/memory_service.py`, Emotion adapters and PyO3-facing modules | KRP-021 |
| Voice adapters | `kira/voice_backend/`, ASR manager, TTS/Live adapters and setup scripts | KRP-022, KRP-046 |
| Vision/Game/desktop context | `kira/app/vision_runtime.py`, `desktop_capture_application.py`, `desktop_context.py`, game/audio services | KRP-023, KRP-047 |
| Research/News/Skills/MCP | `kira/webintel/`, `kira/skills/`, `kira/mcp/`, news/search services | KRP-024, KRP-048 |
| Diagnostics/Supervisor adapters | `kira/kse/`, startup health, runtime logging and maintenance adapters | KRP-026 |
| Native Rust extension bridge | `scripts/build_rust_extension.bat`, `maturin`, PyO3 extension builds for Emotion/Memory/Voice/Harness | KRP-027, KRP-062, KRP-068; preserve Rust native worker binaries where they are target product components |

The detailed production dependency list and 24-module declared feature graph are in `PLATFORM_RUNTIME_DEPENDENCY_LIFECYCLE_MAP_2026-12-08.md`. The 921 tracked `.py` files include tests, fixtures, tools, migration utilities and non-production files; they are not all shipped application runtime.

## 5. Dependencies, build hooks and packaging

| Path | Observed dependency/build role | Removal condition |
|---|---|---|
| `requirements.txt` | Declares `PySide6>=6.7,<7` | Remove PySide6 only after all shipped production Qt callers and Qt-only tests are deleted |
| `requirements-dev.txt` | Includes Python/Rust development tooling such as maturin | Keep only if still needed for non-shipped development; do not make it an installed app prerequisite |
| `requirements-audio.txt`, `requirements-ocr.txt`, `requirements-system-optional.txt`, `requirements-voice-*.txt` | Optional Python/audio/OCR/local voice dependency groups | Move product dependencies to native Rust/Tauri packaging or approved external adapters; remove Python setup path |
| `constraints*.txt`, dependency lock generation scripts | Python resolver constraints and generated locks | Retire with Python install/update path after dependency provenance is migrated |
| `rust/emotional_engine/pyproject.toml`, `rust/memory_engine/pyproject.toml`, `rust/kira_harness_core/pyproject.toml` | PyO3/maturin packaging for Python-facing Rust libraries | Remove Python extension packaging only after Rust Runtime uses native crate APIs and Python callers are gone |
| `scripts/build_rust_extension.bat` | Builds and installs Rust wheels into Python environment; smoke-imports extension modules | Retire after no Python process imports these extensions; Rust crates remain |
| `install_deps.py`, `install.bat` | Python interpreter/venv and pip dependency setup | Replace with signed Tauri installer and explicit native prerequisites |
| `scripts/build_release.py`, `scripts/build_stage3_release.py` | Python release assembly/source checks | Port release/package pipeline to reproducible native tooling or keep as non-shipped developer tooling only |
| `.github/workflows/kira-release.yml`, `.github/workflows/rust-native-windows.yml` | Existing release and Rust-native build workflows | Update only when release architecture is migrated; no workflow was run by this inventory |

Tracked packaging/launcher files include `install.bat`, `install_deps.py`, `start_kira.bat`, `start_kira.vbs`, `scripts/startup_guard.ps1`, `update_kira.bat`, `rollback.bat`, `scripts/rollback_update.ps1`, `run_tests.bat`, `scripts/build_rust_extension.bat`, `scripts/build_release.py`, `scripts/build_stage3_release.py`, and `scripts/generate_dependency_locks.py`.

## 6. Test and verification manifest

The following 64 tracked Python test paths were identified by UI/Qt/window/desktop/bridge/worker/Voice/Vision-related filename. This is a **candidate impact list**, not a declaration that all 64 are Qt-only. Tests for domain behavior, native Voice, capture policy, Rust backends and service contracts must be retained and migrated; delete only tests that exclusively verify removed Qt implementation details.

```text
tests/kse/test_windows_trust_scripts.py
tests/test_appearance_runtime_glow.py
tests/test_application_qt_independence.py
tests/test_casual_checkin_and_theme.py
tests/test_chat_code_gui.py
tests/test_companion_tray_shutdown_contracts.py
tests/test_console_log_capture.py
tests/test_custom_window_frame.py
tests/test_desktop.py
tests/test_desktop_capture.py
tests/test_desktop_capture_application.py
tests/test_desktop_context.py
tests/test_eye_vision_page.py
tests/test_gui_offscreen.py
tests/test_gui_routes.py
tests/test_harness_chat_bridge.py
tests/test_harness_worker_host.py
tests/test_image_search_gui.py
tests/test_local_voice_auto_setup.py
tests/test_local_voice_discovery.py
tests/test_local_voice_process.py
tests/test_main_window_feature_dependencies.py
tests/test_main_window_syntax.py
tests/test_native_local_voice.py
tests/test_native_voice_flags.py
tests/test_runtime_voice_engine_label_lazy_page.py
tests/test_single_call_bridge.py
tests/test_stream_worker.py
tests/test_theme_custom_color.py
tests/test_tray_exit_wiring.py
tests/test_tts_bridge.py
tests/test_ui_bridge_dispatcher.py
tests/test_ui_bridge_events.py
tests/test_ui_bridge_protocol.py
tests/test_ui_bridge_vision_adapter.py
tests/test_ui_design_guidance.py
tests/test_vision_application.py
tests/test_vision_ocr.py
tests/test_vision_orchestrator.py
tests/test_vision_pipeline.py
tests/test_vision_provider.py
tests/test_vision_routing.py
tests/test_vision_runtime_composition.py
tests/test_vision_runtime_services.py
tests/test_vision_trace.py
tests/test_voice_application.py
tests/test_voice_application_wiring.py
tests/test_voice_audio_cache.py
tests/test_voice_backend_fake.py
tests/test_voice_backend_legacy.py
tests/test_voice_cache_integrity.py
tests/test_voice_input.py
tests/test_voice_memory.py
tests/test_voice_page_model_selection.py
tests/test_voice_partial_behavior.py
tests/test_voice_performance.py
tests/test_voice_prosody.py
tests/test_voice_routing.py
tests/test_voice_rust_backend.py
tests/test_voice_settings_map.py
tests/test_voice_stop.py
tests/test_voice_tts.py
tests/test_web_search_worker.py
tests/window_factory.py
```

Direct PySide6/Qt imports or concrete Qt widget setup were confirmed in these test files:

- `tests/test_appearance_runtime_glow.py`
- `tests/test_chat_code_gui.py`
- `tests/test_console_log_capture.py`
- `tests/test_custom_window_frame.py`
- `tests/test_eye_vision_page.py`
- `tests/test_gui_offscreen.py`
- `tests/test_gui_routes.py`
- `tests/test_main_window_feature_dependencies.py`
- `tests/test_voice_page_model_selection.py`
- `tests/test_voice_stop.py`
- `tests/test_voice_tts.py`
- `tests/window_factory.py`

Additional source-contract tests that assert Qt host structure or guard Qt independence, but are not necessarily Qt runtime tests, include `tests/test_application_qt_independence.py`, `tests/test_voice_application_wiring.py`, `tests/test_companion_tray_shutdown_contracts.py` and `tests/test_main_window_syntax.py`. Several bridge/Voice/Vision tests use fake signal objects and must be retained as domain/contract tests even after Qt is removed.

Other test surfaces include Rust unit/integration tests under each crate, Python bridge/codegen tests, Harness lifecycle/security tests and KSE Supervisor tests. The baseline command matrix and actual test status are maintained in `REGRESSION_BASELINE_2026-12-08.md`; no tests were executed for this source inventory.

## 7. Known completeness boundary and next scan

This manifest is source-backed and broad, but it does not claim that every dynamic import, indirect Qt symbol, runtime plugin, optional dependency, generated import, native DLL or local-only file has been discovered. GitHub code search did not return usable repository-wide symbol results in this session; the paths above were established from the tracked tree and selected source inspection. Before deleting the final shared host, run an executable whole-repository import/reference scan in the owner Windows checkout and reconcile every hit with the file groups above. Also inspect the actual installed package and process/module list.

Unverified owner-only items: local untracked files and dirty worktree; Python import graph under the actual venv; dynamic/plugin imports; Qt DLL/runtime deployment; Windows tray/window/DPI/WebEngine behavior; audio/capture device handles; clean install/update/rollback; target WebView2 launch; and all test/build results.

## 8. Required deletion order

1. Migrate each product feature vertically under KRP-011–029 and KRP-030–053. Delete that slice's Qt widget/controller/bridge adapter and Qt-only tests in the same commit once parity is proven.
2. Replace QWebChannel per migrated UI traffic under KRP-031; delete bridge handlers/transports only when their final caller is gone.
3. Replace host window/OS, workers/timers/audio/capture and companion/overlay ownership under KRP-032–034; keep exactly one owner for each device and process.
4. Replace install/start/update/rollback under KRP-065 and prove clean installation/recovery.
5. Remove remaining shared Qt infrastructure and dependencies under KRP-064/067 only after the last dependent feature slice is gone.
6. Remove Python application runtime, venv and PyO3 packaging under KRP-062/068 only after every shipped production call site is migrated.
7. Prove no legacy process/import/dependency/package remains under KRP-069.

**No Qt or Python source was deleted or modified by this task.**