# معماری Voice Runtime بومی کیرا (Rust)

> **وضعیت:** طراحی مرجع. هیچ عدد عملکردی اندازه‌گیری نشده است (قانون ۱۵ تراکر)؛ همه‌ی اعداد «هدف طراحی» هستند.
> **بروزرسانی:** ۲۰۲۶-۱۲-۰۲ · **شاخه:** `new-main`
> **اسناد مرتبط:** `PROJECT_TRACKER.md` (قوانین و تسک‌ها)، `VOICE_STACK_AUDIT.md` (وضعیت فعلی + نقشه‌ی مهاجرت)، `PYTHON_BRIDGE.md` (قرارداد PyO3 موجود).

---

## 1. هدف و انتظار واقع‌بینانه

**مشکل (از Task 0):** دو پشته‌ی جدا برای صدا (Local و Gemini Live)، هر دو با callback و صف پایتونی؛ پخش محلی با Qt؛ بعد از هر جمله‌ی TTS یک پروسه‌ی `ffmpeg` برای pitch و چند بار encode/decode‌ی WAV؛ ezafe با `transformers` فقط برای tokenizer؛ تشخیص barge-in با تخمین پایتونی سطح خروجی.

**هدف:** یک صاحب دستگاه، callback امن، barge-in بدون AEC، حذف پردازش‌های بیهوده‌ی هر جمله، مرز خطای مشخص، و امکان rollback.

**انتظار صادقانه:** مدل‌ها (sherpa-onnx، Piper، ALBERT) از قبل native هستند؛ سرعت inference با Rust تغییر نمی‌کند. سود از این‌ها می‌آید: تأخیر پس‌پردازش هر جمله، پایداری دستگاه، تأخیر barge-in، حافظه/زمان شروع (حذف `transformers`)، و ساعت پخش دقیق برای لب‌زنی.

## 2. نمای لایه‌ها

```
┌──────────────────── Python (Qt / برنامه) ────────────────────────┐
│ UI · تنظیمات · LLM/شخصیت/حافظه · voice_application (facade نازک)  │
└──────▲──────────── commands ───────┬──── events + levels ─────────┘
       │ PyO3 (catch_unwind، بدون PCM) │
┌──────┴────────────────────────────▼───────────────────────────────┐
│ kira_voice_runtime                                                 │
│  runtime/   session · turn-epoch · routing(Local|Live) · recovery  │
│  turn/      segmenter · hold/merge · تصمیم barge-in                │
│  asr/       EngineHost → sherpa-onnx                               │
│  tts/       صف جمله · SentenceSynth → piper | kitten | cloud-wav   │
│  playback/  mixer · scheduler · flush · level tap                  │
│  dsp/       resampler · gain · pitch(WSOLA) · denoise(اختیاری)     │
│  devices/   capture · playback · endpoint identity · hot-plug      │
│  providers/ gemini_live (6A bridge · 6B transport اختیاری)         │
│  cache/ · telemetry/                                               │
└──────▲─────────────────────────────────────────────────────────────┘
       │ وابستگی کتابخانه‌ای
┌──────┴──────────────────────────────────────────────────────────┐
│ kira_voice_text  (بدون وابستگی صوتی؛ rlib + PyO3 اختیاری)        │
│ normalize · اعداد/تاریخ · جمله‌بند · prosody · PCM/WAV · ezafe   │
└──────────────────────────────────────────────────────────────────┘
```

`kira_voice_text` عمداً جدا از runtime است تا (الف) بدون انتظار برای Task 1/2 شروع شود، (ب) از پایتون هم مستقیم صدا زده شود و اولین بهبودها زود برسند، (ج) تست‌پذیری خالص داشته باشد.

## 3. تصمیم‌های معماری

