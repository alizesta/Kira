use kira_news::store::*;

fn item(url: &str, title: &str) -> NewItem {
    NewItem {
        title: title.into(),
        url: url.into(),
        category: "gaming_news".into(),
        ..Default::default()
    }
}

#[test]
fn canonical_urls_drop_tracking_and_default_ports() {
    let (u, h) = canonical_url("HTTPS://Example.com:443/a/b/?utm_source=x&id=7&fbclid=z#frag");
    assert_eq!(u, "https://example.com/a/b?id=7");
    assert_eq!(h, "example.com");
    assert_eq!(canonical_url("ftp://a.example").0, "");
    assert_eq!(canonical_url("https://user:pw@a.example/").0, "");
}

#[test]
fn published_dates_parse_in_both_formats() {
    let iso = published_epoch("2026-12-09T10:00:00Z").unwrap();
    let rfc = published_epoch("Wed, 09 Dec 2026 10:00:00 GMT").unwrap();
    let off = published_epoch("Wed, 09 Dec 2026 13:30:00 +0330").unwrap();
    assert_eq!(iso, rfc);
    assert_eq!(iso, off);
    assert_eq!(iso, 1_796_810_400.0);
    assert!(published_epoch("garbage").is_none());
}

#[test]
fn upsert_dedupes_expires_and_caps_per_character() {
    let dir = tempfile::tempdir().unwrap();
    let s = NewsStore::open(dir.path()).unwrap();
    let now = 1_796_810_400.0;
    let mut stale = item("https://a.example/old", "old");
    stale.published_at = "2026-11-01T00:00:00Z".into();
    let n = s
        .upsert_items(
            "kira",
            &[
                item("https://a.example/1?utm_x=1", "one"),
                item("https://a.example/1", "one again"),
                stale,
            ],
            "",
            now,
        )
        .unwrap();
    assert_eq!(
        n, 2,
        "the stale item is skipped, duplicates collapse in the DB"
    );
    assert_eq!(s.unprocessed("kira", 10).unwrap().len(), 1);
    assert_eq!(s.unprocessed("kira", 10).unwrap()[0].title, "one again");
    s.mark_processed("kira", &["https://a.example/1".into()])
        .unwrap();
    assert!(s.unprocessed("kira", 10).unwrap().is_empty());
    assert_eq!(
        s.upsert_items("nobody", &[item("https://a.example/9", "x")], "", now)
            .unwrap(),
        0
    );
    // items vanish after seven days
    assert_eq!(s.purge_expired(now + RETENTION_SECONDS + 1.0).unwrap(), 1);
}

#[test]
fn a_post_is_not_overwritten_by_a_raw_item() {
    let dir = tempfile::tempdir().unwrap();
    let s = NewsStore::open(dir.path()).unwrap();
    let now = 1_796_810_400.0;
    let mut post = item("https://a.example/p", "Persian post");
    post.is_post = true;
    s.upsert_items("kira", &[post], "", now).unwrap();
    s.upsert_items(
        "kira",
        &[item("https://a.example/p", "raw headline")],
        "",
        now,
    )
    .unwrap();
    let posts = kira_news_posts(dir.path());
    assert_eq!(posts, vec!["Persian post".to_owned()]);
}

