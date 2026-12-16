# Consolidated Operations and User Guide

> Consolidated reference for installation, launch, runtime setup, settings, dependencies, performance, logging, usage, local storage and Windows operations. Source sections are preserved as technical reference; current behavior must be checked against the implementation.


---

# Source: `docs/USER_GUIDE.md`

# Kira User Guide

## 1. Install and launch

1. Run **install.bat** on the target Windows 11 computer.
2. Select the data directory when the installer asks. The selected directory is reused by later updates.
3. Wait for the installer to prepare the application dependencies and the configured local components.
4. Launch Kira with **start_kira.bat**.

For an update, use **update_kira.bat**. Review the update output if dependency installation or a focused test fails.

## 2. Configure an AI route

1. Open the Route settings.
2. Select **Add API** and enter the API key for a supported provider.
3. Let Kira validate the key and retrieve the provider's model catalog.
4. Add or enable a route, then choose its priority and model.
5. Save the settings.

A provider listed in the application is not automatically enabled. Keep API keys private and enter them only in the application's provider settings. See [API Manager](CHARACTER_INTELLIGENCE_REFERENCE_FA.md) and [Route Manager](ROUTE_MANAGER_GUIDE_FA.md).

## 3. Choose the interface language

The default interface language is English. Open General/Preferences settings, select **فارسی** in the Interface language selector, and save. Kira switches the interface direction to right-to-left. Select **English** to return to left-to-right.

The interface language does not automatically change speech recognition, speech synthesis, or the language of messages. Those are independent.

## 4. Chat and conversations

- Use the Chat page for ordinary conversation, questions, and supported tasks.
- Conversation history is stored separately for each available character.
- Use the new-conversation action to create a separate conversation without deleting the previous one.
- Use the history and memory controls in Preferences to manage stored conversation data.
- Character profiles share application services but retain their own conversation and presentation state.

## 5. Search and research

Use the web-search control beside the chat composer for a quick search. For a multi-source report, ask Kira to research a subject or read a supplied link. Multi-source research is distinct from quick search: it reads independent sources, compares their evidence, and reports citations, confidence, contradictions, and missing evidence.

Research can be stopped or continued. A research report is not a guarantee that every statement on the web is correct; review its sources and confidence notes.

## 6. Attach files and images

Use the attachment control, drag supported files into the chat, or paste an image from the clipboard where supported. Text and document formats are subject to the application's supported reader list. Image interpretation requires a configured vision-capable model route.

Do not attach credentials, private keys, or unrelated personal data. File access is subject to the application's local handling and permission rules.

## 7. Voice

Kira has a Gemini Live conversation mode and local speech components.

- Local speech recognition uses the selected offline ASR engine and its supported local fallback.
- Local speech synthesis uses Piper.
- Gemini Live is a separate cloud-connected mode and requires its configured provider and model.
- Microphone input and speaker output can be selected in Voice settings.

Voice engine, recognition language, and interface language are independent settings. See [Local Voice](RUNTIME_REFERENCE_FA.md), [Voice Routing](RUNTIME_REFERENCE_FA.md), and [Gemini Live](RUNTIME_REFERENCE_FA.md).

## 8. Eye Mode and desktop tools

Eye Mode is off until the user enables it. It observes the selected monitor under foreground-window and privacy checks and maintains bounded context. It is a low-rate perception feature, not continuous full-frame video recording.

The Tool System exposes only supported computer-awareness and file actions. Sensitive operations require explicit confirmation. It is not an unrestricted command shell.

## 9. Kira Code

For a multi-file coding task, describe the requested project change in the normal chat. When the agent recognizes a project task, it asks for a project folder when required, inspects relevant files, proposes and executes a bounded plan on a working copy, runs supported checks, reviews the diff, and packages the result.

The agent's command runner is restricted to supported development checks. Host commands and destructive actions require confirmation. The working process is not a substitute for a separately isolated security sandbox.

## 10. Troubleshooting

- **No model is available:** check the active route, enabled provider, API key validation, model identifier, and provider connectivity.
- **Local chat is unavailable:** confirm that Ollama is running and that the configured model is installed.
- **Voice is unavailable:** check the selected engine, provider configuration (for Gemini Live), microphone permission, output device, and local model availability.
- **The interface language did not change:** select the language again, save settings, and reopen the affected page. Previously saved language preferences take precedence over the default for new settings.
- **A desktop feature is unavailable:** confirm that the feature is enabled, the target window is permitted, and the relevant Windows hardware/API is available.

