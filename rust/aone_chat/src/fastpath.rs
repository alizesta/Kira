//! OPT-053: bounded local fast path and validated action dispatch.
//!
//! * `parse_fast_command` matches bounded local commands and single-step app launches; everything
//!   else falls through to the model. App launches still use the normal authorizer and owner approval.
//! * `dispatch_actions` validates the whole batch (at most `MAX_BATCH`) before running anything,
//!   runs actions strictly in order, stops at the first failure or failed post-condition, and never
//!   retries. Mutating actions are never skipped past a failure.
//! * `LatencyRecorder` computes p50/p95/p99 (nearest rank) for the measurement harness.
use crate::context::Message;
use crate::gateway::ToolCall;
use crate::tools::{ToolPort, ToolResult};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const MAX_BATCH: usize = 8;
const MAX_PHRASE_CHARS: usize = 128;
const MAX_ARGS_BYTES: usize = 8_192;

/// Exact normalized phrase -> (tool, arguments). Read-only tools only.
fn table(phrase: &str) -> Option<(&'static str, Value)> {
    match phrase {
        "health"
        | "status"
        | "system status"
        | "health check"
        | "سلامت"
        | "وضعیت"
        | "وضعیت سیستم" => Some(("aone_diagnostics_health", json!({}))),
        "capabilities" | "what can you do" | "list capabilities" | "قابلیت ها" | "توانایی ها" => {
            Some(("aone_runtime_capabilities", json!({})))
        }
        "show logs"
        | "console logs"
        | "show console logs"
        | "لاگ ها"
        | "نمایش لاگ ها"
        | "لاگ کنسول" => Some(("aone_console_logs", json!({"limit": 50}))),
        "scroll down" | "اسکرول پایین" | "برو پایین" | "پایین" => {
            Some(("desktop_scroll", json!({"direction": "down", "amount": 3})))
        }
        "scroll up" | "اسکرول بالا" | "برو بالا" | "بالا" => {
            Some(("desktop_scroll", json!({"direction": "up", "amount": 3})))
        }
        "page down" | "pagedown" | "صفحه پایین" | "صفحه بعد" => {
            Some(("desktop_scroll", json!({"direction": "down", "amount": 10})))
        }
        "page up" | "pageup" | "صفحه بالا" | "صفحه قبل" => {
            Some(("desktop_scroll", json!({"direction": "up", "amount": 10})))
        }
        "open notepad" | "notepad" | "نوت پد" | "باز کن نوت پد" => {
            Some(("desktop_open_app", json!({"app": "notepad"})))
        }
        "open calculator" | "calculator" | "ماشین حساب" | "باز کن ماشین حساب" => {
            Some(("desktop_open_app", json!({"app": "calculator"})))
        }
        "open downloads" | "downloads" | "دانلود ها" | "باز کن دانلود ها" => {
            Some(("desktop_open_app", json!({"app": "downloads"})))
        }
        _ => None,
    }
}

/// Exact shortcut phrases -> key chord. They act on the focused window and still pass the normal
/// approval gate. Vague ones such as "close this" are deliberately left to the model.
fn shortcut(phrase: &str) -> Option<&'static str> {
    Some(match phrase {
        "copy" | "کپی" | "کپی کن" | "کپیش کن" => "ctrl+c",
        "paste" | "پیست" | "پیست کن" | "پیستش کن" | "جایگذاری کن" => {
            "ctrl+v"
        }
        "save" | "save it" | "ذخیره کن" | "سیو کن" | "سیوش کن" => "ctrl+s",
        "undo" | "آندو" | "آندو کن" | "برگردون عقب" => "ctrl+z",
        "close tab" | "close the tab" | "تب رو ببند" | "تب را ببند" | "ببند تب" | "تبو ببند" => {
            "ctrl+w"
        }
        "new tab" | "تب جدید" | "تب جدید باز کن" | "تب جدید وا کن" => {
            "ctrl+t"
        }
        "next tab" | "تب بعدی" | "برو تب بعدی" => "ctrl+tab",
        "previous tab" | "تب قبلی" | "برو تب قبلی" => "ctrl+shift+tab",
        "minimize"
        | "minimize window"
        | "مینیمایز کن"
        | "پنجره رو کوچیک کن"
        | "پنجره را کوچک کن" => "win+down",
        _ => return None,
    })
}

/// Words that join or sequence instructions. A phrase containing one is a task for the model,
/// never a fast-path command, even if the rest looks like a known phrase (OPT-061).
const TASK_WORDS: &[&str] = &[
    "and",
    "then",
    "after",
    "before",
    "while",
    "but",
    "or",
    "also",
    "if",
    "when",
    "until",
    "و",
    "بعد",
    "بعدش",
    "سپس",
    "ولی",
    "اما",
    "یا",
    "همچنین",
    "همزمان",
    "اگه",
    "اگر",
    "وقتی",
    "تا",
];

/// Politeness wrappers removed before matching, longest first. Only whole leading/trailing words.
const POLITE_PREFIXES: &[&str] = &[
    "could you please",
    "can you please",
    "would you please",
    "could you",
    "can you",
    "would you",
    "please",
    "kira",
    "hey kira",
    "aone",
    "hey aone",
    "ای\u{200c}وان",
    "ای وان",
    "میشه لطفا",
    "میتونی لطفا",
    "لطفا",
    "میشه",
    "میتونی",
    "ممکنه",
    "خواهشا",
    "کیرا",
];
const POLITE_SUFFIXES: &[&str] = &[
    "please",
    "thanks",
    "thank you",
    "لطفا",
    "ممنون",
    "مرسی",
    "خواهشا",
];

