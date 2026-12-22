//! Deterministic, explainable candidate ranking before character-model generation.
use crate::identity::publisher_key;
use crate::store::{published_epoch, NewItem, RankBreakdown};
use std::collections::BTreeSet;

fn topic_fit(character: &str, category: &str) -> u8 {
    let score = match character {
        "kira" if category.starts_with("gaming_") || matches!(category, "game_releases" | "gaming_hardware") => 100,
        "kira" if category == "digital_technology" => 35,
        "ren" if matches!(category, "economy_markets" | "crypto" | "digital_technology") => 100,
        "ren" if category == "gaming_hardware" => 15,
        "mika" if matches!(category, "iran_health" | "weather" | "nutrition" | "medical_science" | "seasonal_wellness") => 100,
        _ => 0,
    };
    score
}

fn freshness(published_at: &str, now: f64) -> u8 {
    let Some(epoch) = published_epoch(published_at) else { return 20 };
    let age = now - epoch;
    if age < -86_400.0 { return 10; }
    if age < 3.0 * 3600.0 { 100 }
    else if age < 12.0 * 3600.0 { 90 }
    else if age < 24.0 * 3600.0 { 75 }
    else if age < 72.0 * 3600.0 { 55 }
    else if age < 7.0 * 86_400.0 { 30 }
    else { 10 }
}

fn source_reliability(character: &str, category: &str, item: &NewItem) -> u8 {
    if matches!(category, "gaming_rumor" | "gaming_community" | "gaming_social") {
        return 20;
    }
    if category == "crypto" { return 45; }
    let labels: Vec<String> = if item.supporting_sources.is_empty() {
        vec![item.source_label.to_lowercase()]
    } else {
        item.supporting_sources.iter().map(|source| source.source_label.to_lowercase()).collect()
    };
    let has_google_wrapper = labels.iter().any(|label| label.ends_with(" (google news)"));
    if labels.iter().any(|label| {
        !label.ends_with(" (google news)") && (
            label.contains("official") || label.contains("ministry") || label.contains("agency")
                || label.contains("وزارت") || label.contains("سازمان") || label.contains("مرکز")
        )
    }) { return 95; }
    let trusted: &[&str] = match character {
        "kira" => &["ign", "pc gamer", "gamespot", "eurogamer", "kotaku", "polygon", "rock paper shotgun"],
        "ren" => &["reuters", "associated press", "bloomberg", "financial times", "irna", "isna", "mehr", "tasnim"],
        "mika" => &["who", "world health organization", "cdc", "nhs", "isna", "irna", "mehr", "سلامت نیوز", "بهداشت نیوز"],
        _ => &[],
    };
    if labels.iter().any(|label| {
        !label.ends_with(" (google news)") && trusted.iter().any(|name| !name.is_empty() && label.trim() == *name)
    }) {
        82
    } else if has_google_wrapper {
        65
    } else if labels.iter().all(|label| label.is_empty()) { 35 } else { 55 }
}

fn corroboration(item: &NewItem) -> u8 {
    let keys: BTreeSet<String> = item.supporting_sources.iter().map(|source| {
        if source.publisher_key.is_empty() {
            publisher_key(&source.source_label, &source.url)
        } else {
            source.publisher_key.clone()
        }
    }).filter(|key| !key.is_empty()).collect();
    match keys.len() { 0 => 20, 1 => 35, 2 => 65, 3 => 82, _ => 100 }
}

fn materiality(character: &str, item: &NewItem) -> u8 {
    let text = format!("{} {}", item.title, item.summary).to_lowercase();
    let words: &[&str] = match character {
        "kira" => &["launch", "release", "update", "patch", "free", "discount", "outage", "server", "delay", "cancel", "security", "عرضه", "آپدیت", "بروزرسانی", "رایگان", "تخفیف", "قطعی", "هک"],
        "ren" => &["inflation", "interest rate", "central bank", "currency", "crash", "record", "oil", "gold", "bitcoin", "regulation", "تورم", "نرخ بهره", "بانک مرکزی", "ارز", "سقوط", "رکورد", "نفت", "طلا"],
        "mika" => &["warning", "forecast", "storm", "heat", "outbreak", "vaccine", "recall", "food safety", "هشدار", "پیش‌بینی", "طوفان", "گرما", "سرما", "شیوع", "واکسن", "فراخوان"],
        _ => &[],
    };
    if words.iter().any(|word| text.contains(*word)) { 85 }
    else if text.chars().count() > 80 { 55 }
    else { 35 }
}

