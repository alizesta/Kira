"""Git operations classified for ACI policy (HNS-117). Read-only runs free; the rest needs exact approval."""
from __future__ import annotations

READ = {"status", "diff", "log", "show", "branch", "rev-parse", "ls-files", "blame", "remote"}
WRITE = {"add", "commit", "checkout", "switch", "merge", "stash", "tag", "cherry-pick", "restore"}
REMOTE = {"push", "pull", "fetch", "clone"}
DESTRUCTIVE = {"reset", "revert", "clean", "rebase", "rm", "gc", "filter-branch"}
_DANGER_FLAGS = {"--force", "-f", "--force-with-lease", "--hard", "-D", "--delete", "-d"}


def classify_git(argv: list[str]) -> str:
    """-> 'read' | 'write' | 'remote' | 'destructive' | 'unknown'."""
    args = [a for a in argv if a != "git"]
    sub = next((a for a in args if not a.startswith("-")), "")
    rest = set(args)
    if sub in DESTRUCTIVE or (rest & _DANGER_FLAGS and sub in WRITE | REMOTE | {"branch"}):
        return "destructive"
    if sub == "branch" and any(not a.startswith("-") for a in args[args.index("branch") + 1:]):
        return "write"
    if sub == "remote" and any(a in ("add", "remove", "set-url", "rename") for a in args):
        return "write"
    if sub in READ:
        return "read"
    if sub in REMOTE:
        return "remote"
    if sub in WRITE:
        return "write"
    return "unknown"


def needs_approval(argv: list[str]) -> bool:
    return classify_git(argv) != "read"


def approval_scope(argv, branch: str, base: str, diff_hash: str) -> dict:
    """What an approval for this operation must be bound to."""
    return {"argv": list(argv), "branch": branch, "base": base, "diff": diff_hash, "kind": classify_git(argv)}