/// Persian/Arabic variants folded to one form so the same phrase matches however it was typed:
/// Arabic yeh/kaf, ZWNJ and tatweel become spaces, diacritics are dropped, digits become ASCII.
fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\u{200c}' | '\u{200d}' | '\u{0640}' => out.push(' '),
            'ي' | 'ى' | 'ئ' => out.push('ی'),
            'ك' => out.push('ک'),
            'ۀ' | 'ة' => out.push('ه'),
            '\u{064B}'..='\u{065F}' | '\u{0670}' => {}
            '٠'..='٩' => out.push(char::from(b'0' + (ch as u32 - '٠' as u32) as u8)),
            '۰'..='۹' => out.push(char::from(b'0' + (ch as u32 - '۰' as u32) as u8)),
            _ => out.extend(ch.to_lowercase()),
        }
    }
    out
}

fn strip_polite(mut phrase: String) -> String {
    loop {
        let before = phrase.clone();
        for prefix in POLITE_PREFIXES {
            if let Some(rest) = phrase.strip_prefix(prefix) {
                if rest.starts_with(' ') {
                    phrase = rest.trim_start().to_owned();
                    break;
                }
            }
        }
        for suffix in POLITE_SUFFIXES {
            if let Some(rest) = phrase.strip_suffix(suffix) {
                if rest.ends_with(' ') {
                    phrase = rest.trim_end().to_owned();
                    break;
                }
            }
        }
        if phrase == before {
            return phrase;
        }
    }
}

