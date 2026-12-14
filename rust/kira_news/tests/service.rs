use kira_news::fetch::Guard;
use kira_news::service::{NewsService, PostGenerator};
use kira_news::store::NewsStore;
use std::sync::{Arc, Mutex};

struct Fake(Mutex<Vec<String>>);
impl PostGenerator for Fake {
    fn generate(&self, _c: &str, _s: &str, _u: &str) -> Result<String, String> {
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
        Guard::strict(),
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
            r#"{"posts":[{"source_ids":[0],"title":"تیتر","body":"متن","confidence":"reported"}]}"#,
        ],
    );
    let r = s.refresh_character("kira");
    assert_eq!(r.posts, 1, "{:?}", r.errors);
    let posts = s.list_posts("kira", 10).unwrap();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].title, "تیتر");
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
            r#"{"posts":[{"source_ids":[0],"title":"t","body":"b"}]}"#,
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
