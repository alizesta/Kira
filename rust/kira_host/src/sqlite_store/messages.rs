//! Message and turn persistence: append, rewind/replace transactions, recent history.
#[allow(unused_imports)]
use super::*;

impl SqliteChatStore {
    pub(super) fn insert(
        &self,
        character: &str,
        conversation: &str,
        role: &str,
        text: &str,
        turn: Option<&str>,
    ) -> Result<u64, String> {
        if !["user", "assistant", "system"].contains(&role) {
            return Err("invalid role".into());
        }
        self.create_conversation(character, conversation, "", &json!({}))?;
        let con = self.con();
        con.execute(
            "INSERT INTO messages(role, content, created_at, character_id, conversation_id, metadata, status) VALUES (?, ?, datetime('now'), ?, ?, ?, 'complete')",
            params![
                role,
                text,
                character,
                conversation,
                turn.map_or_else(|| "{}".to_owned(), |t| json!({"turn_id": t}).to_string())
            ],
        )
        .map_err(e)?;
        con.execute(
            "UPDATE conversations SET updated_at=datetime('now') WHERE id=?",
            [conversation],
        )
        .map_err(e)?;
        let id = con.last_insert_rowid() as u64;
        if role == "user" {
            if let Some(title) = topic_title(text) {
                // Only a placeholder is replaced; a name the owner chose stays.
                con.execute(
                    "UPDATE conversations SET title=? WHERE id=? AND title IN ('', 'New chat', 'New Chat', 'New conversation', 'گفتگوی تازه', 'گفتگوی جدید')",
                    params![title, conversation],
                )
                .map_err(e)?;
            }
        }
        Ok(id)
    }


}

impl ChatStore for SqliteChatStore {
    fn append(
        &self,
        character: &str,
        conversation: &str,
        role: &str,
        text: &str,
    ) -> Result<u64, String> {
        kira_app::telemetry_runtime::measure_result("chat_store", "append", None, Vec::new(), || {
            self.insert(character, conversation, role, text, None)
        })
    }

    fn append_turn(
        &self,
        character: &str,
        conversation: &str,
        role: &str,
        text: &str,
        turn: &str,
    ) -> Result<u64, String> {
        kira_app::telemetry_runtime::measure_result("chat_store", "append_turn", None, Vec::new(), || {
            self.insert(character, conversation, role, text, Some(turn))
        })
    }

    fn rewind_turn(
        &self,
        character: &str,
        conversation: &str,
        turn: &str,
    ) -> Result<Option<String>, String> {
        let (original, _) = self.rewind_turn_with_deleted_ids(character, conversation, turn)?;
        Ok(original)
    }

    fn rewind_turn_with_deleted_ids(
        &self,
        character: &str,
        conversation: &str,
        turn: &str,
    ) -> Result<(Option<String>, Vec<u64>), String> {
        let mut con = self.con();
        let tx = con.transaction().map_err(e)?;
        let owner: Option<String> = tx
            .query_row(
                "SELECT character_id FROM conversations WHERE id=?",
                [conversation],
                |row| row.get(0),
            )
            .optional()
            .map_err(e)?;
        if owner.as_deref() != Some(character) {
            return Err("unknown conversation".into());
        }
        let first: Option<i64> = tx
            .query_row(
                "SELECT MIN(id) FROM messages WHERE character_id=? AND conversation_id=? AND json_valid(metadata) AND json_extract(metadata,'$.turn_id')=?",
                params![character, conversation, turn],
                |row| row.get(0),
            )
            .map_err(e)?;
        let Some(first) = first else {
            return Err("unknown turn".into());
        };
        let original: Option<String> = tx
            .query_row(
                "SELECT content FROM messages WHERE character_id=? AND conversation_id=? AND role='user' AND json_valid(metadata) AND json_extract(metadata,'$.turn_id')=? ORDER BY id ASC LIMIT 1",
                params![character, conversation, turn],
                |row| row.get(0),
            )
            .optional()
            .map_err(e)?;
        let deleted_ids = {
            let mut statement = tx
                .prepare("SELECT id FROM messages WHERE character_id=? AND conversation_id=? AND id>=? ORDER BY id")
                .map_err(e)?;
            let rows = statement
                .query_map(params![character, conversation, first], |row| row.get::<_, i64>(0))
                .map_err(e)?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(e)?
                .into_iter()
                .map(|id| u64::try_from(id).map_err(|_| "invalid chat message ID".to_owned()))
                .collect::<Result<Vec<_>, _>>()?
        };
        let deleted_count = tx
            .execute(
                "DELETE FROM messages WHERE character_id=? AND conversation_id=? AND id>=?",
                params![character, conversation, first],
            )
            .map_err(e)?;
        if deleted_count != deleted_ids.len() {
            return Err("chat rewind deleted-message count changed inside transaction".into());
        }
        tx.commit().map_err(e)?;
        Ok((original, deleted_ids))
    }

