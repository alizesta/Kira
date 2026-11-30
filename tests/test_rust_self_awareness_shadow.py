import json
import tempfile
import threading
import unittest
from pathlib import Path

from kira.emotion.rust_self_awareness_shadow import RustSelfAwarenessShadow


class FakeFacade:
    def __init__(self):
        self.snapshots = {}
        self.learning = {}
        self.memories = {}

    def register_json(self, payload, now, runtime_config_json=None, emotional_state_json=None):
        data = json.loads(payload)
        self.snapshots[data["id"]] = {"character_id": data["id"], "profile": data, "captured_at": now}
        self.learning[data["id"]] = {"character_id": data["id"]}
        self.memories[data["id"]] = []

    def observe_user_turn_json(self, cid, signals, model, weight, now):
        self.snapshots[cid]["turn"] = [json.loads(signals), json.loads(model), weight, now]

    def apply_event_json(self, payload):
        event = json.loads(payload)
        cid = event["character_id"]
        self.snapshots[cid].setdefault("events", []).append(event)
        body = event.get("payload", {})
        if body.get("kind") == "memory_created":
            self.memories[cid].append(body["memory"])
        elif body.get("kind") == "memory_reinforced":
            for memory in self.memories[cid]:
                if memory["id"] == body["memory_id"]:
                    memory["impact"] = min(100.0, memory["impact"] + body["impact_delta"])
                    memory["reinforced_at"] = int(event["occurred_at"])
                    memory["reinforcements"] += 1
                    break
        elif body.get("kind") == "memories_pruned":
            now = int(event["occurred_at"])
            self.memories[cid] = [
                memory for memory in self.memories[cid]
                if now - memory["reinforced_at"] <= (45 if memory["kind"] == "interaction" else 90) * 86_400
            ]
        return True

    def observe_reply_json(self, cid, emotions, intensity, now):
        self.snapshots[cid]["reply"] = [json.loads(emotions), intensity, now]

    def observe_feedback(self, cid, category, now):
        self.snapshots[cid]["feedback"] = [category, now]

    def rollback_learning(self, cid, version, now):
        self.learning[cid]["rolled_back_to"] = version
        self.learning[cid]["rollback_at"] = now
        return version + 1

    def replace_self_model_json(self, cid, payload, now):
        self.snapshots[cid]["self_model"] = json.loads(payload)

    def record_uncertainty(self, cid):
        self.snapshots[cid]["uncertainty"] = self.snapshots[cid].get("uncertainty", 0) + 1
        return self.snapshots[cid]["uncertainty"]

    def record_error_json(self, cid, evidence, now):
        self.snapshots[cid]["errors"] = [json.loads(evidence), now]
        return len(self.snapshots[cid]["errors"][0])

    def publish_reflection_json(self, cid, payload, now):
        self.snapshots[cid]["reflection"] = [json.loads(payload), now]

    def record_verified_correction_json(self, cid, evidence_ids_json, now):
        evidence_ids = json.loads(evidence_ids_json)
        if not evidence_ids:
            raise ValueError("evidence IDs required")
        model = self.snapshots[cid].get("self_model")
        if model is not None:
            model["verified_corrections"] = model.get("verified_corrections", 0) + 1
            return model["verified_corrections"]
        self.snapshots[cid]["corrections"] = [evidence_ids, now]
        return len(evidence_ids)

    def view_json(self, cid, now):
        return json.dumps({"character_id": cid, "now": now})

    def snapshot_json(self, cid, now):
        self.snapshots[cid]["captured_at"] = now
        snapshot = dict(self.snapshots[cid])
        snapshot["emotional_memories"] = list(self.memories[cid])
        return json.dumps({"schema_version": 4, "character_id": cid, "captured_at": now,
                           "snapshot": snapshot, "learning_json": json.dumps(self.learning[cid])})

    def view_json(self, cid, now):
        return json.dumps({
            "character_id": cid,
            "emotional_state_json": json.dumps({
                "emotions": {"happy": 42.0, "sad": 12.0},
                "behaviors": {"playful": 22.0},
                "energy": 68.0,
                "relationship": {"trust": 61.0, "closeness": 34.0, "tension": 8.0},
                "last_interaction": 95.0,
                "last_user_signals": ["stressed"],
                "recent_events": [],
                "active_emotion": "happy",
                "emotion_momentum": {"happy": 2.0},
            }),
            "learning": {"profile": {"traits": {"warmth": 0.72}}},
            "memory_count": len(self.memories[cid]),
        })

    def learning_json(self, cid):
        return json.dumps(self.learning[cid])

    def restore_snapshot_json(self, cid, payload, now):
        aggregate = json.loads(payload)
        self.snapshots[cid] = aggregate["snapshot"]
        self.learning[cid] = json.loads(aggregate["learning_json"])
        self.memories[cid] = list(aggregate["snapshot"].get("emotional_memories", []))

    def restore_memories_json(self, cid, payload, now):
        records = json.loads(payload)
        if any(item.get("character_id") != cid for item in records):
            raise ValueError("scope mismatch")
        self.memories[cid] = records

    def create_memory_json(self, cid, payload, now):
        self.memories[cid].append(json.loads(payload))
        return "created"

    def reinforce_memory(self, cid, memory_id, impact_delta, now):
        for item in self.memories[cid]:
            if item["id"] == memory_id:
                item["impact"] = min(100.0, item["impact"] + impact_delta)
                item["reinforced_at"] = now
                item["reinforcements"] += 1
                return
        raise ValueError("not found")

    def recall_memories_json(self, cid, query, now, limit):
        return json.dumps(self.memories[cid][:limit])

    def memories_json(self, cid, now):
        return json.dumps(self.memories[cid])

    def restore_shadow_json(self, cid, snapshot, learning, now):
        self.snapshots[cid] = json.loads(snapshot)
        self.learning[cid] = json.loads(learning)

    def restore_learning_json(self, cid, payload, now):
        self.learning[cid] = json.loads(payload)


