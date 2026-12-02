# kira-voice-text

Independent, deterministic Persian speech-text and PCM utility crate.

## Ownership and boundaries

- No dependency on audio devices, Qt, `kira_voice_runtime`, or `emotional_engine`.
- Owns text normalization, transcript filtering/turn text, Persian number/date expansion, sentence splitting, emotion-to-prosody mapping, WAV assembly, lip-sync envelope extraction, and in-process PCM gain/pitch.
- The optional PyO3 module exposes the same operations to Python. The Python application remains the default implementation and retains a rollback path.

## Cargo dependencies

| Dependency | Purpose | License |
|---|---|---|
| `regex = 1` | deterministic text parsing | MIT OR Apache-2.0 |
| `unicode-normalization = 0.1.25` | NFC normalization | MIT OR Apache-2.0 |
| `serde = 1`, `serde_json = 1` | golden-vector corpus | MIT OR Apache-2.0 |
| `pyo3 = 0.30.1` (optional) | Python extension bridge | MIT OR Apache-2.0 |

No audio backend, inference engine, DSP dependency, or runtime crate is added.

## Optional Python cutover

The extension is disabled by default. Build it with `scripts\\build_rust_extension.bat` (which builds and installs the optional wheel) or the crate's maturin command using the `python-extension` feature. After the owner has built it and accepted the parity/audio results, set:

```powershell
$env:KIRA_VOICE_TEXT_RUST = "1"
```

When the flag is absent, Python remains authoritative. If the extension cannot be imported or a native call returns an error, the Python path remains available. The streaming splitter is also switched only under this flag.

## Pitch processing

Pitch is clamped to ±0.55 semitones. PCM is resampled to shift pitch and then WSOLA time-stretched back to the original frame count. The Rust function returns an explicit error if gain or processing would clip; it does not silently saturate samples. The existing Python/ffmpeg implementation remains the fallback until owner A/B listening approval.

## Golden vectors and owner verification

`tests/golden_vectors.json` is the checked-in parity corpus. The generator below refreshes it directly from the existing Python functions; run it before owner parity verification. It has not been executed by the agent under the owner-managed verification rule. Regenerate it from the repository root with:

```powershell
python rust/kira_voice_text/tools/generate_golden_vectors.py
```

The repository owner runs Cargo build/test/clippy, the optional PyO3 import, parity tests, and audio A/B listening. Agents must not run those checks under the tracker testing rule.
