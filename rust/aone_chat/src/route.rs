//! Deterministic route policy, independent from provider health and execution state.
use std::collections::{HashMap, HashSet};

pub const LOCAL_ONLY: &str = "local_only";
pub const CLOUD_PERMITTED: &str = "cloud_permitted";
const PROTECTED_ROLES: [&str; 4] = ["surface", "deep", "reflection", "memory"];
const FAST_LOCAL_MODEL: &str = "qwen2.5:3b";
const FAST_CLOUD_MODEL: &str = "gemini-flash-lite-latest";
// Gemini Helium replaced Gemini 4 Hydrogen on 2026-12-18: same price, over 40% fewer output tokens
// at the default thinking level (Google-reported), multimodal input and tool calling.
const HEAVY_MODELS: [&str; 3] = ["gemini-helium", "gemini-4-hydrogen", "gemini-3.8-flash"];
/// Gemini models used for screen and image understanding, in priority order. Kept apart from
/// HEAVY_MODELS so vision can change without moving chat reasoning. All are multimodal and on the
/// Gemini API free tier (2026-12-20); a route whose model is not listed here is tried after them.
pub const VISION_MODELS: [&str; 4] =
    ["gemini-helium", "gemini-4-hydrogen", "gemini-3.8-flash", "gemini-3.6-flash"];

/// Models tried after the configured Google model when it fails (503 overload, quota, ...). All are
/// multimodal and on the free tier, so a screenshot survives the switch.
pub const CHAT_FALLBACK_MODELS: [&str; 4] =
    ["gemini-3.8-flash", "gemini-helium", "gemini-3.6-flash", "gemini-3.5-flash-lite"];

/// Puts the model the owner picked for chat ahead of the plan, on the Google route. Anything that
/// is not a Gemini model id (including the empty "automatic" choice) leaves the plan alone.
pub fn prefer_model(mut plan: Vec<Route>, model: &str) -> Vec<Route> {
    if !model.starts_with("gemini-") {
        return plan;
    }
    let Some(base) = plan.iter().find(|r| r.is_google).cloned() else {
        return plan;
    };
    let chosen = match plan.iter().position(|r| r.is_google && r.model.eq_ignore_ascii_case(model)) {
        Some(at) => plan.remove(at),
        None => Route { id: format!("{}-chosen-{model}", base.id), model: model.to_owned(), ..base },
    };
    plan.insert(0, chosen);
    plan
}

/// Appends one route per fallback model after the planned routes, cloned from the first Google
/// route. Without a Google route in the plan nothing is added: this never admits a new provider.
pub fn with_model_fallbacks(plan: Vec<Route>) -> Vec<Route> {
    with_fallback_models(plan, &[])
}

/// Same, with the owner's ordered choice from the model catalogue; an empty choice keeps the
/// built-in order.
pub fn with_fallback_models(mut plan: Vec<Route>, chosen: &[String]) -> Vec<Route> {
    let Some(base) = plan.iter().find(|r| r.is_google).cloned() else {
        return plan;
    };
    let models: Vec<&str> = if chosen.is_empty() {
        CHAT_FALLBACK_MODELS.to_vec()
    } else {
        chosen.iter().map(String::as_str).collect()
    };
    let mut picked = None;
    for model in models {
        let model = match model.strip_prefix('!') {
            Some(name) => {
                picked = Some(name);
                name
            }
            None => model,
        };
        if plan.iter().any(|r| r.is_google && r.model.eq_ignore_ascii_case(model)) {
            continue;
        }
        let mut route = base.clone();
        route.id = format!("{}-fallback-{model}", base.id);
        route.model = model.to_owned();
        plan.push(route);
    }
    match picked {
        Some(model) => prefer_model(plan, model),
        None => plan,
    }
}

#[cfg(test)]
mod fallback_tests {
    use super::*;

    fn google(model: &str) -> Route {
        Route {
            minimal_thinking: false,
            id: "gemini".into(),
            provider: "google".into(),
            model: model.into(),
            kind: Kind::Cloud,
            is_google: true,
            supports_vision: true,
            vision_enabled: true,
        }
    }

    #[test]
    fn fallbacks_follow_the_configured_model_without_duplicates() {
        let plan = with_model_fallbacks(vec![google("gemini-3.8-flash")]);
        let models: Vec<&str> = plan.iter().map(|r| r.model.as_str()).collect();
        assert_eq!(
            models,
            ["gemini-3.8-flash", "gemini-helium", "gemini-3.6-flash", "gemini-3.5-flash-lite"]
        );
        let mut ids: Vec<&str> = plan.iter().map(|r| r.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), plan.len());
        assert!(with_model_fallbacks(Vec::new()).is_empty());

