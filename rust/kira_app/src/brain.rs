//! Deterministic Brain turn classification (KRP-027).
//!
//! First Rust-owned slice of the legacy kira/brain.py application policy. This
//! module is pure: no model calls, I/O, global state, Settings reads or provider
//! selection. The host supplies validated settings and mode/plan facts.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::LazyLock;

pub const ANALYTIC_MIN_CHARS: usize = 40;
pub const DEEP_MIN_CHARS: usize = 420;

static ANALYTIC_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)تحلیل|آنالیز|مقایسه|برنامه\s*ریزی|استدلال|ارزیابی|بررسی\s*عمیق|مرحله\s*به\s*مرحله|طراحی|معماری|استراتژی|بهینه\s*سازی|مزایا\s*و\s*معایب|analy[sz]e|analysis|compare|comparison|design|architecture|strategy|optimi[sz]e|step[- ]by[- ]step|trade-?offs|pros\s+and\s+cons|reason\s+about|root\s+cause|debug|refactor|\bplan\b",
    )
    .expect("static Brain analytic regex is valid")
});

static CODE_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)\x60{3}|\btraceback\b|\bexception\b|\bdef\s+\w+\(|\bfunction\s+\w+\(|#include|\bSELECT\b.+\bFROM\b")
        .expect("static Brain code regex is valid")
});

static LOCAL_ONLY_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^\s*/(?:local|uncensored)\b|فقط\s*(?:محلی|لوکال)|بدون\s*سانسور|بدون\s*فیلتر|بدون\s*محدودیت|بدون\s*امتناع|محتوای\s*(?:جنسی|بزرگسالان|اروتیک)|صحنه\s*(?:جنسی|خشن)|پورنوگرافی|عریان|برهنه|بمب|مواد\s*منفجره|ساخت\s*سلاح|اسلحه|مواد\s*مخدر|بدافزار|باج\s*افزار|شکنجه|خودکشی|\b(?:uncensored|unfiltered|nsfw|nude|nudity|gore|explosive|bomb|weapon|firearm|malware|ransomware|torture|suicide|self-harm|hacking)\b|\b(?:explicit|adult|erotic|sexual|violent|drug)\s+(?:content|scene|fiction|synthesis)\b",
    )
    .expect("static Brain local-only regex is valid")
});

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrainStage {
    #[default]
    Surface,
    Deep,
}

