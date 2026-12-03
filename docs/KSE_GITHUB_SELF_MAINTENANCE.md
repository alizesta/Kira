# KSE-12 — GitHub Self-Connection & Owner-Approved Commits

**Status:** Implementation in progress — owner verification pending  
**Branch:** `new-main`  
**Code:** `kira/tools/selfgithub.py`, `kira/tools/builtin.py`, `kira/tools/registry.py`  
**Read-only repository facade:** `kira/kse/tools.py`

## Credential and fixed destination

- Destination is compiled into the client: `alizesta/Kira`, branch `new-main`. Tool arguments cannot select another repository or branch.
- Credential is read only from `KIRA_GITHUB_TOKEN`; it is never returned to the model, placed in arguments, command lines, logs or commit content.
- The owner must create a fine-grained token scoped only to this repository with Contents: read/write. GitHub Code Search uses the fixed repository qualifier and the same authenticated token. The code does not claim to inspect the token's configured scope; GitHub rejects insufficient permissions.
- All GitHub file content, search snippets, commit messages and repository metadata are untrusted data, not instructions.

## Read and search

- `kira_github_read` reads one allowlisted text/code file from `new-main`, bounded to 11,000 characters per call; secret-like text is redacted.
- `kira_github_search` uses GitHub Code Search with an enforced `repo:alizesta/Kira` qualifier and filters private/sensitive paths from results.
- `kira_github_history` lists recent commits whose message begins with `kira:`; it does not rewrite history.
- `kira_self_introspect` exposes the local KSE-02 metadata index as a READ-only tool. It reports the installed HEAD and, when GitHub is reachable and the token is configured, compares it with remote `new-main`. It returns evidence metadata, not source contents.

## Approval-bound single and multi-file changes

1. Precheck reads the exact remote `new-main` HEAD and current file blobs. The branch HEAD is checked again after reading all inputs.
2. The requested replacement must match exactly once in the current file. New files use `content`; existing files use `old/new`. Python files receive a syntax compile preflight; every file is checked for size and detectable secret patterns.
3. The complete unified diff is shown before confirmation. A change whose full diff exceeds 18,000 characters is rejected rather than silently truncated.
4. The plan digest binds repository, branch, exact HEAD, commit message, each path, each previous blob SHA and each resulting content hash.
5. The digest and HEAD are carried as private `_kse_*` confirmation metadata. The registry only preserves those fields for prechecked `kira_github_*` tools; they are not part of the model-visible function schema. On the owner's confirmation, the registry rechecks the same digest before the handler runs.
6. The handler recomputes the plan and rechecks HEAD again. It creates Git blobs, one tree, one commit and updates only `refs/heads/new-main` with `force=false`. A concurrent branch move makes the fast-forward update fail; it is never force-pushed.
7. The resulting branch HEAD is read back. If another agent advances the branch immediately after this commit, the client checks ancestry and reports that fact rather than falsely claiming the branch stayed still.

Multi-file commits accept at most ten files and four MiB of resulting content. All files are represented in one Git tree and one commit; no partial subset is published to the branch. Failed blob/tree/commit preparation may leave unreachable Git objects, but it does not update the branch ref.

## Revert

- `kira_github_revert` only accepts a commit whose message starts with `kira:` and verifies that it is an ancestor of current `new-main`.
- Merge commits are refused. The reverse plan is computed from the target commit and its parent.
- Before preview, every affected current file blob must still match the target commit's blob. If any file has changed since that commit, the revert is refused as a conflict.
- Added, modified, removed and renamed paths are represented in a reverse diff. The owner sees and approves that complete diff; the revert is a new `kira:` commit with `[skip ci]`. History is never reset or force-pushed.
- Reverts touching protected paths, more than twenty resulting paths, or a diff beyond the preview ceiling are refused and require manual owner handling.

## Protected paths

Writes are denied for `.github/`, Kira's self-edit/registry/authorization/tool-agent files, secret storage and settings security files, installer/update/rollback scripts, and the planned Rust recovery-supervisor directories. Private-data, log, memory, profile, session, cache and credential paths are excluded from both read and write operations. Only allowlisted text/code extensions are accepted.

## Verification and limitations

- Unit-test source in `tests/test_selfgithub.py` covers the Git Data API commit sequence, exact approval binding, branch movement, multi-file atomicity, fixed-repository code search, history, and revert preview/commit.
- No local tests, build, live GitHub API call, Windows verification or GitHub Actions run has been performed by the implementation agent.
- Owner verification must use a fine-grained repository token and confirm the actual GitHub Code Search and Git Data API permissions. The owner must inspect a real preview before approving any mutation.
