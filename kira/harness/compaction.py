"""Context compaction with artifact references and stable prefix (HNS-176)."""
from __future__ import annotations


def compact(messages: list[dict], keep_last: int = 6, max_chars: int = 12000, summarize=None) -> list[dict]:
    """First (system/prefix) message stays byte-identical for caching; old middle turns become one summary."""
    if len(messages) <= keep_last + 1 or sum(len(str(m.get("content", ""))) for m in messages) <= max_chars:
        return list(messages)
    head, middle, tail = messages[:1], messages[1:-keep_last], messages[-keep_last:]
    text = summarize(middle) if summarize else "\n".join(f"{m.get('role')}: {str(m.get('content',''))[:200]}" for m in middle)
    return head + [{"role": "system", "content": "[خلاصه گفتگوی قبلی]\n" + text[:3000]}] + tail
