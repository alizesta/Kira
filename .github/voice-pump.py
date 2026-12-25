import pathlib
def sub(p, a, b):
    f = pathlib.Path(p); s = f.read_text(encoding="utf-8"); assert a in s, (p, a); f.write_text(s.replace(a, b, 1), encoding="utf-8")
pathlib.Path("ui/src/bridge/voice-events.js").write_text('''// `voice.events` empties the host queue, so every reader goes through here and each batch
// reaches all of them: the Voice page and the island no longer steal from each other.
const listeners = new Set();

export function onVoiceEvents(listener) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export async function pullVoiceEvents(call, limit = 64) {
  const result = await call("voice.events", { limit });
  for (const listener of listeners) {
    try { listener(result); } catch { /* one reader must not starve the others */ }
  }
  return result;
}
''', encoding="utf-8")
pathlib.Path("ui/src/bridge/voice-events.test.js").write_text('''import test from "node:test";
import assert from "node:assert/strict";
import { onVoiceEvents, pullVoiceEvents } from "./voice-events.js";

test("a batch pulled by one reader reaches every reader", async () => {
  const seen = [];
  const offA = onVoiceEvents(() => { throw new Error("broken reader"); });
  const offB = onVoiceEvents(result => seen.push(result.events.length));
  await pullVoiceEvents(async () => ({ events: [1, 2] }));
  offA();
  offB();
  await pullVoiceEvents(async () => ({ events: [1] }));
  assert.deepEqual(seen, [2]);
});
''', encoding="utf-8")
i = "ui/src/components/live-island.js"
f = pathlib.Path(i); s = f.read_text(encoding="utf-8"); f.write_text('import { onVoiceEvents, pullVoiceEvents } from "../bridge/voice-events.js";\n' + s, encoding="utf-8")
sub(i, "  const state = {};\n  return setInterval(", "  const state = {};\n  onVoiceEvents(result => liveReplies(result, state).forEach(text => channel.postMessage(text)));\n  return setInterval(")
sub(i, 'if (live) liveReplies(await call("voice.events", { limit: 64 }), state).forEach(text => channel.postMessage(text));', "if (live) await pullVoiceEvents(call, 64);")
v = "ui/src/pages/VoicePage.jsx"
sub(v, """    const pollVoiceEvents = async () => {
      const result = await call("voice.events", { limit: 32 });
      if (!running) return;""", """    const handleVoiceEvents = result => {
      if (!running) return;""")
sub(v, "    const pump = async () => {", """    const stopListening = onVoiceEvents(handleVoiceEvents);
    const pollVoiceEvents = () => pullVoiceEvents(call, 32);

    const pump = async () => {""") if "    const pump = async () => {" in pathlib.Path(v).read_text(encoding="utf-8") else None
s = pathlib.Path(v).read_text(encoding="utf-8")
assert "stopListening" in s
a = s.index("const stopListening"); c = s.index("running = false;", a)
s = s[:c] + "running = false;\n      stopListening();" + s[c + len("running = false;"):]
first_import = s.index("import ")
s = s[:first_import] + 'import { onVoiceEvents, pullVoiceEvents } from "../bridge/voice-events.js";\n' + s[first_import:]
pathlib.Path(v).write_text(s, encoding="utf-8")
b = "rust/kira_host/src/bootstrap.rs"
sub(b, """    let record: crate::live_tool_port::TurnRecorder = Arc::new(move |role: &str, text: &str| {
        let saved = store
            .create_conversation("kira", "conv-live-voice", "Voice (Live)", &serde_json::json!({}))
            .and_then(|id| crate::chat::ChatStore::append(&voice_store, "kira", &id, role, text));
        if let Err(error) = saved {
            eprintln!("Kira: a voice turn was not saved: {error}");
        }
    });""", """    // Written on its own thread: the caller holds the voice lock and must not wait for the disk.
    let (turns, incoming) = std::sync::mpsc::sync_channel::<(String, String)>(256);
    let writer = std::thread::Builder::new().name("kira-voice-history".to_owned()).spawn(move || {
        for (role, text) in incoming {
            let saved = store
                .create_conversation("kira", "conv-live-voice", "Voice (Live)", &serde_json::json!({}))
                .and_then(|id| crate::chat::ChatStore::append(&voice_store, "kira", &id, &role, &text));
            if let Err(error) = saved {
                eprintln!("Kira: a voice turn was not saved: {error}");
            }
        }
    });
    if let Err(error) = writer {
        eprintln!("Kira: voice history is off: {error}");
    }
    let record: crate::live_tool_port::TurnRecorder = Arc::new(move |role: &str, text: &str| {
        if turns.try_send((role.to_owned(), text.to_owned())).is_err() {
            eprintln!("Kira: a voice turn was not saved: the history queue is unavailable");
        }
    });""")
