//! Gemini Computer Use wire format (`generateContent` with the `computerUse` tool).
//!
//! Adapted from Freefall's `providers/gemini_computer_use.py` (MIT, Copyright (c) 2026 Freefall
//! contributors, https://github.com/walidboulanouar/freefall).
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::Duration;

/// Tried in order; the next one is used only when a model or key is unavailable.
/// Flash-Lite leads: it is the fastest and its free limit is the highest (Helium has 5 a minute).
pub const MODELS: [&str; 4] =
    ["gemini-3.5-flash-lite", "gemini-3.8-flash", "gemini-helium", "gemini-4-argon"];
const GAMEPAD: &str = "gamepad";
const BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta";
/// Our own function: the built-in key_down/key_up would leave a key pressed between model turns.
const HOLD_KEY: &str = "hold_key";
/// Only the newest screenshots stay in history, to bound request size.
const KEPT_SCREENSHOTS: usize = 3;

#[derive(Clone, Debug)]
pub struct Call {
    pub name: String,
    pub id: Option<String>,
    pub args: Value,
}

#[derive(Debug)]
pub struct Turn {
    /// The model's content, echoed back verbatim (it carries thought signatures).
    pub content: Value,
    pub calls: Vec<Call>,
    pub text: String,
}

/// Coordinates are on the model's 0-999 grid.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Click { at: (i64, i64), button: &'static str, count: u32 },
    Move { at: (i64, i64) },
    Drag { from: (i64, i64), to: (i64, i64) },
    Type { at: Option<(i64, i64)>, text: String, clear: bool, enter: bool },
    /// `ctrl+shift+t` style chord.
    Keys(String),
    Scroll { at: (i64, i64), direction: String, notches: u32 },
    Hold { keys: String, millis: u64 },
    Wait(u64),
    Look,
    /// Buttons and sticks of the virtual controller, as the model sent them.
    Gamepad(Value),
    Unsupported(String),
}

fn point(args: &Value, x: &str, y: &str) -> Option<(i64, i64)> {
    let get = |k: &str| args.get(k).and_then(Value::as_f64).map(|v| v.clamp(0.0, 999.0) as i64);
    Some((get(x)?, get(y)?))
}

/// Grid value to an absolute pixel on an axis starting at `origin` with `length` pixels.
pub fn to_screen(grid: i64, origin: i32, length: i32) -> i64 {
    let length = i64::from(length.max(1));
    i64::from(origin) + (grid.clamp(0, 999) * length / 1000).min(length - 1)
}

fn key_name(raw: &str) -> String {
    let key = raw.trim().to_ascii_lowercase();
    match key.as_str() {
        "control" | "control_l" | "control_r" | "ctrl_l" | "ctrl_r" => "ctrl",
        "shift_l" | "shift_r" => "shift",
        "alt_l" | "alt_r" | "option" => "alt",
        "meta" | "super" | "cmd" | "command" | "windows" | "super_l" | "meta_l" => "win",
        "return" | "kp_enter" => "enter",
        "esc" => "escape",
        "arrowup" | "arrow_up" => "up",
        "arrowdown" | "arrow_down" => "down",
        "arrowleft" | "arrow_left" => "left",
        "arrowright" | "arrow_right" => "right",
        "page_up" | "prior" => "pageup",
        "page_down" | "next" => "pagedown",
        other => other,
    }
    .to_owned()
}

