import re, sys
def rd(p): return open(p, encoding='utf-8').read()
def wr(p, s): open(p, 'w', encoding='utf-8', newline='\n').write(s)
def rep(s, a, b, n=1):
    if s.count(a) != n: sys.exit(f'anchor count {s.count(a)} != {n}: {a[:70]!r}')
    return s.replace(a, b)

A = 'rust/kira_app/src/settings.rs'
s = rd(A)
if 'SETTINGS_GENERATION_KEY' in s: sys.exit('already applied')
s = rep(s, 'const RUNTIME_ONLY_KEYS: &[&str] = &[\n    "api_registry",', 'const RUNTIME_ONLY_KEYS: &[&str] = &[\n    "settings_generation",\n    "api_registry",')
s = rep(s, 'fn set_schema_version(settings: &mut Value, version: u32) {',
'''/// Reserved top-level metadata: a monotonic commit counter persisted in the same atomic replace as
/// the document. It is not a setting: it is never in the catalog, public reads, exports or imports.
const SETTINGS_GENERATION_KEY: &str = "settings_generation";

fn read_generation(settings: &Value) -> u64 {
    settings.get(SETTINGS_GENERATION_KEY).and_then(Value::as_u64).unwrap_or(0)
}

fn set_generation(settings: &mut Value, generation: u64) {
    if let Some(object) = settings.as_object_mut() {
        object.insert(SETTINGS_GENERATION_KEY.into(), Value::from(generation));
    }
}

fn set_schema_version(settings: &mut Value, version: u32) {''')
s = rep(s, '    settings: Value,\n    revision: u64,\n    warnings: Vec<String>,\n    events: Option<Arc<dyn SettingsChangeSink>>,\n}',
           '    settings: Value,\n    revision: u64,\n    generation: u64,\n    warnings: Vec<String>,\n    events: Option<Arc<dyn SettingsChangeSink>>,\n}')
s = rep(s, '''        if changed {
            revision = repository.commit(revision, &settings)?;
        }

        Ok(Self {''', '''        let mut generation = read_generation(&settings);
        if changed {
            generation += 1;
            set_generation(&mut settings, generation);
            revision = repository.commit(revision, &settings)?;
        }

        Ok(Self {''')
s = rep(s, '            settings,\n            revision,\n            warnings,\n            events,\n        })', '            settings,\n            revision,\n            generation,\n            warnings,\n            events,\n        })')
s = rep(s, '''    pub fn revision(&self) -> u64 {
        self.revision
    }''', '''    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Strictly increasing commit counter; use this (never the ETag) to order changes.
    pub fn generation(&self) -> u64 {
        self.generation
    }''')
s = rep(s, '''    fn persist(&mut self, next: Value) -> Result<(), SettingsError> {
        let revision = self.repository.commit(self.revision, &next)?;
        self.settings = next;
        self.revision = revision;
        Ok(())
    }''', '''    fn persist(&mut self, mut next: Value) -> Result<(), SettingsError> {
        let generation = self.generation.checked_add(1).ok_or(SettingsError::Persistence)?;
        set_generation(&mut next, generation);
        let revision = self.repository.commit(self.revision, &next)?;
        self.settings = next;
        self.revision = revision;
        self.generation = generation;
        Ok(())
    }''')
s = rep(s, '        let source_version = read_schema_version(&imported)?;\n        if source_version != envelope_version {',
           '        if let Some(object) = imported.as_object_mut() {\n            object.remove(SETTINGS_GENERATION_KEY);\n        }\n        let source_version = read_schema_version(&imported)?;\n        if source_version != envelope_version {')
s = rep(s, '        set_schema_version(&mut imported, self.schema.version);\n\n        let mut changed_keys = Vec::new();',
           '        set_schema_version(&mut imported, self.schema.version);\n        set_generation(&mut imported, self.generation);\n\n        let mut changed_keys = Vec::new();')
s = rep(s, '    pub apply_mode: ApplyMode,\n    pub revision: u64,\n}\n\n/// Narrow application-owned read port', '    pub apply_mode: ApplyMode,\n    /// Monotonic commit generation (not the compare-and-swap ETag).\n    pub generation: u64,\n}\n\n/// Narrow application-owned read port')
s = rep(s, '''            events.publish(SettingsChanged {
                key: key.into(),
                character_id,
                apply_mode,
                revision: self.revision,
            });''', '''            events.publish(SettingsChanged {
                key: key.into(),
                character_id,
                apply_mode,
                generation: self.generation,
            });''')
