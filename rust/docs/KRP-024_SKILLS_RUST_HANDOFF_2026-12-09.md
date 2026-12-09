# KRP-024 — Skills slice handoff (Claude 1, 2026-12-09)

Status: **Skills slice implemented in Rust; Python `kira/skills` is still the production owner.** Research/Search, News and MCP are NOT started and unclaimed. The tracker row for KRP-024 still reads `[ ]`; update it to `[~]` with this summary when the tracker is next edited (it is 80 KB and the GitHub tool rewrites whole files, so it was not rewritten for this slice).

## Changed paths and commits
- `rust/kira_app/src/skills.rs` (new, 18,640 bytes) — `4a96dd8`
- `rust/kira_app/tests/skills.rs` (new, 11,703 bytes) — `6bf71a2`
- `rust/kira_app/src/lib.rs` (+1 line `pub mod skills;`) — `c4a570d`

No dependency, `Cargo.toml` or `Cargo.lock` change. No user data read or modified. No Python code deleted.

## Contract ported from `kira/skills/registry.py` and `service.py`
- Skill = directory with `manifest.json` + `SKILL.md`, never executed. Id `^[a-z0-9][a-z0-9._-]{1,63}$` (lower-cased), name ≤120, version ≤40, description ≤500, `entry` must be `SKILL.md`.
- Limits: 256 KiB per file, 64 files, 1 MiB total, 200 skills, nesting depth ≤8 (new: Python had no depth bound).
- Symlinks and special files are never followed or copied; a symlinked `SKILL.md`/`manifest.json` is invalid; uninstall refuses a symlinked path.
- Install is staged inside the library and moved with one rename; the staging directory is always removed. Refuses duplicates, the library itself, a parent or child of it, missing sources and non-directories.
- One shared library; enablement is global plus per-character; a character disable beats global enable; uninstall clears every switch; ids that are enabled but not installed are never returned.
- `SkillSettings` parses the `shared_skills` settings bucket tolerantly (malformed parts become empty; character keys are trimmed/lower-cased) and serializes it back.
- `prompt_for`: explicitly untrusted preamble, 20,000-char cap, `[Skill truncated]`, per-character scope; skill text cannot grant capabilities (authorization stays with KRP-019).

## Evidence
`cargo test --locked -p kira-app --test skills` → **11 passed, 0 failed** (Linux runner, rustc 1.91.1, symlink test included). `cargo fmt` and `clippy` were not available on that runner and were not run. Windows path/ACL behavior of `fs::rename` and directory removal is untested.

## Not done (remaining for the Skills slice)
1. ZIP install (Python supports it). Needs the `zip` crate, which changes `Cargo.lock`; keep ZIP-slip/symlink/limit rules from `_extract_zip`.
2. Wrap `SharedSkillService` as a `kira_app::Service` and read/write `shared_skills` through the KRP-020 Settings handle.
3. Inject `prompt_for` through the KRP-018 ContextBuilder; expose install/uninstall/enable as typed Tauri/IPC commands.
4. Delete `kira/skills/*` and its tests once the Rust service is the only caller (tracker rule 10).

## Other KRP-024 parts (unclaimed)
Research/Search (`kira/webintel`, netguard SSRF policy), character-scoped News store/refresh (`kira/news_feed.py`), MCP config/client/hub (`kira/mcp/*`). Read the preflight first: `RESEARCH_NEWS_SKILLS_MCP_PREFLIGHT_KRP-024_2026-12-08.md`.

## Rollback
Revert the three commits above.
