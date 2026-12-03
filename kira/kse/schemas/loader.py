"""Read-only access to the canonical KSE v1 JSON Schema documents."""
from __future__ import annotations

import json
from importlib.resources import files
from typing import Final

_SCHEMA_FILES: Final = {
    "common": "common.schema.json",
    "security": "security.schema.json",
    "workflow": "workflow.schema.json",
    "evidence": "evidence.schema.json",
}


def schema_names() -> tuple[str, ...]:
    """Return the stable names of the bundled v1 schema documents."""
    return tuple(_SCHEMA_FILES)


def load_schema(name: str) -> dict:
    """Load a bundled schema as JSON; this does not perform instance validation."""
    try:
        filename = _SCHEMA_FILES[name]
    except (KeyError, TypeError) as exc:
        raise ValueError(f"Unknown KSE v1 schema: {name!r}") from exc

    resource = files(__package__).joinpath(filename)
    try:
        document = json.loads(resource.read_text(encoding="utf-8"))
    except (OSError, UnicodeError, json.JSONDecodeError) as exc:
        raise RuntimeError(f"Unable to load KSE v1 schema {name!r}") from exc

    expected_id = f"https://kira.local/schemas/v1/{filename}"
    if document.get("$id") != expected_id:
        raise RuntimeError(f"KSE v1 schema identity mismatch: {name!r}")
    return document


__all__ = ["load_schema", "schema_names"]