class ShadowAdapterContracts(unittest.TestCase):
    def test_legacy_learning_profile_is_seeded_into_rust_registration(self):
        from kira.character.traits import BASE_TRAITS

        facade = FakeFacade()
        adapter = RustSelfAwarenessShadow(facade, ".")
        traits = dict(BASE_TRAITS)
        traits["warmth"] = min(1.0, traits["warmth"] + 0.04)
        python_state = {
            "updated": 95.0,
            "personality_traits": traits,
            "feedback_evidence": {
                "liked_support": {"count": 2, "applied": 1, "last_at": 90.0},
            },
        }

        adapter.register(
            "kira", "Kira", BASE_TRAITS, 100.0, python_state=python_state,
        )

        learning = facade.learning["kira"]
        self.assertEqual(learning["schema_version"], 1)
        self.assertEqual(learning["character_id"], "kira")
        self.assertAlmostEqual(learning["profile"]["traits"]["warmth"], traits["warmth"])
        self.assertEqual(learning["profile"]["evidence"]["liked_support"], {
            "count": 2, "applied": 1, "last_at": 90.0,
        })
        self.assertEqual(learning["revision"]["version"], 0)

    def test_character_scope_and_adapter_calls(self):
        facade = FakeFacade()
        adapter = RustSelfAwarenessShadow(facade, ".")
        adapter.register("kira", "Kira", {}, 10.0)
        adapter.register("ren", "Ren", {}, 10.0)
        adapter.observe_user_turn("kira", ["praise"], ["thanks"], 0.6, 11.0)
        adapter.observe_reply("kira", ["happy"], 35.0, 12.0)
        adapter.observe_feedback("kira", "liked_support", 13.0)
        feedback_event = facade.snapshots["kira"]["events"][-1]
        self.assertEqual(feedback_event["payload"]["kind"], "feedback")
        self.assertEqual(feedback_event["payload"]["category"], "liked_support")
        self.assertEqual(feedback_event["payload"]["evidence_confidence"], 1.0)
        self.assertEqual(feedback_event["provenance"], "classifier")
        self.assertEqual(adapter.view("kira", 14.0)["character_id"], "kira")
        self.assertNotIn("turn", facade.snapshots["ren"])
        self.assertNotIn("reply", facade.snapshots["ren"])
        self.assertNotIn("feedback", facade.snapshots["ren"])


    def test_canonical_event_adapter_forwards_scoped_typed_envelope(self):
        facade = FakeFacade()
        adapter = RustSelfAwarenessShadow(facade, ".")
        adapter.register("kira", "Kira", {}, 10.0)
        adapter.register("ren", "Ren", {}, 10.0)
        event = {"event_id": "evt-1", "character_id": "kira", "occurred_at": 11.0,
                 "confidence": 0.7, "provenance": "classifier",
                 "payload": {"kind": "user_message", "signals": ["praise"]}}
        self.assertTrue(adapter.apply_event(event))
        self.assertEqual(facade.snapshots["kira"]["events"], [event])
        self.assertNotIn("events", facade.snapshots["ren"])
        with self.assertRaises(ValueError):
            adapter.apply_event({**event, "character_id": "bad id"})

    def test_live_memory_observation_uses_typed_aggregate_event_and_persists(self):
        facade = FakeFacade()
        with tempfile.TemporaryDirectory() as directory:
            adapter = RustSelfAwarenessShadow(facade, directory)
            adapter.register("kira", "Kira", {}, 10.0)
            mirrored = []
            mirror = lambda event: (mirrored.append(event["event_id"]) or True)
            self.assertTrue(adapter.observe_memory(
                "kira", "interaction", "The user felt stressed before an exam",
                16.0, 11.0, "stressed", mirror=mirror,
            ))
            event = facade.snapshots["kira"]["events"][-1]
            self.assertEqual(event["provenance"], "system")
            self.assertEqual(event["payload"]["kind"], "memory_created")
            memory = event["payload"]["memory"]
            self.assertEqual(memory["character_id"], "kira")
            self.assertEqual(memory["provenance"], {"user_interaction": {"signal": "stressed"}})
            self.assertEqual(memory["impact"], 16.0)
            self.assertTrue(adapter.observe_memory(
                "kira", "interaction", "The user felt stressed before an exam",
                16.0, 12.0, "stressed", mirror=mirror,
            ))
            self.assertEqual(len(mirrored), 2)
            reinforcement = facade.snapshots["kira"]["events"][-1]
            self.assertEqual(reinforcement["payload"], {
                "kind": "memory_reinforced", "memory_id": memory["id"], "impact_delta": 4.0,
            })
            sidecar = Path(directory) / "kira.self_awareness.shadow.json"
            self.assertTrue(sidecar.is_file())
            aggregate = json.loads(sidecar.read_text(encoding="utf-8"))["aggregate"]
            self.assertEqual(aggregate["schema_version"], 4)
            self.assertEqual(aggregate["character_id"], "kira")

    def test_explicit_memory_prune_uses_typed_event_and_persists(self):
        facade = FakeFacade()
        with tempfile.TemporaryDirectory() as directory:
            adapter = RustSelfAwarenessShadow(facade, directory)
            adapter.register("kira", "Kira", {}, 1.0)
            adapter.observe_memory("kira", "interaction", "old exam stress", 16.0, 10.0, "stressed")
            mirrored = []
            prune_at = 10.0 + 45 * 86_400 + 1
            removed = adapter.prune_expired_memories(
                "kira", prune_at, mirror=lambda event: (mirrored.append(event) or True),
            )
            self.assertEqual(removed, 1)
            self.assertEqual(mirrored[0]["payload"]["kind"], "memories_pruned")
            self.assertEqual(adapter.memories("kira", prune_at), [])

    def test_production_snapshot_is_projected_from_the_rust_aggregate(self):
        facade = FakeFacade()
        adapter = RustSelfAwarenessShadow(facade, ".")
        adapter.register("kira", "Kira", {}, 100.0)
        snapshot = adapter.production_snapshot("kira", 100.0, query=None)
        self.assertEqual(snapshot["emotion"], "happy")
        self.assertEqual(snapshot["intensity"], 42)
        self.assertEqual(snapshot["behavior"], "playful")
        self.assertEqual(snapshot["energy"], 68)
        self.assertEqual(snapshot["relationship"]["trust"], 61.0)
        self.assertEqual(snapshot["personality_traits"]["warmth"], 0.72)

    def test_legacy_memory_import_is_scoped_and_compared_losslessly(self):
        facade = FakeFacade()
        adapter = RustSelfAwarenessShadow(facade, ".")
        adapter.register("kira", "Kira", {}, 100.0)
        adapter.register("ren", "Ren", {}, 100.0)
        legacy = [{
            "kind": "interaction", "signal": "stressed",
            "text": "Exam stress", "impact": 16.0, "created": 90.0,
            "reinforced_at": 95.0, "last_recalled": 0.0,
            "recall_count": 0, "reinforcements": 1,
        }]
        report = adapter.restore_memories("kira", legacy, 100.0)
        self.assertTrue(report.lossless)
        self.assertEqual(adapter.compare_memories("kira", legacy, 100.0)["equal"], True)
        self.assertEqual(adapter.memories("kira", 100.0)[0]["character_id"], "kira")
        self.assertEqual(adapter.recall_memories("kira", None, 100.0)[0]["text"], "Exam stress")
        self.assertEqual(facade.memories["ren"], [])

    def test_legacy_memory_migration_reports_future_or_malformed_records(self):
        facade = FakeFacade()
        adapter = RustSelfAwarenessShadow(facade, ".")
        adapter.register("kira", "Kira", {}, 100.0)
        legacy = [{"kind": "interaction", "text": "future", "impact": 8.0, "created": 101.0}]
        report = adapter.restore_memories("kira", legacy, 100.0)
        self.assertEqual(len(report.dropped), 1)
        self.assertFalse(report.lossless)

    def test_self_model_and_reflection_adapter_operations_are_scoped(self):
        facade = FakeFacade()
        adapter = RustSelfAwarenessShadow(facade, ".")
        adapter.register("kira", "Kira", {}, 10.0)
        adapter.register("ren", "Ren", {}, 10.0)
        model = {"character_id": "kira", "capabilities": []}
        adapter.replace_self_model("kira", model, 11.0)
        self.assertEqual(adapter.record_uncertainty("kira"), 1)
        self.assertEqual(adapter.record_error("kira", ["evidence-1"], 12), 1)
        self.assertEqual(adapter.record_verified_correction("kira", ["evidence-2"], 13), 1)
        adapter.publish_reflection("kira", {"evidence_ids": ["evidence-2"], "summary": "corrected"}, 14)
        self.assertEqual(facade.snapshots["kira"]["self_model"], model)
        self.assertEqual(facade.snapshots["kira"]["uncertainty"], 1)
        self.assertEqual(facade.snapshots["kira"]["errors"][0], ["evidence-1"])
        self.assertEqual(facade.snapshots["kira"]["corrections"][0], ["evidence-2"])
        self.assertEqual(facade.snapshots["kira"]["reflection"][0]["summary"], "corrected")
        self.assertNotIn("self_model", facade.snapshots["ren"])
        self.assertNotIn("uncertainty", facade.snapshots["ren"])


    def test_learning_rollback_is_scoped_and_persisted(self):
        facade = FakeFacade()
        with tempfile.TemporaryDirectory() as directory:
            adapter = RustSelfAwarenessShadow(facade, directory)
            adapter.register("kira", "Kira", {}, 10.0)
            adapter.register("ren", "Ren", {}, 10.0)
            self.assertEqual(adapter.rollback_learning("kira", 2, 20.0), 3)
            self.assertEqual(facade.learning["kira"]["rolled_back_to"], 2)
            self.assertNotIn("rolled_back_to", facade.learning["ren"])
            sidecar = Path(directory) / "kira.self_awareness.shadow.json"
            self.assertTrue(sidecar.exists())
            envelope = json.loads(sidecar.read_text(encoding="utf-8"))
            self.assertEqual(envelope["aggregate"]["schema_version"], 4)
            self.assertEqual(envelope["captured_at"], 20.0)

    def test_sidecar_round_trip_is_character_scoped(self):
        facade = FakeFacade()
        with tempfile.TemporaryDirectory() as directory:
            adapter = RustSelfAwarenessShadow(facade, directory)
            adapter.register("kira", "Kira", {}, 1.0)
            adapter.register("ren", "Ren", {}, 1.0)
            adapter.observe_memory("kira", "interaction", "remember this exam stress", 16.0, 2.0, "stressed")
            path = Path(directory) / "kira.self_awareness.shadow.json"
            envelope = json.loads(path.read_text(encoding="utf-8"))
            self.assertEqual(envelope["character_id"], "kira")
            self.assertEqual(envelope["schema_version"], 2)
            self.assertEqual(envelope["aggregate"]["schema_version"], 4)
            self.assertEqual(envelope["aggregate"]["snapshot"]["schema_version"], 3)
            self.assertFalse((Path(directory) / "ren.self_awareness.shadow.json").exists())
            restored_facade = FakeFacade()
            restored_adapter = RustSelfAwarenessShadow(restored_facade, directory)
            restored_adapter.register("kira", "Kira", {}, 3.0)
            self.assertEqual(restored_adapter.restore("kira", 3.0), 2.0)
            self.assertEqual([item["text"] for item in restored_adapter.memories("kira", 3.0)],
                             ["remember this exam stress"])


    def test_legacy_split_sidecar_restores_through_aggregate_migration(self):
        facade = FakeFacade()
        with tempfile.TemporaryDirectory() as directory:
            adapter = RustSelfAwarenessShadow(facade, directory)
            adapter.register("kira", "Kira", {}, 1.0)
            path = Path(directory) / "kira.self_awareness.shadow.json"
            snapshot = dict(facade.snapshots["kira"])
            snapshot["captured_at"] = 2.0
            learning = dict(facade.learning["kira"])
            path.write_text(json.dumps({"schema_version": 1, "character_id": "kira",
                "captured_at": 2.0, "snapshot": snapshot, "learning": learning}), encoding="utf-8")
            self.assertEqual(adapter.restore("kira", 3.0), 2.0)
            self.assertEqual(facade.learning["kira"], learning)

    def test_rejects_stale_sidecar_overwrite(self):
        facade = FakeFacade()
        with tempfile.TemporaryDirectory() as directory:
            adapter = RustSelfAwarenessShadow(facade, directory)
            adapter.register("kira", "Kira", {}, 1.0)
            adapter.save("kira", 5.0)
            with self.assertRaises(RuntimeError):
                adapter.save("kira", 4.0)

    def test_rejects_corrupt_existing_sidecar_before_overwrite(self):
        facade = FakeFacade()
        with tempfile.TemporaryDirectory() as directory:
            adapter = RustSelfAwarenessShadow(facade, directory)
            adapter.register("kira", "Kira", {}, 1.0)
            path = Path(directory) / "kira.self_awareness.shadow.json"
            path.write_text("{broken", encoding="utf-8")
            with self.assertRaises(RuntimeError):
                adapter.save("kira", 2.0)
            self.assertEqual(path.read_text(encoding="utf-8"), "{broken")

    def test_restore_rejects_wrong_character_scope(self):
        facade = FakeFacade()
        with tempfile.TemporaryDirectory() as directory:
            adapter = RustSelfAwarenessShadow(facade, directory)
            adapter.register("kira", "Kira", {}, 1.0)
            adapter.save("kira", 2.0)
            path = Path(directory) / "kira.self_awareness.shadow.json"
            envelope = json.loads(path.read_text(encoding="utf-8"))
            envelope["aggregate"]["character_id"] = "ren"
            path.write_text(json.dumps(envelope), encoding="utf-8")
            with self.assertRaises(RuntimeError):
                adapter.restore("kira", 3.0)

    def test_restore_rejects_missing_or_extra_envelope_keys(self):
        facade = FakeFacade()
        with tempfile.TemporaryDirectory() as directory:
            adapter = RustSelfAwarenessShadow(facade, directory)
            adapter.register("kira", "Kira", {}, 1.0)
            adapter.save("kira", 2.0)
            path = Path(directory) / "kira.self_awareness.shadow.json"
            envelope = json.loads(path.read_text(encoding="utf-8"))
            envelope["unexpected"] = True
            path.write_text(json.dumps(envelope), encoding="utf-8")
            with self.assertRaises(RuntimeError):
                adapter.restore("kira", 3.0)

    def test_trusted_user_confirmation_records_verified_capability_and_correction():
        facade = FakeFacade()
        with tempfile.TemporaryDirectory() as directory:
            adapter = RustSelfAwarenessShadow(facade, directory)
            adapter.register("kira", "Kira", {}, 1.0)
            facade.snapshots["kira"]["self_model"] = {
                "character_id": "kira",
                "evidence": [],
                "capabilities": [],
                "limits": [],
                "active_hint": None,
                "uncertainty_count": 0,
                "verified_corrections": 0,
                "error_count": 0,
                "last_reflection_at": 0,
                "reflection_window_started_at": 0,
                "reflection_window_count": 0,
                "last_reflection_evidence_ids": [],
                "reflection_evidence_history": [],
            }
            report = adapter.record_user_confirmed_capability(
                "kira", "web research", "confirmation-1", 2.0,
                confidence=1.0, limit="Requires network access", correction=True,
            )
            model = facade.snapshots["kira"]["self_model"]
            self.assertTrue(report["verified"])
            self.assertTrue(report["correction_recorded"])
            self.assertEqual(model["evidence"][0]["source"], "user_confirmation")
            self.assertEqual(model["capabilities"][0]["evidence_status"], "verified")
            self.assertEqual(model["limits"][0]["evidence_status"], "verified")
            self.assertEqual(model["verified_corrections"], 1)
            self.assertTrue((Path(directory) / "kira.self_awareness.shadow.json").exists())

    def test_restore_uses_last_known_good_backup_when_primary_is_corrupt(self):
        facade = FakeFacade()
        with tempfile.TemporaryDirectory() as directory:
            adapter = RustSelfAwarenessShadow(facade, directory)
            adapter.register("kira", "Kira", {}, 1.0)
            adapter.save("kira", 2.0)
            facade.snapshots["kira"]["generation"] = 3
            adapter.save("kira", 3.0)
            path = Path(directory) / "kira.self_awareness.shadow.json"
            backup = path.with_suffix(path.suffix + ".bak")
            self.assertTrue(backup.exists())
            path.write_text("{corrupt", encoding="utf-8")
            restored_at = adapter.restore("kira", 4.0)
            self.assertEqual(restored_at, 2.0)
            self.assertNotIn("generation", facade.snapshots["kira"])

    def test_full_character_rollback_reconciles_rust_and_python_to_checkpoint(self):
        class PythonRuntime:
            def __init__(self, path):
                self._lock = threading.RLock()
                self._state = {"updated": 2.0, "emotions": {"happy": 12.0}}
                self.base_traits = {"warmth": 0.7}
                self.path = Path(path)

            @staticmethod
            def _normalise_traits(values):
                return dict(values)

            def _advance(self, now):
                self._state["updated"] = float(now)

            def _save(self):
                self.path.write_text(json.dumps(self._state), encoding="utf-8")

            def _save_durable(self):
                self._save()

        facade = FakeFacade()
        with tempfile.TemporaryDirectory() as directory:
            adapter = RustSelfAwarenessShadow(facade, directory)
            adapter.register("kira", "Kira", {"warmth": 0.7}, 2.0)
            runtime = PythonRuntime(Path(directory) / "python-state.json")
            adapter.capture_rollback_point("kira", runtime, 2.0)

            facade.snapshots["kira"]["post_cutover_mutation"] = True
            runtime._state["emotions"]["happy"] = 99.0
            report = adapter.rollback_character("kira", runtime, 3.0)

            self.assertNotIn("post_cutover_mutation", facade.snapshots["kira"])
            backup = Path(directory) / "kira.self_awareness.shadow.json.bak"
            backup_envelope = json.loads(backup.read_text(encoding="utf-8"))
            self.assertNotIn("post_cutover_mutation", backup_envelope["aggregate"]["snapshot"])
            self.assertEqual(runtime._state["emotions"]["happy"], 12.0)
            self.assertEqual(runtime._state["updated"], 3.0)
            self.assertEqual(json.loads(runtime.path.read_text(encoding="utf-8")), runtime._state)
            self.assertTrue(report["aggregate_differs_from_checkpoint"])

    def test_rejects_invalid_character_ids_and_future_restore(self):
        adapter = RustSelfAwarenessShadow(FakeFacade(), ".")
        with self.assertRaises(ValueError):
            adapter.register("../kira", "Kira", {}, 0.0)
        with tempfile.TemporaryDirectory() as directory:
            adapter = RustSelfAwarenessShadow(FakeFacade(), directory)
            adapter.register("kira", "Kira", {}, 1.0)
            adapter.save("kira", 2.0)
            with self.assertRaises(RuntimeError):
                adapter.restore("kira", 1.0)


if __name__ == "__main__":
    unittest.main()