fn kira_news_posts(dir: &std::path::Path) -> Vec<String> {
    let db = rusqlite::Connection::open(dir.join("news_feed/news.sqlite3")).unwrap();
    let mut st = db
        .prepare("SELECT title FROM news_items WHERE is_post=1")
        .unwrap();
    st.query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn per_character_cap_keeps_the_newest() {
    let dir = tempfile::tempdir().unwrap();
    let s = NewsStore::open(dir.path()).unwrap();
    let items: Vec<NewItem> = (0..200)
        .map(|i| item(&format!("https://a.example/{i}"), &format!("t{i}")))
        .collect();
    s.upsert_items("ren", &items, "", 1_796_810_400.0).unwrap();
    assert_eq!(s.unprocessed("ren", 50).unwrap().len(), 50);
    let db = rusqlite::Connection::open(dir.path().join("news_feed/news.sqlite3")).unwrap();
    let n: i64 = db
        .query_row("SELECT COUNT(*) FROM news_items", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, MAX_ITEMS_PER_CHARACTER);
    s.record_refresh("ren", 5, "boom", 10.0).unwrap();
    assert_eq!(s.status("ren").unwrap(), (10.0, 5, "boom".to_owned()));
}


#[test]
fn list_posts_returns_persisted_editorial_metadata_and_all_source_provenance() {
    let dir = tempfile::tempdir().unwrap();
    let store = NewsStore::open(dir.path()).unwrap();
    let now = 1_800_000_000.0;
    let sources = vec![
        SourceEvidence {
            url: "https://publisher-a.example/story".into(),
            source_label: "Publisher A".into(),
            publisher_key: "publisher:a".into(),
            published_at: "2027-01-15T10:00:00Z".into(),
        },
        SourceEvidence {
            url: "https://publisher-b.example/story".into(),
            source_label: "Publisher B".into(),
            publisher_key: "publisher:b".into(),
            published_at: "2027-01-15T10:01:00Z".into(),
        },
    ];
    let mut post = item("https://publisher-a.example/story", "خبر مهم درباره بازی");
    post.summary = "این خبر جزئیات تازه‌ای را درباره موضوع بازی گزارش می‌کند.\nسطح اطمینان: تأییدشده\nحس خبر: مثبت".into();
    post.source_label = "Publisher A، Publisher B".into();
    post.is_post = true;
    post.confidence = "confirmed".into();
    post.importance = "high".into();
    post.sentiment = "positive".into();
    post.update_state = "new".into();
    post.corroboration_count = 2;
    post.supporting_sources = sources;
    store.upsert_items("kira", &[post], "", now).unwrap();

    let posts = store.list_posts("kira", 10, now).unwrap();
    assert_eq!(posts.len(), 1);
    let post = &posts[0];
    assert_eq!(post.confidence, "confirmed");
    assert_eq!(post.importance, "high");
    assert_eq!(post.sentiment, "positive");
    assert_eq!(post.update_state, "new");
    assert_eq!(post.corroboration_count, 2);
    assert_eq!(post.sources.len(), 2);
    assert_eq!(post.sources[1].publisher_key, "publisher:b");
    assert_eq!(post.updated_at, 0.0, "initial publication is not an update");
    assert!(!post.story_key.is_empty());
}

#[test]
fn legacy_posts_receive_empty_metadata_and_character_scoped_provenance() {
    let dir = tempfile::tempdir().unwrap();
    let store = NewsStore::open(dir.path()).unwrap();
    let now = 1_800_000_000.0;
    let mut legacy = item("https://legacy.example/story", "خبر قدیمی");
    legacy.is_post = true;
    store.upsert_items("ren", &[legacy], "", now).unwrap();

    let ren = store.list_posts("ren", 10, now).unwrap();
    assert_eq!(ren.len(), 1);
    assert_eq!(ren[0].confidence, "");
    assert_eq!(ren[0].importance, "");
    assert_eq!(ren[0].sentiment, "");
    assert_eq!(ren[0].update_state, "new");
    assert_eq!(ren[0].sources.len(), 1);
    assert!(store.list_posts("kira", 10, now).unwrap().is_empty());
}


#[test]
fn v4_database_is_backed_up_before_additive_aiwu_metadata_migration() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("news_feed/news.sqlite3");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE news_items (
            id INTEGER PRIMARY KEY, character_id TEXT NOT NULL, category TEXT NOT NULL,
            title TEXT NOT NULL, summary TEXT NOT NULL, source TEXT NOT NULL, url TEXT NOT NULL,
            image_url TEXT NOT NULL DEFAULT '', url_key TEXT NOT NULL,
            published_at TEXT NOT NULL DEFAULT '', first_seen_at REAL NOT NULL,
            expires_at REAL NOT NULL, region TEXT NOT NULL DEFAULT '',
            is_post INTEGER NOT NULL DEFAULT 0, processed INTEGER NOT NULL DEFAULT 0,
            story_key TEXT NOT NULL DEFAULT '');
         INSERT INTO news_items(character_id,category,title,summary,source,url,image_url,url_key,
            published_at,first_seen_at,expires_at,region,is_post,processed,story_key)
         VALUES('ren','economy_markets','خبر قدیمی','خلاصه قدیمی','Publisher',
            'https://legacy.example/story','','https://legacy.example/story','',100,9999999999,'',1,1,'');
         PRAGMA user_version=4;"
    ).unwrap();
    drop(db);

    let store = NewsStore::open(dir.path()).unwrap();
    let backup = path.with_extension("sqlite3.pre-opt058.bak");
    assert!(backup.is_file(), "v4 database backup must exist before metadata migration");
    let db = rusqlite::Connection::open(&path).unwrap();
    let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0)).unwrap();
    assert_eq!(version, 5);
    for column in ["confidence", "importance", "sentiment", "update_state", "corroboration_count", "updated_at"] {
        let exists: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('news_items') WHERE name=?1)",
            [column], |row| row.get(0)
        ).unwrap();
        assert!(exists, "missing migrated column {column}");
    }
    let posts = store.list_posts("ren", 10, 200.0).unwrap();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].title, "خبر قدیمی");
    assert_eq!(posts[0].confidence, "");
    assert_eq!(posts[0].importance, "");
    assert_eq!(posts[0].sources.len(), 1);

    // The pre-migration snapshot must be a complete, independently readable v4 database.
    let backup_db = rusqlite::Connection::open(&backup).unwrap();
    let backup_version: i64 = backup_db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(backup_version, 4);
    let backup_title: String = backup_db
        .query_row(
            "SELECT title FROM news_items WHERE character_id='ren'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(backup_title, "خبر قدیمی");
    drop(backup_db);
    drop(db);
    drop(store);

    // Exercise the documented recovery path: restore the snapshot and migrate again.
    std::fs::copy(&backup, &path).unwrap();
    let restored = NewsStore::open(dir.path()).unwrap();
    let restored_posts = restored.list_posts("ren", 10, 200.0).unwrap();
    assert_eq!(restored_posts.len(), 1);
    assert_eq!(restored_posts[0].title, "خبر قدیمی");
    assert_eq!(restored_posts[0].sources.len(), 1);
}
