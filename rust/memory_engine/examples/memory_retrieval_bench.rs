//! Owner-run synthetic Persian retrieval benchmark (1k / 10k / 100k facts).
//! Run with: cargo run --release -p kira-memory-engine --example memory_retrieval_bench
use kira_memory_engine::{CharacterId, MemoryStore};
use rusqlite::{params, Connection, TransactionBehavior};
use std::{path::PathBuf, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};

fn percentile(samples: &mut [Duration], percentile: usize) -> Duration {
    samples.sort_unstable();
    let index = ((samples.len().saturating_sub(1)) * percentile).div_ceil(100);
    samples.get(index).copied().unwrap_or_default()
}

fn run(size: usize, root: &PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let character = CharacterId::new("kira")?;
    let store = MemoryStore::open(root, &character)?;
    let path = store.database_path(&character)?.to_path_buf();
    let mut connection = Connection::open(path)?;
    {
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for index in 0..size {
            let topic = match index % 100 {
                0 => "سفر و اضطراب",
                1..=24 => "گرافیک و بازی",
                25..=49 => "پزشک و آزمون",
                50..=74 => "خاطره و خانواده",
                _ => "موسیقی و فیلم",
            };
            let text = format!("کاربر درباره {topic} صحبت کرد و تجربه شماره {index} را ثبت کرد");
            transaction.execute(
                "INSERT INTO facts(id,character_id,subject,predicate,value,text,category,status,tier,source_kind,valid_from,valid_to,supersedes,legacy,origin_key,created_at,updated_at)
                 VALUES(?1,'kira','user','note',?2,?3,'permanent','active','active','benchmark',0,NULL,'[]',0,?4,?5,?5)",
                params![format!("bench-{index:06}"), topic, text, format!("benchmark:{index}"), index as i64 + 1],
            )?;
        }
        transaction.commit()?;
    }
    drop(connection);
    store.rebuild_index(&character)?;
    let query = "سفر اضطراب";
    let warmup = store.retrieve(&character, query, 6, i64::MAX - 1, 2_000)?;
    if warmup.first().is_none_or(|fact| !fact.text.contains("سفر و اضطراب")) {
        return Err(format!("retrieval correctness preflight failed at {size} facts").into());
    }
    let mut samples = Vec::with_capacity(50);
    for _ in 0..50 {
        let started = Instant::now();
        let _ = store.retrieve(&character, query, 6, i64::MAX - 1, 2_000)?;
        samples.push(started.elapsed());
    }
    let p50 = percentile(&mut samples.clone(), 50);
    let p95 = percentile(&mut samples, 95);
    println!("facts={size} p50={:.3}ms p95={:.3}ms", p50.as_secs_f64()*1000.0, p95.as_secs_f64()*1000.0);
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    for size in [1_000_usize, 10_000, 100_000] {
        let root = std::env::temp_dir().join(format!("kira-memory-bench-{nonce}-{size}"));
        run(size, &root)?;
        std::fs::remove_dir_all(root)?;
    }
    Ok(())
}
