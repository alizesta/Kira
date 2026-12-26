//! Lets the chat and Live models store what the user says about themselves. The pattern-based
//! extractor only catches a few exact phrasings, so without this a name said any other way was
//! never remembered in another conversation.
use crate::chat_tools::{Approver, ToolContext, ToolFactory};
use aone_app::memory_emotion::MemoryHandle;
use aone_chat::gateway::{ToolCall, ToolSpec};
use aone_chat::tools::{ToolPort, ToolResult};
use aone_emotional_engine::CharacterId;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const TOOL: &str = "aone_remember";

pub struct MemoryTools {
    memory: MemoryHandle,
}

impl MemoryTools {
    pub fn new(memory: MemoryHandle) -> Self {
        Self { memory }
    }
}

impl ToolFactory for MemoryTools {
    fn open(&self, ctx: ToolContext, _approve: Approver) -> Option<Box<dyn ToolPort>> {
        // AOne only, like the other chat tools: a route without tool support rejects any tool turn.
        if ctx.character != "kira" {
            return None;
        }
        Some(Box::new(MemoryPort {
            memory: self.memory.clone(),
            character: CharacterId::new(&ctx.character).ok()?,
        }))
    }

    fn system_guidance(&self, ctx: &ToolContext) -> Option<String> {
        if ctx.character != "kira" {
            return None;
        }
        Some(
            "LONG-TERM MEMORY: when the user tells you something lasting about themselves (their \
             name, what to call them, age, job, home, likes, plans) or asks you to remember \
             something, call aone_remember so it survives into other conversations. Never say you \
             will remember it unless that call succeeded. Do not store passwords, keys or \
             account numbers."
                .to_owned(),
        )
    }
}

struct MemoryPort {
    memory: MemoryHandle,
    character: CharacterId,
}

impl MemoryPort {
    fn store(&self, kind: &str, value: &str) -> Result<(), String> {
        // Name and nickname go through the extractor so they become pinned identity facts that
        // supersede older ones; everything else is kept as a note.
        // The extractor reads one token, so keep compound names ("علی رضا") whole.
        let token = value.split_whitespace().collect::<Vec<_>>().join("\u{200c}");
        let sentence = match kind {
            "name" => format!("اسم من {token} است"),
            "nickname" => format!("صدام کن {token}"),
            "note" => {
                return self
                    .memory
                    .add_note(&self.character, value, None)
                    .map(|_| ())
                    .map_err(|error| error.to_string());
            }
            _ => return Err("kind must be name, nickname or note".to_owned()),
        };
        let wanted = if kind == "name" { "name" } else { "nick" };
        let extracted = kira_memory_engine::extract::extract_facts_detailed(&sentence)
            .map_err(|error| error.to_string())?;
        if !extracted.iter().any(|fact| fact.kind == wanted) {
            return Err("that does not look like a name".to_owned());
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "the clock is invalid".to_owned())?;
        let flags = crate::memory_observer::flags(stamp.as_secs() as i64)?;
        self.memory
            .enqueue_observation(
                &self.character,
                &format!("remember-{}", stamp.as_nanos()),
                "user",
                &sentence,
                stamp.as_secs() as i64,
                &flags,
            )
            // Queued only, never waited on: this may run on the chat or Live turn thread, and the
            // next turn's memory block drains the worker before reading.
            .map_err(|error| error.to_string())
    }
}

impl ToolPort for MemoryPort {
    fn specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec {
            name: TOOL.to_owned(),
            description: "Store a lasting fact about the user in long-term memory, shared by all \
                          conversations."
                .to_owned(),
            schema: json!({
                "type": "object",
                "properties": {
                    "kind": {"type": "string", "enum": ["name", "nickname", "note"]},
                    "value": {"type": "string", "minLength": 1, "maxLength": 200,
                        "description": "For name/nickname only the name itself; for note one short sentence."}
                },
                "required": ["kind", "value"],
                "additionalProperties": false
            }),
        }]
    }

    fn execute(&self, call: &ToolCall, cancel: &AtomicBool) -> ToolResult {
        let fail = |text: String| ToolResult { text, is_error: true };
        if cancel.load(Ordering::Acquire) {
            return fail("cancelled".to_owned());
        }
        if call.name != TOOL {
            return fail("unknown memory tool".to_owned());
        }
        let text = |key: &str| call.arguments.get(key).and_then(|v| v.as_str()).map(str::trim);
        let (Some(kind), Some(value)) = (text("kind"), text("value")) else {
            return fail("kind and value are required".to_owned());
        };
        match self.store(kind, value) {
            Ok(()) => ToolResult { text: "Stored in long-term memory.".to_owned(), is_error: false },
            Err(error) => fail(format!("Not stored: {error}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remembered_name_is_in_the_next_conversations_memory_block() {
        use aone_app::memory_emotion::MemoryEmotionServices;
        let directory = tempfile::tempdir().unwrap();
        let emotion = directory.path().join("emotion");
        let profile = aone_emotional_engine::CharacterProfile {
            id: CharacterId::new("kira").unwrap(),
            display_name: "AOne".to_owned(),
            identity_version: 1,
            baseline_traits: std::collections::BTreeMap::new(),
        };
        let services = MemoryEmotionServices::new(
            std::sync::Arc::new(
                crate::emotion_sqlite_store::EmotionSqliteCheckpointStore::new(emotion.clone()),
            ),
            emotion,
            directory.path().join("memory"),
            vec![profile],
            std::sync::Arc::new(aone_core::kernel::SystemClock),
        )
        .unwrap();
        let (builder, _emotion, memory) = services.register_into(aone_app::RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();
        let port = MemoryPort { memory: memory.clone(), character: CharacterId::new("kira").unwrap() };
        port.store("name", "زستا").unwrap();
        memory.flush_observations().unwrap();
        let block = memory
            .build_context(&port.character, &[], false, Some("اسمم چیه؟"), 4_000)
            .unwrap();
        assert!(block.contains("زستا"), "{block}");
    }
}
