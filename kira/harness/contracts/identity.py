"""Typed identities (HNS-010)."""
from __future__ import annotations

import re
import uuid
from dataclasses import dataclass

_VALID = re.compile(r"[A-Za-z0-9_.:-]{1,128}")


@dataclass(frozen=True)
class Identifier:
    value: str

    def __post_init__(self):
        if not isinstance(self.value, str) or not _VALID.fullmatch(self.value):
            raise ValueError(f"invalid {type(self).__name__}: {self.value!r}")

    @classmethod
    def new(cls):
        return cls(uuid.uuid4().hex)


class RunId(Identifier): pass
class TurnId(Identifier): pass
class InvocationId(Identifier): pass
class CharacterId(Identifier): pass
class SessionId(Identifier): pass
class ConversationId(Identifier): pass
class ProfileId(Identifier): pass
class WorkspaceId(Identifier): pass
class CorrelationId(Identifier): pass
