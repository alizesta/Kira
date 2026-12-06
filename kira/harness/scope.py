"""Scope evaluation (HNS-079): character, session, workspace, revision, filesystem, process, network, resources.
Filesystem paths are decided by the Rust path_policy through the registry; this checks the rest and fails closed."""
from __future__ import annotations

from dataclasses import dataclass
from urllib.parse import urlparse


@dataclass(frozen=True)
class Scope:
    character_id: str
    session_id: str
    workspace_id: str = ""
    revision: str = ""
    network_hosts: frozenset = frozenset()          # empty = no network
    allow_process: bool = False
    max_calls: int = 0                              # 0 = unlimited


@dataclass(frozen=True)
class Request:
    character_id: str
    session_id: str
    workspace_id: str = ""
    revision: str = ""
    url: str = ""
    spawns_process: bool = False
    calls_so_far: int = 0


def evaluate(scope: Scope, req: Request) -> str | None:
    """-> None when inside scope, else the reason. Every mismatch denies."""
    if req.character_id != scope.character_id:
        return "character scope mismatch"
    if req.session_id != scope.session_id:
        return "session scope mismatch"
    if scope.workspace_id and req.workspace_id != scope.workspace_id:
        return "workspace scope mismatch"
    if scope.revision and req.revision != scope.revision:
        return "repository revision changed"
    if req.url:
        host = (urlparse(req.url).hostname or "").lower()
        if not host or host not in scope.network_hosts:
            return "network host out of scope"
    if req.spawns_process and not scope.allow_process:
        return "process execution out of scope"
    if scope.max_calls and req.calls_so_far >= scope.max_calls:
        return "resource ceiling reached"
    return None
