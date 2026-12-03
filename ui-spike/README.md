# Kira UI platform spike

The React/Vite workspace remains an offline bundle. Production PySide6 startup can opt into it through the guarded WebShell; the legacy Qt window remains the owner of tray, lifecycle and native effects.

## Included
- React + Vite page with 8 Glisse-backed glass surfaces.
- Persian RTL / English LTR toggle.
- Flat, frost and refraction-tier controls; the actual refraction effect must be confirmed on each host.
- Core-backed chat workspace with conversation/session commands, streamed responses, cancellation, history and a virtualized message list.
- Conversation sidebar parity: rename, pin/unpin, complete transcript export via Core, archive and soft-delete to trash; ownership is checked against the selected character in the Bridge.
- Native dashboard actions: Surprise adds a local suggestion without a model request; Read latest speaks the last real assistant reply through Core voice.speak.
- Journal/News sheet with Core-backed feed refresh and explicit manual region confirmation; automatic location detection is intentionally not exposed in the WebShell.
- Kode progress/output bridge and Kira-scoped stop command; generated Kode markup is converted to text before it reaches React.
- Game Audio status events (starting/listening/transcribing/stopped/error), Eye Mode/monitor/frame-budget/privacy controls and explicit privacy-gated screen capture.
- Native Qt actions for System Tray hide, companion toggle, notifications and clipboard; the OS tray/menu, titlebar, DWM effects and Kode approval/project dialogs remain native host responsibilities.
- Searchable redacted runtime console diagnostics with a clear-visible action that preserves persistent log files and issue history.
- Core-backed Settings workspace with provider/route, character, Eye/Vision, news, skills and diagnostics/MCP domain editors; provider credentials are changed only through the dedicated secret-write command.
- Core-backed Voice page for Local/Gemini Live routing, device selection, mic test/levels, ASR catalogue and cancellable model installation, WAV transcription, TTS test, settings, native Python/Rust selector and runtime diagnostics.
- PySide6 QtWebEngine host and Tauri 2 / WebView2 scaffold.
- Production PySide6 WebShell exposes the real `UIBridgeRuntime` over QWebChannel; the standalone `qt_host.py` demo exposes a hardware-free `FakeCore` with in-memory session, conversation, message, settings and turn-action flows.

Chat now uses the production QWebChannel Bridge for character/session/conversation/history/message operations and streamed response events; it does not fabricate messages or runtime metrics. Chat attachments support image, text and document files through the Core attachment manager, capped at 5 files and 50 MB combined per request. Message actions support copy, attachment-aware edit/regenerate and read-aloud through Core commands. Attachment payloads remain bounded and process-local; after restart or request-payload expiry, edit/regenerate fails safely before deleting the original turn and asks the user to reattach. Web-search and image-search preferences are Core-backed toggles; existing `/web` and `/img` command prefixes continue through the Core command parser. Memories remains a Preview route. Voice device/ASR/TTS/live-listening controls are provided by the separate Core-backed Part C Voice page; this chat shell only exposes message-level speech and Read latest. Settings is now a Core-backed page in the WebShell bundle: when the production QWebChannel is present it reads and writes the canonical settings service, otherwise it displays an explicit unavailable state without mock data. Production PySide6 startup opts in by setting `ui_engine` to `web` in settings or launching with `KIRA_UI_ENGINE=web`. Missing bundles, unavailable QtWebEngine, or load failures fall back to the legacy UI. The standalone `qt_host.py` continues to use FakeCore for transport demonstrations.


## Native host boundaries and current limits
- Read latest uses the real Core voice.speak command; Surprise is explicitly local-only and never submits a model request.

- The React shell does not imitate the Windows system tray or custom titlebar. Tray menu, DWM Mica/Acrylic, frameless hit-testing and the legacy Kode project/approval dialogs remain native Qt surfaces. The WebShell exposes only explicit host actions (hide to tray, toggle main window, toggle companion, show notification, copy text). Return-valued QWebChannel host slots are exposed to React as asynchronous Promises; callers await their actual results.
- Kode keeps its existing Core dispatch, project selection, approval and command-execution workflow. Only safe plain-text output and progress events are mirrored into the WebShell. Raw Game Audio transcripts are never emitted to the web UI; only policy-filtered listener state and bounded error messages are exposed.
- Journal region is a user-confirmed text setting. Automatic geolocation has not been enabled in the WebShell.
- Attachment-bearing turns can be edited/regenerated while the original scoped request payload remains in bounded process memory. After application restart or payload expiry, the original turn stays intact and the user must reattach.
- The Voice page is Core-backed: Local/Gemini Live route handoff uses the existing desktop controller; device selection, mic test/levels, ASR model install/cancel, WAV transcription, TTS test, settings, Persian Ezafe status, runtime telemetry and scoped diagnostics export use the typed Voice facade. The optional Rust Local selector is idle-only and keeps Python as rollback.
- Home/Chat are the existing chat entry point. Memories, Gallery and Voice Call remain the pre-existing “coming soon” placeholders until their own implementation is approved.

