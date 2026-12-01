use super::*;

pub(in crate::store) fn map_fact(row: &rusqlite::Row<'_>) -> rusqlite::Result<FactRecord> {
    let id: String = row.get(0)?;
    let character_id: String = row.get(1)?;
    let scoped_character =
        CharacterId::new(character_id.clone()).map_err(|_| rusqlite::Error::InvalidQuery)?;
    let encoded_supersedes: String = row.get(12)?;
    let superseded_ids: Vec<String> =
        serde_json::from_str(&encoded_supersedes).map_err(|_| rusqlite::Error::InvalidQuery)?;
    let supersedes = superseded_ids
        .into_iter()
        .map(|value| {
            FactId::parse(&scoped_character, value)
                .map(|fact_id| fact_id.to_string())
                .map_err(|_| rusqlite::Error::InvalidQuery)
        })
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(FactRecord {
        id: FactId::parse(&scoped_character, id).map_err(|_| rusqlite::Error::InvalidQuery)?,
        character_id,
        subject: row.get(2)?,
        predicate: row.get(3)?,
        value: row.get(4)?,
        text: row.get(5)?,
        category: row.get(6)?,
        status: row.get(7)?,
        tier: row.get(8)?,
        source_kind: row.get(9)?,
        valid_from: row.get(10)?,
        valid_to: row.get(11)?,
        supersedes,
        origin_key: row.get(13)?,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
    })
}

pub(in crate::store) const FACT_SELECT: &str = "SELECT id, character_id, subject, predicate, value, text, category, status, tier, source_kind, valid_from, valid_to, supersedes, origin_key, created_at, updated_at FROM facts";

pub(crate) fn query_fact(
    connection: &Connection,
    character_id: &CharacterId,
    fact_id: &FactId,
) -> Result<Option<FactRecord>, MemoryError> {
    Ok(connection
        .query_row(
            &format!("{FACT_SELECT} WHERE character_id=?1 AND id=?2"),
            params![character_id.as_str(), fact_id.as_str()],
            map_fact,
        )
        .optional()?)
}

pub(crate) fn query_fact_by_origin(
    connection: &Connection,
    character_id: &CharacterId,
    origin_key: &str,
) -> Result<Option<FactRecord>, MemoryError> {
    Ok(connection
        .query_row(
            &format!("{FACT_SELECT} WHERE character_id=?1 AND origin_key=?2"),
            params![character_id.as_str(), origin_key],
            map_fact,
        )
        .optional()?)
}

pub(crate) fn insert_fact(
    transaction: &Transaction<'_>,
    character_id: &CharacterId,
    id: &FactId,
    draft: &FactDraft,
    now: i64,
) -> Result<(), MemoryError> {
    let supersedes = serde_json::to_string(&draft.supersedes)?;
    transaction.execute(
        "INSERT INTO facts(id, character_id, subject, predicate, value, text, category, status, tier, source_kind, valid_from, valid_to, supersedes, origin_key, created_at, updated_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?15)",
        params![
            id.as_str(), character_id.as_str(), draft.subject, draft.predicate,
            draft.value, draft.text, draft.category, draft.status, draft.tier,
            draft.source_kind, draft.valid_from, draft.valid_to,
            supersedes,
            draft.origin_key, now
        ],
    )?;
    crate::index::refresh_fact(transaction, character_id, id.as_str())?;
    Ok(())
}

pub(crate) fn validate_supersedes(
    connection: &Connection,
    character_id: &CharacterId,
    supersedes: &[FactId],
    current_fact: Option<&FactId>,
) -> Result<(), MemoryError> {
    let mut seen = HashSet::new();
    for superseded in supersedes {
        if current_fact.is_some_and(|current| current == superseded)
            || !seen.insert(superseded.as_str())
        {
            return Err(MemoryError::InvalidInput(
                "supersession references must be unique and non-self",
            ));
        }
        let exists: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM facts WHERE character_id=?1 AND id=?2)",
            params![character_id.as_str(), superseded.as_str()],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(MemoryError::FactNotFound(superseded.to_string()));
        }
    }
    Ok(())
}

pub(in crate::store) fn valid_day_key(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
}

pub(in crate::store) fn validate_fact_draft(draft: &FactDraft) -> Result<(), MemoryError> {
    if draft.subject.trim().is_empty()
        || draft.predicate.trim().is_empty()
        || draft.value.trim().is_empty()
        || draft.text.trim().is_empty()
        || draft.source_kind.trim().is_empty()
    {
        return Err(MemoryError::InvalidInput("fact fields must be non-empty"));
    }
    if !matches!(
        draft.category.as_str(),
        "permanent" | "temporary" | "event" | "unverified"
    ) {
        return Err(MemoryError::InvalidInput("unsupported fact category"));
    }
    if !matches!(
        draft.status.as_str(),
        "active" | "superseded" | "uncertain" | "retracted"
    ) {
        return Err(MemoryError::InvalidInput("unsupported fact status"));
    }
    if !matches!(draft.tier.as_str(), "active" | "archive") {
        return Err(MemoryError::InvalidInput("unsupported fact tier"));
    }
    if draft.valid_from < 0 || draft.valid_to.is_some_and(|end| end < 0) {
        return Err(MemoryError::InvalidInput(
            "fact validity timestamps must be non-negative",
        ));
    }
    if draft
        .origin_key
        .as_ref()
        .is_some_and(|key| key.trim().is_empty())
    {
        return Err(MemoryError::InvalidInput(
            "origin key must be non-empty when supplied",
        ));
    }
    Ok(())
}
