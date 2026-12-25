import pathlib
def sub(p, a, b):
    f = pathlib.Path(p); s = f.read_text(encoding="utf-8"); assert a in s, (p, a); f.write_text(s.replace(a, b, 1), encoding="utf-8")
h = "rust/kira_host/src/"
v = h + "voice_live.rs"
sub(v, """    /// Extra system-instruction text for a session that has tools.
    fn guidance(&self) -> Option<String> {
        None
    }
}""", """    /// Extra system-instruction text for a session that has tools.
    fn guidance(&self) -> Option<String> {
        None
    }
    /// A finished spoken turn (`user` or `assistant`), so voice is remembered like text.
    fn record_turn(&self, _role: &str, _text: &str) {}
}""")
sub(v, """        self.0.get().and_then(|executor| executor.guidance())
    }
}""", """        self.0.get().and_then(|executor| executor.guidance())
    }
    fn record_turn(&self, role: &str, text: &str) {
        if let Some(executor) = self.0.get() {
            executor.record_turn(role, text);
        }
    }
}""")
sub(v, """            Some("tool_call") => {
                for call""", """            Some("transcript") => {
                let details = &event["details"];
                if let (Some(role), Some(text)) = (details["role"].as_str(), details["text"].as_str()) {
                    self.executor.record_turn(role, text);
                }
            }
            Some("tool_call") => {
                for call""")
t = h + "live_tool_port.rs"
sub(t, "const LIVE_GUIDANCE:", """/// Saves one spoken turn: `(role, text)`.
pub type TurnRecorder = Arc<dyn Fn(&str, &str) + Send + Sync>;

const LIVE_GUIDANCE:""")
sub(t, "    pub fn with_text_finder(", """    pub fn with_recorder(mut self, recorder: TurnRecorder) -> Self {
        self.record = Some(recorder);
        self
    }

    pub fn with_text_finder(""")
sub(t, "observed_focus: Mutex::new(None), find_text: None }", "observed_focus: Mutex::new(None), find_text: None, record: None }")
import re
f = pathlib.Path(t); s = f.read_text(encoding="utf-8")
s, n = re.subn(r"(\n    find_text: Option<TextFinder>,)", r"\1\n    record: Option<TurnRecorder>,", s); assert n == 1; f.write_text(s, encoding="utf-8")
sub(t, """    fn cancel(&self, ids: &[String]) {""", """    fn record_turn(&self, role: &str, text: &str) {
        let text = text.trim();
        if let Some(record) = &self.record {
            if !text.is_empty() && matches!(role, "user" | "assistant") && self.kira_is_active() {
                record(role, text);
            }
        }
    }

    fn cancel(&self, ids: &[String]) {""")
sub(t, """    #[test]
    fn other_characters_get_no_tools""", """    #[test]
    fn spoken_turns_are_recorded_for_kira_only() {
        for (character, expected) in [("kira", 1), ("mika", 0)] {
            let turns = Arc::new(Mutex::new(Vec::new()));
            let sink = Arc::clone(&turns);
            let exec = executor(character).0.with_recorder(Arc::new(move |role: &str, text: &str| {
                sink.lock().unwrap().push(format!("{role}:{text}"));
            }));
            exec.record_turn("user", " hi ");
            exec.record_turn("system", "x");
            exec.record_turn("assistant", "  ");
            assert_eq!(turns.lock().unwrap().len(), expected);
        }
    }

    #[test]
    fn other_characters_get_no_tools""")
b = h + "bootstrap.rs"
sub(b, """    text_capture: crate::capture::CaptureHandle,
) {""", """    text_capture: crate::capture::CaptureHandle,
    store: Arc<SqliteChatStore>,
    memory: kira_app::memory_emotion::MemoryHandle,
) {""")
sub(b, """    live_tools.install(Arc::new(crate::live_tool_port::PortLiveExecutor::new(""", """    // Voice turns go to one "Voice (Live)" conversation, through the same observer as typed chat,
    // so they show up in history and feed automatic memory.
    let voice_store = crate::memory_observer::ObservingStore::new(store.clone(), memory);
    let record: crate::live_tool_port::TurnRecorder = Arc::new(move |role: &str, text: &str| {
        let saved = store
            .create_conversation("kira", "conv-live-voice", "Voice (Live)", &serde_json::json!({}))
            .and_then(|id| crate::chat::ChatStore::append(&voice_store, "kira", &id, role, text));
        if let Err(error) = saved {
            eprintln!("Kira: a voice turn was not saved: {error}");
        }
    });
    live_tools.install(Arc::new(crate::live_tool_port::PortLiveExecutor::new(""")
sub(b, """            capture.clone(),
        );
        lap(&mut startup_timings, &mut mark, "install_composite_tools");""", """            capture.clone(),
            store.clone(),
            memory.clone(),
        );
        lap(&mut startup_timings, &mut mark, "install_composite_tools");""")
sub(t, """                Some(port.execute(&call, &cancel))
            }""", """                // Timed per tool, so slow voice actions show in kira_telemetry_logs.
                let timed: Result<_, ()> = kira_app::telemetry_runtime::measure_result("live_tool", name, None, Vec::new(), || {
                    let result = port.execute(&call, &cancel);
                    Ok(result)
                });
                timed.ok()
            }""")
sub(b, """            emotion,
            memory,
            store,
        )?;""", """            emotion,
            memory.clone(),
            store.clone(),
        )?;""")
sub(b, """            store.clone(),
            memory.clone(),
        );
        lap(&mut startup_timings, &mut mark, "install_composite_tools");""", """            store,
            memory,
        );
        lap(&mut startup_timings, &mut mark, "install_composite_tools");""")
sub(b, "}).with_text_finder(find_text)));", "}).with_text_finder(find_text).with_recorder(record)));")
# The dependency gate forbids std::fs inside domain sources: move another change's test out of src/.
m = pathlib.Path("rust/memory_engine/src/store/facts.rs"); s = m.read_text(encoding="utf-8")
i = s.find("\n#[cfg(test)]\nmod note_dedup_tests {")
if i >= 0:
    m.write_text(s[:i], encoding="utf-8")
    pathlib.Path("rust/memory_engine/tests").mkdir(exist_ok=True)
    pathlib.Path("rust/memory_engine/tests/note_dedup.rs").write_text('''use kira_memory_engine::{CharacterId, MemoryStore};

#[test]
fn repeating_a_note_keeps_one_row() {
    let dir = std::env::temp_dir().join(format!("kira-note-dedup-{}", std::process::id()));
    let id = CharacterId::new("kira").unwrap();
    let store = MemoryStore::open(&dir, &id).unwrap();
    let first = store.add_note(&id, "likes green tea", None, 10).unwrap();
    let again = store.add_note(&id, "likes  green tea", None, 20).unwrap();
    assert_eq!(first.id, again.id);
    assert_eq!(store.list_facts(&id, false, 10).unwrap().len(), 1);
    drop(store);
    let _ = std::fs::remove_dir_all(dir);
}
''', encoding="utf-8")
