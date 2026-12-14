#!/usr/bin/env python3
"""One-shot, deterministic source transformation: SEC-016 + dead supervisor adapter removal.
Run from the repository root. Fails loudly when any anchor is missing."""
import os, re, sys

def rd(p): return open(p, encoding='utf-8').read()
def wr(p, s): open(p, 'w', encoding='utf-8', newline='\n').write(s)
def sub(p, a, b, count=1):
    s = rd(p)
    if a not in s: sys.exit(f'anchor missing in {p}: {a[:70]!r}')
    wr(p, s.replace(a, b, count))

APP = 'rust/kira_app/src/settings.rs'
HOST = 'rust/kira_host/src/settings_runtime.rs'
if os.path.exists(HOST): sys.exit('already applied')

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
host = ['//! Host-owned Settings adapters (SEC-016): atomic JSON file repository, Windows DPAPI secret',
        '//! store and the Runtime composition of the single Settings owner. `kira_app` keeps only the',
        '//! domain service, the repository/secret-store ports and the read port.', '',
        'use base64::Engine as _;', 'use kira_app::settings::*;', 'use serde_json::Value;',
        'use std::fs::{self, OpenOptions};', 'use std::io::Write;', 'use std::path::{Path, PathBuf};',
        'use std::sync::atomic::{AtomicU64, Ordering};', 'use std::sync::{Arc, Mutex};',
        'use std::time::{SystemTime, UNIX_EPOCH};', '', L[t], '']
for blk in (L[a1:b1], L[a2:b2], L[a3:b3]): host += blk
rm = set(range(a1, b1)) | set(range(a2, b2)) | set(range(a3, b3)) | {t, t + 1}
L = [l for i, l in enumerate(L) if i not in rm]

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
s = s.replace('    pub fn from_json(input: &str) -> Result<Self, SettingsError> {',
 '    /// The schema compiled into this build (v12).\n    pub fn current() -> Result<Self, SettingsError> {\n        Self::from_json(include_str!("../settings_schema_v12.json"))\n    }\n\n    pub fn from_json(input: &str) -> Result<Self, SettingsError> {', 1)
port = '''/// Read-only, object-safe Settings port for Application consumers (Voice, ...). Hosts implement it
/// over the single Settings owner; consumers never depend on Host, the vault or the filesystem.
pub trait SettingsReader: Send + Sync {
    /// Reads every `(key, character_id)` pair from one consistent view of the Settings owner.
    fn read_many(&self, reads: &[(&str, Option<&str>)]) -> Result<Vec<Value>, SettingsError>;
}

pub trait SettingsChangeSink'''
assert 'pub trait SettingsChangeSink' in s
s = s.replace('pub trait SettingsChangeSink', port, 1)
wr(APP, s)

V = 'rust/kira_app/src/voice.rs'
sub(V, 'use crate::settings::{SettingsAuthorizer, SettingsError, SettingsHandle};',
       'use crate::settings::{SettingsError, SettingsReader};')
sub(V, '''pub struct SettingsVoiceProfileProvider<A> {
    settings: SettingsHandle<A>,
}

impl<A> SettingsVoiceProfileProvider<A>
where
    A: SettingsAuthorizer + 'static,
{
    pub fn new(settings: SettingsHandle<A>) -> Self {
        Self { settings }
    }
}

impl<A> VoiceProfileProvider for SettingsVoiceProfileProvider<A>
where
    A: SettingsAuthorizer + 'static,
{''', '''pub struct SettingsVoiceProfileProvider {
    settings: Arc<dyn SettingsReader>,
}

impl SettingsVoiceProfileProvider {
    pub fn new(settings: Arc<dyn SettingsReader>) -> Self {
        Self { settings }
    }
}

impl VoiceProfileProvider for SettingsVoiceProfileProvider {''')
t = rd(V)
old = t[t.index('            self.settings\n                .with(|settings| {'):t.index('                .map_err(VoiceError::Settings)?;')]
new = '''            {
                let mut values = self
                    .settings
                    .read_many(&[
                        ("character_voice", Some(character_id.as_str())),
                        ("default_tts_backend", None),
                        ("tts_engine", None),
                        ("voice_rate", None),
                        ("voice_volume", None),
                        ("local_voice_tts_model", None),
                        ("gemini_tts_model", None),
                    ])
                    .map_err(VoiceError::Settings)?
                    .into_iter();
                let mut next = || values.next().unwrap_or(Value::Null);
                (next(), next(), next(), next(), next(), next(), next())
            };'''