fn update_signal(item: &NewItem) -> u8 {
    // A previously reviewed but unpublished story receiving fresh evidence is a
    // candidate update. Materiality/revision decisions remain in OPT-056.
    if item.is_update { 80 } else { 50 }
}

fn score(parts: &RankBreakdown) -> u8 {
    ((parts.topic_fit as u32 * 25
        + parts.freshness as u32 * 20
        + parts.source_reliability as u32 * 20
        + parts.corroboration as u32 * 15
        + parts.materiality as u32 * 15
        + parts.update_status as u32 * 5) / 100).min(100) as u8
}

pub fn rank_candidates(character: &str, mut items: Vec<NewItem>, now: f64) -> Vec<NewItem> {
    for item in &mut items {
        let mut parts = RankBreakdown {
            topic_fit: topic_fit(character, &item.category),
            freshness: freshness(&item.published_at, now),
            source_reliability: source_reliability(character, &item.category, item),
            corroboration: corroboration(item),
            materiality: materiality(character, item),
            update_status: update_signal(item),
            ..RankBreakdown::default()
        };
        parts.total = score(&parts);
        parts.band = if parts.total >= 90 { "urgent" }
            else if parts.total >= 75 { "high" }
            else if parts.total >= 50 { "normal" }
            else { "low" }.into();
        item.ranking = Some(parts);
    }
    items.sort_by(|a, b| {
        let left = a.ranking.as_ref().map(|rank| rank.total).unwrap_or(0);
        let right = b.ranking.as_ref().map(|rank| rank.total).unwrap_or(0);
        right.cmp(&left)
            .then_with(|| published_epoch(&b.published_at).unwrap_or(0.0)
                .total_cmp(&published_epoch(&a.published_at).unwrap_or(0.0)))
            .then_with(|| a.url.cmp(&b.url))
            .then_with(|| a.title.cmp(&b.title))
    });
    items
}

#[cfg(test)]
mod tests {
    use super::rank_candidates;
    use crate::store::{NewItem, SourceEvidence};

