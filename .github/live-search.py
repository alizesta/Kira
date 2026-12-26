import pathlib
def sub(p, a, b):
    f = pathlib.Path(p); s = f.read_text(encoding="utf-8"); assert a in s, (p, a); f.write_text(s.replace(a, b, 1), encoding="utf-8")
t = "rust/kira_voice_live_bridge/src/transport.rs"
sub(t, "fn transcription_payload<'a>(", """/// Web pages Google Search grounded this answer on; only http(s) links, at most five.
fn grounding_sources(content: Option<&Value>) -> Vec<Value> {
    content
        .and_then(|content| content.pointer("/groundingMetadata/groundingChunks"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|chunk| {
            let url = chunk.pointer("/web/uri")?.as_str()?;
            if !url.starts_with("https://") && !url.starts_with("http://") {
                return None;
            }
            let title = chunk.pointer("/web/title").and_then(Value::as_str).unwrap_or(url);
            Some(json!({"title": title.chars().take(120).collect::<String>(), "url": url}))
        })
        .take(5)
        .collect()
}

fn transcription_payload<'a>(""")
sub(t, """                        if let Some(content) = content {
                            let interrupted""", """                        let sources = grounding_sources(content);
                        if !sources.is_empty() {
                            control.event("sources", json!({"items": sources}));
                        }

                        if let Some(content) = content {
                            let interrupted""")
s = pathlib.Path(t).read_text(encoding="utf-8")
assert s.count("#[cfg(test)]") >= 1
s += """
#[cfg(test)]
mod grounding_tests {
    use super::*;

    #[test]
    fn only_web_links_become_sources() {
        let content = json!({"groundingMetadata": {"groundingChunks": [
            {"web": {"uri": "https://a.example", "title": "A"}},
            {"web": {"uri": "file:///c:/x"}},
            {"retrievedContext": {}}
        ]}});
        assert_eq!(grounding_sources(Some(&content)), vec![json!({"title": "A", "url": "https://a.example"})]);
        assert!(grounding_sources(None).is_empty());
    }
}
"""
pathlib.Path(t).write_text(s, encoding="utf-8")

d = "rust/kira_host/src/device.rs"
sub(d, """    let setup_payload = build_gemini_live_setup_payload(&model, &voice_name, language, &mut instruction);""", """    let web_search = setting_value(settings, "web_search").ok().and_then(|v| v.as_bool()).unwrap_or(true);
    if web_search {
        instruction.push_str(LIVE_SEARCH_GUIDANCE);
    }
    let mut setup_payload = build_gemini_live_setup_payload(&model, &voice_name, language, &mut instruction);
    if web_search {
        setup_payload = with_google_search(&setup_payload);
    }""")
sub(d, "fn gemini_live_config<A, R, C>(", """const LIVE_SEARCH_GUIDANCE: &str = "\\n\\nWhen Google Search is available, use it for anything current or specific you are not sure of (game bosses, builds, quests, patch notes, prices, news) instead of guessing, and name the source in a few words.";

/// Adds Google's built-in search next to whatever tools the session declares later.
fn with_google_search(payload: &str) -> String {
    let Ok(mut setup) = serde_json::from_str::<Value>(payload) else { return payload.to_owned() };
    let Some(object) = setup.get_mut("setup").and_then(Value::as_object_mut) else { return payload.to_owned() };
    let tools = object.entry("tools").or_insert_with(|| json!([]));
    if let Some(tools) = tools.as_array_mut() {
        tools.push(json!({"googleSearch": {}}));
    }
    setup.to_string()
}

fn gemini_live_config<A, R, C>(""")

