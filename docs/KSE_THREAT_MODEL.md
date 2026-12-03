# KSE-00 — Threat Model (revision 66391e6)

## Assets
API keys and GitHub token, chat/memory data, source on `new-main`, the installed copy, backups, the owner's Windows account.

## Trust boundaries and attacker-controlled input
Model output, repository files, logs, web pages, documents, MCP / agent output and downloaded packages are untrusted. Boundaries: model ↔ tool registry; Kira ↔ child processes; Kira ↔ network; GitHub ↔ installed copy (update).

## Threats
| Threat | Existing mitigation | Gap → mitigation | Validation |
|---|---|---|---|
| Prompt injection via files/logs/web | external-content flag forces confirmation (`sysaccess`) | verify it covers GitHub reads; mark `kira_github_read` external (KSE-01) | injected-instruction fixture |
| Malicious self-commit | SENSITIVE confirmation, fixed repo/branch, protected paths | summary shows only 300 chars of a change; full diff preview (KSE-05) | long-patch case |
| Self-weakening of guards | protected path list | list is manual; move policy outside editable tree (KSE-04) | edit attempts on each guard file |
| Bad commit breaks startup | update backup, manual rollback | automatic health gate and revert (KSE-06) | broken-import drill on Windows |
| Token / secret leakage | env var, output scrub | token inherited by child processes; scrub environment (KSE-04) | inspect child environment |
| Malicious dependency update | direct pins | no hash lock or signature (KSE-08) | tampered-package case |
| Unsafe shell arguments | bounded runners | inventory every subprocess call (KSE-04) | argument fuzz cases |
| Path traversal / symlink | `PathPolicy` resolves first; GitHub path check | GitHub symlink entries untested | traversal and symlink fixtures |
| Race conditions | GitHub blob SHA rejects stale writes | local single-writer lease (KSE-10) | concurrent edit case |
| Corrupted state | settings backup, SQLite recovery | KSE journal reconciliation (KSE-06) | kill during write |
| Partial deployment | fast-forward only, snapshot | in-place update is not atomic (KSE-06) | interrupt update |
| Recovery failure | rollback integrity checks | independent supervisor (KSE-04) | corrupt-snapshot drill |

## Owner-only questions
1. Should Kira be allowed to commit without per-change confirmation later (Tier 3)?
2. Is Windows Sandbox / Hyper-V available on the target PC edition?
3. May diagnostics containing file paths be sent to cloud models?
