"""Runtime integration layer between Kira's Python emotion system and the Rust engine."""

from __future__ import annotations

from dataclasses import dataclass, field
import json
import os
from pathlib import Path
import threading
import time
from typing import Any, Callable, Dict, Iterable, List, Optional, Tuple

from .rust_authority import (
    AUTHORITY_STATE_ACTIVE,
    AUTHORITY_STATE_ROLLBACK_DISABLED,
    AUTHORITY_STATE_SHADOW,
    RustAuthorityGate,
)
from .schema import EmotionState, ALLOWED_EMOTIONS


DATA_DIR = Path(__file__).resolve().parents[2] / "data"


@dataclass
class ShadowMismatchRecord:
    character_id: str
    emotion: str
    python_value: float
    rust_value: float
    delta: float
    timestamp: float = field(default_factory=time.time)


class RustRuntimeIntegration:
    """Manages shadow evaluation, authority cutover, and recovery markers."""

    def __init__(self, data_dir: Optional[Path] = None):
        self.data_dir = Path(data_dir) if data_dir is not None else DATA_DIR
        self._lock = threading.RLock()
        self._char_locks: Dict[str, threading.RLock] = {}
        self._authority_gate = RustAuthorityGate()

    def _character_lock(self, character_id: str) -> threading.RLock:
        cid = RustAuthorityGate._validate_id(character_id)
        with self._lock:
            lock = self._char_locks.get(cid)
            if lock is None:
                lock = threading.RLock()
                self._char_locks[cid] = lock
            return lock

    def _authority_state_path(self, character_id: str) -> Path:
        cid = RustAuthorityGate._validate_id(character_id)
        return self.data_dir / "rust_feedback_shadow" / f"{cid}.authority.json"

    def _authority_marker_path(self, character_id: str) -> Path:
        cid = RustAuthorityGate._validate_id(character_id)
        return self.data_dir / "rust_feedback_shadow" / f"{cid}.authority.recovering"

    def _authority_disabled_path(self, character_id: str) -> Path:
        cid = RustAuthorityGate._validate_id(character_id)
        return self.data_dir / "rust_feedback_shadow" / f"{cid}.authority.disabled.json"

    def has_active_authority_marker(self, character_id: str) -> bool:
        cid = RustAuthorityGate._validate_id(character_id)
        return self._authority_marker_path(cid).exists()

    def is_authority_rollback_disabled(self, character_id: str) -> bool:
        cid = RustAuthorityGate._validate_id(character_id)
        path = self._authority_disabled_path(cid)
        return path.exists()

    def _write_json_atomic(self, path: Path, payload: Dict[str, Any]) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        tmp_path = path.with_suffix(f"{path.suffix}.tmp.{os.getpid()}")
        with tmp_path.open("w", encoding="utf-8") as handle:
            json.dump(payload, handle, ensure_ascii=False, indent=2)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(tmp_path, path)

    def _durable_unlink(self, path: Path) -> None:
        try:
            path.unlink()
        except FileNotFoundError:
            return

    def get_authority_state(self, character_id: str) -> str:
        cid = RustAuthorityGate._validate_id(character_id)
        with self._character_lock(cid):
            state_path = self._authority_state_path(cid)
            if not state_path.exists():
                return AUTHORITY_STATE_SHADOW
            try:
                data = json.loads(state_path.read_text(encoding="utf-8"))
            except (OSError, json.JSONDecodeError):
                return AUTHORITY_STATE_SHADOW
            state = str(data.get("state") or AUTHORITY_STATE_SHADOW)
            if state in {
                AUTHORITY_STATE_SHADOW,
                AUTHORITY_STATE_ACTIVE,
                AUTHORITY_STATE_ROLLBACK_DISABLED,
            }:
                return state
            return AUTHORITY_STATE_SHADOW

    def is_authoritative(self, character_id: str) -> bool:
        return self.get_authority_state(character_id) == AUTHORITY_STATE_ACTIVE

    def activate_authority(self, character_id: str, reason: str = "cutover") -> Dict[str, Any]:
        cid = RustAuthorityGate._validate_id(character_id)
        with self._character_lock(cid):
            marker = self._authority_marker_path(cid)
            self._write_json_atomic(
                marker,
                {
                    "character_id": cid,
                    "operation": "activate_authority",
                    "reason": reason,
                    "timestamp": time.time(),
                },
            )
            payload = {
                "character_id": cid,
                "state": AUTHORITY_STATE_ACTIVE,
                "reason": reason,
                "updated_at": time.time(),
            }
            self._write_json_atomic(self._authority_state_path(cid), payload)
            self._durable_unlink(marker)
            return payload

    def disable_authority_rollback(self, character_id: str, reason: str = "manual_lock") -> Dict[str, Any]:
        cid = RustAuthorityGate._validate_id(character_id)
        with self._character_lock(cid):
            payload = {
                "character_id": cid,
                "disabled": True,
                "reason": reason,
                "updated_at": time.time(),
            }
            self._write_json_atomic(self._authority_disabled_path(cid), payload)
            return payload

    def recover_interrupted_authority(self, character_id: str) -> Optional[str]:
        cid = RustAuthorityGate._validate_id(character_id)
        with self._character_lock(cid):
            marker = self._authority_marker_path(cid)
            if not marker.exists():
                return None
            state_path = self._authority_state_path(cid)
            recovered_state = AUTHORITY_STATE_SHADOW
            if state_path.exists():
                try:
                    data = json.loads(state_path.read_text(encoding="utf-8"))
                    if data.get("state") == AUTHORITY_STATE_ACTIVE:
                        recovered_state = AUTHORITY_STATE_ACTIVE
                except (OSError, json.JSONDecodeError):
                    recovered_state = AUTHORITY_STATE_SHADOW
            self._durable_unlink(marker)
            return recovered_state

    def compare_states(
        self,
        character_id: str,
        python_state: EmotionState,
        rust_values: Dict[str, float],
        tolerance: float = 1e-4,
    ) -> List[ShadowMismatchRecord]:
        cid = RustAuthorityGate._validate_id(character_id)
        mismatches: List[ShadowMismatchRecord] = []
        for name in ALLOWED_EMOTIONS:
            py_val = float(getattr(python_state, name, 0.0))
            rs_val = float(rust_values.get(name, 0.0))
            delta = abs(py_val - rs_val)
            if delta > tolerance:
                mismatches.append(
                    ShadowMismatchRecord(
                        character_id=cid,
                        emotion=name,
                        python_value=py_val,
                        rust_value=rs_val,
                        delta=delta,
                    )
                )
        return mismatches


def integration(data_dir: Optional[Path] = None) -> RustRuntimeIntegration:
    return RustRuntimeIntegration(data_dir=data_dir)
