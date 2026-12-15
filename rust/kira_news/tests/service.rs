use kira_news::collect::collect_sources;
use kira_news::fetch::Guard;
use kira_news::sources::Source;
use kira_news::store::NewItem;
use std::time::{Duration, Instant};
use std::io::{Read, Write};
use std::net::TcpListener;
use kira_news::service::{NewsService, PostGenerator};
use kira_news::store::NewsStore;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

struct Fake(Mutex<Vec<String>>);
impl PostGenerator for Fake {
    fn generate(&self, _c: &str, _s: &str, _u: &str, _cancellation: &AtomicBool) -> Result<String, String> {
        let mut q = self.0.lock().unwrap();
        if q.is_empty() {
            Err("model down".into())
        } else {
            Ok(q.remove(0))
        }
    }
}

fn seed(dir: &std::path::Path) {
    let s = NewsStore::open(dir).unwrap();
    let it = kira_news::store::NewItem {
        title: "Raw headline".into(),
        url: "https://a.example/1".into(),
        category: "gaming_news".into(),
        source_label: "IGN".into(),
        ..Default::default()
    };
    s.upsert_items("kira", &[it], "", 1_796_810_400.0).unwrap();
}

fn svc(dir: &std::path::Path, replies: Vec<&str>) -> Arc<NewsService> {
    // strict guard: every real feed fails closed in the sandbox, so only the seeded item is used
    NewsService::open(
        dir,
        Guard::offline(),
        Arc::new(Fake(Mutex::new(
            replies.into_iter().map(String::from).collect(),
        ))),
        Arc::new(|| 1_796_810_400.0),
    )
    .unwrap()
}

#[test]
fn a_good_model_reply_publishes_a_bound_post_and_marks_evidence_processed() {
    let d = tempfile::tempdir().unwrap();
    seed(d.path());
    let s = svc(
        d.path(),
        vec![
            r#"{"posts":[{"source_ids":[0],"title":"گزارش تازه درباره بازی","body":"این گزارش جزئیات تازه‌ای را درباره تغییرات مهم بازی ارائه می‌کند","confidence":"reported","sentiment":"neutral"}]}"#,
        ],
    );
    let r = s.refresh_character("kira");
    assert_eq!(r.posts, 1, "{:?}", r.errors);
    let posts = s.list_posts("kira", 10).unwrap();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].title, "گزارش تازه درباره بازی");
    assert_eq!(posts[0].url, "https://a.example/1");
    assert!(s.store().unprocessed("kira", 10).unwrap().is_empty());
}

#[test]
fn a_malformed_reply_gets_one_repair_retry_then_stays_retryable() {
    let d = tempfile::tempdir().unwrap();
    seed(d.path());
    let s = svc(d.path(), vec!["nonsense", "still nonsense"]);
    let r = s.refresh_character("kira");
    assert_eq!(r.posts, 0);
    assert!(r.errors.iter().any(|e| e.contains("Post generation")));
    assert!(
        s.list_posts("kira", 10).unwrap().is_empty(),
        "raw text is never published"
    );
    assert_eq!(
        s.store().unprocessed("kira", 10).unwrap().len(),
        1,
        "still retryable"
    );
    assert!(!s.store().status("kira").unwrap().2.is_empty());
}

#[test]
fn repair_retry_recovers_and_unknown_characters_are_refused() {
    let d = tempfile::tempdir().unwrap();
    seed(d.path());
    let s = svc(
        d.path(),
        vec![
            "oops",
            r#"{"posts":[{"source_ids":[0],"title":"گزارش تازه درباره بازی","body":"این گزارش جزئیات تازه‌ای را درباره تغییرات مهم بازی ارائه می‌کند","confidence":"reported","sentiment":"neutral"}]}"#,
        ],
    );
    assert_eq!(s.refresh_character("kira").posts, 1);
    assert!(!s.refresh_async("nobody"));
}

#[test]
fn due_lists_never_refreshed_and_stale_characters_only() {
    let dir = tempfile::tempdir().unwrap();
    let svc = svc(dir.path(), vec![]);
    assert_eq!(svc.due(1000.0, 60.0).unwrap().len(), 3);
    svc.store().record_refresh("kira", 0, "", 990.0).unwrap();
    let due = svc.due(1000.0, 60.0).unwrap();
    assert!(!due.contains(&"kira") && due.len() == 2, "{due:?}");
    assert!(svc.due(1100.0, 60.0).unwrap().contains(&"kira"));
}


fn seed_character(dir: &std::path::Path, character: &str, category: &str, url: &str) {
    let store = NewsStore::open(dir).unwrap();
    store.upsert_items(character, &[NewItem {
        title: format!("Raw evidence for {character}"),
        url: url.to_owned(),
        category: category.to_owned(),
        source_label: format!("{character} fixture"),
        ..Default::default()
    }], "", 1_796_810_400.0).unwrap();
}