## 11. Running tests

From the repository root, run:

```text
python -m unittest discover -s tests -t .
```

On Windows, **run_tests.bat** is also available. Hardware-dependent and interactive GUI behavior must be tested on a Windows desktop.


---

# Source: `docs/APP_LAUNCH.md`

# Application Discovery and Launch (`open_app` / `find_app`)

Code: `kira/tools/appcatalog.py` (discovery) and `kira/tools/apps.py` (launch). There is no shell and no command assembled from model text; the model supplies only an application name.

## Discovery sources (priority order)

1. **Start Menu and Desktop:** `.lnk` shortcuts and Steam shortcuts (`.url` files containing `steam://rungameid/<number>`; other `.url` files are ignored).
2. **Steam libraries:** `libraryfolders.vdf` and `appmanifest_*.acf` on all drives (for example, Wallpaper Engine, App ID 431960). Launch uses `steam://rungameid/<appid>`.
3. **Windows installed apps** (Uninstall registry keys) and **App Paths:** installation folder, `DisplayIcon`, and executable path.
4. **Store apps:** queried only if none of the preceding sources found a match, using a fixed `Get-StartApps` query (no user or model text is passed to it). Launch uses `shell:AppsFolder\<AUMID>`.

If the same name is found in multiple sources, it is treated as one application. If the name is ambiguous (several close matches), nothing is launched and Kira asks the user to choose.

Common Persian names and pronunciations are supported (for example, Opera GX, Chrome, Edge, Discord, Telegram, Windscribe, Steam, Spotify, Hotspot Shield, and Wallpaper Engine). Command wording such as “open Opera” is separated from the application name before searching; the user does not need to provide the English name on first use.

## Detect current state before launch

- **Processes** are identified using the full executable path. A process belongs to an application when its executable is the application executable or is inside its installation directory (for example, `wallpaper64.exe` or `ui64.exe`). The process name is only a secondary hint.
- **Windows owned by those processes:** both visible windows (including minimized windows) and hidden primary windows belonging to tray applications are checked.
- The executable path is read from the shortcut (target, relative path, icon, environment variables), installed-app metadata, or the installation folder itself.

## Launch behavior

1. If a visible window already exists, restore and foreground that same instance. Do not create another instance.
2. If only a hidden tray window exists, show that existing window.
3. If a background process exists without a window, issue one normal launch (as a Start Menu or Steam click would) so the application can expose its existing instance; then check again. Do not launch when the executable path is only guessed.
4. If the application is not running, try methods in this order: shortcut → Steam → known executable → Store. Try the next method only when the previous method returns an **error**, not merely because a window has not appeared; this prevents duplicate instances.
5. After launch, check for a new window or process for up to 8 seconds (Steam: up to 20 seconds). Warn about a possible second instance if the number of processes for the main executable increases unexpectedly.

## Reported errors

The actual Windows error code is reported for conditions such as a missing file or shortcut target, access denied, elevation required (740), UAC cancellation (1223), Steam not installed or registered (1155), security blocking (1260), or a launch request accepted without a subsequent window or process. In the last case, Kira reports that the result is unconfirmed; it does not claim that the application opened.

## Limitations

- Windows does not allow a non-elevated Kira process to control the window of an application running as Administrator. This is reported.
- A tray application with **no** hidden window that also ignores a second launch cannot be shown externally.
- Only the application itself is launched. Signing in, connecting a VPN, or changing wallpaper is not performed. Wallpaper Engine requires Steam to be running.
- Portable applications without installation metadata or a shortcut may not be discovered. Store discovery requires PowerShell; Store apps are unavailable when PowerShell is blocked.
- The original change note states that this feature had not been run on real Windows; development took place on Linux and only syntax checks were performed.

## Fallback for a broken shortcut

A Start Menu shortcut is eligible for launch only when the shortcut file exists and, if it exposes an executable target, at least one target executable file actually exists. Missing shortcuts or shortcuts with deleted targets are excluded so Kira can use a registered executable path or controlled discovery inside the installation directory instead. Safety rules and the blocked executable list remain unchanged.


---

# Source: `docs/LOCAL_RUNTIME_SETUP.md`

# Local Runtime Setup

Kira installation has three independent states: the application and its Python dependencies; the optional Ollama engine; and model weights. The engine is installed only after explicit consent. A model is pulled only after the user enters its exact Ollama model ID and confirms the registry size, disk-space check, and hardware assessment.

