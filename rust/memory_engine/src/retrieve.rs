//! Candidate-only lexical retrieval, pinned identity and recency annotations.
use crate::{
    index::{BM25_B, BM25_K1},
    text, CharacterId, MemoryError,
};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};

pub const DEFAULT_TOP_K: usize = 6;
pub const PINNED_MAX: usize = 3;
pub const MIN_BM25_RATIO: f64 = 0.35;
pub const UNCERTAIN_WEIGHT: f64 = 0.7;
pub const RRF_K: f64 = 60.0;
pub const EARLIER_VALUE_WINDOW_SECONDS: i64 = 14 * 86_400;
/// Maximum postings expanded for one query feature. More common features are skipped
/// to bound query work; this may omit matches driven only by extremely common trigrams.
pub const DEFAULT_TERM_DF_CAP: usize = 2_000;

#[derive(Clone, Debug, PartialEq)]
pub struct RetrievedFact {
    pub id: String,
    pub subject: String,
    pub predicate: String,
    pub value: String,
    pub text: String,
    pub category: String,
    pub status: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub pinned: bool,
    pub earlier_value: Option<String>,
    pub score: f64,
}

#[derive(Clone, Debug)]
struct Candidate {
    id: String,
    subject: String,
    predicate: String,
    value: String,
    text: String,
    category: String,
    status: String,
    created_at: i64,
    updated_at: i64,
    len: usize,
}

