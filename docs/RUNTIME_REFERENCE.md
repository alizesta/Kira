# Consolidated Runtime, Voice, Vision and Tooling Reference

> Consolidated reference for runtime subsystems and their contracts. Original sections are preserved; verify current implementation against source code and active tracker.


---

# Source: `docs/AUDIO_MANAGER.md`

# Audio Manager (Windows Audio Control)

The audio module is part of the Windows Control Layer: `AudioModule` in `kira/tools/winmodules.py`, implemented in `kira/tools/audio.py`. It does not depend on a Provider or model. Hybrid Brain and Tool Registry are unchanged, and the layer's existing safety rules (risk level, explicit request, and Journal recording) remain in effect.

## Tools

| Tool | Level | Function |
|---|---|---|
| `audio_get_volume` | READ | Actual volume (%), mute state, default output and input devices |
| `audio_set_volume(percent)` | ACTION | Set volume to an exact value from 0 to 100 |
| `audio_change_volume(direction, amount)` | ACTION | Increase/decrease by `amount` percentage points (default 10) |
| `audio_mute` / `audio_unmute` | ACTION | Mute or unmute the speaker/output |
| `audio_list_apps` | READ | Applications with audio sessions (Volume Mixer): volume, mute, and playback state; likely games are marked |
| `audio_set_app_volume(app, percent)` | ACTION | Set an application's volume |
| `audio_change_app_volume(app, direction, amount)` | ACTION | Increase/decrease an application's volume |
| `audio_set_app_mute(app, muted)` | ACTION | Mute or unmute an application |
| `audio_list_devices(kind)` | READ | Connected and disconnected input/output devices and the current default for each kind |
| `audio_set_default_device(kind, device)` | ACTION | Change the default Windows input or output device |

ACTION tools run only when the **current user message** explicitly requests a change (for example, “volume” plus “set/increase/decrease”, “mute it”, or “set headphones as output”). If the model decides to make a change that the user did not request, the tool is rejected, nothing changes, and the rejection is recorded in the Journal. Questions such as “What is the volume?” activate read-only tools only.

## Implementation and result verification