Run interactive setup or recovery with:

~~~powershell
.venv\Scripts\python.exe -m kira.setup_manager --interactive
~~~

Run read-only diagnostics with:

~~~powershell
.venv\Scripts\python.exe -m kira.setup_manager --status
~~~

Diagnostics expose a state-machine snapshot with independent installation, service, connection, version, model-catalog, selected-model, and inference states. A failure reading `/api/tags` no longer hides a successful `/api/version` connection; a failed generation probe is reported separately from model installation. Each stage carries its own status and actionable error where available. The executable, server reachability, version, installed model names, configured model, resolved installed alias, and real local generation probe remain independently observable. An installed model is not automatically selected, and a configured model is not ready until it can execute independently.

Before pulling, Setup Manager reads the Ollama Registry manifest, sums layer sizes, reserves 10% for metadata/recovery, and checks free space on the model-store volume. It refuses to start when space is insufficient; it does not guess sizes from a static table. Windows RAM is read from the operating system and NVIDIA VRAM from nvidia-smi when available. Hardware fit is advisory, not a speed guarantee.

Ollama's pull API retains partial layers and resumes them when the same model is pulled again. An interrupted transfer does not change the configured route. After a successful download, a separate confirmation is required before selecting the model as Kira's local chat model. Existing models are never removed and caches are never cleared.

If winget is unavailable, install Ollama with its official Windows installer, start the server, and rerun interactive setup.


---

# Source: `docs/DEPENDENCY_LOCKS.md`

# Reproducible dependency locks

Kira targets Windows 11 x86-64 with CPython 3.11 and 3.12. Human-maintained requirement files define compatibility ranges; generated locks capture the complete resolver output, exact versions and SHA-256 hashes for each dependency group and Python target.

## Core and optional dependency boundaries

- `requirements.txt` is the mandatory Core runtime.
- `requirements-*.txt` files describe independently installed optional features.
- `requirements-dev.txt` contains development-only tooling.
- `constraints.txt` and `constraints-voice.txt` express compatibility decisions shared by the relevant groups.

The Core lock is resolved first for each supported Python version. Every optional lock is then resolved against that exact Core lock as an additional constraint. This prevents an optional group from silently selecting a different version of a Core dependency. Optional groups are resolved independently: a conflict or unavailable package in one optional group is reported and omits only that group's lock. It does not prevent Core lock publication or Core installation. The installer can still attempt an unlocked optional group through its normal resolver preflight, and marks that feature unavailable if resolution fails.

The Core requirement intentionally keeps `google-genai<3`; `constraints.txt` currently pins the supported 2.x SDK line. Gemini Live imports `google.genai` from this Core dependency and does not depend on optional local speech packages. The Kitten engine remains a separate `--no-deps` group to avoid pulling its optional PyTorch dependency tree.

## Generate or refresh the locks

Normal setup runs the generator before installing dependencies. Maintainers can run it from the repository root on a machine with access to a Python package index:

```powershell
py -3.12 -m pip install --upgrade uv
py -3.12 scripts/generate_dependency_locks.py

# Intentional dependency upgrade only:
py -3.12 scripts/generate_dependency_locks.py --refresh --snapshot-cutoff 2026-12-01T00:00:00Z
```

The generator targets `x86_64-pc-windows-msvc` and writes under `dependency-locks/windows-x86_64/python311/` and `python312/`. Use `--python-versions 3.11` or `--python-versions 3.12` to regenerate one target. An approved PEP 503 mirror can be selected with `--index-url` or `KIRA_PYPI_INDEX`; credentials must not be committed.

Resolver behavior is made explicit: highest compatible versions within a fixed publication cutoff, hash generation, no machine-local uv configuration, and no index or find-links URLs in emitted lock files. The generator stores an input fingerprint with the locks. Normal setup reuses matching locks and does not silently upgrade project dependencies. To intentionally refresh dependencies, run the generator with `--refresh` and advance `--snapshot-cutoff` to the desired publication date. All output is staged. Core resolution or validation failure preserves the previous lock directory. Optional failures are reported separately and do not block Core.

Each generated package pin must be unique and have its own SHA-256 hash. A matching input fingerprint lets ordinary installs reuse the same lock set; optional locks that were unavailable remain omitted until inputs change or a maintainer explicitly refreshes them. The installer selects a matching Windows x64/Python lock when present and uses pip's `--require-hashes`. If an optional lock is absent, the installer adds the generated plain-pin Core constraints to that group's normal requirement/constraint resolver, then applies preflight and rollback. This keeps fallback resolution from replacing packages already selected by Core.

