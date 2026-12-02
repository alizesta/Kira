# Voice Engine & Dependency Feasibility Spike (Task 0B)

**Branch:** `new-main`  
**Date:** 2026-12-02  
**Status:** Source/documentation review complete; all executable probes are **OWNER PROBE PENDING**.  
**Method:** Inspected the current Kira voice stack, Cargo workspace, architecture/audit documents, upstream project documentation and upstream source/license files. No local build, native probe, audio-device test, model download or hardware benchmark was run. No production behavior or Cargo dependency was changed.

## Executive decisions

| Area | Decision | Confidence / gate |
|---|---|---|
| Sherpa-ONNX / Shenava ASR | **GO — preferred Rust integration**, using the upstream `sherpa-onnx` Rust crate or C API behind an engine-host boundary. | Upstream has maintained Rust examples and Windows x64 support. Exact `OfflineRecognizer::from_nemo_ctc` parity, DLL packaging and MSVC linking remain owner probes. |
| Piper / Mana TTS | **CONDITIONAL / NO-GO for in-process redistribution by default.** Keep the current Python route until license and native-host decisions are accepted. | Current upstream Piper distribution is GPL-3.0; eSpeak-NG is GPL-3.0. Confirm the exact deployed Piper revision, phonemizer linkage and Mana voice/model license before bundling. A separate process is a technical isolation boundary, not a legal workaround. |
| Kitten TTS | **NO-GO as a Persian replacement. GO only as optional English engine** if its exact model/license is approved. | Kira currently documents/routes Kitten as English-only. The upstream project code is Apache-2.0, but model weights have separate licenses. No direct Rust API for the current `kittenml` Python runtime was established. Sherpa-ONNX has separate English Kitten TTS examples, which do not establish Persian support or parity with Kira's installed Kitten path. |
| Persian Ezafe ALBERT | **CONDITIONAL GO** for Rust `tokenizers` + ONNX Runtime, behind a non-fatal worker. | Fast-tokenizer offsets are required and the existing code depends on them. Model-card license, exact output parity and runtime coexistence are unverified. Keep Python fallback until golden-vector and owner probes pass. |
| ONNX Runtime | **Do not load multiple uncoordinated ORT builds into the same process.** Prefer one pinned ABI/runtime per process; isolate incompatible/native-risk engines in a persistent worker process. | Sherpa's Rust crate supports static/shared linking; the current Kira Python packages independently depend on ONNX Runtime. Exact Sherpa/Piper/Kitten/ALBERT runtime versions and DLL identities are not pinned together. |
| Windows audio backend | **GO — CPAL/WASAPI as the first backend candidate**, with a small Windows notification adapter for hot-plug. | CPAL documents WASAPI support on Windows 10+ and MSRV 1.85 in current upstream. CPAL enumeration alone is not a sufficient hot-plug contract; use Windows endpoint notifications and debounced re-enumeration/reopen. |
| Engine hosting | **Hybrid, process-isolated native inference; device runtime remains the single in-process device owner.** | Protects capture/device ownership from inference crashes and DLL/runtime collisions. IPC protocol and packaging are later implementation work; no production behavior changes in 0B. |

## 1. Sherpa-ONNX and Shenava

**Current Kira path:** `kira/local_voice.py` calls the Python `sherpa_onnx` binding and `OfflineRecognizer.from_nemo_ctc`. The audited configuration is 16 kHz audio, 80 feature dimensions, CPU provider and 1–8 threads (default 4). Shenava is an offline CTC model; the current listener's optional partial preview re-decodes the utterance and is disabled by default.

