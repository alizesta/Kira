use kira_app::research::{
    ResearchError, ResearchLimits, ResearchScope, ResearchStatus, ResearchStore,
    SearchHit, SearchKind,
};
use kira_host::research_store::SqliteResearchRepository;
use kira_core::kernel::{Clock, ManualClock, MonotonicClock, SessionId};
use kira_core::CharacterId;
use rusqlite::Connection;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

struct TempDb {
    directory: PathBuf,
    path: PathBuf,
}

impl TempDb {
    fn new() -> Self {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "kira-research-sqlite-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("research.sqlite3");
        Self { directory, path }
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn scope(character: &str, session: &str) -> ResearchScope {
    ResearchScope::new(
        CharacterId::new(character).unwrap(),
        SessionId::new(session).unwrap(),
    )
}

fn store(path: &PathBuf, clock: &ManualClock) -> ResearchStore {
    let repository = Arc::new(SqliteResearchRepository::open(path).unwrap());
    let wall: Arc<dyn Clock> = Arc::new(clock.clone());
    let monotonic: Arc<dyn MonotonicClock> = Arc::new(clock.clone());
    ResearchStore::new(repository, wall, monotonic)
}

fn hit(url: &str) -> SearchHit {
    SearchHit {
        title: "Durable source".into(),
        url: url.into(),
        snippet: "Evidence".into(),
        published_at: "2026-12-10".into(),
        publisher: "Publisher".into(),
        source_kind: "web".into(),
        credibility: Some(90),
        stale: false,
    }
}

#[test]
fn sqlite_repository_reopens_and_pauses_a_running_session_before_resume() {
    let db = TempDb::new();
    let clock = ManualClock::new(1_000);
    let scope = scope("kira", "session-1");

    {
        let store = store(&db.path, &clock);
        store.start(&scope, "Persistent research", None, None).unwrap();
        store
            .record_search(
                &scope,
                "persistent topic",
                SearchKind::Web,
                "test-provider",
                false,
                &[hit("https://example.com/source")],
            )
            .unwrap();
        assert_eq!(
            store.snapshot(&scope).unwrap().unwrap().status,
            ResearchStatus::Running
        );
    }

    clock.advance(std::time::Duration::from_secs(2));
    {
        let store = store(&db.path, &clock);
        let recovered = store.snapshot(&scope).unwrap().unwrap();
        assert_eq!(recovered.status, ResearchStatus::Paused);
        assert_eq!(recovered.stop_reason, "recovered_after_restart");
        assert_eq!(
            store
                .citation_number(&scope, "https://example.com/source")
                .unwrap(),
            1
        );
        assert_eq!(store.resume(&scope).unwrap().status, ResearchStatus::Running);
    }
}

#[test]
fn sqlite_repository_commits_pause_state_even_when_budget_operation_returns_error() {
    let db = TempDb::new();
    let clock = ManualClock::new(2_000);
    let scope = scope("ren", "session-budget");
    let limits = ResearchLimits {
        max_searches: 1,
        max_pages: 1,
        max_seconds: 30,
        max_chars: 2_500,
    };

    {
        let store = store(&db.path, &clock);
        store
            .start(&scope, "Budgeted research", Some(limits), None)
            .unwrap();
        store.begin_search(&scope, None).unwrap();
        assert_eq!(
            store.begin_search(&scope, None),
            Err(ResearchError::BudgetExceeded("search"))
        );
    }

    {
        let store = store(&db.path, &clock);
        let recovered = store.snapshot(&scope).unwrap().unwrap();
        assert_eq!(recovered.status, ResearchStatus::Paused);
        assert_eq!(recovered.stop_reason, "search_budget");
        assert_eq!(recovered.usage.searches, 1);
    }
}

#[test]
fn sqlite_repository_keeps_character_and_session_rows_isolated() {
    let db = TempDb::new();
    let clock = ManualClock::new(3_000);
    let kira = scope("kira", "same-session");
    let ren = scope("ren", "same-session");
    let store = store(&db.path, &clock);
    store.start(&kira, "Kira-only topic", None, None).unwrap();
    assert_eq!(store.snapshot(&ren).unwrap(), None);
    assert!(store.start(&ren, "Ren-only topic", None, None).is_ok());
    assert_eq!(
        store.snapshot(&kira).unwrap().unwrap().topic,
        "Kira-only topic"
    );
    assert_eq!(
        store.snapshot(&ren).unwrap().unwrap().topic,
        "Ren-only topic"
    );
}

#[test]
fn sqlite_repository_prunes_expired_sessions_when_a_new_session_starts() {
    let db = TempDb::new();
    let clock = ManualClock::new(4_000);
    let old_scope = scope("mika", "old-session");
    let new_scope = scope("mika", "new-session");
    let store = store(&db.path, &clock);
    store.start(&old_scope, "Old research", None, None).unwrap();

    clock.advance(std::time::Duration::from_secs(
        kira_app::research::SESSION_TTL_SECONDS as u64 + 1,
    ));
    store.start(&new_scope, "New research", None, None).unwrap();

    assert_eq!(store.snapshot(&old_scope).unwrap(), None);
    assert_eq!(
        store.snapshot(&new_scope).unwrap().unwrap().topic,
        "New research"
    );
}

#[test]
fn sqlite_repository_rejects_a_future_database_schema() {
    let db = TempDb::new();
    let connection = Connection::open(&db.path).unwrap();
    connection.pragma_update(None, "user_version", 99).unwrap();
    drop(connection);
    assert!(matches!(
        SqliteResearchRepository::open(&db.path),
        Err(ResearchError::Repository("unsupported research database schema"))
    ));
}

#[cfg(unix)]
#[test]
fn sqlite_repository_rejects_a_symbolic_link_database_path() {
    use std::os::unix::fs::symlink;

    let db = TempDb::new();
    let target = db.directory.join("target.sqlite3");
    fs::write(&target, b"").unwrap();
    let link = db.directory.join("link.sqlite3");
    symlink(&target, &link).unwrap();
    assert!(matches!(
        SqliteResearchRepository::open(&link),
        Err(ResearchError::Repository("database path is not a regular file"))
    ));
}
