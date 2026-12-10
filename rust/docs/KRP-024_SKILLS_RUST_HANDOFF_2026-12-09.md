# KRP-024 — Rust slices handoff (Claude 1, updated 2026-12-10)

Status: **Skills library + service, `kira_mcp.json` reader and the SSRF/outbound-privacy policy are implemented in Rust; Python `kira/skills`, `kira/mcp/config.py` and `kira/webintel/netguard.py` are still the production owners.** The MCP client/hub, Research/Search adapters and News are NOT part of these slices. The tracker row for KRP-024 still reads `[ ]`: the tracker is 80 KB and the GitHub tool rewrites whole files, so it was not rewritten; whoever next edits it should set `[~]` and link this file.

## Changed paths and commits (all under `rust/kira_app`, no `Cargo.toml`/`Cargo.lock` change by this work)
| Path | Commit |
|---|---|
| `src/skills.rs`, `tests/skills.rs` | `4a96dd8`, `6bf71a2` (ZIP install was later added to `skills.rs` by another agent, using the `zip` crate) |
| `src/mcp_config.rs`, `tests/mcp_config.rs` | `b29300b`, `0f37deb` (hardened afterwards by another agent) |
| `src/skills_service.rs`, `tests/skills_service.rs` | `skills_service` commit of 2026-12-10, tests `f4d2d8a` |
| `src/netguard.rs`, `tests/netguard.rs` | `c26b2f9`, `c24fca0` |
| `src/lib.rs` (`pub mod` lines) | `c4a570d`, `a78b04c`, `5ab78e2` |

## 1. Skills (`skills.rs`, `skills_service.rs`)
- Library, limits, symlink refusal, atomic staged install, character-scoped enablement and `prompt_for` as described in the earlier version of this note (unchanged).
- `SkillsRuntimeService` (name `"skills"`, a `kira_app::Service`) + cloneable `SkillsHandle`: every call fails closed while the service is not running; `recover` removes `.skill-install-*` leftovers of a crashed run; every mutation persists BEFORE it is committed in memory (a failed write keeps the previous state).
- Durable enablement: `FileSkillSettingsStore` writes `skills_enablement.json` (versioned, write-then-rename, fsync). Corrupt or newer-version files are preserved as `.corrupt-N` and treated as empty. The legacy `shared_skills` bucket is imported ONCE, read-only, from the old settings file.
- **Open schema gap:** the Rust Settings schema (generated from `kira/settings_schema.py` `DEFAULTS`) does not declare `shared_skills`, so enablement cannot live in the typed Settings owner yet. Adding that key means a schema/catalog + generated-bindings change owned by KRP-020; after that, replace `FileSkillSettingsStore` with a Settings-backed store (the service only needs `load`/`save`).
- ZIP install: another agent implemented it inside `SkillRegistry::install` (zip crate). My adversarial tests in `tests/skills_service.rs` exercise it (traversal, absolute/drive/backslash/colon names, reserved Windows names, trailing dot/space, case-collisions, symlink and encrypted entries, unsupported methods, bad CRC, size lies, deflate bombs, file-count/size/entry limits, truncated/ZIP64/garbage archives). All pass. Known tolerated differences: byte-identical duplicate names are collapsed by the zip reader (one file is written, never two); local-header/central-directory name mismatches are not rejected (the central name is the one used, so no traversal), and Windows-invalid characters such as `|`, `*`, `?` fail at file creation on Windows rather than being pre-rejected.

## 2. `kira_mcp.json` reader (`mcp_config.rs`)
As in the earlier note: exactly one transport per server, caps 12/8, clamped numbers, unknown level = SENSITIVE, names normalised with collisions reported, `Debug` never prints env values, structurally broken file enables nothing, 1 MiB bound.

## 3. SSRF and outbound-privacy policy (`netguard.rs`)
Pure policy, no sockets. The HTTP/DNS adapter must call, in order: `clean_url`/`safe_url` → `check_static` (also for EVERY redirect hop) → resolve → `check_resolved(&answers, proxy)` → and again on the real peer address.
- Blocks non-http(s) schemes, userinfo, ports outside 80/443/8080/8443, localhost and internal suffixes, single-label hosts, every private/loopback/link-local/shared/reserved/multicast IPv4 range, and any IPv6 outside global unicast `2000::/3` minus 2001::/23, 2001:db8::/32, 2002::/16, 3fff::/20 (IPv4-mapped addresses use the IPv4 rules).
- Tightening over Python: legacy numeric host spellings (`2130706433`, `0x7f.1`, `127.1`, `0177.0.0.1`) are refused; hosts are punycode-encoded (no NFKC/UTS46 mapping) and limited to `[a-z0-9._-]`; messages are English with stable `code` values (Python's were Persian — localize in the UI layer).
- Iranian ISP block-page answers (`10.10.34.0/24`) report `censored` unless a proxy resolves for us.
- Privacy: `contains_secret` (sk-/AIza/gsk_/ghp_/xox*/AKIA/JWT/private-key/`api_key=` shapes plus the app's own configured keys ≥12 chars), `safe_query` (secrets refused; file paths, UNC paths, e-mails and LAN IPs removed), `safe_url` (secret query parameters, secrets, paths and e-mails refused). Same limitation as Python: `/Users/...` and `/home/...` are treated as local paths wherever they appear.

## Evidence
`cargo test --locked -p kira-app --test skills --test skills_service --test mcp_config --test netguard` on a fresh checkout of `new-main` after the last push (Linux, rustc 1.91.1): **15 + 10 (Skills service/ZIP/persistence) + 10 (MCP config) + 14 (netguard)... see below** — counts as run: skills 15, skills_service 14, mcp_config 10, netguard 10 = **49 passed, 0 failed**. `cargo fmt`/`clippy` were not available on the runner. Not tested: Windows path/ACL behavior of rename/remove, real DNS/HTTP.

## Not done (remaining for KRP-024)
1. Settings-backed enablement (schema key, see above); inject `prompt_for` through the KRP-018 ContextBuilder; typed Tauri/IPC commands for install/uninstall/enable; delete `kira/skills/*` once the Rust service is the only caller (tracker rule 10).
2. MCP: stdio/HTTP client, merge of MCP tools into the KRP-019 capability catalogue using the level map, hub/agents, env-var secret resolution at call time, wiring `netguard` into every HTTP adapter; delete `kira/mcp/config.py` and `kira/webintel/netguard.py` only after the Rust owners are the wired callers.
3. News (`kira/news_feed.py`) and the Research/Search adapters (another agent owns `research.rs`, which expects the shared SSRF-safe netguard; this module is it).

## Rollback
Revert the commits above.
