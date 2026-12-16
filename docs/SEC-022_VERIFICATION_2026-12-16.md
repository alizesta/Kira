# SEC-022 verification record — 2026-12-16

Environment: Linux (Ubuntu 24, Rust 1.100 via conda-forge, Node 22). Base: `new-main` at `a87c450` plus the commits listed below. No Windows toolchain or runtime was available.

## Executed and passing (Linux)

| Area | Command | Result |
|---|---|---|
| SecretLease (zeroizing, redacted, bounded, no `String` copy) and telemetry redaction | `cargo test -p kira-core -p kira-providers --locked -j1` | 80 passed, 0 failed |
| Settings status/secret paths (oversized legacy plaintext is not reported usable; vault outage surfaced) | `cargo test -p kira-app --locked -j1 --lib settings` | 77 passed, 0 failed |
| Host (single-fetch lease reads, connection test, supervisor status) | `cargo test -p kira-host --locked -j1 --lib` | 158 passed, 1 ignored |
| Host integration | `cargo test -p kira-host --locked -j1 --test settings --test bootstrap` | 19 + 7 passed |
| Env/secret-sink audit (new) | `cargo test -p kira-dev-checks --locked` | 17 passed (includes `secret_env_audit`, 2 tests) |
| ASR child environment allowlist (new) | `cargo test -p kira-voice-runtime --locked --lib asr` | passed |
| UI | `npm test` / `npm run typecheck` / `npm run build` / `npm run contracts:check` | 143 passed; 0 new type errors; build OK; contracts OK |

## Findings fixed in this pass

- The Sherpa ASR host child inherited the full parent environment. It now starts from `env_clear()` plus an allowlist (`PATH`, `PATHEXT`, `SystemRoot`/`SYSTEMROOT`, `windir`, `COMSPEC`, `TEMP`, `TMP`, `TMPDIR`, `LANG`, `LC_ALL`, `LD_LIBRARY_PATH`). Commit `aa890a0`.
- `secret_env_audit` fails the build if production code reads a secret-like environment variable (`KEY`, `TOKEN`, `SECRET`, `PASSWORD`, `CREDENTIAL`; `KIRA_ASR_TOKENS` is a file path and is allowlisted) or spawns a process without `env_clear()` or `allowed_environment(`. It was shown to fail on the unfixed `asr.rs`. Commit `4dccdb7`.
- Static audit result for existing child processes: Piper, MCP stdio (Host and Research) and Kode already clear or allowlist the environment.
- TypeScript regression: `activateCharacter`'s callback was typed `string`, rejected by `DomainCommand`. Commit `9fd0d7d`.

## Not verified (still open)

- Windows build and the Windows-only DPAPI adapter tests (pointer-identity and vault-outage regressions) have not run.
- A byte-level zeroization check on drop is not asserted; the lease type relies on `zeroize::Zeroizing`, and tests cover redaction, bounds and borrowed UTF-8 access.

SEC-022 stays `[~]` until the Windows items run.