The generated `dependency-locks/` directory is local build output and is intentionally ignored by Git. Do not hand-edit generated pins or hashes; update the source requirement/constraint files and regenerate instead. These locks are target-specific; another OS, architecture, or Python version needs a separately defined resolver target.


---

# Source: `docs/STARTUP_PERFORMANCE.md`

# Startup and Memory Measurements

Kira appends one JSON record when the process reaches the first Qt event-loop tick.

## Location

`DATA_DIR/logs/startup-performance.jsonl`

The file is append-only JSON Lines. It contains process diagnostics only. Prompts, message text, provider credentials, private user data and chat history are not recorded.

## Record schema

- `schema_version`: metrics schema version (currently 2).
- `recorded_at`: local timezone-aware timestamp.
- `phases`: cumulative `elapsed_ms` and incremental `since_previous_ms` per startup phase.
- `total_ms`: cumulative time through the last recorded phase, normally `event_loop_first_tick`.
- `memory_samples`: process-memory snapshots at startup phases. On Windows: `working_set_mb`, `peak_working_set_mb` and `private_bytes_mb`. On supported non-Windows systems: `peak_rss_mb`.

The timeline includes import, settings and module initialization, UI composition, window display and the first event-loop tick.

## Collecting a baseline

1. Launch the updated Windows build normally, wait until the chat window is interactive, then close Kira cleanly.
2. Repeat for at least five fresh launches under the same machine/profile conditions.
3. Compare medians for `window_shown.elapsed_ms` and `event_loop_first_tick.elapsed_ms`, and compare `working_set_mb` / `private_bytes_mb` at those phases. Keep peak working set as a separate high-water mark.
4. Compare before/after records from the same PC, data directory and build configuration. Exclude runs performing model downloads or first-time setup.

The code change adds measurement instrumentation; it does not claim a measured speedup or RAM reduction. No target-Windows baseline was available while authoring this change. The application must be launched on the target machine to populate genuine samples.

## Current implementation status — 2026-11-23

Startup phase timing and process-memory sampling were integrated into `new-main` by PR #246. The JSONL record is emitted through the first Qt event-loop tick and includes the import, settings/module initialization, UI composition, window display and event-loop phases.

## Generating the five-launch report

After completing at least five clean launches on Windows, run the report utility from the repository root in PowerShell:

```powershell
python scripts\analyze_startup_performance.py "PATH_TO_DATA_DIR\logs\startup-performance.jsonl" --runs 5
```

Replace `PATH_TO_DATA_DIR` with the actual configured `DATA_DIR` from Kira's installation. The utility uses the latest five complete schema-v2 Windows records and prints the median, minimum and maximum for startup timings, Working Set, Private Bytes and Peak Working Set at both `window_shown` and `event_loop_first_tick`. It rejects an insufficient sample instead of reporting a misleading median, and skips malformed or incomplete records with counts.

The measurement protocol above is still required. At this snapshot no genuine target-Windows baseline has been accepted, and no before/after speedup or RAM reduction is claimed. Collect at least five comparable fresh launches from the same PC/build/profile and compare medians; keep Peak Working Set separate from the phase-specific Working Set and Private Bytes values.

Idle-avatar CPU is a separate measurement. A reduction from 30 to 5 scheduled animation callbacks per second must not be translated into an equivalent percentage reduction in total process CPU.


---

# Source: `docs/IDLE_PERFORMANCE.md`

# Idle and startup performance policy

## Avatar update cadence

The shared PNG avatar animator tracks every live `AvatarView` through weak references.

- If at least one avatar view is visible in a non-minimized top-level window, the animator targets **60 FPS** (16 ms Qt timer interval).
- If all avatar views are hidden, or their windows are minimized, it targets **5 FPS** (200 ms interval).
- Showing or hiding a view updates the timer immediately. The timer also rechecks visibility each tick to catch minimize/restore transitions.
- When several views share the same animator, one visible view keeps the animator at 60 FPS; hidden sibling views do not incorrectly throttle the visible one.

The previous fixed 30 FPS timer produced about 30 animation callbacks per second even when every avatar was hidden. The new hidden policy schedules 5 callbacks per second, an **83.3% reduction in avatar timer callbacks** during that state. This is a reduction in scheduled animation work, not a claim that total process CPU falls by the same percentage.

