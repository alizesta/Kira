from __future__ import annotations

import json
import threading
import unittest

from kira.harness.store import RunStorePending


class _FakeRuns:
    def __init__(self, pending=()):
        self.pending = dict(pending)
        self.saved = []
        self.taken = []

    def pending_all(self):
        return list(self.pending.items())

    def save_pending(self, run_id, payload):
        self.pending[run_id] = payload
        self.saved.append((run_id, payload))

    def take_pending(self, run_id):
        self.taken.append(run_id)
        return self.pending.pop(run_id, None)


def _wrapper(payload):
    value = RunStorePending.__new__(RunStorePending)
    value.runs = _FakeRuns([("run-1", json.dumps(payload))])
    value._ids = {}
    value.lock = threading.Lock()
    return value


class RustPendingPayloadCompatibilityTests(unittest.TestCase):
    def test_load_decodes_bound_json_args_for_the_existing_ui(self):
        payload = {
            "tool": "delete_file",
            "args": '{"path":"x.txt"}',
            "summary": "Delete x.txt",
            "ticket": "bound-ticket",
            "owner": "session-1",
            "checkpoint": {"v": 1},
        }
        store = _wrapper(payload)

        loaded = store.load()

        self.assertEqual(loaded["session-1"]["args"], {"path": "x.txt"})
        self.assertEqual(store._ids, {"session-1": "run-1"})
        # Loading for the UI must not mutate the exact persisted, ticket-bound payload.
        self.assertEqual(json.loads(store.runs.pending["run-1"])["args"], '{"path":"x.txt"}')

    def test_save_retains_the_exact_ticket_bound_json_argument_string(self):
        payload = {
            "tool": "delete_file",
            "args": '{"path":"x.txt"}',
            "summary": "Delete x.txt",
            "ticket": "bound-ticket",
            "nonce": "nonce-1",
            "expires": 500,
            "owner": "session-1",
            "checkpoint": {"v": 1},
        }
        store = _wrapper(payload)

        store.save("session-1", {
            "tool": "delete_file",
            "args": {"path": "x.txt"},
            "summary": "Delete x.txt",
            "created": 123.0,
        }, "run-1")

        persisted = json.loads(store.runs.pending["run-1"])
        self.assertEqual(persisted["args"], '{"path":"x.txt"}')
        self.assertEqual(persisted["ticket"], "bound-ticket")
        self.assertEqual(persisted["nonce"], "nonce-1")
        self.assertEqual(persisted["expires"], 500)
        self.assertEqual(persisted["summary"], "Delete x.txt")
        self.assertEqual(persisted["checkpoint"], {"v": 1})
        self.assertEqual(persisted["owner"], "session-1")
        self.assertEqual(persisted["created"], 123.0)

    def test_save_drops_ticket_when_ui_args_do_not_match_bound_args(self):
        store = _wrapper({
            "tool": "delete_file",
            "args": '{"path":"x.txt"}',
            "ticket": "bound-ticket",
            "owner": "session-1",
            "checkpoint": {"v": 1},
        })

        store.save("session-1", {
            "tool": "delete_file",
            "args": {"path": "important.txt"},
            "summary": "Delete important file",
        }, "run-1")

        self.assertNotIn("run-1", store.runs.pending)
        self.assertEqual(store.runs.taken, ["run-1"])
        self.assertNotIn("session-1", store._ids)

    def test_load_removes_non_restorable_marker_after_restart(self):
        value = RunStorePending.__new__(RunStorePending)
        value.runs = _FakeRuns([("run-1", json.dumps({"checkpoint_unavailable": True}))])
        value._ids = {}
        value.lock = threading.Lock()

        self.assertEqual(value.load(), {})
        self.assertNotIn("run-1", value.runs.pending)
        self.assertEqual(value.runs.taken, ["run-1"])

    def test_save_does_not_replace_non_restorable_checkpoint_marker(self):
        value = RunStorePending.__new__(RunStorePending)
        value.runs = _FakeRuns([("run-1", json.dumps({"checkpoint_unavailable": True}))])
        value._ids = {"session-1": "run-1"}
        value.lock = threading.Lock()

        value.save("session-1", {
            "tool": "delete_file",
            "args": {"token": "sk-secret"},
            "summary": "Delete",
            "ticket": "sensitive-ticket",
        }, "run-1")

        self.assertEqual(json.loads(value.runs.pending["run-1"]), {"checkpoint_unavailable": True})
        self.assertEqual(value.runs.taken, [])
        self.assertEqual(value._ids, {"session-1": "run-1"})

    def test_save_drops_ui_ticket_when_original_rust_pending_record_is_missing(self):
        value = RunStorePending.__new__(RunStorePending)
        value.runs = _FakeRuns()
        value._ids = {"session-1": "run-1"}
        value.lock = threading.Lock()

        value.save("session-1", {
            "tool": "delete_file",
            "args": {"path": "x.txt"},
            "summary": "Delete x.txt",
        }, "run-1")

        self.assertNotIn("run-1", value.runs.pending)
        self.assertNotIn("session-1", value._ids)

    def test_save_drops_ui_ticket_when_original_rust_payload_is_malformed(self):
        value = RunStorePending.__new__(RunStorePending)
        value.runs = _FakeRuns([("run-1", "{not-json")])
        value._ids = {"session-1": "run-1"}
        value.lock = threading.Lock()

        value.save("session-1", {
            "tool": "delete_file",
            "args": {"path": "x.txt"},
            "summary": "Delete x.txt",
        }, "run-1")

        self.assertNotIn("run-1", value.runs.pending)
        self.assertEqual(value.runs.taken, ["run-1"])
        self.assertNotIn("session-1", value._ids)

    def test_save_drops_ticket_when_signed_approval_metadata_changes(self):
        original = {
            "tool": "delete_file",
            "args": '{"path":"x.txt"}',
            "summary": "Delete x.txt",
            "ticket": "bound-ticket",
            "nonce": "nonce-1",
            "expires": 500,
            "owner": "session-1",
            "checkpoint": {"v": 1},
        }
        changed_values = {
            "summary": "Delete a different file",
            "ticket": "forged-ticket",
            "nonce": "forged-nonce",
            "expires": 501,
            "checkpoint": {"v": 2},
        }
        for field, forged_value in changed_values.items():
            with self.subTest(field=field):
                store = _wrapper(original)
                record = {
                    "tool": "delete_file",
                    "args": {"path": "x.txt"},
                    field: forged_value,
                }
                store.save("session-1", record, "run-1")
                self.assertNotIn("run-1", store.runs.pending)
                self.assertEqual(store.runs.taken, ["run-1"])

    def test_load_drops_malformed_ticket_instead_of_leaving_an_orphan(self):
        store = _wrapper({
            "tool": "delete_file",
            "args": "not-json",
            "owner": "session-1",
            "ticket": "invalid",
        })

        loaded = store.load()

        self.assertEqual(loaded, {})
        self.assertNotIn("run-1", store.runs.pending)
        self.assertEqual(store.runs.taken, ["run-1"])

    def test_save_rejects_a_forged_json_string_argument(self):
        store = _wrapper({
            "tool": "delete_file",
            "args": '{"path":"x.txt"}',
            "ticket": "bound-ticket",
            "owner": "session-1",
            "checkpoint": {"v": 1},
        })

        store.save("session-1", {
            "tool": "delete_file",
            "args": '{"path":"different.txt"}',
            "summary": "Delete another file",
        }, "run-1")

        self.assertNotIn("run-1", store.runs.pending)
        self.assertEqual(store.runs.taken, ["run-1"])

    def test_save_drops_ticket_when_tool_name_changes(self):
        store = _wrapper({
            "tool": "delete_file",
            "args": '{"path":"x.txt"}',
            "ticket": "bound-ticket",
            "owner": "session-1",
            "checkpoint": {"v": 1},
        })

        store.save("session-1", {
            "tool": "write_file",
            "args": {"path": "x.txt"},
            "summary": "Write x.txt",
        }, "run-1")

        self.assertNotIn("run-1", store.runs.pending)
        self.assertEqual(store.runs.taken, ["run-1"])


if __name__ == "__main__":
    unittest.main()