| # | تصمیم | دلیل / پیامد |
|---|---|---|
| A1 | Rust صاحب دستگاه، زمان‌بندی، DSP، turn-taking، پخش؛ پایتون فقط کنترل | قوانین ۱۱–۱۲ تراکر |
| A2 | **ساعت نمونه‌ای واحد:** همه‌ی زمان‌ها (VAD، پخش، level، barge-in) بر اساس شمارنده‌ی نمونه‌ی همان stream؛ ساعت دیواری فقط برای telemetry | سنکرون دقیق لب‌زنی و barge-in بدون drift |
| A3 | **Turn epoch:** هر نوبت یک `u64`؛ بالا رفتن epoch = لغو synthesis، خالی‌کردن صف پخش و بی‌اعتبارشدن نتایج دیررس | حذف «صدای کهنه بعد از barge-in» |
| A4 | **Barge-in بدون AEC:** مرجع سطح خروجی از **tap داخل callback پخش** (نمونه‌های واقعاً تحویل‌شده به دستگاه، با جبران latency خروجی) می‌آید، نه تخمین پایتونی | قانون ۱۴؛ ابتدا همان منطق فعلی `Segmenter` (parity)، فقط با مرجع دقیق‌تر |
| A5 | **PCM هرگز بین مرحله‌ها WAV نمی‌شود.** بافر `f32`/`i16` با فرمت تایپ‌دار؛ WAV فقط مرز کش/فایل‌ورودی است؛ envelope در همان گذر محاسبه می‌شود | حذف ۳–۴ بار encode/decode فعلی |
| A6 | **pitch/gain داخل پروسه** (WSOLA/تغییر نرخ برای ±۰.۵۵ semitone)؛ `ffmpeg` از مسیر عادی حذف | حذف spawn پروسه برای هر جمله؛ پذیرش کیفیت با A/B شنیداری مالک |
| A7 | **منطق خالص ← parity-first:** هر تابع پایتونی منتقل‌شده با golden-vector تولیدشده از پیاده‌سازی فعلی پایتون | رفتار فارسی (ZWNJ، اعداد، «می‌خوام») بی‌سروصدا عوض نشود |
| A8 | **میزبانی موتورهای inference پشت trait** (`EngineHost`، `SentenceSynth`)؛ استراتژی (in-process / پروسه‌ی جدا) در **Spike 0B** تصمیم می‌شود | ریسک: چند `onnxruntime` در یک پروسه، crash بومی، لایسنس GPL Piper |
| A9 | **رویداد، نه فریم:** پایتون فقط `drain_events()` و `poll_levels()` | بدون GIL روی مسیر real-time |
| A10 | **Gemini Live مرحله‌ای:** 6A (دستگاه مشترک، ترنسپورت SDK پایتون می‌ماند) سپس 6B اختیاری (ترنسپورت Rust) | شبکه‌ایه؛ Rust سرعت اضافه نمی‌کند، ولی مالکیت دستگاه یکی می‌شود |
| A11 | **مرز خطا:** panic، timeout یا خطای موتور هرگز capture را نمی‌کشد و از مرز PyO3 رد نمی‌شود | بخش ۱۲ |

## 4. مدل thread و ایمنی real-time

| Thread | مجاز | ممنوع |
|---|---|---|
| Device callbacks (ورودی/خروجی) | کپی نمونه از/به ring از پیش‌تخصیص‌یافته، gain اتمی، شمارش نمونه، epoch اتمی، level tap | allocate، قفل blocking، I/O، log همزمان، Python |
| DSP worker | resample، VAD، segmenter، denoise اختیاری | blocking طولانی، شبکه |
| ASR worker | decode نهایی/preview (قابل لغو) | دست‌زدن به callback |
| TTS workers | synthesis، ezafe، prosody، کش | callback |
| Tokio (Live 6B) | WebSocket، pacing | callback |
| Notifier | بیدار کردن پایتون (خارج از RT) | — |

ابزار: SPSC ring (`rtrb` کاندید)، resampler (`rubato` کاندید)، backend (`cpal`/WASAPI کاندید)، **allocation guard** در تست‌ها (`assert_no_alloc` کاندید) تا قانون ۱۱ ماشینی چک شود؛ همه‌ی کاندیدها پیش از افزودن در تسک مربوطه ثبت و تأیید می‌شوند (قانون ۹).

## 5. جریان داده‌ها

**ضبط محلی:** `mic (device rate) → ring → [DSP] resample→16k mono f32 → blocks 512 نمونه (parity با 32ms فعلی) → Segmenter → segment → ASR worker → FinalTranscript`. بلوک سخت‌افزار، فریم DSP و بسته‌ی provider **سه مفهوم جدا** هستند (Local: 32ms، Live: 40ms).