const VALID_REPLY: &str = r#"{"posts":[{"source_ids":[0],"title":"گزارش تازه درباره موضوع","body":"این گزارش جزئیات تازه‌ای را درباره موضوع مورد بررسی ارائه می‌کند","confidence":"reported","sentiment":"neutral"}]}"#;

#[test]
fn concurrent_character_refreshes_are_isolated_and_survive_service_restart() {
    let dir = tempfile::tempdir().unwrap();
    seed_character(dir.path(), "kira", "gaming_news", "https://kira.example/story");
    seed_character(dir.path(), "ren", "economy_markets", "https://ren.example/story");
    seed_character(dir.path(), "mika", "nutrition", "https://mika.example/story");

    let service = svc(dir.path(), vec![VALID_REPLY, VALID_REPLY, VALID_REPLY]);
    for character in ["kira", "ren", "mika"] {
        assert!(service.refresh_async(character), "failed to schedule {character}");
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while ["kira", "ren", "mika"].iter().any(|c| service.is_refreshing(c))
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    for character in ["kira", "ren", "mika"] {
        assert!(!service.is_refreshing(character), "{character} worker did not finish");
        let posts = service.list_posts(character, 10).unwrap();
        assert_eq!(posts.len(), 1, "{character}: {:?}", service.last_report(character));
        assert_eq!(posts[0].url, format!("https://{character}.example/story"));
        assert!(service.store().unprocessed(character, 10).unwrap().is_empty());
    }
    drop(service);

    let restarted = svc(dir.path(), vec![]);
    for character in ["kira", "ren", "mika"] {
        let posts = restarted.list_posts(character, 10).unwrap();
        assert_eq!(posts.len(), 1, "published post lost after restart for {character}");
        assert_eq!(posts[0].url, format!("https://{character}.example/story"));
    }
}

#[test]
fn unavailable_model_never_publishes_raw_evidence_and_keeps_it_retryable_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path());
    let service = svc(dir.path(), vec![]);
    let report = service.refresh_character("kira");
    assert_eq!(report.posts, 0);
    assert!(report.errors.iter().any(|error| error.contains("model down")));
    assert!(service.list_posts("kira", 10).unwrap().is_empty());
    assert_eq!(service.store().unprocessed("kira", 10).unwrap().len(), 1);
    drop(service);

    let restarted = svc(dir.path(), vec![VALID_REPLY]);
    assert!(restarted.list_posts("kira", 10).unwrap().is_empty());
    assert_eq!(restarted.refresh_character("kira").posts, 1);
    assert_eq!(restarted.list_posts("kira", 10).unwrap().len(), 1);
}

#[test]
fn database_read_write_failure_is_reported_and_refresh_recovers_after_restore() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path());
    let service = svc(dir.path(), vec![VALID_REPLY]);
    let database = dir.path().join("news_feed").join("news.sqlite3");
    let backup = dir.path().join("news_feed").join("news.sqlite3.fault-fixture");
    std::fs::rename(&database, &backup).unwrap();
    std::fs::create_dir(&database).unwrap();

    let failed = service.refresh_character("kira");
    assert_eq!(failed.posts, 0);
    assert!(!failed.errors.is_empty(), "database failure must be observable");

    std::fs::remove_dir(&database).unwrap();
    std::fs::rename(&backup, &database).unwrap();
    let recovered = service.refresh_character("kira");
    assert_eq!(recovered.posts, 1, "{:?}", recovered.errors);
    assert_eq!(service.list_posts("kira", 10).unwrap().len(), 1);
}


fn serve_rss(link: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut request = [0u8; 2048];
            let _ = stream.read(&mut request);
            let body = format!(
                "<rss><channel><item><title>New game update arrives</title><link>{link}</link><description>This publisher reports a substantial update to the game.</description><pubDate>Wed, 09 Dec 2026 10:00:00 GMT</pubDate></item></channel></rss>"
            );
            let _ = stream.write_all(
                format!("HTTP/1.1 200 OK\r\nContent-Type: application/rss+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()
            );
        }
    });
    format!("http://{address}/feed")
}

