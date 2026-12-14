#!/usr/bin/env python3
"""SEC-016 (v2): move concrete Settings adapters from kira_app to kira_host on top of the
SettingsReader port already present on new-main, remove the dead supervisor.status adapter and
fix the stale bootstrap expectation. Run from the repository root; fails loudly on a missing anchor."""
import os, re, sys, glob

def rd(p): return open(p, encoding='utf-8').read()
def wr(p, s): open(p, 'w', encoding='utf-8', newline='\n').write(s)
def sub(p, a, b):
    s = rd(p)
    if a not in s: sys.exit(f'anchor missing in {p}: {a[:70]!r}')
    wr(p, s.replace(a, b, 1))

APP = 'rust/kira_app/src/settings.rs'
HOST = 'rust/kira_host/src/settings_runtime.rs'
if os.path.exists(HOST): sys.exit('already applied')
MOVED = ['DpapiSecretStore', 'JsonFileSettingsRepository', 'SettingsHandle', 'SettingsRuntimeService']

L = rd(APP).split('\n')
def idx(s, start=0):
    for i in range(start, len(L)):
        if L[i].startswith(s): return i
    sys.exit('missing ' + s)
a1 = idx('/// Atomic JSON repository'); b1 = idx('#[derive(Clone, Copy, Debug, Eq, PartialEq)]', a1)
assert L[b1 + 1].startswith('pub enum SettingsOperation')
a2 = idx('/// Windows DPAPI adapter'); b2 = idx('pub trait SettingsChangeSink', a2)
a3 = idx('/// Registers the single Settings owner'); b3 = idx('pub struct SettingsService<R, S, A>', a3)
t = idx('static TEMP_FILE_SEQUENCE')
blk3 = L[a3:b3]
k1 = next(i for i, l in enumerate(blk3) if l.startswith('/// Narrow application-owned read port'))
k2 = next(i for i in range(k1, len(blk3)) if blk3[i] == '}')
port = blk3[k1:k2 + 1] + ['']          # stays in kira_app
blk3 = blk3[:k1] + blk3[k2 + 1:]
host = ['//! Host-owned Settings adapters (SEC-016): atomic JSON file repository, Windows DPAPI secret',
        '//! store and the Runtime composition of the single Settings owner. `kira_app` keeps only the',
        '//! domain service, the repository/secret-store ports and the read port.', '',
        'use base64::Engine as _;', 'use kira_app::settings::*;', 'use serde_json::Value;',
        'use std::collections::BTreeMap;',
        'use std::fs::{self, OpenOptions};', 'use std::io::Write;', 'use std::path::{Path, PathBuf};',
        'use std::sync::atomic::{AtomicU64, Ordering};', 'use std::sync::{Arc, Mutex};',
        'use std::time::{SystemTime, UNIX_EPOCH};', '', L[t], L[t + 1] if L[t + 1].startswith('const SETTINGS_BACKUP_RETENTION') else '', '']
for blk in (L[a1:b1], L[a2:b2], blk3): host += blk
rm = set(range(a1, b1)) | set(range(a2, b2)) | set(range(a3, b3)) | {t} | ({t + 1} if L[t + 1].startswith('const SETTINGS_BACKUP_RETENTION') else set())
L2 = []
for i, l in enumerate(L):
    if i == a3: L2 += port
    if i not in rm: L2.append(l)
L = L2

def find(name):
    i = next(k for k, l in enumerate(L) if l.startswith('    fn ' + name))
    j = i
    while L[j - 1].strip().startswith('#['): j -= 1
    e = next(k for k in range(i + 1, len(L)) if L[k] == '    }') + 1
    while e < len(L) and L[e] == '': e += 1
    return j, e
names = ['json_repository_atomically_replaces', 'settings_runtime_service_can_retry_recovery',
         'settings_runtime_service_recovers_before_reporting', 'malformed_dpapi_ciphertext_is_preserved',
         'corrupt_settings_are_backed_up_before']
rngs = sorted(find(n) for n in names)
moved = ['\n'.join(L[a:b]) for a, b in rngs]
drop = set(i for a, b in rngs for i in range(a, b))
L = [l for i, l in enumerate(L) if i not in drop]
s = '\n'.join(L)
for imp in ['use base64::Engine as _;', 'use std::fs::{self, OpenOptions};', 'use std::io::Write;',
            'use std::path::{Path, PathBuf};', 'use std::sync::atomic::{AtomicU64, Ordering};',
            'use std::time::{SystemTime, UNIX_EPOCH};']:
    s = s.replace(imp + '\n', '', 1)
s = s.replace('mod tests {\n    use super::*;\n',
              'mod tests {\n    use super::*;\n    use base64::Engine as _;\n    use std::sync::atomic::Ordering;\n', 1)
