use kira_app::skills::{SharedSkillService, SkillError, SkillManifest, SkillSettings, MAX_FILES, MAX_FILE_BYTES};
use kira_app::skills_service::*;
use kira_app::{RuntimeBuilder, Service};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

const DYN: &str = "95dbc979d4400084d1bba35008aa925a528703d8ec3060c66cd1430aef3c7dfbbf59f4bae6fefe69f9fef2e1cda7e5f5f3edd7d7e5ededf7f2f1e5cbb71fcbede7d3f372fffff2e7577fff2c8fb777cbfa7087d3a1d3a5d31b9ddee9f4a0d3079d3ee9f445a7a7d5c19856339633d633163456349634d634163556b556b5f81eb5aab5aab5aab5aab5aab5aab5aab5aa9b55ddacea861fbd5675b3aa9b55ddacea665537abba59d5ddaaee5675b7aa3b7ea35ad5ddaaee5675b7aabb55ddadeab0aac3aa0eab3aaceac01f4a567558d5615587551d56f5b0aa87553dacea61550fab7ae0ef5fab7a58d5c3aa1e56f5b4aaa7553dadea69554fab7a5ad5131f6bacea69554fab7a59d5cbaa5e56f5b2aa9755bdacea65552f7c5ab5aa97559d56755ad56955a7559d56755ad56955a7559d8810aa10c8102b3ac48a10b1a244ac48112b5ac48a18b1a246acc8112bf66566c2be0a4d2a4d4a4d6a4d8a4daa4dca4de84d41704ad511b12f9a53109d82ea1464a7a03b05e129284f417a0ada53368562ec8bfc14f4a7204005052a485041830a225450a1820c955d6f02b02f4a5490a2821615c4a8a04605392ae85141900a8a54865ef5605f44a9a04a05592ae85241980aca5490a6823615c4a91c7a97877dd1a782401514aa2051058d2a885441a50a3255d0a972ea652df645aa0a5a5510ab825a15e4aaa05705c12a285641b2caa5b7f1d817d52ac85641b70ac25550ae827415b4ab205e05f52a53e716bab7c0c105fa55d1af8a7e55f4aba25f15fdaae85745bf2afa55a3831aec8b7e55f4aba25f15fdaae85745bf2afa55752fa583295e4c615fdd4ce9684a57533a9bd2dd940ea7d0af8a7e55f4ab6e3a89c3bee85745bf2afa55d1af8a7e55f4aba25f15fdaae857dd75f3887dd1af8a7e55f4aba25f15fdaae85745bf2afa55d1af3a74d48a7dd1af8a7e55f4aba25f15fdaae85745bf2afa55d1af7ae86a19fba25f15fdaae85745bf2afa55d1af8a7e55f4aba25ff5d4593af645bf2afa55d1af8a7e55f4aba25f15fdaae85745bfeaa5ff3bc0bee85745bf2afa55d1af8a7e55f4aba25f15fdaae8579dfac792f9f00f";
const ZIP_FIXTURE: &str = "504b0304140000000800ba348a5d9990f7b6440000005500000011000000706b672f6d616e69666573742e6a736f6eab56ca4c51b25250aaca2cd02dcececcc951d25150ca4bcc4d05094665162804c304cb528b8a33f3f340e2467a06209194d4e2e4a2cc8212a8685a517eae02d01ca55a00504b0304140000000800ba348a5d68324d3210030000d23700000c000000706b672f534b494c4c2e6d6495dbc979d4400084d1bba35008aa925a528703d8ec3060c66cd1430aef3c7dfbbf59f4bae6fefe69f9fef2e1cda7e5f5f3edd7d7e5ededf7f2f1e5cbb71fcbede7d3f372fffff2e7577fff2c8fb777cbfa7087d3a1d3a5d31b9ddee9f4a0d3079d3ee9f445a7a7d5c19856339633d633163456349634d634163556b556b5f81eb5aab5aab5aab5aab5aab5aab5aab5aa9b55ddacea861fbd5675b3aa9b55ddacea665537abba59d5ddaaee5675b7aa3b7ea35ad5ddaaee5675b7aabb55ddadeab0aac3aa0eab3aaceac01f4a567558d5615587551d56f5b0aa87553dacea61550fab7ae0ef5fab7a58d5c3aa1e56f5b4aaa7553dadea69554fab7a5ad5131f6bacea69554fab7a59d5cbaa5e56f5b2aa9755bdacea65552f7c5ab5aa97559d56755ad56955a7559d56755ad56955a7559d8810aa10c8102b3ac48a10b1a244ac48112b5ac48a18b1a246acc8112bf66566c2be0a4d2a4d4a4d6a4d8a4daa4dca4de84d41704ad511b12f9a53109d82ea1464a7a03b05e129284f417a0ada53368562ec8bfc14f4a7204005052a485041830a225450a1820c955d6f02b02f4a5490a2821615c4a8a04605392ae85141900a8a54865ef5605f44a9a04a05592ae85241980aca5490a6823615c4a91c7a97877dd1a782401514aa2051058d2a885441a50a3255d0a972ea652df645aa0a5a5510ab825a15e4aaa05705c12a285641b2caa5b7f1d817d52ac85641b70ac25550ae827415b4ab205e05f52a53e716bab7c0c105fa55d1af8a7e55f4aba25f15fdaae85745bf2afa55a3831aec8b7e55f4aba25f15fdaae85745bf2afa55752fa583295e4c615fdd4ce9684a57533a9bd2dd940ea7d0af8a7e55f4ab6e3a89c3bee85745bf2afa55d1af8a7e55f4aba25f15fdaae857dd75f3887dd1af8a7e55f4aba25f15fdaae85745bf2afa55d1af3a74d48a7dd1af8a7e55f4aba25f15fdaae85745bf2afa55d1af7ae86a19fba25f15fdaae85745bf2afa55d1af8a7e55f4aba25ff5d4593af645bf2afa55d1af8a7e55f4aba25f15fdaae85745bfeaa5ff3bc0bee85745bf2afa55d1af8a7e55f4aba25f15fdaae8579dfac792f9f00f504b0304140000000800ba348a5de3513d8d0a0000001700000014000000706b672f6e6f7465732f726561646d652e747874cb48cdc9c957c8402701504b01021403140000000800ba348a5d9990f7b64400000055000000110000000000000000000000800100000000706b672f6d616e69666573742e6a736f6e504b01021403140000000800ba348a5d68324d3210030000d23700000c0000000000000000000000800173000000706b672f534b494c4c2e6d64504b01021403140000000800ba348a5de3513d8d0a000000170000001400000000000000000000008001ad030000706b672f6e6f7465732f726561646d652e747874504b05060000000003000300bb000000e90300000000";

