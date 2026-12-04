# Android voice quality and resource baseline (AND-016)

## Status and evidence boundary

This document defines a repeatable owner-device benchmark for Shenava Koochik INT8 offline ASR and Android system TTS. It is a test protocol and results sheet, **not measurement evidence**. No physical Android device, microphone, speaker, Android SDK or emulator is attached to this execution environment; all result cells must remain blank until the owner runs the protocol.

The implementation contract to measure is:
- ASR input: mono, 16 kHz PCM16; the app converts samples to normalized float values.
- Partial transcript: best-effort snapshots at four-second intervals.
- Final transcript: local sherpa-onnx CPU inference after explicit stop.
- Capture bound: 120 seconds; audio stays in RAM and is not written to disk.
- Model: Shenava Koochik INT8, pinned upstream revision recorded in `SHENAVA_ASR_AUDIT.md`.
- TTS: Android system TTS, no cloud synthesis; Persian `fa-IR` and English `en-US` are selectable if installed. Autoplay is off by default.

## 1. Record the test device and environment

Run from a host with Android Platform Tools and the device connected with USB debugging enabled:

```sh
adb devices
adb shell getprop ro.product.manufacturer
adb shell getprop ro.product.model
adb shell getprop ro.product.cpu.abi
adb shell getprop ro.build.version.release
adb shell getprop ro.build.version.sdk
adb shell cat /proc/meminfo
adb shell dumpsys package ai.kira.mobile | grep -E 'versionName|versionCode'
```

Record:
| Field | Result |
|---|---|
| Manufacturer / model | |
| SoC / CPU | |
| Physical RAM | |
| Android version / API | |
| App version / commit | |
| ABI | |
| sherpa-onnx version | 2.0.3 |
| Shenava model revision | `82f4f9f4035f0812a8e7818c71e65d63dcb96347` |
| TTS engine package / version | |
| Installed Persian voice | |
| Installed English voice | |
| Battery level / thermal state at start | |

Use the same device, app build, model revision and room for all repetitions. Record any device power-saving mode and whether the device is charging.

## 2. Persian ASR corpus

Read each phrase naturally in Persian. Do not deliberately over-enunciate. Use a quiet room, hold the phone approximately 20–30 cm away, keep the same microphone orientation, and avoid Bluetooth headsets unless they are the intended production input. Run the complete 20-phrase set three times. Use one line per utterance in the hypothesis file, in the exact order below.

| ID | Reference transcript |
|---:|---|
| 01 | سلام کیرا حالت چطوره |
| 02 | امروز می‌خوام درباره برنامه فردا صحبت کنیم |
| 03 | لطفاً این جمله را دقیق و بدون حذف تکرار کن |
| 04 | میکا و رن هر کدام شخصیت مستقل خودشان را دارند |
| 05 | وقتی اینترنت قطع شود حالت آفلاین باید کار کند |
| 06 | ساعت هفت و نیم صبح جلسه شروع می‌شود |
| 07 | فایل گزارش را در پوشه پروژه ذخیره کن |
| 08 | من می‌توانم فارسی و انگلیسی را در یک جمله ترکیب کنم |
| 09 | اگر صدای محیط زیاد است نزدیک‌تر به میکروفون صحبت کن |
| 10 | نسخه اندروید سیزده روی گوشی من نصب شده است |
| 11 | امروز هوا کمی سرد است اما آسمان صاف است |
| 12 | لطفاً بعد از توقف ضبط متن نهایی را نشان بده |
| 13 | این درخواست را دوبار ارسال نکن |
| 14 | سرعت گفتار را روی یک و نیم برابر تنظیم کن |
| 15 | حافظه کوتاه مدت و حافظه بلند مدت با هم فرق دارند |
| 16 | اعداد ۱۲۳ و ۴۵۶ را جداگانه بخوان |
| 17 | من نمی‌خواهم پاسخ بدون اجازه با صدا پخش شود |
| 18 | شنوا باید بدون اتصال اینترنت متن را تشخیص دهد |
| 19 | گاهی نیم‌فاصله و نشانه‌گذاری در متن مهم هستند |
| 20 | اگر برنامه به پس‌زمینه رفت ضبط باید متوقف شود |

For each phrase, use the app's visible microphone control, stop explicitly, and copy the final transcript into a UTF-8 text file. Do not use the partial transcript as the final hypothesis. Keep repetitions separate as `hypothesis-run-1.txt`, `hypothesis-run-2.txt`, and `hypothesis-run-3.txt`. The reference file is the table above, one phrase per line.

