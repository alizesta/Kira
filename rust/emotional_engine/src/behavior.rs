//! Deterministic character delivery policy. All selection and safety overrides live in Rust.
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

const BEHAVIOURS: &[&str] = &[
    "playful", "teasing", "gentle", "protective", "focused", "assertive",
    "affectionate", "curious", "quiet", "tsundere", "confident", "sarcastic",
    "clingy", "stubborn", "sulking", "cheerful", "reserved", "flirty",
    "energetic", "balanced",
];
use crate::learning::DEFAULT_BASELINE;

#[derive(Debug, Clone, Serialize)]
pub struct CharacterDecision {
    pub behaviour: String,
    pub intensity: u8,
    pub traits: BTreeMap<String, f64>,
    pub serious_context: bool,
    pub initiative: String,
    pub reasons: Vec<String>,
    pub secondary_behaviours: Vec<String>,
}

fn normalized(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\u{200c}' | '\u{200d}' | '\u{0640}' | '\u{00a0}' => out.push(' '),
            'ي' | 'ى' => out.push('ی'),
            'ك' => out.push('ک'),
            'ۀ' => out.push('ه'),
            '\u{ff01}'..='\u{ff5e}' => {
                if let Some(ascii) = char::from_u32(ch as u32 - 0xfee0) {
                    out.push(ascii.to_ascii_lowercase());
                }
            }
            '\u{064b}'..='\u{065f}' | '\u{0670}' => {}
            c => out.extend(c.to_lowercase()),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || ('آ'..='ی').contains(&c)
}

fn has_bounded_phrase(text: &str, phrase: &str) -> bool {
    let mut offset = 0;
    while let Some(found) = text[offset..].find(phrase) {
        let start = offset + found;
        let end = start + phrase.len();
        let left_ok = text[..start].chars().next_back().is_none_or(|c| !is_word(c));
        let right_ok = text[end..].chars().next().is_none_or(|c| !is_word(c));
        if left_ok && right_ok {
            return true;
        }
        offset = end;
        if offset >= text.len() { break; }
    }
    false
}

fn serious_context(text: &str, mood: &Value) -> bool {
    const TERMS: &[&str] = &[
        "suicide", "suicidal", "kill myself", "self harm", "self-harm", "abuse",
        "abused", "abuses", "abusive", "abusing", "emergency", "hospital", "cancer", "tumor", "tumour",
        "surgery", "surgeries", "chemotherapy", "domestic violence", "sexual assault",
        "rape", "divorce", "divorced", "bereavement", "grief", "bankruptcy",
        "bankrupt", "eviction", "homeless", "financial crisis", "serious debt",
        "laid off", "trauma", "ptsd",
        "خودکشی", "خودزنی", "آسیب به خود", "آسیب زدن به خود", "آسیب زدن به خودم", "آسیب زدن به خودش", "آسیب به خودم",
        "آسیب به خودش", "آسیب به خودمان", "دیگه نمی خوام زنده باشم",
        "دلم می خواد بمیرم", "کاش نبودم", "از زندگی خسته شدم", "اورژانس",
        "بیمارستان", "سوگ", "فوت", "درگذشت", "مرگ", "سرطان", "تومور",
        "جراحی", "عمل جراحی", "شیمی درمانی", "تجاوز", "آزار جنسی", "تعرض",
        "خشونت خانگی", "خشونت جنسی", "سوء استفاده", "مورد آزار", "کتک می زند",
        "کتک زده", "کتک خوردم", "مورد ضرب و شتم", "طلاق", "جدایی",
        "ورشکستگی", "ورشکست شدیم", "ورشکست شدم", "ورشکست شده", "بی خانمان",
        "بحران مالی", "مشکل مالی", "بدهی سنگین", "اخراج شدم",
        "از کار بیکار شدم", "افسردگی", "افسرده", "اضطراب شدید", "حمله عصبی",
        "دیگه بریدم", "طاقتم تموم شده", "هیچ امیدی ندارم",
        "نمی تونم ادامه بدم", "از پسش برنمیام",
    ];
    if TERMS.iter().any(|term| has_bounded_phrase(text, term)) { return true; }
    let states = mood.get("user_states").and_then(Value::as_array);
    if states.is_some_and(|items| items.iter().any(|item| {
        matches!(item.as_str().unwrap_or("").to_lowercase().as_str(), "down" | "stressed" | "hostile" | "hurt")
    })) { return true; }
    mood.get("serious_context").and_then(Value::as_bool).unwrap_or(false)
}

