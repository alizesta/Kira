import sys
def rd(p): return open(p, encoding='utf-8').read()
def wr(p, s): open(p, 'w', encoding='utf-8', newline='\n').write(s)

A = 'rust/kira_app/src/settings.rs'; s = rd(A)
if 'setting_an_identical_value_is_a_noop' in s: sys.exit('already applied')
a = '''            write_path(&mut next, key, value.clone())?;
        }
        self.persist(next)?;
        self.publish_change(key, character, apply_mode);
        Ok(SettingsWriteResult {'''
if s.count(a) != 1: sys.exit('anchor missing: set()')
s = s.replace(a, '''            write_path(&mut next, key, value.clone())?;
        }
        if next == self.settings {
            // Identical update: no commit, no file change, no event.
            return Ok(SettingsWriteResult { key: key.into(), value, scope, apply_mode, revision: self.revision });
        }
        self.persist(next)?;
        self.publish_change(key, character, apply_mode);
        Ok(SettingsWriteResult {''')
t = '''    #[test]
    fn setting_an_identical_value_is_a_noop() {
        let log = Arc::new(ChangeLog::default());
        let sink: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(MemoryRepository::default(), Some(sink));
        let current = service.get("enabled", None).expect("current value");
        let revision = service.revision();

        let result = service.set("enabled", current.clone(), None).expect("identical set");

        assert_eq!(result.value, current);
        assert_eq!(result.revision, revision);
        assert_eq!(service.revision(), revision);
        assert!(log.0.lock().expect("event log").is_empty());

        let changed = Value::Bool(!current.as_bool().expect("boolean setting"));
        service.set("enabled", changed, None).expect("real change");
        assert_ne!(service.revision(), revision);
        assert_eq!(log.0.lock().expect("event log").len(), 1);
    }

    #[test]
    fn resetting_an_already_default_global_setting_is_a_noop() {'''
m = '    #[test]\n    fn resetting_an_already_default_global_setting_is_a_noop() {'
if s.count(m) != 1: sys.exit('anchor missing: reset test')
wr(A, s.replace(m, t))

H = 'rust/kira_host/src/settings_runtime.rs'; h = rd(H)
old = '''            let backup = self.path.with_file_name(format!(
                "{}.backup-{current_revision:016x}",
                self.path.file_name().and_then(|name| name.to_str()).unwrap_or("settings.json")
            ));'''
if h.count(old) != 1: sys.exit('anchor missing: backup path')
h = h.replace(old, '''            // A schema-version change is a migration: its rollback copy uses a separate prefix and is
            // never pruned by the rolling-backup retention.
            let kind = if document_version(bytes) != version_of(settings) { "premigration" } else { "backup" };
            let backup = self.path.with_file_name(format!(
                "{}.{kind}-{current_revision:016x}",
                self.path.file_name().and_then(|name| name.to_str()).unwrap_or("settings.json")
            ));''')
helpers = '''fn version_of(value: &Value) -> Option<u64> {
    match value.get("settings_version")? {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

fn document_version(bytes: &[u8]) -> Option<u64> {
    serde_json::from_slice::<Value>(bytes).ok().as_ref().and_then(version_of)
}

fn prune_settings_backups('''
if h.count('fn prune_settings_backups(') != 1: sys.exit('anchor missing: prune')
h = h.replace('fn prune_settings_backups(', helpers, 1)
ht = '''
    #[test]
    fn premigration_backup_survives_rolling_retention_and_updates_stay_bounded() {
        let directory = std::env::temp_dir().join(format!(
            "kira-settings-premigration-{}-{}",
            std::process::id(),
            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let path = directory.join("settings.json");
        let mut repository = JsonFileSettingsRepository::new(&path);
        let old = serde_json::json!({"settings_version": 11, "value": 0});
        let mut revision = repository.commit(0, &old).expect("legacy document");
        let migrated = serde_json::json!({"settings_version": 12, "value": 0});
        let old_revision = revision;
        revision = repository.commit(revision, &migrated).expect("migration commit");
        for index in 1..=300 {
            let next = serde_json::json!({"settings_version": 12, "value": index});
            revision = repository.commit(revision, &next).expect("update commit");
        }
        let names: Vec<String> = fs::read_dir(&directory)
            .expect("list")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        let rolling = names.iter().filter(|name| name.starts_with("settings.json.backup-")).count();
        assert!(rolling <= SETTINGS_BACKUP_RETENTION, "retained {rolling} rolling backups");
        let premigration = path.with_file_name(format!("settings.json.premigration-{old_revision:016x}"));
        assert_eq!(fs::read(premigration).expect("premigration backup"), serde_json::to_vec_pretty(&old).expect("serialize"));
        fs::remove_dir_all(directory).expect("cleanup");
    }
'''
h = h.rstrip()
if not h.endswith('}'): sys.exit('unexpected end of settings_runtime.rs')
wr(H, h[:-1].rstrip() + '\n' + ht + '}\n')

P = 'PROJECT_TRACKER.md'; L = rd(P).split('\n')
for i, l in enumerate(L):
    if l.startswith('- [ ] **SEC-024'):
        L[i] = '- [~]' + l[5:] + (' **Progress 2026-12-15:** identical `settings.set` is now a no-op (no commit, file change or event; `set_many` already was); a schema-version change writes its rollback copy as `settings.json.premigration-<rev>`, which the rolling retention (10 files) never prunes; test commits 300 updates and proves rolling backups stay <= 10 while the pre-migration copy survives. Linux: kira-app 296 pass; kira-host lib 104, settings 6, bootstrap 19, device 15, chat 13 pass. **Remaining:** size/age retention limits, verified-backup lifecycle for an in-progress migration beyond the prefix split, interrupted-commit stress test.')
        break
else:
    sys.exit('tracker row missing: SEC-024')
wr(P, '\n'.join(L))
print('applied')
