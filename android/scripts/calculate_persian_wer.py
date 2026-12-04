#!/usr/bin/env python3
"""Calculate corpus WER for Persian ASR output using only the Python standard library."""

from __future__ import annotations

import argparse
import unicodedata
from pathlib import Path

DIGITS = str.maketrans(
    "۰۱۲۳۴۵۶۷۸۹٠١٢٣٤٥٦٧٨٩",
    "01234567890123456789",
)
LETTER_MAP = str.maketrans({"ي": "ی", "ى": "ی", "ك": "ک", "ۀ": "ه", "ة": "ه"})


def normalize(text: str) -> list[str]:
    text = unicodedata.normalize("NFC", text).translate(LETTER_MAP).translate(DIGITS)
    output: list[str] = []
    for char in text:
        category = unicodedata.category(char)
        if category.startswith("M") or char == "ـ" or char in {"\u200c", "\u200d", "\ufeff"}:
            output.append(" " if char in {"\u200c", "\u200d", "\ufeff"} else "")
        elif category.startswith("P") or category.startswith("S"):
            output.append(" ")
        else:
            output.append(char)
    return "".join(output).split()


def edit_counts(reference: list[str], hypothesis: list[str]) -> tuple[int, int, int]:
    rows = len(reference) + 1
    cols = len(hypothesis) + 1
    cost = [[0] * cols for _ in range(rows)]
    back = [[""] * cols for _ in range(rows)]
    for i in range(1, rows):
        cost[i][0], back[i][0] = i, "D"
    for j in range(1, cols):
        cost[0][j], back[0][j] = j, "I"
    for i in range(1, rows):
        for j in range(1, cols):
            if reference[i - 1] == hypothesis[j - 1]:
                cost[i][j], back[i][j] = cost[i - 1][j - 1], "M"
                continue
            choices = (
                (cost[i - 1][j - 1] + 1, "S"),
                (cost[i - 1][j] + 1, "D"),
                (cost[i][j - 1] + 1, "I"),
            )
            cost[i][j], back[i][j] = min(choices, key=lambda item: item[0])
    substitutions = deletions = insertions = 0
    i, j = len(reference), len(hypothesis)
    while i or j:
        step = back[i][j]
        if step == "S":
            substitutions += 1
            i -= 1
            j -= 1
        elif step == "D":
            deletions += 1
            i -= 1
        elif step == "I":
            insertions += 1
            j -= 1
        else:
            i -= 1
            j -= 1
    return substitutions, deletions, insertions


def read_lines(path: Path) -> list[list[str]]:
    return [normalize(line) for line in path.read_text(encoding="utf-8").splitlines()]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path, help="UTF-8 reference text, one utterance per line")
    parser.add_argument("hypothesis", type=Path, help="UTF-8 ASR transcript, one utterance per line")
    args = parser.parse_args()
    reference = read_lines(args.reference)
    hypothesis = read_lines(args.hypothesis)
    if len(reference) != len(hypothesis):
        parser.error(
            f"line count mismatch: reference={len(reference)}, hypothesis={len(hypothesis)}"
        )
    if not reference or sum(map(len, reference)) == 0:
        parser.error("reference contains no scored words")

    totals = [0, 0, 0]
    reference_words = 0
    for index, (expected, actual) in enumerate(zip(reference, hypothesis), start=1):
        counts = edit_counts(expected, actual)
        totals = [left + right for left, right in zip(totals, counts)]
        reference_words += len(expected)
        errors = sum(counts)
        line_wer = 100.0 * errors / len(expected) if expected else 0.0
        print(
            f"{index:02d}: WER={line_wer:6.2f}% "
            f"S={counts[0]} D={counts[1]} I={counts[2]} "
            f"reference_words={len(expected)}"
        )

    errors = sum(totals)
    corpus_wer = 100.0 * errors / reference_words
    print(
        f"CORPUS: WER={corpus_wer:.2f}% "
        f"S={totals[0]} D={totals[1]} I={totals[2]} "
        f"reference_words={reference_words}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