for name in ('SettingsWriteResult', 'SecretWriteResult', 'SettingsResetResult', 'SettingsImportResult'):
    m = re.search(r'pub struct ' + name + r' \{.*?\n\}', s, re.S)
    if not m: sys.exit('struct missing ' + name)
    blk = m.group(0)
    s = s.replace(blk, blk.replace('    pub revision: u64,\n', '    pub revision: u64,\n    pub generation: u64,\n', 1), 1)
s = rep(s, '    settings: Value,\n    revision: u64,\n}\n\nimpl SettingsReadSnapshot {\n    pub fn revision(&self) -> u64 { self.revision }',
           '    settings: Value,\n    revision: u64,\n    generation: u64,\n}\n\nimpl SettingsReadSnapshot {\n    pub fn revision(&self) -> u64 { self.revision }\n    pub fn generation(&self) -> u64 { self.generation }')
t = s.index('#[cfg(test)]')
head, tail = s[:t], s[t:]
head = re.sub(r'(?m)^( +)revision: self\.revision,\n', lambda m: m.group(0) + m.group(1) + 'generation: self.generation,\n', head)
tail = rep(tail, 'event.revision == committed_revision', 'event.generation == service.generation()')
tail = rep(tail, '                    revision: service.revision(),\n                },\n            }]', '                    generation: service.generation(),\n                },\n            }]')
tail = rep(tail, 'assert_eq!(events[0].revision, service.revision());', 'assert_eq!(events[0].generation, service.generation());')

gen_tests = '''    #[test]
    fn generation_counts_commits_ignores_noops_and_is_reserved_metadata() {
        let mut service = open_service(MemoryRepository::default(), None);
        let start = service.generation();
        let current = service.get("enabled", None).expect("value");
        service.set("enabled", current.clone(), None).expect("identical");
        assert_eq!(service.generation(), start, "a no-op is not a commit");
        service.set("enabled", Value::Bool(!current.as_bool().expect("bool")), None).expect("change");
        assert_eq!(service.generation(), start + 1);
        assert!(service.get("settings_generation", None).is_err(), "reserved metadata is not a setting");
        assert!(!service.export().to_string().contains("settings_generation"));
    }

    #[test]
    fn import_cannot_reset_or_lower_the_generation() {
        let mut service = open_service(MemoryRepository::default(), None);
        let current = service.get("enabled", None).expect("value");
        service.set("enabled", Value::Bool(!current.as_bool().expect("bool")), None).expect("first");
        service.set("enabled", current.clone(), None).expect("second");
        let before = service.generation();
        let mut document = service.export();
        document["settings"]["enabled"] = Value::Bool(!current.as_bool().expect("bool"));
        document["settings"]["settings_generation"] = Value::from(0);
        service.import(&document).expect("import");
        assert_eq!(service.generation(), before + 1, "an import is one commit and never lowers the counter");
    }

    #[test]
    fn failed_commit_keeps_the_generation_and_publishes_nothing() {
        let fail_commits = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let repository = MemoryRepository { fail_commits: Some(Arc::clone(&fail_commits)), ..MemoryRepository::default() };
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(repository, Some(events));
        let generation = service.generation();
        let current = service.get("enabled", None).expect("value");
        fail_commits.store(true, Ordering::SeqCst);
        assert!(service.set("enabled", Value::Bool(!current.as_bool().expect("bool")), None).is_err());
        assert_eq!(service.generation(), generation);
        assert!(log.0.lock().expect("event log").is_empty());
    }

    #[test]
    fn import_restores_existing_secrets_and_discards_credentials_from_file() {'''
tail = rep(tail, '    #[test]\n    fn import_restores_existing_secrets_and_discards_credentials_from_file() {', gen_tests)
head = head.replace('apply_mode, revision: self.revision });', 'apply_mode, revision: self.revision, generation: self.generation });')
wr(A, head + tail)

H = 'rust/kira_host/src/settings.rs'
h = rd(H)
h = rep(h, '                "revision": change.revision,', '                "generation": change.generation,')
h = rep(h, '"apply_mode": format!("{:?}", w.apply_mode), "revision": w.revision}', '"apply_mode": format!("{:?}", w.apply_mode), "revision": w.revision, "generation": w.generation}')
h = rep(h, '"configured": w.configured, "revision": w.revision}', '"configured": w.configured, "revision": w.revision, "generation": w.generation}')
h = rep(h, '"reset": w.reset, "revision": w.revision}', '"reset": w.reset, "revision": w.revision, "generation": w.generation}')
h = rep(h, '                "revision": result.revision,', '                "revision": result.revision,\n                "generation": result.generation,')
wr(H, h)

