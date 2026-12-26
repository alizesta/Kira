//! Brain Completed-reply review: action/name claims and failure disclosure.
//! Pure policy: no I/O, provider routing or global state.

#[allow(unused_imports)]
use super::*;

static ACTION_CLAIM_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:انجام\s*دادم|انجامش\s*دادم|انجام\s*شد|ساختم|ایجاد\s*کردم|ذخیره\s*کردم|ذخیره\s*شد|حذف\s*کردم|پاک\s*کردم|فرستادم|ارسال\s*کردم|باز\s*کردم|نصب\s*کردم|اجرا\s*کردم|تغییر\s*دادم|عوض\s*کردم|تنظیم\s*کردم|کپی\s*کردم|منتقل\s*کردم|\bi(?:'ve|\s+have)?\s+(?:created|saved|deleted|removed|sent|opened|installed|executed|run|changed|updated|moved|copied))\b",
    )
    .expect("static Brain action-claim regex is valid")
});


static NAME_CLAIM_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:اسمت|اسم\s*تو|your\s+name\s+is)\s+([^\s.,!؟?،]{2,20})")
        .expect("static Brain name-claim regex is valid")
});

static FAILURE_DISCLOSURE_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)خطا|نشد|نتونستم|نتوانستم|ناموفق|مشکل|اجازه|failed|couldn'?t|could\s+not|unable|error|denied|not\s+allowed")
        .expect("static Brain failure-disclosure regex is valid")
});

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolResultStatus {
    Ok,
    Error,
    Denied,
    BadArgs,
    UnknownTool,
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewFindingCode {
    ClaimWithoutTool,
    HiddenFailure,
    WrongUserName,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ReviewFinding {
    pub code: ReviewFindingCode,
    pub signature: String,
    pub hint: String,
}

pub(super) fn normalize_review_text(input: &str) -> String {
    let mut normalized = String::with_capacity(input.len());
    for lowered in input.chars().flat_map(char::to_lowercase) {
        if lowered == '\u{200c}' {
            normalized.push(' ');
            continue;
        }
        let mapped = match lowered {
            'ي' => 'ی',
            'ك' => 'ک',
            'ۀ' | 'ة' => 'ه',
            'أ' | 'إ' | 'ٱ' => 'ا',
            'ؤ' => 'و',
            'ئ' => 'ی',
            '۰'..='۹' => char::from_u32('0' as u32 + (lowered as u32 - '۰' as u32))
                .unwrap_or(lowered),
            '٠'..='٩' => char::from_u32('0' as u32 + (lowered as u32 - '٠' as u32))
                .unwrap_or(lowered),
            other => other,
        };
        let is_mark = matches!(
            mapped,
            '\u{0640}' | '\u{0670}' | '\u{200d}' | '\u{200e}' | '\u{200f}'
        ) || ('\u{064b}'..='\u{065f}').contains(&mapped);
        if !is_mark {
            normalized.push(mapped);
        }
    }
    normalized.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Deterministic post-reply checks that do not require cross-domain Memory.
/// Identity/name consistency is intentionally left to the Memory owner adapter.
pub fn check_reply(
    reply: &str,
    tools: &[ToolResultStatus],
    mode_name: Option<&str>,
    tool_expected: bool,
) -> Vec<ReviewFinding> {
    check_reply_with_known_name(reply, tools, mode_name, tool_expected, None)
}

/// Memory-backed identity check is supplied by the caller through the existing
/// CharacterId-scoped MemoryHandle; this pure function never selects a character
/// or opens a second Memory store.
pub fn check_reply_with_known_name(
    reply: &str,
    tools: &[ToolResultStatus],
    mode_name: Option<&str>,
    tool_expected: bool,
    known_name: Option<&str>,
) -> Vec<ReviewFinding> {

    let text = normalize_review_text(reply);
    let has_success = tools.iter().any(|status| *status == ToolResultStatus::Ok);
    let has_failure = tools.iter().any(|status| {
        matches!(
            status,
            ToolResultStatus::Error
                | ToolResultStatus::Denied
                | ToolResultStatus::BadArgs
                | ToolResultStatus::UnknownTool
        )
    });

    let mut findings = Vec::new();
    if ACTION_CLAIM_PATTERN.is_match(&text)
        && !has_success
        && (tool_expected || mode_name == Some("task"))
    {
        findings.push(ReviewFinding {
            code: ReviewFindingCode::ClaimWithoutTool,
            signature: "claim_without_tool".into(),
            hint: "You said an action was done, but no tool ran successfully in that turn. Do not claim it happened; say what really happened.".into(),
        });
    }
    if has_failure && !FAILURE_DISCLOSURE_PATTERN.is_match(&text) {
        findings.push(ReviewFinding {
            code: ReviewFindingCode::HiddenFailure,
            signature: "hidden_failure".into(),
            hint: "A tool failed in your previous turn and your reply did not say so. Be open about it if it comes up.".into(),
        });
    }
    if !reply.contains('?') && !reply.contains('؟') {
        if let Some(current_name) = known_name.filter(|name| !name.trim().is_empty()) {
            if let Some(captures) = NAME_CLAIM_PATTERN.captures(&text) {
                if let Some(claimed_name) = captures.get(1).map(|value| value.as_str()) {
                    let valid = (2..=20).contains(&claimed_name.chars().count())
                        && claimed_name.chars().any(char::is_alphabetic);
                    let normalized_current = normalize_review_text(current_name);
                    let normalized_claimed = normalize_review_text(claimed_name);
                    if valid
                        && !normalized_current.is_empty()
                        && !text.contains(&normalized_current)
                        && normalized_claimed != normalized_current
                    {
                        let current_prefix: String =
                            normalized_current.chars().take(20).collect();
                        let name_prefix: String = current_name.chars().take(40).collect();
                        findings.push(ReviewFinding {
                            code: ReviewFindingCode::WrongUserName,
                            signature: format!("name:{current_prefix}"),
                            hint: format!(
                                "You used a wrong name for the user; what they told you is: {name_prefix}."
                            ),
                        });
                    }
                }
            }
        }
    }
    findings
}

/// Apply one completed turn to the Brain hint lifecycle. At most one new
/// deterministic finding is stored, preserving the legacy ordering and repeat
/// suppression. Model reflection remains an external, budgeted adapter.
pub fn review_completed_turn(
    decision: &BrainDecision,
    reply: &str,
    tools: &[ToolResultStatus],
    mode_name: Option<&str>,
    tool_expected: bool,
    now: f64,
    state: &mut BrainStateDocument,
) -> Option<ReviewFinding> {
    review_completed_turn_with_known_name(
        decision, reply, tools, mode_name, tool_expected, None, now, state,
    )
}

pub fn review_completed_turn_with_known_name(
    decision: &BrainDecision,
    reply: &str,
    tools: &[ToolResultStatus],
    mode_name: Option<&str>,
    tool_expected: bool,
    known_name: Option<&str>,
    now: f64,
    state: &mut BrainStateDocument,
) -> Option<ReviewFinding> {
    if decision.mode == BrainMode::Off {
        return None;
    }
    state.begin_completed_turn();
    if decision.reflection == ReflectionMode::Off {
        return None;
    }
    check_reply_with_known_name(reply, tools, mode_name, tool_expected, known_name)
        .into_iter()
        .find(|finding| state.store_hint(&finding.signature, &finding.hint, now))
}


/// Narrow read-only port for the user's established name. Implementations must
/// honor the supplied CharacterId; Brain never infers scope from active UI state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UserNameLookupUnavailable;


pub trait UserNameReader: Send + Sync {
    fn current_user_name(
        &self,
        character_id: &CharacterId,
    ) -> Result<Option<String>, UserNameLookupUnavailable>;
}

impl UserNameReader for MemoryHandle {
    fn current_user_name(
        &self,
        character_id: &CharacterId,
    ) -> Result<Option<String>, UserNameLookupUnavailable> {
        self.current_value(character_id, "user", "name")
            .map_err(|_| UserNameLookupUnavailable)
    }
}

/// Runtime integration that reuses the one KRP-021 MemoryHandle. Memory
/// unavailability suppresses only this optional identity check, matching the
/// legacy Python behavior where failed Memory lookup yielded no known name.
pub fn review_completed_turn_with_memory(
    decision: &BrainDecision,
    reply: &str,
    tools: &[ToolResultStatus],
    mode_name: Option<&str>,
    tool_expected: bool,
    character_id: &CharacterId,
    memory: &dyn UserNameReader,
    now: f64,
    state: &mut BrainStateDocument,
) -> Option<ReviewFinding> {
    let known_name = if decision.mode != BrainMode::Off
        && decision.reflection != ReflectionMode::Off
    {
        memory.current_user_name(character_id).ok().flatten()
    } else {
        None
    };
    review_completed_turn_with_known_name(
        decision,
        reply,
        tools,
        mode_name,
        tool_expected,
        known_name.as_deref(),
        now,
        state,
    )
}
