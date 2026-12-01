"""Read-only, repeatable import of pre-Rust persona and evidence memory."""
from __future__ import annotations

import hashlib
import json
import logging
import sqlite3
from datetime import date
from pathlib import Path
from typing import Any

_log = logging.getLogger(__name__)

MAX_MIGRATION_ITEMS = 100_000
MAX_EVIDENCE_PER_FACT = 100_000
MAX_TOTAL_EVIDENCE = 1_000_000


def _stamp(value: Any, default: int = 0) -> int:
    try:
        number = float(value)
        if number == number and abs(number) != float("inf"):
            return max(0, int(number))
    except (TypeError, ValueError, OverflowError):
        pass
    return max(0, int(default))


def _legacy_supersedes(value: Any) -> list[str]:
    if value is None or value == "":
        return []
    if isinstance(value, str):
        try:
            value = json.loads(value)
        except json.JSONDecodeError as exc:
            raise RuntimeError("Legacy fact has malformed supersedes JSON") from exc
    if not isinstance(value, list) or any(not isinstance(item, str) or not item.strip() for item in value):
        raise RuntimeError("Legacy fact supersedes must be a list of non-empty IDs")
    return list(dict.fromkeys(value))


def _legacy_persona_id(kind: str, text: str) -> str:
    return hashlib.sha1(f"{kind}|{text}".encode("utf-8")).hexdigest()[:8]


def _require_list(payload: dict, key: str, source: str) -> list:
    value = payload.get(key, [])
    if not isinstance(value, list):
        raise RuntimeError(f"Legacy memory field {key!r} in {source} must be a list")
    if len(value) > MAX_MIGRATION_ITEMS:
        raise RuntimeError(f"Legacy memory field {key!r} in {source} exceeds the import limit")
    return value


def _read_json(path: Path) -> dict:
    if not path.exists():
        return {}
    try:
        payload = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeError, json.JSONDecodeError) as exc:
        raise RuntimeError(f"Cannot safely migrate legacy memory file {path.name}: {exc}") from exc
    if not isinstance(payload, dict):
        raise RuntimeError(f"Legacy memory file {path.name} must contain a JSON object")
    return payload