#[test]
fn fetched_and_parsed_sources_flow_through_dedup_ranking_editorial_validation_and_aiwu_storage() {
    let dir = tempfile::tempdir().unwrap();
    let first_url: &'static str = Box::leak(serve_rss("https://publisher-a.example/story").into_boxed_str());
    let second_url: &'static str = Box::leak(serve_rss("https://publisher-b.example/story").into_boxed_str());
    let sources = [
        Source { character: "kira", category: "gaming_news", label: "Publisher A", url: first_url, health_filter: false, google: None },
        Source { character: "kira", category: "gaming_news", label: "Publisher B", url: second_url, health_filter: false, google: None },
    ];
    let (fetched, errors) = collect_sources(&sources, Guard::permissive_for_tests());
    assert!(errors.is_empty(), "fetch/parse errors: {errors:?}");
    assert_eq!(fetched.len(), 2);

    let store = NewsStore::open(dir.path()).unwrap();
    store.upsert_items("kira", &fetched, "", 1_796_810_400.0).unwrap();
    let pending = store.unprocessed("kira", 8).unwrap();
    assert_eq!(pending.len(), 1, "same story from two publishers is one editorial candidate");
    assert_eq!(pending[0].supporting_sources.len(), 2);
    assert!(pending[0].ranking.is_some(), "candidate is ranked before generation");

    let service = svc(dir.path(), vec![VALID_REPLY]);
    let report = service.refresh_character("kira");
    assert_eq!(report.posts, 1, "{:?}", report.errors);
    let posts = service.list_posts("kira", 10).unwrap();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].sources.len(), 2, "both publisher records survive editorial publication");
    assert_eq!(posts[0].corroboration_count, 2);
    assert_eq!(posts[0].update_state, "new");
    assert!(service.store().unprocessed("kira", 8).unwrap().is_empty());
    drop(service);

    let restarted = svc(dir.path(), vec![]);
    let restored = restarted.list_posts("kira", 10).unwrap();
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].sources.len(), 2);
    assert_eq!(restored[0].title, posts[0].title);
}


struct PanicOnce(AtomicBool);
impl PostGenerator for PanicOnce {
    fn generate(&self, _c: &str, _s: &str, _u: &str, _cancellation: &AtomicBool) -> Result<String, String> {
        if !self.0.swap(true, Ordering::AcqRel) {
            panic!("deterministic news worker panic fixture");
        }
        Ok(VALID_REPLY.to_owned())
    }
}

#[test]
fn panicked_background_worker_is_finalized_and_can_be_restarted() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path());
    let service = NewsService::open(
        dir.path(),
        Guard::offline(),
        Arc::new(PanicOnce(AtomicBool::new(false))),
        Arc::new(|| 1_796_810_400.0),
    ).unwrap();

    assert!(service.refresh_async("kira"));
    let deadline = Instant::now() + Duration::from_secs(5);
    while service.is_refreshing("kira") && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!service.is_refreshing("kira"), "panic left the worker marked active");
    assert!(service.last_report("kira").unwrap().errors.iter()
        .any(|error| error.contains("worker failed unexpectedly")));
    assert!(service.list_posts("kira", 10).unwrap().is_empty());

    assert!(service.refresh_async("kira"), "worker did not recover for a second refresh");
    let deadline = Instant::now() + Duration::from_secs(5);
    while service.is_refreshing("kira") && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!service.is_refreshing("kira"));
    assert_eq!(service.list_posts("kira", 10).unwrap().len(), 1);
}


struct SerializedGenerator {
    active: AtomicUsize,
    maximum: AtomicUsize,
}

impl PostGenerator for SerializedGenerator {
    fn generate(&self, _character: &str, _system: &str, _user: &str, _cancellation: &AtomicBool) -> Result<String, String> {
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.maximum.fetch_max(active, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(40));
        self.active.fetch_sub(1, Ordering::SeqCst);
        Ok(VALID_REPLY.to_owned())
    }
}

#[test]
fn concurrent_character_refreshes_never_increase_model_generation_concurrency() {
    let dir = tempfile::tempdir().unwrap();
    seed_character(dir.path(), "kira", "gaming_news", "https://kira.example/model-serial");
    seed_character(dir.path(), "ren", "economy_markets", "https://ren.example/model-serial");
    seed_character(dir.path(), "mika", "nutrition", "https://mika.example/model-serial");

    let generator = Arc::new(SerializedGenerator {
        active: AtomicUsize::new(0),
        maximum: AtomicUsize::new(0),
    });
    let service = NewsService::open(
        dir.path(),
        Guard::offline(),
        generator.clone(),
        Arc::new(|| 1_796_810_400.0),
    ).unwrap();

    for character in ["kira", "ren", "mika"] {
        assert!(service.refresh_async(character));
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while ["kira", "ren", "mika"].iter().any(|character| service.is_refreshing(character))
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    for character in ["kira", "ren", "mika"] {
        assert!(!service.is_refreshing(character), "{character} worker did not finish");
        let posts = service.list_posts(character, 10).unwrap();
        assert_eq!(
            posts.len(),
            1,
            "{character}: report={:?}, pending={:?}, generator_max={}",
            service.last_report(character),
            service.store().unprocessed(character, 10),
            generator.maximum.load(Ordering::SeqCst)
        );
    }
    assert_eq!(
        generator.maximum.load(Ordering::SeqCst),
        1,
        "news generation must remain globally serialized under concurrent character refreshes"
    );
}
