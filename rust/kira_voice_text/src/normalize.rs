use regex::Regex;
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("static regex")
}
fn replace_chars(input: &str, tts: bool) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let replacement = match ch {
            'ي' | 'ى' => Some('ی'),
            'ك' => Some('ک'),
            'ة' if !tts => Some('ه'),
            '\u{0640}' => None,
            '\u{200b}' | '\u{200d}' | '\u{200e}' | '\u{200f}' |
            '\u{202a}' | '\u{202b}' | '\u{202c}' | '\u{202d}' |
            '\u{202e}' | '\u{2066}' | '\u{2067}' | '\u{2068}' |
            '\u{2069}' => None,
            _ => Some(ch),
        };
        if let Some(value) = replacement { out.push(value); }
    }
    out
}

/// Persian ASR normalization equivalent to speech_text.normalize_fa.
pub fn normalize_fa(input: &str) -> String {
    let mut value = replace_chars(input, false);
    value.retain(|ch| !matches!(ch as u32, 0x064b..=0x065f | 0x0670));
    let chars: Vec<char> = value.chars().collect();
    let mut joined = String::with_capacity(value.len());
    let mut i = 0;
    while i < chars.len() {
        if (chars[i] == 'م' || chars[i] == 'ن') && i + 2 < chars.len()
            && chars[i + 1] == 'ی' && (chars[i + 2].is_whitespace() || chars[i + 2] == '\u{00a0}')
        {
            joined.push(chars[i]); joined.push('ی'); joined.push('\u{200c}');
            i += 2;
            while i < chars.len() && (chars[i].is_whitespace() || chars[i] == '\u{00a0}') { i += 1; }
            continue;
        }
        joined.push(chars[i]); i += 1;
    }
    let mut out = String::with_capacity(joined.len());
    let mut iter = joined.chars().peekable();
    while let Some(ch) = iter.next() {
        out.push(ch);
        if matches!(ch, '.' | '!' | '؟' | '?' | '،' | ',') {
            let mut count = 0;
            while iter.peek() == Some(&ch) { iter.next(); count += 1; }
            if count < 2 { for _ in 0..count { out.push(ch); } }
        }
    }
    re(r"\s+").replace_all(&out, " ").trim().to_owned()
}

/// Local TTS normalization and technical-name pronunciation mapping.
pub fn normalize_persian_tts_text(input: &str) -> String {
    static SPACE: OnceLock<Regex> = OnceLock::new();
    let mut value: String = replace_chars(input, true).nfc().collect();
    value = value.replace("\r\n", "\n").replace('\r', "\n");
    let space = SPACE.get_or_init(|| re(r"[ \t\u{00a0}\u{2009}]+"));
    value = space.replace_all(&value, " ").into_owned();
    value = re(r"\s*\u{200c}\s*").replace_all(&value, "\u{200c}").into_owned();
    value = re(r"(?<!\S)(ن?می)\s+([آ-ی])").replace_all(&value, "$1\u{200c}$2").into_owned();
    value = re(r"(?<=[آ-ی])\s+(ها|های|هایی|تر|ترین)(?=$|[\s،؛؟.!,:;])").replace_all(&value, "\u{200c}$1").into_owned();
    if value.chars().any(|c| ('\u{0600}'..='\u{06ff}').contains(&c)) {
        const TERMS: &[(&str, &str)] = &[
            ("chatgpt","چت‌جی‌پی‌تی"),("kira","کیرا"),("gemini","جِمِنای"),("ollama","اُلاما"),
            ("elevenlabs","اِلِوِن‌لَبز"),("openai","اوپن‌ای‌آی"),("deepseek","دیپ‌سیک"),
            ("vulkan","وولکان"),("openrouter","اوپن‌روتر"),("cloudflare","کلادفلر"),
            ("mistral","میسترال"),("grok","گراک"),("claude","کلود"),("codex","کُدِکس"),
            ("opencode","اوپن‌کُد"),("ffmpeg","اِف‌اِف‌اِم‌پِگ"),("onnx","اُن‌اِن‌اِکس"),
            ("wav","وَو"),("mp3","اِم‌پی‌تری"),("fps","اِف‌پی‌اِس"),("piper","پایپر"),
            ("python","پایتون"),("windows","ویندوز"),("linux","لینوکس"),("wi-fi","وای‌فای"),
            ("gpu","جی‌پی‌یو"),("cpu","سی‌پی‌یو"),("ram","رَم"),("vram","وی‌رَم"),
            ("api","اِی‌پی‌آی"),("asr","اِی‌اِس‌آر"),("stt","اِس‌تی‌تی"),("tts","تی‌تی‌اِس"),
            ("llm","اِل‌اِل‌اِم"),("json","جِی‌سان"),("gui","جی‌یو‌آی"),("ui","یو‌آی"),
            ("usb","یو‌اِس‌بی"),("ssd","اِس‌اِس‌دی"),("amd","اِی‌اِم‌دی")
        ];
        for (term, spoken) in TERMS {
            let pattern = re(&format!(r"(?i)(?<![A-Za-z0-9]){}(?![A-Za-z0-9])", Regex::escape(term)));
            value = pattern.replace_all(&value, *spoken).into_owned();
        }
        value = re(r"(?<!\d),(?!\d)").replace_all(&value, "،").into_owned();
        value = value.replace(';', "؛").replace('?', "؟");
    }
    value = re(r"\s+([،؛؟!,:;])").replace_all(&value, "$1").into_owned();
    value = re(r"([،؛؟!])(?=\S)").replace_all(&value, "$1 ").into_owned();
    re(r" {2,}").replace_all(&value, " ").trim().to_owned()
}