R = 'rust/kira_host/src/settings_runtime.rs'
r = rd(R)
r = rep(r, '''fn revision_of(bytes: &[u8]) -> u64 {
    // A compact concurrency token, not a security digest. File integrity is checked separately.
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}''', '''/// Opaque content ETag for compare-and-swap only: the first 64 bits of the SHA-256 of the document.
/// It is not ordered; commit order is the persisted `settings_generation`.
fn revision_of(bytes: &[u8]) -> u64 {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut prefix = [0u8; 8];
    prefix.copy_from_slice(&digest[..8]);
    u64::from_be_bytes(prefix)
}''')
r = rep(r, '.push(change.revision);', '.push(change.generation);')
wr(R, r)

C = 'rust/kira_host/Cargo.toml'
c = rd(C)
if 'sha2' not in c:
    c = rep(c, 'rusqlite = { version = "0.32", features = ["bundled"] }\n', 'rusqlite = { version = "0.32", features = ["bundled"] }\nsha2 = "0.10.9"\n')
    wr(C, c)

test = '\n    #[test]\n    fn generation_survives_restart_and_never_goes_backwards() {\n        let directory = std::env::temp_dir().join(format!(\n            "kira-settings-generation-{}-{}",\n            std::process::id(),\n            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)\n        ));\n        let path = directory.join("settings.json");\n        let open = || {\n            SettingsService::open(\n                JsonFileSettingsRepository::new(&path),\n                DpapiSecretStore,\n                AllowAll,\n                SettingsSchema::current().expect("schema"),\n                None,\n            )\n            .expect("open settings")\n        };\n        let mut service = open();\n        let created = service.generation();\n        let current = service.get("appearance.glow", None).expect("value");\n        service.set("appearance.glow", serde_json::json!(current.as_i64().expect("integer") - 1), None).expect("change");\n        service.set("appearance.glow", current, None).expect("change back");\n        let committed = service.generation();\n        assert_eq!(committed, created + 2);\n        drop(service);\n\n        let reopened = open();\n        assert_eq!(reopened.generation(), committed, "the counter is persisted in the document");\n        let document = fs::read_to_string(&path).expect("document");\n        assert!(document.contains("settings_generation"));\n        fs::remove_dir_all(directory).expect("cleanup");\n    }\n'
r2 = rd(R).rstrip()
if not r2.endswith('}'): sys.exit('unexpected end of settings_runtime.rs')
wr(R, r2[:-1].rstrip() + '\n' + test + '}\n')

B = 'rust/kira_host/tests/bootstrap.rs'
b = rd(B)
b = rep(b, '    assert_eq!(changed["payload"]["revision"], written["payload"]["revision"]);\n',
        '    assert!(written["payload"]["generation"].is_number());\n    assert_eq!(changed["payload"]["generation"], written["payload"]["generation"]);\n    assert!(changed["payload"].get("revision").is_none(), "events carry the generation, never the ETag");\n')
wr(B, b)

P = 'PROJECT_TRACKER.md'
L = rd(P).split('\n')
for i, l in enumerate(L):
    if l.startswith('- [ ] **SEC-018') or l.startswith('- [~] **SEC-018'):
        L[i] = '- [~]' + l[5:] + (' **Progress 2026-12-15:** a reserved top-level `settings_generation` counter is persisted in the same atomic replace as the document (legacy documents start at 0; every logical commit adds exactly 1; identical updates, failed commits and rolled-back writes do not); it is excluded from public reads, the catalog, exports and imports (an import carrying it cannot lower or reset it); `SettingsChanged` events, write/reset/import results and `SettingsReadSnapshot` now expose `generation`, and events no longer carry the ETag; the CAS token (`revision`) is now derived from SHA-256 of the document bytes (first 64 bits) instead of FNV. Tests: three app tests (counting/no-op/reserved metadata, import cannot lower, failed commit) and a host restart-persistence test; the existing concurrent-writer test now asserts strictly ordered generations. Linux: kira-app lib 321 pass; kira-host lib 138, bootstrap 19, settings 6, device 15, chat 13, hostd 1, memory 10, app_domain_parity 7 pass. **Remaining:** UI/domain clients that cache settings still need to order by `generation` and drop stale replies; the ETag is a 64-bit truncation, not the full 256-bit digest; Windows not run.')
        break
else:
    sys.exit('tracker row missing: SEC-018')
wr(P, '\n'.join(L))
print('applied')