t = t.replace(old + '                .map_err(VoiceError::Settings)?;', new, 1)
t = t.replace('''    pub fn with_settings<A>(self, settings: SettingsHandle<A>) -> Self
    where
        A: SettingsAuthorizer + 'static,
    {''', '''    pub fn with_settings(self, settings: Arc<dyn SettingsReader>) -> Self {''', 1)
wr(V, t)

x = '\n'.join(host)
x = x.replace('crate::Service', 'kira_app::Service')
x = x.replace('SettingsSchema::from_json(include_str!("../settings_schema_v12.json"))', 'SettingsSchema::current()')
x = x.replace('crate::events::EventHub', 'kira_app::events::EventHub')
x += '''
impl<A> SettingsReader for SettingsHandle<A>
where
    A: SettingsAuthorizer + Send + 'static,
{
    fn read_many(&self, reads: &[(&str, Option<&str>)]) -> Result<Vec<Value>, SettingsError> {
        self.with(|settings| reads.iter().map(|(key, character)| settings.get(key, *character)).collect())
    }
}
'''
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

H = 'rust/kira_host/src/'
sub(H + 'lib.rs', 'pub mod settings;', 'pub mod settings;\npub mod settings_runtime;')
sub(H + 'lib.rs', 'pub mod supervisor_status;\n', '')
sub(H + 'bootstrap.rs', 'use kira_app::settings::{SettingsChangeSink, SettingsRuntimeService};',
    'use crate::settings_runtime::SettingsRuntimeService;\nuse kira_app::settings::SettingsChangeSink;')
sub(H + 'bootstrap.rs', '.with_settings(settings_handle.clone())', '.with_settings(std::sync::Arc::new(settings_handle.clone()))')
sub(H + 'bootstrap.rs', '        crate::supervisor_status::register(&mut dispatcher)?;\n', '')
for f in ('device', 'providers', 'voice'):
    sub(H + f + '.rs', 'use kira_app::settings::{SettingsAuthorizer, SettingsHandle};',
        'use crate::settings_runtime::SettingsHandle;\nuse kira_app::settings::SettingsAuthorizer;')
sub(H + 'settings.rs', 'SettingsError, SettingsHandle, SettingsOperation};',
    'SettingsError, SettingsOperation};\nuse crate::settings_runtime::SettingsHandle;')
os.remove(H + 'supervisor_status.rs')
sub('rust/kira_host/Cargo.toml', 'kse-supervisor = { path = "../kse-supervisor" }\n', '')
TT = 'rust/kira_host/tests/'
sub(TT + 'settings.rs', 'use kira_app::settings::SettingsRuntimeService;', 'use kira_host::settings_runtime::SettingsRuntimeService;')
sub(TT + 'app_domain_parity.rs', 'use kira_app::settings::{\n    JsonFileSettingsRepository, SecretStore,',
    'use kira_host::settings_runtime::JsonFileSettingsRepository;\nuse kira_app::settings::{\n    SecretStore,')
s = rd(TT + 'bootstrap.rs')
i = s.index('fn cloud_route_is_not_used_under_local_only')
a = 'json!("unavailable")'
j = s.index(a, i)
wr(TT + 'bootstrap.rs', s[:j] + 'json!("provider_unreachable")' + s[j + len(a):])
print('applied')
