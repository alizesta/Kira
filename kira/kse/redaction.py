"""Shared conservative redaction for KSE audit and operator-facing reports.

Only recognizable credential formats and user-home paths are masked. This helper
does not make arbitrary diagnostic text safe to expose; callers must still bound
and classify the fields they persist.
"""
from __future__ import annotations

import re


_PRIVATE_KEY_BLOCK = re.compile(
    r"-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----[\s\S]*?"
    r"-----END (?:[A-Z0-9]+ )*PRIVATE KEY-----",
    re.IGNORECASE,
)
_AUTH_SCHEME = re.compile(r"(?i)\b(Bearer|Basic)\s+[A-Za-z0-9._~+/-]+=*")
_KNOWN_TOKEN = re.compile(
    r"(?i)\b(?:"
    r"sk-[A-Za-z0-9_-]{12,}|"
    r"gh[pousr][_-][A-Za-z0-9_-]{12,}|"
    r"github_pat_[A-Za-z0-9_]{12,}|"
    r"glpat-[A-Za-z0-9_-]{12,}|"
    r"npm_[A-Za-z0-9_-]{20,}|"
    r"xox[baprs]-[A-Za-z0-9-]{12,}|"
    r"AIza[0-9A-Za-z_-]{20,}|"
    r"ya29\.[0-9A-Za-z._-]{20,}|"
    r"AKIA[A-Z0-9]{16}|ASIA[A-Z0-9]{16}"
    r")\b",
)
_JWT = re.compile(
    r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b",
)
_SECRET_ASSIGNMENT = re.compile(
    r"(?i)\b((?:api[_-]?key|access[_-]?key(?:[_-]?id)?|"
    r"access[_-]?token|refresh[_-]?token|id[_-]?token|auth[_-]?token|token|"
    r"client[_-]?secret|aws[_-]?secret[_-]?access[_-]?key|"
    r"password|passwd|secret|private[_-]?key|session[_-]?id|"
    r"cookie|authorization|signature|sig)\b\s*[:=]\s*)"
    r'(?:"[^"]*"|\'[^\']*\'|[^\s,;]+)',
)
_PERSONAL_HOME_PATH = re.compile(
    r"(?i)(?:file://)?(?:[a-z]:\\users\\|/users/|/home/|/root/)"
    r"""[^\\/\s"'<>]+(?:[\\/][^\\/\s"'<>]+)*"""
)


def redact_sensitive_text(value: str) -> str:
    """Mask common credentials and personal home paths in a bounded text field."""
    if not isinstance(value, str):
        raise TypeError("redaction input must be text")

    result = _PRIVATE_KEY_BLOCK.sub("[REDACTED PRIVATE KEY]", value)
    result = _AUTH_SCHEME.sub(lambda match: f"{match.group(1)} [REDACTED]", result)
    result = _KNOWN_TOKEN.sub("[REDACTED]", result)
    result = _JWT.sub("[REDACTED]", result)
    result = _SECRET_ASSIGNMENT.sub(r"\1[REDACTED]", result)
    result = _PERSONAL_HOME_PATH.sub("[PRIVATE_PATH]", result)
    return result


__all__ = ["redact_sensitive_text"]