fn normalize(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() || t.chars().count() > MAX_PHRASE_CHARS {
        return None;
    }
    let folded = fold(t);
    let cleaned: String = folded
        .chars()
        .map(|c| {
            if matches!(
                c,
                '.' | '!' | '?' | '؟' | '،' | ',' | '؛' | ';' | ':' | '"' | '\''
            ) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let phrase = strip_polite(cleaned.split_whitespace().collect::<Vec<_>>().join(" "));
    if phrase.is_empty() || phrase.split(' ').any(|word| TASK_WORDS.contains(&word)) {
        return None;
    }
    Some(phrase)
}

/// Parse a single explicit app launch. The controller still resolves only trusted
/// installed-app targets; this parser never accepts paths, shell commands or action chains.
fn app_launch_call(app: &str) -> Option<ToolCall> {
    let app = app.trim();
    // Persian object-marker colloquialisms ("پینتو") must resolve to the installed
    // display name before the trusted Windows discovery query. Keep this an exact,
    // bounded alias map; never turn arbitrary Persian labels into executable names.
    let app = match fold(app).as_str() {
        // normalize() folds the dot in executable-style phrases to a space,
        // so "open mspaint.exe" reaches this matcher as "mspaint exe".
        "کروم" | "کرومو" | "گوگل کروم" => "Google Chrome",
        "نوت پد" | "نوت پدو" => "Notepad",
        "ماشین حساب" | "ماشین حسابو" => "Calculator",
        "paint"
        | "paint exe"
        | "mspaint"
        | "mspaint.exe"
        | "mspaint exe"
        | "پینت"
        | "پینتو"
        | "مایکروسافت پینت"
        | "مایکروسافت پینتو" => "Paint",
        _ => app,
    };
    if app.is_empty()
        || app.chars().count() > 96
        || app.contains('/')
        || app.contains(char::from(92))
        || app.contains(':')
        || app
            .split_whitespace()
            .any(|word| TASK_WORDS.contains(&word))
    {
        return None;
    }
    let normalized = app.to_ascii_lowercase();
    if [
        "app",
        "application",
        "program",
        "cmd",
        "cmd.exe",
        "command prompt",
        "powershell",
        "powershell.exe",
        "terminal",
        "windows terminal",
    ]
    .contains(&normalized.as_str())
    {
        return None;
    }
    Some(ToolCall {
        id: "fast_desktop_open_app".into(),
        name: "desktop_open_app".into(),
        arguments: json!({"app": app}),
    })
}

fn app_launch_target(phrase: &str) -> Option<ToolCall> {
    const PREFIXES: &[&str] = &[
        "open the app ",
        "launch the app ",
        "start the app ",
        "open app ",
        "launch app ",
        "start app ",
        "open ",
        "launch ",
        "start ",
        "run ",
        "باز کن ",
        "وا کن ",
        "اجرا کن ",
        "راه اندازی کن ",
    ];
    const SUFFIXES: &[&str] = &[
        " رو راه اندازی کن",
        " را راه اندازی کن",
        " راه اندازی کن",
        " رو اجرا کن",
        " را اجرا کن",
        " اجرا کن",
        " رو باز کن",
        " را باز کن",
        " باز کن",
        " رو وا کن",
        " را وا کن",
        " وا کن",
    ];
    let mut target = PREFIXES
        .iter()
        .find_map(|prefix| phrase.strip_prefix(prefix));
    if target.is_none() {
        target = SUFFIXES
            .iter()
            .find_map(|suffix| phrase.strip_suffix(suffix));
    }
    let mut target = target?.trim();
    for prefix in [
        "the app ",
        "app ",
        "application ",
        "program ",
        "برنامه ",
        "نرم افزار ",
    ] {
        if let Some(rest) = target.strip_prefix(prefix) {
            target = rest.trim();
            break;
        }
    }
    app_launch_call(target)
}

/// Only explicit quoted text can enter the raw typing capability. The quote contents are
/// treated as data (not parsed as another command) and remain subject to the normal approval gate.
fn quoted_type_call(text: &str) -> Option<ToolCall> {
    const PREFIXES: &[&str] = &[
        "type text ",
        "type ",
        "please type ",
        "could you type ",
        "can you type ",
        "would you type ",
        "enter text ",
        "enter ",
        "write ",
        "تایپ کن ",
        "لطفا تایپ کن ",
        "لطفاً تایپ کن ",
        "میشه تایپ کنی ",
        "میتونی تایپ کنی ",
        "بنویس ",
        "لطفا بنویس ",
        "متن را تایپ کن ",
        "متن رو تایپ کن ",
        "متن را بنویس ",
        "متن رو بنویس ",
        "وارد کن ",
    ];
    let trimmed = text.trim();
    let lower = trimmed.to_lowercase();
    let prefix = PREFIXES.iter().find(|prefix| lower.starts_with(**prefix))?;
    let payload = trimmed.get(prefix.len()..)?.trim();
    let pairs = [('"', '"'), ('“', '”'), ('«', '»'), ('‘', '’'), ('\'', '\'')];
    let (open, close) = pairs
        .iter()
        .find(|(open, close)| {
            payload.starts_with(*open) && payload.ends_with(*close) && payload.chars().count() >= 2
        })
        .copied()?;
    let value = payload.strip_prefix(open)?.strip_suffix(close)?;
    if value.trim().is_empty() || value.chars().count() > 2048 {
        return None;
    }
    Some(ToolCall {
        id: "fast_desktop_type_text".into(),
        name: "desktop_type_text".into(),
        arguments: json!({"text": value}),
    })
}

/// `open <app> and type "<text>"`: one launch plus one quoted text, nothing else.
fn open_and_type_call(text: &str) -> Option<ToolCall> {
    const JOINS: &[&str] = &[" و بنویس ", " و تایپ کن ", " and type ", " and write "];
    let (left, join) = JOINS
        .iter()
        .find_map(|join| Some((text.split_once(join)?.0, *join)))?;
    let quoted = text.get(left.len() + join.len()..)?;
    let typed = quoted_type_call(&format!("type {quoted}"))?;
    let launch = app_launch_target(&normalize(left)?)?;
    let app = launch.arguments["app"].as_str()?;
    // Non-ASCII labels need the model to map them to an installed name first.
    if !app.is_ascii() {
        return None;
    }
    Some(ToolCall {
        id: "fast_desktop_open_and_type".into(),
        name: "desktop_open_and_type".into(),
        arguments: json!({"app": app, "text": typed.arguments["text"]}),
    })
}

/// Parse a bounded numeric scroll command without accepting arbitrary trailing words.
fn numeric_scroll_call(phrase: &str) -> Option<ToolCall> {
    let words: Vec<_> = phrase.split_whitespace().collect();
    if words.len() != 3 {
        return None;
    }
    let amount = words[2]
        .parse::<u32>()
        .ok()
        .filter(|n| (1..=10).contains(n))?;
    let direction = match (words[0], words[1]) {
        ("scroll", "down") | ("اسکرول", "پایین") | ("برو", "پایین") => "down",
        ("scroll", "up") | ("اسکرول", "بالا") | ("برو", "بالا") => "up",
        _ => return None,
    };
    Some(ToolCall {
        id: "fast_desktop_scroll".into(),
        name: "desktop_scroll".into(),
        arguments: json!({"direction": direction, "amount": amount}),
    })
}

/// Exact known commands and unambiguous app launch requests use the local action path.
pub fn parse_fast_command(text: &str) -> Option<ToolCall> {
    if let Some(call) = quoted_type_call(text) {
        return Some(call);
    }
    if let Some(call) = open_and_type_call(text) {
        return Some(call);
    }
    let phrase = normalize(text)?;
    if let Some(call) = numeric_scroll_call(&phrase) {
        return Some(call);
    }
    if let Some((name, arguments)) = table(&phrase) {
        return Some(ToolCall {
            id: format!("fast_{}", name),
            name: name.to_owned(),
            arguments,
        });
    }
    if let Some(keys) = shortcut(&phrase) {
        return Some(ToolCall {
            id: "fast_desktop_key_combo".into(),
            name: "desktop_key_combo".into(),
            arguments: json!({"keys": keys}),
        });
    }
    app_launch_target(&phrase)
}

fn is_scroll_repeat_phrase(phrase: &str) -> bool {
    matches!(
        phrase,
        "again"
            | "do that again"
            | "repeat"
            | "repeat that"
            | "scroll again"
            | "a little more"
            | "a bit more"
            | "some more"
            | "دوباره"
            | "بازم"
            | "یه کم دیگه"
            | "یک کم دیگه"
            | "کمی بیشتر"
            | "یه مقدار بیشتر"
            | "یکم بیشتر"
            | "ادامه بده"
    )
}

fn is_little_more_phrase(phrase: &str) -> bool {
    matches!(
        phrase,
        "a little more"
            | "a bit more"
            | "some more"
            | "یه کم دیگه"
            | "یک کم دیگه"
            | "کمی بیشتر"
            | "یه مقدار بیشتر"
            | "یکم بیشتر"
    )
}

fn is_retry_phrase(phrase: &str) -> bool {
    matches!(
        phrase,
        "try again"
            | "retry"
            | "try it again"
            | "do it again"
            | "do that again"
            | "run it again"
            | "once more"
            | "one more time"
            | "دوباره امتحان کن"
            | "دوباره تلاش کن"
            | "یه بار دیگه امتحان کن"
            | "یک بار دیگه امتحان کن"
            | "دوباره انجامش بده"
            | "بازم امتحان کن"
            | "مجددا امتحان کن"
            | "مجدد امتحان کن"
    )
}

/// Retain only the two newest user turns needed to resolve an explicit app-launch retry.
/// This avoids keeping a second copy of the full conversation while ModelRequest owns it.
pub fn recent_user_messages(history: &[Message]) -> Vec<Message> {
    let mut recent: Vec<Message> = history
        .iter()
        .rev()
        .filter(|message| message.role == "user")
        .take(2)
        .cloned()
        .collect();
    recent.reverse();
    recent
}

/// Resolve direct commands and narrowly scoped repeats. A scroll repeat is valid only when the
/// immediately preceding user turn was itself a scroll and the Host supplies its recent successful
/// action (the Host enforces the 15-second window and session/character scope).
pub fn parse_fast_command_with_history_and_scroll(
    text: &str,
    history: &[Message],
    recent_scroll: Option<&ToolCall>,
) -> Option<ToolCall> {
    if let Some(call) = parse_fast_command(text) {
        return Some(call);
    }
    let phrase = normalize(text)?;
    if is_scroll_repeat_phrase(&phrase) {
        let current = history
            .iter()
            .rposition(|message| message.role == "user" && message.content.trim() == text.trim())
            .unwrap_or(history.len());
        if let (Some(previous_user), Some(recent)) = (
            history[..current]
                .iter()
                .rev()
                .find(|message| message.role == "user"),
            recent_scroll,
        ) {
            let previous = parse_fast_command(&previous_user.content)
                .filter(|call| call.name == "desktop_scroll")
                .or_else(|| {
                    normalize(&previous_user.content)
                        .filter(|previous_phrase| is_scroll_repeat_phrase(previous_phrase))
                        .map(|_| recent.clone())
                });
            if let Some(previous) = previous {
                if recent.name == "desktop_scroll"
                    && previous.arguments["direction"] == recent.arguments["direction"]
                    && previous.arguments["amount"] == recent.arguments["amount"]
                {
                    let mut arguments = recent.arguments.clone();
                    if is_little_more_phrase(&phrase) {
                        arguments["amount"] = json!(1);
                    }
                    return Some(ToolCall {
                        id: "fast_desktop_scroll_repeat".into(),
                        name: "desktop_scroll".into(),
                        arguments,
                    });
                }
            }
        }
    }
    if !is_retry_phrase(&phrase) {
        return None;
    }
    let current = history
        .iter()
        .rposition(|message| message.role == "user" && message.content.trim() == text.trim())
        .unwrap_or(history.len());
    let previous_user = history[..current]
        .iter()
        .rev()
        .find(|message| message.role == "user")?;
    let previous_phrase = normalize(&previous_user.content)?;
    app_launch_target(&previous_phrase)
}

/// Backward-compatible history parser for app-launch retries.
pub fn parse_fast_command_with_history(text: &str, history: &[Message]) -> Option<ToolCall> {
    parse_fast_command_with_history_and_scroll(text, history, None)
}

/// Check after an action: run `call`, its result must be non-error and contain `expect_contains`.
#[derive(Clone, Debug)]
pub struct PostCondition {
    pub call: ToolCall,
    pub expect_contains: String,
}

#[derive(Clone, Debug)]
pub struct Action {
    pub call: ToolCall,
    pub post: Option<PostCondition>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Step {
    Done(String),
    Failed(String),
    PostConditionFailed(String),
    Skipped,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Dispatch {
    /// Nothing ran: the batch was invalid.
    Rejected(String),
    Ran(Vec<Step>),
}

fn valid_call(call: &ToolCall) -> Result<(), String> {
    if !crate::tools::valid_call_id(&call.id) {
        return Err("invalid call id".into());
    }
    if call.name.trim().is_empty() || call.name.chars().count() > 128 {
        return Err("invalid tool name".into());
    }
    if !call.arguments.is_object() {
        return Err(format!("{}: arguments must be an object", call.name));
    }
    if call.arguments.to_string().len() > MAX_ARGS_BYTES {
        return Err(format!("{}: arguments too large", call.name));
    }
    Ok(())
}

pub fn validate_batch(actions: &[Action]) -> Result<(), String> {
    if actions.is_empty() {
        return Err("empty batch".into());
    }
    if actions.len() > MAX_BATCH {
        return Err(format!("batch of {} exceeds {}", actions.len(), MAX_BATCH));
    }
    let mut seen = std::collections::HashSet::new();
    for a in actions {
        valid_call(&a.call)?;
        if !seen.insert(a.call.id.as_str()) {
            return Err(format!("duplicate call id {}", a.call.id));
        }
        if let Some(p) = &a.post {
            valid_call(&p.call)?;
        }
    }
    Ok(())
}

/// Validate everything first, then run in order. First failure stops the batch (the rest are
/// `Skipped`), because later mutations may depend on earlier ones. No retries.
pub fn dispatch_actions(port: &dyn ToolPort, actions: &[Action], cancel: &AtomicBool) -> Dispatch {
    if let Err(e) = validate_batch(actions) {
        return Dispatch::Rejected(e);
    }
    let mut steps = Vec::with_capacity(actions.len());
    let mut stopped = false;
    for a in actions {
        if stopped || cancel.load(Ordering::SeqCst) {
            stopped = true;
            steps.push(Step::Skipped);
            continue;
        }
        let r: ToolResult = port.execute(&a.call, cancel);
        if r.is_error {
            stopped = true;
            steps.push(Step::Failed(r.text));
            continue;
        }
        if let Some(p) = &a.post {
            let c = port.execute(&p.call, cancel);
            if c.is_error || !c.text.contains(&p.expect_contains) {
                stopped = true;
                steps.push(Step::PostConditionFailed(c.text));
                continue;
            }
        }
        steps.push(Step::Done(r.text));
    }
    Dispatch::Ran(steps)
}

/// Latency samples with nearest-rank percentiles.
#[derive(Default)]
pub struct LatencyRecorder {
    samples: Vec<Duration>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LatencySummary {
    pub count: usize,
    pub p50: Duration,
    pub p95: Duration,
    pub p99: Duration,
}

impl LatencyRecorder {
    pub fn record(&mut self, d: Duration) {
        self.samples.push(d);
    }

    pub fn time<T>(&mut self, f: impl FnOnce() -> T) -> T {
        let t = Instant::now();
        let out = f();
        self.record(t.elapsed());
        out
    }

    pub fn summary(&self) -> Option<LatencySummary> {
        if self.samples.is_empty() {
            return None;
        }
        let mut s = self.samples.clone();
        s.sort();
        let rank = |p: usize| {
            let idx = (p * s.len()).div_ceil(100).saturating_sub(1);
            s[idx.min(s.len() - 1)]
        };
        Some(LatencySummary {
            count: s.len(),
            p50: rank(50),
            p95: rank(95),
            p99: rank(99),
        })
    }
}

/// OPT-064: per-request latency clocks. Holds timings and counts only; there is deliberately no
/// field that could carry a transcript, frame, tool name or element text.
/// The record format is documented in `docs/LATENCY_JSONL.md`.
pub struct RequestClocks {
    origin: Instant,
    origin_kind: &'static str,
    turn_endpoint: Option<Duration>,
    first_feedback: Option<Duration>,
    first_action_ack: Option<Duration>,
    boundary: Instant,
    open_action: Option<(Instant, Duration)>,
    actions: Vec<ActionClock>,
    dropped_actions: usize,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ActionClock {
    pub transport: Option<Duration>,
    pub inference: Option<Duration>,
    pub dispatch: Option<Duration>,
    pub app_response: Option<Duration>,
}

/// Actions reported per request; keeps the record under the sink's 32-detail limit.
pub const MAX_CLOCKED_ACTIONS: usize = 5;

impl RequestClocks {
    fn new(origin: Instant, origin_kind: &'static str) -> Self {
        Self {
            origin,
            origin_kind,
            turn_endpoint: None,
            first_feedback: None,
            first_action_ack: None,
            boundary: origin,
            open_action: None,
            actions: Vec::new(),
            dropped_actions: 0,
        }
    }

    pub fn from_end_of_speech(at: Instant) -> Self {
        Self::new(at, "end_of_speech")
    }

    pub fn from_submit(at: Instant) -> Self {
        Self::new(at, "submit")
    }

    pub fn turn_endpoint(&mut self, now: Instant) {
        let d = now.saturating_duration_since(self.origin);
        self.turn_endpoint.get_or_insert(d);
        self.boundary = now;
    }

    pub fn feedback(&mut self, now: Instant) {
        let d = now.saturating_duration_since(self.origin);
        self.first_feedback.get_or_insert(d);
    }

    /// The model produced a tool call: time since the previous boundary is inference.
    pub fn action_started(&mut self, now: Instant) {
        self.open_action = Some((now, now.saturating_duration_since(self.boundary)));
    }

    /// The tool returned. Without finer marks the whole call is `app_response`.
    pub fn action_finished(&mut self, now: Instant) {
        if let Some((started, inference)) = self.open_action.take() {
            self.action(
                now,
                ActionClock {
                    inference: Some(inference),
                    app_response: Some(now.saturating_duration_since(started)),
                    ..ActionClock::default()
                },
            );
        }
    }

    /// Record one acknowledged action whose phases were measured by the caller.
    pub fn action(&mut self, now: Instant, clock: ActionClock) {
        let d = now.saturating_duration_since(self.origin);
        self.first_action_ack.get_or_insert(d);
        self.boundary = now;
        if self.actions.len() < MAX_CLOCKED_ACTIONS {
            self.actions.push(clock);
        } else {
            self.dropped_actions += 1;
        }
    }

    /// Key/value details for a `request_latency` telemetry event. Unmeasured clocks are omitted.
    pub fn details(&self, now: Instant) -> Vec<(String, String)> {
        fn put(out: &mut Vec<(String, String)>, key: String, value: Option<Duration>) {
            if let Some(v) = value {
                out.push((key, format!("{:.3}", v.as_secs_f64() * 1_000.0)));
            }
        }
        let mut out = vec![
            ("schema".to_owned(), "1".to_owned()),
            ("origin".to_owned(), self.origin_kind.to_owned()),
        ];
        put(&mut out, "turn_endpoint_ms".into(), self.turn_endpoint);
        put(&mut out, "first_feedback_ms".into(), self.first_feedback);
        put(
            &mut out,
            "first_action_ack_ms".into(),
            self.first_action_ack,
        );
        put(
            &mut out,
            "done_ms".into(),
            Some(now.saturating_duration_since(self.origin)),
        );
        out.push((
            "actions".into(),
            (self.actions.len() + self.dropped_actions).to_string(),
        ));
        for (i, a) in self.actions.iter().enumerate() {
            put(&mut out, format!("a{i}_transport_ms"), a.transport);
            put(&mut out, format!("a{i}_inference_ms"), a.inference);
            put(&mut out, format!("a{i}_dispatch_ms"), a.dispatch);
            put(&mut out, format!("a{i}_app_response_ms"), a.app_response);
        }
        out
    }
}

#[cfg(test)]
mod clock_tests {
    use super::*;

    #[test]
    fn clocks_are_relative_to_the_origin_and_omit_what_was_not_measured() {
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        let mut c = RequestClocks::from_end_of_speech(t0);
        c.turn_endpoint(at(100));
        c.action_started(at(400));
        c.action_finished(at(450));
        c.feedback(at(500));
        c.feedback(at(900));
        let d: std::collections::HashMap<_, _> = c.details(at(1000)).into_iter().collect();
        assert_eq!(d["origin"], "end_of_speech");
        assert_eq!(d["turn_endpoint_ms"], "100.000");
        assert_eq!(d["first_feedback_ms"], "500.000");
        assert_eq!(d["first_action_ack_ms"], "450.000");
        assert_eq!(d["a0_inference_ms"], "300.000");
        assert_eq!(d["a0_app_response_ms"], "50.000");
        assert_eq!(d["done_ms"], "1000.000");
        assert!(!d.contains_key("a0_transport_ms"));
    }

    #[test]
    fn many_actions_stay_under_the_sink_detail_limit() {
        let t0 = Instant::now();
        let mut c = RequestClocks::from_submit(t0);
        let full = ActionClock {
            transport: Some(Duration::ZERO),
            inference: Some(Duration::ZERO),
            dispatch: Some(Duration::ZERO),
            app_response: Some(Duration::ZERO),
        };
        for _ in 0..40 {
            c.action(t0, full);
        }
        c.turn_endpoint(t0);
        c.feedback(t0);
        let d = c.details(t0);
        assert!(d.len() < 32);
        assert!(d.contains(&("actions".to_owned(), "40".to_owned())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gateway::ToolSpec;
    use std::sync::Mutex;

    struct Port {
        log: Mutex<Vec<String>>,
        fail: &'static str,
    }
    impl ToolPort for Port {
        fn specs(&self) -> Vec<ToolSpec> {
            Vec::new()
        }
        fn execute(&self, call: &ToolCall, _c: &AtomicBool) -> ToolResult {
            if let Ok(mut l) = self.log.lock() {
                l.push(call.name.clone());
            }
            ToolResult {
                text: if call.name == self.fail {
                    "boom".into()
                } else {
                    format!("ok {}", call.name)
                },
                is_error: call.name == self.fail,
            }
        }
    }
    fn act(id: &str, name: &str) -> Action {
        Action {
            call: ToolCall {
                id: id.into(),
                name: name.into(),
                arguments: json!({}),
            },
            post: None,
        }
    }
    fn port(fail: &'static str) -> Port {
        Port {
            log: Mutex::new(Vec::new()),
            fail,
        }
    }
    fn names(p: &Port) -> Vec<String> {
        p.log.lock().map(|l| l.clone()).unwrap_or_default()
    }

    #[test]
    fn exact_phrases_match_and_unknown_falls_through() {
        assert_eq!(
            parse_fast_command("  Health!! ").map(|c| c.name),
            Some("aone_diagnostics_health".into())
        );
        assert_eq!(
            parse_fast_command("show   LOGS.").map(|c| c.name),
            Some("aone_console_logs".into())
        );
        assert!(parse_fast_command("show logs and delete them").is_none());
        assert!(parse_fast_command("how is my health today").is_none());
        assert!(parse_fast_command("").is_none());
        assert!(parse_fast_command(&"status ".repeat(20)).is_none());
    }

    #[test]
    fn desktop_phrases_map_to_bounded_calls_and_near_misses_go_to_the_model() {
        let c = parse_fast_command("please scroll down").unwrap();
        assert_eq!(
            (c.name.as_str(), c.arguments["direction"].as_str()),
            ("desktop_scroll", Some("down"))
        );
        let c = parse_fast_command("اسکرول بالا").unwrap();
        assert_eq!(c.arguments["direction"], "up");
        let c = parse_fast_command("ماشین حساب").unwrap();
        assert_eq!(
            (c.name.as_str(), c.arguments["app"].as_str()),
            ("desktop_open_app", Some("calculator"))
        );
        for no in [
            "scroll down and click save",
            "open cmd",
            "open notepad then type hi",
            "اسکرول پایین و بعد کلیک کن",
            "scroll down 50",
        ] {
            assert!(parse_fast_command(no).is_none(), "{no}");
        }
    }

    #[test]
    fn shortcuts_and_colloquial_launches_match_only_exact_phrases() {
        let keys = |s: &str| {
            parse_fast_command(s).and_then(|c| c.arguments["keys"].as_str().map(str::to_owned))
        };
        assert_eq!(keys("لطفا کپی کن").as_deref(), Some("ctrl+c"));
        assert_eq!(keys("Close tab").as_deref(), Some("ctrl+w"));
        assert_eq!(keys("تب جدید وا کن").as_deref(), Some("ctrl+t"));
        for no in [
            "اینو ببند",
            "کپی کن و پیست کن",
            "save the file as report",
            "close it",
        ] {
            assert!(parse_fast_command(no).is_none(), "{no}");
        }
        let app = |s: &str| {
            parse_fast_command(s).and_then(|c| c.arguments["app"].as_str().map(str::to_owned))
        };
        assert_eq!(app("کروم رو وا کن").as_deref(), Some("Google Chrome"));
        assert_eq!(app("کرومو باز کن").as_deref(), Some("Google Chrome"));
    }

    #[test]
    fn open_and_type_needs_one_app_and_quoted_text() {
        let call = parse_fast_command("نوت پد رو باز کن و بنویس \"سلام و درود\"").unwrap();
        assert_eq!(call.name, "desktop_open_and_type");
        assert_eq!(
            (
                call.arguments["app"].as_str(),
                call.arguments["text"].as_str()
            ),
            (Some("Notepad"), Some("سلام و درود"))
        );
        assert_eq!(
            parse_fast_command("open notepad and type 'hi'")
                .unwrap()
                .name,
            "desktop_open_and_type"
        );
        for no in [
            "open notepad and type hi",
            "open notepad and type 'hi' then save",
            "open cmd and type 'dir'",
        ] {
            assert!(parse_fast_command(no).is_none(), "{no}");
        }
    }

    #[test]
    fn persian_variants_polite_wrappers_and_task_words() {
        let name = |s: &str| parse_fast_command(s).map(|c| c.name);
        let health = Some("aone_diagnostics_health".to_owned());
        let logs = Some("aone_console_logs".to_owned());
        let caps = Some("aone_runtime_capabilities".to_owned());
        // Persian, Arabic letter variants, ZWNJ, punctuation and polite wrappers all match.
        assert_eq!(name("وضعیت سیستم"), health);
        assert_eq!(name("لطفاً وضعیت"), health);
        assert_eq!(name("میشه وضعیت سیستم رو نشون بدی"), None);
        assert_eq!(name("لطفا لاگ\u{200c}ها"), logs);
        assert_eq!(name("لاگ‌ها؟"), logs);
        assert_eq!(name("قابلیت‌ها ممنون"), caps);
        assert_eq!(name("ك"), None);
        assert_eq!(name("Could you please show logs, thanks!"), logs);
        assert_eq!(name("hey kira health"), health);
        assert_eq!(name("please status please"), health);
        // Task words, extra words and wrappers around unknown phrases never match.
        for text in [
            "health and show logs",
            "status then capabilities",
            "وضعیت و لاگ ها",
            "وضعیت بعد قابلیت ها",
            "show logs if there are errors",
            "please",
            "لطفا",
            "can you do my taxes",
            "اگه وضعیت خوب بود",
        ] {
            assert_eq!(name(text), None, "{text}");
        }
        // The fold itself: Arabic yeh/kaf and digits.
        assert_eq!(fold("ي ك ٣ ۴"), "ی ک 3 4");
    }

    #[test]
    fn natural_app_launch_phrases_are_dispatched_without_model_guessing() {
        for (input, expected) in [
            ("open Steam", "steam"),
            ("launch Steam", "steam"),
            ("استیم رو باز کن", "استیم"),
            ("باز کن استیم", "استیم"),
            ("لطفا برنامه steam را اجرا کن", "steam"),
            ("پینتو باز کن", "Paint"),
            ("کیرا پینتو باز کن", "Paint"),
            ("پینت رو باز کن", "Paint"),
            ("مایکروسافت پینتو را اجرا کن", "Paint"),
            ("open mspaint.exe", "Paint"),
        ] {
            let call = parse_fast_command(input).unwrap_or_else(|| panic!("{input}"));
            assert_eq!(call.name, "desktop_open_app");
            assert_eq!(call.arguments["app"], expected);
        }
        for input in [
            "open Steam and type a password",
            "open notepad then type hello",
            "استیم رو باز کن و بعد رمز را وارد کن",
            "open C:/Windows/system32/cmd.exe",
            "open cmd",
        ] {
            assert!(parse_fast_command(input).is_none(), "{input}");
        }
    }

    #[test]
    fn quoted_text_is_the_only_direct_typing_fast_path() {
        let english = parse_fast_command(r#"type "Hello, AOne!" "#).unwrap();
        assert_eq!(english.name, "desktop_type_text");
        assert_eq!(english.arguments["text"], "Hello, AOne!");
        let persian = parse_fast_command("تایپ کن «سلام دنیا»").unwrap();
        assert_eq!(persian.name, "desktop_type_text");
        assert_eq!(persian.arguments["text"], "سلام دنیا");
        let polite = parse_fast_command(r#"please type "quoted text""#).unwrap();
        assert_eq!(polite.arguments["text"], "quoted text");
        let explicit_type_text = parse_fast_command(r#"type text "second payload""#).unwrap();
        assert_eq!(explicit_type_text.arguments["text"], "second payload");
        let polite_persian = parse_fast_command("لطفا تایپ کن «متن نقل قول‌شده»").unwrap();
        assert_eq!(polite_persian.arguments["text"], "متن نقل قول‌شده");
        assert!(parse_fast_command("type hello world").is_none());
        assert!(parse_fast_command(r#"type "hello" and scroll down"#).is_none());
        assert!(parse_fast_command(r#"type "" "#).is_none());
        assert!(parse_fast_command(&format!(r#"type "{}""#, "x".repeat(2049))).is_none());
    }

    #[test]
    fn scroll_supports_notches_pages_and_bounded_numeric_amounts() {
        let page = parse_fast_command("page down").unwrap();
        assert_eq!(page.name, "desktop_scroll");
        assert_eq!(page.arguments["amount"], 10);
        let numeric = parse_fast_command("scroll up 4").unwrap();
        assert_eq!(numeric.arguments["direction"], "up");
        assert_eq!(numeric.arguments["amount"], 4);
        let persian = parse_fast_command("اسکرول پایین ۵").unwrap();
        assert_eq!(persian.arguments["direction"], "down");
        assert_eq!(persian.arguments["amount"], 5);
        for invalid in [
            "scroll down 0",
            "scroll down 11",
            "scroll down 3 times",
            "page down and click",
        ] {
            assert!(parse_fast_command(invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn scroll_repeat_requires_the_immediately_previous_scroll_and_recent_success() {
        let scroll = parse_fast_command("اسکرول پایین").unwrap();
        let history = vec![
            Message::new("user", "اسکرول پایین"),
            Message::new("assistant", "scrolled down 3"),
            Message::new("user", "again"),
        ];
        let again =
            parse_fast_command_with_history_and_scroll("again", &history, Some(&scroll)).unwrap();
        assert_eq!(again.name, "desktop_scroll");
        assert_eq!(again.arguments["direction"], "down");
        assert_eq!(again.arguments["amount"], 3);
        let more =
            parse_fast_command_with_history_and_scroll("a little more", &history, Some(&scroll))
                .unwrap();
        assert_eq!(more.arguments["direction"], "down");
        assert_eq!(more.arguments["amount"], 1);
        assert!(parse_fast_command_with_history_and_scroll("again", &history, None).is_none());
        let interrupted = vec![
            Message::new("user", "اسکرول پایین"),
            Message::new("user", "open notepad"),
            Message::new("user", "again"),
        ];
        assert!(
            parse_fast_command_with_history_and_scroll("again", &interrupted, Some(&scroll))
                .is_none()
        );
    }

    #[test]
    fn recent_user_messages_keeps_only_the_two_latest_user_turns_in_order() {
        let history = vec![
            Message::new("user", "old request"),
            Message::new("assistant", "old answer"),
            Message::new("user", "استیم رو باز کن"),
            Message::new("assistant", "در حال اجرا"),
            Message::new("user", "دوباره امتحان کن"),
            Message::new("assistant", "خطا"),
        ];
        let recent = recent_user_messages(&history);
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].content, "استیم رو باز کن");
        assert_eq!(recent[1].content, "دوباره امتحان کن");
        assert!(recent.iter().all(|message| message.role == "user"));
    }

    #[test]
    fn retry_repeats_only_the_immediately_preceding_app_launch_request() {
        let history = vec![
            Message::new("user", "استیم رو باز کن"),
            Message::new("assistant", "I could not open it."),
            Message::new("user", "دوباره امتحان کن"),
        ];
        let call = parse_fast_command_with_history("دوباره امتحان کن", &history).unwrap();
        assert_eq!(call.name, "desktop_open_app");
        assert_eq!(call.arguments["app"], "استیم");

        let unrelated = vec![
            Message::new("user", "استیم رو باز کن"),
            Message::new("user", "وضعیت سیستم را نشان بده"),
            Message::new("assistant", "در حال بررسی."),
            Message::new("user", "دوباره امتحان کن"),
        ];
        assert!(parse_fast_command_with_history("دوباره امتحان کن", &unrelated).is_none());
        let interrupted = vec![
            Message::new("user", "استیم رو باز کن"),
            Message::new("assistant", "درخواست قبلی با خطا متوقف شد."),
        ];
        let retry_without_current_turn_in_history =
            parse_fast_command_with_history("دوباره امتحان کن", &interrupted).unwrap();
        assert_eq!(
            retry_without_current_turn_in_history.arguments["app"],
            "استیم"
        );
        assert!(parse_fast_command_with_history("دوباره امتحان کن", &[]).is_none());
    }

    #[test]
    fn batch_limit_and_validation_reject_before_running() {
        let p = port("");
        let big: Vec<Action> = (0..9).map(|i| act(&format!("a{i}"), "t")).collect();
        assert!(matches!(
            dispatch_actions(&p, &big, &AtomicBool::new(false)),
            Dispatch::Rejected(_)
        ));
        let dup = vec![act("a", "t"), act("a", "u")];
        assert!(matches!(
            dispatch_actions(&p, &dup, &AtomicBool::new(false)),
            Dispatch::Rejected(_)
        ));
        let mut bad = act("b", "t");
        bad.call.arguments = json!([1]);
        assert!(matches!(
            dispatch_actions(&p, &[act("a", "t"), bad], &AtomicBool::new(false)),
            Dispatch::Rejected(_)
        ));
        assert!(names(&p).is_empty());
        let eight: Vec<Action> = (0..8).map(|i| act(&format!("a{i}"), "t")).collect();
        assert!(matches!(
            dispatch_actions(&p, &eight, &AtomicBool::new(false)),
            Dispatch::Ran(_)
        ));
    }

    #[test]
    fn order_kept_and_failure_stops_without_retry() {
        let p = port("b");
        let r = dispatch_actions(
            &p,
            &[act("1", "a"), act("2", "b"), act("3", "c")],
            &AtomicBool::new(false),
        );
        assert_eq!(names(&p), vec!["a", "b"]);
        assert_eq!(
            r,
            Dispatch::Ran(vec![
                Step::Done("ok a".into()),
                Step::Failed("boom".into()),
                Step::Skipped
            ])
        );
    }

    #[test]
    fn postcondition_is_checked_and_failure_stops() {
        let p = port("");
        let mut a = act("1", "set");
        a.post = Some(PostCondition {
            call: ToolCall {
                id: "v".into(),
                name: "get".into(),
                arguments: json!({}),
            },
            expect_contains: "never".into(),
        });
        let r = dispatch_actions(&p, &[a, act("2", "next")], &AtomicBool::new(false));
        assert_eq!(
            r,
            Dispatch::Ran(vec![
                Step::PostConditionFailed("ok get".into()),
                Step::Skipped
            ])
        );
        assert_eq!(names(&p), vec!["set", "get"]);
    }

    #[test]
    fn percentiles_are_nearest_rank() {
        let mut l = LatencyRecorder::default();
        assert!(l.summary().is_none());
        for ms in 1..=100u64 {
            l.record(Duration::from_millis(ms));
        }
        let s = l.summary();
        assert_eq!(
            s.map(|s| (s.count, s.p50, s.p95, s.p99)),
            Some((
                100,
                Duration::from_millis(50),
                Duration::from_millis(95),
                Duration::from_millis(99)
            ))
        );
    }
    /// Local-only harness: prints p50/p95/p99 for the fast path and a 3-action dispatch.
    #[test]
    fn latency_harness_reports_local_percentiles() {
        let p = port("");
        let batch = [act("1", "a"), act("2", "b"), act("3", "c")];
        let (mut fast, mut disp) = (LatencyRecorder::default(), LatencyRecorder::default());
        for _ in 0..500 {
            let c = fast.time(|| parse_fast_command("health"));
            assert!(c.is_some());
            let r = disp.time(|| dispatch_actions(&p, &batch, &AtomicBool::new(false)));
            assert!(matches!(r, Dispatch::Ran(_)));
        }
        for (label, rec) in [("fast_parse", &fast), ("dispatch3", &disp)] {
            let s = rec.summary();
            assert!(s.is_some());
            if let Some(s) = s {
                assert!(s.p50 <= s.p95 && s.p95 <= s.p99);
                println!(
                    "local {label} n={} p50={:?} p95={:?} p99={:?}",
                    s.count, s.p50, s.p95, s.p99
                );
            }
        }
    }
}
