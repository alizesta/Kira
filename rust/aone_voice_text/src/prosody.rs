use std::collections::HashSet;

#[derive(Debug,Clone,PartialEq)]
pub struct ProsodyProfile {
    pub length_scale:f32, pub noise_scale:f32, pub noise_w:f32, pub gain_db:f32,
    pub pitch_semitones:f32, pub pause_comma_ms:u32, pub pause_sentence_ms:u32,
    pub emotion_ids:Vec<String>, pub intensity:u8,
}
impl Default for ProsodyProfile {
    fn default()->Self { Self { length_scale:1.0,noise_scale:0.667,noise_w:0.8,gain_db:0.0,pitch_semitones:0.0,pause_comma_ms:125,pause_sentence_ms:265,emotion_ids:vec![],intensity:55 } }
}
#[derive(Clone,Copy)]
struct Style { length:f32,noise:f32,noise_w:f32,gain:f32,pitch:f32,comma:u32,sentence:u32 }
fn style(name:&str)->Style {
    match name {
        "bright"=>Style{length:0.94,noise:0.72,noise_w:0.84,gain:0.55,pitch:0.22,comma:105,sentence:225},
        "excited"=>Style{length:0.88,noise:0.78,noise_w:0.90,gain:0.9,pitch:0.42,comma:80,sentence:185},
        "sad"=>Style{length:1.105,noise:0.59,noise_w:0.69,gain:-1.7,pitch:-0.28,comma:190,sentence:390},
        "calm"=>Style{length:1.065,noise:0.63,noise_w:0.73,gain:-0.55,pitch:-0.10,comma:165,sentence:340},
        "angry"=>Style{length:0.94,noise:0.70,noise_w:0.82,gain:0.7,pitch:0.12,comma:90,sentence:230},
        "curious"=>Style{length:0.98,noise:0.69,noise_w:0.82,gain:0.2,pitch:0.18,comma:135,sentence:280},
        "warm"=>Style{length:1.025,noise:0.65,noise_w:0.76,gain:0.15,pitch:0.08,comma:150,sentence:305},
        "shy"=>Style{length:1.075,noise:0.62,noise_w:0.72,gain:-0.9,pitch:0.15,comma:180,sentence:355},
        "thinking"=>Style{length:1.045,noise:0.64,noise_w:0.75,gain:-0.25,pitch:-0.06,comma:175,sentence:360},
        "playful"=>Style{length:0.965,noise:0.73,noise_w:0.86,gain:0.35,pitch:0.28,comma:110,sentence:245},
        "flat"=>Style{length:1.045,noise:0.60,noise_w:0.70,gain:-0.9,pitch:-0.12,comma:175,sentence:350},
        _=>Style{length:1.0,noise:0.667,noise_w:0.8,gain:0.0,pitch:0.0,comma:125,sentence:265}
    }
}
fn emotion_style(name:&str)->&'static str {
    match name {
        "happy"|"proud"|"hopeful"|"confident"=>"bright",
        "sad"|"disappointed"|"lonely"|"guilty"=>"sad",
        "angry"|"frustrated"|"jealous"|"annoyed"=>"angry",
        "fearful"|"tsundere"|"shy"|"embarrassed"=>"shy",
        "disgusted"|"arrogant"|"bored"=>"flat",
        "surprised"|"laughing"|"excited"=>"excited",
        "curious"|"confused"=>"curious",
        "smug"|"playful"|"teasing"=>"playful",
        "affectionate"|"flirty"|"protective"|"grateful"|"nostalgic"=>"warm",
        "thinking"=>"thinking","calm"|"relieved"|"content"=>"calm",
        _=>"neutral"
    }
}
fn clamp(v:f32,lo:f32,hi:f32)->f32 { v.max(lo).min(hi) }
pub fn resolve_prosody(emotions:&[&str],intensity:Option<f32>)->ProsodyProfile {
    let mut ids=Vec::new(); let mut seen=HashSet::new();
    for item in emotions {
        let key=item.trim().to_lowercase();
        if key!="neutral" && emotion_style(&key)!="neutral" && seen.insert(key.clone()) { ids.push(key); }
        if ids.len()==2 {break;}
    }
    let level=clamp(intensity.unwrap_or(55.0),0.0,100.0)/100.0;
    let neutral=style("neutral");
    let primary=ids.first().map(|s|style(emotion_style(s))).unwrap_or(neutral);
    let secondary=ids.get(1).map(|s|style(emotion_style(s)));
    let blend=|neutral_value:f32,primary_value:f32,secondary_value:Option<f32>| {
        let target=secondary_value.map(|secondary|primary_value*0.78+secondary*0.22).unwrap_or(primary_value);
        neutral_value+(target-neutral_value)*level
    };
    let secondary_value=secondary;
    let comma=blend(neutral.comma as f32,primary.comma as f32,secondary_value.map(|s|s.comma as f32)).round_ties_even() as u32;
    let sentence=blend(neutral.sentence as f32,primary.sentence as f32,secondary_value.map(|s|s.sentence as f32)).round_ties_even() as u32;
    ProsodyProfile {
        length_scale:clamp(blend(neutral.length,primary.length,secondary_value.map(|s|s.length)),0.82,1.22),
        noise_scale:clamp(blend(neutral.noise,primary.noise,secondary_value.map(|s|s.noise)),0.5,0.9),
        noise_w:clamp(blend(neutral.noise_w,primary.noise_w,secondary_value.map(|s|s.noise_w)),0.6,0.95),
        gain_db:clamp(blend(neutral.gain,primary.gain,secondary_value.map(|s|s.gain)),-2.5,1.5),
        pitch_semitones:clamp(blend(neutral.pitch,primary.pitch,secondary_value.map(|s|s.pitch)),-0.55,0.55),
        pause_comma_ms:comma.clamp(70,240),pause_sentence_ms:sentence.clamp(140,480),
        emotion_ids:ids,intensity:(level*100.0).round_ties_even() as u8
    }
}
pub fn split_comma_clauses(input:&str)->Vec<String> {
    let mut out:Vec<String>=Vec::new(); let mut start=0; let chars:Vec<(usize,char)>=input.char_indices().collect();
    for (idx,(byte,ch)) in chars.iter().enumerate() {
        let next=chars.get(idx+1).map(|(_,c)|*c);
        if "،؛;".contains(*ch) || (*ch==',' && !next.map(|c|c.is_ascii_digit()).unwrap_or(false)) {
            let end=*byte+ch.len_utf8(); let piece=input[start..end].trim();
            if !piece.is_empty() { if let Some(last)=out.last_mut() { if piece.chars().count()<3 { last.push(' ');last.push_str(piece); } else {out.push(piece.to_owned());} } else {out.push(piece.to_owned());} }
            start=end;
        }
    }
    let tail=input[start..].trim();
    if !tail.is_empty() { if let Some(last)=out.last_mut() { if tail.chars().count()<3 {last.push(' ');last.push_str(tail);} else {out.push(tail.to_owned());} } else {out.push(tail.to_owned());} }
    if out.is_empty() && !input.trim().is_empty() {out.push(input.trim().to_owned());}
    out
}