def _read_evidence_database(path: Path) -> tuple[list[dict], dict, list[dict]]:
    if not path.exists():
        return [], {}, []
    uri = path.resolve().as_uri() + "?mode=ro"
    try:
        connection = sqlite3.connect(uri, uri=True, timeout=3)
        connection.row_factory = sqlite3.Row
        try:
            integrity = connection.execute("PRAGMA quick_check").fetchone()
            if not integrity or integrity[0] != "ok":
                raise RuntimeError(f"Legacy evidence database {path.name} failed read-only integrity check")
            tables = {row[0] for row in connection.execute("SELECT name FROM sqlite_master WHERE type='table'")}
            if "facts" not in tables:
                raise RuntimeError(f"Legacy evidence database {path.name} has no facts table")
            facts_count = int(connection.execute("SELECT COUNT(*) FROM facts").fetchone()[0])
            if facts_count > MAX_MIGRATION_ITEMS:
                raise RuntimeError(f"Legacy evidence database {path.name} exceeds the {MAX_MIGRATION_ITEMS} fact import limit")
            if "evidence" in tables:
                evidence_count = int(connection.execute("SELECT COUNT(*) FROM evidence").fetchone()[0])
                if evidence_count > MAX_TOTAL_EVIDENCE:
                    raise RuntimeError(f"Legacy evidence database {path.name} exceeds the {MAX_TOTAL_EVIDENCE} evidence import limit")
                oversized_fact = connection.execute(
                    "SELECT fact_id, COUNT(*) FROM evidence GROUP BY fact_id HAVING COUNT(*) > ? LIMIT 1",
                    (MAX_EVIDENCE_PER_FACT,),
                ).fetchone()
                if oversized_fact:
                    raise RuntimeError(f"Legacy fact {oversized_fact[0]!r} exceeds the per-fact evidence import limit")
            if "quarantine" in tables:
                quarantine_count = int(connection.execute("SELECT COUNT(*) FROM quarantine").fetchone()[0])
                if quarantine_count > MAX_MIGRATION_ITEMS:
                    raise RuntimeError(f"Legacy evidence database {path.name} exceeds the quarantine import limit")
            facts_rows = [dict(row) for row in connection.execute("SELECT * FROM facts")]
            evidence_by_fact: dict[str, list[dict]] = {}
            if "evidence" in tables:
                for row in connection.execute("SELECT * FROM evidence ORDER BY id"):
                    item = dict(row)
                    evidence_by_fact.setdefault(str(item.get("fact_id") or ""), []).append(item)
            meta = {}
            if "meta" in tables:
                meta = {str(row[0]): str(row[1]) for row in connection.execute("SELECT key,value FROM meta")}
            quarantine = []
            if "quarantine" in tables:
                quarantine = [
                    {"reason": str(row["reason"] or "").strip() or "legacy quarantine",
                     "payload": str(row["payload"] or "{}"),
                     "created_at": _stamp(row["created_at"])}
                    for row in connection.execute("SELECT reason,payload,created_at FROM quarantine ORDER BY id")
                ]
            output = []
            for row in facts_rows:
                old_id = str(row.get("id") or "")
                persona_id = str(row.get("persona_id") or "").strip()
                legacy_id = persona_id or f"ev:{old_id}"
                proofs = []
                seen_quotes: set[str] = set()
                for proof in evidence_by_fact.get(old_id, []):
                    quote = str(proof.get("quote") or "")
                    # The Rust evidence table has a unique (character, fact, quote)
                    # constraint. Normalize the source bundle to that same identity
                    # so duplicate legacy rows do not make verification impossible.
                    if not quote.strip() or quote in seen_quotes:
                        continue
                    seen_quotes.add(quote)
                    proofs.append({
                        "message_id": proof.get("message_id"),
                        "speaker": str(proof.get("speaker") or "user"),
                        "quote": quote,
                        "created_at": _stamp(proof.get("created_at")),
                    })
                valid_from = _stamp(row.get("valid_from"), _stamp(row.get("created_at")))
                output.append({
                    "legacy_id": legacy_id,
                    "legacy_aliases": [old_id] if old_id else [],
                    "supersedes": _legacy_supersedes(row.get("supersedes")) ,
                    "subject": str(row.get("subject") or "user"),
                    "predicate": str(row.get("predicate") or "note"),
                    "value": str(row.get("value") or row.get("text") or ""),
                    "text": str(row.get("text") or row.get("value") or ""),
                    "category": str(row.get("category") or "unverified"),
                    "status": str(row.get("status") or "active"),
                    "tier": "archive" if str(row.get("tier") or "") == "archive" else "active",
                    "valid_from": valid_from,
                    "valid_to": _stamp(row.get("valid_to")) if row.get("valid_to") is not None else None,
                    "created_at": _stamp(row.get("created_at"), valid_from),
                    "updated_at": _stamp(row.get("updated_at"), valid_from),
                    "evidence": proofs,
                })
            return output, meta, quarantine
        finally:
            connection.close()
    except sqlite3.Error as exc:
        raise RuntimeError(f"Cannot safely read legacy evidence database {path.name}: {exc}") from exc


