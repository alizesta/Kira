//! Transactional inverted-index maintenance and rebuild support.
use crate::{text, CharacterId, MemoryError};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use std::collections::{HashMap, HashSet};

pub const BM25_K1: f64 = 1.4;
pub const BM25_B: f64 = 0.75;
pub const DEFAULT_TERM_DF_CAP: usize = 2_000;

#[derive(Clone, Debug, PartialEq)]
pub struct LexicalHit {
    pub fact_id: String,
    pub score: f64,
}

pub(crate) fn refresh_fact(
    connection: &Connection,
    character_id: &CharacterId,
    fact_id: &str,
) -> Result<(), MemoryError> {
    let old_len: Option<i64> = connection.query_row(
        "SELECT len FROM doc_stats WHERE character_id=?1 AND fact_id=?2",
        params![character_id.as_str(), fact_id],
        |row| row.get(0),
    ).optional()?;
    let old_terms = {
        let mut statement = connection.prepare(
            "SELECT term FROM postings WHERE character_id=?1 AND fact_id=?2",
        )?;
        let rows = statement.query_map(params![character_id.as_str(), fact_id], |row| row.get::<_, String>(0))?;
        let mut terms = Vec::new();
        for row in rows { terms.push(row?); }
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
        connection.execute(
            "UPDATE meta SET value=CAST(MAX(0,CAST(value AS INTEGER)-1) AS TEXT) WHERE key='vector_count'",
            [],
        )?;
    }

    let fact: Option<(String, String, String, String)> = connection.query_row(
        "SELECT text, value, status, tier FROM facts WHERE character_id=?1 AND id=?2",
        params![character_id.as_str(), fact_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    ).optional()?;
    if let Some((display, value, status, tier)) = fact {
        if tier == "active" && matches!(status.as_str(), "active" | "uncertain") {
            let quote: Option<String> = connection.query_row(
                "SELECT quote FROM evidence WHERE character_id=?1 AND fact_id=?2 ORDER BY id LIMIT 1",
                params![character_id.as_str(), fact_id],
                |row| row.get(0),
            ).optional()?;
            let features = text::tokens(&format!("{display} {value} {}", quote.unwrap_or_default()));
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
        let mut statement = connection.prepare(
            "SELECT term FROM postings WHERE character_id=?1 AND fact_id=?2",
        )?;
        let rows = statement.query_map(params![character_id.as_str(), fact_id], |row| row.get::<_, String>(0))?;
        for row in rows { affected.insert(row?); }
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
    let new_len: Option<i64> = connection.query_row(
        "SELECT len FROM doc_stats WHERE character_id=?1 AND fact_id=?2",
        params![character_id.as_str(), fact_id],
        |row| row.get(0),
    ).optional()?;
    adjust_corpus_stats(connection, old_len, new_len)?;
    Ok(())
}

pub(crate) fn rebuild_index_tx(
    transaction: &Transaction<'_>,
    character_id: &CharacterId,
) -> Result<usize, MemoryError> {
    transaction.execute("DELETE FROM postings WHERE character_id=?1", params![character_id.as_str()])?;
    transaction.execute("DELETE FROM doc_stats WHERE character_id=?1", params![character_id.as_str()])?;
    transaction.execute("DELETE FROM term_stats WHERE character_id=?1", params![character_id.as_str()])?;
    transaction.execute("UPDATE meta SET value='0' WHERE key IN ('doc_count','total_doc_len')", [])?;
    let ids = {
        let mut statement = transaction.prepare(
            "SELECT id FROM facts WHERE character_id=?1 AND tier='active' AND status IN ('active','uncertain') ORDER BY id",
        )?;
        let rows = statement.query_map(params![character_id.as_str()], |row| row.get::<_, String>(0))?;
        let mut values = Vec::new();
        for row in rows { values.push(row?); }
        values
    };
    for id in &ids { refresh_fact(transaction, character_id, id)?; }
    Ok(ids.len())
}

pub fn rank_texts(texts: &[String], query: &str) -> Vec<usize> {
    text::rank_texts(texts, query)
}

pub fn term_document_frequency(
    connection: &Connection,
    character_id: &CharacterId,
    term: &str,
) -> Result<usize, MemoryError> {
    let count: i64 = connection.query_row(
        "SELECT df FROM term_stats WHERE character_id=?1 AND term=?2",
        params![character_id.as_str(), term],
        |row| row.get(0),
    ).optional()?.unwrap_or(0);
    Ok(count.max(0) as usize)
}

pub(crate) fn remove_fact(
    connection: &Connection,
    character_id: &CharacterId,
    fact_id: &str,
) -> Result<(), MemoryError> {
    let old_len: Option<i64> = connection.query_row(
        "SELECT len FROM doc_stats WHERE character_id=?1 AND fact_id=?2",
        params![character_id.as_str(),fact_id],
        |row| row.get(0),
    ).optional()?;
    let old_terms = {
        let mut statement = connection.prepare(
            "SELECT term FROM postings WHERE character_id=?1 AND fact_id=?2",
        )?;
        let rows = statement.query_map(params![character_id.as_str(), fact_id], |row| row.get::<_, String>(0))?;
        let mut terms = Vec::new();
        for row in rows { terms.push(row?); }
        terms
    };
    connection.execute("DELETE FROM postings WHERE character_id=?1 AND fact_id=?2", params![character_id.as_str(),fact_id])?;
    connection.execute("DELETE FROM doc_stats WHERE character_id=?1 AND fact_id=?2", params![character_id.as_str(),fact_id])?;
    connection.execute("DELETE FROM pending_vectors WHERE character_id=?1 AND fact_id=?2", params![character_id.as_str(),fact_id])?;
    let removed_vector = connection.execute("DELETE FROM vectors WHERE character_id=?1 AND fact_id=?2", params![character_id.as_str(),fact_id])?;
    if removed_vector > 0 {
        connection.execute("UPDATE meta SET value=CAST(MAX(0,CAST(value AS INTEGER)-1) AS TEXT) WHERE key='vector_count'", [])?;
    }
    for term in old_terms {
        let df: i64 = connection.query_row(
            "SELECT COUNT(*) FROM postings WHERE character_id=?1 AND term=?2",
            params![character_id.as_str(),term],
            |row| row.get(0),
        )?;
        if df == 0 {
            connection.execute("DELETE FROM term_stats WHERE character_id=?1 AND term=?2",params![character_id.as_str(),term])?;
        } else {
            connection.execute(
                "UPDATE term_stats SET df=?3 WHERE character_id=?1 AND term=?2",
                params![character_id.as_str(),term,df],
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
    let delta_count = (if new_len.is_some() { 1_i64 } else { 0_i64 }) - (if old_len.is_some() { 1_i64 } else { 0_i64 });
    let delta_len = new_len.unwrap_or(0) - old_len.unwrap_or(0);
    let current_count: i64 = connection.query_row(
        "SELECT value FROM meta WHERE key='doc_count'", [], |row| row.get::<_, String>(0),
    )?.parse().map_err(|_| MemoryError::CorruptDatabase("invalid document count metadata".to_owned()))?;
    let current_len: i64 = connection.query_row(
        "SELECT value FROM meta WHERE key='total_doc_len'", [], |row| row.get::<_, String>(0),
    )?.parse().map_err(|_| MemoryError::CorruptDatabase("invalid document length metadata".to_owned()))?;
    let next_count = current_count.checked_add(delta_count).filter(|value| *value >= 0)
        .ok_or_else(|| MemoryError::CorruptDatabase("document count metadata underflow".to_owned()))?;
    let next_len = current_len.checked_add(delta_len).filter(|value| *value >= 0)
        .ok_or_else(|| MemoryError::CorruptDatabase("document length metadata underflow".to_owned()))?;
    connection.execute("UPDATE meta SET value=?1 WHERE key='doc_count'",params![next_count.to_string()])?;
    connection.execute("UPDATE meta SET value=?1 WHERE key='total_doc_len'",params![next_len.to_string()])?;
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
            legacy: false,
            origin_key: Some("index-test:stable".to_owned()),
        }
    }

    #[test]
    fn postings_follow_create_update_delete_and_character_scope() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("kira-index-test-{nonce}"));
        let kira = CharacterId::new("kira").unwrap();
        let ren = CharacterId::new("ren").unwrap();
        let kira_store = MemoryStore::open(&root, &kira).unwrap();
        let ren_store = MemoryStore::open(&root, &ren).unwrap();

        let created = kira_store.create_fact(
            &kira, &draft("کاربر درباره سفر و اضطراب صحبت کرد","سفر و اضطراب"), 1
        ).unwrap();
        let first = kira_store.retrieve(&kira,"سفر اضطراب",6,2,DEFAULT_TERM_DF_CAP).unwrap();
        assert!(first.iter().any(|item| item.id == created.id.as_str()));
        assert!(ren_store.retrieve(&ren,"سفر اضطراب",6,2,DEFAULT_TERM_DF_CAP).unwrap().is_empty());

        let changed = draft("کاربر درباره گرافیک و بازی صحبت کرد","گرافیک و بازی");
        kira_store.update_fact(&kira,&created.id,&changed,3).unwrap();
        assert!(kira_store.retrieve(&kira,"سفر اضطراب",6,4,DEFAULT_TERM_DF_CAP).unwrap().is_empty());
        assert!(kira_store.retrieve(&kira,"گرافیک بازی",6,4,DEFAULT_TERM_DF_CAP).unwrap()
            .iter().any(|item| item.id == created.id.as_str()));

        assert!(kira_store.delete_fact(&kira,&created.id).unwrap());
        assert!(kira_store.retrieve(&kira,"گرافیک بازی",6,5,DEFAULT_TERM_DF_CAP).unwrap().is_empty());

        drop(kira_store);
        drop(ren_store);
        std::fs::remove_dir_all(root).unwrap();
    }
}
