# KRP-024 — Rust slices handoff (Claude 1, 2026-12-09)

Status: **Skills slice and MCP config reader implemented in Rust; Python `kira/skills` and `kira/mcp/config.py` are still the production owners.** Research/Search, News and the MCP client/hub are NOT started and unclaimed. The tracker row for KRP-024 still reads `[ ]`; update it to `[~]` with this summary when the tracker is next edited (it is 80 KB and the GitHub tool rewrites whole files, so it was not rewritten for these slices).

## Changed paths and commits
- `rust/kira_app/src/skills.rs` (new) — `4a96dd8`; `rust/kira_app/tests/skills.rs` (new) — `6bf71a2`
- `rust/kira_app/src/mcp_config.rs` (new, 10,502 bytes) — `b29300b`; `rust/kira_app/tests/mcp_config.rs` (new, 6,570 bytes) — `0f37deb`
- `rust/kira_app/src/lib.rs` (+`pub mod skills;`, +`pub mod mcp_config;`) — `c4a570d`, `a78b04c`

No dependency, `Cargo.toml` or `Cargo.lock` change. No user data read or modified. No Python code deleted.

## Slice 1 — Skills (ported from `kira/skills/registry.py`, `service.py`)
- Skill = directory with `manifest.json` + `SKILL.md`, never executed. Id `^[a-z0-9][a-z0-9._-]{1,63}$` (lower-cased), name ≤120, version ≤40, description ≤500, `entry` must be `SKILL.md`.
- Limits: 256 KiB per file, 64 files, 1 MiB total, 200 skills, nesting depth ≤8 (new: Python had no depth bound).
- Symlinks and special files are never followed or copied; a symlinked `SKILL.md`/`manifest.json` is invalid; uninstall refuses a symlinked path.
- Install is staged inside the library and moved with one rename; the staging directory is always removed. Refuses duplicates, the library itself, a parent or child of it, missing sources and non-directories.
- One shared library; enablement is global plus per-character; a character disable beats global enable; uninstall clears every switch; ids that are enabled but not installed are never returned.
- `SkillSettings` parses the `shared_skills` settings bucket tolerantly and serializes it back. `prompt_for`: explicitly untrusted preamble, 20,000-char cap, `[Skill truncated]`, per-character scope; skill text cannot grant capabilities (authorization stays with KRP-019).
- Evidence: `cargo test --locked -p kira-app --test skills` → **11 passed**.

## Slice 2 — `kira_mcp.json` reader (ported from `kira/mcp/config.py`)
- Typed `McpConfig { servers, agents, error }`: exactly one transport per server (`command` xor http(s) `url`), `enabled:false` skipped, caps 12 servers / 8 agents / 40 args / 12 keywords of ≤40 chars, timeout clamped 3–120 (agents 3–60), `max_tools` 1–40, level map `read|action|sensitive` with unknown → SENSITIVE, names normalised like Python `safe_name`, collisions reported in `error` (not merged).
- Secrets: header/token values stay as environment-variable NAMES; `ServerConfig`'s `Debug` prints env keys only.
- Deliberate tightenings over Python: a structurally broken file (invalid JSON, non-object top level, non-object `servers`/`agents`) enables nothing instead of keeping entries parsed before the error; file bounded to 1 MiB; non-UTF-8 refused. Difference to know: with more than 12/8 entries, which ones are kept follows sorted key order (Python kept file order).
- Evidence: `cargo test --locked -p kira-app --test mcp_config` → **9 passed**.

`cargo fmt`/`clippy` were not available on the Linux runner (rustc 1.91.1) and were not run. Windows path/ACL behavior is untested.

## Not done (remaining)
1. Skills: ZIP install (needs the `zip` crate → `Cargo.lock` change; keep ZIP-slip/symlink/limit rules from `_extract_zip`); wrap `SharedSkillService` as a `kira_app::Service` and use the KRP-020 Settings handle for `shared_skills`; inject `prompt_for` through the KRP-018 ContextBuilder; typed Tauri/IPC commands; delete `kira/skills/*` once the Rust service is the only caller (tracker rule 10).
2. MCP: stdio/HTTP client, tool catalogue merge into the KRP-019 capability catalogue with the level map, hub/agents, SSRF-safe URL policy (`kira/netguard.py`), env-var secret resolution at call time; delete `kira/mcp/config.py` only after the Rust reader is the wired caller.
3. Research/Search (`kira/webintel`) and character-scoped News (`kira/news_feed.py`) — unclaimed. Read `RESEARCH_NEWS_SKILLS_MCP_PREFLIGHT_KRP-024_2026-12-08.md` first.

## Rollback
Revert the commits above.
