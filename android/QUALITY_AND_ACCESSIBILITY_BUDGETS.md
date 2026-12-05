# Android release quality and accessibility budgets (AND-037)

Status: implementation targets defined; measurements and device acceptance are pending.
These are release budgets, not measured results. A budget is not passed until the command/device,
OS version, build variant, measurement method and raw result are recorded.

## Performance and resource budgets

| Metric | Release target | Measurement contract |
|---|---:|---|
| Cold launch to usable chat shell | p95 <= 2.5 s | 20 cold launches after force-stop; report median and p95; first-run database/model download excluded and reported separately |
| Warm launch to usable chat shell | p95 <= 1.0 s | 20 warm launches; report median and p95 |
| Local UI interaction | p95 <= 100 ms | Tap-to-visible-state-change for navigation, character selection and opening settings; no network-bound actions |
| Local history render | p95 <= 300 ms | Open a conversation with 100 persisted messages; first visible content, not completion of all lazy composition |
| Provider first-token latency | report p50/p95; no fixed global ceiling | Separate provider/network latency from app overhead; include provider/model, region, connection type and request size |
| Shenava end-of-utterance to final transcript | p95 <= 2.0 s for <=10 s utterance | Warm model, on-device, 30 Persian utterances; report model load separately and WER separately |
| Peak app PSS during text chat | <= 350 MiB | 15-minute scripted chat, no screen capture or ASR model download |
| Idle foreground PSS | <= 180 MiB | 5 minutes after chat settles, no active audio/capture |
| APK size | base arm64-v8a APK <= 100 MiB | Release APK; Shenava model is downloaded separately and its exact artifact size/hash is recorded |
| Battery | <= 5 percentage points per 30 min active text-only session | Same device, fixed brightness/network, screen on; compare idle baseline and report device/OS |
| Crash / ANR | 0 during acceptance run | At least 60 minutes scripted use across chat, character switching, settings and mode changes |

Provider response latency and offline ASR model-download time are reported separately; neither may be hidden inside local UI metrics. No network request, provider response or model download is included in cold-start-to-shell measurement.

## Accessibility acceptance

- Every actionable target is at least 48 x 48 dp, including icon-only controls and bottom navigation.
- TalkBack can identify each action and its current state without relying on a decorative symbol or color.
- Text and interactive-state contrast is at least 4.5:1 for normal text and 3:1 for large text and meaningful UI boundaries.
- System font scaling at 1.0, 1.3, 1.5 and 2.0 does not clip, overlap or hide primary actions; scroll containers remain usable.
- Persian RTL is checked with a Persian system locale; text alignment, navigation order, punctuation, mixed Persian/English provider/model identifiers and input cursor movement remain usable.
- English LTR is checked as a regression path.
- Keyboard-only / switch navigation can reach all interactive controls; focus order follows the visible reading order and focus is not trapped in dialogs.
- Loading, empty, permission-denied, offline, provider-error, cancellation and retry states expose readable text, not color-only indicators.
- Recording state and send progress are announced to assistive technology; microphone actions announce start/stop intent.
- Touch targets remain separated sufficiently to avoid adjacent accidental activation.

## Repeatable acceptance protocol

1. Record device model, Android API/build, display size/density, RAM, locale, font scale, app version/commit and whether the run is cold or warm.
2. Install the same release APK and record its SHA-256 and byte size. Do not use a debug build for release-budget claims.
3. Run 20 cold launches and 20 warm launches; record each sample and calculate median/p95.
4. Run the 100-message local-history scenario and record first-visible-content latency.
5. Run 30 Persian Shenava utterances (durations <=10 s) with the model already loaded. Store audio/transcript evaluation locally, report WER and end-of-utterance-to-final-text latency. Do not upload private recordings.
6. Run a 15-minute scripted text-chat session and a 5-minute settled idle interval while sampling PSS. Run battery comparison separately under fixed conditions.
7. Complete TalkBack, 200% font scale, RTL/LTR, keyboard/switch navigation, contrast and touch-target checks. Capture evidence for any failure.
8. Repeat the smoke scenario for permission denial, offline/Core-unavailable, provider rate-limit/timeout, cancellation, empty history and storage failure.
9. Attach raw measurements and screenshots/log excerpts to the release handoff. Averages alone do not pass a p95 budget.

## Current implementation notes

The chat composer now exposes a persistent Persian field label and supporting instruction. Document, microphone and send controls expose explicit TalkBack descriptions; microphone descriptions change between start and stop, and send announces its progress state. Material 3 controls retain their standard minimum touch-target behavior. Navigation items already expose visible text labels in addition to decorative symbols.

## Evidence and known gaps

No performance or accessibility measurement is claimed by this document. This repository task does not add a benchmark module or a UI automation dependency because the Android SDK/Gradle environment is unavailable in the current execution environment. The acceptance protocol above is to be run on owner hardware after the release build is available. Contrast, TalkBack, 200% font scaling, touch-target bounds, cold/warm launch, PSS, battery, APK size and Shenava latency remain unverified until evidence is attached.