**Evidence:** The upstream [sherpa-onnx repository](https://github.com/k2-fsa/sherpa-onnx) documents Windows x64 and Rust support. Its [Rust API examples](https://github.com/k2-fsa/sherpa-onnx/tree/master/rust-api-examples) use the maintained `sherpa-onnx` crate (upstream example currently declares 2.0.3), and demonstrate static or shared native linking. The project also exposes a C API and C API examples. Upstream project license is Apache-2.0.

**Decision:** Prefer the upstream Rust API where the Nemo CTC configuration exactly covers the current Shenava model. If the Rust wrapper does not expose a required option, use the upstream C API through a narrow FFI adapter rather than creating a new inference implementation. Keep all inference off the device callback and behind a typed worker boundary.

**Owner probes required:**
- Build a minimal Windows MSVC Rust program against the selected crate/release and load the exact Shenava model/configuration.
- Compare the Rust and Python outputs on a fixed Persian audio corpus (transcript, sample rate, feature dimension, CPU provider, thread count).
- Verify native DLL/static-library packaging on a clean Windows machine and shutdown/repeated-create behavior.
- Verify the actual model/weights license and retain its attribution/terms.

**Go/no-go:** GO for integration design; production cutover is blocked on the above probes and golden parity.

## 2. Piper, Persian phonemization and Mana

**Current Kira path:** `requirements-voice-local.txt` installs `piper-tts`; `kira/local_voice.py` uses the Python Piper wrapper. The configured Persian voice is Mana. The current pipeline consumes Piper WAV output and performs sentence/clause handling in Python.

**Evidence:** The current upstream [OHF-Voice/piper1-gpl](https://github.com/OHF-Voice/piper1-gpl) carries GPL-3.0 terms. [eSpeak-NG](https://github.com/espeak-ng/espeak-ng) also carries GPL-3.0 terms. Piper's native C++ implementation and the phonemizer path therefore need a distribution-level license review; the existence of a Rust binding or process boundary does not remove those obligations.

**Decision:** Do not statically or dynamically link Piper/eSpeak-NG into the proprietary Kira executable until the owner explicitly accepts the licensing consequences or selects a suitably licensed alternative. Preserve the current Python integration as a compatibility route. If approved, host Piper in its own long-lived worker process and exchange typed synthesis requests/results; do not invoke synthesis from an audio callback.

**Owner probes / evidence still needed:**
- Identify the exact installed `piper-tts` version, source revision, native binaries and whether eSpeak-NG/`piper-phonemize` is linked or spawned.
- Inspect the Mana model's `.onnx` and `.onnx.json` license/redistribution terms.
- Confirm Persian phonemization output and sidecar handling against existing Kira golden vectors.
- Confirm the upstream native API and Windows packaging for the exact selected revision.

**Go/no-go:** Conditional only. No Piper Cargo dependency is approved or added by this spike.

## 3. Kitten TTS

**Current Kira path:** `requirements-voice-kitten.txt` and `requirements-voice-kitten-engine.txt` install the optional Python Kitten stack; Kira's current architecture/audit explicitly routes Persian/Arabic text to Piper and treats Kitten as English-only.

**Evidence:** [KittenML/KittenTTS](https://github.com/KittenML/KittenTTS) states that repository code is Apache-2.0, while model repositories carry separate terms. Its newer Kitten TTS 2 family has multilingual model variants, but those are not evidence that Kira's currently installed 0.8 engine or selected weights support Persian. Sherpa-ONNX's Rust examples include English Kitten TTS examples, but that is a distinct integration route and does not prove equivalence with Kira's current Python package.

**Decision:** Keep Kitten optional and English-only for the current migration. Do not make it the Persian voice engine or bundle a new Kitten TTS 2 model in this task. If later evaluated, select one exact model and check its model-card license separately from the Apache-2.0 code license.

**Owner probes required:** exact model/license audit, Windows CPU load/synthesis probe, output-format parity and confirmation of language coverage for the exact chosen weights.

**Go/no-go:** NO-GO for Persian replacement; conditional GO for the existing optional English route.

## 4. ONNX Runtime strategy (Sherpa, Piper, Kitten, Ezafe)

Kira's Python dependency sets currently include `onnxruntime>=1.20,<2`; Sherpa's native binaries may carry or link their own ONNX Runtime build; Piper and Kitten have independent native/runtime packaging; Ezafe currently imports `onnxruntime` directly. Treating all of these as one interchangeable DLL without checking the ABI and packaging is unsafe.

The Rust `ort` wrapper is a candidate for the ALBERT Ezafe model, but its current upstream main branch targets ONNX Runtime 1.31 and Rust 1.92. Kira's Rust workspace declares Rust 1.85. Therefore **do not take the latest `ort` release blindly**: select and pin a release compatible with the workspace MSRV and with the chosen ONNX Runtime binary, or defer the Rust Ezafe adapter.

**Chosen strategy:**
1. Device I/O and real-time queues live in the single `kira_voice_runtime` owner process.
2. Native inference runs in a persistent engine-host process when its library/runtime version differs, has uncertain crash behavior, or carries a separate license boundary.
3. Within one engine-host process, load one explicitly pinned ONNX Runtime build only. Do not mix a Sherpa statically bundled ORT with an unrelated dynamically loaded ORT in the same process unless the owner probe proves the exact combination safe.
4. Keep Python Ezafe/Piper/Kitten fallbacks until the corresponding Rust worker passes parity and Windows packaging checks.
5. Record the exact crate version, native ORT version, DLL filename/hash, architecture and model license in the task that introduces each dependency.

**Owner probes required:** determine the ORT version and linkage mode shipped by each currently installed Python wheel/native Sherpa package; build a small Windows host with the chosen `ort` version; verify no duplicate/conflicting ORT DLLs are loaded; test repeated initialization/shutdown and worker crash recovery.

## 5. Persian Ezafe ALBERT and tokenizer

**Current Kira path:** `kira/persian_ezafe.py` loads `abreza/persian-ezafe-albert` from the shared Hugging Face cache, uses `transformers.AutoTokenizer(..., use_fast=True)` with offset mappings, truncates to 512 tokens, and runs a CPU ONNX session. It is explicitly non-fatal: on any initialization/inference error, original text is returned. Retry cooldown is bounded.

**Decision:** `tokenizers` is the correct Rust tokenizer candidate because the port requires fast-tokenizer offset mappings; a tokenizer that only returns token IDs is insufficient. Keep the same model revision, truncation, offsets, word-span mapping, trailing punctuation rules and fallback semantics. Run inference through the single pinned ONNX runtime chosen above, preferably in an engine-host process until runtime coexistence is proven.

**Owner probes required:** inspect the exact model repository license and files; compare token IDs/offset mappings and insertion positions against the existing Persian golden corpus; confirm Windows CPU ONNX loading and no network access after cache warmup.

**Go/no-go:** Conditional GO after model license, runtime pin and exact offset parity are established.

## 6. Windows capture/playback: CPAL, WASAPI and hot-plug

**Evidence:** [CPAL](https://github.com/RustAudio/cpal) is a low-level Rust audio I/O library. Its upstream documentation lists WASAPI as the Windows default backend, Windows 10+ support and Rust 1.85 MSRV for WASAPI. It provides device enumeration, default input/output lookup and stream callbacks. The documented API is not, by itself, a complete endpoint hot-plug notification contract.

**Decision:** Start with CPAL's WASAPI backend for capture and playback. Keep device enumeration and opening inside the Rust device owner. Add a Windows-specific `IMMNotificationClient` notifier (or a debounced polling fallback if the COM notification adapter proves too risky) to signal endpoint changes; the notifier must not perform stream work itself. On invalidation, close/reopen on a worker thread, preserve the existing first-callback watchdog and retry the Windows default once.

Do not enable ASIO for the default path: it adds driver/SDK and LLVM/Clang packaging requirements and is not needed to meet the current Windows WASAPI contract.

**Owner probes required:** enumerate default and explicit endpoints; simultaneous full-duplex capture/playback; USB/Bluetooth disconnect/reconnect; default-device change; endpoint opens but callback never arrives; `AUDCLNT_E_DEVICE_INVALIDATED`; clean shutdown. Confirm callback behavior is bounded and allocation-free with the runtime's preallocated buffers.

**Go/no-go:** GO as the first backend candidate, subject to Windows owner probes before Task 2 production integration.

## 7. Candidate dependency and license register

Versions below are candidate pins/observations, not additions to Cargo.toml. Resolve exact compatible versions in the implementation task after owner probes.

| Component | Candidate / observed version | License evidence | Decision |
|---|---|---|---|
| `sherpa-onnx` | Upstream Rust example currently uses 2.0.3 | Apache-2.0 upstream project | Preferred ASR integration; pin after Windows probe |
| `cpal` | Upstream Sherpa example uses 0.16; current CPAL upstream is 0.19 / MSRV 1.85 | Apache-2.0 | Start with 0.16-compatible API review; select exact pin in Task 2 |
| `ort` | Current upstream main targets ORT 1.31 / Rust 1.92 | MIT OR Apache-2.0 | Do not use current main with workspace Rust 1.85; pin compatible release after ABI probe |
| `tokenizers` | Version not pinned | Apache-2.0 upstream project | Candidate for offsets; verify MSRV and parity |
| Piper | Current OHF upstream | GPL-3.0 | Conditional; legal/distribution review required |
| eSpeak-NG | Current upstream | GPL-3.0 | Conditional; legal/distribution review required |
| KittenTTS code | Current KittenML upstream | Apache-2.0 | Code license does not grant model-weight rights |
| Kitten model weights | Exact Kira model not yet identified in this spike | Separate model-card terms | Pending exact model selection |
| Ezafe ALBERT weights | `abreza/persian-ezafe-albert` | Model-card license not yet verified | Pending; do not redistribute until checked |
| Shenava weights | Exact model revision not captured in this spike | Model-card license not yet verified | Pending; do not redistribute until checked |
| Windows notifier | Windows SDK COM API / `windows` crate | Windows crate license to verify at pin time | Keep optional, isolated adapter |

No Cargo dependency was added. The existing `kira_voice_runtime` crate remains dependency-free.

## 8. Risk closure / gates

- **R1 — Multiple ONNX Runtime copies/versions:** Decision recorded: one pinned runtime per process; isolate incompatible native engines. Exact binaries and ABI remain owner-probe pending.
- **R2 — Piper/eSpeak-NG copyleft and phonemizer:** Decision recorded: no in-process redistribution/linking by default; require explicit license acceptance or alternative engine. Exact Mana/phonemizer distribution terms remain pending.
- **R3 — Sherpa Rust/C API and Windows native packaging:** Decision recorded: prefer maintained upstream Rust API, C API fallback; verify exact Shenava Nemo CTC parity and MSVC deployment with owner probes.
- **Hot-plug:** CPAL/WASAPI plus Windows endpoint notification adapter selected as candidate; owner device probe required.
- **No measured claims:** no latency, throughput, quality or memory improvement is claimed.

## 9. Owner probe checklist (not run by agent)

- [ ] Windows MSVC build of minimal Sherpa Rust Nemo-CTC recognizer.
- [ ] Shenava Python-vs-Rust transcript parity corpus.
- [ ] Piper native API, Mana model license and Persian phonemization check.
- [ ] Kitten exact model license and Windows CPU probe (English-only).
- [ ] Ezafe tokenizer offset parity, model license and ONNX DLL compatibility.
- [ ] CPAL full-duplex, hot-plug, default-device change and invalidation recovery.
- [ ] Capture remains alive when an inference worker is deliberately terminated.
- [ ] Confirm all shipped DLLs, model weights and sidecar files have recorded versions, hashes and licenses.