    fn rewind_message_ids(
        &self,
        character: &str,
        conversation: &str,
        turn: &str,
    ) -> Result<Vec<u64>, String> {
        if !self.owns(character, conversation)? {
            return Err("unknown conversation".into());
        }
        let con = self.con();
        let first: Option<i64> = con
            .query_row(
                "SELECT MIN(id) FROM messages WHERE character_id=? AND conversation_id=? AND json_valid(metadata) AND json_extract(metadata,'$.turn_id')=?",
                params![character, conversation, turn],
                |r| r.get(0),
            )
            .map_err(e)?;
        let Some(first) = first else {
            return Err("unknown turn".into());
        };
        let mut statement = con
            .prepare("SELECT id FROM messages WHERE character_id=? AND conversation_id=? AND id>=? ORDER BY id")
            .map_err(e)?;
        let ids = statement
            .query_map(params![character, conversation, first], |r| r.get::<_, i64>(0))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(ids.into_iter().filter_map(|id| u64::try_from(id).ok()).collect())
    }

    fn replace_turn(
        &self,
        character: &str,
        conversation: &str,
        turn: &str,
        new_text: &str,
        new_turn_id: &str,
        allow_empty: bool,
    ) -> Result<(String, u64), String> {
        let (replacement, id, _) = self.replace_turn_with_deleted_ids(
            character,
            conversation,
            turn,
            new_text,
            new_turn_id,
            allow_empty,
        )?;
        Ok((replacement, id))
    }

    fn replace_turn_with_deleted_ids(
        &self,
        character: &str,
        conversation: &str,
        turn: &str,
        new_text: &str,
        new_turn_id: &str,
        allow_empty: bool,
    ) -> Result<(String, u64, Vec<u64>), String> {
        // Rewind, exact deleted-ID capture and replacement append share one transaction.
        let mut con = self.con();
        let tx = con.transaction().map_err(e)?;
        let owner: Option<String> = tx
            .query_row(
                "SELECT character_id FROM conversations WHERE id=?",
                [conversation],
                |row| row.get(0),
            )
            .optional()
            .map_err(e)?;
        if owner.as_deref() != Some(character) {
            return Err("unknown conversation".into());
        }
        let first: Option<i64> = tx
            .query_row(
                "SELECT MIN(id) FROM messages WHERE character_id=? AND conversation_id=? AND json_valid(metadata) AND json_extract(metadata,'$.turn_id')=?",
                params![character, conversation, turn],
                |row| row.get(0),
            )
            .map_err(e)?;
        let Some(first) = first else {
            return Err("unknown turn".into());
        };
        let original: Option<String> = tx
            .query_row(
                "SELECT content FROM messages WHERE character_id=? AND conversation_id=? AND role='user' AND json_valid(metadata) AND json_extract(metadata,'$.turn_id')=? ORDER BY id ASC LIMIT 1",
                params![character, conversation, turn],
                |row| row.get(0),
            )
            .optional()
            .map_err(e)?;
        let replacement = if new_text.trim().is_empty() {
            original.unwrap_or_default()
        } else {
            new_text.to_owned()
        };
        if replacement.trim().is_empty() && !allow_empty {
            return Err("unknown turn".into());
        }
        let deleted_ids = {
            let mut statement = tx
                .prepare("SELECT id FROM messages WHERE character_id=? AND conversation_id=? AND id>=? ORDER BY id")
                .map_err(e)?;
            let rows = statement
                .query_map(params![character, conversation, first], |row| row.get::<_, i64>(0))
                .map_err(e)?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(e)?
                .into_iter()
                .map(|id| u64::try_from(id).map_err(|_| "invalid chat message ID".to_owned()))
                .collect::<Result<Vec<_>, _>>()?
        };
        let deleted_count = tx
            .execute(
                "DELETE FROM messages WHERE character_id=? AND conversation_id=? AND id>=?",
                params![character, conversation, first],
            )
            .map_err(e)?;
        if deleted_count != deleted_ids.len() {
            return Err("chat replace deleted-message count changed inside transaction".into());
        }
        tx.execute(
            "INSERT INTO messages(role, content, created_at, character_id, conversation_id, metadata, status) VALUES ('user', ?, datetime('now'), ?, ?, ?, 'complete')",
            params![replacement, character, conversation, json!({"turn_id": new_turn_id}).to_string()],
        )
        .map_err(e)?;
        let id = u64::try_from(tx.last_insert_rowid()).map_err(|_| "invalid replacement message ID".to_owned())?;
        tx.execute(
            "UPDATE conversations SET updated_at=datetime('now') WHERE id=? AND character_id=?",
            params![conversation, character],
        )
        .map_err(e)?;
        tx.commit().map_err(e)?;
        Ok((replacement, id, deleted_ids))
    }

