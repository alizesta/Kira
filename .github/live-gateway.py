import pathlib
def sub(p, a, b):
    f = pathlib.Path(p); s = f.read_text(encoding="utf-8"); assert a in s, (p, a); f.write_text(s.replace(a, b, 1), encoding="utf-8")
h = "rust/kira_host/src/"
t = h + "live_tool_port.rs"
sub(t, "//! Only `desktop_*` tools of the Kira character are exposed; everything else is refused.",
"""//! `desktop_*` and `kira_remember` are declared directly. Kira's other chat tools (logs, source,
//! MCP) stay out of the session until needed: the model looks them up and runs them through two
//! small gateway tools, with the same approval path.""")
sub(t, 'const KIRA: &str = "kira";\n', '''const FIND_TOOL: &str = "kira_find_tool";
const USE_TOOL: &str = "kira_use_tool";
/// Logs and service replies can be huge; a voice turn only needs the head.
const MAX_EXTRA_OUTPUT_CHARS: usize = 12_000;
const KIRA: &str = "kira";
''')
sub(t, 'account numbers.";', 'account numbers. You have more tools than are declared: your own logs and health, your own source (read-only) and the services the owner connected. When a request needs one of them, call kira_find_tool, then kira_use_tool, without asking the owner to switch to chat.";')
sub(t, '''fn is_observation(name: &str) -> bool {''', '''fn gateway_declarations() -> [Value; 2] {
    [
        json!({"name": FIND_TOOL, "description": "Find extra tools that are not declared: logs, diagnostics, own source, connected services. Returns names and parameters.",
            "parameters": {"type": "object", "properties": {"query": {"type": "string", "description": "English keywords; omit to list everything."}}}}),
        json!({"name": USE_TOOL, "description": "Run a tool returned by kira_find_tool.",
            "parameters": {"type": "object", "properties": {
                "name": {"type": "string"},
                "arguments_json": {"type": "string", "description": "The tool arguments as a JSON object."}}, "required": ["name"]}}),
    ]
}

/// Tools matching any query word; with no match, every tool, so nothing is hidden by wording.
fn find_extra(specs: &[ToolSpec], query: &str) -> Value {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_owned).collect();
    let extra: Vec<&ToolSpec> = specs.iter().filter(|spec| !allowed(&spec.name)).collect();
    let mut found: Vec<&ToolSpec> = extra
        .iter()
        .copied()
        .filter(|spec| {
            let text = format!("{} {}", spec.name, spec.description).to_lowercase();
            words.iter().any(|word| text.contains(word.as_str()))
        })
        .collect();
    if found.is_empty() {
        found = extra;
    }
    let tools: Vec<Value> = found
        .iter()
        .map(|spec| {
            let short: String = spec.description.chars().take(300).collect();
            json!({"name": spec.name, "description": short, "parameters": clean_schema(&spec.schema)})
        })
        .collect();
    json!({"tools": tools})
}

fn is_observation(name: &str) -> bool {''')
sub(t, '''        port.specs().iter().filter(|spec| allowed(&spec.name)).map(live_declaration).collect()
''', '''        let specs = port.specs();
        let mut declared: Vec<Value> = specs.iter().filter(|spec| allowed(&spec.name)).map(live_declaration).collect();
        if specs.iter().any(|spec| !allowed(&spec.name)) {
            declared.extend(gateway_declarations());
        }
        declared
''')
sub(t, '''        if !allowed(name) || !self.kira_is_active() {
            return json!({"error": "this tool is not available in live voice"});
        }
''', '''        if !self.kira_is_active() {
            return json!({"error": "this tool is not available in live voice"});
        }
        if name == FIND_TOOL {
            let ctx = self.context("live-find", Arc::new(AtomicBool::new(false)));
            return match self.factory.open(ctx, Arc::clone(&self.approve)) {
                Some(port) => find_extra(&port.specs(), args["query"].as_str().unwrap_or("")),
                None => json!({"error": "no extra tools are available"}),
            };
        }
        if name == USE_TOOL {
            // Desktop tools are refused here so they cannot skip the fresh-look checks.
            let Some(real) = args["name"].as_str().filter(|n| !allowed(n) && *n != FIND_TOOL && *n != USE_TOOL) else {
                return json!({"error": "name must be a tool returned by kira_find_tool"});
            };
            let text = args["arguments_json"].as_str().map(str::trim).filter(|t| !t.is_empty()).unwrap_or("{}");
            let Ok(parsed @ Value::Object(_)) = serde_json::from_str::<Value>(text) else {
                return json!({"error": "arguments_json must be a JSON object"});
            };
            let mut reply = self.run(id, real, &parsed);
            for key in ["output", "error"] {
                if let Some(long) = reply[key].as_str().filter(|t| t.chars().count() > MAX_EXTRA_OUTPUT_CHARS) {
                    let head: String = long.chars().take(MAX_EXTRA_OUTPUT_CHARS).collect();
                    reply[key] = Value::String(head + "\\n(truncated)");
                }
            }
            return reply;
        }
        if !allowed(name) {
            return json!({"error": "call this tool through kira_use_tool"});
        }
        self.run(id, name, args)
    }

    fn cancel(&self, ids: &[String]) {
        let cancels = self.cancels.lock().unwrap_or_else(|p| p.into_inner());
        for id in ids {
            if let Some(flag) = cancels.get(id) {
                flag.store(true, Ordering::Release);
            }
        }
    }
}

impl PortLiveExecutor {
    fn run(&self, id: &str, name: &str, args: &Value) -> Value {
''')
sub(t, '''        }
    }

    fn cancel(&self, ids: &[String]) {
        let cancels = self.cancels.lock().unwrap_or_else(|p| p.into_inner());
        for id in ids {
            if let Some(flag) = cancels.get(id) {
                flag.store(true, Ordering::Release);
            }
        }
    }
}

#[cfg(test)]''', '''        }
    }
}

#[cfg(test)]''')
sub(t, '''    #[test]
    fn only_desktop_tools_are_declared''', '''    #[test]
    fn extra_tools_are_reached_through_the_gateway_only() {
        let (exec, seen) = executor("kira");
        assert!(exec.declarations().iter().any(|d| d["name"] == "kira_use_tool"));
        assert_eq!(exec.call("1", "kira_find_tool", &json!({"query": "code"}))["tools"][0]["name"], "kode_agent_run");
        assert!(exec.call("2", "kode_agent_run", &json!({}))["error"].is_string());
        assert!(exec.call("3", "kira_use_tool", &json!({"name": "desktop_click"}))["error"].is_string());
        assert!(seen.lock().unwrap().is_empty());
        exec.call("4", "kira_use_tool", &json!({"name": "kode_agent_run", "arguments_json": "{\\"a\\":1}"}));
        assert_eq!(seen.lock().unwrap().as_slice(), ["kode_agent_run:{\\"a\\":1}"]);
    }

    #[test]
    fn only_desktop_tools_are_declared''')
g = h + "capability_guidance.rs"
sub(g, "only the desktop tools and kira_remember are declared; for logs or source, ask the owner to use Chat.", "the desktop tools and kira_remember are declared; reach logs, source and connected services through kira_find_tool and kira_use_tool.")
sub(g, "/// Live voice does not expose source inspection tools.", "/// Live voice reaches source inspection on demand, not as a declared tool.")
sub(t, 'assert_eq!(names, vec!["desktop_click", "desktop_screen", "desktop_key"]);', 'assert_eq!(names, vec!["desktop_click", "desktop_screen", "desktop_key", "kira_find_tool", "kira_use_tool"]);')