        let chosen = vec!["gemini-helium".to_owned(), "gemini-3.8-flash".to_owned()];
        let plan = with_fallback_models(vec![google("gemini-3.8-flash")], &chosen);
        let models: Vec<&str> = plan.iter().map(|r| r.model.as_str()).collect();
        assert_eq!(models, ["gemini-3.8-flash", "gemini-helium"]);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Local,
    Cloud,
}

#[derive(Clone, Debug)]
pub struct Route {
    pub id: String,
    pub provider: String,
    pub model: String,
    pub kind: Kind,
    pub is_google: bool,
    pub supports_vision: bool,
    pub vision_enabled: bool,
    pub minimal_thinking: bool,
}

#[derive(Clone, Debug)]
pub struct PolicySettings {
    pub network_policy: String,
    pub role_provider_allowlist: HashMap<String, Vec<String>>,
    pub role_route_models: HashMap<String, Vec<String>>,
    pub role_minimal_thinking: HashMap<String, bool>,
    pub minimal_thinking: bool,
    pub manual_route_id: String,
    pub failover_enabled: bool,
}

impl Default for PolicySettings {
    fn default() -> Self {
        Self {
            network_policy: LOCAL_ONLY.into(),
            role_provider_allowlist: HashMap::new(),
            role_route_models: HashMap::new(),
            role_minimal_thinking: HashMap::new(),
            minimal_thinking: false,
            manual_route_id: String::new(),
            failover_enabled: true,
        }
    }
}

/// Fail closed: only the exact cloud_permitted value authorizes cloud routes.
pub fn normalize_network_policy(value: &str) -> &'static str {
    if value.trim().eq_ignore_ascii_case(CLOUD_PERMITTED) {
        CLOUD_PERMITTED
    } else {
        LOCAL_ONLY
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RouteDecision {
    pub route_id: String,
    pub allowed: bool,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Query<'a> {
    pub role: &'a str,
    pub preferred_route_id: &'a str,
    pub vision_only: bool,
}

fn lc(s: &str) -> String {
    s.trim().to_lowercase()
}

fn surface_rank(r: &Route) -> u8 {
    let m = lc(&r.model);
    if m == FAST_LOCAL_MODEL && r.kind == Kind::Local {
        0
    } else if m == FAST_CLOUD_MODEL && r.is_google {
        1
    } else if r.kind == Kind::Local {
        2
    } else {
        3
    }
}

fn heavy_rank(r: &Route) -> usize {
    if r.is_google {
        HEAVY_MODELS
            .iter()
            .position(|m| *m == lc(&r.model))
            .unwrap_or(HEAVY_MODELS.len())
    } else {
        HEAVY_MODELS.len() + 1
    }
}

/// Stable vision ordering over the dedicated VISION_MODELS list that keeps an explicit preferred
/// route first. Google routes on a listed model come first, then other Google routes, then the rest.
pub fn prioritize_heavy_vision(routes: &[Route], preferred_id: &str) -> Vec<Route> {
    let mut items: Vec<Route> = routes.to_vec();
    let key = |r: &Route| {
        let pos = VISION_MODELS.iter().position(|m| *m == lc(&r.model));
        (
            if r.is_google && pos.is_some() {
                0
            } else if r.is_google {
                1
            } else {
                2
            },
            pos.unwrap_or(99),
        )
    };
    items.sort_by_key(key);
    if let Some(i) = items
        .iter()
        .position(|r| !preferred_id.is_empty() && r.id == preferred_id)
    {
        let p = items.remove(i);
        items.insert(0, p);
    }
    items
}

fn set_of(list: Option<&Vec<String>>) -> HashSet<String> {
    list.map(|l| l.iter().map(|v| lc(v)).filter(|v| !v.is_empty()).collect())
        .unwrap_or_default()
}

/// Bounded questions that should use minimal thinking (fast model).
/// These are short, factual questions about action status.
/// Returns true for Persian/English patterns matching action-status questions.
/// A bare greeting or thanks, which never needs a tool. Deliberately an exact list: words like
/// "ok" or "باشه" can approve a pending action, so they are not small talk.
pub fn is_small_talk(text: &str) -> bool {
    const PHRASES: &[&str] = &[
        "hi", "hello", "hey", "hi kira", "hello kira", "hey kira", "good morning", "good night",
        "how are you", "aone", "hello aone", "hi aone", "thanks", "thank you", "سلام", "سلام کیرا", "سلام ای\u{200c}وان", "سلام ای وان", "درود", "خوبی", "سلام خوبی",
        "چطوری", "سلام چطوری", "صبح بخیر", "شب بخیر", "مرسی", "ممنون", "ممنونم", "دمت گرم",
    ];
    let normalized = text
        .to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '\u{200c}'))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    PHRASES.contains(&normalized.as_str())
}

