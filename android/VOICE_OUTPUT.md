# Android voice output (AND-015)

## Runtime and data flow

Android voice output uses the platform `android.speech.tts.TextToSpeech` engine. It adds no native binary, remote service, model download, or Gradle dependency. Synthesis runs through the TTS engine installed on the device; Persian and English availability depends on that engine and its installed voice packs.

The UI offers an explicit **پخش پاسخ** action on assistant messages. Automatic playback is disabled by default and is only enabled per character when the user turns on **پخش خودکار پاسخ‌ها**. Character settings are stored using the existing account/device/character-scoped `character_preferences` repository:
- `voice.settings`: versionless bounded tuple containing autoplay, speech rate, pitch, and language tag.
- Defaults: autoplay off, rate 1.0, pitch 1.0, locale `fa-IR`.
- Allowed locales: `fa-IR`, `en-US`; rate and pitch are bounded to 0.5–2.0.

## Playback lifecycle

`AndroidTextToSpeechPlayer` initializes one process-scoped engine, queues one utterance at a time, requests transient audio focus, and releases focus after completion, error, explicit stop, focus interruption, chat-screen disposal, or Activity backgrounding. A newer utterance flushes the prior utterance. TTS output is stopped rather than unexpectedly resumed after focus loss. The application shuts the engine down when its process is terminated.

The system TTS engine may not have the requested language installed. In that case, the UI reports that the selected device voice is unavailable; the app does not silently substitute a different language or send text to a cloud TTS provider.

## Privacy and compatibility

Text is passed only to the Android system TTS service on the device. Kira does not upload it to a TTS provider or persist generated audio. The implementation uses Android APIs available at the app's minSdk 26 and requires no manifest microphone permission for output.

## Verification boundary

Static source review covers explicit/autoplay gating, character scoping, bounded preferences, audio-focus acquisition/release, utterance completion/error, stop-on-interruption, chat/activity cleanup, and absence of new network/model dependencies. Gradle/JUnit compilation, real-device TTS engine initialization, installed Persian voice availability, audio focus behavior, and interruption testing remain part of the Android phase gate.