def _persona_bundle(data_dir: Path, character_id: str) -> tuple[dict, dict]:
    persona_path = data_dir / ("kira_persona_memory.json" if character_id == "kira"
                               else f"kira_persona_memory_{character_id}.json")
    persona = _read_json(persona_path)
    bundle: dict[str, Any] = {"facts": [], "summaries": [], "voice": [], "habits": None, "quarantine": [], "metadata": {}}

    persona_fact_count = 0
    for group, category in (("facts", "permanent"), ("moments", "event")):
        values = _require_list(persona, group, persona_path.name)
        persona_fact_count += len(values)
        if persona_fact_count > MAX_MIGRATION_ITEMS:
            raise RuntimeError(f"Legacy facts and moments in {persona_path.name} exceed the combined import limit")
        for index, item in enumerate(values):
            if not isinstance(item, dict):
                raise RuntimeError(f"Legacy {group} record {index} in {persona_path.name} is not an object")
            text = str(item.get("text") or "").strip()
            if not text:
                raise RuntimeError(f"Legacy {group} record {index} in {persona_path.name} has no text")
            kind = str(item.get("kind") or ("event" if group == "moments" else "note"))
            timestamp = _stamp(item.get("ts"))
            legacy_id = str(item.get("id") or _legacy_persona_id(kind, text))
            valid_to = None
            if group == "moments":
                ttl = {"event": 45, "promise": 30, "joke": 120}.get(kind, 45)
                valid_to = timestamp + ttl * 86_400 if timestamp else None
            bundle["facts"].append({
                "legacy_id": legacy_id, "legacy_aliases": [legacy_id], "supersedes": [],
                "subject": "user", "predicate": kind,
                "value": text, "text": text, "category": "event" if group == "moments" else category,
                "status": "active", "tier": "active", "valid_from": timestamp,
                "valid_to": valid_to, "created_at": timestamp, "updated_at": timestamp,
                "evidence": [],
            })

    summaries = _require_list(persona, "summaries", persona_path.name)
    for index, item in enumerate(summaries):
        if not isinstance(item, dict):
            raise RuntimeError(f"Legacy summary record {index} in {persona_path.name} is not an object")
        text = str(item.get("text") or "").strip()
        if not text:
            raise RuntimeError(f"Legacy summary record {index} in {persona_path.name} has no text")
        ts = _stamp(item.get("ts"))
        legacy_id = str(item.get("id") or f"legacy-summary-{index}-{hashlib.sha1(text.encode()).hexdigest()[:12]}")
        source_ids = item.get("source_ids", [])
        if isinstance(source_ids, str):
            try:
                source_ids = json.loads(source_ids)
            except json.JSONDecodeError as exc:
                raise RuntimeError(f"Legacy summary {legacy_id!r} has malformed source_ids JSON") from exc
        if not isinstance(source_ids, list):
            raise RuntimeError(f"Legacy summary {legacy_id!r} source_ids must be a list")
        bundle["summaries"].append({
            "id": legacy_id, "text": text, "ts": ts,
            "count": _stamp(item.get("count")), "source_ids": source_ids,
        })

    unique_summaries: dict[str, dict] = {}
    for summary in bundle["summaries"]:
        previous = unique_summaries.get(summary["id"])
        if previous is not None and previous != summary:
            raise RuntimeError(f"Conflicting legacy summaries share ID {summary['id']!r}")
        unique_summaries.setdefault(summary["id"], summary)
    bundle["summaries"] = list(unique_summaries.values())

    if character_id == "kira":
        voice = _require_list(persona, "voice", persona_path.name)
    else:
        voice_path = data_dir / "characters" / character_id / "voice_memory.json"
        voice_data = _read_json(voice_path)
        voice = _require_list(voice_data, "voice", voice_path.name)
    if any(not isinstance(item, str) for item in voice):
        raise RuntimeError(f"Legacy voice records in {persona_path.name} must all be strings")
    unique_voice = list(dict.fromkeys(item for item in voice if item.strip()))
    bundle["voice"] = [
            {"id": "legacy-voice-" + hashlib.sha1(text.encode("utf-8")).hexdigest()[:16],
             "text": text, "ts": index}
        for index, text in enumerate(unique_voice)
    ]

    habits = persona.get("habits")
    if habits is not None:
        if not isinstance(habits, dict):
            raise RuntimeError(f"Legacy habits in {persona_path.name} must be an object")
        hours = habits.get("hours", [0] * 24)
        if not isinstance(hours, list) or len(hours) != 24:
            raise RuntimeError(f"Legacy habit hours in {persona_path.name} must contain 24 counters")
        days = habits.get("days", [])
        if not isinstance(days, list):
            raise RuntimeError(f"Legacy habit days in {persona_path.name} must be a list")
        normalized_days = []
        for day in days:
            if not isinstance(day, (str, int, float)):
                raise RuntimeError(f"Legacy habit day in {persona_path.name} has an unsupported value")
            day_text = str(day)
            if len(day_text) != 10 or day_text[4:5] != "-" or day_text[7:8] != "-":
                raise RuntimeError(f"Legacy habit day {day!r} in {persona_path.name} is malformed")
            try:
                date.fromisoformat(day_text)
            except ValueError as exc:
                raise RuntimeError(f"Legacy habit day {day!r} in {persona_path.name} is malformed") from exc
            normalized_days.append(day_text)
        unique_days = list(dict.fromkeys(normalized_days))
        if len(unique_days) > 400:
            raise RuntimeError(f"Legacy habit days in {persona_path.name} exceed the 400-day storage limit")
        hour_counts = [_stamp(value) for value in hours]
        messages = _stamp(habits.get("messages"))
        chars = _stamp(habits.get("chars"))
        first_seen_raw = habits.get("first_seen")
        first_seen = _stamp(first_seen_raw) if first_seen_raw is not None else None
        first_seen_date = habits.get("first_seen_date")
        if first_seen_date is not None:
            if not isinstance(first_seen_date, str):
                raise RuntimeError(f"Legacy first_seen_date in {persona_path.name} is malformed")
            if len(first_seen_date) != 10 or first_seen_date[4:5] != "-" or first_seen_date[7:8] != "-":
                raise RuntimeError(f"Legacy first_seen_date in {persona_path.name} is malformed")
            try:
                date.fromisoformat(first_seen_date)
            except ValueError as exc:
                raise RuntimeError(f"Legacy first_seen_date in {persona_path.name} is malformed") from exc
        if any(value > 1_000_000_000 for value in hour_counts + [messages, chars]):
            raise RuntimeError(f"Legacy habit counters in {persona_path.name} exceed the Rust storage limit")
        if first_seen is not None and first_seen > 4_102_444_800:
            raise RuntimeError(f"Legacy first_seen in {persona_path.name} exceeds the supported timestamp range")
        bundle["habits"] = {
            "hours": hour_counts,
            "messages": messages,
            "chars": chars,
            "first_seen": first_seen,
            "first_seen_date": first_seen_date,
            "days": unique_days,
        }
    bundle["metadata"]["summarized"] = str(_stamp(persona.get("summarized")))
    return bundle, persona