pub fn is_bounded_question(text: &str) -> bool {
    let text = text.trim().to_lowercase();
    // Keep this fast path deliberately narrow: a long/compound prompt must use the normal
    // reasoning route even if it happens to contain one of the status-question phrases.
    if text.is_empty()
        || text.chars().count() > 120
        || text.split_whitespace().count() > 10
    {
        return false;
    }
    let has_question_shape = text.ends_with('?')
        || text.ends_with('؟')
        || text.starts_with("آیا ")
        || text.starts_with("which ")
        || text.starts_with("is ")
        || text.starts_with("are ");
    if !has_question_shape {
        return false;
    }
    // English bounded question patterns
    const EN_PATTERNS: &[&str] = &[
        "is the step done",
        "is this risky",
        "which numbered element",
        "is it done",
        "step complete",
        "is it finished",
        "are we finished",
        "finished?",
        "done?",
        "complete?",
        "is it safe",
        "risky?",
        "which element",
        "element number",
        "step finished",
        "action done",
    ];
    // Persian bounded question patterns
    const FA_PATTERNS: &[&str] = &[
        "مرحله تموم",
        "مرحله تمام",
        "خطرناک",
        "خطر داره",
        "تکمیل شد",
        "انجام شد",
        "چندمین عنصر",
        "چندمین آیتم",
        "عنصر چندم",
        "مرحله چندم",
        "خطرناک هست",
        "خطرناک هست؟",
        "امن هست",
        "امن هست؟",
        "تمام شد",
        "انجام شده",
        "خطر؟",
        "امن؟",
    ];
    for pattern in EN_PATTERNS.iter().chain(FA_PATTERNS.iter()) {
        if text.contains(pattern) {
            return true;
        }
    }
    false
}

/// Get minimal_thinking setting for a role, with global default.
pub fn minimal_thinking_for_role(settings: &PolicySettings, role: &str) -> bool {
    settings
        .role_minimal_thinking
        .get(role)
        .copied()
        .unwrap_or(settings.minimal_thinking)
}