WER is calculated after Unicode normalization, Persian/Arabic letter normalization, digit normalization, punctuation removal and whitespace tokenization:

`WER = (substitutions + deletions + insertions) / reference_word_count × 100`

The companion script `scripts/calculate_persian_wer.py` calculates corpus WER and reports edit counts. Do not silently hand-correct ASR output before scoring. If a transcript is manually edited, retain the raw hypothesis separately.

## 3. ASR latency and resource measurements

For each of the three corpus runs, record:
- Model state before the run: absent / downloaded-cold / already-loaded-warm.
- Time from tapping Stop until the final editable transcript appears.
- Time from starting capture until the first non-empty partial transcript appears.
- Whether any partial result was empty, stale or visibly regressed.
- Whether the app remained responsive and whether capture stopped at the 120-second bound.

Measure a representative 60-second continuous speech session and a 120-second maximum-duration session. Repeat the 60-second case three times.

For process memory and CPU, obtain a baseline while the app is idle, then during active ASR and immediately after final transcription:

```sh
adb shell dumpsys meminfo ai.kira.mobile
adb shell top -b -n 1 | grep ai.kira.mobile
adb shell dumpsys thermalservice
```

Record PSS total, Java heap, native heap, CPU percentage and thermal status. Capture each command at idle, during a 60-second recording, during final decoding, and 30 seconds after completion. Use the same sampling points on every run. Do not infer peak memory from a single idle sample.

| Scenario | Run 1 | Run 2 | Run 3 | Notes |
|---|---:|---:|---:|---|
| First partial transcript (s) | | | | |
| Stop → final transcript (s) | | | | |
| 60 s session peak PSS (MB) | | | | |
| 60 s session CPU (%) | | | | |
| 120 s session peak PSS (MB) | | | | |
| 120 s session CPU (%) | | | | |
| Thermal status | | | | |
| UI stall / crash | | | | |

Report median and maximum for latency, maximum observed PSS/CPU, and any thermal throttling. Record whether model initialization time is included; report cold and warm results separately.

## 4. TTS device checks

In Settings, select the active character and verify:
1. Persian `fa-IR` is available; then English `en-US` if an English voice pack is installed.
2. Rate and pitch changes persist after navigating away and restarting the app.
3. Kira, Ren and Mika retain independent autoplay, language, rate and pitch settings.
4. Autoplay remains disabled for a fresh character profile.
5. Explicit **پخش پاسخ** works; starting another utterance replaces the previous utterance.
6. Stop playback, switch apps, lock the screen, trigger an incoming call/audio-focus interruption, and leave the chat screen. Playback must stop and must not resume unexpectedly.
7. If a language is unavailable, the app must show an error and must not silently switch languages or send text to a cloud TTS provider.

Record TTS engine/package, installed voice name, first audible output latency (tap → sound), playback completion, interruption result, and any engine error. Use an external stopwatch; do not enable app-side audio recording for this test.

## 5. Model-unavailable and offline checks

Use a clean test install or a separate test device/profile to exercise the missing-model path. Do not delete or rename the owner's existing model files.

- With the model absent and the network disabled, tap the microphone. The app must explain that Shenava is unavailable and must not begin recording.
- With the model present and the network disabled, complete a short transcription. This verifies that inference itself is offline.
- During an explicit model download, interrupt network connectivity. The UI must report failure, retain no partial model as ready, and allow a later retry.
- Deny or revoke microphone permission. Unrelated text chat must remain usable.
- Move the app to background during capture. Recording must stop and audio focus/resources must be released.

Record exact app version, device state and observed UI result for each case.

## 6. Results and release decision

Do not mark AND-016 implementation complete until the owner-device results are filled and reviewed. Attach the raw reference/hypothesis files (without private conversation content), command output, and this completed table to the task handoff.

| Metric | Result | Acceptance / decision |
|---|---|---|
| Aggregate Persian WER | | Owner to set product threshold after reviewing corpus |
| Median final decode latency | | |
| Maximum final decode latency | | |
| Peak PSS | | |
| Peak CPU | | |
| Thermal throttling | | |
| Offline transcription | | Pass / Fail |
| Missing-model behavior | | Pass / Fail |
| TTS Persian availability | | Pass / Fail / Not installed |
| TTS interruption cleanup | | Pass / Fail |
| Cross-character voice preference isolation | | Pass / Fail |

No numeric quality, latency, memory, CPU or battery claim may be published until it has a recorded device, app commit, model revision and raw result. This document does not claim a benchmark was run.