static N: AtomicU64 = AtomicU64::new(0);

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn dyn_text() -> Vec<u8> {
    (0..300).map(|i| format!("the quick brown fox jumps over the lazy dog {i}\n")).collect::<String>().into_bytes()
}

struct Tmp(PathBuf);
impl Tmp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("kira-skillsvc-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// ------------------------------------------------------------ a tiny ZIP writer for crafting archives

#[derive(Clone)]
struct Ent {
    name: String,
    data: Vec<u8>,
    method: u16,
    flags: u16,
    attrs: u32,
    crc: Option<u32>,
    declared: Option<u32>,
    local_name: Option<String>,
    comp: Option<Vec<u8>>,
}

fn ent(name: &str, data: &[u8]) -> Ent {
    Ent { name: name.into(), data: data.to_vec(), method: 0, flags: 0, attrs: 0, crc: None, declared: None, local_name: None, comp: None }
}

fn zip(entries: &[Ent]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for e in entries {
        let body = e.comp.clone().unwrap_or_else(|| e.data.clone());
        let off = out.len() as u32;
        let crc = e.crc.unwrap_or_else(|| crc32(&e.data));
        let size = e.declared.unwrap_or(e.data.len() as u32);
        let lname = e.local_name.clone().unwrap_or_else(|| e.name.clone());
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&[20, 0]);
        out.extend_from_slice(&e.flags.to_le_bytes());
        out.extend_from_slice(&e.method.to_le_bytes());
        out.extend_from_slice(&[0, 0, 0x21, 0]);
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(lname.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(lname.as_bytes());
        out.extend_from_slice(&body);
        cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        cd.extend_from_slice(&[20, 3, 20, 0]);
        cd.extend_from_slice(&e.flags.to_le_bytes());
        cd.extend_from_slice(&e.method.to_le_bytes());
        cd.extend_from_slice(&[0, 0, 0x21, 0]);
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&(body.len() as u32).to_le_bytes());
        cd.extend_from_slice(&size.to_le_bytes());
        cd.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0]);
        cd.extend_from_slice(&e.attrs.to_le_bytes());
        cd.extend_from_slice(&off.to_le_bytes());
        cd.extend_from_slice(e.name.as_bytes());
    }
    let cd_off = out.len() as u32;
    out.extend_from_slice(&cd);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(cd.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn manifest(id: &str) -> Vec<u8> {
    format!(r#"{{"id":"{id}","name":"N {id}","version":"1.0"}}"#).into_bytes()
}

fn good(id: &str) -> Vec<Ent> {
    vec![ent("manifest.json", &manifest(id)), ent("SKILL.md", b"Do the thing.")]
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

/// Install a crafted archive (always carrying a valid Skill, so only the archive itself can be at fault)
/// into a fresh library. Returns the result and whether the library ended up empty.
fn install_zip(extra: &[Ent]) -> (Result<SkillManifest, SkillError>, usize) {
    let mut entries = good("probe-skill");
    entries.extend_from_slice(extra);
    install_bytes(&zip(&entries))
}

fn install_bytes(bytes: &[u8]) -> (Result<SkillManifest, SkillError>, usize) {
    let t = Tmp::new();
    let z = t.path("a.zip");
    fs::write(&z, bytes).unwrap();
    let svc = SharedSkillService::new(t.path("library")).unwrap();
    let r = svc.install(&z);
    let installed = svc.list_installed().len();
    (r, installed)
}

fn refused(extra: &[Ent]) -> bool {
    let (r, installed) = install_zip(extra);
    matches!(r, Err(SkillError::Invalid(_))) && installed == 0
}

fn refused_bytes(bytes: &[u8]) -> bool {
    let (r, installed) = install_bytes(bytes);
    matches!(r, Err(SkillError::Invalid(_))) && installed == 0
}

// ------------------------------------------------------------ ZIP installs (adversarial)

#[test]
fn a_real_deflate_zip_installs() {
    let (r, installed) = install_bytes(&unhex(ZIP_FIXTURE));
    assert_eq!(r.unwrap().skill_id, "zip-skill");
    assert_eq!(installed, 1);
}

#[test]
fn a_stored_zip_with_directories_installs() {
    let mut e = good("plain");
    e.push(ent("docs/", b""));
    e.push(ent("docs/readme.txt", b"hi"));
    let (r, installed) = install_bytes(&zip(&e));
    assert_eq!(r.unwrap().skill_id, "plain");
    assert_eq!(installed, 1);
}

#[test]
fn unsafe_names_are_refused() {
    for name in ["../evil.txt", "a/../../evil.txt", "/abs.txt", "C:/x.txt", "a\\b.txt", "..\\x", "a/b:stream", "con", "aux.txt", "dir/NUL.md", "trailing.", "trailing ", "ok/./file.txt"] {
        assert!(refused(&[ent(name, b"x")]), "{name:?}");
    }
    assert!(refused(&[ent("a/..", b"x")]));
}

#[test]
fn duplicate_symlink_encrypted_and_unsupported_entries_are_refused() {
    // byte-identical duplicate names are collapsed by the zip reader itself (one file is written, never two);
    // names that differ only by case would collide on Windows/macOS and are refused
    assert!(refused(&[ent("A.txt", b"1"), ent("a.TXT", b"2")]));
    let mut link = ent("link", b"/etc/passwd");
    link.attrs = 0o120777 << 16;
    assert!(refused(&[link]));
    let mut enc = ent("secret.txt", b"x");
    enc.flags = 1;
    assert!(refused(&[enc]));
    let mut m9 = ent("x.txt", b"x");
    m9.method = 9;
    assert!(refused(&[m9]));
    let mut bz = ent("x.txt", b"x");
    bz.method = 12;
    assert!(refused(&[bz]));
}

#[test]
fn headers_that_lie_are_caught_by_the_real_output() {
    let mut bad_crc = ent("a.txt", b"hello");
    bad_crc.crc = Some(1);
    assert!(refused(&[bad_crc]));
    let mut mismatch = ent("a.txt", b"hello");
    mismatch.declared = Some(4); // stored size and declared size disagree
    assert!(refused(&[mismatch]));
    // a deflate entry whose stream expands beyond its declared size
    let mut bomb = ent("a.txt", &dyn_text());
    bomb.method = 8;
    bomb.comp = Some(unhex(DYN));
    bomb.declared = Some(100);
    assert!(refused(&[bomb]));
    // the honest version of the same entry installs
    let mut honest = ent("a.txt", &dyn_text());
    honest.method = 8;
    honest.comp = Some(unhex(DYN));
    assert!(install_zip(&[honest]).0.is_ok());
}

#[test]
fn archives_beyond_the_limits_or_malformed_are_refused() {
    let many: Vec<Ent> = (0..=MAX_FILES).map(|i| ent(&format!("f{i}.txt"), b"x")).collect();
    assert!(refused(&many));
    assert!(refused(&[ent("big.bin", &vec![0u8; MAX_FILE_BYTES as usize + 1])]));
    let total: Vec<Ent> = (0..5).map(|i| ent(&format!("p{i}.bin"), &vec![1u8; MAX_FILE_BYTES as usize])).collect();
    assert!(refused(&total));
    let many_dirs: Vec<Ent> = (0..300).map(|i| ent(&format!("d{i}/"), b"")).collect();
    assert!(refused(&many_dirs));
    assert!(refused_bytes(b""));
    assert!(refused_bytes(b"PK\x05\x06"));
    assert!(refused_bytes(&[0u8; 100]));
    let valid = zip(&good("x"));
    for cut in [1usize, 10, valid.len() / 2, valid.len() - 1] {
        assert!(refused_bytes(&valid[..valid.len() - cut]), "cut {cut}");
    }
    let mut zip64 = valid.clone();
    let n = zip64.len();
    zip64[n - 12..n - 8].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes()); // central directory size = ZIP64 marker
    assert!(refused_bytes(&zip64));
}

// ------------------------------------------------------------ the service

fn running(t: &Tmp) -> (SkillsRuntimeService, SkillsHandle) {
    let store = FileSkillSettingsStore::new(t.path("state").join(ENABLEMENT_FILE)).with_legacy_settings(t.path("settings.json"));
    let svc = SkillsRuntimeService::new(t.path("library"), store);
    let h = svc.handle();
    (svc, h)
}

fn start(svc: &mut SkillsRuntimeService) {
    svc.recover().unwrap();
    svc.start().unwrap();
}

fn write_zip(t: &Tmp, name: &str, entries: &[Ent]) -> PathBuf {
    let p = t.path(name);
    fs::write(&p, zip(entries)).unwrap();
    p
}

fn leftover_temp_dirs() -> usize {
    let prefix = format!("kira-skill-zip-{}-", std::process::id());
    fs::read_dir(std::env::temp_dir()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(&prefix)).count()
}

#[test]
fn the_handle_is_closed_until_the_runtime_is_running() {
    let t = Tmp::new();
    let (mut svc, h) = running(&t);
    assert!(h.list_installed().is_err());
    assert!(h.prompt_for("kira").is_err());
    start(&mut svc);
    assert!(h.list_installed().unwrap().is_empty());
    svc.stop();
    assert!(h.set_enabled("alpha", true, None).is_err());
}

#[test]
fn zip_and_directory_installs_work_through_the_handle() {
    let t = Tmp::new();
    let (mut svc, h) = running(&t);
    start(&mut svc);
    let zip_path = t.path("fixture.zip");
    fs::write(&zip_path, unhex(ZIP_FIXTURE)).unwrap();
    let m = h.install(&zip_path).unwrap();
    assert_eq!((m.skill_id.as_str(), m.version.as_str()), ("zip-skill", "2.0"));
    let dir = t.path("srcdir");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("manifest.json"), manifest("dir-skill")).unwrap();
    fs::write(dir.join("SKILL.md"), "text").unwrap();
    assert_eq!(h.install(&dir).unwrap().skill_id, "dir-skill");
    assert_eq!(h.list_installed().unwrap().len(), 2);
    assert_eq!(leftover_temp_dirs(), 0);
    // a failing archive leaves nothing behind
    let bad = write_zip(&t, "bad.zip", &[ent("../x", b"1")]);
    assert!(h.install(&bad).is_err());
    assert!(h.install(&t.path("missing.zip")).is_err());
    assert_eq!(h.list_installed().unwrap().len(), 2);
    assert_eq!(leftover_temp_dirs(), 0);
}

#[test]
fn enablement_survives_a_restart_and_uninstall_clears_it() {
    let t = Tmp::new();
    let (mut svc, h) = running(&t);
    start(&mut svc);
    h.install(&write_zip(&t, "a.zip", &good("alpha"))).unwrap();
    h.install(&write_zip(&t, "b.zip", &good("beta"))).unwrap();
    h.set_enabled("alpha", true, None).unwrap();
    h.set_enabled("beta", true, Some("ren")).unwrap();
    h.set_enabled("alpha", false, Some("mika")).unwrap();
    assert_eq!(h.enabled_for("ren").unwrap(), vec!["alpha", "beta"]);
    assert!(h.prompt_for("ren").unwrap().contains("[N alpha | alpha | v1.0]"));
    assert_eq!(h.prompt_for("mika").unwrap(), "");
    svc.stop();

    let (mut again, h2) = running(&t);
    start(&mut again);
    assert_eq!(h2.enabled_for("kira").unwrap(), vec!["alpha"]);
    assert_eq!(h2.enabled_for("ren").unwrap(), vec!["alpha", "beta"]);
    assert!(h2.uninstall("alpha").unwrap());
    assert!(!h2.uninstall("alpha").unwrap());
    again.stop();

    let (mut third, h3) = running(&t);
    start(&mut third);
    assert_eq!(h3.settings().unwrap(), {
        let mut s = SkillSettings::default();
        s.enabled_by_character.insert("ren".into(), vec!["beta".into()]);
        s.enabled_by_character.insert("mika".into(), vec![]);
        s.disabled_by_character.insert("mika".into(), vec![]);
        s.disabled_by_character.insert("ren".into(), vec![]);
        s
    });
}

#[test]
fn a_failed_save_leaves_the_previous_state() {
    let t = Tmp::new();
    let (mut svc, h) = running(&t);
    start(&mut svc);
    h.install(&write_zip(&t, "a.zip", &good("alpha"))).unwrap();
    h.set_enabled("alpha", true, None).unwrap();
    let state_file = t.path("state").join(ENABLEMENT_FILE);
    fs::remove_file(&state_file).unwrap();
    fs::create_dir(&state_file).unwrap(); // the file can no longer be replaced
    assert!(h.set_enabled("alpha", false, None).is_err());
    assert_eq!(h.enabled_for("kira").unwrap(), vec!["alpha"]); // memory did not run ahead of the disk
}

#[test]
fn legacy_settings_are_imported_once() {
    let t = Tmp::new();
    fs::write(
        t.path("settings.json"),
        r#"{"other": 1, "shared_skills": {"enabled": ["alpha"], "enabled_by_character": {"Ren": ["beta"]}, "disabled_by_character": {}}}"#,
    )
    .unwrap();
    let (mut svc, h) = running(&t);
    start(&mut svc);
    assert_eq!(h.settings().unwrap().enabled, vec!["alpha"]);
    assert_eq!(h.settings().unwrap().enabled_by_character["ren"], vec!["beta"]);
    svc.stop();
    assert!(t.path("state").join(ENABLEMENT_FILE).exists());
    fs::write(t.path("settings.json"), r#"{"shared_skills": {"enabled": ["changed"]}}"#).unwrap();
    let (mut again, h2) = running(&t);
    start(&mut again);
    assert_eq!(h2.settings().unwrap().enabled, vec!["alpha"]); // the legacy file is never read again
}

#[test]
fn a_corrupt_state_file_is_preserved_and_does_not_block_startup() {
    let t = Tmp::new();
    fs::create_dir_all(t.path("state")).unwrap();
    fs::write(t.path("state").join(ENABLEMENT_FILE), "{broken").unwrap();
    let (mut svc, h) = running(&t);
    start(&mut svc);
    assert_eq!(h.settings().unwrap(), SkillSettings::default());
    assert!(t.path("state").join(format!("{ENABLEMENT_FILE}.corrupt-0")).exists());
    // a newer, unknown file version is not trusted either
    svc.stop();
    fs::write(t.path("state").join(ENABLEMENT_FILE), r#"{"version": 99, "shared_skills": {"enabled": ["x"]}}"#).unwrap();
    let (mut again, h2) = running(&t);
    start(&mut again);
    assert!(h2.settings().unwrap().enabled.is_empty());
}

#[test]
fn crash_leftovers_are_removed_at_recovery() {
    let t = Tmp::new();
    let stale = t.path("library").join(".skill-install-999-1").join("payload");
    fs::create_dir_all(&stale).unwrap();
    fs::write(stale.join("manifest.json"), "{}").unwrap();
    let (mut svc, h) = running(&t);
    start(&mut svc);
    assert!(!t.path("library").join(".skill-install-999-1").exists());
    assert!(h.list_installed().unwrap().is_empty());
}

#[test]
fn the_service_registers_with_the_runtime() {
    let t = Tmp::new();
    let (svc, h) = running(&t);
    let mut rt = RuntimeBuilder::new().register(svc).build().unwrap();
    assert_eq!(rt.start_order(), ["skills"]);
    rt.start().unwrap();
    assert!(h.list_installed().is_ok());
    rt.shutdown();
    assert!(h.list_installed().is_err());
}
