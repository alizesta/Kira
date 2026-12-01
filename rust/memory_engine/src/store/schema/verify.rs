use super::*;

pub(in crate::store) fn verify_integrity(connection: &Connection) -> Result<(), MemoryError> {
    kira_core::sqlite::verify_integrity(connection)?;
    Ok(())
}

pub(in crate::store) fn verify_identity(
    connection: &Connection,
    character_id: &CharacterId,
) -> Result<(), MemoryError> {
    kira_core::sqlite::verify_character_scope(connection, character_id)?;
    let contract = kira_core::sqlite::SchemaContract {
        supported_version: SCHEMA_VERSION,
        required_tables_at_current: &[
            "postings",
            "doc_stats",
            "term_stats",
            "vectors",
            "embedding_indexes",
            "pending_vectors",
        ],
        non_negative_meta_keys_at_current: &["doc_count", "total_doc_len", "vector_count"],
    };
    let version = kira_core::sqlite::verify_schema_contract(connection, &contract)?;
    if version == SCHEMA_VERSION {
        let actual_doc_count: i64 = connection.query_row(
            "SELECT COUNT(*) FROM doc_stats WHERE character_id=?1",
            params![character_id.as_str()],
            |row| row.get(0),
        )?;
        let actual_total_doc_len: i64 = connection.query_row(
            "SELECT COALESCE(SUM(len),0) FROM doc_stats WHERE character_id=?1",
            params![character_id.as_str()],
            |row| row.get(0),
        )?;
        let actual_vector_count: i64 = connection.query_row(
            "SELECT COUNT(*) FROM vectors WHERE character_id=?1",
            params![character_id.as_str()],
            |row| row.get(0),
        )?;
        let stored_doc_count: i64 = connection
            .query_row("SELECT value FROM meta WHERE key='doc_count'", [], |row| {
                row.get::<_, String>(0)
            })?
            .parse()
            .map_err(|_| {
                MemoryError::CorruptDatabase("invalid document count metadata".to_owned())
            })?;
        let stored_total_doc_len: i64 = connection
            .query_row(
                "SELECT value FROM meta WHERE key='total_doc_len'",
                [],
                |row| row.get::<_, String>(0),
            )?
            .parse()
            .map_err(|_| {
                MemoryError::CorruptDatabase("invalid document length metadata".to_owned())
            })?;
        let stored_vector_count: i64 = connection
            .query_row(
                "SELECT value FROM meta WHERE key='vector_count'",
                [],
                |row| row.get::<_, String>(0),
            )?
            .parse()
            .map_err(|_| {
                MemoryError::CorruptDatabase("invalid vector count metadata".to_owned())
            })?;
        if stored_doc_count != actual_doc_count
            || stored_total_doc_len != actual_total_doc_len
            || stored_vector_count != actual_vector_count
        {
            return Err(MemoryError::CorruptDatabase(
                "retrieval counters do not match their derived index rows".to_owned(),
            ));
        }
    }
    Ok(())
}
