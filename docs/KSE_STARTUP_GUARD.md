# KSE-04A — Minimal Windows Startup Guard

**Historical specification — not integrated with the current Rust/Tauri launcher**

**Status (2026-12-13): NOT ACTIVE for the current desktop executable.** The detailed health/rollback contract below describes the former Python/Qt startup design. It must not be treated as evidence that the current Rust/Tauri launcher is guarded or that rollback is automatic.

## Current source-of-truth entry points

- `start_kira.vbs` launches `start_kira.bat`; `start_kira.bat` directly starts `rust/target/release/kira-desktop.exe`. It does not invoke a PowerShell startup guard or KSE.
- `update_kira.bat` fetches and fast-forwards `origin/new-main`, then calls `build_kira.bat`; it now refuses non-`new-main` branches and dirty worktrees. It still does not create the documented verified snapshot, wait for a startup-health signal, or enforce `BLOCKED.json`.
- `rollback.bat` now validates the recorded revision, requires a clean `new-main` worktree, and creates a revert commit instead of checking out a detached HEAD or resetting the branch.
- `ui/src-tauri/src/main.rs` creates the single Rust Host/Runtime and performs local startup rollback for failures during its own setup, but it does not activate the independent KSE supervisor.
- `rust/kse-supervisor` is a separate CLI/service implementation; no invocation from the standard launcher or Tauri main was found.
- The documented files `scripts/startup_guard.ps1`, `scripts/backup_update.ps1`, `scripts/rollback_update.ps1`, `kira/main.py` and `kira/startup_health.py` are not present at those paths on `new-main`.

**Current impact:** the standard Rust/Tauri launch has no external nonce-bound startup health gate, no startup timeout rollback, and no persistent block-marker enforcement. The historical contract below is retained as a design reference only.

**Required integration:** define the Rust/Tauri health signal and process identity contract, make the launcher wait for it with a bounded deadline, align update/rollback scripts with the actual executable and branch state, and verify KSE activation/absence and recovery on Windows in a disposable clone.

## Startup health contract

- The external PowerShell launcher reads the exact local Git HEAD and requires the `new-main` branch.
- It creates a one-use 128-bit nonce and records a pending startup revision under the configured Kira data directory, outside the source tree.
- The nonce, expected revision, health-file path and guard directory are passed to the child process through environment variables. The token contains no user content or credentials.
- After the main window is composed, shown (or placed in the tray for autostart), and Qt processes its first event-loop tick, `kira/ui/bootstrap.py` calls `kira.startup_health.signal_startup_healthy()`.
- The signal is an atomic JSON record containing only status, nonce, revision, PID and UTC timestamp. The launcher accepts it only when all fields match the current process and pending launch.
- Default health deadline is 90 seconds. A non-zero process exit within 120 seconds after the health signal is treated as an early startup crash.

## Recovery behavior

1. If the process exits before the signal, the deadline expires, or an early crash occurs, the launcher terminates the process tree.
2. It checks `backup_prev/LATEST.txt` and requires the backup's `UPDATED_COMMIT.txt` and `UPDATED_BRANCH.txt` to match the exact failed HEAD and branch.
3. It verifies that the backup's previous commit matches `LAST_GOOD.txt` when a last-good record exists.
4. It invokes the existing protected `scripts/rollback_update.ps1`. That helper verifies the expected updated HEAD and branch before resetting the current local branch to the previous committed revision. It does not touch the separate Kira data directory.
5. The launcher verifies the restored HEAD, records it as last-good, writes `startup_guard/BLOCKED.json`, and informs the owner. The updater refuses to fetch/reapply changes while this marker exists.
6. The owner must fix/revert the failed GitHub revision, inspect the recovery record, and manually remove `BLOCKED.json` before updating again. There is no automatic retry loop.

New pre-update snapshots use format v2: each copied file has a relative-path, byte-length and SHA-256 entry in BACKUP_MANIFEST.json. The manifest also pins the immutable previous-commit, previous-branch, file-count and full-snapshot metadata. Rollback verifies the manifest, every file hash, path containment and reparse-point state before it performs any Git reset or file copy. A v2 marker with a missing or malformed manifest is rejected. Existing snapshots without a format marker remain readable through the legacy count-only path so an already-installed version can still recover; that compatibility path is explicitly weaker and does not receive the v2 integrity guarantee. This manifest is an integrity-consistency check, not a digital signature: a same-user actor able to rewrite both the snapshot and its manifest can rewrite both. Strong protection against that actor requires the OS-protected recovery boundary planned in KSE-04.

If no matching committed pre-update revision exists (for example, a first checkout without a prior Git commit), the guard does not claim rollback succeeded. It blocks startup/update and requests owner recovery. A failed rollback is also fail-closed.


## Startup progress and first-checkout recovery

- Before the first Qt event-loop tick, the Python bootstrap writes an atomic startup_guard/PROGRESS.json record at each major startup boundary and around each application-module start. The record is bound to the launch nonce, source revision and process/parent PID; it contains only a bounded phase name and elapsed milliseconds, never exception text, user content, provider output or filesystem paths.
- The PowerShell guard accepts progress only when its nonce, revision and process identity match the current launch. On timeout or early exit, it records the last phase and elapsed time in BLOCKED.json; it also records the exact recovery stage and PowerShell error type/line when snapshot verification fails. Stale or malformed progress is ignored.
- A first checkout may have no PREVIOUS_COMMIT.txt because no earlier Git commit existed. When the snapshot explicitly declares FULL_SOURCE_SNAPSHOT.txt = 1, matches the exact failed UPDATED_COMMIT.txt and branch, and no conflicting LAST_GOOD.txt exists, the guard now invokes the same verified rollback helper. The helper restores the entire pre-update source snapshot while preserving the current Git commit/branch; the guard then verifies those remain unchanged and records restored_from_full_snapshot = true. This is a source-tree restore, not a Git revision rollback.
- After copying, the rollback helper rechecks destination file type, reparse-point state, length and SHA-256 against the verified snapshot. First-checkout and normal committed rollback remain fail-closed when metadata, branch, revision, or post-copy verification differs.

## Protected boundary

KSE-12 writes are denied for `start_kira.bat`, `start_kira.vbs`, `update_kira.bat`, `rollback.bat`, `scripts/startup_guard.ps1`, `scripts/backup_update.ps1`, `scripts/rollback_update.ps1`, `kira/startup_health.py`, `kira/main.py`, `kira/__init__.py` and `kira/ui/bootstrap.py`. The guard and its state live outside the Python process; the health hook cannot write arbitrary paths.

## Owner Windows acceptance (run only in a disposable clone)

- Verify normal launch writes a matching `HEALTHY.json`, updates `LAST_GOOD.txt`, and leaves the application running.
- Use a disposable test update containing a broken import. Confirm the 90-second health gate fails, the process tree is stopped, the exact previous revision is restored, and `BLOCKED.json` is written.
- Confirm a second launch runs only the restored revision and `update_kira.bat` refuses to reapply the failed revision while the block marker exists.
- Add a fix/revert commit to the disposable remote, remove the block marker manually, update, and confirm healthy startup.
- Verify a non-zero exit within the crash window triggers rollback; a normal user close with exit code zero does not.
- Verify the Kira data directory, settings, chats, credentials, models and attachments are unchanged.
- Verify rollback after switching from a pre-existing local branch to `new-main` restores the prior commit without switching away from `new-main`.

No PowerShell execution, Windows startup, rollback simulation, local tests, builds or GitHub Actions were run by the implementation agent.