**TTS محلی:** `متن → kira_voice_text (clean/normalize/اعداد/جمله) → صف جمله (prefetch=2) → [ezafe] → SentenceSynth (Piper/Kitten/cloud-WAV) → PCM + envelope → کش → صف پخش → mixer → خروجی`.

**Live:** `mic → ring → فریم ۴۰ms int16/16k → provider`؛ `provider → PCM 24k → ring → mixer → خروجی`. بدون ASR/Piper (قانون: duplex بومی).

## 6. `kira_voice_text`

| ماژول | مبدأ پایتون | نکته |
|---|---|---|
| `normalize` | `local_voice.normalize_persian_tts_text`، `speech_text.normalize_fa` | NFC، ZWNJ، نگاشت اصطلاحات فنی (`_PERSIAN_TTS_TERMS`) |
| `numbers` | `voice_prosody.expand_persian_numbers` | اعداد، ساعت، تاریخ جلالی/میلادی، حفظ شناسه‌های فنی |
| `split` | `speech_split.StreamSplitter/split_sentences/strip_think` | استریمی، مرز امن |
| `clean` | `voice.clean_for_speech` + `leak_guard` | ایموجی، لینک، مارک‌داون، بلوک‌های تحلیلی |
| `turn_text` | `speech_text` (`is_hallucination`، `grace_for`، `merge_text`، `clean_transcript`) | حروف ربط فارسی، سقف نگه‌داری ۴۰s |
| `prosody` | `voice_prosody.resolve_prosody` + جداول احساس→سبک | ۴۰ احساس، ترکیب ۰.۷۸/۰.۲۲، clamp |
| `pcm` | `join_wavs_with_pauses`، `prepend_wav_silence`، `_envelope` | سکوت **ابتدای** جمله‌ی بعدی (نه انتها) حفظ شود |
| `effects` | `apply_audio_effects` | gain + pitch داخل پروسه (A6) |
| `ezafe` (Task 1C) | `persian_ezafe` | ONNX + `tokenizers` (هسته‌ی Rust همان tokenizer HF ⇒ offsetها یکسان) |

**روش parity:** corpus متنی (جمله‌های واقعی کیرا، اعداد/تاریخ، ZWNJ، ایموجی، لینک) ← خروجی پایتون به‌صورت JSON در repo ← تست Rust همان را مقایسه می‌کند. تست‌ها را مالک اجرا می‌کند. برای pitch: مقایسه‌ی عددی (طول، RMS، طیف) + A/B شنیداری مالک.

## 7. Turn-taking و ASR

- `Segmenter` با همان پارامترهای فعلی (calibration ۱۲ بلوک، onset ۳، pre-roll ۱۲، tail ۶، حداقل ۳۰۰ms، سقف ۲۵s، باند ۱۰۰–۴۰۰۰Hz، hysteresis) منتقل می‌شود؛ بهبودها فقط با شواهد اندازه‌گیری.
- **Hold/merge** (نگه‌داشتن جمله تا مکث تمام شود، `grace_for`، اتصال قطعه‌ها) داخل `turn/` می‌آید و از `kira_voice_text::turn_text` استفاده می‌کند؛ پایتون فقط `FinalTranscript` نهایی را می‌گیرد.
- Shenava آفلاین CTC است. تناقض فعلی (`partial_transcripts` در capabilities ولی preview پیش‌فرض خاموش و حداکثر یکبار) باید صریح حل شود: یا preview روی ASR worker با لغو واقعی، یا ثبت ظرفیت به‌عنوان «غیرفعال». هرگز decode کامل روی thread ضبط.
- خطاهای مدل با همان کدهای `ASRError` (`runtime_missing`، `model_missing`، `runtime_incompatible`، `inference_failed`، …) برگردانده می‌شوند تا UI فعلی بی‌تغییر بماند.

## 8. خط لوله‌ی TTS و کش

