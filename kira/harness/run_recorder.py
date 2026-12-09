"""Sequence-checked writes of one Run's states to the RunStore. A failed write is raised, never swallowed."""
from __future__ import annotations

import time

from .contracts.run import RunStatus as S


class RunRecorder:
    def __init__(self, store, run_id: str):
        self.store, self.run_id, self.sequence, self.status = store, run_id, 0, S.CREATED

    def to(self, *targets):
        for target in targets:
            result = self.store.apply(self.run_id, target.value, self.sequence, int(time.time()))
            if result is False:
                raise RuntimeError(f"Could not persist Harness Run transition: {target.value}")
            self.sequence += 1
            self.status = target