def build_legacy_bundle(data_dir: Path, character_id: str) -> tuple[dict, dict]:
    bundle, _ = _persona_bundle(data_dir, character_id)
    evidence_path = (data_dir / "kira_evidence.sqlite3" if character_id == "kira"
                     else data_dir / "characters" / character_id / "kira_evidence.sqlite3")
    evidence_facts, meta, quarantine = _read_evidence_database(evidence_path)
    unique_quarantine = {}
    for item in quarantine:
        key = (item["reason"], item["payload"], item["created_at"])
        unique_quarantine.setdefault(key, item)
    bundle["quarantine"] = list(unique_quarantine.values())

    # Evidence-backed rows are imported first. A persona_id maps them onto the
    # original editable-list ID; unlinked rows retain the legacy ev:<id> key.
    merged: dict[str, dict] = {}
    identity_fields = (
        "subject", "predicate", "value", "text", "category", "status",
        "tier", "valid_from", "valid_to",
    )
    for item in evidence_facts:
        key = item["legacy_id"]
        current = merged.get(key)
        if current is None:
            merged[key] = item
        else:
            conflicts = [
                field for field in identity_fields
                if current.get(field) != item.get(field)
            ]
            if conflicts:
                raise RuntimeError(
                    f"Conflicting legacy evidence facts share persona ID {key!r}: "
                    + ", ".join(conflicts)
                )
            current["evidence"].extend(item.get("evidence", []))
            current["legacy_aliases"] = list(dict.fromkeys(
                list(current.get("legacy_aliases", [])) + list(item.get("legacy_aliases", []))
            ))
            current["supersedes"] = list(dict.fromkeys(
                current.get("supersedes", []) + item.get("supersedes", [])
            ))
    persona_facts: dict[str, dict] = {}
    for item in bundle["facts"]:
        key = item["legacy_id"]
        current = persona_facts.get(key)
        if current is None:
            persona_facts[key] = item
            continue
        conflicts = [
            field for field in identity_fields
            if current.get(field) != item.get(field)
        ]
        if conflicts:
            raise RuntimeError(
                f"Conflicting persona facts share legacy ID {key!r}: "
                + ", ".join(conflicts)
            )
        current["legacy_aliases"] = list(dict.fromkeys(
            current.get("legacy_aliases", []) + item.get("legacy_aliases", [])
        ))
    for key, item in persona_facts.items():
        merged.setdefault(key, item)

    # Multiple evidence rows can point at the same persona fact. Deduplicate only
    # after merging those rows, because SQLite's native identity is (fact, quote),
    # not (legacy evidence row, quote).
    for item in merged.values():
        unique_evidence = []
        seen_quotes: set[str] = set()
        for proof in item.get("evidence", []):
            quote = str(proof.get("quote") or "")
            if not quote.strip() or quote in seen_quotes:
                continue
            seen_quotes.add(quote)
            unique_evidence.append(proof)
        item["evidence"] = unique_evidence

    bundle["facts"] = list(merged.values())

    bundle["metadata"].update({
        "history_watermark": str(_stamp(meta.get("seen_upto"))),
        "writer_cursor": str(_stamp(meta.get("writer_upto"))),
    })
    bundle["legacy_evidence_rows"] = sum(len(item.get("evidence", [])) for item in bundle["facts"])
    return bundle, {
        "facts": len(bundle["facts"]),
        "evidence": bundle["legacy_evidence_rows"],
        "summaries": len(bundle["summaries"]),
        "voice": len(bundle["voice"]),
        "quarantine": len(bundle["quarantine"]),
        "habits": bool(bundle.get("habits")),
    }


