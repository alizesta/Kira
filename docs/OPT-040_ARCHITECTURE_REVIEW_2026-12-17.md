# OPT-040 Independent architecture review (2026-12-17)

Reviewer: Claude (Sonnet 5.5), independent of the implementation work; did not implement any scored task.
Scorecard source: the ten dimensions in the pre-compaction tracker (commit 7337a7e, "10/10 acceptance scorecard").
Method: recorded evidence (tracker, docs/, code, tests) plus targeted local runs on Linux at HEAD f9d6e4c2.
Nothing here was run on Windows. Unverified Windows code stays unverified and caps scores.

**Verdict: NOT CERTIFIED. No dimension reaches 10/10. 2 high findings and 0 critical are unresolved.
Owner acceptance is still required; OPT-040 stays open.**

## Fresh runs (Linux, HEAD f9d6e4c2)
| Command | Result |
|---|---|
| `cargo test -p kira-chat` | pass (17+23+2) |
| `cargo test -p kira-ipc` | **FAIL** 2 of 10: `contract_is_loaded_from_the_one_schema` (105 commands vs expected 101), `payload_bounds_and_missing_handler_codes` (unimplemented != 100). AGENTS.md records "`cargo test -p kira-ipc` passes locally"; that is no longer true. |
| `cargo test -p kira-dev-checks` | **FAIL** 1 of 2: `secret_env_audit` flags `rust/kira_host/src/voice_tts.rs` (reads `KIRA_GCP_ACCESS_TOKEN`; spawns a process without `env_clear()` or allowlist). Dependency-rule tests (15) pass. |
| `npm run contracts:check` (ui) | **FAIL** "Bridge contracts are stale" |
| `npm test` (ui) | 147/148; failing: `bridge-contract-parity.test.js` (generated TS unions do not cover the canonical schema). The tracker's "UI 143/143, contracts check pass" is stale. |

## Scores (0-10, evidence-capped)
| Dimension | Score | Basis |
|---|---|---|
| Architecture and ownership | 6 | Layered crate map with `dependency_rules.json`; ownership docs exist. Open edge exceptions (memory/emotion engines to `kira-sqlite`, `kira-app` to `kira-voice-runtime`) and rusqlite in domain-layer crates; `kira_host` is a large composition root. |
| Dependency integrity | 7 | Layer rules enforced by passing automated tests; exceptions are explicit and tracked (OPT-007/022/023), but they are real violations of "inward only". |
| Core independence | 6 | Core crates build and test headless on Linux (host tests exist). Windows-only adapters never compiled here; the fast path is not wired into the chat loop. |
| Web Shell quality | 5 | 147/148 UI tests, typed bridge. Generated contracts are stale; OPT-050 WebView visual and a11y (RTL/LTR) check is a waiver, not evidence. |
| Contract integrity | 4 | One schema exists, but the mechanical check fails in three places (ipc tests, contracts:check, parity test). This is the dimension's core proof, so it is failing now. |
| Runtime reliability | 6 | State machine, queue, retry, cancel and `reliability.rs` host tests exist. No soak/panic/backpressure evidence on Windows (OPT-037/038 waived). Fast path and dispatch only tested with mocks. |
| Data integrity | 5 | SQLite split and bounded backups designed. SEC-003 migration/rollback on the owner profile unverified; SEC-024 `[~]`; one Linux test cannot cover vault retirement. |
| Security and privacy | 4 | Canary, redaction and fail-closed tests exist. Secret-env audit fails (finding H2); Credential Manager (SEC-003/018/022) and desktop control (OPT-052: `windows.rs` UIA/SendInput never compiled) unverified. Desktop control is a new high-privilege surface. |
| Observability and recovery | 5 | Crash evidence, diagnostics and Gemini trace exist. No recorded tested-recovery run on Windows; SEC-006/007/011 still `[~]`. |
| Performance and verification | 3 | OPT-001 baseline and OPT-005 SLOs waived: no budgets, no target-hardware numbers. OPT-053 numbers are mock-port microbenchmarks (us scale), not end-to-end. Verification claims in tracker/AGENTS.md already drifted from reality (see H1). |

Mean about 5.1. Scores are capped by absent Windows evidence even where Linux code looks sound.

## Findings
### Critical
None found. A Windows-only critical defect cannot be excluded because that code is unrun.

### High
- **H1 Contract drift: IPC schema vs tests vs generated UI contracts.** `rust/kira_ipc/tests/ipc.rs:89` (105 != 101) and `:210`; `ui/scripts/bridge-contract-parity.test.js:20`; `npm run contracts:check` stale (`ui/src/bridge/contracts.ts`). Commands were added to the canonical schema without regenerating or updating tests; tracker and AGENTS.md claims of passing checks are now false. Fix: `npm run contracts:generate`, update expected counts, re-run all three. **Status 2026-12-17: FIXED.** Root cause: schema grew to 105 commands without regenerating `contracts.ts` or updating `ipc.rs` counts. Regenerated contracts, counts now 105/104; kira-ipc, contracts:check and ui npm test pass.
- **H2 Secret-env audit failure.** `rust/kira_host/src/voice_tts.rs` reads `KIRA_GCP_ACCESS_TOKEN` and spawns a child without `env_clear()`/allowlist (`rust/kira_dev_checks/tests/secret_env_audit.rs:73`). Violates the secret-isolation rule enforced by the project's own audit (introduced by commit 1de01edb, Gemini Cloud TTS). Fix: pass the token through the vault/lease, clear the child env. **Status 2026-12-17: FIXED (compile unverified).** Removed the `KIRA_GCP_ACCESS_TOKEN` env read (gcloud ADC only); gcloud child uses `env_clear()` plus a non-secret allowlist; unit test added; secret_env_audit passes. kira-host lib does not compile for unrelated reasons (voice_tts.rs `resolve_voice` lifetime, vision_live.rs map type), so the host test could not run.

### Medium
- M1 Unverified Windows surface: `rust/kira_desktop/src/windows.rs` (UIA, SendInput, RegisterHotKey) never compiled; kill switch and password-field exclusion untested on target (tracker debugging checklist 1-9).
- M2 Layer exceptions remain: `scripts/dependency_rules.json` edge/external exceptions (OPT-007, OPT-022, OPT-023).
- M3 No performance baseline or SLOs (OPT-001/005 waived); OPT-053 fast path is not wired into the live loop and has no end-to-end numbers.
- M4 Open claims `[~]` SEC-006/007/011/024 and OPT-051 (a different agent's); acceptance not recorded.
- M5 Waivers (`[a]`: OPT-033/050/052, SEC-003/018/021/022) are not evidence; Windows junction, Credential Manager and WebView acceptance outstanding.
- M6 Known Linux-only failure `kira-host --test memory` hides vault-retirement behavior until run on Windows.

### Low
- L1 Large non-test `unwrap()/expect()` count by crude grep (about 800 in host/app/chat src including inline test modules); the tracker forbids production unwrap. Needs a precise lint (clippy `unwrap_used` outside tests).
- L2 Duplicate root docs `Bugsbunny.md` and `bugsbunny.md` (case collision breaks Windows checkouts).
- L3 `ui/src` holds many global CSS files (`ui-fixes.css`, `reference.css`), which weakens the presentation-only/replaceable claim.

## Conditions to re-review
Fix H1 and H2; run the Windows debugging checklist and record results; capture target-hardware baseline; resolve or owner-accept M1-M6 with bounds and deadlines. Then a fresh review may re-score.