fn number(value: Option<&Value>, default: f64) -> f64 {
    value.and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(default)
}
fn clamp(v: f64, low: f64, high: f64) -> f64 { v.max(low).min(high) }
fn trait_value(traits: &BTreeMap<String, f64>, name: &str) -> f64 {
    traits.get(name).copied().unwrap_or(0.0)
}
fn bias(emotion: &str, behaviour: &str) -> f64 {
    match (emotion, behaviour) {
        ("protective","protective")=>18.0,("protective","gentle")=>8.0,
        ("calm","gentle")=>10.0,("calm","focused")=>4.0,("calm","balanced")=>6.0,
        ("sad","gentle")=>24.0,("sad","quiet")=>18.0,("sad","protective")=>8.0,
        ("fearful","gentle")=>14.0,("fearful","quiet")=>12.0,("fearful","protective")=>12.0,
        ("angry","assertive")=>16.0,("angry","focused")=>8.0,("angry","tsundere")=>5.0,
        ("annoyed","assertive")=>12.0,("annoyed","teasing")=>4.0,
        ("frustrated","focused")=>16.0,("frustrated","protective")=>10.0,
        ("happy","playful")=>12.0,("happy","affectionate")=>8.0,
        ("excited","playful")=>12.0,("excited","confident")=>8.0,
        ("curious","curious")=>18.0,
        ("shy","affectionate")=>8.0,("shy","quiet")=>8.0,("shy","tsundere")=>10.0,
        ("jealous","tsundere")=>18.0,("jealous","teasing")=>8.0,
        ("flirty","flirty")=>18.0,("flirty","affectionate")=>8.0,("flirty","teasing")=>5.0,
        ("affectionate","affectionate")=>18.0,("affectionate","gentle")=>6.0,
        ("proud","confident")=>18.0,("proud","teasing")=>6.0,
        ("disappointed","quiet")=>10.0,("disappointed","assertive")=>8.0,
        ("relieved","affectionate")=>8.0,("relieved","playful")=>5.0,_=>0.0
    }
}
fn behaviour_bias(source: &str, target: &str) -> f64 {
    match (source,target) {
        ("playful","playful")=>18.0,("teasing","teasing")=>20.0,
        ("tsundere","tsundere")=>24.0,("sarcastic","teasing")=>8.0,("sarcastic","assertive")=>8.0,
        ("quiet","quiet")=>18.0,("affectionate","affectionate")=>18.0,
        ("clingy","affectionate")=>8.0,("clingy","tsundere")=>5.0,
        ("stubborn","assertive")=>12.0,("sulking","quiet")=>10.0,("sulking","tsundere")=>8.0,
        ("cheerful","playful")=>10.0,("protective","protective")=>18.0,
        ("focused","focused")=>20.0,("flirty","flirty")=>20.0,
        ("flirty","affectionate")=>10.0,("flirty","teasing")=>8.0,
        ("gentle","gentle")=>18.0,("energetic","playful")=>8.0,("energetic","confident")=>5.0,_=>0.0
    }
}
fn memory_bias(signal: &str, target: &str) -> f64 {
    match (signal,target) {
        ("down","gentle")=>10.0,("down","protective")=>8.0,
        ("stressed","protective")=>10.0,("stressed","focused")=>8.0,
        ("joke","playful")=>8.0,("joke","teasing")=>5.0,
        ("praise","confident")=>6.0,("praise","affectionate")=>5.0,
        ("flirt","affectionate")=>8.0,("flirt","teasing")=>5.0,
        ("apology","gentle")=>8.0,("apology","affectionate")=>5.0,
        ("jealous","tsundere")=>8.0,("excited","playful")=>8.0,("excited","confident")=>4.0,_=>0.0
    }
}
fn base_score(name: &str, t: &BTreeMap<String,f64>) -> f64 {
    let p=trait_value(t,"playfulness"); let w=trait_value(t,"warmth");
    let c=trait_value(t,"curiosity"); let cf=trait_value(t,"confidence");
    let a=trait_value(t,"assertiveness"); let te=trait_value(t,"teasing");
    let e=trait_value(t,"empathy"); let i=trait_value(t,"independence");
    let pa=trait_value(t,"patience"); let ca=trait_value(t,"carefulness");
    match name {
        "playful"=>p*20.0,"teasing"=>te*20.0,"gentle"=>e*18.0,
        "protective"=>e*8.0+w*4.0,"focused"=>pa*5.0+ca*3.0,
        "assertive"=>a*18.0,"affectionate"=>w*20.0,"curious"=>c*20.0,
        "quiet"=>4.0,"tsundere"=>i*12.0+te*8.0,"confident"=>cf*20.0,
        "sarcastic"=>te*9.0+a*5.0,"clingy"=>w*9.0+i*2.0,
        "stubborn"=>a*9.0+i*8.0,"sulking"=>i*4.0+e*5.0,
        "cheerful"=>p*10.0+w*6.0,"reserved"=>pa*7.0+ca*7.0,
        "flirty"=>cf*7.0+w*8.0,"energetic"=>p*9.0+cf*7.0,"balanced"=>10.0,_=>0.0
    }
}
fn components(mood: &Value) -> Vec<(String,f64)> {
    let mut out=Vec::new();
    if let Some(items)=mood.get("emotional_components").and_then(Value::as_array).filter(|items| !items.is_empty()) {
        for item in items.iter().take(crate::policy::BEHAVIOR_COMPONENTS_MAX_COUNT) {
            if let Some(pair)=item.as_array() {
                let name=pair.first().and_then(Value::as_str).unwrap_or("neutral").to_owned();
                let strength=number(pair.get(1),100.0);
                out.push((name,clamp(strength,0.0,100.0)/100.0));
            } else if let Some(name)=item.as_str() { out.push((name.to_owned(),1.0)); }
        }
    } else if let Some(momentum)=mood.get("emotional_components").and_then(Value::as_object).filter(|map| map.values().any(|value| number(Some(value),0.0).abs() > f64::EPSILON)) {
        let mut ranked:Vec<(&String,&Value)>=momentum.iter().collect();
        ranked.sort_by(|(name_a,value_a),(name_b,value_b)| {
            number(Some(value_b),0.0).abs().total_cmp(&number(Some(value_a),0.0).abs())
                .then_with(|| name_a.cmp(name_b))
        });
        for (name,value) in ranked.into_iter().take(crate::policy::BEHAVIOR_COMPONENTS_MAX_COUNT) {
            out.push((name.clone(),clamp(number(Some(value),0.0),-100.0,100.0)/100.0));
        }
    } else {
        let name=mood.get("emotion").and_then(Value::as_str).unwrap_or("neutral").to_owned();
        out.push((name,1.0));
        if let Some(items)=mood.get("secondary_emotions").and_then(Value::as_array) {
            for item in items.iter().take(crate::policy::BEHAVIOR_COMPONENTS_MAX_COUNT) {
                if let Some(pair)=item.as_array() {
                    out.push((pair.first().and_then(Value::as_str).unwrap_or("neutral").to_owned(),
                        clamp(number(pair.get(1),100.0),0.0,100.0)/100.0));
                }
            }
        }
    }
    out
}
fn compatible(primary: &str, secondary: &str) -> bool {
    match primary {
        "playful"=>matches!(secondary,"affectionate"|"curious"|"confident"|"energetic"),
        "teasing"=>matches!(secondary,"playful"|"affectionate"|"confident"),
        "gentle"=>matches!(secondary,"protective"|"affectionate"|"quiet"|"focused"),
        "protective"=>matches!(secondary,"gentle"|"focused"|"affectionate"),
        "focused"=>matches!(secondary,"curious"|"gentle"|"assertive"|"reserved"),
        "assertive"=>matches!(secondary,"focused"|"confident"|"curious"),
        "affectionate"=>matches!(secondary,"gentle"|"curious"|"playful"|"protective"|"focused"),
        "curious"=>matches!(secondary,"focused"|"assertive"|"gentle"|"confident"),
        "quiet"=>matches!(secondary,"gentle"|"reserved"|"protective"|"focused"),
        "confident"=>matches!(secondary,"assertive"|"curious"|"playful"|"focused"),
        "reserved"=>matches!(secondary,"quiet"|"focused"|"gentle"),
        "cheerful"=>matches!(secondary,"playful"|"affectionate"|"energetic"),
        "energetic"=>matches!(secondary,"playful"|"confident"|"cheerful"), 
        "balanced"=>matches!(secondary,"gentle"|"focused"|"curious"),_=>false
    }
}