pub fn retrieve_lexical(
    connection: &Connection,
    character_id: &CharacterId,
    query: &str,
    limit: usize,
    now: i64,
    term_df_cap: usize,
) -> Result<Vec<RetrievedFact>, MemoryError> {
    let query = query.chars().take(500).collect::<String>();
    if now < 0 {
        return Ok(Vec::new());
    }
    if !text::needs_recall(&query) {
        return pinned_only(connection, character_id, limit, now);
    }
    let mut features = text::query_tokens(&query);
    features.sort_unstable();
    features.dedup();
    if features.is_empty() {
        return pinned_only(connection, character_id, limit, now);
    }

    let doc_count: i64 = connection
        .query_row("SELECT value FROM meta WHERE key='doc_count'", [], |row| {
            row.get::<_, String>(0)
        })?
        .parse()
        .map_err(|_| MemoryError::CorruptDatabase("invalid document count metadata".to_owned()))?;
    if doc_count < 0 {
        return Err(MemoryError::CorruptDatabase(
            "negative document count metadata".to_owned(),
        ));
    }
    if doc_count == 0 {
        return pinned_only(connection, character_id, limit, now);
    }
    let total_len: i64 = connection
        .query_row(
            "SELECT value FROM meta WHERE key='total_doc_len'",
            [],
            |row| row.get::<_, String>(0),
        )?
        .parse()
        .map_err(|_| MemoryError::CorruptDatabase("invalid document length metadata".to_owned()))?;
    if total_len < 0 {
        return Err(MemoryError::CorruptDatabase(
            "negative total document length metadata".to_owned(),
        ));
    }
    let average_len = (total_len as f64 / doc_count as f64).max(1.0);

    let effective_df_cap = if term_df_cap == 0 {
        DEFAULT_TERM_DF_CAP
    } else {
        term_df_cap
    };
    let mut term_data = Vec::new();
    let mut candidate_tf: HashMap<String, HashMap<String, i64>> = HashMap::new();
    for term in &features {
        let df: i64 = connection
            .query_row(
                "SELECT df FROM term_stats WHERE character_id=?1 AND term=?2",
                params![character_id.as_str(), term],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0);
        if df <= 0 || df as usize > effective_df_cap.max(1) {
            continue;
        }
        let mut statement = connection.prepare(
            "SELECT fact_id,tf FROM postings WHERE character_id=?1 AND term=?2 ORDER BY tf DESC,fact_id LIMIT ?3",
        )?;
        let rows = statement.query_map(
            params![character_id.as_str(), term, effective_df_cap.max(1) as i64],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
        )?;
        for row in rows {
            let (fact_id, tf) = row?;
            candidate_tf
                .entry(fact_id)
                .or_default()
                .insert(term.as_str().to_owned(), tf);
        }
        term_data.push((term.as_str().to_owned(), df as f64));
    }
    if candidate_tf.is_empty() {
        return pinned_only(connection, character_id, limit, now);
    }

    let candidate_ids: Vec<String> = candidate_tf.keys().cloned().collect();
    let mut candidate_rows: HashMap<String, (Candidate, Option<i64>, String)> = HashMap::new();
    for chunk in candidate_ids.chunks(400) {
        let placeholders = (0..chunk.len())
            .map(|index| format!("?{}", index + 3))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT f.id,f.subject,f.predicate,f.value,f.text,f.category,f.status,f.created_at,f.updated_at,d.len,f.valid_to,f.tier
             FROM facts f JOIN doc_stats d ON d.character_id=f.character_id AND d.fact_id=f.id
             WHERE f.character_id=?1 AND f.valid_from<=?2 AND f.id IN ({placeholders})"
        );
        let mut values: Vec<rusqlite::types::Value> = Vec::with_capacity(chunk.len() + 2);
        values.push(character_id.as_str().to_owned().into());
        values.push(now.into());
        values.extend(chunk.iter().cloned().map(Into::into));
        let mut statement = connection.prepare(&sql)?;
        let rows = statement.query_map(rusqlite::params_from_iter(values), |row| {
            Ok((
                Candidate {
                    id: row.get(0)?,
                    subject: row.get(1)?,
                    predicate: row.get(2)?,
                    value: row.get(3)?,
                    text: row.get(4)?,
                    category: row.get(5)?,
                    status: row.get(6)?,
                    created_at: row.get(7)?,
                    updated_at: row.get(8)?,
                    len: row.get::<_, i64>(9)?.max(0) as usize,
                },
                row.get::<_, Option<i64>>(10)?,
                row.get::<_, String>(11)?,
            ))
        })?;
        for row in rows {
            let (candidate, valid_to, tier) = row?;
            candidate_rows.insert(candidate.id.clone(), (candidate, valid_to, tier));
        }
    }

    let mut uncertain_pairs = HashSet::<(String, String)>::new();
    let mut earlier_pairs = HashSet::<(String, String)>::new();
    for (candidate, _, tier) in candidate_rows.values() {
        if tier != "active" || !is_single_valued(&candidate.predicate) {
            continue;
        }
        let pair = (candidate.subject.clone(), candidate.predicate.clone());
        if candidate.status == "uncertain" {
            uncertain_pairs.insert(pair.clone());
        }
        if now.saturating_sub(candidate.created_at) < EARLIER_VALUE_WINDOW_SECONDS {
            earlier_pairs.insert(pair);
        }
    }

    let mut certain_pairs = HashSet::<(String, String)>::new();
    for chunk in uncertain_pairs.iter().collect::<Vec<_>>().chunks(200) {
        let pairs = chunk
            .iter()
            .enumerate()
            .map(|(index, _)| format!("(?{},?{})", index * 2 + 3, index * 2 + 4))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT DISTINCT subject,predicate FROM facts
             WHERE character_id=?1 AND status='active' AND tier='active'
             AND valid_from<=?2 AND (valid_to IS NULL OR valid_to>?2) AND (subject,predicate) IN ({pairs})"
        );
        let mut values: Vec<rusqlite::types::Value> =
            vec![character_id.as_str().to_owned().into(), now.into()];
        for pair in chunk {
            values.push(pair.0.as_str().to_owned().into());
            values.push(pair.1.as_str().to_owned().into());
        }
        let mut statement = connection.prepare(&sql)?;
        let rows = statement.query_map(rusqlite::params_from_iter(values), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            certain_pairs.insert(row?);
        }
    }

    let mut earlier_values = HashMap::<(String, String), String>::new();
    for chunk in earlier_pairs.iter().collect::<Vec<_>>().chunks(200) {
        let pairs = chunk
            .iter()
            .enumerate()
            .map(|(index, _)| format!("(?{},?{})", index * 2 + 3, index * 2 + 4))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT subject,predicate,value FROM facts
             WHERE character_id=?1 AND status='superseded' AND updated_at>?2
             AND (subject,predicate) IN ({pairs}) ORDER BY updated_at DESC"
        );
        let mut values: Vec<rusqlite::types::Value> = vec![
            character_id.as_str().to_owned().into(),
            now.saturating_sub(EARLIER_VALUE_WINDOW_SECONDS).into(),
        ];
        for pair in chunk {
            values.push(pair.0.as_str().to_owned().into());
            values.push(pair.1.as_str().to_owned().into());
        }
        let mut statement = connection.prepare(&sql)?;
        let rows = statement.query_map(rusqlite::params_from_iter(values), |row| {
            Ok((
                (row.get::<_, String>(0)?, row.get::<_, String>(1)?),
                row.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (pair, value) = row?;
            earlier_values.entry(pair).or_insert(value);
        }
    }

    let mut scored = Vec::new();
    for (fact_id, frequencies) in candidate_tf {
        let Some((candidate, valid_to, tier)) = candidate_rows.remove(&fact_id) else {
            continue;
        };
        if tier != "active" || valid_to.is_some_and(|expiry| expiry <= now) {
            continue;
        }
        let mut score = 0.0;
        for (term, df) in &term_data {
            let Some(tf) = frequencies.get(term) else {
                continue;
            };
            let frequency = *tf as f64;
            let inverse = (1.0 + (doc_count as f64 - df + 0.5) / (df + 0.5)).ln();
            score += inverse * frequency * (BM25_K1 + 1.0)
                / (frequency
                    + BM25_K1 * (1.0 - BM25_B + BM25_B * candidate.len as f64 / average_len));
        }
        if score > 0.0 {
            scored.push((candidate, score));
        }
    }
    scored.sort_by(|left, right| {
        right
            .1
            .total_cmp(&left.1)
            .then_with(|| left.0.id.cmp(&right.0.id))
    });
    let best = scored.first().map(|item| item.1).unwrap_or(0.0);
    scored.retain(|item| item.1 >= best * MIN_BM25_RATIO);
    scored.truncate(limit.max(1).saturating_mul(2));

    let mut output = pinned_only(connection, character_id, limit, now)?;
    let output_limit = limit.max(1).saturating_add(output.len());
    let mut seen: HashSet<String> = output.iter().map(|item| item.id.clone()).collect();
    for (candidate, mut score) in scored {
        let pair = (candidate.subject.clone(), candidate.predicate.clone());
        if candidate.status == "uncertain" && certain_pairs.contains(&pair) {
            continue;
        }
        if candidate.status == "uncertain" {
            score *= UNCERTAIN_WEIGHT;
        }
        if !seen.insert(candidate.id.clone()) {
            continue;
        }
        let earlier = earlier_values.get(&pair).cloned();
        output.push(RetrievedFact {
            id: candidate.id,
            subject: candidate.subject,
            predicate: candidate.predicate,
            value: candidate.value,
            text: candidate.text,
            category: candidate.category,
            status: candidate.status,
            created_at: candidate.created_at,
            updated_at: candidate.updated_at,
            pinned: false,
            earlier_value: earlier,
            score,
        });
        if output.len() >= output_limit {
            break;
        }
    }
    Ok(output)
}

fn pinned_only(
    connection: &Connection,
    character_id: &CharacterId,
    _limit: usize,
    now: i64,
) -> Result<Vec<RetrievedFact>, MemoryError> {
    let mut statement = connection.prepare(
        "SELECT id,subject,predicate,value,text,category,status,created_at,updated_at,valid_to
         FROM facts WHERE character_id=?1 AND tier='active' AND status='active'
         AND predicate IN ('name','nick','pref_len') AND valid_from<=?2 AND (valid_to IS NULL OR valid_to>?2)
         ORDER BY created_at DESC,id LIMIT ?3",
    )?;
    let rows = statement.query_map(
        params![character_id.as_str(), now, PINNED_MAX as i64],
        |row| {
            Ok(RetrievedFact {
                id: row.get(0)?,
                subject: row.get(1)?,
                predicate: row.get(2)?,
                value: row.get(3)?,
                text: row.get(4)?,
                category: row.get(5)?,
                status: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
                pinned: true,
                earlier_value: None,
                score: 0.0,
            })
        },
    )?;
    let mut values = Vec::new();
    for row in rows {
        values.push(row?);
    }
    Ok(values)
}

fn is_single_valued(predicate: &str) -> bool {
    matches!(
        predicate,
        "name" | "age" | "job" | "place" | "nick" | "pref_len"
    )
}

/// Reciprocal-rank fusion; input lists are ordered best-first and scores are deterministic.
pub fn reciprocal_rank_fusion(rankings: &[Vec<String>], k: f64) -> HashMap<String, f64> {
    let mut fused = HashMap::new();
    for ranking in rankings {
        for (position, id) in ranking.iter().enumerate() {
            *fused.entry(id.clone()).or_insert(0.0) += 1.0 / (k.max(1.0) + position as f64 + 1.0);
        }
    }
    fused
}

/// Combine candidate-only BM25 and vector rankings with reciprocal-rank fusion.
/// Vector generation remains outside Rust; this function only consumes a supplied vector.
#[allow(clippy::too_many_arguments)]
pub fn retrieve_hybrid_cached(
    connection: &Connection,
    character_id: &CharacterId,
    query: &str,
    query_vector: Option<&[f32]>,
    model_tag: Option<&str>,
    index_version: u32,
    limit: usize,
    now: i64,
    term_df_cap: usize,
    flat_index_cap: usize,
    cached_index: &mut Option<crate::vectors::FlatVectorIndex>,
) -> Result<Vec<RetrievedFact>, MemoryError> {
    let lexical = retrieve_lexical(connection, character_id, query, limit, now, term_df_cap)?;
    if !text::needs_recall(query) {
        return Ok(lexical);
    }
    let Some(vector) = query_vector else {
        return Ok(lexical);
    };
    let Some(model) = model_tag.filter(|value| !value.trim().is_empty()) else {
        return Ok(lexical);
    };
    if vector.is_empty() || vector.iter().any(|value| !value.is_finite()) {
        return Ok(lexical);
    }

    let contract: Option<(String, i64, i64)> = connection
        .query_row(
            "SELECT model_tag,dim,version FROM embedding_indexes WHERE character_id=?1",
            params![character_id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((stored_model, dimensions, version)) = contract else {
        return Ok(lexical);
    };
    if stored_model != model
        || dimensions != vector.len() as i64
        || version != i64::from(index_version)
    {
        return Ok(lexical);
    }

    let vector_count: i64 = connection
        .query_row(
            "SELECT value FROM meta WHERE key='vector_count'",
            [],
            |row| row.get::<_, String>(0),
        )?
        .parse()
        .map_err(|_| MemoryError::CorruptDatabase("invalid vector count metadata".to_owned()))?;
    if vector_count < 0 {
        return Err(MemoryError::CorruptDatabase(
            "negative vector count metadata".to_owned(),
        ));
    }
    let use_flat_index = vector_count as usize <= flat_index_cap.max(1);
    let mut candidates: HashSet<String> = lexical
        .iter()
        .filter(|item| !item.pinned)
        .map(|item| item.id.clone())
        .collect();
    if !use_flat_index {
        {
            let mut statement = connection.prepare(
                "SELECT id FROM facts WHERE character_id=?1 AND tier='active'
                 AND status IN ('active','uncertain') AND predicate NOT IN ('name','nick','pref_len')
                 AND (valid_to IS NULL OR valid_to>?2)
                 ORDER BY updated_at DESC,id LIMIT 100",
            )?;
            let rows = statement.query_map(params![character_id.as_str(), now], |row| {
                row.get::<_, String>(0)
            })?;
            for row in rows {
                candidates.insert(row?);
            }
        }
        if candidates.is_empty() {
            return Ok(lexical);
        }
    }
    let contract = crate::vectors::VectorContract {
        model_tag: stored_model.clone(),
        dimensions: dimensions as usize,
        index_version,
    };
    let semantic = if use_flat_index {
        let rebuild = cached_index
            .as_ref()
            .is_none_or(|index| index.contract() != &contract);
        if rebuild {
            let mut index = crate::vectors::FlatVectorIndex::new(contract, flat_index_cap.max(1));
            let mut statement = connection.prepare(
                "SELECT fact_id,quantized,scale FROM vectors
                 WHERE character_id=?1 AND model_tag=?2 AND dim=?3",
            )?;
            let rows =
                statement.query_map(params![character_id.as_str(), model, dimensions], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Vec<u8>>(1)?,
                        row.get::<_, f32>(2)?,
                    ))
                })?;
            for row in rows {
                let (id, bytes, scale) = row?;
                if let Some(encoded) = crate::vectors::QuantizedVector::from_bytes(&bytes, scale) {
                    let _ = index.insert(id, encoded);
                }
            }
            *cached_index = Some(index);
        }
        cached_index
            .as_ref()
            .map(|index| index.search(vector, None, limit.max(1).saturating_mul(2)))
            .unwrap_or_default()
    } else {
        let mut index = crate::vectors::FlatVectorIndex::new(contract, flat_index_cap.max(1));
        if !candidates.is_empty() {
            let ids: Vec<&String> = candidates.iter().collect();
            for chunk in ids.chunks(400) {
                let placeholders = (0..chunk.len())
                    .map(|i| format!("?{}", i + 4))
                    .collect::<Vec<_>>()
                    .join(",");
                let sql = format!(
                    "SELECT fact_id,quantized,scale FROM vectors
                     WHERE character_id=?1 AND model_tag=?2 AND dim=?3 AND fact_id IN ({})",
                    placeholders
                );
                let mut statement = connection.prepare(&sql)?;
                let mut values: Vec<rusqlite::types::Value> = Vec::with_capacity(chunk.len() + 3);
                values.push(character_id.as_str().to_owned().into());
                values.push(model.to_owned().into());
                values.push(dimensions.into());
                values.extend(chunk.iter().map(|id| (*id).as_str().to_owned().into()));
                let rows = statement.query_map(rusqlite::params_from_iter(values), |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Vec<u8>>(1)?,
                        row.get::<_, f32>(2)?,
                    ))
                })?;
                for row in rows {
                    let (id, bytes, scale) = row?;
                    if let Some(encoded) =
                        crate::vectors::QuantizedVector::from_bytes(&bytes, scale)
                    {
                        let _ = index.insert(id, encoded);
                    }
                }
            }
        }
        index.search(vector, Some(&candidates), limit.max(1).saturating_mul(2))
    };
    let pinned_ids: HashSet<String> = lexical
        .iter()
        .filter(|item| item.pinned)
        .map(|item| item.id.clone())
        .collect();
    let best = semantic.first().map(|item| item.1).unwrap_or(0.0);
    let semantic_rank: Vec<String> = semantic
        .into_iter()
        .filter(|item| item.1 >= 0.45_f32.max(best - 0.15))
        .filter(|item| !pinned_ids.contains(&item.0))
        .map(|item| item.0)
        .collect();

    let lexical_rank: Vec<String> = lexical
        .iter()
        .filter(|item| !item.pinned)
        .map(|item| item.id.clone())
        .collect();
    let fused = reciprocal_rank_fusion(&[lexical_rank, semantic_rank], RRF_K);
    let mut ranked: Vec<(String, f64)> = fused.into_iter().collect();
    ranked.sort_by(|left, right| {
        right
            .1
            .total_cmp(&left.1)
            .then_with(|| left.0.cmp(&right.0))
    });

    let lexical_by_id: HashMap<String, RetrievedFact> = lexical
        .iter()
        .filter(|item| !item.pinned)
        .cloned()
        .map(|item| (item.id.clone(), item))
        .collect();
    let mut pinned: Vec<RetrievedFact> = lexical.into_iter().filter(|item| item.pinned).collect();
    let output_limit = limit.max(1).saturating_add(pinned.len());

    let semantic_ids: Vec<String> = ranked
        .iter()
        .filter(|(id, _)| !lexical_by_id.contains_key(id))
        .map(|(id, _)| id.clone())
        .collect();
    let mut semantic_rows = HashMap::<String, Candidate>::new();
    for chunk in semantic_ids.chunks(400) {
        let placeholders = (0..chunk.len())
            .map(|index| format!("?{}", index + 3))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT f.id,f.subject,f.predicate,f.value,f.text,f.category,f.status,f.created_at,f.updated_at,
             (SELECT len FROM doc_stats WHERE character_id=f.character_id AND fact_id=f.id)
             FROM facts f WHERE f.character_id=?1 AND f.tier='active'
             AND f.status IN ('active','uncertain') AND f.valid_from<=?2 AND (f.valid_to IS NULL OR f.valid_to>?2)
             AND f.id IN ({placeholders})"
        );
        let mut values: Vec<rusqlite::types::Value> =
            vec![character_id.as_str().to_owned().into(), now.into()];
        values.extend(chunk.iter().cloned().map(Into::into));
        let mut statement = connection.prepare(&sql)?;
        let rows = statement.query_map(rusqlite::params_from_iter(values), |row| {
            Ok(Candidate {
                id: row.get(0)?,
                subject: row.get(1)?,
                predicate: row.get(2)?,
                value: row.get(3)?,
                text: row.get(4)?,
                category: row.get(5)?,
                status: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
                len: row.get::<_, Option<i64>>(9)?.unwrap_or(0).max(0) as usize,
            })
        })?;
        for row in rows {
            let candidate = row?;
            semantic_rows.insert(candidate.id.clone(), candidate);
        }
    }

    let mut uncertain_pairs = HashSet::<(String, String)>::new();
    let mut earlier_pairs = HashSet::<(String, String)>::new();
    for candidate in semantic_rows.values() {
        if !is_single_valued(&candidate.predicate) {
            continue;
        }
        let pair = (candidate.subject.clone(), candidate.predicate.clone());
        if candidate.status == "uncertain" {
            uncertain_pairs.insert(pair.clone());
        }
        if now.saturating_sub(candidate.created_at) < EARLIER_VALUE_WINDOW_SECONDS {
            earlier_pairs.insert(pair);
        }
    }
    let mut certain_pairs = HashSet::<(String, String)>::new();
    for chunk in uncertain_pairs.iter().collect::<Vec<_>>().chunks(200) {
        let pairs = chunk
            .iter()
            .enumerate()
            .map(|(index, _)| format!("(?{},?{})", index * 2 + 3, index * 2 + 4))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT DISTINCT subject,predicate FROM facts WHERE character_id=?1 AND status='active'
             AND tier='active' AND valid_from<=?2 AND (valid_to IS NULL OR valid_to>?2) AND (subject,predicate) IN ({pairs})"
        );
        let mut values: Vec<rusqlite::types::Value> =
            vec![character_id.as_str().to_owned().into(), now.into()];
        for pair in chunk {
            values.push(pair.0.as_str().to_owned().into());
            values.push(pair.1.as_str().to_owned().into());
        }
        let mut statement = connection.prepare(&sql)?;
        let rows = statement.query_map(rusqlite::params_from_iter(values), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            certain_pairs.insert(row?);
        }
    }
    let mut earlier_values = HashMap::<(String, String), String>::new();
    for chunk in earlier_pairs.iter().collect::<Vec<_>>().chunks(200) {
        let pairs = chunk
            .iter()
            .enumerate()
            .map(|(index, _)| format!("(?{},?{})", index * 2 + 3, index * 2 + 4))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT subject,predicate,value FROM facts WHERE character_id=?1 AND status='superseded'
             AND updated_at>?2 AND (subject,predicate) IN ({pairs}) ORDER BY updated_at DESC"
        );
        let mut values: Vec<rusqlite::types::Value> = vec![
            character_id.as_str().to_owned().into(),
            now.saturating_sub(EARLIER_VALUE_WINDOW_SECONDS).into(),
        ];
        for pair in chunk {
            values.push(pair.0.as_str().to_owned().into());
            values.push(pair.1.as_str().to_owned().into());
        }
        let mut statement = connection.prepare(&sql)?;
        let rows = statement.query_map(rusqlite::params_from_iter(values), |row| {
            Ok((
                (row.get::<_, String>(0)?, row.get::<_, String>(1)?),
                row.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (pair, value) = row?;
            earlier_values.entry(pair).or_insert(value);
        }
    }

    let mut output = Vec::new();
    for (id, mut score) in ranked {
        let mut item = if let Some(existing) = lexical_by_id.get(&id) {
            existing.clone()
        } else {
            let Some(candidate) = semantic_rows.remove(&id) else {
                continue;
            };
            let pair = (candidate.subject.clone(), candidate.predicate.clone());
            RetrievedFact {
                id: candidate.id,
                subject: candidate.subject,
                predicate: candidate.predicate,
                value: candidate.value,
                text: candidate.text,
                category: candidate.category,
                status: candidate.status,
                created_at: candidate.created_at,
                updated_at: candidate.updated_at,
                pinned: false,
                earlier_value: earlier_values.get(&pair).cloned(),
                score,
            }
        };
        let pair = (item.subject.clone(), item.predicate.clone());
        if item.status == "uncertain" && is_single_valued(&item.predicate) {
            if certain_pairs.contains(&pair) {
                continue;
            }
            score *= UNCERTAIN_WEIGHT;
        }
        item.score = score;
        output.push(item);
        if output.len() >= output_limit {
            break;
        }
    }
    pinned.extend(output);
    Ok(pinned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reciprocal_rank_fusion_is_deterministic_and_rewards_overlap() {
        let rankings = vec![
            vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
            vec!["b".to_owned(), "d".to_owned(), "a".to_owned()],
        ];
        let fused = reciprocal_rank_fusion(&rankings, RRF_K);
        assert!(fused["b"] > fused["a"]);
        assert!(fused["a"] > fused["c"]);
        assert_eq!(fused.len(), 4);
    }
}