pub fn select(
    routes: &[Route],
    settings: &PolicySettings,
    q: Query<'_>,
) -> (Vec<Route>, Vec<RouteDecision>) {
    let mut decisions: Vec<(String, String)> = Vec::new();
    let mut current: Vec<Route> = routes.to_vec();
    let mut filter =
        |items: Vec<Route>, keep: &dyn Fn(&Route) -> bool, reason: &str| -> Vec<Route> {
            items
                .into_iter()
                .filter(|r| {
                    let ok = keep(r);
                    if !ok {
                        decisions.push((r.id.clone(), reason.into()));
                    }
                    ok
                })
                .collect()
        };
    let policy = normalize_network_policy(&settings.network_policy);
    if policy == LOCAL_ONLY {
        current = filter(current, &|r| r.kind == Kind::Local, "blocked_by_local_only");
    }
    let role = q.role;
    let has_list = settings.role_provider_allowlist.contains_key(role);
    let restricted = has_list || PROTECTED_ROLES.contains(&role);
    let allow = set_of(settings.role_provider_allowlist.get(role));
    let allowed =
        |r: &Route| allow.contains(&lc(&r.provider)) || (allow.contains("google") && r.is_google);
    let vision_role = q.vision_only && (role == "surface" || role == "deep");
    if restricted && !vision_role {
        current = filter(current, &allowed, "blocked_by_role_provider_allowlist");
    }
    if q.vision_only {
        current = filter(
            current,
            &|r| r.supports_vision,
            "route_does_not_support_vision",
        );
    }
    if vision_role {
        current = filter(
            current,
            &|r| r.is_google || r.vision_enabled,
            "vision_provider_not_google_or_explicitly_enabled",
        );
    }
    if !q.vision_only && settings.role_route_models.contains_key(role) {
        let models = set_of(settings.role_route_models.get(role));
        let local_surface = role == "surface" && allow.contains("ollama");
        let cloud_surface = role == "surface" && policy == CLOUD_PERMITTED;
        current = filter(
            current,
            &|r| {
                (local_surface && lc(&r.provider) == "ollama")
                    || (cloud_surface && r.kind == Kind::Cloud && allowed(r))
                    || models.contains(&lc(&r.model))
            },
            "blocked_by_role_model_allowlist",
        );
    }
    if role == "surface" && !q.vision_only && policy == CLOUD_PERMITTED {
        let (mut l, c): (Vec<Route>, Vec<Route>) =
            current.into_iter().partition(|r| r.kind == Kind::Local);
        l.extend(c);
        current = l;
    }
    if !q.vision_only && role == "surface" {
        current.sort_by_key(surface_rank);
    } else if !q.vision_only && role == "deep" {
        current.sort_by_key(heavy_rank);
    }
    let manual = (!settings.manual_route_id.is_empty())
        .then(|| {
            current
                .iter()
                .position(|r| r.id == settings.manual_route_id)
        })
        .flatten();
    let mut ordered = current.clone();
    if let Some(mi) = manual {
        let m = ordered.remove(mi);
        if settings.failover_enabled {
            ordered.insert(0, m);
        } else {
            for r in &ordered {
                decisions.push((r.id.clone(), "manual_failover_disabled".into()));
            }
            ordered = vec![m];
        }
    }
    let manual_id = manual.map(|_| settings.manual_route_id.clone());
    let mut preferred_id: Option<String> = None;
    if let Some(i) = ordered.iter().position(|r| r.id == q.preferred_route_id) {
        let p = ordered.remove(i);
        preferred_id = Some(p.id.clone());
        ordered.insert(0, p);
    }
    // Compute minimal_thinking for each route based on settings and bounded question detection
    // The bounded question check should be done by the caller (chat loop) and passed via request.
    for r in &mut ordered {
        r.minimal_thinking = minimal_thinking_for_role(settings, role);
    }
    let mut result: Vec<RouteDecision> = ordered
        .iter()
        .map(|r| RouteDecision {
            route_id: r.id.clone(),
            allowed: true,
            reason: if preferred_id.as_deref() == Some(&r.id) {
                "preferred_route"
            } else if manual_id.as_deref() == Some(&r.id) {
                "manual_route"
            } else {
                "priority_order"
            }
            .into(),
        })
        .collect();
    let selected: HashSet<&str> = ordered.iter().map(|r| r.id.as_str()).collect();
    let decided: HashSet<String> = decisions.iter().map(|(i, _)| i.clone()).collect();
    for r in routes {
        if !selected.contains(r.id.as_str()) && !decided.contains(&r.id) {
            decisions.push((r.id.clone(), "not_selected".into()));
        }
    }
    result.extend(
        decisions
            .into_iter()
            .map(|(route_id, reason)| RouteDecision {
                route_id,
                allowed: false,
                reason,
            }),
    );
    (ordered, result)
}


#[cfg(test)]
mod minimal_thinking_tests {
    use super::*;

    fn google_route(id: &str) -> Route {
        Route {
            id: id.into(),
            provider: "google".into(),
            model: "gemini-flash-lite-latest".into(),
            kind: Kind::Cloud,
            is_google: true,
            supports_vision: false,
            vision_enabled: false,
            minimal_thinking: false,
        }
    }

    fn select_for_role(settings: &PolicySettings, role: &str) -> Vec<Route> {
        let routes = [google_route("google-fast")];
        select(
            &routes,
            settings,
            Query {
                role,
                ..Default::default()
            },
        )
        .0
    }

    #[test]
    fn global_default_and_role_overrides_are_applied_to_selected_routes() {
        let mut settings = PolicySettings {
            network_policy: CLOUD_PERMITTED.into(),
            ..PolicySettings::default()
        };
        settings
            .role_provider_allowlist
            .insert("surface".into(), vec!["google".into()]);
        settings
            .role_provider_allowlist
            .insert("deep".into(), vec!["google".into()]);
        settings.minimal_thinking = true;

        assert!(select_for_role(&settings, "surface")
            .first()
            .map(|route| route.minimal_thinking)
            .unwrap_or(false));

        settings
            .role_minimal_thinking
            .insert("surface".into(), false);
        settings
            .role_minimal_thinking
            .insert("deep".into(), true);

        assert!(!select_for_role(&settings, "surface")
            .first()
            .map(|route| route.minimal_thinking)
            .unwrap_or(true));
        assert!(select_for_role(&settings, "deep")
            .first()
            .map(|route| route.minimal_thinking)
            .unwrap_or(false));
    }