    fn item(category: &str, title: &str, date: &str, label: &str) -> NewItem {
        NewItem {
            category: category.into(), title: title.into(), summary: title.into(),
            published_at: date.into(), url: format!("https://{label}.example/story"),
            source_label: label.into(),
            supporting_sources: vec![SourceEvidence {
                url: format!("https://{label}.example/story"), source_label: label.into(),
                publisher_key: format!("publisher:{label}"), published_at: date.into()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn topic_fit_is_character_scoped() {
        let now = 1_800_000_000.0;
        assert_eq!(rank_candidates("kira", vec![item("gaming_news","Game release","2027-01-15T10:00:00Z","IGN")],now)[0].ranking.as_ref().unwrap().topic_fit,100);
        assert_eq!(rank_candidates("ren", vec![item("economy_markets","Market update","2027-01-15T10:00:00Z","Reuters")],now)[0].ranking.as_ref().unwrap().topic_fit,100);
        assert_eq!(rank_candidates("mika", vec![item("weather","Storm warning","2027-01-15T10:00:00Z","Agency")],now)[0].ranking.as_ref().unwrap().topic_fit,100);
        assert_eq!(rank_candidates("ren", vec![item("gaming_news","Game release","2027-01-15T10:00:00Z","IGN")],now)[0].ranking.as_ref().unwrap().topic_fit,0);
    }

    #[test]
    fn freshness_decays_and_future_dates_are_penalized() {
        let now = 1_800_000_000.0;
        let old = rank_candidates("ren", vec![item("economy_markets","Market report","2026-12-01T10:00:00Z","Reuters")],now);
        let fresh = rank_candidates("ren", vec![item("economy_markets","Market report","2027-01-15T09:00:00Z","Reuters")],now);
        let future = rank_candidates("ren", vec![item("economy_markets","Market report","2027-01-17T10:00:00Z","Reuters")],now);
        assert!(fresh[0].ranking.as_ref().unwrap().freshness > old[0].ranking.as_ref().unwrap().freshness);
        assert_eq!(future[0].ranking.as_ref().unwrap().freshness, 10);
    }

    #[test]
    fn material_updates_and_reputable_sources_outrank_low_signal_rumors() {
        let now = 1_800_000_000.0;
        let items = vec![
            item("gaming_rumor","Breaking rumor about game","2027-01-15T09:30:00Z","X"),
            item("gaming_news","Major game release update","2027-01-15T09:30:00Z","IGN"),
        ];
        let ranked = rank_candidates("kira", items, now);
        assert_eq!(ranked[0].category, "gaming_news");
        assert!(ranked[0].ranking.as_ref().unwrap().total > ranked[1].ranking.as_ref().unwrap().total);
    }

    #[test]
    fn google_news_publisher_metadata_is_not_treated_as_direct_source_verification() {
        let now = 1_800_000_000.0;
        let mut candidate = item("economy_markets", "Central bank rate decision", "2027-01-15T07:00:00Z", "Reuters");
        candidate.supporting_sources[0].source_label = "Reuters (Google News)".into();
        candidate.supporting_sources[0].publisher_key = "publisher:reuters".into();
        let google = rank_candidates("ren", vec![candidate.clone()], now);
        assert_eq!(google[0].ranking.as_ref().unwrap().source_reliability, 65);
        candidate.supporting_sources[0].source_label = "Reuters".into();
        let direct = rank_candidates("ren", vec![candidate], now);
        assert_eq!(direct[0].ranking.as_ref().unwrap().source_reliability, 82);
    }

    #[test]
    fn social_accounts_on_one_platform_do_not_inflate_corroboration() {
        let now = 1_800_000_000.0;
        let mut candidate = item("gaming_news", "Major game update", "2027-01-15T07:00:00Z", "IGN");
        candidate.supporting_sources = vec![
            SourceEvidence {
                url: "https://reddit.com/r/games/1".into(), source_label: "Reddit Games".into(),
                publisher_key: "platform:reddit".into(), published_at: "2027-01-15T07:00:00Z".into()
            },
            SourceEvidence {
                url: "https://reddit.com/r/pcgaming/2".into(), source_label: "Reddit PCGaming".into(),
                publisher_key: "platform:reddit".into(), published_at: "2027-01-15T07:05:00Z".into()
            },
        ];
        let ranked = rank_candidates("kira", vec![candidate], now);
        assert_eq!(ranked[0].ranking.as_ref().unwrap().corroboration, 35);
    }

    #[test]
    fn ranking_is_deterministic_and_components_are_bounded() {
        let now = 1_800_000_000.0;
        let items = vec![
            item("economy_markets","Gold reaches a new record","2027-01-15T09:30:00Z","Reuters"),
            item("economy_markets","Currency market update","2027-01-15T09:30:00Z","Bloomberg"),
        ];
        let a = rank_candidates("ren", items.clone(), now);
        let b = rank_candidates("ren", items, now);
        assert_eq!(a.iter().map(|v| (&v.url, &v.ranking)).collect::<Vec<_>>(),
                   b.iter().map(|v| (&v.url, &v.ranking)).collect::<Vec<_>>());
        for item in a {
            let rank = item.ranking.unwrap();
            assert!(rank.total <= 100 && rank.topic_fit <= 100 && rank.freshness <= 100
                && rank.source_reliability <= 100 && rank.corroboration <= 100
                && rank.materiality <= 100 && rank.update_status <= 100);
        }
    }
}
