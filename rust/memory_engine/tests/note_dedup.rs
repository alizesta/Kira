use kira_memory_engine::{CharacterId, MemoryStore};

#[test]
fn repeating_a_note_keeps_one_row() {
    let dir = std::env::temp_dir().join(format!("aone-note-dedup-{}", std::process::id()));
    let id = CharacterId::new("kira").unwrap();
    let store = MemoryStore::open(&dir, &id).unwrap();
    let first = store.add_note(&id, "likes green tea", None, 10).unwrap();
    let again = store.add_note(&id, "likes  green tea", None, 20).unwrap();
    assert_eq!(first.id, again.id);
    assert_eq!(store.list_facts(&id, false, 10).unwrap().len(), 1);
    drop(store);
    let _ = std::fs::remove_dir_all(dir);
}