s = s.replace('    fn new(bytes: Vec<u8>) -> Self {\n        Self { bytes }', '    pub fn new(bytes: Vec<u8>) -> Self {\n        Self { bytes }', 1)
if 'pub fn current()' not in s:
    s = s.replace('    pub fn from_json(input: &str) -> Result<Self, SettingsError> {',
 '    /// The schema compiled into this build (v12).\n    pub fn current() -> Result<Self, SettingsError> {\n        Self::from_json(include_str!("../settings_schema_v12.json"))\n    }\n\n    pub fn from_json(input: &str) -> Result<Self, SettingsError> {', 1)
wr(APP, s)

x = '\n'.join(host)
x = x.replace('crate::Service', 'kira_app::Service')
x = x.replace('SettingsSchema::from_json(include_str!("../settings_schema_v12.json"))', 'SettingsSchema::current()')
x = x.replace('crate::events::EventHub', 'kira_app::events::EventHub')
body = '\n'.join(moved).replace('schema()', 'SettingsSchema::current().expect("schema")').replace('TestSecrets', 'DpapiSecretStore')
hdr = '''
#[cfg(test)]
mod tests {
    use super::*;

    struct AllowAll;

    impl SettingsAuthorizer for AllowAll {
        fn authorize(&self, _key: &str, _operation: SettingsOperation) -> Result<(), SettingsError> {
            Ok(())
        }
    }

'''
x += hdr + body + '\n}\n'
x = x.replace('crate::RuntimeBuilder', 'kira_app::RuntimeBuilder').replace('crate::AppError', 'kira_app::AppError').replace('crate::Phase', 'kira_app::Phase')
wr(HOST, x)

# ---- Host wiring: repoint every import of a moved item (generic, tolerant of concurrent edits)
pat = re.compile(r'use kira_app::settings::(?:\{([^}]*)\}|(\w+));')
def fix(path, prefix):
    s = rd(path)
    found = []
    def rep(m):
        items = [i.strip() for i in (m.group(1) if m.group(1) is not None else m.group(2)).split(',') if i.strip()]
        keep = [i for i in items if i not in MOVED]
        mv = [i for i in items if i in MOVED]
        if not mv: return m.group(0)
        found.extend(mv)
        out = []
        if keep: out.append('use kira_app::settings::{' + ', '.join(keep) + '};')
        out.append(f'use {prefix}::settings_runtime::{{{", ".join(sorted(set(mv)))}}};')
        return '\n'.join(out)
    s2 = pat.sub(rep, s)
    if found: wr(path, s2)
    return found
for p in sorted(glob.glob('rust/kira_host/src/*.rs')):
    if not p.endswith('settings_runtime.rs'): fix(p, 'crate')
for p in sorted(glob.glob('rust/kira_host/tests/*.rs')): fix(p, 'kira_host')
sub('rust/kira_host/src/lib.rs', 'pub mod settings;', 'pub mod settings;\npub mod settings_runtime;')

# ---- dead supervisor.status adapter (rejected by the v1 contract; Host::start failed)
sub('rust/kira_host/src/lib.rs', 'pub mod supervisor_status;\n', '')
sub('rust/kira_host/src/bootstrap.rs', '        crate::supervisor_status::register(&mut dispatcher)?;\n', '')
os.remove('rust/kira_host/src/supervisor_status.rs')
sub('rust/kira_host/Cargo.toml', 'kse-supervisor = { path = "../kse-supervisor" }\n', '')

# ---- stale expectation (provider layer reports provider_unreachable)
TB = 'rust/kira_host/tests/bootstrap.rs'
s = rd(TB)
i = s.index('fn cloud_route_is_not_used_under_local_only')
a = 'json!("unavailable")'
j = s.find(a, i)
if j != -1 and j - i < 1500:
    wr(TB, s[:j] + 'json!("provider_unreachable")' + s[j + len(a):])

# ---- unrelated blocker on new-main: memory_engine uses pending_forget_* helpers that schema.rs does not re-export
SCH = 'rust/memory_engine/src/store/schema.rs'
s = rd(SCH)
if 'pending_forget_watermark' not in s.split('pub(super) use verify')[0]:
    anchor = 'pub(super) use recovery::{\n    backup_candidates,'
    if anchor in s:
        wr(SCH, s.replace(anchor, 'pub(super) use recovery::{\n    clear_pending_forget, pending_forget_watermark, persist_pending_forget, backup_candidates,', 1))

# ---- unrelated blocker on new-main: SecretString::is_empty is used but not defined
TR = 'rust/kira_voice_live_bridge/src/transport.rs'
s = rd(TR)
m = '    fn as_str(&self) -> &str {\n        &self.0\n    }\n}\n\nimpl Drop for SecretString {'
if 'is_empty' in s and 'fn is_empty' not in s and m in s:
    wr(TR, s.replace(m, '    fn as_str(&self) -> &str {\n        &self.0\n    }\n\n    fn is_empty(&self) -> bool {\n        self.0.is_empty()\n    }\n}\n\nimpl Drop for SecretString {', 1))
print('applied')
