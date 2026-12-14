#!/usr/bin/env python3
import sys
p = 'PROJECT_TRACKER.md'
L = open(p, encoding='utf-8').read().split('\n')
def append(prefixes, suffix):
    for i, l in enumerate(L):
        if any(l.startswith(x) for x in prefixes):
            if suffix.strip()[:40] in l: return
            L[i] = l + suffix
            return
    sys.exit('tracker row missing: ' + prefixes[0])
append(['- [~] **OPT-039'],
       ' **Evidence 2026-12-14 (Linux, Rust 1.100):** `cargo metadata --locked` on `ui/src-tauri` failed because the committed Cargo.lock was stale (`kira-news` and `kira-providers` lacked their `url` dependency); refreshed with `cargo update -w` and `--locked` passes. Signing/update-trust audit and Windows installer evidence remain open.')
append(['- [~] **SEC-016'],
       ' **Progress 2026-12-14 (adapters moved):** `JsonFileSettingsRepository`, `DpapiSecretStore` (DPAPI FFI), `SettingsRuntimeService`, `SettingsHandle` and the backup-retention constant now live in `rust/kira_host/src/settings_runtime.rs`; `kira_app` keeps `SettingsService`, the ports and `SettingsReader`; five adapter-bound tests moved to Host; `SettingsSchema::current()` exposes the compiled schema. Removed the dead `supervisor.status` Host adapter and `kse-supervisor` Windows dependency (it was registered but absent from the v1 contract, so `Host::start` failed). **Executed on Linux:** `-p kira-app` 292 pass; `-p kira-host --test settings` 5 and `--test app_domain_parity` 7 pass. Not executed: Windows; `bootstrap`/`hostd` at this tip fail earlier because `providers.test_connection` (SEC-002) is registered but not in the v1 contract. Earlier on the pre-SEC-002 base the same refactor passed bootstrap 19, hostd 1, chat 13, device 15. **Remaining:** typed Host command facade replacing `SettingsHandle::with` for non-Voice consumers (SEC-021).')
open(p, 'w', encoding='utf-8', newline='\n').write('\n'.join(L))
print('tracker updated')