## Pinned direct JavaScript dependencies

| Package | Version | License | Purpose |
|---|---:|---|---|
| react | 19.3.0 | MIT | UI runtime |
| react-dom | 19.3.0 | MIT | DOM renderer |
| vite | 8.4.1 | MIT | Dev server and bundler |
| @vitejs/plugin-react | 6.3.1 | MIT | React transform |
| glisse | 1.0.1 | MIT | Liquid-glass primitives |
| @tauri-apps/cli | 2.13.0 | Apache-2.0 OR MIT | Tauri dev/build CLI |

Tauri 2.13.0 and tauri-build 2.8.0 use Apache-2.0 OR MIT. No production dependency was added. All direct JavaScript and Rust crate versions are pinned. package-lock.json and Cargo.lock must be generated during the owner-run install so the resolved transitive graph is captured.

## Prerequisites
- Node.js 22.12+ for Vite 8.
- Python environment with PySide6 and QtWebEngineWidgets for the Qt host.
- Rust stable and MSVC C++ build tools for Tauri.
- Windows 11 22H2+ (build 22621) only for the DWM Mica/Acrylic check.

## Owner-run commands

In this directory:
    npm install
    npm run build

To opt into the production WebShell, set `ui_engine` to `web` in the Kira settings file or set `KIRA_UI_ENGINE=web` before launching Kira. Set it to `legacy` (or remove the environment override) to use the legacy UI. The production host loads `ui-spike/dist/index.html` and uses the real application bridge. For the standalone FakeCore host only, run:
    python qt_host.py

For Tauri/WebView2, after the frontend install, run:
    npm run tauri dev
The Tauri scaffold is intentionally not wired into the production app. The standalone `qt_host.py` remains a FakeCore demonstration; the production host is composed by application bootstrap and binds the real `UIBridgeRuntime`.

## Measurements to record in docs/UI_PLATFORM_DECISION.md
1. Confirm live refraction over the marked backdrop in each host; frost-only is not a pass.
2. Check Persian shaping and mixed-direction text such as: مدل GPT-5 / C:\models\voice.onnx; repeat in English.
3. Scroll, type continuously, and trigger streaming; record dropped frames and input lag.
4. Record working set and GPU engine utilization at idle, scrolling, and streaming, including tool and sample interval.
5. Check Mica/Acrylic, frameless behavior, black/white surfaces, flicker and hit-testing.
6. If QWebChannel is evaluated, record median and P95 round-trip latency over at least 500 fixed-payload samples.

Do not infer results from browser-only rendering. Record both hosts independently.


## UI Task 8 — Owner performance capture

- The in-app Performance control records browser frame intervals, Long Tasks, Event Timing (when supported), typing/scroll/navigation-to-frame latency, real streaming chunk timing, navigation/paint timing, browser memory, viewport and devicePixelRatio.
- The recorder's test-only glass tier selector switches the shell among Flat, Frost and Glisse Refraction. The page backdrop is marked for the Glisse refraction path; the owner must visually confirm the optical effect is active in the actual host.
- Windows process sampling is provided by `Measure-WindowsHost.ps1`; it follows the selected UI process and its QtWebEngine/WebView2 descendants, aggregating CPU, working set/private bytes and GPU Engine counters with system/driver/host metadata.
- Follow [docs/UI_PERFORMANCE_PROTOCOL.md](../docs/UI_PERFORMANCE_PROTOCOL.md) for repeatable phases, DPI matrix, soak test and result ledger.
- No performance result has been collected by the agent. Use paired, identical legacy/Web UI workloads and retain raw JSON/CSV/environment files. GPU engine sums are per-process engine metrics, not whole-adapter utilization.


The Voice page delegates all device lifecycle work to the existing VoiceApplicationService. Native Local mode is opt-in through `voice_native_components.local_voice`, is refused when Shenava/Piper compatibility gates fail, and can be switched back to Python while the subsystem is idle. WAV transcription accepts only RIFF/WAVE files up to 10 MiB, uses a temporary file and removes it after processing. Diagnostics export excludes settings, transcripts, audio payloads and local model/cache paths. Windows audio, route handoff, model install, parity and latency acceptance remain owner-run.

The legacy Qt UI remains the rollback target until UI Task 8 measurements and explicit owner cutover acceptance pass. The existing WebShell loader/failure fallback is reversible; destructive legacy retirement is deliberately not activated by the implementation agent.