pub fn action(call: &Call) -> Action {
    let a = &call.args;
    let name = call.name.to_ascii_lowercase();
    let unsupported = || Action::Unsupported(format!("action {name} is not supported or has bad arguments"));
    let click = |button, count| {
        point(a, "x", "y").map(|at| Action::Click { at, button, count }).unwrap_or_else(unsupported)
    };
    match name.as_str() {
        "click" | "click_at" => click("left", 1),
        "double_click" => click("left", 2),
        "triple_click" => click("left", 3),
        "right_click" => click("right", 1),
        "middle_click" => click("middle", 1),
        "move" | "hover_at" => point(a, "x", "y").map(|at| Action::Move { at }).unwrap_or_else(unsupported),
        "drag_and_drop" => {
            let from = point(a, "start_x", "start_y").or_else(|| point(a, "x", "y"));
            let to = point(a, "end_x", "end_y").or_else(|| point(a, "destination_x", "destination_y"));
            match (from, to) {
                (Some(from), Some(to)) => Action::Drag { from, to },
                _ => unsupported(),
            }
        }
        "type" | "type_text_at" => {
            let flag = |k: &str| a.get(k).and_then(Value::as_bool).unwrap_or(false);
            Action::Type {
                at: point(a, "x", "y"),
                text: a.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
                clear: flag("clear_before_typing"),
                enter: flag("press_enter"),
            }
        }
        "press_key" => a.get("key").and_then(Value::as_str)
            .map(|k| Action::Keys(key_name(k))).unwrap_or_else(unsupported),
        "hotkey" | "key_combination" => {
            let parts: Vec<String> = match a.get("keys") {
                Some(Value::String(s)) => s.split('+').map(key_name).collect(),
                Some(Value::Array(v)) => v.iter().filter_map(Value::as_str).map(key_name).collect(),
                _ => Vec::new(),
            };
            if parts.is_empty() { unsupported() } else { Action::Keys(parts.join("+")) }
        }
        "scroll" => point(a, "x", "y").map(|at| Action::Scroll {
            at,
            direction: a.get("direction").and_then(Value::as_str).unwrap_or_default().to_ascii_lowercase(),
            notches: (a.get("magnitude_in_pixels").and_then(Value::as_f64).unwrap_or(300.0) / 100.0).round().clamp(1.0, 10.0) as u32,
        }).unwrap_or_else(unsupported),
        HOLD_KEY => a.get("key").and_then(Value::as_str).map(|k| Action::Hold {
            keys: k.split('+').map(key_name).collect::<Vec<_>>().join("+"),
            millis: (a.get("seconds").and_then(Value::as_f64).unwrap_or(1.0).clamp(0.05, 5.0) * 1000.0) as u64,
        }).unwrap_or_else(unsupported),
        "wait" => Action::Wait((a.get("seconds").and_then(Value::as_f64).unwrap_or(1.0).clamp(0.0, 10.0) * 1000.0) as u64),
        "wait_5_seconds" => Action::Wait(5000),
        "take_screenshot" => Action::Look,
        GAMEPAD => Action::Gamepad(a.clone()),
        _ => unsupported(),
    }
}

fn image_part(png_base64: &str) -> Value {
    json!({"inlineData": {"mimeType": "image/png", "data": png_base64}})
}

/// The first user turn: the task and what the screen looks like now.
pub fn goal_content(goal: &str, png_base64: &str) -> Value {
    json!({"role": "user", "parts": [{"text": goal}, image_part(png_base64)]})
}

/// The result of one call; `screenshot` shows the screen after it.
pub fn result_part(call: &Call, outcome: &str, acknowledged: bool, screenshot: Option<&str>) -> Value {
    let mut response = json!({"result": outcome});
    if acknowledged {
        response["safety_acknowledgement"] = json!(true);
    }
    let mut body = json!({"name": call.name, "response": response});
    if let Some(id) = &call.id {
        body["id"] = json!(id);
    }
    if let Some(png) = screenshot {
        body["parts"] = json!([image_part(png)]);
    }
    json!({"functionResponse": body})
}

/// Drop all but the newest screenshots from earlier function results.
pub fn trim_screenshots(contents: &mut [Value]) {
    let mut kept = 0;
    for content in contents.iter_mut().rev() {
        let Some(parts) = content.get_mut("parts").and_then(Value::as_array_mut) else { continue };
        for part in parts.iter_mut().rev() {
            let Some(response) = part.get_mut("functionResponse").and_then(Value::as_object_mut) else { continue };
            if response.contains_key("parts") {
                kept += 1;
                if kept > KEPT_SCREENSHOTS {
                    response.remove("parts");
                }
            }
        }
    }
}

pub fn request_body(contents: &[Value], system: &str) -> Value {
    json!({
        "systemInstruction": {"parts": [{"text": system}]},
        "contents": contents,
        // Separate press/release and browser navigation have no safe desktop backend here.
        "tools": [
            {"computerUse": {
                "environment": "ENVIRONMENT_DESKTOP",
                "excludedPredefinedFunctions": ["mouse_down", "mouse_up", "key_down", "key_up", "go_back", "go_forward"]
            }},
            {"functionDeclarations": [{
                "name": HOLD_KEY,
                "description": "Keep a key or chord pressed for some seconds, then release it. For movement in games.",
                "parameters": {
                    "type": "OBJECT",
                    "properties": {
                        "key": {"type": "STRING", "description": "for example w, space or shift+w"},
                        "seconds": {"type": "NUMBER", "description": "0.05 to 5"}
                    },
                    "required": ["key"]
                }
            }, {
                "name": GAMEPAD,
                "description": "Press buttons or move sticks on the virtual Xbox controller, then release. For games played with a controller.",
                "parameters": {
                    "type": "OBJECT",
                    "properties": {
                        "buttons": {"type": "ARRAY", "items": {"type": "STRING"}, "description": "a b x y lb rb ls rs start back guide up down left right"},
                        "left_x": {"type": "NUMBER"}, "left_y": {"type": "NUMBER"},
                        "right_x": {"type": "NUMBER"}, "right_y": {"type": "NUMBER"},
                        "left_trigger": {"type": "NUMBER"}, "right_trigger": {"type": "NUMBER"},
                        "seconds": {"type": "NUMBER", "description": "up to 5; default is a tap"}
                    }
                }
            }]}
        ]
    })
}