## Mood indicator rendering

The UI continues to poll mood state on its existing schedule, but it now compares a signature containing character, emotion, intensity, behavior, energy and secondary emotions. If the signature is unchanged, it skips rebuilding icons and pixmaps and avoids reapplying stylesheets and tooltips.

## Worker import boundaries

The main chat, voice and lifecycle controllers no longer import worker implementations through their support-module import lists. Their worker classes are loaded from the owning action/factory only when that capability is used. The shared worker module no longer imports Web Search, attachment parsing or provider probing at module import time; those dependencies are loaded inside the corresponding worker execution path.

## Validation

Run these focused tests with Qt available:

```powershell
$env:QT_QPA_PLATFORM = "offscreen"
python -m unittest tests.test_face_animation_fps tests.test_mood_indicator_cache tests.test_startup_deferred_loading -v
```

For a real Windows idle-CPU comparison, use the same build and profile, keep the avatar views hidden/minimize the application, allow warm-up, and sample the Kira process CPU for at least 60 seconds. Repeat with a visible avatar and compare the same process, power profile and workload. The timer-rate tests validate the scheduling policy; actual Windows CPU percentages must be measured on the target PC and are not inferred from callback counts.

- All visible views sharing one animator now reuse the same tile and face-anchor rig transforms for each animation tick. This avoids repeating the NumPy deformation/Jacobian calculations when the chat-card avatar and floating companion are visible together; pose ticks and character-art changes invalidate the cache.


---

# Source: `docs/RUNTIME_LOGGING.md`

# Runtime Logging

Kira uses a process-wide, UI-independent runtime log writer. The in-app **Logs**
page is only a viewer/adapter; it is not the owner of logging, file I/O, or event
collection.

## Location and weekly rotation

The shared archive is written beneath `DATA_DIR/logs`:

`runtime-YYYY-Www.log`

The filename uses the local ISO week-year and week number. Records append to
the current week's file; a new week automatically creates a new file. Previous
weekly files are retained and are not overwritten.

## Merged sources

- Python `stdout` and `stderr`, tee'd to their original streams.
- Python logging records propagated to the root handler.
- Qt diagnostics, while preserving the previous Qt message handler.
- Structured lifecycle events, including startup completion, module start/stop/activation, event-bus publication metadata, and chat request received/provider-attempt/first-chunk/finalized milestones. Event names, IDs and counts are recorded; chat message/response bodies and event payload contents are never serialized.
- Provider/request, Gemini and Vision traces. Their existing JSONL sidecars
  remain available for compatibility, but the same worker writes them and
  mirrors each event into the weekly archive.

Every central line includes a timezone-aware millisecond timestamp, source and
thread ID. Structured events can additionally carry a component, operation,
status, duration and trace ID. Request traces accept scalar diagnostic fields
only and exclude prompt/message bodies and credentials.

## Isolation and failure behavior

The writer lives in `kira/runtime_logging.py`, has no Qt dependency, and uses
a bounded 8,192-record queue plus one daemon file worker. Producers enqueue
without waiting for disk I/O. If the queue fills, diagnostics are dropped and
a later line reports the count. Disk errors are swallowed by the worker and
cannot fail startup or an application operation. The UI backlog and visible
text document are bounded independently.

The logger does not change routing, policy, retry, tool execution, thread
scheduling, or module lifecycle. It does not change the root logging level.
The existing request-trace logger is enabled at INFO only while the UI capture
is installed, so those already-defined request events also appear in the UI.

Native Rust diagnostics use a bounded 1,024-event channel in each extension.
Rust producers perform only a non-blocking enqueue; a dedicated
`KiraRustTelemetry` worker invokes the Python sink and forwards metadata to
the same process-wide writer. Emotion API calls and selected memory operations
record status, elapsed time, character scope and Rust callsite information.
Chat, prompt, message and provider payloads are not sent through this bridge.
Queue saturation increments a dropped-event counter, reported with the next
successfully queued Rust event. Graceful emotion/memory shutdown drains pending
native events before the shared file writer is flushed.

The in-app Logs page also includes a persistent Issues / Warnings sidebar. Distinct error and warning signatures are stored in `runtime_issues.json` beside the weekly archive; repeated occurrences update the count and last-seen time instead of creating duplicate entries. The registry is loaded on the next launch, so known issues remain visible across restarts. Clearing the live text view does not clear this issue history.