def migrate_character(engine, data_dir: Path, character_id: str) -> dict:
    """Import once per character; verify native row counts before sealing the migration marker."""
    marker = engine.get_cursor("legacy_migration_v1")
    if marker == "complete":
        return {"status": "already_migrated"}

    bundle, expected = build_legacy_bundle(Path(data_dir), character_id)
    imported = json.loads(engine.import_legacy_bundle_json(json.dumps(bundle, ensure_ascii=False), 0))
    if not isinstance(imported, dict):
        raise RuntimeError("Legacy memory importer returned an invalid report")
    rejected = int(imported.get("rejected", 0))
    if rejected:
        raise RuntimeError(f"Legacy memory migration rejected {rejected} source records; marker was not committed")
    for category in ("facts", "summaries", "voice", "quarantine"):
        if int(imported.get(category, 0)) != int(expected[category]):
            raise RuntimeError(f"Legacy memory migration did not process every {category} record")
    actual = json.loads(engine.verification_json())
    # Existing rows may be present after an interrupted import; they are safe only
    # when all expected categories are now represented in the native store.
    expected_fact_ids = {str(item["legacy_id"]) for item in bundle["facts"]}
    actual_fact_ids = {str(value) for value in actual.get("fact_origins", [])}
    expected_summary_ids = {str(item["id"]) for item in bundle["summaries"]}
    actual_summary_ids = {str(value) for value in actual.get("summary_ids", [])}
    expected_voice_ids = {str(item["id"]) for item in bundle["voice"] if isinstance(item, dict)}
    actual_voice_ids = {str(value) for value in actual.get("voice_ids", [])}
    checks = {
        "rejected legacy rows": int(imported.get("rejected", 0)) == 0,
        "fact origins": expected_fact_ids.issubset(actual_fact_ids),
        "evidence": actual.get("evidence", 0) >= expected["evidence"],
        "summary IDs": expected_summary_ids.issubset(actual_summary_ids),
        "voice IDs": expected_voice_ids.issubset(actual_voice_ids),
        "quarantine": actual.get("quarantine", 0) >= expected["quarantine"],
        "habits": not expected["habits"] or bool(actual.get("habits")),
    }
    failed = [key for key, passed in checks.items() if not passed]
    if failed:
        raise RuntimeError("Legacy memory migration verification failed for: " + ", ".join(failed))
    engine.set_cursor("legacy_migration_v1", "complete")
    _log.info("Imported legacy memory for %s: %s", character_id, imported)
    return {"status": "migrated", "expected": expected, "actual": actual, "imported": imported}
