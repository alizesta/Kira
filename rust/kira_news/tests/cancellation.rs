use kira_news::fetch::Guard;
use kira_news::service::{NewsService, PostGenerator};
use kira_news::store::NewItem;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

struct CancellationAwareGenerator {
    started: Arc<AtomicBool>,
}

impl PostGenerator for CancellationAwareGenerator {
    fn generate(
        &self,
        _character: &str,
        _system: &str,
        _user: &str,
        cancellation: &AtomicBool,
    ) -> Result<String, String> {
        self.started.store(true, Ordering::Release);
        while !cancellation.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Err("cancelled".to_owned())
    }
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock")
        .as_secs_f64()
}

#[test]
fn cancelling_background_refresh_reaches_the_model_and_cleans_up_worker_state() {
    let directory = tempfile::tempdir().expect("temporary news directory");
    let started = Arc::new(AtomicBool::new(false));
    let service = NewsService::open(
        directory.path(),
        Guard::offline(),
        Arc::new(CancellationAwareGenerator { started: started.clone() }),
        Arc::new(now),
    ).expect("open news service");

    service.store().upsert_items(
        "kira",
        &[NewItem {
            title: "Kira cancellation fixture".to_owned(),
            summary: "A pending source used to exercise refresh cancellation.".to_owned(),
            url: "https://fixture.example.test/cancellation".to_owned(),
            category: "general".to_owned(),
            source_label: "Fixture".to_owned(),
            ..NewItem::default()
        }],
        "",
        now(),
    ).expect("insert pending source");

    assert!(service.refresh_async("kira"));
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while !started.load(Ordering::Acquire) && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(started.load(Ordering::Acquire), "model generation did not start");
    assert!(
        !service.refresh_async("kira"),
        "a second refresh for the same character must not create another worker"
    );
    assert!(service.is_refreshing("kira"));
    assert!(service.cancel_refresh("kira"));

    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while service.is_refreshing("kira") && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!service.is_refreshing("kira"), "cancelled worker remained marked active");
    let report = service.last_report("kira").expect("completed refresh report");
    assert!(report.errors.iter().any(|error| error.contains("cancelled")));
}