The shared writer notifies the in-app Logs page from its own worker thread.
Thus direct structured events, Python/Qt output, request traces, startup
performance records and Rust telemetry appear in the same live view and weekly
archive. The viewer remains a subscriber; it does not participate in the
application's decisions or own file persistence.

The in-app viewer colors error, critical, fatal, exception, traceback, panic, failure and bug records red, and warning records yellow. Traceback continuation lines are also red. This is presentation-only: the weekly archive and sidecar contents remain plain text and unchanged.

## Verification status

Regression coverage covers stream/logging capture, weekly file naming,
asynchronous central and sidecar persistence, request trace merging, trace
metadata and credential redaction. Tests and Windows runtime behavior remain
owner-run and have not been claimed as verified by this change.


## Native Rust telemetry

The Rust workspace uses a bounded 1,024-event channel per native extension. Rust producers use a non-blocking send only; a dedicated `KiraRustTelemetry` worker invokes the Python sink, which forwards safe metadata to the shared `RuntimeLogWriter`. The bridge does not serialize chat, memory, prompt, or provider payloads. Queue saturation drops diagnostic events and reports the count with a later event; it never blocks or changes a Rust decision. Emotion runtime API calls and MemoryEngine store/API operations include elapsed time, operation name and character scope. Character scope is stored as `character_id`, not as a request `trace_id`. Sink installation and shutdown-flush failures are deliberately non-fatal.


---

# Source: `docs/USAGE.md`

# Usage and Cost Tracking

Code: `kira/usage.py`. Database: `kira_usage.sqlite3` in the data directory, outside the application folder. Only numeric values and identifiers are stored—never prompts, replies, or API keys.

## Display

- In chat: `/usage` for today or `/usage 7` for the last seven days. No model call is made.
- Outside the app: `python -m kira.usage 7`.

## Rules