pub fn parse_turn(response: &Value) -> Result<Turn, String> {
    let content = response.pointer("/candidates/0/content").cloned()
        .ok_or_else(|| "the model returned no answer (possibly blocked by safety rules)".to_owned())?;
    let parts = content.get("parts").and_then(Value::as_array).cloned().unwrap_or_default();
    let calls = parts.iter().filter_map(|p| p.get("functionCall")).map(|c| Call {
        name: c.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
        id: c.get("id").and_then(Value::as_str).map(str::to_owned),
        args: c.get("args").cloned().unwrap_or_else(|| json!({})),
    }).collect();
    let text = parts.iter()
        .filter(|p| p.get("thought").and_then(Value::as_bool) != Some(true))
        .filter_map(|p| p.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Turn { content, calls, text })
}

/// Why a request failed, and whether another key or model might succeed.
#[derive(Debug)]
pub struct Failure {
    pub message: String,
    pub try_next: bool,
}

pub fn generate(key: &str, model: &str, body: &Value) -> Result<Value, Failure> {
    // One agent for all steps, so each step reuses the connection instead of a new TLS handshake.
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    let agent = AGENT.get_or_init(|| {
        ureq::AgentBuilder::new().redirects(0).timeout(Duration::from_secs(60)).build()
    });
    let sent = agent.post(&format!("{BASE_URL}/models/{model}:generateContent"))
        .set("x-goog-api-key", key)
        .send_json(body);
    match sent {
        Ok(response) => response.into_json::<Value>()
            .map_err(|_| Failure { message: format!("{model}: unreadable response"), try_next: false }),
        Err(ureq::Error::Status(status, _)) => Err(Failure {
            message: format!("{model}: HTTP {status}"),
            // 400: a model without computer use must not stop the ones after it.
            try_next: matches!(status, 400 | 401 | 403 | 404 | 429 | 500 | 502 | 503),
        }),
        Err(ureq::Error::Transport(_)) => Err(Failure { message: format!("{model}: network error"), try_next: true }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str, args: Value) -> Call {
        Call { name: name.into(), id: Some("c1".into()), args }
    }

    #[test]
    fn grid_maps_to_the_captured_screen() {
        assert_eq!(to_screen(0, -1920, 1920), -1920);
        assert_eq!(to_screen(500, 0, 1920), 960);
        assert_eq!(to_screen(5000, 0, 1080), 1078);
    }

    #[test]
    fn actions_are_parsed_and_unknown_ones_are_not_dropped() {
        assert_eq!(action(&call("right_click", json!({"x": 10, "y": 20}))), Action::Click { at: (10, 20), button: "right", count: 1 });
        assert_eq!(action(&call("hotkey", json!({"keys": ["Control", "Return"]}))), Action::Keys("ctrl+enter".into()));
        assert!(matches!(action(&call("click", json!({}))), Action::Unsupported(_)));
        assert_eq!(
            action(&call("scroll", json!({"x": 1, "y": 2, "direction": "Down"}))),
            Action::Scroll { at: (1, 2), direction: "down".into(), notches: 3 }
        );
        assert_eq!(action(&call("hold_key", json!({"key": "Shift+W", "seconds": 60}))), Action::Hold { keys: "shift+w".into(), millis: 5000 });
        assert!(matches!(action(&call("navigate", json!({}))), Action::Unsupported(_)));
    }

    #[test]
    fn turn_keeps_content_and_history_keeps_few_screenshots() {
        let turn = parse_turn(&json!({"candidates": [{"content": {"role": "model", "parts": [
            {"text": "hidden", "thought": true},
            {"functionCall": {"name": "click", "args": {"x": 1, "y": 2}}, "thoughtSignature": "s"}
        ]}}]})).expect("turn");
        assert_eq!(turn.calls.len(), 1);
        assert!(turn.text.is_empty());
        assert_eq!(turn.content["parts"][1]["thoughtSignature"], "s");
        let one = json!({"role": "user", "parts": [result_part(&turn.calls[0], "ok", false, Some("AAAA"))]});
        let mut history = vec![one; 5];
        trim_screenshots(&mut history);
        let with_image = history.iter().filter(|c| c["parts"][0]["functionResponse"].get("parts").is_some()).count();
        assert_eq!(with_image, KEPT_SCREENSHOTS);
    }
}