fn adjust(scores: &mut BTreeMap<String, f64>, name: &str, delta: f64) {
    if let Some(value) = scores.get_mut(name) {
        *value += delta;
    }
}

pub fn decide(user_text: &str, mood: &Value, mode_name: &str, initiative: &str) -> CharacterDecision {
    let text=normalized(user_text);
    let serious=serious_context(&text,mood);
    let mut traits=BTreeMap::new();
    let supplied=mood.get("personality_traits");
    for (key,default) in &DEFAULT_BASELINE {
        let value=number(supplied.and_then(|v|v.get(*key)),*default);
        traits.insert((*key).to_owned(),clamp(value,0.0,1.0));
    }
    let mut scores=BTreeMap::<String,f64>::new();
    // BTreeMap is not used for tie-breaking; the explicit array below preserves Python insertion order.
    for name in BEHAVIOURS {
        let mut score=base_score(name,&traits);
        for (emotion,strength) in components(mood) { score += bias(&emotion,name)*strength; }
        if let Some(items)=mood.get("behaviors").and_then(Value::as_array) {
            for item in items.iter().take(crate::policy::BEHAVIOR_INPUT_HISTORY_MAX_COUNT) {
                if let Some(pair)=item.as_array() {
                    let source=pair.first().and_then(Value::as_str).unwrap_or("");
                    score += behaviour_bias(source,name)*clamp(number(pair.get(1),100.0),0.0,100.0)/100.0;
                }
            }
        }
        let rel=mood.get("relationship").unwrap_or(&Value::Null);
        let closeness=number(rel.get("closeness"),0.0);
        let trust=number(rel.get("trust"),50.0);
        let tension=number(rel.get("tension"),0.0);
        if *name=="affectionate" { score += (closeness-crate::policy::BEHAVIOR_RELATIONSHIP_CLOSENESS_THRESHOLD).max(0.0)*crate::policy::BEHAVIOR_RELATIONSHIP_CLOSENESS_WEIGHT; }
        if (*name=="gentle"||*name=="balanced") && trust<crate::policy::BEHAVIOR_RELATIONSHIP_TRUST_THRESHOLD { score += (crate::policy::BEHAVIOR_RELATIONSHIP_TRUST_THRESHOLD-trust)*crate::policy::BEHAVIOR_RELATIONSHIP_TRUST_WEIGHT; }
        if (*name=="gentle"||*name=="assertive") && tension>=crate::policy::BEHAVIOR_RELATIONSHIP_TENSION_THRESHOLD { score += crate::policy::BEHAVIOR_RELATIONSHIP_TENSION_CAP.min((tension-crate::policy::BEHAVIOR_RELATIONSHIP_TENSION_THRESHOLD)*crate::policy::BEHAVIOR_RELATIONSHIP_TENSION_WEIGHT); }
        if let Some(memories)=mood.get("emotional_memories").and_then(Value::as_array) {
            for memory in memories.iter().take(crate::policy::BEHAVIOR_MEMORY_CONTEXT_MAX_COUNT) {
                let signal=memory.get("signal").and_then(Value::as_str)
                    .or_else(|| memory.get("provenance").and_then(|p| p.get("user_interaction"))
                        .and_then(|p| p.get("signal")).and_then(Value::as_str))
                    .unwrap_or("");
                let impact=clamp(number(memory.get("impact"),0.0),0.0,100.0);
                score += memory_bias(signal,name)*impact/100.0;
            }
        }
        scores.insert((*name).to_owned(),score);
    }
    let energy=if mood.get("energy").is_some() { number(mood.get("energy"),0.0) as i64 } else { crate::policy::PROJECTION_DEFAULT_ENERGY as i64 };
    let tension=number(mood.get("relationship").and_then(|v|v.get("tension")),0.0);
    let mut reasons=Vec::new();
    if serious {
        adjust(&mut scores, "gentle", crate::policy::BEHAVIOR_SERIOUS_GENTLE_BOOST);
        adjust(&mut scores, "protective", crate::policy::BEHAVIOR_SERIOUS_PROTECTIVE_BOOST);
        adjust(&mut scores, "quiet", crate::policy::BEHAVIOR_SERIOUS_QUIET_BOOST);
        for name in ["playful","teasing","flirty","sarcastic"] { if let Some(v)=scores.get_mut(name){*v = crate::policy::BEHAVIOR_SERIOUS_SUPPRESS_SCORE;} }
        for name in ["clingy","sulking"] { if let Some(v)=scores.get_mut(name){*v = crate::policy::BEHAVIOR_SERIOUS_DEPRIORITIZE_SCORE;} }
        reasons.push("serious-topic override".to_owned());
    }
    if mode_name=="task"||mode_name=="strict" {
        adjust(&mut scores, "focused", crate::policy::BEHAVIOR_TASK_FOCUSED_BOOST);
        adjust(&mut scores, "teasing", crate::policy::BEHAVIOR_TASK_TEASING_PENALTY);
        adjust(&mut scores, "playful", crate::policy::BEHAVIOR_TASK_PLAYFUL_PENALTY);
        adjust(&mut scores, "flirty", crate::policy::BEHAVIOR_TASK_FLIRTY_PENALTY);
        adjust(&mut scores, "sarcastic", crate::policy::BEHAVIOR_TASK_SARCASTIC_PENALTY);
        reasons.push("task-mode".to_owned());
    }
    if energy<=crate::policy::BEHAVIOR_LOW_ENERGY_THRESHOLD {
        adjust(&mut scores, "quiet", crate::policy::BEHAVIOR_LOW_ENERGY_QUIET_BOOST);
        adjust(&mut scores, "focused", crate::policy::BEHAVIOR_LOW_ENERGY_FOCUSED_BOOST);
        adjust(&mut scores, "playful", crate::policy::BEHAVIOR_LOW_ENERGY_PLAYFUL_PENALTY);
        adjust(&mut scores, "energetic", crate::policy::BEHAVIOR_LOW_ENERGY_ENERGETIC_PENALTY);
        adjust(&mut scores, "flirty", crate::policy::BEHAVIOR_LOW_ENERGY_FLIRTY_PENALTY);
        reasons.push("low-energy".to_owned());
    }
    if tension>=crate::policy::BEHAVIOR_RELATIONSHIP_TENSION_THRESHOLD {
        adjust(&mut scores, "gentle", crate::policy::BEHAVIOR_TENSION_GENTLE_BOOST);
        adjust(&mut scores, "assertive", crate::policy::BEHAVIOR_TENSION_ASSERTIVE_BOOST);
        adjust(&mut scores, "teasing", crate::policy::BEHAVIOR_TENSION_TEASING_PENALTY);
        adjust(&mut scores, "clingy", crate::policy::BEHAVIOR_TENSION_CLINGY_PENALTY);
        reasons.push("relationship-tension".to_owned());
    }
    let mut chosen=BEHAVIOURS[0];
    for name in BEHAVIOURS.iter().skip(1) {
        if scores[*name] > scores[chosen] { chosen=name; }
    }
    let primary=scores[chosen];
    let threshold=crate::policy::BEHAVIOR_SECONDARY_MIN_SCORE.max(primary*crate::policy::BEHAVIOR_SECONDARY_SCORE_RATIO);
    let margin=crate::policy::BEHAVIOR_SECONDARY_MARGIN_MIN.max(primary.abs()*crate::policy::BEHAVIOR_SECONDARY_MARGIN_RATIO);
    let mut ranked:Vec<&str>=BEHAVIOURS.to_vec();
    ranked.sort_by(|a,b| scores[*b].total_cmp(&scores[*a]).then_with(|| {
        BEHAVIOURS.iter().position(|x|x==a).cmp(&BEHAVIOURS.iter().position(|x|x==b))
    }));
    let secondary=ranked.into_iter().filter(|name| *name!=chosen && compatible(chosen,name)
        && scores[*name]>=threshold && primary-scores[*name]<=margin).take(crate::policy::BEHAVIOR_MAX_SECONDARY_COUNT).map(str::to_owned).collect();
    let mut initiative=initiative.trim().to_lowercase();
    initiative=match initiative.as_str() {
        "none"|"passive"=>"wait".to_owned(),"suggest"|"propose"=>"offer".to_owned(),
        "clarify"|"question"=>"ask".to_owned(),"proactive"|"execute"=>"act".to_owned(),
        _=>initiative
    };
    if !matches!(initiative.as_str(),"wait"|"offer"|"ask"|"act") { initiative="wait".to_owned(); }
    let intensity=clamp((primary*crate::policy::BEHAVIOR_INTENSITY_MULTIPLIER).round_ties_even(),crate::policy::BEHAVIOR_INTENSITY_MIN,crate::policy::BEHAVIOR_INTENSITY_MAX) as u8;
    CharacterDecision { behaviour:chosen.to_owned(), intensity, traits, serious_context:serious, initiative, reasons, secondary_behaviours:secondary }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn serious_terms_respect_word_boundaries() {
        assert!(serious_context(&normalized("I need a hospital"), &Value::Null));
        assert!(!serious_context(&normalized("hospitality is a business"), &Value::Null));
        assert!(serious_context(&normalized("دلم می‌خواد بمیرم"), &Value::Null));
    }
    #[test]
    fn serious_override_suppresses_flirty_and_playful() {
        let mood=serde_json::json!({"personality_traits":{"warmth":1.0,"playfulness":1.0},"emotion":"happy"});
        let result=decide("I am suicidal",&mood,"chat","wait");
        assert!(result.serious_context);
        assert_eq!(result.behaviour,"gentle");
        assert!(!result.secondary_behaviours.iter().any(|v|v=="flirty"||v=="playful"));
    }
    #[test]
    fn hurt_user_state_activates_serious_delivery_override() {
        let mood = serde_json::json!({
            "user_states": ["hurt"],
            "personality_traits": {"playfulness": 1.0, "teasing": 1.0, "warmth": 1.0},
        });
        let result = decide("I feel hurt by that", &mood, "chat", "wait");
        assert!(result.serious_context);
        assert_eq!(result.behaviour, "gentle");
        assert!(!result.secondary_behaviours.iter().any(|name| {
            matches!(name.as_str(), "playful" | "teasing" | "flirty" | "sarcastic")
        }));
    }

    #[test]
    fn signed_emotion_momentum_changes_delivery_weight() {
        let positive=serde_json::json!({"emotion":"neutral","emotional_components":{"happy":100.0}});
        let negative=serde_json::json!({"emotion":"neutral","emotional_components":{"happy":-100.0}});
        let upbeat=decide("",&positive,"chat","wait");
        let restrained=decide("",&negative,"chat","wait");
        assert_eq!(upbeat.behaviour,"playful");
        assert_ne!(upbeat.behaviour,restrained.behaviour);
    }
    #[test]
    fn ren_baseline_is_curious_instead_of_permanently_focused() {
        let mood = serde_json::json!({
            "personality_traits": {
                "playfulness": 0.28, "warmth": 0.48, "curiosity": 0.92,
                "confidence": 0.72, "assertiveness": 0.82, "teasing": 0.18,
                "empathy": 0.58, "independence": 0.88, "patience": 0.88,
                "carefulness": 0.96
            }
        });
        assert_eq!(decide("", &mood, "chat", "wait").behaviour, "curious");
    }

    #[test]
    fn deterministic_tie_break_uses_declared_order() {
        let result = decide("", &Value::Null, "chat", "wait");
        assert_eq!(result.behaviour, "playful");
    }

    #[test]
    fn task_mode_prefers_focused_delivery() {
        let result = decide("please implement this", &Value::Null, "task", "wait");
        assert_eq!(result.behaviour, "focused");
        assert!(result.reasons.iter().any(|reason| reason == "task-mode"));
    }

    #[test]
    fn initiative_aliases_are_normalized_and_unknown_values_fail_closed() {
        assert_eq!(decide("", &Value::Null, "chat", "proactive").initiative, "act");
        assert_eq!(decide("", &Value::Null, "chat", "question").initiative, "ask");
        assert_eq!(decide("", &Value::Null, "chat", "unexpected").initiative, "wait");
    }
}