- **Tokens** are shown only when the service reports them; otherwise the value is `Unknown`. No token count is guessed from text length.
- **Cost:** `reported` (reported by the service, such as OpenRouter) is separated from `estimated` (reported tokens multiplied by a price entered by the user in `model_prices`). Otherwise, cost is Unknown. Local models are labeled “local”.
- Token sources: non-streaming responses from all services; streaming for Groq and OpenRouter through `stream_options.include_usage` (can be disabled with `usage_stream_options=false` in that provider's settings); Ollama's own counters; and a custom server only if it reports usage in its final chunk. Embedding usage is also recorded.
- Each row includes role (surface/deep/reflection/memory/embedding), provider, model, route, status, failover count/reason, connection time, first-token time, and total duration.

## Settings (`settings.json`)

```json
"model_prices": {"groq:llama-3.3-70b": {"input_per_million": 0.59, "output_per_million": 0.79}},
"usage_limits": {
  "role:deep": {"requests_per_day": 40, "tokens_per_day": 200000, "action": "block"},
  "provider:openrouter": {"requests_per_day": 200, "action": "warn"}
}
```

The price key may be `provider:model`, only `model`, or only `provider`. Prices above are examples; the user supplies the actual values and currency unit.

- `warn`: displays a warning only in `/usage`.
- `block` on a Provider: its routes are removed from failover while another usable route exists. The conversation is never interrupted.
- `block` on Deep/Reflection/Memory: the role falls back to the ordinary path or the background task is skipped. Surface receives a warning only.
- Token limits count only reported tokens.

## Limitations

- The UI was not changed. Automatic backup of `kira_usage.sqlite3` was not added because the data is reconstructable and low importance.
- Tool/web-research requests that do not call a model are not recorded.

## Windows validation required

1. Run `/usage` after several messages on each Provider; verify rows and Unknown values.
2. Test Groq/OpenRouter streaming: `stream_options` must not error and token usage must be recorded.
3. Test Ollama token counters.
4. Test `block` on a Provider with an alternative Route and with no alternative.


---

# Source: `docs/LANGUAGE_SETTINGS.md`

# Interface Language Settings

## Contract

The desktop interface defaults to **English** for new installations and for settings files that do not contain a language preference. Persian remains selectable from the Preferences page.

The persisted configuration key is:

- `ui_lang = "en"` — English, left-to-right.
- `ui_lang = "fa"` — Persian, right-to-left.

The interface-language preference is independent of speech recognition, speech synthesis, model routing, and the language used in an individual conversation.

## User workflow

1. Open the General/Preferences settings page.
2. Find the **Interface language** selector.
3. Select **English** or **فارسی**. The interface language is applied and saved immediately; no restart or general Save action is required for this setting.
4. Save the settings to persist any other changed preferences.
5. The session controller retranslates registered UI strings and sets the Qt layout direction: left-to-right for English and right-to-left for Persian.

## Persistence and migration behavior

The setting is stored with the rest of the application configuration in the user's settings file.

- A new settings file receives the English default.
- A legacy settings file with no `ui_lang` key receives the English default through the normal defaults merge.
- A settings file that explicitly stores `"fa"` keeps Persian after an application update.
- An unsupported or missing value falls back to the English translation catalog in the UI translation lookup.

No user setting is rewritten from Persian to English merely because the application default changed.

## Implementation map

| Component | Responsibility |
|---|---|
| `kira/config.py` | Defines the default `ui_lang` value as `en`. |
| `kira/strings.py` | Holds the English and Persian UI string catalogs. |
| `kira/ui/pages/preferences_page.py` | Presents the language selector and reads the persisted value. |
| `kira/ui/main_window_session.py` | Looks up translated strings, retranslates pages, and switches Qt layout direction. |
| `kira/ui/main_window.py` | Uses the English fallback for character-specific input hints during startup. |
| `tests/test_config.py` | Verifies the English default and preservation of an explicit Persian preference. |

The English and Persian catalogs currently contain matching key sets. When adding or changing a UI string, update both catalogs with the same key and equivalent meaning.

## Change policy

- Keep the persisted values `en` and `fa` stable; do not store translated labels as configuration values.
- Never infer the user's speech-recognition language from the interface language.
- Preserve explicitly saved user preferences during migrations.
- Add regression coverage when changing the default or the settings migration path.
- Verify RTL and LTR rendering on Windows; source-level tests alone cannot verify visual layout.


---

# Source: `docs/WINDOWS11_CHECKLIST.md`

# Items to Test on a Real Windows 11 System

Install: `install.bat` → `start_kira.bat`. Run tests with `run_tests.bat`.

- [ ] The app starts and the model indicator appears at the bottom beside the message field (including RTL layout).
- [ ] Previous 1.5.0/1.4.x settings load: API keys stay in place and Route order remains unchanged (keys decrypt with DPAPI).
- [ ] Mouse drag-and-drop reorders the Route list and the order persists after restart.
- [ ] Real Groq key: **Test Connection** succeeds; streaming chat displays text incrementally; Stop works.
- [ ] Invalid key returns 401 and triggers failover; internet/VPN disconnection triggers failover to Ollama.
- [ ] Real repeated 429 responses trigger cooldown and move to the next Route.
- [ ] Real Ollama: `qwen3.5:4b` streams; **Discover Ollama Models** works; Benchmark reports GPU utilization for RX 6600 XT.
- [ ] Stop Ollama mid-response (End Task): partial text is preserved without duplication and the error is readable.
- [ ] During gaming, the model unloads after Keep-alive and game FPS does not remain degraded.
- [ ] Persian right-to-left layout in the streaming chat bubble is correct.
- [ ] Face, lip sync, desktop character, audio, and microphone work as before. Their code was not changed, but they still require a new Windows validation run.
- [ ] Run 20+ consecutive conversations and inspect Task Manager for memory growth.
- [ ] Open `logs/provider_telemetry.jsonl`; it must contain neither keys nor conversation text.
- [ ] Test a custom Provider (for example, LM Studio at `localhost:1234`).


---

# Source: `docs/WINDOWS_CONTROL.md`

# Windows Control Layer

> **T5-Core:** Permission, confirmation, and journal decisions have moved to the central Access Manager; see `docs/SYSTEM_ACCESS.md`. This layer is now the place where Windows capabilities are **declared**. The actual-result and execution guards below are enforced by the central manager and central journal.

Code: `kira/tools/wincontrol.py` (core), `kira/tools/winmodules.py` (capability declarations), and `kira/tools/winrunner.py` (shared PowerShell runner). It uses the existing Tool Registry. Access Control, Level 3 confirmation, the text protocol, and Hybrid Brain continue unchanged. It is independent of Providers and models.

## Capability contract

Each `Capability` has a fixed name, fixed handler, closed and typed parameters, domain (`apps | bluetooth | audio | wallpaper | tray | system`), risk level, and execution condition. Registration validates the contract; an invalid declaration stops startup instead of creating a later hole.

| Level | Meaning | Condition |
|---|---|---|
| READ | Read-only | None |
| ACTION | Small, reversible change | `intent_rx` (explicit request in the **same** user message) or documented `intent_optout` |
| SENSITIVE | Sensitive operation | `confirm_summary` is required; Registry obtains explicit user confirmation before execution |

Command/script-like parameters (`command`, `script`, `shell`, `powershell`, `cmd`, `argv`, etc.) are rejected. No tool executes arbitrary text. PowerShell scripts are fixed and live inside modules.

Each capability declares `verifies_result` (read actual state after a change) and `changes_system`.

## Actual-result journal

Each execution is recorded in `OperationLog` in memory for the current run (maximum 200 entries; no disk persistence and no conversation-history entry). Records include domain, tool, level, status (ok/error/denied), duration, result summary, or error cause; keys are redacted. Rejection due to missing explicit intent is also logged.

The read-only `windows_control_info` tool displays the capability table and latest real operations (“What did you just do?”).

## Existing integration

Without rewriting underlying behavior, `AppsModule` (`find_app`, `open_app`) and `BluetoothModule` (`bluetooth_status/on/off`) declare their capabilities. Implementation in `apps.py`, `appcatalog.py`, and `bluetooth.py` is unchanged. Tool names, arguments, and model behavior remain unchanged. `open_path` and `open_url` remain in `builtin.py` for now because they belong closer to the file/web domains.

One guard moved: explicit Bluetooth intent is checked in this layer instead of Registry, and rejected attempts are recorded. Registry retains `intent_rx` for other tools.

## Audio module (Audio Manager) and shared runner

`AudioModule` in `winmodules.py` declares 11 audio capabilities; implementation is in `kira/tools/audio.py`. Full guide: `docs/AUDIO_MANAGER.md`.

**Shared runner (`winrunner.py`):** the only place that launches PowerShell. It accepts only `FixedScript` (fixed source defined in code at module import time); a normal `str` is rejected with `TypeError`. Variable data is never inserted into the script; it is passed only through `KIRA_*` environment variables and read as data by the script. The script runs through `-EncodedCommand` without a shell, and `powershell.exe` is resolved from System32.

The Bluetooth module delegates only its runner to this file (`bluetooth._run` returns the same output and error messages). Bluetooth logic and application launching were not rewritten.

## Add a new capability (Wallpaper / Tray / System)

1. Confirm that the domain already exists in `DOMAINS`; add one line if a new domain is needed.
2. Implement a `WinModule` with `domain` and `capabilities()`. The handler must return the actual result as text or raise `ToolError` with the actual cause. If PowerShell is required, use `winrunner.run_fixed` with a `FixedScript`.
3. Register it in `builtin.py`: `layer.register_module(WallpaperModule(...))`.
4. Add one line to `protocol.GATES` only when a new presentation category is required.

No Registry, Agent, or Hybrid Brain change should be needed.

## Limitations

- The original development note says the layer was not tested on real Windows; only syntax was checked. The Audio module has the same status; see `docs/AUDIO_MANAGER.md`.
- Journal is in-memory only and is cleared when the app closes (by design).
- Explicit-intent rejection is based on a regex over the current user message; a short message without the topic (such as “do it”) is rejected.
- The shared PowerShell runner (`winrunner.py`) was extracted and is used by Bluetooth and Audio.


---

# Source: `docs/OLLAMA_STORAGE.md`

# Move Ollama Model Storage to Drive A

Ollama chat models are stored separately from Kira's internal cache. To keep them alongside Kira's data:

1. Make sure drive A is available.
2. Fully quit Ollama from its System Tray icon.
3. Run `configure_ollama_storage.bat` from the Kira root folder and confirm the operation.
4. The script **copies** existing models from their current location to:

```text
A:\Project KIRA\Kira Attachments\ollama\models
```

5. It sets the Windows user environment variable `OLLAMA_MODELS` to that path.
6. Start Ollama again from the Start Menu and use `ollama list` to verify that the models are visible.

**Source files are not deleted.** The operation uses copying so the original models remain available if an error occurs. After confirming that Ollama reads models from the new location, you may delete the old folder yourself.

If the Ollama Desktop version has a separate **Model location** setting, set it to the same path. It must match `OLLAMA_MODELS`. Fully close and restart Ollama after changing the location.

The script supports the default `%USERPROFILE%\.ollama\models` path and the path indicated by the current `OLLAMA_MODELS` variable. Kira settings and caches, Qwen, Piper, PyTorch, and Hugging Face data are stored separately in the same A-drive data directory through `KIRA_DATA_DIR`.
