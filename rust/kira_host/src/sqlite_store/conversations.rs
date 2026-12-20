//! Conversation lifecycle, transcript export and message-page queries.
#[allow(unused_imports)]
use super::*;

impl SqliteChatStore {
    /// Create (or fetch, when `id` is given and owned by the character) a conversation.
    pub fn create_conversation(
        &self,
        character: &str,
        id: &str,
        title: &str,
        metadata: &Value,
    ) -> Result<String, String> {
        let con = self.con();
        let owner: Option<String> = con
            .query_row(
                "SELECT character_id FROM conversations WHERE id=?",
                [id],
                |r| r.get(0),
            )
            .optional()
            .map_err(e)?;
        match owner {
            Some(o) if o != character => Err("conversation belongs to another character".into()),
            Some(_) => Ok(id.to_string()),
            None => {
                con.execute(
                    "INSERT INTO conversations(id, character_id, title, metadata, status, created_at, updated_at) VALUES (?, ?, ?, ?, 'active', datetime('now'), datetime('now'))",
                    params![id, character, title, metadata.to_string()],
                )
                .map_err(e)?;
                Ok(id.to_string())
            }
        }
    }

    pub fn list_conversations(
        &self,
        character: &str,
        statuses: &[String],
    ) -> Result<Vec<Value>, String> {
        let con = self.con();
        let mut st = con.prepare("SELECT id, title, status, created_at, updated_at FROM conversations WHERE character_id=? ORDER BY updated_at DESC, rowid DESC").map_err(e)?;
        let rows = st
            .query_map([character], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })
            .map_err(e)?;
        let mut out = Vec::new();
        for row in rows {
            let (id, title, status, created, updated) = row.map_err(e)?;
            if statuses.is_empty() && status != "active"
                || !statuses.is_empty() && !statuses.contains(&status)
            {
                continue;
            }
            out.push(json!({"id": id, "title": title, "status": status, "created_at": created, "updated_at": updated}));
        }
        Ok(out)
    }

    /// Highest message id for a character (0 when none): the history watermark for forget-all.
    /// Status-only change (active/archived/trashed); no message is ever deleted here.
    pub fn set_status(
        &self,
        character: &str,
        conversation: &str,
        status: &str,
    ) -> Result<(), String> {
        if !["active", "archived", "trashed"].contains(&status)
            || !self.owns(character, conversation)?
        {
            return Err("unknown conversation".into());
        }
        self.con()
            .execute(
                "UPDATE conversations SET status=?, updated_at=datetime('now') WHERE id=? AND character_id=?",
                params![status, conversation, character],
            )
            .map(|_| ())
            .map_err(e)
    }

    pub fn update_conversation(
        &self,
        character: &str,
        conversation: &str,
        title: Option<&str>,
        pinned: Option<bool>,
    ) -> Result<(), String> {
        if !self.owns(character, conversation)? {
            return Err("unknown conversation".into());
        }
        let con = self.con();
        if let Some(t) = title {
            con.execute(
                "UPDATE conversations SET title=?, updated_at=datetime('now') WHERE id=?",
                params![t, conversation],
            )
            .map_err(e)?;
        }
        if let Some(p) = pinned {
            con.execute(
                "UPDATE conversations SET metadata=json_set(CASE WHEN json_valid(metadata) THEN metadata ELSE '{}' END,'$.pinned',json(?)), updated_at=datetime('now') WHERE id=?",
                params![if p { "true" } else { "false" }, conversation],
            )
            .map_err(e)?;
        }
        Ok(())
    }

    pub fn max_message_id(&self, character: &str) -> Result<i64, String> {
        self.con()
            .query_row(
                "SELECT COALESCE(MAX(id),0) FROM messages WHERE character_id=?",
                [character],
                |r| r.get(0),
            )
            .map_err(e)
    }

    /// Read a bounded, globally ordered page across every conversation owned by a character.
    /// Only committed messages are eligible for Memory observation.
    /// Build a bounded transcript without loading the full conversation into memory.
    /// Rows are scanned newest-first, so the most recent messages survive when the byte or
    /// message cap is reached; the returned transcript is restored to chronological order.
    pub fn export_transcript(
        &self,
        character: &str,
        conversation: &str,
        max_bytes: usize,
        max_messages: usize,
    ) -> Result<TranscriptExport, String> {
        if !self.owns(character, conversation)? {
            return Err("unknown conversation".into());
        }
        let byte_limit = max_bytes.clamp(1, 8 * 1024 * 1024);
        let message_limit = max_messages.clamp(1, 100_000);
        let con = self.con();
        let total_messages: i64 = con
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE character_id=? AND conversation_id=?",
                params![character, conversation],
                |row| row.get(0),
            )
            .map_err(e)?;
        let mut statement = con
            .prepare(
                "SELECT role,
                        CAST(substr(CAST(content AS BLOB), 1, ?) AS BLOB),
                        length(CAST(content AS BLOB))
                 FROM messages
                 WHERE character_id=? AND conversation_id=?
                 ORDER BY id DESC LIMIT ?",
            )
            .map_err(e)?;
        let rows = statement
            .query_map(
                params![byte_limit as i64, character, conversation, message_limit as i64],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Vec<u8>>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .map_err(e)?;

        let mut lines = Vec::new();
        let mut used_bytes = 0usize;
        let mut truncated = false;
        for row in rows {
            let (role, content_bytes, full_content_bytes) = row.map_err(e)?;
            let remaining = byte_limit.saturating_sub(used_bytes);
            let prefix = format!("{role}: ");
            if remaining <= prefix.len() + 1 {
                truncated = true;
                break;
            }
            let content_limit = remaining - prefix.len() - 1;
            let mut content = String::from_utf8_lossy(&content_bytes).into_owned();
            let source_truncated = usize::try_from(full_content_bytes)
                .map(|length| length > content_bytes.len())
                .unwrap_or(true);
            let line_truncated = source_truncated || content.len() > content_limit;
            // Only clip the newest message when it alone exceeds the cap. If older messages
            // no longer fit, stop instead of returning a fragment of stale history.
            if line_truncated && !lines.is_empty() {
                truncated = true;
                break;
            }
            if line_truncated {
                const MARKER: &str = "\n[message truncated]";
                let content_budget = content_limit.saturating_sub(MARKER.len());
                let mut boundary = content_budget.min(content.len());
                while !content.is_char_boundary(boundary) {
                    boundary = boundary.saturating_sub(1);
                }
                content.truncate(boundary);
                if content_limit >= MARKER.len() {
                    content.push_str(MARKER);
                }
            }
            let line = format!("{prefix}{content}\n");
            if line.len() > remaining {
                truncated = true;
                break;
            }
            used_bytes += line.len();
            lines.push(line);
            if line_truncated {
                truncated = true;
                break;
            }
        }
        let exported_messages = lines.len();
        if i64::try_from(exported_messages).unwrap_or(i64::MAX) < total_messages {
            truncated = true;
        }
        lines.reverse();
        let transcript = lines.concat();
        Ok(TranscriptExport {
            transcript,
            exported_messages,
            total_messages: usize::try_from(total_messages).unwrap_or(usize::MAX),
            truncated,
        })
    }

    pub fn history_after_id(
        &self,
        character: &str,
        after_id: u64,
        limit: usize,
    ) -> Result<Vec<ChatHistoryRow>, String> {
        let after_id = i64::try_from(after_id)
            .map_err(|_| "history cursor is outside the supported range".to_owned())?;
        let limit = limit.clamp(1, 501) as i64;
        let con = self.con();
        let mut statement = con
            .prepare(
                "SELECT id, role, content, CAST(strftime('%s', created_at) AS INTEGER)
                 FROM messages
                 WHERE character_id=? AND id>? AND status='complete'
                   AND role IN ('user','assistant','system','tool')
                 ORDER BY id ASC LIMIT ?",
            )
            .map_err(e)?;
        let rows = statement
            .query_map(params![character, after_id, limit], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<i64>>(3)?,
                ))
            })
            .map_err(e)?;
        let mut page = Vec::new();
        for row in rows {
            let (id, role, content, timestamp) = row.map_err(e)?;
            let id = u64::try_from(id)
                .map_err(|_| "chat history contains an invalid message ID".to_owned())?;
            let timestamp = timestamp.ok_or_else(|| {
                "chat history contains a message with an invalid timestamp".to_owned()
            })?;
            page.push(ChatHistoryRow {
                id,
                role,
                content,
                timestamp,
            });
        }
        Ok(page)
    }

    pub fn owns(&self, character: &str, conversation: &str) -> Result<bool, String> {
        let owner: Option<String> = self
            .con()
            .query_row(
                "SELECT character_id FROM conversations WHERE id=?",
                [conversation],
                |r| r.get(0),
            )
            .optional()
            .map_err(e)?;
        Ok(owner.as_deref() == Some(character))
    }

    pub fn messages(
        &self,
        character: &str,
        conversation: &str,
        limit: usize,
        after_id: i64,
    ) -> Result<Vec<Value>, String> {
        if !self.owns(character, conversation)? {
            return Err("unknown conversation".into());
        }
        let con = self.con();
        let mut st = con
            .prepare("SELECT id, role, content, status, created_at, metadata FROM (SELECT * FROM messages WHERE character_id=? AND conversation_id=? AND id>? ORDER BY id DESC LIMIT ?) ORDER BY id ASC")
            .map_err(e)?;
        let rows = st
            .query_map(params![character, conversation, after_id, limit.clamp(1, MAX_MESSAGE_PAGE) as i64], |r| {
                Ok(json!({"id": r.get::<_, i64>(0)?, "role": r.get::<_, String>(1)?, "content": r.get::<_, String>(2)?, "status": r.get::<_, String>(3)?, "created_at": r.get::<_, Option<String>>(4)?, "metadata": public_metadata(r.get::<_, Option<String>>(5)?)}))
            })
            .map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)
    }
    /// Return the page immediately older than `before_id`, preserving chronological display order.
    pub fn messages_before(
        &self,
        character: &str,
        conversation: &str,
        limit: usize,
        before_id: i64,
    ) -> Result<Vec<Value>, String> {
        if before_id <= 0 || !self.owns(character, conversation)? {
            return Err("unknown conversation or invalid cursor".into());
        }
        let con = self.con();
        let mut statement = con
            .prepare("SELECT id, role, content, status, created_at, metadata FROM (SELECT * FROM messages WHERE character_id=? AND conversation_id=? AND id<? ORDER BY id DESC LIMIT ?) ORDER BY id ASC")
            .map_err(e)?;
        let rows = statement
            .query_map(params![character, conversation, before_id, limit.clamp(1, MAX_MESSAGE_PAGE) as i64], |row| {
                Ok(json!({
                    "id": row.get::<_, i64>(0)?,
                    "role": row.get::<_, String>(1)?,
                    "content": row.get::<_, String>(2)?,
                    "status": row.get::<_, String>(3)?,
                    "created_at": row.get::<_, Option<String>>(4)?,
                    "metadata": public_metadata(row.get::<_, Option<String>>(5)?)
                }))
            })
            .map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)
    }
}
