"""Canonical trait keys and fallback baseline for character profiles.

Each profile supplies its own stable baseline. Rust validates and owns learned trait changes;
this module contains profile defaults only, never learning thresholds or feedback rules.
"""

BASE_TRAITS = {
    "playfulness": 0.78,
    "warmth": 0.76,
    "curiosity": 0.72,
    "confidence": 0.78,
    "assertiveness": 0.62,
    "teasing": 0.68,
    "empathy": 0.84,
    "independence": 0.58,
    "patience": 0.70,
    "carefulness": 0.76,
}

