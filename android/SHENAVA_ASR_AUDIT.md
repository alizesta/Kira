# Shenava offline ASR audit

**Task:** AND-013  
**Implementation state:** source integration complete; release gate remains open  
**Runtime:** sherpa-onnx Android v2.0.3, CPU provider  
**Selected model:** SajjadMajdi/shenava-koochik-fa-int8

## Findings and selected deployment

| Item | Finding |
|---|---|
| Model family | Shenava Koochik v1.0, Persian FastConformer CTC, 114M parameters |
| Selected weights | INT8 ONNX, model card reports approximately 126 MB |
| Vocabulary | 1,025 tokens in `tokens.txt` |
| Input | Mono, 16 kHz PCM |
| Runtime | sherpa-onnx OfflineRecognizer, NeMo EncDec CTC model config |
| Compute | CPU, at most two inference threads |
| App storage | App-private `filesDir/models/shenava/koochik-int8` |
| Network requirement | Internet is needed only to download the model bundle; the inference method reads local files and does not call the network client |
| Android ABIs | App packaging is restricted to `arm64-v8a` and `x86_64` (physical ARM64 and common emulator); 32-bit ARM and x86 are intentionally excluded |
| Model distribution | Download on demand; no 126 MB binary is checked into Git |\n| Immutable upstream revision | `82f4f9f4035f0812a8e7818c71e65d63dcb96347` (verified Hugging Face commit) |

INT8 is selected over the FP32 sherpa export (approximately 459 MB) to reduce installation/storage cost. The model publisher reports 9.3% WER on a 25-clip clean-speech set for INT8 versus 8.9% for FP32. That small, clean benchmark is not a mobile-device quality guarantee. The publisher also reports an RTF of 0.21 on a two-thread laptop CPU; this is not an Android measurement.

## Licensing and attribution

- The selected `SajjadMajdi/shenava-koochik-fa-int8` model card declares Apache-2.0 and attributes the original Shenava Koochik model to Reza2kn.
- The parent `Reza2kn/Shenava-Koochik-v1.0` model card declares Apache-2.0.
- sherpa-onnx v2.0.3 is Apache-2.0.
- Do not substitute similarly named third-party `mah92` INT8 exports: their model cards state CC-BY-NC-4.0, which is non-commercial and a different distribution grant.
- Release packaging must include the exact model LICENSE and sherpa-onnx NOTICE/license materials. The Android source repository currently does not vendor the model weights or license text.

## Preprocessing and offline behavior

- The model expects 16 kHz mono audio.
- Its NeMo ONNX metadata leaves `normalize_type` empty. Do not add per-feature normalization; the model card warns that doing so damages recognition output.
- The runtime uses sherpa-onnx's NeMo CTC configuration and CPU execution provider.
- The ASR repository has no microphone lifecycle. AND-014 owns permission, AudioRecord, audio focus, resampling and recording UX.
- The download client is only used by `downloadModel`; `transcribe` loads the private local ONNX and token files and decodes locally.

## Explicit release blockers

1. **Publisher checksum remains unverified.** The app now downloads from immutable Hugging Face commit `82f4f9f4035f0812a8e7818c71e65d63dcb96347`, not mutable `main`. The upstream file view exposed the model artifact and Xet storage, but this audit could not independently retrieve a publisher-provided SHA-256 for `model.int8.onnx` and `tokens.txt`. The app's locally generated manifest detects subsequent local corruption; it does not authenticate the initial download. Do not call the artifact supply-chain verified until trusted upstream digests are obtained and enforced before installation.
2. No Android device/emulator is available in this execution environment. Native library loading, actual offline transcription, peak RAM, CPU utilization, latency and thermal behavior remain unverified.
3. The published INT8 accuracy/RTF figures are publisher-reported and were not reproduced locally.

AND-016 must measure Persian WER/CER, latency, RAM/CPU and behavior on supported physical hardware. AND-014 must wire microphone permission and capture UX without moving AudioRecord ownership into the model repository.

## Sources

- Model card and license/metrics: https://huggingface.co/SajjadMajdi/shenava-koochik-fa-int8\n- Immutable artifact revision: https://huggingface.co/SajjadMajdi/shenava-koochik-fa-int8/commit/82f4f9f4035f0812a8e7818c71e65d63dcb96347
- Parent model card: https://huggingface.co/Reza2kn/Shenava-Koochik-v1.0
- sherpa-onnx Android setup: https://k2-fsa.github.io/sherpa/onnx/android/build-sherpa-onnx.html
- sherpa-onnx releases: https://github.com/k2-fsa/sherpa-onnx/releases