    fn summary_chunk(
        &self,
        character: &str,
        after_id: u64,
        keep: usize,
        chunk: usize,
    ) -> Result<Vec<(u64, String, String)>, String> {
        let needed = keep.saturating_add(chunk);
        let con = self.con();
        let mut statement = con
            .prepare(
                "SELECT id, role, content FROM messages WHERE character_id=? AND id>? AND status='complete'
                 AND role IN ('user','assistant') ORDER BY id LIMIT ?",
            )
            .map_err(e)?;
        let mut rows = statement
            .query_map(params![character, after_id as i64, needed as i64], |row| {
                Ok((row.get::<_, i64>(0)? as u64, row.get(1)?, row.get(2)?))
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        if rows.len() < needed {
            return Ok(Vec::new());
        }
        rows.truncate(chunk);
        Ok(rows)
    }

    fn recent(
        &self,
        character: &str,
        conversation: &str,
        limit: usize,
    ) -> Result<Vec<Message>, String> {
        let v = kira_app::telemetry_runtime::measure_result("chat_store", "recent", None, Vec::new(), || -> Result<Vec<Value>, String> {
            if !self.owns(character, conversation)? {
                return Ok(Vec::new());
            }
            let con = self.con();
            let checkpoint: Option<(i64, String)> = con
                .query_row(
                    "SELECT id, content FROM messages WHERE character_id=? AND conversation_id=? AND role='system' AND content LIKE '[KIRA_SESSION_COMPACTED %' ORDER BY id DESC LIMIT 1",
                    params![character, conversation],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(e)?;
            let (after_id, mut rows) = if let Some((id, content)) = checkpoint {
                let summary = content
                    .split_once('\n')
                    .map(|(_, summary)| summary.to_owned())
                    .unwrap_or_default();
                let mut rows = vec![json!({"role":"assistant","content":summary})];
                // Auto compaction runs after the turn's question is saved but leaves it out of
                // the summary, so keep it or its reply would later stand without a question.
                let pending: Option<(String, String)> = con
                    .query_row(
                        "SELECT role, content FROM messages WHERE character_id=? AND conversation_id=? AND id<? ORDER BY id DESC LIMIT 1",
                        params![character, conversation, id],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()
                    .map_err(e)?;
                if let Some((role, content)) = pending.filter(|(role, _)| role == "user") {
                    rows.push(json!({"role": role, "content": content}));
                }
                (id, rows)
            } else {
                (0, Vec::new())
            };
            let mut statement = con
                .prepare("SELECT role, content FROM (SELECT id, role, content FROM messages WHERE character_id=? AND conversation_id=? AND id>? ORDER BY id DESC LIMIT ?) ORDER BY id ASC")
                .map_err(e)?;
            let message_rows = statement
                .query_map(
                    params![character, conversation, after_id, limit.clamp(1, 100_000) as i64],
                    |row| Ok(json!({"role": row.get::<_, String>(0)?, "content": row.get::<_, String>(1)?})),
                )
                .map_err(e)?;
            rows.extend(message_rows.collect::<Result<Vec<_>, _>>().map_err(e)?);
            Ok(rows)
        })?;
        Ok(v.iter()
            .filter_map(|m| Some(Message::new(m["role"].as_str()?, m["content"].as_str()?)))
            .collect())
    }
}

/// A short tab title from the owner's message; greetings and commands are too little to name a chat.
pub(super) fn topic_title(text: &str) -> Option<String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() < 8 || line.starts_with('/') {
        return None;
    }
    let mut title: String = line.chars().take(40).collect();
    if line.chars().count() > 40 {
        if let Some(space) = title.rfind(' ').filter(|space| *space > 20) {
            title.truncate(space);
        }
        title.push('…');
    }
    Some(title)
}

#[cfg(test)]
mod topic_title_tests {
    use super::*;

    #[test]
    fn greetings_and_commands_do_not_name_a_tab() {
        assert_eq!(topic_title("سلام"), None);
        assert_eq!(topic_title("/compact now"), None);
        assert_eq!(topic_title("برنامهٔ   سفر شیراز").as_deref(), Some("برنامهٔ سفر شیراز"));
        assert!(topic_title(&"کلمه ".repeat(20)).unwrap().ends_with('…'));
    }
}
