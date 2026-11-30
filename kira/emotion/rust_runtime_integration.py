"""Per-character Rust authority integration for the production mood lifecycle.

Python remains a migration/rollback projection. Once a character is cut over, Rust
owns emotional mutations, semantic reads, memories, relationships and learning.
"""
from __future__ import annotations

import copy
import json
import logging
import math
import threading
from pathlib import Path
from typing import Any, Callable

from ..config import DATA_DIR
from .rust_authority import RustAuthorityError, RustAuthorityGate
from .rust_rollout import (
    RustRollout,
    RustRolloutSettingsError,
    RustRolloutValidationError,
)
from .rust_shadow import RustEmotionShadow
from .rust_self_awareness_shadow import RustSelfAwarenessShadow

_log = logging.getLogger(__name__)


class RustMoodShadowIntegration:
    """Owns each character's Rust aggregate, migration checkpoint and authority lifecycle."""

    def __init__(self, settings_path: str | Path | None = None) -> None:
        self._lock = threading.RLock()
        self._character_locks: dict[str, threading.RLock] = {}
        self._shadows: dict[str, RustEmotionShadow] = {}
        self._feedback_shadows: dict[str, RustSelfAwarenessShadow] = {}
        self._authority = RustAuthorityGate()
        self._authority_activation_supported = False  # Verified gate-based activation remains separate from explicit owner override.
        self._authority_mutations: dict[str, int] = {}
        try:
            self._rollout: RustRollout | None = RustRollout(
                diagnostic=self._diagnostic,
                settings_path=settings_path or (DATA_DIR / "rust_rollout.json"),
            )
        except RustRolloutSettingsError:
            self._rollout = None
            _log.exception("Rust rollout settings invalid; all characters remain on Python")

    def classify_user_message(self, character_id: str, text: str) -> list[str]:
        with self._lock_for(character_id):
            facade = self._feedback_shadows.get(character_id)
            if facade is None and self is integration():
                from .. import mood

                with mood.character_scope(character_id):
                    pass
                facade = self._feedback_shadows.get(character_id)
            if facade is None and self is integration():
                from .. import mood

                with mood.character_scope(character_id):
                    pass
                facade = self._feedback_shadows.get(character_id)
            if facade is None:
                raise RustAuthorityError(
                    f"Rust emotion aggregate is not initialized for {character_id}"
                )
            try:
                return facade.classify_user_message(text)
            except Exception as error:
                raise RustAuthorityError(
                    f"Rust user-state classification failed for {character_id}"
                ) from error

    def classify_feedback(self, character_id: str, text: str) -> str | None:
        with self._lock_for(character_id):
            facade = self._feedback_shadows.get(character_id)
            if facade is None and self is integration():
                from .. import mood

                with mood.character_scope(character_id):
                    pass
                facade = self._feedback_shadows.get(character_id)
            if facade is None and self is integration():
                from .. import mood

                with mood.character_scope(character_id):
                    pass
                facade = self._feedback_shadows.get(character_id)
            if facade is None:
                raise RustAuthorityError(
                    f"Rust emotion aggregate is not initialized for {character_id}"
                )
            try:
                return facade.classify_feedback(text)
            except Exception as error:
                raise RustAuthorityError(
                    f"Rust feedback classification failed for {character_id}"
                ) from error

    def is_authoritative(self, character_id: str) -> bool:
        with self._lock_for(character_id):
            return self._authority.is_enabled(character_id)

    def record_user_confirmed_capability(
        self,
        character_id: str,
        capability: str,
        evidence_id: str,
        now: float,
        confidence: float = 1.0,
        limit: str | None = None,
        correction: bool = False,
    ) -> dict[str, Any]:
        """Serialize an explicit trusted user-confirmation event into this character's facade."""
        with self._lock_for(character_id):
            facade = self._feedback_shadows.get(character_id)
            if facade is None and self is integration():
                from .. import mood

                with mood.character_scope(character_id):
                    pass
                facade = self._feedback_shadows.get(character_id)
            if facade is None:
                raise RustAuthorityError("character-scoped Rust self-model facade is unavailable")
            try:
                if self._authority.is_enabled(character_id):
                    self._authority_mutations[character_id] = self._authority_mutations.get(character_id, 0) + 1
                return facade.record_user_confirmed_capability(
                    character_id, capability, evidence_id, now,
                    confidence=confidence, limit=limit, correction=correction,
                )
            except Exception as error:
                raise RustAuthorityError(
                    f"verified self-model evidence was rejected for {character_id}"
                ) from error

    def observe_self_model_turn(
        self,
        character_id: str,
        tools: Any,
        hint: Any,
        now: float,
    ) -> dict[str, Any] | None:
        """Record one finished turn through the character's Rust self-model facade."""
        from .rust_self_model_observer import observe_turn

        with self._lock_for(character_id):
            facade = self._feedback_shadows.get(character_id)
            if facade is None and self is integration():
                from .. import mood

                with mood.character_scope(character_id):
                    pass
                facade = self._feedback_shadows.get(character_id)
            if facade is None:
                if self._authority.is_enabled(character_id):
                    raise RustAuthorityError("authoritative Rust self-model facade is unavailable")
                return None
            if self._authority.is_enabled(character_id):
                self._authority_mutations[character_id] = self._authority_mutations.get(character_id, 0) + 1
            return observe_turn(facade, character_id, tools, hint, now)

    def authoritative_snapshot(
        self, character_id: str, now: float, query: str | None = None,
    ) -> dict[str, Any]:
        with self._lock_for(character_id):
            if not self._authority.is_enabled(character_id):
                raise RustAuthorityError("Rust production authority is not accepted for this character")
            aggregate = self._feedback_shadows.get(character_id)
            if aggregate is None:
                raise RustAuthorityError("accepted Rust authority aggregate is unavailable")
            try:
                # A semantic read advances time and may expire transient self-model state.
                # Persist that generation before returning it to the production caller.
                self._authority_mutations[character_id] = self._authority_mutations.get(character_id, 0) + 1
                result = aggregate.production_snapshot(character_id, now, query)
                aggregate.save(character_id, now)
                return result
            except Exception as error:
                raise RustAuthorityError(
                    f"Rust authoritative read failed for {character_id}; refusing Python fallback"
                ) from error

    def set_authority_enabled(
        self,
        character_id: str,
        enabled: bool,
        acceptance: dict[str, bool] | None = None,
        runtime: Any | None = None,
        *,
        owner_approved_unverified: bool = False,
        clear_rollback_disable: bool = False,
    ) -> None:
        if not isinstance(enabled, bool):
            raise TypeError("enabled must be a boolean")
        if not isinstance(owner_approved_unverified, bool):
            raise TypeError("owner_approved_unverified must be a boolean")
        if not isinstance(clear_rollback_disable, bool):
            raise TypeError("clear_rollback_disable must be a boolean")
        if (
            enabled
            and self.is_authority_rollback_disabled(character_id)
            and not clear_rollback_disable
        ):
            raise RustAuthorityError(
                "this character was explicitly rolled back; manual re-enable must clear the rollback marker"
            )
        if enabled and not self._authority_activation_supported and not owner_approved_unverified:
            raise RustAuthorityError(
                "verified production activation remains blocked; an explicit owner-approved cutover is required"
            )
        if not enabled:
            with self._lock_for(character_id):
                if self._authority_marker_path(character_id).exists():
                    raise RustAuthorityError(
                        "cannot disable a cut-over character directly; use full character rollback"
                    )
                if self._authority.is_enabled(character_id) and self._authority_mutations.get(character_id, 0) > 0:
                    raise RustAuthorityError(
                        "cannot return to Python after Rust mutations until the character rollback projection is reconciled"
                    )
                self._authority.set_enabled(character_id, False)
                self._authority_mutations.pop(character_id, None)
            return

        rollout = self._rollout
        if rollout is None:
            raise RustAuthorityError("Rust rollout settings are unavailable")
        with self._lock_for(character_id):
            if runtime is None:
                raise RustAuthorityError(
                    "authority activation requires the live character runtime for migration and rollback capture"
                )
            now = time.time()
            if owner_approved_unverified:
                # The owner explicitly authorized deployment before runtime acceptance.
                # Seed both Rust views from the migrated Python state, but do not
                # manufacture six-gate acceptance booleans or run diagnostic dispatch.
                try:
                    if not rollout.is_enabled(character_id):
                        rollout.set_enabled(character_id, True)
                    emotion_shadow = self._shadows.get(character_id)
                    if emotion_shadow is None:
                        emotion_shadow = self._create_shadow(runtime, now, character_id)
                        self._shadows[character_id] = emotion_shadow
                    aggregate = self._feedback_shadows.get(character_id)
                    if aggregate is None:
                        aggregate = self._ensure_memory_facade(
                            runtime, now, character_id, emotion_shadow,
                        )
                        self._feedback_shadows[character_id] = aggregate
                except Exception:
                    try:
                        rollout.disable(character_id)
                    except Exception:
                        _log.exception("Unable to disable incomplete Rust cutover setup for %s", character_id)
                    self._discard_character_shadows(character_id, runtime)
                    raise
            else:
                if not rollout.is_enabled(character_id):
                    raise RustAuthorityError(
                        "diagnostic shadow must be enabled and active before verified authority acceptance"
                    )
                emotion_shadow = self._shadows.get(character_id)
                aggregate = self._feedback_shadows.get(character_id)
                if emotion_shadow is None or aggregate is None:
                    raise RustAuthorityError(
                        "both Rust transition mirrors must be initialized before authority acceptance"
                    )

            if not owner_approved_unverified:
                python_snapshot = runtime.snapshot(now)
                rust_snapshot = emotion_shadow.snapshot(now)
                transition_comparison = RustEmotionShadow.compare_snapshots(
                    python_snapshot, rust_snapshot, now=now,
                )
                if not transition_comparison["equal"]:
                    raise RustAuthorityError(
                        "Python and Rust transition projections are not in parity: "
                        + repr(transition_comparison["differences"])
                    )
                aggregate_view = aggregate.view(character_id, now)
                facade_state = self._emotion_state_projection(
                    aggregate_view["emotional_state_json"]
                )
                emotion_state = self._emotion_state_projection(
                    emotion_shadow.export_state()["emotional_state_json"]
                )
                if facade_state != emotion_state:
                    raise RustAuthorityError("Rust aggregate and emotion mirror are not in semantic parity")
                memory_source = getattr(emotion_shadow, "memory_source", None)
                if not callable(memory_source):
                    raise RustAuthorityError("character-scoped memory source is unavailable")
                memory_comparison = aggregate.compare_memories(character_id, memory_source(), now)
                if not memory_comparison["equal"]:
                    raise RustAuthorityError("Rust aggregate memory projection is not in parity")
                learning = aggregate_view.get("learning", {})
                profile = learning.get("profile", {}) if isinstance(learning, dict) else {}
                rust_traits = profile.get("traits", {}) if isinstance(profile, dict) else {}
                runtime_lock = getattr(runtime, "_lock", None)
                if runtime_lock is None:
                    raise RustAuthorityError("Python runtime lock is unavailable for cutover preflight")
                with runtime_lock:
                    python_traits = dict(getattr(runtime, "_state", {}).get("personality_traits", {}))
                if set(rust_traits) != set(python_traits) or any(
                    abs(float(rust_traits[name]) - float(python_traits[name])) > 0.001
                    for name in rust_traits
                ):
                    raise RustAuthorityError(
                        "Rust learning profile is not in parity with the Python character profile"
                    )

            try:
                aggregate.capture_rollback_point(character_id, runtime, now)
                aggregate.save(character_id, now)
                self._mark_authority_active(
                    character_id, now,
                    owner_approved_unverified=owner_approved_unverified,
                )
                self._authority.set_enabled(
                    character_id, True, acceptance,
                    owner_approved_unverified=owner_approved_unverified,
                )
            except Exception:
                try:
                    self._clear_authority_active_marker(character_id)
                except Exception:
                    _log.exception("Unable to clear failed Rust authority marker for %s", character_id)
                if owner_approved_unverified:
                    try:
                        rollout.disable(character_id)
                    except Exception:
                        _log.exception("Unable to disable failed Rust cutover rollout for %s", character_id)
                    self._discard_character_shadows(character_id, runtime)
                raise
            if clear_rollback_disable:
                self._clear_authority_rollback_disabled_marker(character_id)
            # The aggregate is now the only Rust owner. Drop the narrow diagnostic
            # transition mirror and detach Python callbacks so no second path can mutate.
            self._shadows.pop(character_id, None)
            if runtime is not None:
                runtime.memory_observer = None
                runtime.memory_recall_observer = None
            try:
                rollout.disable(character_id)
            except Exception:
                _log.exception(
                    "Rust authority is active for %s but diagnostic rollout cleanup failed",
                    character_id,
                )
            self._authority_mutations[character_id] = 0

    def rollback_authoritative_character(
        self, character_id: str, runtime: Any, now: float | None = None,
    ) -> dict[str, Any]:
        """Reconcile Python and Rust to the durable pre-cutover checkpoint before disabling authority."""
        timestamp = time.time() if now is None else float(now)
        with self._lock_for(character_id):
            if not self._authority.is_enabled(character_id):
                raise RustAuthorityError("character does not currently use Rust production authority")
            aggregate = self._feedback_shadows.get(character_id)
            if aggregate is None:
                raise RustAuthorityError("accepted Rust aggregate is unavailable for rollback")
            try:
                report = aggregate.rollback_character(character_id, runtime, timestamp)
            except Exception as error:
                raise RustAuthorityError(
                    "full-character rollback failed; Rust authority remains enabled"
                ) from error
            # Persist the explicit rollback choice before disabling the live gate.
            # If this write fails, Rust remains authoritative and the active marker survives.
            self._write_authority_rollback_disabled_marker(character_id, timestamp)
            self._authority.set_enabled(character_id, False)
            self._authority_mutations.pop(character_id, None)
            rollout = self._rollout
            if rollout is None:
                raise RustAuthorityError(
                    "rollout settings are unavailable; keeping the recovery marker until rollback intent is durable"
                )
            # If this persistence step fails, keep the active marker so startup
            # recovery can retry the diagnostic-disable operation safely.
            rollout.set_enabled(character_id, False)
            # Drop process-local mirrors before clearing the durable marker. If cleanup
            # fails, startup recovery can retry the entire per-character reconciliation.
            self._discard_character_shadows(character_id, runtime)
            # Clear the marker only after aggregate, Python projection, rollout settings
            # and process-local mirrors have all been reconciled.
            self._clear_authority_active_marker(character_id)
            return report

    def _authority_marker_path(self, character_id: str) -> Path:
        return DATA_DIR / "rust_feedback_shadow" / f"{character_id}.authority.active.json"

    def _authority_disabled_path(self, character_id: str) -> Path:
        return DATA_DIR / "rust_feedback_shadow" / f"{character_id}.authority.disabled.json"

    def is_authority_rollback_disabled(self, character_id: str) -> bool:
        cid = RustAuthorityGate._validate_id(character_id)
        path = self._authority_disabled_path(cid)
        if not path.exists():
            return False
        try:
            payload = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError, TypeError, RecursionError) as error:
            raise RustAuthorityError(
                f"Rust authority rollback marker is unreadable for {cid}; refusing automatic reactivation"
            ) from error
        if (
            not isinstance(payload, dict)
            or set(payload) != {"schema_version", "character_id", "disabled_at"}
            or payload.get("schema_version") != 1
            or payload.get("character_id") != cid
            or isinstance(payload.get("disabled_at"), bool)
            or not isinstance(payload.get("disabled_at"), (int, float))
            or not math.isfinite(float(payload["disabled_at"]))
            or float(payload["disabled_at"]) < 0
        ):
            raise RustAuthorityError(
                f"Rust authority rollback marker failed validation for {cid}"
            )
        return True

    def _write_authority_rollback_disabled_marker(self, character_id: str, disabled_at: float) -> None:
        cid = RustAuthorityGate._validate_id(character_id)
        marker = {"schema_version": 1, "character_id": cid, "disabled_at": float(disabled_at)}
        path = self._authority_disabled_path(cid)
        RustSelfAwarenessShadow._atomic_write(
            path,
            json.dumps(marker, allow_nan=False, ensure_ascii=False, separators=(",", ":")),
        )
        try:
            saved = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError, TypeError, RecursionError) as error:
            raise RustAuthorityError("Rust authority rollback marker read-back failed") from error
        if saved != marker:
            raise RustAuthorityError("Rust authority rollback marker did not match its write")

    def _clear_authority_rollback_disabled_marker(self, character_id: str) -> None:
        try:
            self._authority_disabled_path(character_id).unlink(missing_ok=True)
        except OSError as error:
            raise RustAuthorityError(
                f"could not clear explicit rollback marker for {character_id}"
            ) from error

    def _mark_authority_active(
        self,
        character_id: str,
        captured_at: float,
        *,
        owner_approved_unverified: bool = False,
    ) -> None:
        marker = {
            "schema_version": 2,
            "character_id": character_id,
            "captured_at": float(captured_at),
            "rollback_journal": f"{character_id}.authority.rollback.json",
            "owner_approved_unverified": bool(owner_approved_unverified),
        }
        path = self._authority_marker_path(character_id)
        encoded = json.dumps(marker, allow_nan=False, ensure_ascii=False, separators=(",", ":"))
        RustSelfAwarenessShadow._atomic_write(path, encoded)
        try:
            saved = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError, TypeError) as error:
            raise RustAuthorityError("durable Rust authority marker read-back failed") from error
        if saved != marker:
            raise RustAuthorityError("durable Rust authority marker did not match its write")

    def _clear_authority_active_marker(self, character_id: str) -> None:
        path = self._authority_marker_path(character_id)
        try:
            path.unlink(missing_ok=True)
        except OSError as error:
            raise RustAuthorityError(
                f"could not clear interrupted-authority marker for {character_id}"
            ) from error

    def recover_interrupted_authority(self, character_id: str, runtime: Any) -> bool:
        """Restore the latest acknowledged Rust generation before exposing a character runtime."""
        cid = RustAuthorityGate._validate_id(character_id)
        marker_path = self._authority_marker_path(cid)
        with self._lock_for(cid):
            if not marker_path.exists():
                return False
            # Recovery always starts from the fail-closed state, even if invoked
            # manually in a process that had already enabled a character.
            self._authority.set_enabled(cid, False)
            self._authority_mutations.pop(cid, None)
            try:
                marker = json.loads(marker_path.read_text(encoding="utf-8"))
            except (OSError, ValueError, TypeError, RecursionError) as error:
                raise RustAuthorityError(
                    f"interrupted-authority marker is unreadable for {cid}; refusing runtime startup"
                ) from error
            legacy_marker = {
                "schema_version", "character_id", "captured_at", "rollback_journal",
            }
            owner_marker = legacy_marker | {"owner_approved_unverified"}
            marker_schema = marker.get("schema_version") if isinstance(marker, dict) else None
            marker_keys_valid = (
                isinstance(marker, dict)
                and (
                    (marker_schema == 1 and set(marker) == legacy_marker)
                    or (marker_schema == 2 and set(marker) == owner_marker
                        and isinstance(marker.get("owner_approved_unverified"), bool))
                )
            )
            if (
                not marker_keys_valid
                or marker.get("character_id") != cid
                or marker.get("rollback_journal") != f"{cid}.authority.rollback.json"
            ):
                raise RustAuthorityError(
                    f"interrupted-authority marker failed scope/schema validation for {cid}"
                )
            owner_approved_unverified = (
                marker_schema == 2 and marker.get("owner_approved_unverified") is True
            )
            raw_marker_time = marker.get("captured_at")
            if isinstance(raw_marker_time, bool) or not isinstance(raw_marker_time, (int, float)):
                raise RustAuthorityError(f"interrupted-authority marker timestamp is invalid for {cid}")
            try:
                captured_at = float(raw_marker_time)
            except (TypeError, ValueError, OverflowError) as error:
                raise RustAuthorityError(
                    f"interrupted-authority marker timestamp is invalid for {cid}"
                ) from error
            if not math.isfinite(captured_at) or captured_at < 0:
                raise RustAuthorityError(f"interrupted-authority marker timestamp is invalid for {cid}")

            journal_path = marker_path.with_name(marker["rollback_journal"])
            try:
                journal = json.loads(journal_path.read_text(encoding="utf-8"))
            except (OSError, ValueError, TypeError, RecursionError) as error:
                raise RustAuthorityError(
                    f"pre-cutover rollback journal is unavailable for {cid}; refusing Python fallback"
                ) from error
            if (
                not isinstance(journal, dict)
                or set(journal) != {
                    "schema_version", "character_id", "captured_at",
                    "aggregate", "python_state", "base_traits",
                }
                or journal.get("schema_version") != 1
                or journal.get("character_id") != cid
                or not isinstance(journal.get("aggregate"), dict)
                or journal["aggregate"].get("schema_version") != 4
                or journal["aggregate"].get("character_id") != cid
                or not isinstance(journal["aggregate"].get("snapshot"), dict)
                or journal["aggregate"]["snapshot"].get("schema_version") != 3
                or journal["aggregate"]["snapshot"].get("character_id") != cid
                or journal["aggregate"]["snapshot"].get("captured_at") != journal.get("captured_at")
                or not isinstance(journal.get("python_state"), dict)
                or not isinstance(journal.get("base_traits"), dict)
            ):
                raise RustAuthorityError(
                    f"pre-cutover rollback journal failed validation for {cid}; refusing Python fallback"
                )
            raw_journal_time = journal.get("captured_at")
            if isinstance(raw_journal_time, bool) or not isinstance(raw_journal_time, (int, float)):
                raise RustAuthorityError(f"pre-cutover rollback journal timestamp is invalid for {cid}")
            try:
                journal_time = float(raw_journal_time)
            except (TypeError, ValueError, OverflowError) as error:
                raise RustAuthorityError(
                    f"pre-cutover rollback journal timestamp is invalid for {cid}"
                ) from error
            if (
                not math.isfinite(journal_time)
                or journal_time != captured_at
                or journal["aggregate"].get("captured_at") != journal_time
                or journal["aggregate"]["snapshot"].get("captured_at") != journal_time
            ):
                raise RustAuthorityError(
                    f"pre-cutover rollback journal timestamp does not match its marker for {cid}"
                )

            runtime_lock = getattr(runtime, "_lock", None)
            runtime_path = getattr(runtime, "path", None)
            if (
                runtime_lock is None
                or runtime_path is None
                or not callable(getattr(runtime, "_save_durable", None))
                or not callable(getattr(runtime, "_advance", None))
                or not callable(getattr(runtime, "_normalise_traits", None))
            ):
                raise RustAuthorityError(
                    f"Python runtime cannot durably recover interrupted authority for {cid}"
                )

            recovery_time = time.time()
            sidecar_path = DATA_DIR / "rust_feedback_shadow" / f"{cid}.self_awareness.shadow.json"
            envelope = RustSelfAwarenessShadow._read_valid_envelope(sidecar_path, cid)
            if (
                not isinstance(envelope, dict)
                or set(envelope) != {"schema_version", "character_id", "captured_at", "aggregate"}
                or envelope.get("schema_version") != RustSelfAwarenessShadow.ENVELOPE_SCHEMA
                or envelope.get("character_id") != cid
                or not isinstance(envelope.get("aggregate"), dict)
                or envelope["aggregate"].get("schema_version") != 4
                or envelope["aggregate"].get("character_id") != cid
                or envelope["aggregate"].get("captured_at") != envelope.get("captured_at")
                or float(envelope["captured_at"]) < captured_at
                or float(envelope["captured_at"]) > recovery_time
            ):
                raise RustAuthorityError(
                    f"latest durable Rust aggregate is missing, stale or invalid for {cid}; refusing Python fallback"
                )

            aggregate_payload = envelope["aggregate"]
            aggregate_snapshot = aggregate_payload.get("snapshot")
            aggregate_profile = (
                aggregate_snapshot.get("profile", {})
                if isinstance(aggregate_snapshot, dict) else {}
            )
            baseline_traits = (
                aggregate_profile.get("baseline_traits", {})
                if isinstance(aggregate_profile, dict) else {}
            )
            display_name = (
                aggregate_profile.get("display_name", cid)
                if isinstance(aggregate_profile, dict) else cid
            )
            identity_version = (
                aggregate_profile.get("identity_version", 1)
                if isinstance(aggregate_profile, dict) else 1
            )
            journal_profile = journal["aggregate"]["snapshot"].get("profile")
            if (
                not isinstance(baseline_traits, dict)
                or not isinstance(display_name, str)
                or isinstance(identity_version, bool)
                or not isinstance(identity_version, int)
                or not 1 <= identity_version <= 0xFFFFFFFF
                or not isinstance(journal_profile, dict)
                or journal_profile != aggregate_profile
                or journal["base_traits"] != baseline_traits
            ):
                raise RustAuthorityError(
                    f"latest durable Rust aggregate profile is invalid for {cid}"
                )

            # Rehydrate the native aggregate first. This validates the complete schema-v4
            # payload, including self-model and learning history that have no Python fields.
            try:
                recovery_shadow = RustSelfAwarenessShadow.create(sidecar_path.parent)
                recovery_shadow.register(
                    cid, display_name, baseline_traits, recovery_time,
                    getattr(runtime, "library", None),
                    identity_version=identity_version,
                )
                recovery_shadow.restore_snapshot_json(
                    cid,
                    json.dumps(aggregate_payload, allow_nan=False, ensure_ascii=False),
                    recovery_time,
                )
                restored_aggregate = json.loads(
                    recovery_shadow.snapshot_json(cid, recovery_time)
                )
                projection = RustSelfAwarenessShadow.python_runtime_projection(
                    restored_aggregate, cid, recovery_time,
                )
            except Exception as error:
                raise RustAuthorityError(
                    f"latest durable Rust aggregate could not be restored for {cid}; refusing Python fallback"
                ) from error

            with runtime_lock:
                runtime.base_traits = runtime._normalise_traits(projection["base_traits"])
                runtime._state = copy.deepcopy(projection["state"])
                runtime._advance(recovery_time)
                runtime._save_durable()
                try:
                    persisted = json.loads(Path(runtime_path).read_text(encoding="utf-8"))
                except (OSError, ValueError, TypeError, RecursionError) as error:
                    raise RustAuthorityError(
                        f"Python recovery projection read-back failed for {cid}"
                    ) from error
                if persisted != runtime._state:
                    raise RustAuthorityError(
                        f"Python recovery projection did not reconcile for {cid}"
                    )

            # Clear persisted diagnostic intent too; a restarted process must not
            # reactivate a shadow from stale settings after authority recovery.
            if self._rollout is None:
                raise RustAuthorityError(
                    f"Rust rollout settings are unavailable for {cid}; refusing to clear the recovery marker"
                )
            try:
                self._rollout.disable(cid)
            except Exception as error:
                raise RustAuthorityError(
                    f"could not disable persisted Rust rollout for {cid}"
                ) from error

            # Keep the marker until both the latest aggregate and its Python projection
            # have been restored, persisted and read back successfully.
            self._discard_character_shadows(cid, runtime)
            if owner_approved_unverified and not self.is_authority_rollback_disabled(cid):
                # The durable active marker is also the restart-resume intent.
                # Keep it until an explicit character-local rollback completes.
                with self._lock:
                    self._feedback_shadows[cid] = recovery_shadow
                self._authority.set_enabled(
                    cid, True, owner_approved_unverified=True,
                )
                self._authority_mutations[cid] = 0
                _log.warning(
                    "Resumed owner-approved Rust authority for %s from its latest durable aggregate",
                    cid,
                )
                return True
            self._clear_authority_active_marker(cid)
            _log.warning(
                "Recovered interrupted Rust authority for %s to its latest durable aggregate generation; authority remains disabled",
                cid,
            )
            return True

    @staticmethod
    def authority_required_gates() -> tuple[str, ...]:
        return RustAuthorityGate.required_gates()

    def _lock_for(self, character_id: str) -> threading.RLock:
        character_id = RustAuthorityGate._validate_id(character_id)
        with self._lock:
            lock = self._character_locks.get(character_id)
            if lock is None:
                lock = threading.RLock()
                self._character_locks[character_id] = lock
            return lock

    def _discard_character_shadows(self, character_id: str, runtime: Any | None = None) -> None:
        """Drop only one character's stale mirrors while serializing against its transitions."""
        with self._lock_for(character_id):
            with self._lock:
                self._shadows.pop(character_id, None)
                self._feedback_shadows.pop(character_id, None)
            if runtime is not None:
                if hasattr(runtime, "memory_observer"):
                    runtime.memory_observer = None
                if hasattr(runtime, "memory_recall_observer"):
                    runtime.memory_recall_observer = None

    @staticmethod
    def _diagnostic(character_id: str, error: Exception) -> None:
        _log.warning("Rust shadow disabled for %s: %s", character_id, error)

    def set_enabled(self, character_id: str, enabled: bool) -> None:
        with self._lock_for(character_id):
            if (
                not enabled
                and self._authority.is_enabled(character_id)
                and self._authority_mutations.get(character_id, 0) > 0
            ):
                raise RustAuthorityError(
                    "cannot disable the shadow beneath Rust authority before rollback reconciliation"
                )
            if not enabled:
                self._authority.set_enabled(character_id, False)
                self._authority_mutations.pop(character_id, None)
            rollout = self._rollout
            if rollout is None:
                raise RustRolloutSettingsError("Rust rollout settings are unavailable")
            # A failed disable/re-enable must never leave a stale mirror available
            # for a later opt-in after Python has continued changing independently.
            with self._lock:
                self._shadows.pop(character_id, None)
                self._feedback_shadows.pop(character_id, None)
            rollout.set_enabled(character_id, enabled)

    @staticmethod
    def _emotion_state_projection(payload: str) -> dict[str, Any]:
        state = json.loads(payload)
        if not isinstance(state, dict):
            raise RustRolloutValidationError("Rust emotional-state projection is not an object")
        # The aggregate persists a durable event ledger; the disposable emotion mirror
        # is rebuilt from Python on restart and intentionally starts with a fresh ledger.
        state.pop("processed_event_ids", None)
        return state

    def _memory_source(self, runtime: Any) -> list[dict[str, Any]]:
        state = getattr(runtime, "_state", None) or {}
        runtime_lock = getattr(runtime, "_lock", None)
        if runtime_lock is None:
            return copy.deepcopy(list(state.get("memories") or []))
        with runtime_lock:
            return copy.deepcopy(list((getattr(runtime, "_state", None) or {}).get("memories") or []))

    def _ensure_memory_facade(self, runtime: Any, now: float, character_id: str, emotion_shadow: RustEmotionShadow | None = None, python_state: Any = None) -> RustSelfAwarenessShadow:
        shadow = self._feedback_shadows.get(character_id)
        if shadow is None:
            directory = DATA_DIR / "rust_feedback_shadow"
            shadow = RustSelfAwarenessShadow.create(directory)
            if python_state is None:
                python_state = copy.deepcopy(getattr(runtime, "_state", None) or {})
            sidecar = directory / f"{character_id}.self_awareness.shadow.json"
            identity_version = 1
            display_name = character_id
            existing_envelope = RustSelfAwarenessShadow._read_valid_envelope(sidecar, character_id)
            if existing_envelope is None:
                existing_envelope = RustSelfAwarenessShadow._read_valid_envelope(
                    sidecar.with_name(sidecar.name + ".bak"), character_id,
                )
            if isinstance(existing_envelope, dict) and existing_envelope.get("schema_version") == RustSelfAwarenessShadow.ENVELOPE_SCHEMA:
                existing_aggregate = existing_envelope.get("aggregate")
                existing_snapshot = existing_aggregate.get("snapshot", {}) if isinstance(existing_aggregate, dict) else {}
                existing_profile = existing_snapshot.get("profile", {}) if isinstance(existing_snapshot, dict) else {}
                if isinstance(existing_profile, dict) and existing_profile.get("id") == character_id:
                    stored_baseline = existing_profile.get("baseline_traits")
                    if stored_baseline != dict(getattr(runtime, "base_traits", {}) or {}):
                        raise RustRolloutValidationError(
                            "stored Rust profile baseline differs from the active Python character profile"
                        )
                    stored_display = existing_profile.get("display_name")
                    stored_version = existing_profile.get("identity_version", 1)
                    if not isinstance(stored_display, str):
                        raise RustRolloutValidationError("stored Rust character display name is invalid")
                    if (
                        isinstance(stored_version, bool)
                        or not isinstance(stored_version, int)
                        or not 1 <= stored_version <= 0xFFFFFFFF
                    ):
                        raise RustRolloutValidationError("stored Rust character identity version is invalid")
                    display_name = stored_display
                    identity_version = stored_version
            sidecar_exists = sidecar.exists()
            shadow.register(
                character_id,
                display_name,
                getattr(runtime, "base_traits", {}),
                now,
                getattr(runtime, "library", None),
                python_state=python_state if not sidecar_exists else None,
                identity_version=identity_version,
            )
            if sidecar_exists:
                shadow.restore(character_id, now)
            else:
                report = shadow.restore_memories(character_id, self._memory_source(runtime), now)
                if report.dropped or report.adjusted:
                    raise RustRolloutValidationError(
                        "legacy emotional-memory migration was lossy: "
                        + repr({"dropped": report.dropped, "adjusted": report.adjusted})
                    )
                shadow.save(character_id, now)
            if emotion_shadow is not None:
                emotion_shadow.snapshot(now)
                expected_state = self._emotion_state_projection(emotion_shadow.export_state()["emotional_state_json"])
                actual_view = shadow.view(character_id, now)
                actual_state = self._emotion_state_projection(actual_view["emotional_state_json"])
                if expected_state != actual_state:
                    raise RustRolloutValidationError("aggregate facade emotion state differs from scoped emotion mirror")
            memory_comparison = shadow.compare_memories(
                character_id, self._memory_source(runtime), now,
            )
            if not memory_comparison["equal"]:
                raise RustRolloutValidationError(
                    "aggregate facade memory state differs from Python source: "
                    + repr(memory_comparison["differences"])
                )
            self._feedback_shadows[character_id] = shadow
        return shadow

    def _record_memory_event(
        self, character_id: str, runtime: Any, kind: str, text: str,
        impact: float, now: float, signal: str | None,
    ) -> None:
        """Mirror one accepted Python memory write as a typed aggregate event."""
        rollout = self._rollout
        with self._lock_for(character_id):
            if self._authority.is_enabled(character_id):
                aggregate = self._feedback_shadows.get(character_id)
                if aggregate is None:
                    raise RustAuthorityError("authoritative memory aggregate is unavailable")
                self._authority_mutations[character_id] = self._authority_mutations.get(character_id, 0) + 1
                aggregate.observe_memory(character_id, kind, text, impact, now, signal)
                return
            if rollout is None or not rollout.is_enabled(character_id):
                if hasattr(runtime, "memory_observer"):
                    runtime.memory_observer = None
                return
            try:
                shadow = self._ensure_memory_facade(runtime, now, character_id)
                emotion_shadow = self._shadows.get(character_id)
                if emotion_shadow is None:
                    raise RustRolloutValidationError("typed memory event has no synchronized emotion mirror")
                shadow.observe_memory(
                    character_id, kind, text, impact, now, signal,
                    mirror=emotion_shadow.apply_event,
                )
                emotion_state = self._emotion_state_projection(emotion_shadow.export_state()["emotional_state_json"])
                aggregate_state = self._emotion_state_projection(shadow.view(character_id, now)["emotional_state_json"])
                if emotion_state != aggregate_state:
                    raise RustRolloutValidationError("memory event advanced emotion and aggregate engines differently")
                comparison = shadow.compare_memories(character_id, self._memory_source(runtime), now)
                if not comparison["equal"]:
                    raise RustRolloutValidationError(
                        "typed emotional-memory event mismatch: " + repr(comparison["differences"])
                    )
            except Exception as error:
                self._diagnostic(character_id, error)
                if rollout is not None:
                    try:
                        rollout.disable(character_id)
                    except Exception:
                        _log.warning("Unable to disable character after typed memory event failure", exc_info=True)
                self._discard_character_shadows(character_id, runtime)

    def observe_authoritative_memory(
        self, character_id: str, kind: str, text: str, impact: float,
        now: float, signal: str | None = None,
    ) -> None:
        with self._lock_for(character_id):
            if not self._authority.is_enabled(character_id):
                raise RustAuthorityError("Rust authority is not accepted for this character")
            aggregate = self._feedback_shadows.get(character_id)
            if aggregate is None:
                raise RustAuthorityError("authoritative memory aggregate is unavailable")
            self._authority_mutations[character_id] = self._authority_mutations.get(character_id, 0) + 1
            aggregate.observe_memory(character_id, kind, text, impact, now, signal)

    def observe_authoritative_memories(
        self, character_id: str, text: str, signals: list[str], now: float,
    ) -> None:
        """Create Rust-owned memories from the accepted high-signal user event."""
        for signal in dict.fromkeys(signals):
            if signal in ("down", "stressed", "excited", "apology", "goodbye"):
                impact = 16.0 if signal in ("down", "stressed") else 9.0
                self.observe_authoritative_memory(
                    character_id, "interaction", text, impact, now, signal,
                )

    def _verify_memory_recall(
        self, character_id: str, runtime: Any, query: str | None,
        now: float, limit: int, python_recalled: list[dict[str, Any]],
    ) -> None:
        rollout = self._rollout
        if rollout is None or not rollout.is_enabled(character_id):
            runtime.memory_recall_observer = None
            return
        try:
            with self._lock_for(character_id):
                shadow = self._ensure_memory_facade(runtime, now, character_id)
                rust_recalled = shadow.recall_memories(character_id, query, now, limit)
                rust_texts = [str(item.get("text") or "") for item in rust_recalled]
                python_texts = [str(item.get("text") or "") for item in python_recalled]
                if rust_texts != python_texts:
                    raise RustRolloutValidationError(
                        "live emotional-memory recall mismatch: "
                        + repr({"python": python_texts, "rust": rust_texts})
                    )
        except Exception as error:
            self._diagnostic(character_id, error)
            rollout = self._rollout
            if rollout is not None:
                try:
                    rollout.disable(character_id)
                except Exception:
                    _log.warning("Unable to disable character after memory recall mismatch", exc_info=True)
            self._discard_character_shadows(character_id, runtime)

    def _create_shadow(self, runtime: Any, now: float, character_id: str) -> RustEmotionShadow:
        runtime_state = getattr(runtime, "_state", None)
        runtime_lock = getattr(runtime, "_lock", None)
        if runtime_lock is None:
            state_snapshot = copy.deepcopy(runtime_state)
        else:
            with runtime_lock:
                state_snapshot = copy.deepcopy(runtime_state)
        shadow = RustEmotionShadow.create(
            getattr(runtime, "library", None),
            now,
            python_state=state_snapshot,
            character_id=character_id,
            profile_traits=getattr(runtime, "base_traits", {}),
        )

        # The aggregate facade owns the scoped memory store and its restart-safe sidecar.
        memory_facade = self._ensure_memory_facade(runtime, now, character_id, shadow, state_snapshot)
        if hasattr(runtime, "memory_observer"):
            runtime.memory_observer = lambda kind, text, impact, stamp, signal: self._record_memory_event(
                character_id, runtime, kind, text, impact, stamp, signal,
            )
        if hasattr(runtime, "memory_recall_observer"):
            runtime.memory_recall_observer = lambda query, stamp, limit, recalled: self._verify_memory_recall(
                character_id, runtime, query, stamp, limit, recalled,
            )
        shadow.memory_facade = memory_facade
        shadow.memory_source = lambda: self._memory_source(runtime)
        return shadow

    def prepare(self, character_id: str, runtime: Any, now: float) -> RustEmotionShadow | None:
        """Get/create a mirror before Python applies the next transition."""
        rollout = self._rollout
        if rollout is None:
            return None
        try:
            with self._lock_for(character_id):
                if not rollout.is_enabled(character_id):
                    if not rollout.is_configured(character_id):
                        return None
                    candidate: dict[str, RustEmotionShadow] = {}

                    def preflight() -> bool:
                        candidate["shadow"] = self._create_shadow(runtime, now, character_id)
                        return True

                    if not rollout.activate_persisted(character_id, preflight):
                        return None
                    with self._lock:
                        self._shadows[character_id] = candidate["shadow"]

                with self._lock:
                    shadow = self._shadows.get(character_id)
                if shadow is None:
                    shadow = self._create_shadow(runtime, now, character_id)
                    with self._lock:
                        self._shadows[character_id] = shadow
                return shadow
        except Exception as error:
            _log.warning("Unable to prepare Rust shadow for %s; Python remains active: %s",
                         character_id, error, exc_info=True)
            try:
                rollout.disable(character_id)
            except Exception:
                _log.warning("Unable to persist Rust shadow disable for %s",
                             character_id, exc_info=True)
            self._discard_character_shadows(character_id, runtime)
            return None

    def verify(
        self,
        character_id: str,
        python_snapshot: Any,
        shadow: RustEmotionShadow | None,
        now: float,
        operation: Callable[[RustEmotionShadow], Any],
        *,
        compare_events: bool = True,
    ) -> bool:
        """Mirror one transition and compare it; never return or publish Rust output."""
        rollout = self._rollout
        if rollout is None or shadow is None or not rollout.is_enabled(character_id):
            return False
        try:
            with self._lock_for(character_id):
                return self._verify_locked(
                    character_id, python_snapshot, shadow, now, operation,
                    compare_events=compare_events,
                )
        except Exception as error:
            _log.warning("Rust shadow comparison failed for %s; Python remains authoritative: %s",
                         character_id, error, exc_info=True)
            try:
                rollout.disable(character_id)
            except Exception:
                _log.warning("Unable to persist Rust shadow disable for %s",
                             character_id, exc_info=True)
            self._discard_character_shadows(character_id)
            return False

    def _verify_locked(
        self,
        character_id: str,
        python_snapshot: Any,
        shadow: RustEmotionShadow,
        now: float,
        operation: Callable[[RustEmotionShadow], Any],
        *,
        compare_events: bool,
    ) -> bool:
        rollout = self._rollout
        if rollout is None or not rollout.is_enabled(character_id):
            return False
        try:
            if not isinstance(python_snapshot, dict):
                raise TypeError("Python runtime snapshot must be a mapping")

            def rust_call() -> Any:
                operation(shadow)
                return shadow.snapshot(now)

            def validate(rust_snapshot: Any) -> bool:
                comparison = RustEmotionShadow.compare_snapshots(
                    python_snapshot,
                    rust_snapshot,
                    now=now,
                    compare_events=compare_events,
                )
                if not comparison["equal"]:
                    raise RustRolloutValidationError(
                        "shadow parity mismatch: " + repr(comparison["differences"])
                    )
                memory_facade = getattr(shadow, "memory_facade", None)
                memory_source = getattr(shadow, "memory_source", None)
                if memory_facade is None or not callable(memory_source):
                    raise RustRolloutValidationError("shadow has no aggregate emotional-memory store")
                memory_comparison = memory_facade.compare_memories(
                    character_id, memory_source(), now,
                )
                if not memory_comparison["equal"]:
                    raise RustRolloutValidationError(
                        "aggregate memory parity mismatch: " + repr(memory_comparison["differences"])
                    )
                recalled = python_snapshot.get("recalled_memories")
                if isinstance(recalled, list):
                    rust_recalled = memory_facade.recall_memories(
                        character_id, python_snapshot.get("recall_query"), now, limit=4,
                    )
                    rust_texts = [item.get("text", "") for item in rust_recalled]
                    python_texts = [str(item.get("text") or "") for item in recalled]
                    if rust_texts != python_texts:
                        raise RustRolloutValidationError(
                            "aggregate memory recall mismatch: " + repr((python_texts, rust_texts))
                        )
                return True

            _result, route = rollout.dispatch(
                character_id,
                lambda: python_snapshot,
                rust_call,
                validate,
            )
            if route != "rust":
                self._discard_character_shadows(character_id)
                return False
            return True
        except Exception as error:
            _log.warning("Rust shadow comparison failed for %s; Python remains authoritative: %s",
                         character_id, error, exc_info=True)
            try:
                rollout.disable(character_id)
            except Exception:
                _log.warning("Unable to persist Rust shadow disable for %s",
                             character_id, exc_info=True)
            self._discard_character_shadows(character_id)
            return False

    def verify_feedback_event(
        self,
        character_id: str,
        runtime: Any,
        emotion_shadow: RustEmotionShadow | None,
        event: dict[str, Any],
        now: float,
        python_operation: Callable[[], Any],
    ) -> Any:
        """Apply a typed feedback event through the scoped Rust facade before Python's oracle."""
        rollout = self._rollout
        with self._lock_for(character_id):
            if self._authority.is_enabled(character_id):
                aggregate = self._feedback_shadows.get(character_id)
                if aggregate is None:
                    raise RustAuthorityError("authoritative feedback aggregate is unavailable")
                applied = aggregate.apply_event(event)
                if applied:
                    self._authority_mutations[character_id] = self._authority_mutations.get(character_id, 0) + 1
                    aggregate.save(character_id, now)
                    result = aggregate.production_snapshot(character_id, now)
                    aggregate.save(character_id, now)
                    return result
                return None
        python_result: dict[str, Any] = {"done": False}

        def python_call() -> Any:
            if not python_result["done"]:
                python_result["done"] = True
                try:
                    python_result["value"] = python_operation()
                except Exception as error:
                    python_result["error"] = error
            if "error" in python_result:
                raise python_result["error"]
            return python_result["value"]

        if rollout is None or not rollout.is_enabled(character_id):
            return python_call()
        try:
            with self._lock_for(character_id):
                shadow = self._ensure_memory_facade(runtime, now, character_id, emotion_shadow)
                if emotion_shadow is None:
                    raise RustRolloutValidationError("feedback event has no synchronized emotion shadow")
                learning_applied = shadow.apply_event(event)
                emotion_applied = emotion_shadow.apply_event(event)
                if learning_applied != emotion_applied:
                    raise RustRolloutValidationError(
                        "feedback event deduplication differs between learning and emotion shadows"
                    )
                if not learning_applied:
                    # Both durable shadows already accepted this event. The Python oracle was
                    # committed before their sidecar was saved, so a retry must not apply twice.
                    return None
                result = python_call()
                rust_emotion = emotion_shadow.snapshot(now)
                emotion_comparison = RustEmotionShadow.compare_snapshots(
                    result, rust_emotion, now=now, compare_events=False,
                )
                if not emotion_comparison["equal"]:
                    mismatch = RuntimeError(
                        "feedback emotion parity mismatch: " + repr(emotion_comparison["differences"])
                    )
                    self._diagnostic(character_id, mismatch)
                    self._discard_character_shadows(character_id, runtime)
                    rollout.set_enabled(character_id, False)
                    return result
                facade_state = self._emotion_state_projection(shadow.view(character_id, now)["emotional_state_json"])
                emotion_state = self._emotion_state_projection(emotion_shadow.export_state()["emotional_state_json"])
                if facade_state != emotion_state:
                    raise RustRolloutValidationError("feedback aggregate emotion/relationship state mismatch")
                memory_comparison = shadow.compare_memories(
                    character_id, self._memory_source(runtime), now,
                )
                if not memory_comparison["equal"]:
                    raise RustRolloutValidationError(
                        "feedback aggregate memory mismatch: " + repr(memory_comparison["differences"])
                    )
                rust_view = shadow.view(character_id, now)
                rust_learning = rust_view.get("learning", {})
                rust_profile = rust_learning.get("profile", {}) if isinstance(rust_learning, dict) else {}
                rust_traits = rust_profile.get("traits", {}) if isinstance(rust_profile, dict) else {}
                python_traits = result.get("personality_traits", {}) if isinstance(result, dict) else {}
                if rust_traits and python_traits:
                    names = set(rust_traits) | set(python_traits)
                    differences = {
                        name: (python_traits.get(name), rust_traits.get(name))
                        for name in names
                        if abs(float(python_traits.get(name, 0.0)) - float(rust_traits.get(name, 0.0))) > 0.001
                    }
                    if differences:
                        self._diagnostic(character_id, RuntimeError(f"feedback trait parity mismatch: {differences}"))
                        self._discard_character_shadows(character_id, runtime)
                        rollout.set_enabled(character_id, False)
                        return result
                shadow.save(character_id, now)
                return result
        except Exception as error:
            self._discard_character_shadows(character_id, runtime)
            self._diagnostic(character_id, error)
            try:
                rollout.set_enabled(character_id, False)
            except Exception:
                _log.warning("Unable to disable mismatched Rust feedback shadow for %s", character_id, exc_info=True)
            return python_call()

    def verify_event(
        self,
        character_id: str,
        shadow: RustEmotionShadow | None,
        event: dict[str, Any],
        now: float,
        python_operation: Callable[[], Any],
        *,
        compare_events: bool = True,
    ) -> Any:
        """Apply the canonical event in Rust first, then execute Python once as the parity oracle."""
        rollout = self._rollout
        with self._lock_for(character_id):
            if self._authority.is_enabled(character_id):
                aggregate = self._feedback_shadows.get(character_id)
                if aggregate is None:
                    raise RustAuthorityError("authoritative CharacterState aggregate is unavailable")
                applied = aggregate.apply_event(event)
                if applied:
                    self._authority_mutations[character_id] = self._authority_mutations.get(character_id, 0) + 1
                    aggregate.save(character_id, now)
                    result = aggregate.production_snapshot(character_id, now)
                    aggregate.save(character_id, now)
                    return result
                return None
        python_result: dict[str, Any] = {"done": False}

        def python_call() -> Any:
            if not python_result["done"]:
                python_result["done"] = True
                try:
                    python_result["value"] = python_operation()
                except Exception as error:
                    python_result["error"] = error
            if "error" in python_result:
                raise python_result["error"]
            return python_result["value"]

        if rollout is None or shadow is None or not rollout.is_enabled(character_id):
            return python_call()

        try:
            with self._lock_for(character_id):
                def rust_call() -> Any:
                    aggregate = getattr(shadow, "memory_facade", None)
                    memory_source = getattr(shadow, "memory_source", None)
                    if aggregate is None or not callable(memory_source):
                        raise RustRolloutValidationError("shadow has no seeded aggregate memory facade")
                    emotion_applied = shadow.apply_event(event)
                    aggregate_applied = aggregate.apply_event(event)
                    if emotion_applied != aggregate_applied:
                        raise RustRolloutValidationError(
                            "emotion and aggregate event deduplication differ"
                        )
                    if not emotion_applied:
                        python_result["duplicate"] = True
                        return shadow.snapshot(now)
                    emotion_state = self._emotion_state_projection(shadow.export_state()["emotional_state_json"])
                    aggregate_state = json.loads(
                        aggregate.view(character_id, now)["emotional_state_json"]
                    )
                    if emotion_state != aggregate_state:
                        raise RustRolloutValidationError(
                            "aggregate emotion/relationship lifecycle diverged from transition mirror"
                        )
                    return shadow.snapshot(now)

                def validate(rust_snapshot: Any) -> bool:
                    if python_result.get("duplicate"):
                        return True
                    python_snapshot = python_call()
                    if not isinstance(python_snapshot, dict):
                        raise TypeError("Python runtime snapshot must be a mapping")
                    memory_facade = getattr(shadow, "memory_facade", None)
                    memory_source = getattr(shadow, "memory_source", None)
                    if memory_facade is None or not callable(memory_source):
                        raise RustRolloutValidationError("shadow has no aggregate emotional-memory store")
                    comparison = RustEmotionShadow.compare_snapshots(
                        python_snapshot, rust_snapshot, now=now,
                        compare_events=compare_events,
                    )
                    if not comparison["equal"]:
                        raise RustRolloutValidationError(
                            "canonical event shadow parity mismatch: " + repr(comparison["differences"])
                        )
                    facade_view = memory_facade.view(character_id, now)
                    facade_state = self._emotion_state_projection(facade_view["emotional_state_json"])
                    emotion_state = self._emotion_state_projection(shadow.export_state()["emotional_state_json"])
                    if facade_state != emotion_state:
                        raise RustRolloutValidationError(
                            "aggregate emotion/relationship state mismatch: "
                            + repr({"facade": facade_state, "emotion": emotion_state})
                        )
                    memory_comparison = memory_facade.compare_memories(
                        character_id, memory_source(), now,
                    )
                    if not memory_comparison["equal"]:
                        raise RustRolloutValidationError(
                            "aggregate memory parity mismatch: " + repr(memory_comparison["differences"])
                        )
                    recalled = python_snapshot.get("recalled_memories")
                    if isinstance(recalled, list):
                        rust_recalled = memory_facade.recall_memories(
                            character_id, python_snapshot.get("recall_query"), now, limit=4,
                        )
                        rust_texts = [str(item.get("text") or "") for item in rust_recalled]
                        python_texts = [str(item.get("text") or "") for item in recalled]
                        if rust_texts != python_texts:
                            raise RustRolloutValidationError(
                                "aggregate memory recall mismatch: " + repr((python_texts, rust_texts))
                            )
                    memory_facade.save(character_id, now)
                    return True

                _result, route = rollout.dispatch(
                    character_id, python_call, rust_call, validate
                )
                if route != "rust":
                    self._discard_character_shadows(character_id)
                if python_result.get("duplicate"):
                    return None
                return python_call()
        except Exception as error:
            _log.warning(
                "Canonical Rust event shadow failed for %s; Python remains authoritative: %s",
                character_id, error, exc_info=True,
            )
            try:
                rollout.disable(character_id)
            except Exception:
                _log.warning("Unable to persist Rust shadow disable for %s", character_id, exc_info=True)
            self._discard_character_shadows(character_id)
            return python_call()

    def reseed(self, character_id: str, runtime: Any, now: float) -> None:
        """Discard the mirror after a Python-only transition and seed from Python state."""
        rollout = self._rollout
        if rollout is None or not rollout.is_enabled(character_id):
            return
        try:
            with self._lock_for(character_id):
                shadow = self._create_shadow(runtime, now, character_id)
                if rollout.is_enabled(character_id):
                    with self._lock:
                        self._shadows[character_id] = shadow
                        # A baseline/profile change invalidates the feedback facade's
                        # construction-time profile. It will be rebuilt from the new
                        # Python baseline on the next feedback event.
                        self._feedback_shadows.pop(character_id, None)
        except Exception as error:
            _log.warning("Unable to reseed Rust shadow for %s: %s",
                         character_id, error, exc_info=True)
            try:
                rollout.disable(character_id)
            except Exception:
                _log.warning("Unable to persist Rust shadow disable for %s",
                             character_id, exc_info=True)
            self._discard_character_shadows(character_id, runtime)


_INTEGRATION: RustMoodShadowIntegration | None = None
_INTEGRATION_LOCK = threading.Lock()


def integration() -> RustMoodShadowIntegration:
    global _INTEGRATION
    with _INTEGRATION_LOCK:
        if _INTEGRATION is None:
            _INTEGRATION = RustMoodShadowIntegration()
        return _INTEGRATION


def set_rust_rollout_enabled(character_id: str, enabled: bool) -> None:
    """Persist explicit per-character shadow opt-in; Python remains authoritative."""
    integration().set_enabled(character_id, enabled)