- **API:** Windows Core Audio (`IMMDeviceEnumerator`, `IAudioEndpointVolume`, `IAudioSessionManager2`, `ISimpleAudioVolume`), the same APIs used by the Windows volume slider and Volume Mixer. It runs through Windows PowerShell 5.1 using **one fixed script** (a C# class loaded with `Add-Type`). No new Python dependency was added; `requirements.txt` was not changed. PowerShell 5.1 and .NET Framework are part of Windows 10/11.
- **Default-device changes:** Windows has no public API for this operation; the implementation uses `IPolicyConfig`, also used by tools such as SoundSwitch, EarTrumpet, and AudioDeviceCmdlets. Console, Multimedia, and Communications roles are all set.
- **Read-back verification:** after every change, the actual state is read again using fresh COM objects, with a wait of about 1.5–3 seconds. A result is reported as successful only when the real value matches the request (driver rounding of ±1% is accepted for volume). Otherwise, the actual state and an error are returned.
- **Security:** user/model text is never inserted into the script. Data is passed through the `KIRA_AUDIO_REQ` JSON environment variable. Numbers are range-checked, `op` and `mode` are closed allowlists, device IDs must come from Windows itself (not model-generated text), and session IDs must come from the live device list. The shared runner is `kira/tools/winrunner.py`.

## Examples

- “What is the current Windows volume?” → `audio_get_volume`
- “Set volume to 50 percent” → `audio_set_volume(percent=50)`
- “Lower volume by 20 percent” → `audio_change_volume(direction=down, amount=20)` (20 percentage points; for example, 70% → 50%)
- “Mute the system” / “Unmute” → `audio_mute` / `audio_unmute`
- “Lower Discord's volume” → `audio_change_app_volume(app=Discord, direction=down)`
- “Lower the game's volume” → allowed only when exactly one likely game has an audio session; otherwise Kira asks which game.
- “Set the output device to headphones” → `audio_set_default_device(kind=output, device=headphones)`
- “Show audio input devices” → `audio_list_devices(kind=input)`

## Application and device matching (no guessing)

- Application names are matched against process names and audio-session display names. Common Persian/English names (browser, Chrome, Discord, Spotify, music, etc.) are mapped. If more than one application matches, Kira makes no change and asks the user.
- A “game” is an application whose executable path is inside common game directories (`steamapps\common`, Epic Games, Riot Games, GOG, Xbox, EA, Ubisoft, Battle.net, or `\Games\`). The path is used only for this marker and is not sent to the model.
- Devices are found by full name, partial name, or type (headphones, headset, speakers, monitor/HDMI, microphone, based on Windows form factor). Disconnected or inactive devices cannot be selected; Kira reports when a device is registered but disconnected.

## Known errors and messages

The implementation reports the actual cause when an output/input device is inactive, a device is disconnected during an operation, access is denied, Windows Audio is stopped, a device has no software volume control (some HDMI/S/PDIF devices), an application has no audio session, a session closes during the operation, or `Add-Type` is blocked by AppLocker or Constrained Language Mode. It does not report an unverified operation as successful.

## Limitations

- **Not tested in the original development note:** no tests (old or new) were run and the C# script was not compiled in that environment; only static review and Python syntax checks were performed. The first run on real Windows is the actual runtime test. If script compilation fails, the tool returns the `Add-Type` error details without changing anything.
- Each PowerShell invocation and C# compilation takes about 1–3 seconds.
- Volume/mute control applies only to the **default output**. Microphone volume or mute is not implemented; input devices can only be listed or selected as the default.
- Per-app volume applies to sessions for active output devices. An application that has not played audio may not yet appear in Windows Volume Mixer. All sessions of a multi-session application (such as a browser) change together. A session created later is not affected.
- Per-application output routing (Windows “App volume and device preferences”) is not supported.
- Game detection is heuristic and based on installation path. A game installed elsewhere may not be marked; name it explicitly.
- `IPolicyConfig` is not a public Windows API and may change in a future Windows version.
- The Journal is in memory and is cleared when the application closes, like the rest of this layer.


---

# Source: `docs/EMOTIONAL_RUNTIME.md`

# Kira Emotional Runtime Architecture

## Design principle

The emotional engine is independent of Providers and language models. A model may suggest an emotion for a reply using a tag, but Kira itself computes persistent state, intensity, decay, relationship, and memory.

## Layers

- **Emotion:** momentary and persistent emotions with intensity from 0 to 100 and independent gradual decay.
- **Behavior:** the style used to express a reply, such as playful, teasing, gentle, quiet, stubborn, and focused. Behavior is not the same as emotion.
- **Energy:** conversational capacity, interaction cost, and recovery while idle.
- **Relationship:** trust, closeness, familiarity, comfort, and tension. Changes are small and gradual; the system is not designed to punish the user or create dependency.
- **Emotional memory:** stores only events with a strong emotional signal; a short event history is kept separately.
- **Events:** application and avatar events are sent to the Runtime independently of Route or Provider.
- **Director/Avatar:** EmotionDirector remains responsible for frame-by-frame animation. Runtime supplies persistent state, and the avatar reacts to its snapshot.

## Persistence and compatibility

The new file is `kira_emotional_state.json` in DATA_DIR. On first use, the older `kira_mood.json` state is imported conservatively. The legacy file is neither deleted nor overwritten.

## Contracts

- No API keys or sensitive information are stored in emotional memory.
- Runtime failure must not stop chat.
- Strict mode adds no emotional context to the prompt.
- Emotion combinations and conflicts are read from the shared Emotion Library used by the Avatar Engine.
- Route Manager and Providers have no direct authority to change the character.

## Emotional continuity across a conversation

- The latest user message is passed to the current Runtime so that emotional memories relevant to the topic can be retrieved.
- When a topic is known, a memory with no topical overlap is not added to the prompt. Without a query, the previous importance/recency behavior is retained.
- Kira's reply and its emotion tag are passed to Runtime; only replies with strongly negative emotion are recorded as emotional memories.
- The structured snapshot is the source of truth for state, energy, and behavior in the prompt. The older guidance is only supplementary description and situational signal, preventing contradictory duplicate snapshots.
- An emotion tag at the start of a stream changes only the avatar's current emotional presentation. The completed reply is recorded only after the stream finishes.
- Intentional stop or generation failure clears the reply-start event and incomplete emotion. The failure event still receives its own error reaction.

## Current limitations

User-state detection is still primarily based on local rules and text, not deep multimodal analysis. Relationship and energy are lightweight configurable models, not claims of human psychological simulation. A settings panel exposing every layer and dedicated animations for every emotion are future work.

- Incomplete, cancelled, or interrupted messages do not train character or emotional memory. Fixed local replies do not change voice or mood.
- Emotional memories include speaker provenance. A query with no effective tokens retrieves nothing, and memories are excluded after their retention period.
- Corrupt memory records are validated at load time; mood update errors are logged.
- Corruption in one JSON section (emotion, behavior, relationship, traits, or feedback) does not reset other healthy sections. Future timestamps are clamped to the current time.
- Assistant messages train memory and mood only when complete and when observation has not been disabled.
- Assistant-message observation is enabled only for complete status. The `save_message` path is tested to ensure the gate runs before memory is called. Cancelled/interrupted messages and local replies are excluded from memory training.
- Default retention is 45 days for user-interaction memories and 90 days for Kira reply emotion memories. Repeated reinforcement refreshes a memory's retention period.


---

# Source: `docs/EMOTIONAL_STATE.md`

# Kira Multi-layer Emotional System

## Purpose

Kira's emotional state is separate from her baseline personality and stable behavior. The system maintains three independent dimensions:

1. **Emotion / Mood:** dominant and accompanying emotions, with intensity from 0 to 100.
2. **Conversational Energy:** simulated conversational energy, independent of emotion and of the user's fatigue.
3. **Behavioral Disposition:** the way an emotion is expressed, such as playful, supportive, quiet, stubborn, or sulking.

This is a character simulation system; it does not claim biological state or genuine human emotion.

## Emotions

The current library has 26 IDs: the previous 24 plus `fearful` and `disgusted`. The reference list is in `kira/mood.py`; avatar reaction mappings are in `emotion_library/emotions.json`.

- Emotions are stored in `kira_mood.json` inside `DATA_DIR`.
- Emotion intensity has a 15-minute decay half-life.
- `playful` and `affectionate` have a minimum resting score so the baseline character does not become completely lifeless.
- Kira's own tagged replies also update the state.

## Conversational energy

- Initial value: 78/100.
- User-message cost: 0.55.
- Kira-reply cost: 0.35.
- Idle recovery: 0.0022 points per second, up to 100.

Levels: exhausted, tired, low, normal, active, and hyper. Energy affects reply rhythm and length only; it must not reduce accuracy or answer quality.

## Behavioral disposition

Behavioral disposition decays separately with a 40-minute half-life. Baseline behaviors include playful, affectionate, teasing, and sarcastic. Conversation events can strengthen or weaken quiet, protective, focused, sulking, stubborn, clingy, cheerful, reserved, flirty, and tsundere.

Examples:

- User expresses distress: quiet + affectionate + protective.
- User jokes: playful + teasing.
- User apologizes: affectionate increases; sulking/stubborn decreases.
- User mentions something jealousy-inducing: sulking + clingy + stubborn.

Behaviors are not absolute commands. They are independent scores interpreted together with active emotions.

## Code interfaces

- `on_user_message(text, now)`: updates user-message events, behavior, and energy.
- `on_reply(emotions, intensity, now)`: stores Kira's tagged reply emotion and behavioral disposition.
- `current(now)`: returns a snapshot compatible with the previous API, plus `secondary_emotions`, `energy`, `energy_label`, `behaviors`, and `dominant_behavior`.
- `build_block(mode_name)`: builds shared system-prompt context for all Providers. Strict mode reveals no mood data; task mode adds only the context important to response style.

## Compatibility and tests

Legacy `kira_mood.json` files containing only `scores` are still read; new fields receive defaults. No Route Manager or Provider selection behavior is changed.

Tests:

```text
python -m unittest discover -s tests -p "test_mood.py"
```


---

# Source: `docs/EMOTION_DRIVEN_TTS.md`

# Emotion-driven Persian TTS

Kira's emotional engine already resolves the active reply emotion and intensity. This layer carries that metadata into the actual Piper synthesis path.

## Delivery pipeline

1. The reply parser removes the private emotion tag and keeps its emotion IDs/intensity.
2. The runtime forwards that metadata to Speaker before the first eligible streamed sentence is synthesized.
3. A bounded prosody profile is resolved for each emotion. A secondary emotion contributes a small blend; intensity interpolates from neutral.
4. Piper receives native length_scale, noise_scale and noise_w_scale parameters.
5. Comma/semicolon clauses are synthesized separately and joined with real, emotion-scaled silence. Inter-sentence silence is prepended to the next sentence, so a live stream never leaves an artificial pause after its final sentence.
6. PCM gain is adjusted subtly. A small pitch shift is attempted through ffmpeg when available; if ffmpeg is absent or fails, synthesis remains valid and only pitch adjustment is skipped.
7. The finished WAV is validated and cached. Cache identity includes model/sidecar signature, text, emotion profile and speed so a neutral clip cannot be reused for a sad or excited reply.

## Emotion profile intent

- Sad, lonely, disappointed and guilty: slower, softer, lower variation, longer pauses.
- Excited, laughing and surprised: faster, slightly brighter, more variation and shorter pauses.
- Calm, content and relieved: measured delivery and longer breathing room.
- Angry, frustrated and annoyed: firmer, clipped timing without extreme loudness.
- Affectionate, warm, grateful and protective: gentle, close delivery.
- Curious, confused and thinking: measured but lightly varied delivery.
- Shy, embarrassed and tsundere: slower, softer and slightly hesitant.

All 37 emotion IDs in EmotionalRuntime have an explicit profile. Values are conservative starting points; final tuning requires listening to the Mana voice on the target PC.

## Persian text preparation

The Persian TTS quality branch's normalization is retained: Arabic/Persian letter normalization, ZWNJ and punctuation cleanup, common technical-name pronunciation, and optional ezafe processing. This layer also spells out Persian-context integers/decimals and Jalali dates (e.g. 1405/08/28) before phonemization. Latin-only text and version-like Latin identifiers are left untouched.

## Medium vs low model benchmark

The bundled Mana voice is fa_IR-mana-medium.onnx; this repository does not currently bundle a verified Mana low model. The benchmark script compares any installed ONNX voices without changing the selected voice:

    python scripts/benchmark_piper_voices.py --models "path/to/medium.onnx" "path/to/low.onnx"

Compare median synthesis time and real-time factor (RTF). RTF below 1.0 means synthesis is faster than playback. Do not switch models solely on file size; listen to the same Persian samples and compare intelligibility and naturalness.

## Validation

Focused tests cover all emotion IDs, parameter bounds, emotion blending, comma/sentence silence, WAV assembly, gain, optional ffmpeg fallback, number/date expansion and Piper parameter forwarding. The test workflow also runs existing voice/TTS regression suites, Ruff and py_compile.


---

# Source: `docs/GEMINI_LIVE.md`

# Gemini Live Voice Conversation in Kira

## Runtime architecture

Gemini Live is the default voice-conversation mode. Kira sends microphone audio as mono 16 kHz PCM directly to the Live model's WebSocket session and plays received mono 24 kHz PCM directly through the selected output device. Qwen3-ASR, Whisper, and Piper are not used on this path.

If the connection, session, or audio device fails, Live audio streams are released first. If the fallback option is enabled, the local listener is then started. The fallback uses Kira's existing local pipeline:

```text
Microphone → Qwen3-ASR / Whisper → Chat model → Piper
```

Selecting **Local** as the primary voice engine is also available in Voice settings.

## Setup

1. Register a valid Google AI Studio API key in Connections.
2. Open Voice settings and select that same Google connection in the Google key list.
3. Choose a Gemini Live model. The default is `gemini-3.8-live`.
4. Keep automatic fallback to local STT/TTS enabled.
5. Start with the microphone button on the main page. It starts the configured primary engine. The button on the Voice page controls the same session.

The Google key is read from the existing Connections settings; Voice does not store a separate key.

## Supported Live models

The Voice model selector exposes these current Google Live API model IDs:

- `gemini-3.8-live` — default and Google's recommended model for new production work.
- `gemini-3.8-live-extended-thinking` — deeper reasoning variant.
- `gemini-3.1-flash-live-preview` — legacy preview audio-to-audio option; Kira omits proactive-audio configuration because this model does not support it. Google recommends 3.8 for new production workloads.
- `gemini-2.5-flash-native-audio-preview-12-2025` — native-audio alternative with a different speech style. Google's current earliest shutdown date is March 31, 2027, so plan to migrate to 3.8 before then.

Gemini 1.5 is retired. The old `gemini-2.0-flash-live-001` Live endpoint shut down on December 9, 2025; neither old generation is offered as a selectable model. See Google's [Live API model guide](https://ai.google.dev/gemini-api/docs/live-api) and [model deprecation schedule](https://ai.google.dev/gemini-api/docs/deprecations).

## Main-page status

- **Connecting · Gemini Live:** a session is being established.
- **Live voice conversation · Gemini:** two-way audio is going directly through Gemini.
- **Fallback · STT + Piper:** the Live session has disconnected and the local pipeline is active.
- **Microphone off:** no audio input is active.

Input/output transcripts are added to conversation history only when session transcription is available and enabled. These transcripts are not the primary audio-processing path.

## Audio notes

- Headphones are recommended to prevent Kira's speaker output from being picked up by the microphone.
- Live sends audio at 16 kHz and receives audio at 24 kHz.
- The selected Voice input/output device is respected. If the selected device is no longer connected, the system default is used.
- If the Gemini SDK or connection is unavailable, Kira switches to the local fallback rather than waiting for cloud STT.
- The `google-genai` package must be installed for Gemini Live; the main Kira installation obtains it from `requirements.txt`.

## Live monitor imagery and visual companion (Task 3)

- The same Gemini Live session that receives microphone audio and plays the audio reply also receives JPEG frames as live visual input. No second voice session or second STT/TTS path is created.
- Live Desktop Vision sends the selected monitor. In automatic mode, this is the monitor containing the foreground window. Game Mode follows the monitor containing the active game window.
- Frames can be sent only while a Gemini Live conversation is connected and the user has manually enabled Live Desktop Vision or Game Mode. Starting voice alone does not capture the screen.
- Frames are sent only after a meaningful visual change and at a maximum rate of one frame per second. The queue keeps only the latest frame in RAM; older frames are discarded. Image data is not written to disk.
- Each frame is checked against the foreground window's HWND/PID and privacy policy before and after capture. A blocked, unknown, or changed window clears pending frames.
- Stopping Gemini Live, disabling the Vision source, or rejecting the privacy policy clears pending frames. The image is not attached to ordinary chat requests.
- The model should use frames actually received as visual conversation context, must not guess about windows outside the selected monitor, and should respond briefly only when an observation is useful.
- Current limitation: 1 FPS is sampled live visual input, not continuous video at the game's frame rate. The selected model/account must also support image input in Gemini Live.


---

# Source: `docs/LOCAL_VOICE.md`

# Local Voice Engines

All local voice input and output is processed on the user's machine. Microphone audio and TTS text are not sent to Google, Edge, Windows SAPI, or cloud Providers by the local voice path.

- **Primary STT:** Qwen3-ASR 0.6B, running locally.
- **Fallback STT:** faster-whisper, running locally.
- **TTS:** Piper ONNX with the Mana Persian voice or a selected ONNX file. Speech speed uses Piper's native `length_scale`, so changing speed does not manipulate the sample rate or pitch.
- **Persian TTS preprocessing:** a quantized ALBERT model detects ezafe and inserts the appropriate kasra marker before Piper phonemization. It runs locally on CPU using ONNX Runtime.
- **Playback:** uses the selected Windows output device. This plays a local WAV file; it is not a Windows speech engine.

## Installation and preparation

For a fresh installation, run `install.bat`. The installer:

- Installs audio capture/playback dependencies.
- Installs Qwen3-ASR, faster-whisper, and Piper.
- Downloads the Qwen model and Persian Piper voice and prepares them for local use.

To install or repair only the voice engines in an existing environment:

```powershell
.venv\Scripts\python.exe scripts\setup_local_voice.py --install --prepare-models
```

The first download of packages and model weights requires internet access. After the models are prepared, recognition and synthesis run on the local computer. Model weights and caches are stored in Kira's persistent data directory, not in the application's temporary folder.

When local Piper TTS is enabled (the default), Kira also checks and prepares the Piper runtime and the default Mana Persian voice automatically in a background worker at startup. If speech is requested before that setup finishes, the first synthesis worker installs the missing Piper runtime and continues with the selected/default voice. The first-time package/model download requires internet access; subsequent synthesis is local. An explicitly disabled local TTS setting is respected.

The ALBERT model (`abreza/persian-ezafe-albert`) downloads its quantized version to the same Hugging Face cache during the first local voice warmup. Ezafe detection is then fully offline and CPU-based. Set `KIRA_TTS_EZAFE=0` to disable this preprocessing. If the model is missing or ALBERT fails, the original text is passed to Piper unchanged.

## Engine selection and testing

In the **Voice and Microphone** tab:

- Choose the language and local fallback Whisper model.
- Configure microphone sensitivity, input microphone, and output speaker.
- Enable or disable Qwen3-ASR and Piper independently in **Local Models**.
- Use **Test STT** and **Test TTS** to test each path.

## Failure behavior

- If Qwen3-ASR is unavailable or returns empty text, Kira falls back only to local faster-whisper.
- If local Whisper is not installed or ready, an explicit error is shown; no online service is substituted.
- If Piper is not ready or does not create a valid WAV, speech playback stops with an error. No cloud voice, Edge, or SAPI fallback is used.

Chat models (Ollama or API Providers) are independent of this voice path. Using an API for chat does not mean microphone audio or TTS text is sent to that Provider.


---

# Source: `docs/VOICE_ROUTE.md`

# Voice and Route Settings

## 1. Speech input and output

All speech recognition and speech synthesis use local engines only:

- **Input/STT:** local Qwen3-ASR first; local faster-whisper if the primary engine is not ready or returns empty output.
- **Output/TTS:** local Piper and a WAV file generated on the same computer.
- **Microphone:** recording through sounddevice and the selected input device.
- **Speaker/headphones:** local WAV playback through the selected output device.
- Speech speed, output volume, microphone gain, and input sensitivity are independent settings.

There is no Edge TTS, Windows SAPI, Google Speech Recognition, or Cloud Voice path for this local voice pipeline. If a local engine is not ready, the app shows an error and does not switch to an online service.

## 2. Route is only for chat models

Route Manager selects the conversation model:

- Local Ollama models.
- Chat API Providers added by the user.

Adding or validating an API key checks only chat capability; no test STT/TTS request is sent. Enabling a cloud Provider for chat does not change the voice path.

## 3. Application separation

- Voice engines only convert speech to text or text to WAV.
- The Chat Router only selects the response-generation model.
- Memory and character behavior remain independent of STT/TTS engines.
- Audio models can be loaded once and kept in memory for subsequent messages.


---

# Source: `docs/SENTENCE_SPEECH.md`

# Sentence-by-Sentence Speech

## What changed

- Replies are split into short sentences by `kira/speech_split.py` (Persian, English, and Japanese). Decimal numbers, URLs, and abbreviations such as `Dr.` do not split a sentence. Very short sentences are joined to the next one. A very long string without a period is split at a comma or space; the first segment may be split earlier at a comma.
- `Speaker` in `voice.py` owns one **Session** for each reply. A worker synthesizes sentences in order, prefetching at most two sentences ahead of the sentence being played (`PREFETCH`). Playback continues as soon as the next sentence is ready.
- `started`, `finished`, and `level` signals are emitted only once for the whole reply. Microphone behavior and Barge-in remain unchanged.
- Every sentence is synthesized only with local Piper. If the Piper model is not ready or WAV generation fails, an error is shown; audio is not redirected to Cloud, Edge, or a Windows speech engine.
- Sentence speech uses the selected local Piper model. This version does not automatically select an online/cloud voice based on language.

## Start speaking while the reply is still being generated

The **Start speech from the first complete sentence** setting is enabled by default. `main.py` sends cleaned response text to `Speaker.stream_text` as it arrives; only complete sentences are spoken. Stop, Barge-in, a new message, or an audio-device change cancels the remainder of that reply. Playback does not restart from the middle.

## True audio-byte streaming (not implemented)

The implementation synthesizes and plays sentence by sentence. It does not yet stream audio bytes within an individual sentence. Options and risks are recorded in the handoff report.


---

# Source: `docs/VISION.md`

# Live Game and Desktop Vision in Kira

## Perception Engine and DesktopContext — Task 2

- `ActiveWindowProbe` obtains foreground-window metadata from the existing Win32 adapter and normalizes its identity. Only an active, permitted window is processed.
- `ChangeDetector` keeps a small grayscale image sample in RAM. OCR runs only after a meaningful change in an allowed window; raw frames are not stored to build Context.
- `OcrEngine` is a replaceable contract. The Tesseract implementation works only when Pillow, pytesseract, the Tesseract engine, and language data are already installed. No package or language file is downloaded or installed automatically.
- OCR output contains bounded text, language, and confidence. Missing engine/language data or an OCR error leaves the text empty and does not stop Capture or Chat.
- `DesktopContext` is held in RAM and includes the active application/window title, foreground duration, visible text, and up to 12 recent events. The summary sent to the model is capped at 2,000 characters and is not persisted to disk.
- OCR text is accepted only after the identity of the same window is revalidated. Entering a blocked or unknown window clears prior OCR text and window metadata. Full titles and OCR text are not included in vision_trace.
- Desktop OCR can be disabled with `desktop_vision_ocr_enabled`. Game Mode OCR is controlled by `vision_ocr_in_game_mode` and is off by default so it does not compete with the game.
- Ordinary chat receives the DesktopContext summary instead of automatically attaching raw frames. Images are sent from a user-selected attachment or manual capture; independent Vision analysis and FrameGate continue separately.
- Trace records summary-build time, OCR time, character count, and confidence to measure real cost on the target hardware. These values are not a substitute for a real benchmark.

## Behavior

Vision may capture and analyze frames only after Game Mode is manually enabled and a foreground game window is detected. Both Story Mode and Competitive Safe allow read-only visual analysis; Competitive Safe still blocks game-audio monitoring and input/desktop control.

Explicit Persian/English chat commands may also enable, disable, or report Game Mode. They are connected directly to the real controller; the model does not guess the current status. The LIVE GAME VISION STATUS in each request's Context indicates whether a frame was actually attached to that specific model request. Game Mode being on does not by itself mean the model has seen an image.

Three modes are available from the 🎮 menu:

| Mode | Analysis interval | Target size | JPEG quality |
|---|---:|---:|---:|
| Economy | 5 seconds | Up to 854×480 | 62 |
| Smart | 1 second | Up to 960×540 | 66 |
| Fast | 0.5 seconds | Up to 1280×720 | 70 |

Economy is the default. These intervals control the **model analysis request rate**, not screen-capture FPS; not every display frame is sent to the model.

## Processing path

1. GameModeMonitor first captures the display output through DXcam using DXGI Desktop Duplication and crops the game window. If DXGI is unavailable or returns no frame, it tries the Windows Graphics Capture backend. If DXcam cannot be used, the older Qt path (`QScreen.grabWindow`) remains as a fallback. The final image is resized to the configured limit.
2. FrameGate limits the analysis rate and removes duplicate frames.
3. The image is converted to JPEG and sent through Kira's existing attachment path.
4. VisionAnalysisWorker runs the analysis outside the UI thread through HybridRouter.
5. If the previous analysis is still running, new frames are not accumulated for that request; the next cycle captures the newest image.
6. The result enters the conversation only while Game Mode and Vision permission remain enabled.

## Windows capture path

- DXcam, under the MIT license, is installed only on Windows. The DXGI path has priority for Direct3D and fullscreen games.
- The Windows Graphics Capture backend is tried only when DXGI fails or is unavailable. If DXcam is absent or both backends fail, the app falls back to Qt.
- BGRA frames are converted directly to QImage; OpenCV is not required for this path.
- The capture rectangle is computed from foreground-window coordinates and constrained to output dimensions. The size sent to the model remains subject to Vision policy.
- The current DXcam implementation uses the primary Windows output. Capturing a game on a secondary monitor still needs explicit DXGI-output mapping and must be tested separately with multiple monitors.
- Performance figures in the DXcam project README are that project's own benchmarks, not Kira benchmarks.

## Model compatibility

Image analysis requires a model that supports image input (multimodal/vision). HybridRouter attaches the image in a standard format; a text-only model cannot analyze its content, and a Provider error is shown clearly. Actual vision support for the installed Ollama model must be verified at runtime; a model name alone does not guarantee image support.

## Resources and safety

- Image processing and model requests run on a background thread.
- At most one Vision analysis is active at a time.
- No video is saved or uploaded continuously; only sampled frames are sent for analysis.
- Competitive Safe does not change game-access or system-control restrictions.
- Local OCR is optional and independent of the Vision model; no engine or dependency is installed automatically.
- FrameGate keeps counters and the latency of the latest analysis.

## Model-routing completion and safe cancellation

- Automatic image analysis uses only a Route whose model is known to support Vision or whose Provider configuration has `vision_enabled: true`. Unknown models are deliberately not selected for images.
- For a custom OpenAI-compatible Provider, set `vision_enabled` only when the model actually accepts image input.
- Ollama capability detection is cached separately for each server address and model name. Temporary errors or a stopped server are not cached as permanent lack of model capability; embedding models are not misidentified as Vision models.
- Disabling Game Mode or actually exiting the application cancels active Vision requests and closes their HTTP connection.
- Ordinary messages do not automatically attach live raw frames; the DesktopContext summary is included in model Context. Images are sent only from a user attachment or manual capture.
- Commands such as “enable Game Mode”, “disable Game Mode”, and “Game Mode status” run deterministically. Questions about screen visibility receive the real capture Context: the model may describe the game only when a frame was attached to that request.
- Desktop OCR uses the replaceable OcrEngine. Tesseract and the `fas`/`eng` language data must already be installed. Without the engine or language data, OCR text is empty. Game Mode has no local OCR by default and can enable it with `vision_ocr_in_game_mode`.
- Local OCR rejects images above 15 megapixels or payloads above 12 MB and gives Tesseract at most 3 seconds.
- Switching from Story to Competitive Safe immediately stops capture and cancels an active Vision analysis; merely hiding the result is insufficient because an image must not be sent after permission is revoked.
- Entering Competitive Safe also revokes pending grants and stops local/Agent tasks and an active Ai1 Code command.
- Running tasks are cancelled only when entering the safe profile. Reapplying the same profile does not unnecessarily interrupt permitted web research.
- Fixed desktop shortcuts and browser launching are also blocked in this profile; disabling Tools mode is not a way to bypass restrictions.
- Ai1 Code cancellation is scoped to the same Session so another active tab does not have its Busy state or message queue changed.
- When Capture permission is revoked, scheduling and the previous frame fingerprint are reset so that re-enabling does not inherit the old sampling delay or suppress a duplicate result.
- When the game window leaves the foreground, the previous capture target is cleared. Disabling Game Mode also clears the stored window so an old game cannot be captured again.
- The foreground window is rechecked before every sample; the game-detection timer alone is insufficient to prevent background-window capture.
- Automatic background analysis uses the streaming path so Stop and profile changes can interrupt the active HTTP connection. A cancelled request does not add a partial result to chat.
- The Worker passes cancellation as a separate Event to the Router. If cancellation occurs during model detection or before a connection starts, the request is never sent to the Provider.
- Router checks the cancellation Event at the beginning, before Provider creation, and while reading the stream; clearing internal Stop state cannot reactivate a cancelled Event.
- The image-upload body also checks the cancellation Event for each chunk; cancellation during upload stops reading further image chunks.
- An image attached to an ordinary message selects the Vision Route after turn role selection. Vision scope is nested inside the role scope so the Vision model preference is not overwritten.
- Background analysis results are delivered to the character Session that initiated Capture. If another tab becomes active while analysis is running, the result is not inserted into the wrong character's conversation. A new message for the same Session remains queued until the cancelled Vision task finishes.
- SessionRelay delivers the result and drains the queue so background-thread signals reach the correct tab and no new message starts after the window closes.
- Queue dispatch after window closure is guarded; a late callback cannot create a new thread or request after shutdown.
- If the user sends a message during background analysis, analysis is cancelled and the message is queued for that Session. The voice-input flag is preserved with the queued message.
- Independent tests exist for Route selection, cancellation after profile change, frame-rate limits, duplicate-frame removal, one-frame queue behavior, and OCR error handling.

## Live Desktop Vision with Gemini Live (Task 3)

When Gemini Live voice conversation and a manually enabled visual source are active at the same time, the Vision controller captures the selected monitor (or the foreground window's monitor in automatic mode), creates a JPEG frame, and sends it to the same voice session. Sending is limited to one frame per second and occurs only after a meaningful change. This path is independent of cloud analysis for ordinary chat and may send live images to the Live session while an ordinary chat response is busy.

The privacy policy is rechecked against the foreground window identity. An image is sent only when HWND/PID and source permission are verified. Disabling Live Desktop Vision or Game Mode, stopping the conversation, or detecting a blocked window clears pending frames. Images are held in memory only and are not automatically added to conversation history or user files.

This capability provides the model with visible content from that monitor only; it does not grant access to other monitors. 1 FPS is not continuous 30/60 FPS video.


## Vision runtime responsibility boundaries (Task 14)

The Vision window controller is a Qt adapter. It translates UI actions and timer
ticks into service calls, publishes status, and supplies the Qt image codec and
worker factory. It no longer owns capture policy, Live-session policy, frame-route
admission, queue cancellation, or worker dispatch.

- ChatAttachmentController remains the sole owner of pre-send attachment loading,
  cancellation, tile lifetime, and attachment payloads. The Vision controller
  keeps only file-picker, drag/drop, upload-status, and compatibility entry points.
- VisionCaptureService owns Game/Desktop/explicit-window capture decisions,
  monitor selection inputs, privacy checks, and conversion of capture-adapter
  results to the stable CaptureResult contract.
- VisionAnalysisCoordinator owns per-session route selection, JPEG/frame-job
  admission, queued-job dispatch, worker start/cancel, and frame-budget release
  or commit. It imports no Qt module. Worker creation and session-relay binding
  are supplied through the explicit VisionWorkerContract.
- LiveSessionManager owns Live frame budgets, foreground/privacy revalidation,
  monitor identity, change selection, transport admission, and reservation
  commit/release. Its transport and frame codec are injected interfaces.
- QtVisionFrameCodec is the UI-side QImage/QBuffer adapter. VisionAnalysisWorker
  emits its result with the immutable FrameContext and does not retain a
  MainWindow/controller reference.

A frame is committed to the Live selector only after the transport accepts it.
A routed frame reservation is released on blocked, stale, unchanged, failed
encoding, rejected queue, or rejected transport paths. Session cancellation
invalidates its generation before requesting worker cancellation, so late
results cannot become current again. During window shutdown, each session is
cancelled through the same coordinator before the Vision services are disposed.


## Perception/OCR runtime ownership (Task 14)

PerceptionApplicationService owns local perception policy, active-window validation,
change detection, OCR request identity, cancellation generations, result validation,
and applying OCR to the bounded desktop context. It has no Qt imports.

PerceptionWorkerController is the Qt adapter only: it encodes the QImage sample/JPEG,
creates the cancellable TaskWorker, forwards result/finished signals, and schedules
QObject deletion. The Vision MainWindow controller only delegates frame, cancel and
shutdown calls; the old perception state fields have been removed from MainWindow state.

Each OCR job carries a stable frame fingerprint and generation. Results are applied
only after source, privacy and complete window identity are revalidated. Cancellation
invalidates the generation before stopping the worker, preventing late OCR from
repopulating cleared or superseded desktop context.

PerceptionEngine now forwards source_frame_id through the replaceable OCR engine
contract. This fixes the previous signature mismatch where the runtime passed that
keyword to PerceptionEngine.recognize although the method did not accept it.


---

# Source: `docs/LIVE_DESKTOP_VISION.md`

# Eye Mode — Desktop Observation and Understanding Guide

## Overview

Eye Mode is Kira's unified screen-observation capability. When explicitly enabled, Kira periodically samples the selected monitor and builds a bounded context from visible content, the foreground window, visual changes, and (when local OCR is enabled) readable on-screen text. It applies to the whole desktop, not just games.

Eye Mode has two related consumers:

1. **Desktop Context for ordinary chat:** a bounded text summary of desktop state is included in conversation context.
2. **Gemini Live:** when a Live voice session is active and the visual source is permitted, changed JPEG samples are sent to that same session through the capture path.

## Behavior and sampling rate

- Capture occurs only after the user explicitly enables Eye Mode.
- The selected monitor is used. In automatic mode, Kira uses the monitor associated with the foreground window.
- The Perception path detects meaningful changes and runs OCR only when needed.
- Gemini Live receives at most one frame per second, and its send queue keeps only the latest frame.
- This is not continuous 30/60 FPS video, and Kira does not see every monitor frame.
- Ordinary chat does not automatically attach raw screenshots; it uses the text summary from DesktopContext. Raw images are sent to Gemini Live only while a Live session and the visual source are active.

## Screen-information freshness

DesktopContext labels the latest observation as follows:

| Label | Age of latest observation | Usage |
|---|---:|---|
| Fresh | Up to 15 seconds | May be described as the currently observed state. |
| Recent | More than 15 and up to 60 seconds | May be described only as the latest recorded observation, not a guarantee of the current state. |
| Stale | More than 60 seconds | Must not be described as the current screen state. |
| Unknown | Invalid or unknown timestamp | Do not claim that the observation is current. |

Previous observations are separated as visual history and must not be combined with current state. Kira should not narrate when an image was seen unless it matters; when data is old, uncertainty must be explicit.

## Privacy and lifecycle

- Foreground window/process identity and allow/block rules are checked again before and after capture.
- If a window is blocked or unknown, sensitive text context and current active context are cleared.
- Raw frames and OCR text are not saved to log files or a database. DesktopContext is RAM-only and capped at 2,000 characters.
- Disabling Eye Mode, disabling the visual source, or failing the privacy policy must stop capture and clear queued frames and current visual state.
- OCR is optional and local; no language package or data is installed automatically. OCR is off by default in Game Mode.

## Local OCR runtime setup and lifecycle

The installer treats OCR as an optional capability. It installs the Python packages listed in requirements-ocr.txt, then runs python -m kira.vision_ocr --status. It does not silently install the native Tesseract executable or trained language files. An incomplete OCR setup is reported as degraded and does not disable screen capture, Perception events, DesktopContext, or other Vision paths.

The default language policy requires both Persian (fas) and English (eng). A runtime is not Ready while any configured required language is missing. The lifecycle is explicit:

- Installed: one or more OCR components were discovered, but the complete runtime has not been validated.
- Available: Python bindings, the native executable, its version, and every required language were validated; initialization has not completed yet.
- Ready: validation succeeded and the adapter initialized successfully.
- Degraded: a required component, executable, language file, validation step, or initialization step is unavailable.
- NotInstalled: no OCR component could be discovered.

Native paths are read centrally from kira.config. Set KIRA_TESSERACT_CMD to the full executable path when Tesseract is not on PATH. Set KIRA_TESSDATA_DIR to the directory containing the required .traineddata files when the default data directory cannot be discovered. TESSERACT_CMD and TESSDATA_PREFIX are accepted as standard fallbacks. Run python -m kira.vision_ocr --status to validate and initialize the selected OCR adapter; a non-zero exit code means OCR is not Ready.

Discovery and validation are cached briefly, not indefinitely. Initialization is lazy and occurs only when an OCR job is executed. Shutdown releases Python adapter resources after any active worker has completed. Adapter failures include engine, language, failure stage, cause, and a bounded message; they do not stop the rest of Vision.

## Architecture components

- **DesktopCaptureService:** monitor capture and HWND/PID revalidation.
- **PerceptionEngine:** foreground-window normalization, change detection, and Perception event creation.
- **OcrEngine / `vision_ocr.py`:** replaceable OCR contract and optional Tesseract implementation.
- **DesktopContext:** bounded RAM-only context, deduplication, and freshness labels.
- **AttachmentsVisionController:** opt-in, monitor selection, privacy policy, change sampling, and JPEG creation.
- **RuntimeVoiceMixin:** narrow bridge for Gemini Live readiness, frame sending, and queue clearing.
- **GeminiLiveWorker:** one-frame queue and synchronized audio/visual transport.

## Limitations and verification status

- OCR quality depends on installed language data, text clarity, and screen content.
- Gemini Live image support depends on the selected model and Provider.
- Multi-monitor capture, CPU/RAM behavior, latency, audio/video synchronization, and actual Windows behavior must be checked on the target device.
- Regression tests exist in the repository, but the presence of a test does not mean it has passed. Until tests are executed and the feature is accepted on Windows, these items are not runtime-verified.

## Related files

- `kira/perception/`
- `kira/app/desktop_context.py`
- `kira/vision_ocr.py`
- `kira/ui/main_window_attachments_vision.py`
- `kira/voice.py`
- `tests/test_desktop_context.py`
- `tests/test_perception_engine.py`
- `tests/test_vision_ocr.py`


---

# Source: `docs/TOOLS.md`

# Computer Awareness and Tool System (Stage 1)

> Multi-step planning, automatic execution, and task management are built on this foundation; see `docs/AGENT.md`.

Kira can read live Windows information and execute controlled tools. The model has no unrestricted shell.

## How it works

1. In `auto` mode, the model decides during the main request whether the message is ordinary conversation or needs a tool. When a message has no recognized task signal, the model receives only a compact **capability list** (tool names in a few lines, without parameters). Ordinary conversation can finish in that one small call. If the work needs the PC or internet, using any wording—even unfamiliar wording—the model emits an internal `use_tools` block and is run again in the same turn with the full catalog and Planner. The user never sees this block, and nothing executes during the first stage. The Planner can see local and read-only web tool catalogs (desktop, applications, files, system, audio, and web) so new or unfamiliar requests are not missed because of unknown keywords. Web rules still allow search only on explicit user request. External MCP/Agent tools are added only when explicitly named in the request.
2. If a tool is required, the model writes one block such as `<kira_tool>{"tool":"get_datetime","args":{}}</kira_tool>`. The user does not see the block.
3. The application executes the tool and returns the **actual result** to the model. Kira writes the final answer in her usual voice. Up to four consecutive tool rounds may be used.
4. The text protocol works with all Providers and local models; Function Calling is not required. The same call is not executed twice within one user message. If a tool fails, the actual error reaches the model and user. If the model fails after tool execution, the actual tool result is still shown to the user.

## Deterministic Fast Path

For exact, one-step commands, Kira uses a deterministic parser before calling the model. When a high-confidence exact match is found, it calls the tool directly and skips the model round trip.

Supported commands include time/date, Bluetooth, system volume, opening applications, system information, RAM/CPU/GPU/battery usage, disk space, network/local IP status, running-application list, and active window.

Fast Path is only a shortcut for request recognition. Tool execution still goes through **ToolRegistry** and all existing controls: Tools mode, permission level, Access Manager, and Competitive Safe restrictions. Sensitive operations, external tools, multi-request messages, and ambiguous wording do not enter Fast Path; they use the normal model route. The parser is not general semantic understanding; it accepts only precise, high-confidence patterns.

### Fast Path boundaries and completion status

Fast Path has five defined stages:

1. **Deterministic parser:** converts only one short, one-step, high-confidence request into a tool name and arguments. If there is no exact match, parser output is None.
2. **Expand bounded command coverage:** read-only system queries (specifications, resource usage, disks, network, and open windows) were added to the allowlist. This does not add free-form or chained commands.
3. **Harden dispatch:** complex decisions or continuing tasks take priority in Planner over Fast Path. The tool must exist in Registry, be internal and non-sensitive, and the parser category must match the actual tool and application.
4. **Test the real execution boundary:** tests cover ToolAgent → real ToolRegistry; success and rejection journal entries; changing `tools_mode` after planning; cancelling a pending plan with Competitive Safe; runtime security-guard rejection; and preventing repeated execution of the same call.
5. **Documentation and operational acceptance:** dispatch contract, safe execution path, test command, and Windows checklist are documented. Completing documentation is not runtime acceptance.

**Definitive rule:** Fast Path has no separate system-execution mechanism. It creates one bounded tool call; `ToolRegistry.execute()` is the final authority for validation, permission, execution guard, handler execution, and result recording. A security-state change after planning must therefore still take effect at execution time.

**Real-boundary test coverage (Stage 4):**

In `tests/test_fast_commands.py`, `FastPathRealRegistryBoundaryTests` uses the real `ToolRegistry` and `AccessManager`; only the model Router is stubbed so that any model call fails the test immediately. Coverage includes successful execution and journal recording, rejection after Tools mode is disabled, cancellation of a pending plan by Competitive Safe, runtime-guard rejection and journaling, and prevention of duplicate journal/execution when a cached result is returned. It also verifies that cache scope is limited to the same turn and the same request can execute on a later turn; cancellation before dispatch must create no journal entry. These are software-boundary integration tests, not a substitute for the full unittest suite or Windows runtime testing.

Focused test command:

```powershell
python -m unittest discover -s tests -p "test_fast_commands.py" -v
```

**Windows acceptance checklist:**

- A read-only command such as “What are my system specs?” must execute without a model call and return real data.
- An exact command such as “Set volume to 50 percent” must go through Registry and report the tool's actual result.
- Ambiguous or multi-step wording must not use Fast Path.
- Disabling tools or enabling Competitive Safe between Plan and Run must stop that Plan.
- The same call must not execute the handler twice in one turn.

Current status: focused tests and execution boundaries have been added to source, but until unittest and Windows runtime checks actually run, Fast Path is not runtime-accepted. GitHub Actions is not part of this acceptance criterion.

## Tools and permission levels

**Level 1 — Read-only (runs on user request)**

`get_datetime` (time, Gregorian/Solar Hijri date, time zone) · `get_system_info` (Windows version, language, CPU, RAM, GPU) · `get_resource_usage` (CPU, RAM, NVIDIA GPU, battery) · `get_disks` · `get_network_info` · `list_running_apps` · `get_active_window` · `find_app` · `list_allowed_folders` · `search_files` · `list_folder` · `file_info` · `read_file` (text/code/CSV/JSON, DOCX, PDF).

**Web tools (Level 1, read-only, explicit request required)**

`web_search` · `web_read` · `web_research` · `web_research_status`. Full guide and security rules: `docs/WEB_RESEARCH.md`.

**Level 2 — Ordinary operations**

`open_app` (Start Menu apps, Steam games/apps, installed Windows apps, Store apps, and a small set of fixed Windows utilities; activates an existing instance and reports the observed result — `docs/APP_LAUNCH.md`) · `open_path` (open a file with its default app or a folder in Explorer; **never** executes an application/script/shortcut) · `open_url` (HTTP/HTTPS only).

**Level 3 — Sensitive (always requires explicit confirmation)**

`delete_file` (one file only, to the Recycle Bin; reversible) · `move_file` (does not overwrite). The model does not execute these directly: Kira explains exactly what will happen and the user must type “Confirm” (or “Cancel”). Confirmation is valid for five minutes and applies to the stored arguments. Sending another message invalidates the previous request.

Installing/uninstalling applications, administrative commands, changing Windows settings, and shell execution are **not available** in this version.

## File access

- **Allowed:** the Windows user's Desktop, Documents, Downloads, Pictures, Videos, and Music folders (even when redirected to another drive or OneDrive), plus folders explicitly added by the user.
- **Always blocked:** Kira's own data folder (settings, keys, conversations), AppData, Windows and Program Files, `.ssh` and similar folders, and files/folders whose names resemble secrets/keys (`.env`, `*.pem`, `password`, and similar).
- Paths are fully resolved first; symlinks and `..` cannot escape the permitted roots.
- Keys and tokens that look like API keys are redacted before reaching the model.
- **Privacy note:** file content the user asks Kira to read is sent to the active model. With a cloud model, that means it is sent to that service. Use a local Ollama model for private files.

## Settings (in `settings.json` beside user data)

| Key | Default | Meaning |
|---|---|---|
| `tools_mode` | `auto` | `auto` lets the model decide when a tool is needed; `always` always exposes tools; `off` disables tools and retains only simple legacy shortcuts (Notepad, Calculator, etc.) |
| `tools_allowed_paths` | `[]` | Additional folders, for example `["D:\\Projects"]` |
| `tools_max_rounds` | `4` | Maximum tool rounds in one reply (1–6) |

## Memory

Tool results are **not** stored in conversation history or Kira's long-term memory. A few short notes (such as paths to files just found) are retained for up to 30 minutes in the current application run so the user can say “open the one you found” without repeating the entire request. They are cleared when the app closes. Only Kira's final answer is stored in conversation history as usual.

## Examples

- “What time is it?” → reads the Windows clock; it does not open the Clock app.
- “How much RAM is being used?” → reports current usage and available RAM.
- “Open Discord” → finds it in the Start Menu, launches or foregrounds it, and reports the observed result. If the name is ambiguous, Kira asks.
- “Find yesterday's PDF” → searches permitted folders and returns a list.
- “Delete this file” → asks for confirmation; after confirmation it goes to the Recycle Bin.

## Current limitations

- GPU utilization is available only for NVIDIA cards (using `nvidia-smi`); other cards report only the model name.
- “The app I'm using”: while talking to Kira, her own window is in the foreground; the highest other window in the window order is reported as a guess.
- `open_app` discovers Start Menu apps, Steam, Windows Installed Apps, and Store apps. Portable apps without installation metadata may not be found. Launch is reported only when a window/process is observed.
- File search has an 8-second and 40,000-item limit and reports when results may be incomplete. Scanned PDFs without text are not readable. PDF reading requires `pypdf`.
- Deletion is file-only, not folder deletion. Full Windows control, app installation/removal, autonomous permanent background operation, and Game Mode are deliberately not implemented; the architecture is ready for extensions (a new tool requires one function and one registration line in `kira/tools/builtin.py`).

## Developer map

`kira/tools/`:

- `registry.py`: tool definition, validation, and execution.
- `access.py`: file-path boundary.
- `sysinfo.py`, `fileops.py`, `apps.py`: tool implementations.
- `builtin.py`: tool registration.
- `protocol.py`: text protocol and stream filter.
- `agent.py`: tool loop on HybridRouter.

Every tool provides `json_schema()` so a native Function Calling adapter can be added later.

## Windows Bluetooth (`bluetooth_status` · `bluetooth_on` · `bluetooth_off`)

- **Implementation:** official Windows Runtime API (`Windows.Devices.Radios.Radio`: access, radio enumeration, `SetStateAsync`) through Windows PowerShell 5.1 and one **fixed** script. No user/model text is inserted into the script; only one of three fixed operations (read/On/Off) is selected. No additional package is required.
- **States:** on, off, disabled by the system (airplane mode/hardware switch), adapter not found, access error (`Let apps control radios` under Settings → Privacy), or unknown with the actual error cause. The `bthserv` service state is also reported.
- **Read-back verification:** after turning Bluetooth on/off, state is read again for up to 6 seconds. If the requested state is not reached, the tool returns failure with the real state and reason; it does not claim success. If it is already in the requested state, no change is made and that is reported.
- **Explicit request only:** state-changing tools have no input parameters and run only when the current user message mentions both Bluetooth and On/Off. Otherwise they are rejected, even if the model requests them. A short “do it” without mentioning Bluetooth is rejected.
- **Limitations:** Windows 10/11 with PowerShell 5.1 (`powershell.exe`) only. This API cannot override airplane mode, a hardware switch, or a disabled adapter in Device Manager. Device connection/pairing is not implemented. The original note says it was not tested on real Windows.
- **Examples:** “Turn Bluetooth on”, “Is my Bluetooth on?”, “Turn Bluetooth off”.

## Windows Audio (Audio Manager)

Volume, mute, per-app volume, device listing, and default input/output selection use the `audio_*` tools. Changes run only when explicitly requested in the same user message and are read back from Windows afterward. Guide: `docs/AUDIO_MANAGER.md`.

> **Central access control (T5-Core):** READ / CONTROL / FILE / ELEVATED / PROTECTED levels, confirmation bound to the same operation and arguments, explicit-intent guard, journal, and backends are documented in `docs/SYSTEM_ACCESS.md`.

## Replacement of word-based planning

The old method of counting verbs and language patterns to decide task complexity has been removed from the main execution path. `planner.assess()` remains only for compatibility with older callers and is not used for production decisions. Deciding whether a request needs a tool and constructing task steps happen through the model-driven Planner path. Exact one-step commands still use Fast Path.

## Semantic planning and evidence-based task evaluation

In automatic planning mode, requests with tool intent (except exact Fast Path commands) are not classified directly by verb counts or a per-task phrase list. The model sees the user's goal and the full local tool catalog and decides whether a simple answer is enough or a multi-step plan is needed. External MCP/Agent tools are still exposed only with explicit intent.

After each successful tool execution, a step first becomes **pending evaluation**, not **completed**. The model must compare the actual output with the goal and step completion condition and report the result in a structured block. A precise quotation from the actual tool output is required to confirm success, and code checks that the evidence is present. If the output only confirms that an input was sent or does not prove the final state, the model must mark the result uncertain, observe the state again, or change its plan. Pending-evaluation steps remain unconfirmed after restart and require fresh observation before an operation is repeated.

Fast Path is retained only for exact one-step commands. Permission levels, confirmation for sensitive operations, ToolRegistry, and Competitive Safe remain the final execution authority.

Each task plan stores not only a step title but also the final success criteria and an observable postcondition for every step. These criteria are persisted as task data and supplied to the model during later reviews, so success checking does not depend on a tool name or one particular verb.

After all tool steps finish, a separate final review checks the task's completion criteria. It must provide exact evidence from actual tool outputs for each criterion. Otherwise the task is not marked complete; the model must add an observation/action step or report the limitation explicitly. If the application closes mid-task, evidence that existed only in memory is not trusted and the current state must be observed again.

To validate the final goal, evidence is linked to each numbered success criterion; every quotation must appear exactly in a real tool output. External MCP/Agent tools stay hidden from the general planning catalog and are exposed only when the user explicitly mentions them in the request.


## Rust/Tauri runtime self-diagnostics (2026-12-15)

In the current Rust/Tauri desktop Chat path, Kira can inspect its own bounded diagnostic sources through the same read-only capability authorization and execution broker used by the other Chat tools. Before model inference, the Host performs a deterministic, intent-gated preflight for relevant requests: it reads only the small source set selected by the current message, through the same capability authorizer and execution broker, and inserts the actual tool outputs into the model context as evidence. The model may call the same tools again when it needs a fresh or more specific observation.

Available in-chat capabilities:

- `kira_runtime_capabilities`: reports which of Kira's own diagnostic sources are available in this process.
- `kira_console_logs`: reads a filtered tail of the in-memory Host command-failure console (up to 200 entries).
- `kira_diagnostics_health`: runs the registered Rust health probes and returns the current snapshot, metrics and fault events.
- `kira_telemetry_logs`: reads up to 100 sanitized records from the app-data `diagnostics/telemetry.jsonl` file (bounded to a 256 KiB read).
- `kira_crash_evidence`: reads up to 50 metadata-only panic, native-worker and child-process exit records from `diagnostics/crash-evidence.jsonl` (bounded to a 128 KiB read).

These capabilities are read-only, scoped to the running Kira process, intent-gated against the user's current message, and executed through the existing Harness capability authorizer and broker. They do **not** expose Windows Event Viewer, provider/model-server logs, arbitrary host files, prompts, API keys or credentials. A source that was not opened by the desktop host is reported as unavailable; Kira must state that exact limitation rather than claiming that all logs are inaccessible.

The telemetry and crash-evidence files are created by the Tauri desktop host in Kira's configured data directory. A headless Host started without file sinks can still report live health and in-memory console data, but persistent telemetry/crash sources are unavailable in that mode.


---

# Source: `docs/SYSTEM_ACCESS.md`

# Unified System Access Manager (T5-Core)

Code:

- `kira/tools/sysaccess.py` — central manager.
- `kira/tools/registry.py` — sole execution entry point, `execute()`.
- `kira/tools/wincontrol.py` — Windows capability declarations.
- `kira/tools/winrunner.py` — sole PowerShell runner.

Every tool—Windows (applications, Bluetooth, audio, desktop), files, web, MCP, and agents—passes through `ToolRegistry.execute()` and consults the central manager. No module has its own separate permission, confirmation, or journal system. A module only **declares** its access level, conditions, and backend; the central manager **enforces** them. The system is independent of Providers and models; the text protocol remains unchanged.

## Permission levels

| Level | Meaning | Confirmation |
|---|---|---|
| READ | Read-only operation | None |
| CONTROL | Ordinary, reversible application/Windows control (audio, windows, Bluetooth, typing into a window, opening an app) | None, but more sensitive actions require explicit intent in the same message (`intent_rx`) |
| FILE | Non-destructive file/folder management (create, copy, rename, append text) | Same as CONTROL; always constrained by PathPolicy |
| ELEVATED | Requires Administrator | Always; UAC confirmation is scoped to one operation (no current capability uses it) |
| PROTECTED | Sensitive, destructive, or irreversible operation (delete, overwrite, raw mouse click, clipboard read, delegate work to an agent) | Always |

Legacy tools remain registered. Their old `level` maps automatically: READ → READ, ACTION → FILE (for the files category) or CONTROL, SENSITIVE → PROTECTED. `windows_control_info` displays the complete tool table (level, domain, backend, conditions) and the latest real operation.

## Rules (enforced in code, not by trusting the model)

1. **Confirmation is bound to the exact operation and parameters.** The Agent creates a one-use Grant, valid for five minutes, only when the user's own message is a bare confirmation (confirm, yes, okay, do it, etc.). The Grant is bound to the same `(tool, arguments)` pair and is checked again by `execute()`. Stop revokes it.
2. **A confirmation message is not an execution request.** A message that names an action (“delete it”, “delete the other file”) is not treated as confirmation. The previous question is invalidated and the message is handled as a new request. “Cancel” or “No” cancels the operation.
3. **Explicit intent (`intent_rx`):** the current user message must request the operation. The model cannot initiate it by itself. This applies to Bluetooth, audio, desktop, files, web, and MCP; the earlier separate web guard has been moved here.
4. **Taint:** after external content is read in the same message (web, `read_file`, MCP/agent), any CONTROL/FILE action without its own explicit-intent guard (such as `open_url`, `open_app`, or `open_path`) requires confirmation. Text inside a page or document therefore cannot silently open something.
5. **Backend:** each operation declares its backend (`win32`, `uia`, `com`, `sendinput`, `powershell-fixed`, `winrt`, `filesystem`, `network`, or `external`). Alternate backends are chained through `Capability.fallbacks`. An unavailable backend raises `BackendUnavailable` and the next is tried; the backend actually used is recorded in the journal.
6. **No free-form PowerShell:** only `winrunner.FixedScript` is allowed (fixed source code, `-EncodedCommand`, and data passed through `KIRA_*` environment variables). Desktop UI Automation and Store-app discovery now use the same runner; `-ExecutionPolicy Bypass` was removed. Parameter names such as `command`, `script`, `shell`, `powershell`, and `cmd` are rejected at registration.
7. **Journal:** every call (allowed, rejected, waiting for confirmation, or failed) is recorded in memory with level, backend, arguments (private text is represented by length only), status, duration, and actual result. The journal is capped at 300 entries and is not written to disk. “Verified” means the handler read the actual state after changing it.
8. If an operation did not execute, the tool result is `error/denied`; the model sees that result. Success is never inferred from tool wording.

## Multi-step operations

Example: “Lower the game's volume and open Notepad.” One user turn can make up to three calls in a single round (`audio_list_apps` → `audio_change_app_volume` with automatic verification → `open_app`). Longer requests use the existing Planner/Task path (`autonomy.py`), which invokes the same `execute()` and the same policy. Each step has its own real result, and the final report describes both.

## Add a new module (Wallpaper / Tray / Wi-Fi / Display / Office, etc.)

1. Confirm that its domain exists in `DOMAINS` (`wincontrol.py`), or add one line.
2. Implement a `WinModule` with `domain` and `capabilities()`. Each `Capability` declares `permission` (or `risk`), `intent_rx` for CONTROL/FILE (or `intent_optout` with a reason), `confirm_summary` for ELEVATED/PROTECTED, `backend` and optional `fallbacks`, `verifies_result=True` when it reads back state, and `external=True` when its output is external content.
3. If a PowerShell script is required, declare `FixedScript(...)` at module scope and call `run_fixed(script, env={"KIRA_X": json})`.
4. Register the module in `builtin.py` with `layer.register_module(MyModule(...))`. A new presentation category requires one line in `protocol.GATES`.

Do not implement separate permission/confirmation/journal systems. Add a missing shared rule to `sysaccess.py` so every tool benefits.

## Integrated, removed, and remaining

- **Integrated:** explicit Bluetooth/audio/desktop guards in the layer (`_intent_ok`) and Registry (two implementations) → one central `check_intent`; web guard inside its handler → central policy (`intent_alt` for “continue research”); separate `OperationLog` in `WindowsControlLayer` → central journal for all tools; broad confirmation regex in Agent → bare confirmation plus Grant; separate desktop/Store PowerShell runners → `winrunner`.
- **Removed (duplicate mechanisms only):** `OperationLog` and `WindowsControlLayer.log/info_text/_intent_ok`, broad `CONFIRM_RX`, webtools' internal `_intent_ok`, and `-ExecutionPolicy Bypass`. No user-facing capability was removed.
- **Unchanged:** Audio, Bluetooth, Desktop, File Agent, App Launch, Web, MCP, and Hybrid Brain; PathPolicy (central sensitive-path and secret policy); and domain-specific guards (blocked windows and dangerous controls in desktop), which are domain rules rather than permissions.

## Limitations and Windows 11 validation

- The original handoff recorded no runtime test/execution; only Python syntax (`py_compile`) was checked. All behavior requires Windows 11 validation, especially Grant order in multi-step tasks, Taint after `web_*`/`read_file`, and UIA/Store execution through `run_fixed` (the output must be one single-line JSON object).
- **ELEVATED is policy only:** mandatory confirmation, labels, and journal support exist, but one-operation UAC handling (ShellExecute `runas` with a fixed script) was not implemented because no current capability needs it. Add and validate it on Windows 11 when the first Administrator-only capability is introduced.
- Raw `ToolRegistry` (development/unit-test entry point) still accepts `confirmed=True` from its caller. Only `ToolAgent` (the real app path) enforces Grants through `access.require_grants`. Legacy tests that call `confirmed=True` directly retain that behavior.
- Taint may require an additional confirmation for “search and open the first link”; this is intentional.
- The journal is memory-only; permanent persistence is deliberately not implemented.
- Wi-Fi, brightness, Wallpaper, Tray, device management, Word/Office, and full Clipboard operations were not implemented in this task. The extension path is prepared only.
