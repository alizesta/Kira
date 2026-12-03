# KSE-00 — Repository Baseline (revision 66391e6, new-main, version 1.2.6)

Source inspection only. Nothing here was verified on Windows.

## Process and module ownership
| Area | Path / symbol | Process |
|---|---|---|
| Entry | `kira/main.py:main` → `kira/ui/bootstrap.py:run_application` | Kira (pythonw) |
| Composition / lifecycle | `kira/app/dependency_container.py`, `module_manager.py`, `feature_modules.py`, `event_bus.py` | in-process |
| UI | `kira/ui/` (Qt), `ui-spike/` (web UI, default), `kira/ui_bridge/` | Kira |
| Settings | `kira/config.py`, `settings_store.py`, `secret_store.py` (DPAPI) | in-process |
| Chat / memory | `kira/chat/sqlite_*.py`, `kira/memory.py`, `rust/memory_engine` (PyO3) | in-process |
| Emotion | `kira/mood.py`, `rust/emotional_engine` (PyO3) | in-process |
| Voice hosts | `rust/kira_voice_*`, `kira/piper_tts_host.py` | in-process and child processes |
| Providers | `kira/routes.py`, `hybrid_ai.py`, `provider_*.py`, `infrastructure/providers/`, `ollama_client.py`, `gemini_live.py` | in-process, network / local Ollama |
| Tools | `kira/tools/registry.py` (levels READ / ACTION / SENSITIVE), `sysaccess.py` (permission, confirmation, journal), `access.py` (PathPolicy) | in-process; `winrunner.py` children |
| External | `kira/mcp/client.py` (MCP), `kira/mcp/agents.py` (HTTP agents) | child / remote |
| Coding | `kira/code_agent.py` (read-only), `auto_agent_workspace.py`, `auto_agent_process.py` (bounded subprocess) | Kira + children |

## Startup / shutdown
`start_kira.bat` resolves `KIRA_DATA_DIR`, sets model caches, runs `.venv\Scripts\pythonw.exe -m kira.main`, appends to `logs/launcher.log`.
`run_application`: crash diagnostics → Qt + splash → settings → container + `ModuleManager.start_all` (required module failure aborts) → tool agent → MainWindow. Shutdown ordering: `kira/ui/main_window_lifecycle.py` (not audited in depth).

## Data boundaries
- `DATA_DIR` (`storage.default_data_dir`): `settings.json` (API keys), `kira_memory.sqlite3`, `kira_persona_memory*.json`, `cloud_voice.json`, `kira_jobs.json`, `logs/`. All user data; the first, second and fourth are secret-bearing or private.
- `KIRA_GITHUB_TOKEN` environment variable (secret).
- Program folder: source, `.venv`, `backup_prev/` (snapshots may include configuration files).

## Providers and tool surfaces
Configured cloud routes, custom endpoints and Ollama (order: `config.normalize_provider_order`). Tool surfaces: built-in registry, Windows control modules, web tools, MCP tools, external agents, Kode auto agent, GitHub self-edit.

## Version, dependencies, update, recovery
- Version: `kira/config.py:VERSION`; build metadata: `kira/build_info.py` (generated).
- Dependencies: `requirements*.txt`, `constraints*.txt` (direct pins only, no transitive hash lock), `rust/Cargo.toml` + `Cargo.lock`.
- Update: `update_kira.bat`: disk check → fetch `new-main` → `scripts/backup_update.ps1` → stash → fast-forward only → conditional `install.bat` / Rust build.
- Rollback: `rollback.bat` → `scripts/rollback_update.ps1` (manual; checks snapshot file count and expected HEAD).
- Existing recovery: corrupt-settings backup, rolling user-data backup, `chat/sqlite_recovery.py`, `crash_diagnostics.py`. No independent supervisor, no automatic health-gated rollback.

## Dependency graph and KSE integration boundary
```mermaid
flowchart LR
  UI[kira/ui] --> APP[kira/app] --> SVC[services, chat, providers]
  UI --> AGENT[tools/agent] --> REG[tools/registry + sysaccess]
  REG --> LOCAL[Windows / files / web / MCP]
  REG --> GH[tools/selfgithub] --> REPO[(GitHub new-main)]
  REPO -->|owner runs update_kira.bat| INSTALL[installed copy]
```
| KSE need | Reuse | New interface |
|---|---|---|
| Tool contract / policy | `tools/registry.py`, `sysaccess.py` | versioned ACI schema, policy version |
| Self-reading | `tools/selfdiag.py`, `kira_log_reader.py` | symbol index (KSE-02) |
| Self-editing | `tools/selfgithub.py` | plan / patch manifest (KSE-05) |
| Diagnostics | `runtime_logging.py`, trace logs, `dependency_health.py` | health snapshots (KSE-03) |
| Module lifecycle | `app/module_manager.py` | — |
| Recovery | update / rollback scripts | supervisor (KSE-04, KSE-06) |

## Unknowns
Windows ACL / process behavior; antivirus interaction; shutdown completeness; whether backups contain secrets in practice; AppContainer compatibility; live GitHub API behavior of self-edit.
