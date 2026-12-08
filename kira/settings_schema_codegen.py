#!/usr/bin/env python3
"""Generate the Rust Settings schema projection from the canonical Python schema.

This script runs only during development/build. The installed Rust runtime reads the
generated JSON and does not import or execute the Python settings implementation.
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from kira.settings_catalog import SETTING_SPECS
from kira.settings_schema import DEFAULTS, SETTINGS_SCHEMA_VERSION


def build_document() -> dict[str, object]:
    return {
        "schema_version": SETTINGS_SCHEMA_VERSION,
        "defaults": DEFAULTS,
        "specs": [spec.to_public_dict() for spec in SETTING_SPECS],
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()

    output = args.output.resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    payload = json.dumps(
        build_document(),
        ensure_ascii=False,
        allow_nan=False,
        indent=2,
    ) + "\n"
    output.write_text(payload, encoding="utf-8", newline="\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
