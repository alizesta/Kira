"""Independent postconditions for file tools (HNS-175): after an action the Dispatcher looks at the disk instead of trusting the tool's text.

Only unambiguous checks live here; a tool whose result path may legitimately differ (copy, batch, organise) has none rather than a guess,
because a wrong "not verified" would make the Harness report a real success as a failure.
"""
from __future__ import annotations

import os


def _resolved(policy, value):
    try:
        return policy.check(value, must_exist=False) if value else None
    except Exception:                                          # noqa: BLE001 - a path that cannot be resolved cannot be verified
        return None


def file_verifiers(policy) -> dict:
    """tool name -> check(args, result) -> bool, resolved through the same PathPolicy the tools use."""
    def folder_exists(args, _result):
        path = _resolved(policy, args.get("path"))
        return bool(path) and os.path.isdir(path)

    def file_written(args, _result):
        path = _resolved(policy, args.get("path"))
        if not path or not os.path.isfile(path):
            return False
        return os.path.getsize(path) > 0 or not args.get("content")

    def removed(key):
        def check(args, _result):
            path = _resolved(policy, args.get(key))
            return path is not None and not os.path.lexists(path)
        return check

    def renamed(args, result):
        old = os.path.basename(str(args.get("path") or "").rstrip("\\/"))
        if old.casefold() == str(args.get("new_name") or "").casefold():
            return True                                        # case-only rename: Windows still finds the old spelling
        return removed("path")(args, result)

    def appended(args, _result):
        path = _resolved(policy, args.get("path"))
        if not path or not os.path.isfile(path):
            return False
        tail = str(args.get("content") or "").rstrip()
        if not tail:
            return True
        try:
            with open(path, "rb") as handle:
                handle.seek(max(0, os.path.getsize(path) - len(tail.encode("utf-8")) - 8))
                return tail in handle.read().decode("utf-8")
        except UnicodeDecodeError:
            return os.path.getsize(path) > 0               # another encoding: size alone is all that can be said
        except OSError:
            return False

    def copied(args, _result):
        source, folder = _resolved(policy, args.get("source")), _resolved(policy, args.get("destination_folder"))
        if not source or not folder or not os.path.lexists(source) or not os.path.isdir(folder):
            return False
        name = str(args.get("new_name") or os.path.basename(source.rstrip("\\/")))
        if os.path.lexists(os.path.join(folder, name)):
            return True
        stem = os.path.splitext(name)[0].casefold()           # a collision may have produced a numbered name
        return any(entry.casefold().startswith(stem) for entry in os.listdir(folder))

    return {
        "append_text": appended,
        "copy_item": copied,
        "make_folder": folder_exists,
        "create_file": file_written,
        "write_file": file_written,
        "delete_file": removed("path"),
        "delete_folder": removed("path"),
        "move_file": removed("source"),
        "rename_item": renamed,
    }
