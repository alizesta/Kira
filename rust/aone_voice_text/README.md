# aone-voice-text

Independent, deterministic Persian speech-text and PCM utility crate.

## Ownership and boundaries

- No dependency on audio devices, Qt, `aone_voice_runtime`, or `emotional_engine`.
- Owns text normalization, transcript filtering/turn text, Persian number/date expansion, sentence splitting, emotion-to-prosody mapping, WAV assembly, lip-sync envelope extraction, and in-process PCM gain/pitch.

## Cargo dependencies

| Dependency | Purpose | License |
|---|---|---|
| `regex = 1` | deterministic text parsing | MIT OR Apache-2.0 |
| `unicode-normalization = 0.1.25` | NFC normalization | MIT OR Apache-2.0 |
| `serde = 1`, `serde_json = 1` | golden-vector corpus | MIT OR Apache-2.0 |

No audio backend, inference engine, DSP dependency, or runtime crate is added.

## Pitch processing

Pitch is clamped to ±0.55 semitones. PCM is resampled to shift pitch and then WSOLA time-stretched back to the original frame count. The Rust function returns an explicit error if gain or processing would clip; it does not silently saturate samples. 

## Golden vectors

`tests/golden_vectors.json` is the checked-in parity corpus consumed by the crate's tests. The former Python generator was removed with the Python runtime (KRP-070); the corpus is now maintained directly.