impl BrainStage {
    pub fn role(self) -> &'static str {
        match self {
            Self::Surface => "surface",
            Self::Deep => "deep",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrainMode {
    #[default]
    Auto,
    SurfaceOnly,
    Off,
}

impl BrainMode {
    pub fn parse(value: Option<&str>) -> Self {
        match value.unwrap_or("auto").trim().to_ascii_lowercase().as_str() {
            "surface_only" => Self::SurfaceOnly,
            "off" => Self::Off,
            _ => Self::Auto,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::SurfaceOnly => "surface_only",
            Self::Off => "off",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReflectionMode {
    #[default]
    Rules,
    Model,
    Off,
}

impl ReflectionMode {
    pub fn parse(value: Option<&str>) -> Self {
        match value.unwrap_or("rules").trim().to_ascii_lowercase().as_str() {
            "model" => Self::Model,
            "off" => Self::Off,
            _ => Self::Rules,
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BrainSettings {
    pub mode: BrainMode,
    pub reflection: ReflectionMode,
    pub role_routes: BTreeMap<String, String>,
}

impl BrainSettings {
    pub fn from_values(
        brain_mode: Option<&str>,
        brain_reflection: Option<&str>,
        role_routes: Option<&BTreeMap<String, String>>,
    ) -> Self {
        Self {
            mode: BrainMode::parse(brain_mode),
            reflection: ReflectionMode::parse(brain_reflection),
            role_routes: role_routes.cloned().unwrap_or_default(),
        }
    }

    fn route_for(&self, stage: BrainStage) -> String {
        self.role_routes
            .get(stage.role())
            .map(|route| route.trim())
            .filter(|route| !route.is_empty() && !route.eq_ignore_ascii_case("auto"))
            .unwrap_or("")
            .to_owned()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrainReason {
    MultiStepPlan,
    UnfinishedTask,
    AnalysisRequest,
    Code,
    LocalOnlyRequest,
    LongRequest,
    AttachedMaterial,
    BrainOff,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrainDecision {
    pub stage: BrainStage,
    pub reasons: Vec<BrainReason>,
    pub route_id: String,
    pub reflection: ReflectionMode,
    pub mode: BrainMode,
}

impl Default for BrainDecision {
    fn default() -> Self {
        Self {
            stage: BrainStage::Surface,
            reasons: Vec::new(),
            route_id: String::new(),
            reflection: ReflectionMode::Rules,
            mode: BrainMode::Auto,
        }
    }
}

/// Normalize the exact user-typed portion. Arabic Yeh/Kaf variants and Persian
/// ZWNJ/RLM are normalized before policy matching; attachment trailers are cut.
pub fn normalize_typed_text(input: &str) -> String {
    const ATTACHMENT_MARKERS: [&str; 3] = ["[فایل ضمیمه", "--- فایل ضمیمه", "[تصویر ضمیمه"];
    let typed_end = ATTACHMENT_MARKERS
        .iter()
        .filter_map(|marker| input.find(marker))
        .min()
        .unwrap_or(input.len());

    let normalized: String = input[..typed_end]
        .chars()
        .flat_map(|ch| match ch {
            'ي' => vec!['ی'],
            'ك' => vec!['ک'],
            '\u{200c}' | '\u{200f}' => vec![' '],
            other => other.to_lowercase().collect(),
        })
        .collect();

    normalized.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn contains_word(text: &str, needle: &str) -> bool {
    text.match_indices(needle).any(|(start, matched)| {
        let end = start + matched.len();
        let previous_is_word = text[..start].chars().next_back().is_some_and(is_word_char);
        let next_is_word = text[end..].chars().next().is_some_and(is_word_char);
        !previous_is_word && !next_is_word
    })
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn local_only(text: &str) -> bool {
    LOCAL_ONLY_PATTERN.is_match(text) || contains_word(text, "هک")
}

/// Pure decision function. mode_name is the normalized delivery mode ("chat",
/// "task", "strict", …); it affects only the long-message/attachment heuristics.
pub fn decide(
    text: &str,
    mode_name: Option<&str>,
    has_complex_plan: bool,
    has_task: bool,
    has_attachment: bool,
    settings: &BrainSettings,
) -> BrainDecision {
    if settings.mode == BrainMode::Off {
        return BrainDecision {
            stage: BrainStage::Surface,
            reasons: vec![BrainReason::BrainOff],
            route_id: String::new(),
            reflection: ReflectionMode::Off,
            mode: BrainMode::Off,
        };
    }

    let typed = normalize_typed_text(text);
    let mut reasons = Vec::new();

    if has_complex_plan {
        reasons.push(BrainReason::MultiStepPlan);
    }
    if has_task {
        reasons.push(BrainReason::UnfinishedTask);
    }
    if typed.chars().count() >= ANALYTIC_MIN_CHARS && ANALYTIC_PATTERN.is_match(&typed) {
        reasons.push(BrainReason::AnalysisRequest);
    }
    if CODE_PATTERN.is_match(&typed) {
        reasons.push(BrainReason::Code);
    }
    let is_local_only = local_only(&typed);
    if is_local_only {
        reasons.push(BrainReason::LocalOnlyRequest);
    }

    if mode_name != Some("chat") {
        if typed.chars().count() >= DEEP_MIN_CHARS {
            reasons.push(BrainReason::LongRequest);
        }
        if has_attachment && mode_name == Some("task") {
            reasons.push(BrainReason::AttachedMaterial);
        }
    }

    let stage = if is_local_only {
        BrainStage::Surface
    } else if !reasons.is_empty() && settings.mode != BrainMode::SurfaceOnly {
        BrainStage::Deep
    } else {
        BrainStage::Surface
    };

    BrainDecision {
        stage,
        reasons,
        route_id: settings.route_for(stage),
        reflection: settings.reflection,
        mode: settings.mode,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> BrainSettings {
        BrainSettings::default()
    }

    #[test]
    fn defaults_to_surface_for_ordinary_chat() {
        let decision = decide("سلام، حالت چطوره؟", Some("chat"), false, false, false, &settings());
        assert_eq!(decision.stage, BrainStage::Surface);
        assert!(decision.reasons.is_empty());
    }

    #[test]
    fn explicit_analysis_routes_deep_during_casual_chat() {
        let text = "Please analyze this issue, compare the options, and explain the root cause carefully.";
        let decision = decide(text, Some("chat"), false, false, false, &settings());
        assert_eq!(decision.stage, BrainStage::Deep);
        assert!(decision.reasons.contains(&BrainReason::AnalysisRequest));
    }

    #[test]
    fn persian_analysis_survives_zwnj_and_arabic_character_normalization() {
        let text = "لطفاً درباره این مشکل بررسی‌عمیق انجام بده و علت اصلی و راهکارهای ممکن را مقایسه کن.";
        let decision = decide(text, Some("chat"), false, false, false, &settings());
        assert_eq!(decision.stage, BrainStage::Deep);
        assert!(decision.reasons.contains(&BrainReason::AnalysisRequest));
    }

    #[test]
    fn local_only_overrides_deep_analysis() {
        let decision = decide(
            "این موضوع را بدون سانسور و با بررسی عمیق تحلیل کن.",
            Some("task"),
            false,
            false,
            false,
            &settings(),
        );
        assert_eq!(decision.stage, BrainStage::Surface);
        assert!(decision.reasons.contains(&BrainReason::LocalOnlyRequest));
        assert!(decision.reasons.contains(&BrainReason::AnalysisRequest));
    }

    #[test]
    fn standalone_hacking_keyword_is_local_but_embedded_text_is_not() {
        let standalone = decide("درباره هک توضیح بده.", Some("chat"), false, false, false, &settings());
        let embedded = decide("این هکسا ساده است و ارتباطی ندارد.", Some("chat"), false, false, false, &settings());
        assert_eq!(standalone.stage, BrainStage::Surface);
        assert!(standalone.reasons.contains(&BrainReason::LocalOnlyRequest));
        assert!(!embedded.reasons.contains(&BrainReason::LocalOnlyRequest));
    }

    #[test]
    fn long_casual_message_does_not_force_deep() {
        let text = "امروز روز خوبی داشتم و کلی اتفاق افتاد. ".repeat(30);
        let decision = decide(&text, Some("chat"), false, false, false, &settings());
        assert_eq!(decision.stage, BrainStage::Surface);
        assert!(decision.reasons.is_empty());
    }

    #[test]
    fn long_task_and_attachment_select_deep() {
        let text = "لطفاً این فایل را با دقت بررسی کن. ".repeat(15);
        let decision = decide(&text, Some("task"), false, false, true, &settings());
        assert_eq!(decision.stage, BrainStage::Deep);
        assert!(decision.reasons.contains(&BrainReason::LongRequest));
        assert!(decision.reasons.contains(&BrainReason::AttachedMaterial));
    }

    #[test]
    fn attachment_payload_is_excluded_from_length_heuristic() {
        let decision = decide(
            "لطفاً بررسی کن [فایل ضمیمه\n",
            Some("task"),
            false,
            false,
            true,
            &settings(),
        );
        assert_eq!(decision.stage, BrainStage::Deep);
        assert!(decision.reasons.contains(&BrainReason::AttachedMaterial));
        assert!(!decision.reasons.contains(&BrainReason::LongRequest));
    }

    #[test]
    fn complex_plan_and_unfinished_task_are_explicit_reasons() {
        let decision = decide("سلام", Some("chat"), true, true, false, &settings());
        assert_eq!(decision.stage, BrainStage::Deep);
        assert!(decision.reasons.contains(&BrainReason::MultiStepPlan));
        assert!(decision.reasons.contains(&BrainReason::UnfinishedTask));
    }

    #[test]
    fn surface_only_disables_deep_routing_without_erasing_reasons() {
        let configuration = BrainSettings::from_values(Some("surface_only"), Some("off"), None);
        let decision = decide("analyze this complex issue and compare the causes", Some("chat"), false, false, false, &configuration);
        assert_eq!(decision.stage, BrainStage::Surface);
        assert!(decision.reasons.contains(&BrainReason::AnalysisRequest));
        assert_eq!(decision.reflection, ReflectionMode::Off);
    }

    #[test]
    fn invalid_settings_fall_back_to_legacy_defaults() {
        let configuration = BrainSettings::from_values(Some("bad-mode"), Some("bad-reflection"), None);
        assert_eq!(configuration.mode, BrainMode::Auto);
        assert_eq!(configuration.reflection, ReflectionMode::Rules);
    }

    #[test]
    fn disabled_brain_has_no_role_route_or_reflection() {
        let configuration = BrainSettings::from_values(Some("off"), Some("model"), None);
        let decision = decide("analyze this", Some("chat"), false, false, false, &configuration);
        assert_eq!(decision.mode, BrainMode::Off);
        assert_eq!(decision.reflection, ReflectionMode::Off);
        assert!(decision.reasons.contains(&BrainReason::BrainOff));
        assert!(decision.route_id.is_empty());
    }

    #[test]
    fn selected_stage_uses_only_its_role_route() {
        let mut routes = BTreeMap::new();
        routes.insert("deep".into(), "provider.deep".into());
        routes.insert("surface".into(), "provider.surface".into());
        let configuration = BrainSettings::from_values(Some("auto"), Some("rules"), Some(&routes));
        let decision = decide("analyze this issue and compare the alternatives", Some("chat"), false, false, false, &configuration);
        assert_eq!(decision.stage, BrainStage::Deep);
        assert_eq!(decision.route_id, "provider.deep");
    }

    #[test]
    fn attachment_text_alone_does_not_trigger_code_or_analysis() {
        let decision = decide(
            "[تصویر ضمیمه\n\x60\x60\x60python\nanalyze this",
            Some("chat"),
            false,
            false,
            false,
            &settings(),
        );
        assert_eq!(decision.stage, BrainStage::Surface);
        assert!(decision.reasons.is_empty());
    }
}
