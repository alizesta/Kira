use kira_host::news::list_posts;
use rusqlite::Connection;

#[test]
fn lists_only_live_posts_for_the_character() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("news.sqlite3");
    let db = Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE news_items (id INTEGER PRIMARY KEY, character_id TEXT, category TEXT, title TEXT,
         summary TEXT, source TEXT, url TEXT, image_url TEXT DEFAULT '', url_key TEXT, published_at TEXT DEFAULT '',
         first_seen_at REAL, expires_at REAL, region TEXT DEFAULT '', is_post INTEGER DEFAULT 0, processed INTEGER DEFAULT 0);
         INSERT INTO news_items (character_id,category,title,summary,source,url,url_key,first_seen_at,expires_at,is_post) VALUES
         ('kira','gaming_industry','live','s','src','https://a','a',10,1000,1),
         ('kira','gaming_industry','raw','s','src','https://b','b',11,1000,0),
         ('kira','gaming_industry','old','s','src','https://c','c',12,50,1),
         ('ren','crypto','other','s','src','https://d','d',13,1000,1);",
    )
    .unwrap();
    let posts = list_posts(&path, "kira", 20, 100.0).unwrap();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0]["title"], "live");
    assert!(list_posts(&path, "nobody", 20, 100.0).unwrap().is_empty());
    assert!(list_posts(&dir.path().join("none.db"), "kira", 20, 100.0)
        .unwrap()
        .is_empty());
}
