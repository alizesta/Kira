import json
from pathlib import Path

STRATEGY = '''//! Routing strategies (Balanced, Smartest, Fastest, Most reliable, Custom).
//! Manual and unknown strategies keep the caller's order. The model scores are fixed assumptions
//! per model family, not benchmarks: Kira has no live success or intelligence measurements yet.
use crate::route::Route;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weights {
    pub reliability: f64,
    pub speed: f64,
    pub intelligence: f64,
}

fn normalized(w: Weights) -> Weights {
    let total = w.reliability.max(0.0) + w.speed.max(0.0) + w.intelligence.max(0.0);
    if total <= 0.0 {
        return Weights { reliability: 0.5, speed: 0.25, intelligence: 0.25 };
    }
    Weights {
        reliability: w.reliability.max(0.0) / total,
        speed: w.speed.max(0.0) / total,
        intelligence: w.intelligence.max(0.0) / total,
    }
}

/// Weights for a strategy id. `custom` is only read for "custom" and is normalized to sum 1.
/// Returns None for manual, decision (not implemented yet) and unknown ids.
pub fn strategy_weights(strategy: &str, custom: Weights) -> Option<Weights> {
    let fixed = |reliability, speed, intelligence| Weights { reliability, speed, intelligence };
    match strategy {
        "balanced" => Some(fixed(0.50, 0.25, 0.25)),
        "smartest" => Some(fixed(0.35, 0.10, 0.55)),
        "fastest" => Some(fixed(0.35, 0.55, 0.10)),
        "reliable" => Some(fixed(0.70, 0.15, 0.15)),
        "custom" => Some(normalized(custom)),
        _ => None,
    }
}

/// (reliability, speed, intelligence) in 0..=1, assumed per Gemini model Kira calls.
pub fn model_scores(route: &Route) -> (f64, f64, f64) {
    match route.model.as_str() {
        "gemini-4-hydrogen" => (0.8, 0.3, 1.0),
        "gemini-3.8-flash" => (0.8, 0.6, 0.8),
        "gemini-flash-lite-latest" => (0.8, 1.0, 0.5),
        _ => (0.5, 0.5, 0.5),
    }
}

pub fn score(route: &Route, w: Weights) -> f64 {
    let (reliability, speed, intelligence) = model_scores(route);
    reliability * w.reliability + speed * w.speed + intelligence * w.intelligence
}

/// Reorders routes by strategy score, highest first. Ties keep their order.
pub fn order(routes: Vec<Route>, strategy: &str, custom: Weights) -> Vec<Route> {
    let Some(w) = strategy_weights(strategy, custom) else {
        return routes;
    };
    let mut scored: Vec<(f64, Route)> = routes.into_iter().map(|r| (score(&r, w), r)).collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored.into_iter().map(|(_, r)| r).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::route::Kind;

    fn route(id: &str, model: &str) -> Route {
        Route {
            id: id.into(),
            provider: "google".into(),
            model: model.into(),
            kind: Kind::Cloud,
            is_google: true,
            supports_vision: false,
            vision_enabled: false,
            minimal_thinking: false,
        }
    }

    fn ids(routes: &[Route]) -> Vec<&str> {
        routes.iter().map(|r| r.id.as_str()).collect()
    }

    #[test]
    fn smartest_puts_the_most_capable_model_first() {
        let routes = vec![route("lite", "gemini-flash-lite-latest"), route("hydro", "gemini-4-hydrogen")];
        let out = order(routes, "smartest", Weights { reliability: 0.0, speed: 0.0, intelligence: 0.0 });
        assert_eq!(ids(&out), ["hydro", "lite"]);
    }

    #[test]
    fn fastest_puts_the_quickest_model_first() {
        let routes = vec![route("hydro", "gemini-4-hydrogen"), route("lite", "gemini-flash-lite-latest")];
        let out = order(routes, "fastest", Weights { reliability: 0.0, speed: 0.0, intelligence: 0.0 });
        assert_eq!(ids(&out), ["lite", "hydro"]);
    }

    #[test]
    fn manual_and_unknown_strategies_keep_the_order() {
        let routes = vec![route("a", "gemini-4-hydrogen"), route("b", "gemini-flash-lite-latest")];
        let zero = Weights { reliability: 0.0, speed: 0.0, intelligence: 0.0 };
        assert_eq!(ids(&order(routes.clone(), "manual", zero)), ["a", "b"]);
        assert_eq!(ids(&order(routes.clone(), "decision", zero)), ["a", "b"]);
        assert_eq!(ids(&order(routes, "nonsense", zero)), ["a", "b"]);
    }

    #[test]
    fn custom_weights_are_normalized_and_fixed_ones_match_the_spec() {
        let w = strategy_weights("custom", Weights { reliability: 2.0, speed: 1.0, intelligence: 1.0 }).unwrap();
        assert!((w.reliability - 0.5).abs() < 1e-9);
        assert!((w.speed - 0.25).abs() < 1e-9);
        assert!((w.intelligence - 0.25).abs() < 1e-9);
        let s = strategy_weights("smartest", Weights { reliability: 0.0, speed: 0.0, intelligence: 0.0 }).unwrap();
        assert_eq!((s.reliability, s.speed, s.intelligence), (0.35, 0.10, 0.55));
    }
}
'''

Path("rust/kira_chat/src/strategy.rs").write_text(STRATEGY, encoding="utf-8", newline="\n")

lib = Path("rust/kira_chat/src/lib.rs")
s = lib.read_text(encoding="utf-8")
assert s.count("pub mod route;") == 1
if "pub mod strategy;" not in s:
    lib.write_text(s.replace("pub mod route;", "pub mod route;\npub mod strategy;", 1), encoding="utf-8", newline="\n")

# Bundled v12 schema: repair the missing role_minimal_thinking defaults, then add the two keys once.
schema_path = Path("rust/kira_app/settings_schema_v12.json")
doc = json.loads(schema_path.read_text(encoding="utf-8"))
doc["defaults"].setdefault("role_minimal_thinking", {"surface": "inherit", "deep": "inherit", "reflection": "inherit", "memory": "inherit"})
doc["defaults"].setdefault("routing_strategy", "manual")
doc["defaults"].setdefault("routing_weights", {"reliability": 50, "speed": 25, "intelligence": 25})
keys = {spec["key"] for spec in doc["specs"]}
if "routing_strategy" not in keys:
    doc["specs"].append({
        "key": "routing_strategy", "type": "string", "default": "manual", "scope": "global",
        "min": None, "max": None,
        "choices": ["manual", "balanced", "smartest", "fastest", "reliable", "custom", "decision"],
        "label_key": "settings.routing_strategy.label", "help_key": "settings.routing_strategy.help",
        "group": "connections", "requires": [], "apply_mode": "next_use", "sensitive": False,
    })
if "routing_weights" not in keys:
    doc["specs"].append({
        "key": "routing_weights", "type": "object",
        "default": {"reliability": 50, "speed": 25, "intelligence": 25}, "scope": "global",
        "min": None, "max": None, "choices": [],
        "label_key": "settings.routing_weights.label", "help_key": "settings.routing_weights.help",
        "group": "connections", "requires": [], "apply_mode": "next_use", "sensitive": False,
    })
schema_path.write_text(json.dumps(doc, separators=(",", ":"), ensure_ascii=False), encoding="utf-8", newline="\n")
print("APPLIED")
