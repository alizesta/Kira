import re, pathlib
def sub(path, old, new, count=1, regex=False):
    p = pathlib.Path(path); s = p.read_text(encoding="utf-8")
    s, n = re.subn(old if regex else re.escape(old), lambda m: new, s, flags=re.S)
    assert n == count, (path, old[:60], n)
    p.write_text(s, encoding="utf-8")

# one shared vault-read mapping instead of two copies
sub("rust/kira_host/src/provider_test.rs", "\nfn read_secret<A>(", "\npub(crate) fn read_secret<A>(")
sub("rust/kira_host/src/bootstrap.rs",
    r"Arc::new\(move \|id\| \{\s+use kira_app::credentials::SecretBufferError;.*?Ok\(Ok\(Ok\(lease\)\)\) => Ok\(lease\),\s+\}\s+\}\);",
    'Arc::new(move |id| {\n            crate::provider_test::read_secret(&secret_settings, &format!("providers.{id}.api_key"))\n        });',
    regex=True)

# exact-capacity Bearer buffer: no reallocation that could leave an unzeroed copy
BUILD = '{ let mut v = Zeroizing::new(String::with_capacity(7 + key.len())); v.push_str("Bearer "); v.push_str(key); v }'
sub("rust/kira_providers/src/openai.rs", 'Some(Zeroizing::new(format!("Bearer {key}")))', "Some(" + BUILD + ")")
sub("rust/kira_host/src/provider_test.rs", '.then(|| Zeroizing::new(format!("Bearer {key}")));', ".then(|| " + BUILD + ");")

p = pathlib.Path("PROJECT_TRACKER.md")
p.write_text(p.read_text(encoding="utf-8").rstrip() + "\n\n### 2026-12-16 — SEC-022 audit pass\n- Bootstrap and connection test share one vault-read mapping; Bearer buffers are allocated at exact size inside Zeroizing. No production env-var key fallback found. Linux CI tests of kira-core, kira-providers, kira-app and selected kira-host targets passed before this commit. Windows verification is a separate CI job; SEC-022 stays [~] until it passes.\n", encoding="utf-8")
