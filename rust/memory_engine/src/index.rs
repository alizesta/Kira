//! Transactional inverted-index maintenance and rebuild support.
use crate::{text, CharacterId, MemoryError};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use std::collections::{HashMap, HashSet};

pub const BM25_K1: f64 = 1.4;
pub const BM25_B: f64 = 0.75;

/// Update the persisted vector count without SQLite's permissive CAST behavior.
pub(crate) fn adjust_vector_count(connection: &Connection, delta: i64) -> Result<(), MemoryError> {
    let raw: String = connection.query_row(
        "SELECT value FROM meta WHERE key='vector_count'",
        [],
        |row| row.get(0),
    )?;
    let current = raw
        .parse::<i64>()
        .map_err(|_| MemoryError::CorruptDatabase("invalid vector count metadata".to_owned()))?;
    let next = current
        .checked_add(delta)
        .filter(|value| *value >= 0)
        .ok_or_else(|| {
            MemoryError::CorruptDatabase("vector count metadata underflow or overflow".to_owned())
        })?;
    connection.execute(
        "UPDATE meta SET value=?1 WHERE key='vector_count'",
        params![next.to_string()],
    )?;
    Ok(())
}
pub(crate) fn refresh_fact(
    connection: &Connection,
    character_id: &CharacterId,
    fact_id: &str,
) -> Result<(), MemoryError> {
    let old_len: Option<i64> = connection
        .query_row(
            "SELECT len FROM doc_stats WHERE character_id=?1 AND fact_id=?2",
            params![character_id.as_str(), fact_id],
            |row| row.get(0),
        )
        .optional()?;
    let old_terms = {
        let mut statement =
            connection.prepare("SELECT term FROM postings WHERE character_id=?1 AND fact_id=?2")?;
        let rows = statement.query_map(params![character_id.as_str(), fact_id], |row| {
            row.get::<_, String>(0)
        })?;
        let mut terms = Vec::new();
        for row in rows {
            terms.push(row?);
        }
        terms
    };
    connection.execute(
        "DELETE FROM postings WHERE character_id=?1 AND fact_id=?2",
        params![character_id.as_str(), fact_id],
    )?;
    connection.execute(
        "DELETE FROM doc_stats WHERE character_id=?1 AND fact_id=?2",
        params![character_id.as_str(), fact_id],
    )?;
    // Text, value or evidence may have changed; the previous embedding is stale.
    let removed_vector = connection.execute(
        "DELETE FROM vectors WHERE character_id=?1 AND fact_id=?2",
        params![character_id.as_str(), fact_id],
    )?;
    if removed_vector > 0 {
        adjust_vector_count(connection, -1)?;
    }

    let fact: Option<(String, String, String, String)> = connection
        .query_row(
            "SELECT text, value, status, tier FROM facts WHERE character_id=?1 AND id=?2",
            params![character_id.as_str(), fact_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    if let Some((display, value, status, tier)) = fact {
        if tier == "active" && matches!(status.as_str(), "active" | "uncertain") {
            // MIN() always returns one row, with SQL NULL when no evidence exists.
            let quote: Option<String> = connection.query_row(
                "SELECT MIN(quote) FROM evidence WHERE character_id=?1 AND fact_id=?2",
                params![character_id.as_str(), fact_id],
                |row| row.get::<_, Option<String>>(0),
            )?;
            let features =
                text::tokens(&format!("{display} {value} {}", quote.unwrap_or_default()));
            let mut frequencies: HashMap<String, i64> = HashMap::new();
            for feature in features {
                *frequencies.entry(feature).or_default() += 1;
            }
            let length: i64 = frequencies.values().sum();
            if length > 0 {
                connection.execute(
                    "INSERT INTO doc_stats(character_id,fact_id,len) VALUES(?1,?2,?3)",
                    params![character_id.as_str(), fact_id, length],
                )?;
                for (term, tf) in frequencies {
                    connection.execute(
                        "INSERT INTO postings(character_id,term,fact_id,tf) VALUES(?1,?2,?3,?4)",
                        params![character_id.as_str(), term, fact_id, tf],
                    )?;
                }
                connection.execute(
                    "INSERT OR IGNORE INTO pending_vectors(character_id,fact_id,queued_at,attempts) VALUES(?1,?2,unixepoch(),0)",
                    params![character_id.as_str(), fact_id],
                )?;
            } else {
                connection.execute(
                    "DELETE FROM pending_vectors WHERE character_id=?1 AND fact_id=?2",
                    params![character_id.as_str(), fact_id],
                )?;
            }
        } else {
            connection.execute(
                "DELETE FROM pending_vectors WHERE character_id=?1 AND fact_id=?2",
                params![character_id.as_str(), fact_id],
            )?;
        }
    } else {
        connection.execute(
            "DELETE FROM pending_vectors WHERE character_id=?1 AND fact_id=?2",
            params![character_id.as_str(), fact_id],
        )?;
    }

    let mut affected: HashSet<String> = old_terms.into_iter().collect();
    {
        let mut statement =
            connection.prepare("SELECT term FROM postings WHERE character_id=?1 AND fact_id=?2")?;
        let rows = statement.query_map(params![character_id.as_str(), fact_id], |row| {
            row.get::<_, String>(0)
        })?;
        for row in rows {
            affected.insert(row?);
        }
    }
    for term in affected {
        let df: i64 = connection.query_row(
            "SELECT COUNT(*) FROM postings WHERE character_id=?1 AND term=?2",
            params![character_id.as_str(), term],
            |row| row.get(0),
        )?;
        if df == 0 {
            connection.execute(
                "DELETE FROM term_stats WHERE character_id=?1 AND term=?2",
                params![character_id.as_str(), term],
            )?;
        } else {
            connection.execute(
                "INSERT INTO term_stats(character_id,term,df) VALUES(?1,?2,?3) ON CONFLICT(character_id,term) DO UPDATE SET df=excluded.df",
                params![character_id.as_str(), term, df],
            )?;
        }
    }
    let new_len: Option<i64> = connection
        .query_row(
            "SELECT len FROM doc_stats WHERE character_id=?1 AND fact_id=?2",
            params![character_id.as_str(), fact_id],
            |row| row.get(0),
        )
        .optional()?;
    adjust_corpus_stats(connection, old_len, new_len)?;
    Ok(())
}

pub(crate) fn rebuild_index_tx(
    transaction: &Transaction<'_>,
    character_id: &CharacterId,
) -> Result<usize, MemoryError> {
    transaction.execute(
        "DELETE FROM postings WHERE character_id=?1",
        params![character_id.as_str()],
    )?;
    transaction.execute(
        "DELETE FROM doc_stats WHERE character_id=?1",
        params![character_id.as_str()],
    )?;
    transaction.execute(
        "DELETE FROM term_stats WHERE character_id=?1",
        params![character_id.as_str()],
    )?;

    let documents = {
        let mut statement = transaction.prepare(
            "SELECT f.id,f.text,f.value,COALESCE((SELECT MIN(e.quote) FROM evidence e
             WHERE e.character_id=f.character_id AND e.fact_id=f.id),'')
             FROM facts f WHERE f.character_id=?1 AND f.tier='active'
             AND f.status IN ('active','uncertain') ORDER BY f.id",
        )?;
        let rows = statement.query_map(params![character_id.as_str()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        let mut values = Vec::new();
        for row in rows {
            values.push(row?);
        }
        values
    };

    let mut term_df: HashMap<String, i64> = HashMap::new();
    let mut document_count = 0_i64;
    let mut total_length = 0_i64;
    {
        let mut document_insert = transaction
            .prepare("INSERT INTO doc_stats(character_id,fact_id,len) VALUES(?1,?2,?3)")?;
        let mut posting_insert = transaction
            .prepare("INSERT INTO postings(character_id,term,fact_id,tf) VALUES(?1,?2,?3,?4)")?;
        for (fact_id, display, value, quote) in &documents {
            let mut frequencies: HashMap<String, i64> = HashMap::new();
            for feature in text::tokens(&format!("{display} {value} {quote}")) {
                *frequencies.entry(feature).or_default() += 1;
            }
            let length: i64 = frequencies.values().sum();
            if length == 0 {
                continue;
            }
            document_insert.execute(params![character_id.as_str(), fact_id, length])?;
            document_count += 1;
            total_length += length;
            for (term, tf) in frequencies {
                posting_insert.execute(params![character_id.as_str(), term, fact_id, tf])?;
                *term_df.entry(term).or_default() += 1;
            }
        }
    }
    {
        let mut term_insert =
            transaction.prepare("INSERT INTO term_stats(character_id,term,df) VALUES(?1,?2,?3)")?;
        for (term, df) in term_df {
            term_insert.execute(params![character_id.as_str(), term, df])?;
        }
    }
    transaction.execute(
        "UPDATE meta SET value=?1 WHERE key='doc_count'",
        params![document_count.to_string()],
    )?;
    transaction.execute(
        "UPDATE meta SET value=?1 WHERE key='total_doc_len'",
        params![total_length.to_string()],
    )?;
    let vector_count: i64 = transaction.query_row(
        "SELECT COUNT(*) FROM vectors WHERE character_id=?1",
        params![character_id.as_str()],
        |row| row.get(0),
    )?;
    transaction.execute(
        "UPDATE meta SET value=?1 WHERE key='vector_count'",
        params![vector_count.to_string()],
    )?;
    transaction.execute(
        "DELETE FROM pending_vectors WHERE character_id=?1
         AND NOT EXISTS(
             SELECT 1 FROM facts f WHERE f.character_id=pending_vectors.character_id
             AND f.id=pending_vectors.fact_id AND f.tier='active'
             AND f.status IN ('active','uncertain')
         )",
        params![character_id.as_str()],
    )?;
    transaction.execute(
        "INSERT OR IGNORE INTO pending_vectors(character_id,fact_id,queued_at,attempts)
         SELECT f.character_id,f.id,unixepoch(),0 FROM facts f
         WHERE f.character_id=?1 AND f.tier='active' AND f.status IN ('active','uncertain')
         AND NOT EXISTS(SELECT 1 FROM vectors v WHERE v.character_id=f.character_id AND v.fact_id=f.id)",
        params![character_id.as_str()],
    )?;
    Ok(document_count as usize)
}

pub fn rank_texts(texts: &[String], query: &str) -> Vec<usize> {
    text::rank_texts(texts, query)
}

pub fn term_document_frequency(
    connection: &Connection,
    character_id: &CharacterId,
    term: &str,
) -> Result<usize, MemoryError> {
    let count: i64 = connection
        .query_row(
            "SELECT df FROM term_stats WHERE character_id=?1 AND term=?2",
            params![character_id.as_str(), term],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0);
    Ok(count.max(0) as usize)
}

pub(crate) fn remove_fact(
    connection: &Connection,
    character_id: &CharacterId,
    fact_id: &str,
) -> Result<(), MemoryError> {
    let old_len: Option<i64> = connection
        .query_row(
            "SELECT len FROM doc_stats WHERE character_id=?1 AND fact_id=?2",
            params![character_id.as_str(), fact_id],
            |row| row.get(0),
        )
        .optional()?;
    let old_terms = {
        let mut statement =
            connection.prepare("SELECT term FROM postings WHERE character_id=?1 AND fact_id=?2")?;
        let rows = statement.query_map(params![character_id.as_str(), fact_id], |row| {
            row.get::<_, String>(0)
        })?;
        let mut terms = Vec::new();
        for row in rows {
            terms.push(row?);
        }
        terms
    };
    connection.execute(
        "DELETE FROM postings WHERE character_id=?1 AND fact_id=?2",
        params![character_id.as_str(), fact_id],
    )?;
    connection.execute(
        "DELETE FROM doc_stats WHERE character_id=?1 AND fact_id=?2",
        params![character_id.as_str(), fact_id],
    )?;
    connection.execute(
        "DELETE FROM pending_vectors WHERE character_id=?1 AND fact_id=?2",
        params![character_id.as_str(), fact_id],
    )?;
    let removed_vector = connection.execute(
        "DELETE FROM vectors WHERE character_id=?1 AND fact_id=?2",
        params![character_id.as_str(), fact_id],
    )?;
    if removed_vector > 0 {
        adjust_vector_count(connection, -1)?;
    }
    for term in old_terms {
        let df: i64 = connection.query_row(
            "SELECT COUNT(*) FROM postings WHERE character_id=?1 AND term=?2",
            params![character_id.as_str(), term],
            |row| row.get(0),
        )?;
        if df == 0 {
            connection.execute(
                "DELETE FROM term_stats WHERE character_id=?1 AND term=?2",
                params![character_id.as_str(), term],
            )?;
        } else {
            connection.execute(
                "UPDATE term_stats SET df=?3 WHERE character_id=?1 AND term=?2",
                params![character_id.as_str(), term, df],
            )?;
        }
    }
    adjust_corpus_stats(connection, old_len, None)?;
    Ok(())
}

fn adjust_corpus_stats(
    connection: &Connection,
    old_len: Option<i64>,
    new_len: Option<i64>,
) -> Result<(), MemoryError> {
    let delta_count = (if new_len.is_some() { 1_i64 } else { 0_i64 })
        - (if old_len.is_some() { 1_i64 } else { 0_i64 });
    let delta_len = new_len.unwrap_or(0) - old_len.unwrap_or(0);
    let current_count: i64 = connection
        .query_row("SELECT value FROM meta WHERE key='doc_count'", [], |row| {
            row.get::<_, String>(0)
        })?
        .parse()
        .map_err(|_| MemoryError::CorruptDatabase("invalid document count metadata".to_owned()))?;
    let current_len: i64 = connection
        .query_row(
            "SELECT value FROM meta WHERE key='total_doc_len'",
            [],
            |row| row.get::<_, String>(0),
        )?
        .parse()
        .map_err(|_| MemoryError::CorruptDatabase("invalid document length metadata".to_owned()))?;
    let next_count = current_count
        .checked_add(delta_count)
        .filter(|value| *value >= 0)
        .ok_or_else(|| {
            MemoryError::CorruptDatabase("document count metadata underflow".to_owned())
        })?;
    let next_len = current_len
        .checked_add(delta_len)
        .filter(|value| *value >= 0)
        .ok_or_else(|| {
            MemoryError::CorruptDatabase("document length metadata underflow".to_owned())
        })?;
    connection.execute(
        "UPDATE meta SET value=?1 WHERE key='doc_count'",
        params![next_count.to_string()],
    )?;
    connection.execute(
        "UPDATE meta SET value=?1 WHERE key='total_doc_len'",
        params![next_len.to_string()],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CharacterId, FactDraft, MemoryStore};

    fn draft(text: &str, value: &str) -> FactDraft {
        FactDraft {
            subject: "user".to_owned(),
            predicate: "note".to_owned(),
            value: value.to_owned(),
            text: text.to_owned(),
            category: "permanent".to_owned(),
            status: "active".to_owned(),
            tier: "active".to_owned(),
            source_kind: "test".to_owned(),
            valid_from: 1,
            valid_to: None,
            supersedes: Vec::new(),
            origin_key: Some("index-test:stable".to_owned()),
        }
    }

    #[test]
    fn frozen_python_bm25_ranking_fixture_matches() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../fixtures/memory_task3_retrieval.json")).unwrap();
        let texts: Vec<String> = serde_json::from_value(fixture["documents"].clone()).unwrap();
        let expected: Vec<usize> =
            serde_json::from_value(fixture["expected_order"].clone()).unwrap();
        assert_eq!(
            rank_texts(&texts, fixture["query"].as_str().unwrap()),
            expected
        );
    }

    #[test]
    fn postings_follow_create_update_delete_and_character_scope() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kira-index-test-{nonce}"));
        let kira = CharacterId::new("kira").unwrap();
        let ren = CharacterId::new("ren").unwrap();
        let kira_store = MemoryStore::open(&root, &kira).unwrap();
        let ren_store = MemoryStore::open(&root, &ren).unwrap();

        let created = kira_store
            .create_fact(
                &kira,
                &draft("کاربر درباره سفر و اضطراب صحبت کرد", "سفر و اضطراب"),
                1,
            )
            .unwrap();
        let mut future_lexical = draft("کاربر درباره سفر آینده صحبت کرد", "سفر آینده");
        future_lexical.valid_from = 100;
        let future_lexical = kira_store.create_fact(&kira, &future_lexical, 2).unwrap();
        let mut future_pinned = draft("نام کاربر Future Name است", "Future Name");
        future_pinned.predicate = "name".to_owned();
        future_pinned.valid_from = 100;
        let future_pinned = kira_store.create_fact(&kira, &future_pinned, 2).unwrap();
        let first = kira_store
            .retrieve(
                &kira,
                "سفر اضطراب",
                6,
                2,
                crate::retrieve::DEFAULT_TERM_DF_CAP,
            )
            .unwrap();
        assert!(first.iter().any(|item| item.id == created.id.as_str()));
        let before_start = kira_store
            .retrieve(
                &kira,
                "سفر آینده",
                6,
                50,
                crate::retrieve::DEFAULT_TERM_DF_CAP,
            )
            .unwrap();
        assert!(before_start
            .iter()
            .all(|item| item.id != future_lexical.id.as_str()));
        let pinned_before_start = kira_store
            .retrieve(&kira, "", 6, 50, crate::retrieve::DEFAULT_TERM_DF_CAP)
            .unwrap();
        assert!(pinned_before_start
            .iter()
            .all(|item| item.id != future_pinned.id.as_str()));
        kira_store
            .save_vector(&kira, &created.id, "test-embedding", 1, &[1.0, 0.0, 0.0], 2)
            .unwrap();
        kira_store
            .save_vector(
                &kira,
                &future_lexical.id,
                "test-embedding",
                1,
                &[1.0, 0.0, 0.0],
                2,
            )
            .unwrap();
        assert_eq!(kira_store.rebuild_index(&kira).unwrap(), 1);
        let semantic = kira_store
            .semantic_search(
                &kira,
                "test-embedding",
                1,
                &[1.0, 0.0, 0.0],
                &[created.id.to_string()],
                10,
                3,
            )
            .unwrap();
        assert_eq!(semantic.len(), 1);
        let hybrid = kira_store
            .retrieve_hybrid(
                &kira,
                "an unrelated semantic query",
                Some(&[1.0, 0.0, 0.0]),
                Some("test-embedding"),
                1,
                6,
                3,
                crate::retrieve::DEFAULT_TERM_DF_CAP,
                10,
            )
            .unwrap();
        assert!(
            hybrid.iter().any(|item| item.id == created.id.as_str()),
            "semantic-only candidates must be hydrated into hybrid results"
        );
        let before_start_hybrid = kira_store
            .retrieve_hybrid(
                &kira,
                "an unrelated semantic query",
                Some(&[1.0, 0.0, 0.0]),
                Some("test-embedding"),
                1,
                6,
                50,
                crate::retrieve::DEFAULT_TERM_DF_CAP,
                10,
            )
            .unwrap();
        assert!(
            before_start_hybrid
                .iter()
                .all(|item| item.id != future_lexical.id.as_str()),
            "future-dated facts must not leak through semantic retrieval"
        );
        assert!(ren_store
            .retrieve(
                &ren,
                "سفر اضطراب",
                6,
                2,
                crate::retrieve::DEFAULT_TERM_DF_CAP
            )
            .unwrap()
            .is_empty());

        let changed = draft("کاربر درباره گرافیک و بازی صحبت کرد", "گرافیک و بازی");
        kira_store
            .update_fact(&kira, &created.id, &changed, 3)
            .unwrap();
        assert!(kira_store
            .retrieve(
                &kira,
                "سفر اضطراب",
                6,
                4,
                crate::retrieve::DEFAULT_TERM_DF_CAP
            )
            .unwrap()
            .is_empty());
        assert!(kira_store
            .retrieve(
                &kira,
                "گرافیک بازی",
                6,
                4,
                crate::retrieve::DEFAULT_TERM_DF_CAP
            )
            .unwrap()
            .iter()
            .any(|item| item.id == created.id.as_str()));

        // Exercise the delete path that removes a persisted vector and updates its counter.
        kira_store
            .save_vector(&kira, &created.id, "test-embedding", 1, &[1.0, 0.0, 0.0], 5)
            .unwrap();
        assert_eq!(
            kira_store
                .get_meta(&kira, "vector_count")
                .unwrap()
                .as_deref(),
            Some("1")
        );
        assert!(kira_store.delete_fact(&kira, &created.id).unwrap());
        assert_eq!(
            kira_store
                .get_meta(&kira, "vector_count")
                .unwrap()
                .as_deref(),
            Some("0")
        );
        assert!(kira_store
            .retrieve(
                &kira,
                "گرافیک بازی",
                6,
                6,
                crate::retrieve::DEFAULT_TERM_DF_CAP
            )
            .unwrap()
            .is_empty());
        let after_delete = kira_store
            .retrieve_hybrid(
                &kira,
                "an unrelated semantic query",
                Some(&[1.0, 0.0, 0.0]),
                Some("test-embedding"),
                1,
                6,
                7,
                crate::retrieve::DEFAULT_TERM_DF_CAP,
                10,
            )
            .unwrap();
        assert!(
            after_delete
                .iter()
                .all(|item| item.id != created.id.as_str()),
            "deleted facts must not survive in the cached semantic index"
        );

        drop(kira_store);
        drop(ren_store);
        std::fs::remove_dir_all(root).unwrap();
    }
}
