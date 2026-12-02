"""Owner-run import/parity smoke check for the optional Rust voice-text extension."""
import kira_voice_text as native


required = (
    "normalize_fa",
    "normalize_persian_tts_text",
    "expand_persian_numbers",
    "clean_for_speech",
    "split_sentences",
    "strip_think",
    "resolve_prosody",
    "join_wav_with_pauses",
    "prepend_wav_silence",
    "apply_pcm_effects_i16",
    "envelope_i16",
    "StreamSplitter",
)
missing = [name for name in required if not hasattr(native, name)]
if missing:
    raise RuntimeError("kira_voice_text is missing exports: " + ", ".join(missing))

assert native.normalize_fa("ي ك  می خوام") == "ی ک می‌خوام"
assert native.normalize_persian_tts_text("مدل ChatGPT روی GPU") == "مدل چت‌جی‌پی‌تی روی جی‌پی‌یو"
assert native.expand_persian_numbers("امروز ۱۲۳ نفر اومدن") == "امروز صد و بیست و سه نفر اومدن"
assert native.clean_for_speech("سلام 😊") == "سلام"
assert native.strip_think("سلام <thinking>private</thinking> دنیا") == "سلام  دنیا"

stream = native.StreamSplitter()
chunks = ["نسخه 3.", "5 تمام شد. ", "جمله بعدی؟"]
spoken = []
for chunk in chunks:
    spoken.extend(stream.push(chunk))
spoken.extend(stream.flush())
assert spoken == ["نسخه 3.5 تمام شد.", "جمله بعدی؟"], spoken

profile = native.resolve_prosody(["happy"], 100.0)
assert abs(profile["length_scale"] - 0.94) < 0.0001
assert profile["pause_comma_ms"] == 105
assert profile["pause_sentence_ms"] == 225

print("kira_voice_text PyO3 import and smoke parity passed")
