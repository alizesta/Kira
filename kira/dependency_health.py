"""Validation exceptions for deliberately partial optional package installations."""
from __future__ import annotations

import re

# KittenTTS is installed with --no-deps because Kira uses its lightweight ONNX
# backend, not the upstream PyTorch/vocoder stack. These are the exact upstream
# 0.9.8 dependencies intentionally omitted by requirements-voice-kitten.txt.
_KITTENML_OMITTED_DEPENDENCIES = frozenset({
    "brotli",
    "diffusers",
    "einops",
    "hydra-core",
    "kitten-text-processing",
    "librosa",
    "omegaconf",
    "pyloudnorm",
    "resemble-perth",
    "s3tokenizer",
    "safetensors",
    "scipy",
    "torch",
    "torchaudio",
})
_KITTENML_MISSING_RE = re.compile(
    r"^kittenml\\s+0\\.9\\.8 requires ([A-Za-z0-9_.-]+)(?:\\s*[<>=!~].*)?, which is not installed\\.$",
    re.IGNORECASE,
)


def only_intentionally_omitted_dependencies(output: str) -> bool:
    """Return True only when every pip-check error is a known KittenML 0.9.8 omission."""
    lines = [line.strip() for line in str(output or "").splitlines() if line.strip()]
    if not lines:
        return False
    for line in lines:
        match = _KITTENML_MISSING_RE.fullmatch(line)
        if not match:
            return False
        package = re.sub(r"[-_.]+", "-", match.group(1)).casefold()
        if package not in _KITTENML_OMITTED_DEPENDENCIES:
            return False
    return True
