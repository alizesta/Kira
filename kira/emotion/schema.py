"""Static vocabulary shared by Python presentation adapters and the native Rust boundary.

This module contains identifiers only. It does not calculate or mutate emotional state.
"""

EMOTIONS = frozenset({
    "neutral", "happy", "sad", "angry", "fearful", "disgusted", "surprised",
    "curious", "proud", "arrogant", "smug", "playful", "teasing", "tsundere",
    "bored", "frustrated", "affectionate", "flirty", "shy", "embarrassed",
    "jealous", "laughing", "annoyed", "protective", "excited", "thinking",
    "calm", "hopeful", "disappointed", "lonely", "guilty", "grateful",
    "nostalgic", "confident", "confused", "relieved", "content",
})

BEHAVIORS = frozenset({
    "playful", "teasing", "tsundere", "sarcastic", "quiet", "affectionate",
    "clingy", "stubborn", "sulking", "cheerful", "reserved", "protective",
    "focused", "flirty", "curious", "gentle", "formal", "energetic",
})

RELATIONSHIP_KEYS = ("trust", "closeness", "familiarity", "comfort", "tension")

USER_SIGNALS = frozenset({
    "down", "stressed", "hostile", "frustrated", "praise", "flirt", "thanks",
    "excited", "joke", "apology", "goodbye", "jealous", "bored", "achievement",
    "hurt", "gaming",
})

FEEDBACK_CATEGORIES = frozenset({
    "disliked_teasing", "liked_teasing", "liked_support",
    "disliked_formality", "liked_curiosity", "accuracy_correction",
})
