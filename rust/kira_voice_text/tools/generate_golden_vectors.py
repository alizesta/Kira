"""Generate Rust golden vectors from Kira's current Python speech implementation."""
from __future__ import annotations

import json
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
os.environ.pop("KIRA_VOICE_TEXT_RUST", None)  # always capture the Python reference path
sys.path.insert(0, str(ROOT))

from kira.local_voice import normalize_persian_tts_text
from kira.speech_text import normalize_fa
from kira.speech_split import StreamSplitter, split_sentences
from kira.voice import clean_for_speech
from kira.voice_prosody import expand_persian_numbers

CASES = [
    "ي ك  می خوام",
    "سلام!!!   خوبی؟",
    "می‌خوام کیرا رو صدا کنم.",
    "مدل ChatGPT روی GPU",
    "سلام کیرا. حالت چطوره؟",
    "این یک متن برای تست پاکسازی است 😊",
    "امروز ۱۲۳ نفر اومدن",
    "سال 2026",
    "امروز 1404/09/11 ساعت 12:30",
]
vectors = []
for text in CASES:
    vectors.append({
        "input": text,
        "normalize_fa": normalize_fa(text),
        "normalize_tts": normalize_persian_tts_text(text),
        "split": split_sentences(text),
        "clean": clean_for_speech(text),
        "numbers": expand_persian_numbers(text),
    })

chunks = ["نسخه 3.", "5 تمام شد. ", "جمله بعدی؟"]
splitter = StreamSplitter()
streamed = []
for chunk in chunks:
    streamed.extend(splitter.push(chunk))
streamed.extend(splitter.flush())
vectors.append({
    "input": "نسخه 3.5 تمام شد. جمله بعدی؟",
    "stream_chunks": chunks,
    "stream_split": streamed,
})

target = ROOT / "rust" / "kira_voice_text" / "tests" / "golden_vectors.json"
target.write_text(json.dumps(vectors, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print(f"Wrote {len(vectors)} Python-generated vectors to {target}")