- صف جمله با `PREFETCH=2`، retry و لغو بر اساس epoch (معادل `run_with_retry` + generation فعلی).
- **`ProfileSnapshot`** غیرقابل‌تغییر برای هر جمله: `character_id`، engine، voice، rate، prosody. تغییر تنظیمات وسط نوبت روی جمله‌ی در حال ساخت اثر نمی‌گذارد (جلوگیری از نشت بین kira/ren/mika).
- `SentenceSynth` یک trait: Piper، Kitten (فقط متن غیرعربی/فارسی)، و `cloud-wav` (جایگزین `speak_with_synthesizer` برای Gemini Cloud TTS).
- **کش:** content-addressed؛ کلید شامل نسخه‌ی کش، امضای مدل، rate، prosody، «سکوت ابتدایی»، متن. فرمت `wav + json(envelope, sha256, frames, sample_rate)` با اعتبارسنجی فعلی؛ در صورت تغییر فرمت، نسخه‌ی کش bump می‌شود (کش قدیمی نامعتبر، نه خراب).
- `play_file` (WAV کاربر) با همان صف و envelope تقریبی.

## 9. پخش، barge-in و level tap

- Mixer فقط منبع‌های فعال را جمع می‌کند؛ هر منبع resampler خودش را دارد (Piper = نرخ مدل، Live = 24k).
- **Flush:** callback در هر بلوک epoch اتمی را می‌خواند؛ epoch تغییر کرده ⇒ سکوت + رها کردن ring. هدف < ۱۰۰ms از تصمیم تا سکوت (هدف طراحی، قانون ۱۵).
- **Level tap:** RMS نمونه‌های تحویل‌شده، با جبران latency خروجی، در یک اتمی. دو مصرف‌کننده: (۱) مرجع barge-in، (۲) لب‌زنی آواتار (`poll_levels()` در ۴۰ms، همسان `HOP_MS`). برای TTS محلی envelope از قبل (A5) با ایندکس ساعت پخش خوانده می‌شود؛ برای Live: RMS زنده.
- زیرساخت آواتار آینده (Live2D و…) فقط همین `poll_levels()` و رویدادهای احساس/نوبت را می‌گیرد؛ رندر در پایتون می‌ماند (قانون ۱۰).
- گزینه‌ی کاربری `barge_in=false` (میکروفون **به‌انتخاب کاربر** هنگام صحبت کیرا mute) حفظ می‌شود؛ mute خودکار اضافه نمی‌شود.

## 10. Gemini Live

- **6A:** دستگاه مشترک Rust؛ SDK/WebSocket پایتون می‌ماند؛ پایتون فقط بسته‌های ۴۰ms را از/به ring می‌گیرد/می‌دهد (≈۲۵ بسته در ثانیه، بدون DSP). این یک **استثنای مستند** برای «پایتون PCM لمس نکند» است تا 6B.
- **6B (اختیاری، فقط با تأیید مالک و اندازه‌گیری):** ترنسپورت Rust/Tokio. SDK رسمی Rust نداریم ⇒ ابتدا spike پروتکل: setup، realtime audio/video (JPEG ≤۱fps، ≤۱۲۸KB)، interruption، transcription ورودی/خروجی، `go_away`، proactive audio، reconnect.
- صف‌ها: ورودی ≈۴۸۰ms، خروجی ≈۲.۴s؛ سیاست overflow = حذف قدیمی‌ترین (صدای تازه مهم‌تر).

## 11. قرارداد Python ↔ Rust

**Commands:** `start/stop`، `set_route`، `select_devices`، `update_settings(snapshot نسخه‌دار)`، `speak(text, character_id, emotion, voice)`، `stream_text(full_text, final)`، `play_file`، `interrupt`، `set_character_profile`.
**Events (`drain_events(max)`):** `UserSpeechStarted`، `PartialTranscript`، `FinalTranscript`، `NoiseRejected`، `BargeIn`، `TtsStarted/Finished/Cancelled`، `TtsSentenceFailed`، `RouteChanged`، `DeviceStatus`، `LiveState`، `LiveTranscript`، `Error{code, recoverable}`.
**Levels (اتمی):** `input_level()`، `output_level()`.
همه‌ی رویدادها `turn_epoch` و `character_id` (در جایی که معنی دارد) دارند. تنظیمات فعلی (`mic_device`، `output_device`، `mic_gain`، `voice_*`، `character_tts_profiles`، …) بی‌تغییر خوانده می‌شوند؛ هر schema جدید فقط با لایه‌ی ترجمه.

## 12. مرز خطا و بازیابی