    #[test]
    fn bounded_question_fixtures_cover_persian_english_and_near_misses() {
        let fixtures = [
            ("Is the step done?", true),
            ("Which numbered element is selected?", true),
            ("آیا این مرحله انجام شد؟", true),
            ("این کار خطرناک هست؟", true),
            ("Is the step done, and if so explain every dependency and propose a new architecture?", false),
            ("آیا این پروژه خطرناک نیست و چه تغییرات معماری باید انجام دهم؟", false),
            ("The project is unfinished.", false),
            ("امنیت اطلاعات مهم است.", false),
        ];
        for (input, expected) in fixtures {
            assert_eq!(is_bounded_question(input), expected, "{input}");
        }
    }
}

#[cfg(test)]
mod vision_model_tests {
    use super::*;

    fn route(id: &str, model: &str, google: bool) -> Route {
        Route {
            id: id.into(),
            provider: if google { "google" } else { "other" }.into(),
            model: model.into(),
            kind: Kind::Cloud,
            is_google: google,
            supports_vision: true,
            vision_enabled: true,
            minimal_thinking: false,
        }
    }

    #[test]
    fn vision_uses_its_own_gemini_model_order() {
        let routes = [
            route("other", "some-vision-model", false),
            route("lite", "gemini-flash-lite-latest", true),
            route("g36", "gemini-3.6-flash", true),
            route("g38", "gemini-3.8-flash", true),
            route("h4", "gemini-4-hydrogen", true),
            route("he", "gemini-helium", true),
        ];
        let order: Vec<String> = prioritize_heavy_vision(&routes, "")
            .into_iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(order, ["he", "h4", "g38", "g36", "lite", "other"]);
    }

    #[test]
    fn deep_chat_prefers_helium_then_hydrogen() {
        let mut settings = PolicySettings {
            network_policy: CLOUD_PERMITTED.into(),
            ..PolicySettings::default()
        };
        settings.role_provider_allowlist.insert("deep".into(), vec!["google".into()]);
        let routes = [
            route("g38", "gemini-3.8-flash", true),
            route("h4", "gemini-4-hydrogen", true),
            route("he", "gemini-helium", true),
        ];
        let order: Vec<String> = select(&routes, &settings, Query { role: "deep", ..Default::default() })
            .0
            .into_iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(order, ["he", "h4", "g38"]);
    }

    #[test]
    fn a_preferred_vision_route_still_goes_first() {
        let routes = [route("h4", "gemini-4-hydrogen", true), route("g36", "gemini-3.6-flash", true)];
        assert_eq!(prioritize_heavy_vision(&routes, "g36")[0].id, "g36");
    }
}

#[cfg(test)]
mod prefer_model_tests {
    #[test]
    fn a_marked_fallback_model_leads_the_plan() {
        let base = super::Route {
            minimal_thinking: false,
            id: "gemini".into(),
            provider: "google".into(),
            model: "gemini-a".into(),
            kind: super::Kind::Cloud,
            is_google: true,
            supports_vision: true,
            vision_enabled: true,
        };
        let plan = super::with_fallback_models(vec![base], &["!gemini-b".to_owned()]);
        let models: Vec<&str> = plan.iter().map(|route| route.model.as_str()).collect();
        assert_eq!(models, ["gemini-b", "gemini-a"]);
    }

    use super::*;

    fn route(model: &str) -> Route {
        Route {
            id: model.into(),
            provider: "google".into(),
            model: model.into(),
            kind: Kind::Cloud,
            is_google: true,
            supports_vision: true,
            vision_enabled: true,
            minimal_thinking: false,
        }
    }

    #[test]
    fn the_picked_model_goes_first_and_automatic_changes_nothing() {
        let plan = vec![route("gemini-a"), route("gemini-b")];
        let names = |plan: Vec<Route>| plan.into_iter().map(|r| r.model).collect::<Vec<_>>();
        assert_eq!(names(prefer_model(plan.clone(), "gemini-b")), ["gemini-b", "gemini-a"]);
        assert_eq!(names(prefer_model(plan.clone(), "gemini-c")), ["gemini-c", "gemini-a", "gemini-b"]);
        assert_eq!(names(prefer_model(plan, "")), ["gemini-a", "gemini-b"]);
    }
}

#[cfg(test)]
mod small_talk_tests {
    use super::is_small_talk;

    #[test]
    fn only_bare_greetings_and_thanks_skip_tools() {
        assert!(is_small_talk("سلام، خوبی؟"));
        assert!(is_small_talk("Hello AOne!"));
        assert!(!is_small_talk("سلام، کروم رو باز کن"));
        assert!(!is_small_talk("باشه"));
        assert!(!is_small_talk(""));
    }
}
