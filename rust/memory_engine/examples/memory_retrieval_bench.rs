//! Owner-run synthetic Persian retrieval benchmark (1k / 10k / 100k facts).
//! Reports lexical-only and hybrid (cached-vector) p50/p95.
//! Run with: cargo run --release -p kira-memory-engine --example memory_retrieval_bench
use kira_memory_engine::{vectors::QuantizedVector, CharacterId, MemoryStore};
use rusqlite::{params, Connection, TransactionBehavior};
use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const MODEL_TAG: &str = "kira-memory-bench-v1";
const DIMENSIONS: usize = 16;
const NOW: i64 = i64::MAX - 1;

fn percentile(samples: &mut [Duration], percentile: usize) -> Duration {
    samples.sort_unstable();
    let index = ((samples.len().saturating_sub(1)) * percentile).div_ceil(100);
    samples.get(index).copied().unwrap_or_default()
}

fn measure<F>(mut operation: F) -> Result<(Duration, Duration), Box<dyn std::error::Error>>
where
    F: FnMut() -> Result<(), Box<dyn std::error::Error>>,
{
    for _ in 0..10 {
        operation()?;
    }
    let mut samples = Vec::with_capacity(100);
    for _ in 0..100 {
        let started = Instant::now();
        operation()?;
        samples.push(started.elapsed());
    }
    let p50 = percentile(&mut samples.clone(), 50);
    let p95 = percentile(&mut samples, 95);
    Ok((p50, p95))
}

fn synthetic_vector(index: usize) -> Vec<f32> {
    let mut vector = vec![0.015_f32; DIMENSIONS];
    vector[index % 5] = 1.0;
    vector[5 + (index % 7)] = 0.35;
    vector
}

fn run(size: usize, root: &PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let character = CharacterId::new("kira")?;
    let store = MemoryStore::open(root, &character)?;
    let path = store.database_path(&character)?.to_path_buf();
    let mut connection = Connection::open(path)?;
    {
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute(
            "INSERT INTO embedding_indexes(character_id,model_tag,dim,version) VALUES('kira',?1,?2,1)",
            params![MODEL_TAG, DIMENSIONS as i64],
        )?;
        for index in 0..size {
            let topic = match index % 100 {
                0 => "سفر و اضطراب",
                1..=24 => "گرافیک و بازی",
                25..=49 => "پزشک و آزمون",
                50..=74 => "خاطره و خانواده",
                _ => "موسیقی و فیلم",
            };
            let text = format!("کاربر درباره {topic} صحبت کرد و تجربه شماره {index} را ثبت کرد");
            let id = format!("bench-{index:06}");
            transaction.execute(
                "INSERT INTO facts(id,character_id,subject,predicate,value,text,category,status,tier,source_kind,valid_from,valid_to,supersedes,legacy,origin_key,created_at,updated_at)
                 VALUES(?1,'kira','user','note',?2,?3,'permanent','active','active','benchmark',0,NULL,'[]',0,?4,?5,?5)",
                params![id, topic, text, format!("benchmark:{index}"), index as i64 + 1],
            )?;
            let encoded = QuantizedVector::from_f32(&synthetic_vector(index)).ok_or_else(|| {
                std::io::Error::other("synthetic vector unexpectedly quantized to zero")
            })?;
            transaction.execute(
                "INSERT INTO vectors(character_id,fact_id,model_tag,dim,quantized,scale) VALUES('kira',?1,?2,?3,?4,?5)",
                params![id, MODEL_TAG, DIMENSIONS as i64, encoded.to_bytes(), f64::from(encoded.scale)],
            )?;
        }
        transaction.execute(
            "UPDATE meta SET value=?1 WHERE key='vector_count'",
            params![size.to_string()],
        )?;
        transaction.commit()?;
    }
    drop(connection);
    store.rebuild_index(&character)?;

    let query = "سفر اضطراب";
    let query_vector = synthetic_vector(0);
    let lexical_preflight = store.retrieve(&character, query, 6, NOW, 2_000)?;
    if lexical_preflight
        .first()
        .is_none_or(|fact| !fact.text.contains("سفر و اضطراب"))
    {
        return Err(
            format!("lexical retrieval correctness preflight failed at {size} facts").into(),
        );
    }
    let hybrid_preflight = store.retrieve_hybrid(
        &character,
        query,
        Some(&query_vector),
        Some(MODEL_TAG),
        1,
        6,
        NOW,
        2_000,
        20_000,
    )?;
    if hybrid_preflight
        .first()
        .is_none_or(|fact| !fact.text.contains("سفر و اضطراب"))
    {
        return Err(
            format!("hybrid retrieval correctness preflight failed at {size} facts").into(),
        );
    }

    let (lexical_p50, lexical_p95) = measure(|| {
        store.retrieve(&character, query, 6, NOW, 2_000)?;
        Ok(())
    })?;
    let (hybrid_p50, hybrid_p95) = measure(|| {
        store.retrieve_hybrid(
            &character,
            query,
            Some(&query_vector),
            Some(MODEL_TAG),
            1,
            6,
            NOW,
            2_000,
            20_000,
        )?;
        Ok(())
    })?;
    println!(
        "facts={size} hybrid_mode={} lexical_p50={:.3}ms lexical_p95={:.3}ms hybrid_vector_p50={:.3}ms hybrid_vector_p95={:.3}ms",
        if size <= 20_000 { "flat-cached" } else { "candidate-restricted" },
        lexical_p50.as_secs_f64()*1000.0,
        lexical_p95.as_secs_f64()*1000.0,
        hybrid_p50.as_secs_f64()*1000.0,
        hybrid_p95.as_secs_f64()*1000.0,
    );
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