- هر ورودی PyO3 با `catch_unwind`؛ panic ⇒ رویداد `Error`، نه crash.
- هر فراخوانی موتور روی worker با **deadline**؛ timeout ⇒ نتیجه دور ریخته، موتور `degraded`، capture ادامه.
- crash بومی (segfault در ONNX) قابل catch نیست ⇒ اگر Spike 0B خطر را بالا بداند، موتور در **پروسه‌ی جدا** میزبانی می‌شود.
- دستگاه: `AUDCLNT_E_DEVICE_INVALIDATED`/قطع ⇒ باز کردن مجدد روی default با backoff؛ **first-callback watchdog** (رفتار فعلی ۲ثانیه + یک تلاش روی default) حفظ می‌شود.
- Live ⇒ Local طبق `voice_local_fallback` (رفتار فعلی)، بدون باز کردن دستگاه دوم.

## 13. Telemetry

مدت callback، سن و عمق صف، افت ورودی/underrun خروجی، زمان resample/DSP، زمان `normalize/ezafe/pitch`، زمان ASR/TTS، first-audio، تأخیر barge-in، تأخیر level tap. ذخیره‌ی P50/P95/P99 + high-water در یک **diagnostic ring** قابل export (JSON) برای مالک؛ بدون log همزمان در callback.

## 14. شناسه‌ی دستگاه

ورودی فعلی host-API-aware و خروجی بر اساس نام Qt است. `EndpointId = {host_api, name, index?}` یکسان برای هر دو؛ تنظیمات قدیمی (`mic_device` اسم PortAudio، `output_device` توضیح Qt) خوانده و به نزدیک‌ترین endpoint نگاشت می‌شوند؛ ناموفق ⇒ default ویندوز (رفتار فعلی).

## 15. ثبت ریسک و دروازه‌ها

| ریسک | شدت | کاهش |
|---|---|---|
| چند `onnxruntime` (sherpa، Piper، ALBERT) در یک پروسه ویندوز | بالا | Spike 0B: نسخه‌ی مشترک یا میزبانی جدا |
| phonemizer فارسی (espeak-ng) و لایسنس Piper (به‌نظر GPL؛ تأیید شود) | بالا | Spike 0B قبل از Task 5 |
| API بومی sherpa-onnx از Rust (C API / crate موجود) | متوسط | Spike 0B |
| hot-plug در `cpal` (رویداد ندارد تا جایی که می‌دانم) | متوسط | `IMMNotificationClient` یا polling با debounce (Task 2) |
| کیفیت pitch داخل‌پروسه | کم/متوسط | A/B شنیداری مالک؛ fallback `ffmpeg` تا تأیید |
| پروتکل Live بدون SDK Rust | متوسط | 6A اول؛ 6B اختیاری |
| تغییر رفتار Persian text | متوسط | golden corpus (A7) |

## 16. گراف وابستگی تسک‌ها

```
T0 ✔ ─┬─ T0B (spike موتورها) ────────────────┐
      ├─ T1 ─ T2 ─┬─ T3 ─ T4 (نیازمند 0B) ───┤
      │           ├─ T5 (نیازمند 1B, 0B) ────┼─ T7 ─ T8
      │           └─ T6A ─ [T6B اختیاری] ────┤
      └─ T1B ─ T1C (ezafe، نیازمند 0B) ──────┘
```
T0B، T1 و T1B هم‌زمان قابل شروعند.

## 17. معیار پذیرش معماری

۱. یک صاحب دستگاه در هر حالت. ۲. callback بدون allocation/قفل (با allocation guard). ۳. barge-in بدون AEC/mute خودکار با مرجع دقیق. ۴. parity corpus برای متن/prosody/segmenter. ۵. `ffmpeg` و `transformers` از مسیر عادی صدا حذف. ۶. panic/timeout/قطع دستگاه ⇒ بدون توقف capture. ۷. rollback به مسیر پایتون تا تأیید مالک. ۸. تنظیمات و پروفایل‌های kira/ren/mika بی‌تغییر و بدون نشت. ۹. اعداد فقط از اندازه‌گیری مالک. ۱۰. هر ریسک بخش ۱۵ یا بسته شده یا با تصمیم ثبت‌شده.
