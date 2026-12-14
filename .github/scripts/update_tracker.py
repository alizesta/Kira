#!/usr/bin/env python3
import sys
p = 'PROJECT_TRACKER.md'
L = open(p, encoding='utf-8').read().split('\n')
def edit(prefix, new_prefix, suffix):
    for i, l in enumerate(L):
        if l.startswith(prefix):
            L[i] = new_prefix + l[len(prefix):] + suffix
            return
    sys.exit('tracker row missing: ' + prefix)
edit('- [~] **OPT-039', '- [~] **OPT-039',
     ' **Evidence 2026-12-14 (Linux, Rust 1.100):** `cargo metadata --locked` on `ui/src-tauri` FAILED: the committed Cargo.lock was stale (`kira-news` and `kira-providers` lacked their `url` dependency). Lock refreshed with `cargo update -w`; `--locked` now passes. Signing/update-trust audit and Windows installer evidence remain open.')
edit('- [ ] **SEC-015', '- [x] **SEC-015',
     ' **Evidence 2026-12-14:** source-backed inventory in `docs/SETTINGS_SECRETS_INVENTORY_2026-12-14.md` (7 schema secret keys, readers/writers, `dpapi:<base64>` format, legacy sources, MCP env names, `providers_user.json` audit). Findings: `tavily_api_key` has no production reader; `GEMINI_API_KEY` env fallback in `GoogleKey`; secrets copied to `String` in bootstrap/device; no UI secret editor found in source. Static source reading only.')
edit('- [ ] **SEC-016', '- [~] **SEC-016',
     ' **Progress 2026-12-14:** `JsonFileSettingsRepository`, `DpapiSecretStore` (DPAPI FFI), `SettingsRuntimeService` and `SettingsHandle` moved to `rust/kira_host/src/settings_runtime.rs`; `kira_app` keeps `SettingsService`, repository/secret-store ports and a new object-safe `SettingsReader` port; Voice takes `Arc<dyn SettingsReader>`; the schema is exposed via `SettingsSchema::current()`; five adapter-bound tests moved to Host. Also removed the dead `supervisor.status` Host adapter and `kse-supervisor` Windows dependency (OPT-020 left it registered, so `Host::start` failed with "supervisor.status is not in the v1 contract") and updated the stale `cloud_route_is_not_used_under_local_only` expectation to `provider_unreachable`. **Tests (Linux):** `-p kira-app` 288 lib + integration pass; `-p kira-host` lib 87, bootstrap 19, hostd 1, settings 5, app_domain_parity 7, chat 13, device 15 pass. Windows not run. **Remaining:** replace the broad `SettingsHandle::with(&mut SettingsService, ..)` callback for non-Voice Host consumers with a typed command facade (completed under SEC-021).')
L.append('')
L.append('### 2026-12-14 — SEC-015 closed, SEC-016 partly done, OPT-039 lockfile fixed')
L.append('- Applied by automation from branch `bot/sec-016`; tests listed in the SEC-016 row were run on a Linux CI runner, not on Windows.')
open(p, 'w', encoding='utf-8', newline='\n').write('\n'.join(L))
print('tracker updated')