v = "rust/kira_host/src/voice_live.rs"
sub(v, "fn setup_payloads_for_live_models(", """/// A model or key that refuses search must not take voice down: after every attempt with it,
/// the same attempts follow without it.
fn with_search_fallback(mut payloads: Vec<String>) -> Vec<String> {
    let plain: Vec<String> = payloads
        .iter()
        .filter_map(|payload| {
            let mut setup: Value = serde_json::from_str(payload).ok()?;
            let tools = setup.pointer_mut("/setup/tools")?.as_array_mut()?;
            let before = tools.len();
            tools.retain(|tool| tool.get("googleSearch").is_none());
            (tools.len() < before).then(|| setup.to_string())
        })
        .collect();
    payloads.extend(plain);
    payloads
}

fn setup_payloads_for_live_models(""")
sub(v, "    let setup_payloads = setup_payloads_for_live_models(&setup_payload, fallback_model.as_deref())?;", "    let setup_payloads = with_search_fallback(setup_payloads_for_live_models(&setup_payload, fallback_model.as_deref())?);")
# Sources wait for the spoken answer they belong to, then are saved with it.
sub(v, """                    self.executor.record_turn(role, text);
                }""", """                    let sources = if role == "assistant" {
                        std::mem::take(&mut *self.sources.lock().unwrap_or_else(|p| p.into_inner()))
                    } else {
                        Vec::new()
                    };
                    if sources.is_empty() {
                        self.executor.record_turn(role, text);
                    } else {
                        self.executor.record_turn(role, &format!("{text}\\n\\n{}", sources.join("\\n")));
                    }
                }""")
sub(v, """            Some("tool_call") => {
                for call""", """            Some("sources") => {
                let mut sources = self.sources.lock().unwrap_or_else(|p| p.into_inner());
                for item in event["details"]["items"].as_array().into_iter().flatten() {
                    let line = format!("- {} {}", item["title"].as_str().unwrap_or(""), item["url"].as_str().unwrap_or(""));
                    if sources.len() < 5 && !sources.contains(&line) {
                        sources.push(line);
                    }
                }
            }
            Some("tool_call") => {
                for call""")
i = "ui/src/components/live-island.js"
sub(i, """      if (type === "mark") return""", """      if (type === "sources") {
        state.sources = [...new Set([...(state.sources ?? []), ...(details?.items ?? []).map(item => item.title)])].slice(0, 3);
        return [];
      }
      if (type === "mark") return""")
sub(i, """      state.mark = null;
      return [text + mark];""", """      state.mark = null;
      const sources = state.sources?.length ? `\\n🔗 ${state.sources.join(" · ")}` : "";
      state.sources = [];
      return [text + sources + mark];""")
sub(v, """    marks: Arc<Mutex<Vec<String>>>,
}""", """    marks: Arc<Mutex<Vec<String>>>,
    sources: Mutex<Vec<String>>,
}""")
sub(v, "marks: Arc::default() }", "marks: Arc::default(), sources: Mutex::default() }")
sub(d, """#[cfg(test)]
mod """, """#[cfg(test)]
mod search_tool_tests {
    #[test]
    fn search_is_added_beside_existing_setup() {
        let payload = super::with_google_search(r#"{"setup":{"model":"m"}}"#);
        assert_eq!(payload, r#"{"setup":{"model":"m","tools":[{"googleSearch":{}}]}}"#);
        assert_eq!(super::with_google_search("nope"), "nope");
    }
}

#[cfg(test)]
mod """)
sub(v, """    #[test]
    fn tools_and_guidance_are_merged""", """    #[test]
    fn search_falls_back_to_the_same_session_without_it() {
        let with = r#"{"setup":{"tools":[{"googleSearch":{}},{"functionDeclarations":[]}]}}"#.to_owned();
        let out = with_search_fallback(vec![with.clone()]);
        assert_eq!(out, vec![with, r#"{"setup":{"tools":[{"functionDeclarations":[]}]}}"#.to_owned()]);
        assert_eq!(with_search_fallback(vec!["{}".to_owned()]).len(), 1);
    }

    #[test]
    fn tools_and_guidance_are_merged""")
pathlib.Path("ui/src/components/live-island-sources.test.js").write_text('''import test from "node:test";
import assert from "node:assert/strict";
import { liveReplies } from "./live-island.js";

const live = (type, details) => ({ kind: "live", message: JSON.stringify({ type, details }) });

test("search sources follow the answer they grounded", () => {
  const state = {};
  const replies = liveReplies({ events: [
    live("sources", { items: [{ title: "wiki.example", url: "https://wiki.example" }] }),
    live("transcript", { role: "assistant", text: "Dodge left." }),
    live("transcript", { role: "assistant", text: "Next." })
  ] }, state);
  assert.deepEqual(replies, ["Dodge left.\\n🔗 wiki.example", "Next."]);
});
''', encoding="utf-8")
